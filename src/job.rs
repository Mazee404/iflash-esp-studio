//! Execution of external processes with streamed output and cancellation.

use std::io::Read;
use std::process::{Child, Command};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    Build,
    Flash,
}

impl JobKind {
    pub fn name(self) -> &'static str {
        match self {
            JobKind::Build => "Build",
            JobKind::Flash => "Flash",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Out,
    Err,
    App,
}

#[derive(Debug)]
pub enum JobEvent {
    Line { stream: Stream, text: String },
    Finished { kind: JobKind, success: bool, code: Option<i32> },
}

enum Handle {
    Process {
        pid: u32,
        child: Arc<Mutex<Child>>,
    },
    /// Work running on a background thread (e.g. native espflash flashing).
    Background,
}

pub struct Job {
    pub kind: JobKind,
    pub started: Instant,
    pub cancel_requested: bool,
    handle: Handle,
}

impl Job {
    /// Whether the job can be cancelled by the user. Native flashing runs
    /// inside the process and cannot be interrupted safely mid-write.
    pub fn is_cancellable(&self) -> bool {
        matches!(self.handle, Handle::Process { .. })
    }

    /// Requests cancellation: SIGTERM to the process group (Unix) or kill (Windows).
    /// If the process is still alive after 1.5 s it is forced with SIGKILL.
    pub fn cancel(&mut self) {
        if self.cancel_requested {
            return;
        }
        let Handle::Process { pid, child } = &self.handle else {
            return;
        };
        let pid = *pid;
        let child = child.clone();
        self.cancel_requested = true;

        #[cfg(unix)]
        {
            let pid = pid as i32;
            unsafe {
                libc::kill(-pid, libc::SIGTERM);
                libc::kill(pid, libc::SIGTERM);
            }
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(1500));
                let mut c = match child.lock() {
                    Ok(c) => c,
                    Err(_) => return,
                };
                if let Ok(None) = c.try_wait() {
                    unsafe {
                        libc::kill(-pid, libc::SIGKILL);
                        libc::kill(pid, libc::SIGKILL);
                    }
                }
            });
        }
        #[cfg(not(unix))]
        {
            if let Ok(mut c) = child.lock() {
                let _ = c.kill();
            }
        }
    }

    fn kill_now(&self) {
        let Handle::Process { pid, child } = &self.handle else {
            return;
        };
        #[cfg(unix)]
        {
            let pid = *pid as i32;
            unsafe {
                libc::kill(-pid, libc::SIGTERM);
                libc::kill(-pid, libc::SIGKILL);
            }
        }
        if let Ok(mut c) = child.lock() {
            let _ = c.kill();
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // If the app is closed while a process is running, do not leave it orphaned.
        let Handle::Process { child, .. } = &self.handle else {
            return;
        };
        let still_running = match child.lock() {
            Ok(mut c) => matches!(c.try_wait(), Ok(None)),
            Err(_) => false,
        };
        if still_running {
            self.kill_now();
        }
    }
}

/// Spawns the process and returns the `Job` immediately; output arrives on `tx`.
pub fn spawn(kind: JobKind, mut cmd: Command, tx: Sender<JobEvent>) -> Result<Job, String> {
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start the process: {e}"))?;
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let child = Arc::new(Mutex::new(child));

    let mut readers = Vec::new();
    if let Some(out) = stdout {
        let tx = tx.clone();
        readers.push(thread::spawn(move || pump(out, Stream::Out, tx)));
    }
    if let Some(err) = stderr {
        let tx = tx.clone();
        readers.push(thread::spawn(move || pump(err, Stream::Err, tx)));
    }

    let waiter_child = child.clone();
    thread::spawn(move || {
        let status = loop {
            let res = match waiter_child.lock() {
                Ok(mut c) => c.try_wait(),
                Err(_) => break Err(()),
            };
            match res {
                Ok(Some(s)) => break Ok(s),
                Ok(None) => thread::sleep(Duration::from_millis(60)),
                Err(_) => break Err(()),
            }
        };
        // Wait for the readers to drain the pipes before signalling completion.
        for r in readers {
            let _ = r.join();
        }
        let (success, code) = match status {
            Ok(s) => (s.success(), s.code()),
            Err(()) => (false, None),
        };
        let _ = tx.send(JobEvent::Finished { kind, success, code });
    });

    Ok(Job {
        kind,
        started: Instant::now(),
        cancel_requested: false,
        handle: Handle::Process { pid, child },
    })
}

/// Runs `work` on a background thread and emits [`JobEvent::Finished`] when it
/// returns `true` (success) or `false` (failure). `work` is responsible for
/// sending its own output lines through the channel. The job cannot be
/// cancelled (see [`Job::is_cancellable`]).
pub fn spawn_background<F>(kind: JobKind, tx: Sender<JobEvent>, work: F) -> Job
where
    F: FnOnce(&Sender<JobEvent>) -> bool + Send + 'static,
{
    let thread_tx = tx.clone();
    thread::spawn(move || {
        let success = work(&thread_tx);
        let _ = thread_tx.send(JobEvent::Finished {
            kind,
            success,
            code: None,
        });
    });
    Job {
        kind,
        started: Instant::now(),
        cancel_requested: false,
        handle: Handle::Background,
    }
}

/// Reads the pipe in chunks and emits a line on every `\n` or `\r` (progress bars).
fn pump<R: Read>(mut reader: R, stream: Stream, tx: Sender<JobEvent>) {
    let mut buf = [0u8; 4096];
    let mut pending: Vec<u8> = Vec::new();
    let emit = |pending: &mut Vec<u8>| {
        if pending.is_empty() {
            return;
        }
        let raw = String::from_utf8_lossy(pending).to_string();
        pending.clear();
        let text = strip_ansi(&raw);
        let text = text.trim_end().to_string();
        if !text.is_empty() {
            let _ = tx.send(JobEvent::Line { stream, text });
        }
    };
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                for &b in &buf[..n] {
                    if b == b'\n' || b == b'\r' {
                        emit(&mut pending);
                    } else {
                        // ESC bytes stay in `pending`: strip_ansi() removes complete sequences.
                        pending.push(b);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    emit(&mut pending);
}

/// Removes ANSI escape sequences (colours, cursor movements) from tool output.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some('[') => {
                chars.next();
                // CSI sequence: ends with a byte in @..~
                for n in chars.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
            Some(']') => {
                chars.next();
                // OSC sequence: ends with BEL or ST (ESC \)
                while let Some(n) = chars.next() {
                    if n == '\u{7}' {
                        break;
                    }
                    if n == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            Some(_) => {
                chars.next();
            }
            None => {}
        }
    }
    out
}
