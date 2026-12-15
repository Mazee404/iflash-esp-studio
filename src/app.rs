//! Application state and user interface.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, Margin, RichText, Stroke, Ui};

use crate::config::{self, Config};
use crate::esp::{self, Action, EspEnv};
use crate::flash::{self, FlashRequest};
use crate::history::{self, HistoryEntry, HistoryKind, HistoryOutcome};
use crate::job::{self, Job, JobEvent, JobKind, Stream};
use crate::path_picker::{PathPicker, PickKind};
use crate::ports::{self, Compat, PortInfo};
use crate::theme::{self, *};
use crate::updater::{self, ReleaseInfo, UpdateEvent};
use crate::util::{self, format_offset, format_size};

const MAX_LINES: usize = 4000;
const SCAN_INTERVAL: Duration = Duration::from_millis(2000);

// ---- Terms of Use & Disclaimer ---------------------------------------------

const TERMS: &[(&str, &str)] = &[
    (
        "Use at your own risk",
        "iFlash ESP Studio is a free, open-source tool for building and flashing firmware on ESP32-family devices, distributed under the MIT License. Flashing firmware, writing to flash memory and erasing devices are potentially destructive operations: they may permanently damage hardware, corrupt data, erase credentials or configuration, or render a device unusable. You use this software entirely at your own risk and you are solely responsible for the project, firmware file, serial port, flash offset and target device you select.",
    ),
    (
        "No warranty",
        "The software is provided \"as is\", without warranty of any kind, express or implied, including but not limited to the warranties of merchantability, fitness for a particular purpose and non-infringement. The entire risk as to the quality and performance of the software is with you. Should the software prove defective, you assume the cost of all necessary servicing, repair or correction.",
    ),
    (
        "Limitation of liability",
        "To the maximum extent permitted by applicable law, the authors and contributors of iFlash ESP Studio shall not be liable for any claim, damages or other liability — whether in an action of contract, tort or otherwise — arising from, out of or in connection with the software or the use or other dealings in the software. This includes, without limitation, any direct, indirect, incidental, special, consequential or punitive damages, damage to devices or hardware, loss of data, loss of profits or business interruption, even if advised of the possibility of such damages.",
    ),
    (
        "Trademarks & affiliation",
        "iFlash ESP Studio is an independent project and is not affiliated with, sponsored or endorsed by Espressif Systems. ESP-IDF, ESP32, esptool and all other product names are trademarks or projects of their respective owners and remain subject to their own licenses.",
    ),
    (
        "MIT License",
        "Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the condition that the above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software. The full license text is available in the LICENSE file of the project.",
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TermsMode {
    /// First start: the user must explicitly accept before using the app.
    Accept,
    /// Read-only view opened from the Settings window.
    View,
}

// ---- Terminal --------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    App,
    Out,
    Ok,
    Warn,
    Error,
}

impl Level {
    fn color(self) -> Color32 {
        match self {
            Level::App => INFO,
            Level::Out => OUT_TEXT,
            Level::Ok => SUCCESS,
            Level::Warn => WARN,
            Level::Error => ERROR,
        }
    }
    fn prefix(self) -> &'static str {
        match self {
            Level::App => "» ",
            Level::Out => "",
            Level::Ok => "OK  ",
            Level::Warn => "!   ",
            Level::Error => "ERR ",
        }
    }
}

struct LogLine {
    time: String,
    level: Level,
    text: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Ok,
    Failed,
    Cancelled,
}

struct LastResult {
    kind: JobKind,
    outcome: Outcome,
}

/// Classifies an output line: successes in green, errors in red, warnings in yellow.
fn classify(stream: Stream, text: &str) -> Level {
    if stream == Stream::App {
        return Level::App;
    }
    let lower = text.to_lowercase();
    for s in [
        "project build complete",
        "build complete",
        "hash of data verified",
        "successfully",
        "successfully flashed",
        "leaving...",
    ] {
        if lower.contains(s) {
            return Level::Ok;
        }
    }
    for s in [
        "error:",
        "fatal error",
        "cmake error",
        "ninja: build stopped",
        "failed:",
        "failed ",
        "failure:",
        "exception",
        "traceback",
        "could not open port",
        "no such file or directory",
        "command not found",
        "is not recognized as an internal or external command",
        "permission denied",
        "access is denied",
    ] {
        if lower.contains(s) {
            return Level::Error;
        }
    }
    for s in ["warning:", "warning ", "warn:", "deprecated"] {
        if lower.contains(s) {
            return Level::Warn;
        }
    }
    Level::Out
}

/// Practical suggestions based on typical build/flash errors.
fn failure_hint(lines: &[String]) -> Option<String> {
    let all = lines.join("\n").to_lowercase();
    if all.contains("could not open port")
        || all.contains("could not open serial port")
        || all.contains("failed to open serial port")
        || all.contains("permission denied")
        || all.contains("access is denied")
        || all.contains("errno 13")
    {
        return Some(
            "Hint: the port cannot be accessed. Close any open serial monitor (idf.py monitor, screen, minicom…). On Linux add your user to the dialout group: sudo usermod -aG dialout $USER (then log out and back in).".into(),
        );
    }
    if all.contains("failed to connect to esp")
        || all.contains("failed to connect to the device")
        || all.contains("could not connect to the device")
        || all.contains("connection failed")
        || all.contains("no serial data received")
        || all.contains("wrong boot mode")
        || all.contains("invalid head of packet")
    {
        return Some(
            "Hint: the board is not responding. Hold the BOOT button while starting the flash, check the USB cable and the selected port.".into(),
        );
    }
    if all.contains("ninja: build stopped")
        || all.contains("cmake error")
        || all.contains("compilation failed")
    {
        return Some(
            "Hint: compilation errors. The first red lines containing «error:» show the file and cause; scroll the terminal up.".into(),
        );
    }
    if all.contains("idf.py: command not found")
        || all.contains("idf.py: not found")
        || all.contains("is not recognized as an internal or external command")
    {
        return Some(
            "Hint: idf.py was not found after loading the environment. Check the ESP-IDF path and the Python environment in the Settings window.".into(),
        );
    }
    if all.contains("no module named") || all.contains("modulenotfounderror") {
        return Some(
            "Hint: the ESP-IDF Python environment is incomplete. In the Settings window set a working Python environment (e.g. ~/.espressif/python_env/idf5.5_py3.12_env) or reinstall the tools with install.sh.".into(),
        );
    }
    None
}

/// Project name from `project(...)` in CMakeLists.txt.
fn parse_project_name(cmake: &str) -> Option<String> {
    for raw in cmake.lines() {
        let line = raw.trim();
        if line.starts_with('#') {
            continue;
        }
        let lower = line.to_lowercase();
        let Some(pos) = lower.find("project(") else {
            continue;
        };
        // Must be the start of a command (no prefix such as "add_project(").
        if pos > 0 {
            let prev = lower[..pos].chars().last().unwrap_or(' ');
            if prev.is_alphanumeric() || prev == '_' {
                continue;
            }
        }
        let rest = &line[pos + "project(".len()..];
        let inner = rest.split(')').next().unwrap_or("");
        let name = inner.split_whitespace().next().unwrap_or("");
        let name = name.trim_matches(|c| c == '"' || c == '\'' || c == '\r' || c == '\t');
        if !name.is_empty() && !name.contains('$') {
            return Some(name.to_string());
        }
    }
    None
}

// ---- Prebuilt .bin helpers -------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum BinState {
    Empty,
    Valid { size: u64, path: PathBuf },
    Problem(String),
}

fn validate_bin(raw: &str) -> BinState {
    let raw = raw.trim();
    if raw.is_empty() {
        return BinState::Empty;
    }
    let path = util::expand_tilde(raw);
    let meta = match std::fs::metadata(&path) {
        Ok(m) => m,
        Err(_) => return BinState::Problem(format!("File not found: {}", path.display())),
    };
    if !meta.is_file() {
        return BinState::Problem(format!("Not a file: {}", path.display()));
    }
    let is_bin = path
        .extension()
        .map(|e| e.eq_ignore_ascii_case("bin"))
        .unwrap_or(false);
    if !is_bin {
        return BinState::Problem(format!("Not a .bin file: {}", path.display()));
    }
    if meta.len() == 0 {
        return BinState::Problem(format!("File is empty: {}", path.display()));
    }
    BinState::Valid {
        size: meta.len(),
        path,
    }
}

/// Parses a flash offset (hex `0x…` or decimal). It must be a multiple of 4.
fn parse_offset(text: &str) -> Option<u32> {
    let s = text.trim();
    let (digits, radix) = if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        (hex, 16)
    } else {
        (s, 10)
    };
    if digits.is_empty() {
        return None;
    }
    let value = u32::from_str_radix(digits, radix).ok()?;
    (value % 4 == 0).then_some(value)
}

fn plural(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 {
        one
    } else {
        many
    }
}

// ---- Updates -------------------------------------------------------------

#[derive(Clone, Debug)]
enum UpdateState {
    Idle,
    Checking,
    UpToDate { version: String },
    Available(ReleaseInfo),
    Downloading {
        release: ReleaseInfo,
        received: u64,
        total: Option<u64>,
    },
    Installed { version: String, path: PathBuf },
    Error(String),
}

/// Context of the job currently running, used to record a history entry when
/// the job finishes.
struct ActiveJobMeta {
    kind: HistoryKind,
    detail: String,
    target: String,
}

// ---- App -----------------------------------------------------------------

pub struct App {
    // configuration
    project_dir: String,
    idf_path: String,
    python_env: String,
    auto_scan: bool,
    terms_accepted: bool,
    use_bin: bool,
    bin_path: String,
    bin_offset: String,
    auto_update: bool,
    update_api: String,

    // updates
    update: UpdateState,
    update_manual: bool,
    update_tx: Sender<UpdateEvent>,
    update_rx: Receiver<UpdateEvent>,

    env: EspEnv,
    project_name: Option<String>,
    project_problem: Option<String>,

    picker: Option<PathPicker>,
    show_settings: bool,
    show_history: bool,
    history: Vec<HistoryEntry>,
    active_job: Option<ActiveJobMeta>,
    terms: Option<TermsMode>,
    terms_checked: bool,

    // ports
    ports: Vec<PortInfo>,
    selected_port: Option<String>,
    scan_error: Option<String>,
    last_scan_time: Option<Instant>,

    // running process
    job: Option<Job>,
    job_output: Vec<String>,
    tx: Sender<JobEvent>,
    rx: Receiver<JobEvent>,

    // terminal
    lines: Vec<LogLine>,
    auto_scroll: bool,
    last_result: Option<LastResult>,
    terminal_default: Option<f32>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        let cfg = config::load();
        let env = EspEnv::detect(&cfg.idf_path, &cfg.python_env);
        let (tx, rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        let terms = if cfg.terms_accepted {
            None
        } else {
            Some(TermsMode::Accept)
        };
        let mut app = Self {
            project_dir: cfg.project_dir,
            idf_path: cfg.idf_path,
            python_env: cfg.python_env,
            auto_scan: cfg.auto_scan,
            terms_accepted: cfg.terms_accepted,
            use_bin: cfg.use_bin && !cfg.bin_path.trim().is_empty(),
            bin_path: cfg.bin_path,
            bin_offset: cfg.bin_offset,
            auto_update: cfg.auto_update,
            update_api: cfg.update_api,
            update: UpdateState::Idle,
            update_manual: false,
            update_tx,
            update_rx,
            env,
            project_name: None,
            project_problem: None,
            picker: None,
            show_settings: false,
            show_history: false,
            history: history::load(),
            active_job: None,
            terms,
            terms_checked: false,
            ports: Vec::new(),
            selected_port: None,
            scan_error: None,
            last_scan_time: None,
            job: None,
            job_output: Vec::new(),
            tx,
            rx,
            lines: Vec::new(),
            auto_scroll: true,
            last_result: None,
            terminal_default: None,
        };
        app.push(
            Level::App,
            "iFlash ESP Studio ready: choose an ESP-IDF project or a prebuilt .bin file.".into(),
        );
        app.validate_project(false);
        app.log_env();
        app.scan_ports(false);
        if app.auto_update {
            app.spawn_update_check(false);
        }
        app
    }

    fn save_config(&self) {
        config::save(&Config {
            project_dir: self.project_dir.clone(),
            idf_path: self.idf_path.clone(),
            python_env: self.python_env.clone(),
            auto_scan: self.auto_scan,
            terms_accepted: self.terms_accepted,
            use_bin: self.use_bin,
            bin_path: self.bin_path.clone(),
            bin_offset: self.bin_offset.clone(),
            auto_update: self.auto_update,
            update_api: self.update_api.clone(),
        });
    }

    fn push(&mut self, level: Level, text: String) {
        self.lines.push(LogLine {
            time: util::now_hms(),
            level,
            text,
        });
        if self.lines.len() > MAX_LINES {
            let extra = self.lines.len() - MAX_LINES;
            self.lines.drain(0..extra);
        }
    }

    fn terminal_text(&self) -> String {
        let mut out = String::new();
        for l in &self.lines {
            out.push_str(&l.time);
            out.push_str("  ");
            out.push_str(&l.text);
            out.push('\n');
        }
        out
    }

    // ---- Updates ----------------------------------------------------------

    fn spawn_update_check(&mut self, manual: bool) {
        if matches!(
            self.update,
            UpdateState::Checking | UpdateState::Downloading { .. }
        ) {
            return;
        }
        if manual {
            self.push(Level::App, "Checking for updates…".into());
        }
        self.update_manual = manual;
        self.update = UpdateState::Checking;
        updater::spawn_check_with(self.update_api.clone(), self.update_tx.clone());
    }

    fn start_update_install(&mut self, release: ReleaseInfo) {
        if matches!(self.update, UpdateState::Downloading { .. }) {
            return;
        }
        self.push(
            Level::App,
            format!(
                "Downloading update v{} from the release server…",
                release.version
            ),
        );
        self.update = UpdateState::Downloading {
            release: release.clone(),
            received: 0,
            total: None,
        };
        updater::spawn_install(release, self.update_tx.clone());
    }

    fn drain_update_events(&mut self) {
        while let Ok(ev) = self.update_rx.try_recv() {
            match ev {
                UpdateEvent::Checked(Ok(Some(rel))) => {
                    self.push(
                        Level::App,
                        format!(
                            "Update available: v{} (current v{}). Open Settings to install it.",
                            rel.version,
                            updater::VERSION
                        ),
                    );
                    self.update = UpdateState::Available(rel);
                }
                UpdateEvent::Checked(Ok(None)) => {
                    if self.update_manual {
                        self.push(
                            Level::Ok,
                            format!("iFlash ESP Studio is up to date (v{}).", updater::VERSION),
                        );
                    }
                    self.update = UpdateState::UpToDate {
                        version: updater::VERSION.to_string(),
                    };
                }
                UpdateEvent::Checked(Err(e)) => {
                    if self.update_manual {
                        self.push(Level::Warn, format!("Update check failed: {e}"));
                    }
                    self.update = UpdateState::Error(e);
                }
                UpdateEvent::Progress { received, total } => {
                    if let UpdateState::Downloading { release, .. } = &self.update {
                        let release = release.clone();
                        self.update = UpdateState::Downloading {
                            release,
                            received,
                            total,
                        };
                    }
                }
                UpdateEvent::Installed(Ok(path)) => {
                    let version = match &self.update {
                        UpdateState::Downloading { release, .. } => release.version.clone(),
                        _ => String::new(),
                    };
                    self.push(
                        Level::Ok,
                        format!(
                            "Update v{version} installed to {}. Restart iFlash ESP Studio to use it.",
                            path.display()
                        ),
                    );
                    self.update = UpdateState::Installed { version, path };
                }
                UpdateEvent::Installed(Err(e)) => {
                    self.push(Level::Error, format!("Update installation failed: {e}"));
                    self.update = UpdateState::Error(e);
                }
            }
        }
    }

    // ---- Settings: ESP-IDF environment ------------------------------------

    fn log_env(&mut self) {
        let mut msg = if let Some(script) = &self.env.export_script {
            format!(
                "ESP-IDF {} found in {} (script: {})",
                self.env.version.clone().unwrap_or_else(|| "?".into()),
                self.env
                    .idf_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                script.display()
            )
        } else {
            String::new()
        };
        if self.env.is_ready() {
            match &self.env.python_env {
                Some(py) => msg.push_str(&format!(
                    " · Python env: {}",
                    py.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| py.display().to_string())
                )),
                None => msg.push_str(" · Python env: export.sh default"),
            }
            self.push(Level::App, msg);
        } else {
            self.push(
                Level::Warn,
                self.env
                    .note
                    .clone()
                    .unwrap_or_else(|| "ESP-IDF not found: set its path in the Settings window.".into()),
            );
        }
    }

    // ---- Project ----------------------------------------------------------

    fn validate_project(&mut self, log: bool) {
        let raw = self.project_dir.trim().to_string();
        self.project_name = None;
        self.project_problem = None;
        if raw.is_empty() {
            return;
        }
        let dir = util::expand_tilde(&raw);
        if !dir.is_dir() {
            self.project_problem = Some(format!("Folder not found: {}", dir.display()));
            return;
        }
        let cmake = dir.join("CMakeLists.txt");
        match std::fs::read_to_string(&cmake) {
            Ok(txt) => match parse_project_name(&txt) {
                Some(name) => {
                    self.project_name = Some(name.clone());
                    if log {
                        self.push(
                            Level::App,
                            format!("Project selected: {name} — {}", dir.display()),
                        );
                    }
                }
                None => {
                    self.project_problem =
                        Some("CMakeLists.txt has no project(...) command".into());
                }
            },
            Err(_) => {
                self.project_problem =
                    Some("CMakeLists.txt not found: this does not look like an ESP-IDF project".into());
            }
        }
    }

    fn set_project(&mut self, dir: String) {
        self.project_dir = dir;
        self.validate_project(false);
        match (&self.project_name, &self.project_problem) {
            (Some(name), None) => {
                let shown = util::expand_tilde(&self.project_dir).display().to_string();
                self.push(Level::App, format!("Project selected: {name} — {shown}"));
                self.save_config();
            }
            (_, Some(problem)) => {
                let problem = problem.clone();
                self.push(Level::Warn, format!("Invalid project: {problem}"));
            }
            _ => {}
        }
    }

    // ---- Prebuilt .bin ----------------------------------------------------

    fn set_use_bin(&mut self, use_bin: bool) {
        if self.use_bin == use_bin {
            return;
        }
        self.use_bin = use_bin;
        self.push(
            Level::App,
            if use_bin {
                "Source mode: prebuilt .bin file (compilation skipped).".into()
            } else {
                "Source mode: build from source.".into()
            },
        );
        self.save_config();
    }

    fn set_bin_file(&mut self, path: String) {
        self.bin_path = path;
        self.use_bin = true;
        match validate_bin(&self.bin_path) {
            BinState::Valid { size, path } => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                self.push(
                    Level::App,
                    format!("Firmware file selected: {name} ({})", format_size(size)),
                );
            }
            BinState::Problem(problem) => {
                self.push(Level::Warn, format!("Invalid firmware file: {problem}"));
            }
            BinState::Empty => {}
        }
        self.save_config();
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| {
                    let p = f.path();
                    (!p.as_os_str().is_empty()).then(|| p.to_path_buf())
                })
                .collect()
        });
        for path in dropped {
            let is_bin = path
                .extension()
                .map(|e| e.eq_ignore_ascii_case("bin"))
                .unwrap_or(false);
            if is_bin {
                self.set_bin_file(path.display().to_string());
                break;
            }
        }
    }

    // ---- Ports ------------------------------------------------------------

    fn port_line(&self, p: &PortInfo) -> String {
        format!("{} — {} · {}", p.name, p.title(), p.details())
    }

    fn scan_ports(&mut self, manual: bool) {
        let first = self.last_scan_time.is_none();
        self.last_scan_time = Some(Instant::now());
        self.scan_error = None;
        let list = match ports::scan() {
            Ok(l) => l,
            Err(e) => {
                self.scan_error = Some(e.clone());
                if manual {
                    self.push(Level::Error, format!("Port scan failed: {e}"));
                }
                return;
            }
        };
        let prev_names: Vec<String> = self.ports.iter().map(|p| p.name.clone()).collect();
        let new_names: Vec<String> = list.iter().map(|p| p.name.clone()).collect();

        if manual {
            self.push(Level::App, "Scanning serial/USB ports…".into());
            if list.is_empty() {
                self.push(Level::Warn, "No serial devices detected.".into());
            } else {
                let compat = list.iter().filter(|p| p.is_recommended()).count();
                self.push(
                    Level::App,
                    format!(
                        "Serial ports found: {}, ESP32-compatible: {compat}.",
                        list.len()
                    ),
                );
                for p in list.iter().filter(|p| p.usb) {
                    let line = self.port_line(p);
                    self.push(Level::App, line);
                }
            }
        } else if first {
            for p in list.iter().filter(|p| p.is_recommended()) {
                let line = self.port_line(p);
                self.push(Level::App, format!("Compatible device detected: {line}"));
            }
            if !list.iter().any(|p| p.is_recommended()) {
                self.push(
                    Level::App,
                    "No compatible ESP device detected: it will be detected automatically when you plug in the board.".into(),
                );
            }
        } else if prev_names != new_names {
            for p in list.iter().filter(|p| p.usb) {
                if !prev_names.contains(&p.name) {
                    let line = self.port_line(p);
                    self.push(Level::App, format!("Device connected: {line}"));
                }
            }
            for name in &prev_names {
                if !new_names.contains(name) {
                    self.push(Level::Warn, format!("Device removed: {name}"));
                }
            }
        }

        self.ports = list;

        if let Some(sel) = self.selected_port.clone() {
            if !self.ports.iter().any(|p| p.name == sel) {
                self.selected_port = None;
                self.push(
                    Level::Warn,
                    format!("The selected port ({sel}) is no longer available."),
                );
            }
        }
        if self.selected_port.is_none() {
            if let Some(best) = self.ports.iter().find(|p| p.is_recommended()) {
                self.selected_port = Some(best.name.clone());
                if !first {
                    self.push(
                        Level::App,
                        format!("Port selected automatically: {}", best.name),
                    );
                }
            }
        }
    }

    // ---- Processes --------------------------------------------------------

    fn start_job(&mut self, kind: JobKind) {
        if self.job.is_some() {
            return;
        }
        let project = util::expand_tilde(&self.project_dir);
        match kind {
            JobKind::Build => {
                if !project.is_dir() {
                    self.push(Level::Error, "Invalid project folder.".into());
                    return;
                }
                let action = Action::Build;
                let cmd = match esp::build_command(&self.env, &project, &action) {
                    Ok(c) => c,
                    Err(e) => {
                        self.push(Level::Error, e);
                        return;
                    }
                };
                self.job_output.clear();
                self.push(
                    Level::App,
                    format!("Starting build — {}", action.label()),
                );
                let detail = self
                    .project_name
                    .clone()
                    .unwrap_or_else(|| {
                        project
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| project.display().to_string())
                    });
                let target = project.display().to_string();
                match job::spawn(kind, cmd, self.tx.clone()) {
                    Ok(j) => {
                        self.job = Some(j);
                        self.active_job = Some(ActiveJobMeta {
                            kind: HistoryKind::Build,
                            detail,
                            target,
                        });
                        self.last_result = None;
                        self.save_config();
                    }
                    Err(e) => self.push(Level::Error, e),
                }
            }
            JobKind::Flash => {
                let Some(port_info) = self
                    .selected_port
                    .as_ref()
                    .and_then(|name| self.ports.iter().find(|p| &p.name == name))
                    .cloned()
                else {
                    self.push(Level::Error, "No device selected.".into());
                    return;
                };
                let request = if self.use_bin {
                    let bin = match validate_bin(&self.bin_path) {
                        BinState::Valid { path, .. } => path,
                        _ => {
                            self.push(Level::Error, "Invalid firmware file.".into());
                            return;
                        }
                    };
                    let Some(offset) = parse_offset(&self.bin_offset) else {
                        self.push(
                            Level::Error,
                            "Invalid flash offset: it must be a multiple of 4 (e.g. 0x0 or 0x10000).".into(),
                        );
                        return;
                    };
                    FlashRequest::Bin {
                        port: port_info.name.clone(),
                        pid: port_info.pid,
                        offset,
                        file: bin,
                    }
                } else {
                    if !project.is_dir() {
                        self.push(Level::Error, "Invalid project folder.".into());
                        return;
                    }
                    FlashRequest::Project {
                        port: port_info.name.clone(),
                        pid: port_info.pid,
                        project_dir: project,
                    }
                };
                let meta = match &request {
                    FlashRequest::Bin { offset, file, .. } => {
                        let name = file
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| file.display().to_string());
                        ActiveJobMeta {
                            kind: HistoryKind::FlashBin,
                            detail: format!("{name} @ {}", format_offset(*offset)),
                            target: port_info.name.clone(),
                        }
                    }
                    FlashRequest::Project { project_dir, .. } => {
                        let name = self.project_name.clone().unwrap_or_else(|| {
                            project_dir
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| project_dir.display().to_string())
                        });
                        ActiveJobMeta {
                            kind: HistoryKind::FlashImages,
                            detail: format!("{name} (build images)"),
                            target: port_info.name.clone(),
                        }
                    }
                };
                self.job_output.clear();
                self.push(
                    Level::App,
                    format!(
                        "Starting flash — {} (native espflash, no Python)",
                        request.label()
                    ),
                );
                self.job = Some(flash::spawn(request, self.tx.clone()));
                self.active_job = Some(meta);
                self.last_result = None;
                self.save_config();
            }
        }
    }

    fn cancel_job(&mut self) {
        let started = match self.job.as_mut() {
            Some(job) if !job.cancel_requested => {
                job.cancel();
                Some(job.kind)
            }
            _ => None,
        };
        if let Some(kind) = started {
            self.push(
                Level::Warn,
                format!(
                    "Cancellation requested: stopping {}…",
                    kind.name().to_lowercase()
                ),
            );
        }
    }

    fn drain_events(&mut self) {
        let mut finished: Option<(JobKind, bool, Option<i32>)> = None;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                JobEvent::Line { stream, text } => {
                    let level = classify(stream, &text);
                    self.job_output.push(text.clone());
                    self.push(level, text);
                }
                JobEvent::Finished {
                    kind,
                    success,
                    code,
                } => finished = Some((kind, success, code)),
            }
        }
        if let Some((kind, success, code)) = finished {
            self.finish_job(kind, success, code);
        }
    }

    fn finish_job(&mut self, kind: JobKind, success: bool, code: Option<i32>) {
        let Some(job) = self.job.take() else {
            return;
        };
        let name = kind.name();
        let elapsed = job.started.elapsed().as_secs_f32();
        let outcome = if job.cancel_requested {
            self.push(Level::Warn, format!("{name} cancelled after {elapsed:.1}s."));
            self.last_result = Some(LastResult {
                kind,
                outcome: Outcome::Cancelled,
            });
            HistoryOutcome::Cancelled
        } else if success {
            self.push(
                Level::Ok,
                format!("{name} completed successfully in {elapsed:.1}s."),
            );
            self.last_result = Some(LastResult {
                kind,
                outcome: Outcome::Ok,
            });
            HistoryOutcome::Success
        } else {
            let code_txt = code
                .map(|c| format!(" (exit code {c})"))
                .unwrap_or_default();
            self.push(
                Level::Error,
                format!(
                    "{name} failed{code_txt} after {elapsed:.1}s. Check the red lines above."
                ),
            );
            if let Some(hint) = failure_hint(&self.job_output) {
                self.push(Level::Warn, hint);
            }
            self.last_result = Some(LastResult {
                kind,
                outcome: Outcome::Failed,
            });
            HistoryOutcome::Failed
        };
        if let Some(meta) = self.active_job.take() {
            self.record_history(HistoryEntry {
                timestamp: util::now_unix(),
                kind: meta.kind,
                detail: meta.detail,
                target: meta.target,
                outcome,
                duration_ms: job.started.elapsed().as_millis() as u64,
            });
        }
    }

    // ---- History ----------------------------------------------------------

    fn record_history(&mut self, entry: HistoryEntry) {
        history::push_entry(&mut self.history, entry);
        if let Err(e) = history::save(&self.history) {
            self.push(Level::Warn, format!("Could not save history: {e}"));
        }
    }

    // ---- UI: header -------------------------------------------------------

    fn header(&mut self, ui: &mut Ui) {
        egui::Panel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(HEADER_BG)
                    .inner_margin(Margin::symmetric(22, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    draw_logo(ui);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(
                            egui::Label::new(
                                RichText::new("iFlash ESP Studio").size(18.5).strong().color(TEXT),
                            )
                            .selectable(false),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new("Build · Scan USB · Flash · Terminal")
                                    .size(11.0)
                                    .color(MUTED),
                            )
                            .selectable(false),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::secondary_button(ui, "Settings").clicked() {
                            self.show_settings = !self.show_settings;
                        }
                        if theme::secondary_button(ui, "History")
                            .on_hover_text("Builds and flashes recorded on this computer")
                            .clicked()
                        {
                            self.show_history = !self.show_history;
                        }
                        if let UpdateState::Available(rel) = &self.update {
                            let label = format!("Update v{}", rel.version);
                            if theme::secondary_button(ui, &label)
                                .on_hover_text("Open Settings to install the update")
                                .clicked()
                            {
                                self.show_settings = true;
                            }
                        }
                        if self.env.is_ready() {
                            let txt = format!(
                                "ESP-IDF {} · ready",
                                self.env.version.clone().unwrap_or_default()
                            );
                            theme::pill(ui, txt.trim(), SUCCESS);
                        } else {
                            theme::pill(ui, "ESP-IDF not found", ERROR);
                        }
                    });
                });
            });
    }

    // ---- UI: terminal -----------------------------------------------------

    fn terminal_panel(&mut self, ui: &mut Ui, default_height: f32) {
        let mut cancel_from_terminal = false;
        egui::Panel::bottom("terminal")
            .resizable(true)
            .default_size(default_height)
            .min_size(100.0)
            .frame(
                egui::Frame::new()
                    .fill(HEADER_BG)
                    .inner_margin(Margin {
                        left: 22,
                        right: 22,
                        top: 10,
                        bottom: 14,
                    }),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new("Terminal").size(15.0).strong().color(TEXT),
                        )
                        .selectable(false),
                    );
                    if let Some(job) = &self.job {
                        ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
                        let secs = job.started.elapsed().as_secs();
                        let status = if job.cancel_requested {
                            format!("Cancelling {}…", job.kind.name().to_lowercase())
                        } else {
                            format!("{} in progress · {secs}s", job.kind.name())
                        };
                        ui.add(
                            egui::Label::new(RichText::new(status).size(12.5).color(ACCENT))
                                .selectable(false),
                        );
                    } else if let Some(res) = &self.last_result {
                        let (txt, color) = match res.outcome {
                            Outcome::Ok => (
                                format!("Last operation: {} succeeded", res.kind.name()),
                                SUCCESS,
                            ),
                            Outcome::Failed => (
                                format!("Last operation: {} failed", res.kind.name()),
                                ERROR,
                            ),
                            Outcome::Cancelled => (
                                format!("Last operation: {} cancelled", res.kind.name()),
                                WARN,
                            ),
                        };
                        theme::pill(ui, &txt, color);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::secondary_button(ui, "Clear").clicked() {
                            self.lines.clear();
                        }
                        if theme::secondary_button(ui, "Copy").clicked() {
                            let all = self.terminal_text();
                            ui.ctx().copy_text(all);
                        }
                        if let Some(job) = &self.job {
                            if job.is_cancellable() && !job.cancel_requested {
                                if theme::danger_button(ui, "Cancel").clicked() {
                                    cancel_from_terminal = true;
                                }
                            }
                        }
                        ui.checkbox(
                            &mut self.auto_scroll,
                            RichText::new("Auto-scroll").size(12.0).color(MUTED),
                        );
                    });
                });
                ui.add_space(4.0);

                egui::Frame::new()
                    .fill(TERM_BG)
                    .stroke(Stroke::new(1.0, CARD_BORDER))
                    .corner_radius(12)
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        let avail = ui.available_height().max(40.0);
                        egui::ScrollArea::vertical()
                            .id_salt("terminal_scroll")
                            .auto_shrink([false, false])
                            .max_height(avail)
                            .stick_to_bottom(self.auto_scroll)
                            .show(ui, |ui| {
                                ui.set_min_height((avail - 4.0).max(0.0));
                                if self.lines.is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(
                                                "The terminal is empty. Start a build or a flash to see the output.",
                                            )
                                            .size(12.5)
                                            .color(DIM),
                                        )
                                        .selectable(false),
                                    );
                                }
                                for line in &self.lines {
                                    let color = line.level.color();
                                    let text = format!("{}{}", line.level.prefix(), line.text);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 7.0;
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&line.time)
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(DIM),
                                            )
                                            .selectable(false)
                                            .extend(),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(text)
                                                    .monospace()
                                                    .size(12.5)
                                                    .color(color),
                                            )
                                            .wrap(),
                                        );
                                    });
                                }
                            });
                    });
            });

        if cancel_from_terminal {
            self.cancel_job();
        }
    }

    // ---- UI: central content ----------------------------------------------

    fn central(&mut self, ui: &mut Ui) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(22, 8)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("central_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.card_source(ui);
                        ui.add_space(6.0);
                        self.card_device(ui);
                    });
            });
    }

    fn card_source(&mut self, ui: &mut Ui) {
        let busy = self.job.is_some();
        let building = self
            .job
            .as_ref()
            .map(|j| j.kind == JobKind::Build)
            .unwrap_or(false);
        let project_valid = self.project_name.is_some() && self.project_problem.is_none();
        let use_bin = self.use_bin;
        let bin_state = validate_bin(&self.bin_path);
        let offset_ok = parse_offset(&self.bin_offset).is_some();

        let mut do_build = false;
        let mut do_cancel = false;
        let mut pick_clicked = false;
        let mut switch_to: Option<bool> = None;
        let mut dir = self.project_dir.clone();
        let mut dir_changed = false;
        let mut bin = self.bin_path.clone();
        let mut bin_changed = false;
        let mut offset_txt = self.bin_offset.clone();
        let mut offset_changed = false;

        let name = self.project_name.clone();
        let problem = self.project_problem.clone();

        // Where the .bin picker should start.
        let probe = util::expand_tilde(&self.bin_path);
        let bin_start: PathBuf = match probe.parent().filter(|p| p.is_dir()) {
            Some(parent) => parent.to_path_buf(),
            None => {
                let proj = util::expand_tilde(&self.project_dir);
                if proj.is_dir() {
                    proj
                } else {
                    util::home_dir().unwrap_or_else(|| PathBuf::from("."))
                }
            }
        };

        theme::card_with_header(
            ui,
            "1",
            "Firmware source",
            |ui| {
                if use_bin {
                    // Prebuilt .bin mode: no compile action, only the mode selector.
                } else if building {
                    if theme::danger_button(ui, "Cancel").clicked() {
                        do_cancel = true;
                    }
                    ui.add(egui::Spinner::new().size(15.0).color(ACCENT));
                    theme::pill(ui, "Building", ACCENT);
                } else if theme::primary_button(ui, "Compile", !busy && project_valid).clicked() {
                    do_build = true;
                }
                ui.add_space(4.0);
                // Source mode selector (right-to-left layout: added in reverse order).
                if theme::segment_button(ui, "Prebuilt .bin", use_bin).clicked() && !use_bin {
                    switch_to = Some(true);
                }
                if theme::segment_button(ui, "Build from source", !use_bin).clicked() && use_bin {
                    switch_to = Some(false);
                }
            },
            |ui| {
                if use_bin {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(RichText::new("Firmware file").size(12.5).color(MUTED))
                                .selectable(false),
                        );
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut bin)
                                .hint_text("e.g. ~/Downloads/firmware.bin")
                                .desired_width((ui.available_width() - 98.0).max(140.0))
                                .margin(Margin::symmetric(9, 6)),
                        );
                        if resp.changed() {
                            bin_changed = true;
                        }
                        if theme::secondary_button(ui, "Browse…").clicked() {
                            pick_clicked = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(RichText::new("Flash offset").size(12.5).color(MUTED))
                                .selectable(false),
                        );
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut offset_txt)
                                .hint_text("0x0")
                                .desired_width(110.0)
                                .margin(Margin::symmetric(9, 6)),
                        );
                        if resp.changed() {
                            offset_changed = true;
                        }
                        let (hint, color) = if offset_ok {
                            (
                                "0x0 for merged images · 0x10000 for a standalone app .bin",
                                DIM,
                            )
                        } else {
                            (
                                "Offset must be a multiple of 4, in hex (0x…) or decimal",
                                WARN,
                            )
                        };
                        ui.add(
                            egui::Label::new(RichText::new(hint).size(11.5).color(color))
                                .selectable(false),
                        );
                    });
                    ui.horizontal_wrapped(|ui| match &bin_state {
                        BinState::Valid { size, path } => {
                            theme::pill(ui, "Firmware valid", SUCCESS);
                            let fname = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{fname} — {}", format_size(*size)))
                                        .size(12.5)
                                        .color(TEXT),
                                )
                                .selectable(false),
                            );
                        }
                        BinState::Problem(prob) => {
                            theme::pill(ui, "Attention", WARN);
                            ui.add(
                                egui::Label::new(RichText::new(prob.clone()).size(12.5).color(WARN))
                                    .selectable(false),
                            );
                        }
                        BinState::Empty => {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        "No firmware file selected. Choose a compiled .bin file or drop it onto this window. Flashing is done natively in the app (no Python, no esptool) and no compilation is run.",
                                    )
                                    .size(12.5)
                                    .color(MUTED),
                                )
                                .selectable(false),
                            );
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new("Project folder").size(12.5).color(MUTED),
                            )
                            .selectable(false),
                        );
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut dir)
                                .hint_text("e.g. ~/esp/my-project")
                                .desired_width((ui.available_width() - 98.0).max(140.0))
                                .margin(Margin::symmetric(9, 6)),
                        );
                        if resp.changed() {
                            dir_changed = true;
                        }
                        if theme::secondary_button(ui, "Browse…").clicked() {
                            pick_clicked = true;
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if project_valid {
                            theme::pill(ui, "Project valid", SUCCESS);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{} — ready to build",
                                        name.clone().unwrap_or_default()
                                    ))
                                    .size(12.5)
                                    .color(TEXT),
                                )
                                .selectable(false),
                            );
                        } else if let Some(prob) = &problem {
                            theme::pill(ui, "Attention", WARN);
                            ui.add(
                                egui::Label::new(RichText::new(prob.clone()).size(12.5).color(WARN))
                                    .selectable(false),
                            );
                        } else {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        "No project selected. Choose the folder that contains CMakeLists.txt, or switch to «Prebuilt .bin».",
                                    )
                                    .size(12.5)
                                    .color(MUTED),
                                )
                                .selectable(false),
                            );
                        }
                    });
                }
            },
        );

        if let Some(to_bin) = switch_to {
            self.set_use_bin(to_bin);
        }
        if dir_changed {
            self.project_dir = dir;
            self.validate_project(false);
        }
        if bin_changed {
            self.bin_path = bin;
            self.save_config();
        }
        if offset_changed {
            self.bin_offset = offset_txt;
            self.save_config();
        }
        if pick_clicked {
            if self.use_bin {
                self.picker = Some(PathPicker::bin_file(&bin_start));
            } else {
                let p = util::expand_tilde(&self.project_dir);
                let start = if p.is_dir() {
                    p
                } else {
                    util::home_dir().unwrap_or_else(|| PathBuf::from("."))
                };
                self.picker = Some(PathPicker::folder(&start));
            }
        }
        if do_build {
            self.start_job(JobKind::Build);
        }
        if do_cancel {
            self.cancel_job();
        }
    }

    fn card_device(&mut self, ui: &mut Ui) {
        let mut scan_clicked = false;
        let mut clicked_port: Option<String> = None;
        let mut do_flash = false;
        let mut auto = self.auto_scan;
        let ports = self.ports.clone();
        let selected = self.selected_port.clone();
        let scan_error = self.scan_error.clone();
        let busy = self.job.is_some();
        let clickable = !busy;
        let flashing = self
            .job
            .as_ref()
            .map(|j| j.kind == JobKind::Flash)
            .unwrap_or(false);
        let last_scan = self.last_scan_time;

        let use_bin = self.use_bin;
        let project_ok = self.project_name.is_some() && self.project_problem.is_none();
        let build_ready = project_ok
            && util::expand_tilde(&self.project_dir)
                .join("build")
                .join("flasher_args.json")
                .is_file();
        let bin_state = validate_bin(&self.bin_path);
        let offset_val = parse_offset(&self.bin_offset);
        let bin_ok = matches!(bin_state, BinState::Valid { .. }) && offset_val.is_some();
        let source_ok = if use_bin { bin_ok } else { build_ready };
        let can_flash = !busy && source_ok && self.selected_port.is_some();
        let sel_port = self
            .selected_port
            .as_ref()
            .and_then(|name| self.ports.iter().find(|p| &p.name == name))
            .cloned();
        let bin_info = match &bin_state {
            BinState::Valid { size, path } => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                Some(format!(
                    "{name} · {} · offset {}",
                    format_size(*size),
                    offset_val
                        .map(format_offset)
                        .unwrap_or_else(|| "—".into())
                ))
            }
            _ => None,
        };
        let tip = if use_bin {
            "Native flash (espflash): writes the .bin at the chosen offset without compiling and without Python. Do not unplug the board while writing."
        } else {
            "Native flash (espflash): writes the images produced by Compile (build/flasher_args.json) without Python. Do not unplug the board while writing."
        };

        let compat_count = ports.iter().filter(|p| p.is_recommended()).count();
        let mut info = if ports.is_empty() {
            "no devices".to_string()
        } else {
            format!(
                "{} {} · {} compatible",
                ports.len(),
                plural(ports.len(), "port", "ports"),
                compat_count,
            )
        };
        if let Some(t) = last_scan {
            info.push_str(&format!(" · {}s ago", t.elapsed().as_secs()));
        }

        theme::card_with_header(
            ui,
            "2",
            "Device & flash",
            |ui| {
                if theme::secondary_button(ui, "Scan").clicked() {
                    scan_clicked = true;
                }
                ui.checkbox(&mut auto, RichText::new("Auto").size(12.0).color(MUTED));
                ui.add(
                    egui::Label::new(RichText::new(&info).size(11.0).color(DIM))
                        .selectable(false),
                );
            },
            |ui| {
                let avail_w = ui.available_width();
                let right_w = 312.0_f32.min((avail_w * 0.44).max(240.0));
                let left_w = (avail_w - right_w - 10.0).max(160.0);
                ui.horizontal_top(|ui| {
                    // Left: USB / serial ports
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(left_w);
                            if ports.is_empty() {
                                egui::Frame::new()
                                    .fill(ROW_BG)
                                    .stroke(Stroke::new(1.0, ROW_BORDER))
                                    .corner_radius(10)
                                    .inner_margin(Margin::symmetric(12, 11))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.set_min_height(92.0);
                                        let (text, color) = match &scan_error {
                                            Some(e) => (format!("Port scan error: {e}"), ERROR),
                                            None => (
                                                "No device detected. Connect an ESP32 board over USB: it will be detected automatically.".to_string(),
                                                MUTED,
                                            ),
                                        };
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(text).size(12.5).color(color),
                                            )
                                            .selectable(false)
                                            .wrap(),
                                        );
                                    });
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("ports_list")
                                    .max_height(170.0)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        for p in &ports {
                                            let is_sel =
                                                selected.as_deref() == Some(p.name.as_str());
                                            let resp = port_row(ui, p, is_sel);
                                            if clickable && resp.clicked() {
                                                clicked_port = Some(p.name.clone());
                                            }
                                        }
                                    });
                            }
                        },
                    );

                    // Right: flash to device (section 3)
                    ui.allocate_ui_with_layout(
                        egui::vec2(right_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(right_w);
                            egui::Frame::new()
                                .fill(ROW_BG)
                                .stroke(Stroke::new(1.0, ROW_BORDER))
                                .corner_radius(10)
                                .inner_margin(Margin::symmetric(12, 9))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 4.0;

                                    ui.horizontal(|ui| {
                                        theme::step_badge(ui, "3");
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new("Flash to device")
                                                    .size(13.5)
                                                    .strong()
                                                    .color(TEXT),
                                            )
                                            .selectable(false),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if flashing {
                                                    ui.add(
                                                        egui::Spinner::new()
                                                            .size(14.0)
                                                            .color(ACCENT),
                                                    );
                                                    theme::pill(ui, "Flashing", ACCENT);
                                                } else if theme::primary_button(
                                                    ui, "Flash", can_flash,
                                                )
                                                .on_hover_text(tip)
                                                .on_disabled_hover_text(tip)
                                                .clicked()
                                                {
                                                    do_flash = true;
                                                }
                                            },
                                        );
                                    });

                                    ui.horizontal_wrapped(|ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new("Target:").size(12.5).color(MUTED),
                                            )
                                            .selectable(false),
                                        );
                                        match &sel_port {
                                            Some(p) => {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&p.name)
                                                            .size(13.0)
                                                            .strong()
                                                            .color(TEXT),
                                                    )
                                                    .selectable(false),
                                                );
                                                match p.compat() {
                                                    Compat::Espressif => theme::pill(
                                                        ui,
                                                        p.compat().badge(),
                                                        ACCENT,
                                                    ),
                                                    Compat::Bridge(_) => theme::pill(
                                                        ui,
                                                        p.compat().badge(),
                                                        SUCCESS,
                                                    ),
                                                    _ => theme::pill(
                                                        ui,
                                                        "non-USB / unverified port",
                                                        WARN,
                                                    ),
                                                }
                                            }
                                            None => small_warning(ui, "no device selected (step 2)"),
                                        }
                                    });

                                    if use_bin {
                                        if let Some(txt) = &bin_info {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(txt).size(11.5).color(MUTED),
                                                )
                                                .selectable(false)
                                                .truncate(),
                                            );
                                        }
                                    }

                                    if use_bin {
                                        match (&bin_state, offset_val) {
                                            (BinState::Problem(prob), _) => {
                                                small_warning(ui, prob);
                                            }
                                            (BinState::Empty, _) => {
                                                small_warning(
                                                    ui,
                                                    "Select a firmware file in step 1.",
                                                );
                                            }
                                            (BinState::Valid { .. }, None) => {
                                                small_warning(
                                                    ui,
                                                    "Fix the flash offset in step 1 (multiple of 4, e.g. 0x0 or 0x10000).",
                                                );
                                            }
                                            (BinState::Valid { .. }, Some(_)) => {
                                                if let Some(p) = &sel_port {
                                                    if !p.is_recommended() {
                                                        non_recommended_warning(ui);
                                                    }
                                                }
                                            }
                                        }
                                    } else if !project_ok {
                                        small_warning(
                                            ui,
                                            "Select a valid project in step 1 first.",
                                        );
                                    } else if !build_ready {
                                        small_warning(
                                            ui,
                                            "No build output yet: press Compile in step 1 first. Flashing is native (espflash) and needs no Python.",
                                        );
                                    } else if let Some(p) = &sel_port {
                                        if !p.is_recommended() {
                                            non_recommended_warning(ui);
                                        }
                                    }
                                });
                        },
                    );
                });
            },
        );

        if let Some(name) = clicked_port {
            self.selected_port = Some(name);
        }
        if scan_clicked {
            self.scan_ports(true);
        }
        if auto != self.auto_scan {
            self.auto_scan = auto;
            self.save_config();
        }
        if do_flash {
            self.start_job(JobKind::Flash);
        }
    }

    // ---- UI: windows ------------------------------------------------------

    fn picker_window(&mut self, ctx: &egui::Context) {
        if self.picker.is_none() {
            return;
        }
        let (chosen, still_open, kind) = {
            let picker = self.picker.as_mut().expect("picker present");
            let chosen = picker.show(ctx);
            (chosen, picker.is_open(), picker.kind())
        };
        if let Some(path) = chosen {
            self.picker = None;
            let text = path.display().to_string();
            match kind {
                PickKind::Folder => self.set_project(text),
                PickKind::BinFile => self.set_bin_file(text),
            }
        } else if !still_open {
            self.picker = None;
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut open = true;
        let mut detect = false;
        let mut close = false;
        let mut view_terms = false;
        let mut check_update = false;
        let mut install_update = false;
        let auto_update_before = self.auto_update;
        let update_api_before = self.update_api.clone();
        let mut reset_update_api = false;

        egui::Window::new(RichText::new("Settings").strong().size(16.0))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(620.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, CARD_BORDER))
                    .corner_radius(14)
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("settings_scroll")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .max_height((ctx.content_rect().height() - 190.0).max(180.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "ESP-IDF paths for compiling from source. Leave empty for automatic detection. Flashing uses built-in espflash (no Python, no esptool).",
                        )
                        .size(12.5)
                        .color(MUTED),
                    )
                    .selectable(false),
                );
                ui.add_space(6.0);
                ui.columns(2, |cols| {
                    cols[0].add(
                        egui::Label::new(
                            RichText::new("ESP-IDF path").size(12.0).color(MUTED),
                        )
                        .selectable(false),
                    );
                    cols[0].add(
                        egui::TextEdit::singleline(&mut self.idf_path)
                            .hint_text("automatic: IDF_PATH, ~/esp/esp-idf, …")
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10, 8)),
                    );
                    cols[1]
                        .add(
                            egui::Label::new(
                                RichText::new("Python environment").size(12.0).color(MUTED),
                            )
                            .selectable(false),
                        )
                        .on_hover_text("IDF_PYTHON_ENV_PATH");
                    cols[1].add(
                        egui::TextEdit::singleline(&mut self.python_env)
                            .hint_text("automatic: ~/.espressif/python_env/…")
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10, 8)),
                    );
                });
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(ROW_BG)
                    .stroke(Stroke::new(1.0, ROW_BORDER))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        match (&self.env.export_script, &self.env.idf_path) {
                            (Some(script), Some(idf)) => {
                                ui.horizontal_wrapped(|ui| {
                                    theme::pill(ui, "Found", SUCCESS);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!(
                                                "ESP-IDF {} — {}",
                                                self.env
                                                    .version
                                                    .clone()
                                                    .unwrap_or_else(|| "unknown version".into()),
                                                idf.display()
                                            ))
                                            .size(12.5)
                                            .color(TEXT),
                                        )
                                        .selectable(false),
                                    );
                                });
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("ESP-IDF export script: {}", script.display()))
                                            .size(11.5)
                                            .color(MUTED),
                                    )
                                    .selectable(false),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(match &self.env.python_env {
                                            Some(p) => format!("Python environment: {}", p.display()),
                                            None => "Python environment: export.sh default".into(),
                                        })
                                        .size(11.5)
                                        .color(MUTED),
                                    )
                                    .selectable(false),
                                );
                            }
                            _ => {
                                ui.horizontal_wrapped(|ui| {
                                    theme::pill(ui, "Not found", ERROR);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(
                                                self.env.note.clone().unwrap_or_default(),
                                            )
                                            .size(12.5)
                                            .color(ERROR),
                                        )
                                        .selectable(false),
                                    );
                                });
                            }
                        }
                    });
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(ROW_BG)
                    .stroke(Stroke::new(1.0, ROW_BORDER))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new("Updates").size(13.0).strong().color(TEXT),
                                )
                                .selectable(false),
                            );
                            theme::pill(ui, &format!("v{}", updater::VERSION), ACCENT);
                            let busy_update = matches!(
                                self.update,
                                UpdateState::Checking | UpdateState::Downloading { .. }
                            );
                            if theme::secondary_button(ui, "Check now").clicked() && !busy_update
                            {
                                check_update = true;
                            }
                            if let UpdateState::Available(_) = &self.update {
                                if theme::primary_button(ui, "Install update", true).clicked() {
                                    install_update = true;
                                }
                            }
                        });
                        ui.add(
                            egui::Label::new(
                                RichText::new(match &self.update {
                                    UpdateState::Idle => {
                                        "Not checked yet. Updates come from GitHub Releases.".to_string()
                                    }
                                    UpdateState::Checking => "Checking for updates…".to_string(),
                                    UpdateState::UpToDate { version } => {
                                        format!("You have the latest version (v{version}).")
                                    }
                                    UpdateState::Available(rel) => {
                                        let asset = rel
                                            .asset_name
                                            .clone()
                                            .unwrap_or_else(|| "no compatible asset".into());
                                        format!(
                                            "Version v{} is available ({}).",
                                            rel.version, asset
                                        )
                                    }
                                    UpdateState::Downloading { release, received, total } => {
                                        let pct = total
                                            .filter(|t| *t > 0)
                                            .map(|t| format!(" — {}%", received * 100 / t))
                                            .unwrap_or_default();
                                        format!(
                                            "Downloading v{}: {}{}",
                                            release.version,
                                            format_size(*received),
                                            pct
                                        )
                                    }
                                    UpdateState::Installed { version, path } => {
                                        format!(
                                            "Version v{version} installed to {}. Restart the app to use it.",
                                            path.display()
                                        )
                                    }
                                    UpdateState::Error(e) => format!("Update error: {e}"),
                                })
                                .size(11.5)
                                .color(match &self.update {
                                    UpdateState::Error(_) => ERROR,
                                    UpdateState::Installed { .. } => SUCCESS,
                                    _ => MUTED,
                                }),
                            )
                            .selectable(false)
                            .wrap(),
                        );
                        ui.checkbox(
                            &mut self.auto_update,
                            RichText::new("Check for updates automatically at startup")
                                .size(11.5)
                                .color(MUTED),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new("Update feed URL").size(11.5).color(MUTED),
                                )
                                .selectable(false),
                            )
                            .on_hover_text(
                                "Optional JSON release feed; leave empty for the default GitHub Releases endpoint.",
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.update_api)
                                    .hint_text(updater::DEFAULT_API_URL)
                                    .desired_width(ui.available_width() - 96.0)
                                    .margin(Margin::symmetric(10, 6)),
                            );
                            if theme::secondary_button(ui, "Use default").clicked() {
                                reset_update_api = true;
                            }
                        });
                        if reset_update_api {
                            self.update_api.clear();
                        }
                        let env_override = std::env::var("IFLASH_UPDATE_API")
                            .ok()
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty());
                        let effective =
                            updater::resolve_api_url(env_override.as_deref(), &self.update_api);
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("Active update feed: {effective}"))
                                    .size(10.5)
                                    .color(MUTED),
                            )
                            .selectable(false)
                            .wrap(),
                        );
                        if let Some(env_url) = env_override {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "IFLASH_UPDATE_API is set and overrides this field: {env_url}"
                                    ))
                                    .size(10.5)
                                    .color(WARN),
                                )
                                .selectable(false)
                                .wrap(),
                            );
                        }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, "Detect now", true).clicked() {
                        detect = true;
                    }
                    if theme::secondary_button(ui, "Close").clicked() {
                        close = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::secondary_button(ui, "Terms & License").clicked() {
                            view_terms = true;
                        }
                    });
                });
            });

        if detect {
            self.env = EspEnv::detect(&self.idf_path, &self.python_env);
            self.push(Level::App, "Detecting ESP-IDF environment…".into());
            self.log_env();
            self.save_config();
        }
        if close {
            open = false;
        }
        if view_terms {
            self.terms = Some(TermsMode::View);
        }
        if auto_update_before != self.auto_update || update_api_before != self.update_api {
            self.save_config();
        }
        if check_update {
            self.spawn_update_check(true);
        }
        if install_update {
            if let UpdateState::Available(rel) = self.update.clone() {
                self.start_update_install(rel);
            }
        }
        self.show_settings = open;
    }

    fn history_window(&mut self, ctx: &egui::Context) {
        if !self.show_history {
            return;
        }
        let mut open = true;
        let mut clear = false;
        let mut close = false;
        let entries = self.history.clone();
        let builds = entries
            .iter()
            .filter(|e| e.kind == HistoryKind::Build)
            .count();
        let bin_flashes = entries
            .iter()
            .filter(|e| e.kind == HistoryKind::FlashBin)
            .count();
        let failures = entries
            .iter()
            .filter(|e| e.outcome != HistoryOutcome::Success)
            .count();

        egui::Window::new(RichText::new("History").strong().size(16.0))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(720.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, CARD_BORDER))
                    .corner_radius(14)
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_min_width(700.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Builds run and firmware written to devices on this computer, newest first.",
                        )
                        .size(12.5)
                        .color(MUTED),
                    )
                    .selectable(false),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    theme::pill(ui, &format!("{} builds", builds), ACCENT);
                    theme::pill(ui, &format!("{} .bin flashes", bin_flashes), INFO);
                    if failures > 0 {
                        theme::pill(ui, &format!("{failures} failed/cancelled"), WARN);
                    } else {
                        theme::pill(ui, "no failures", SUCCESS);
                    }
                });
                ui.add_space(6.0);
                if entries.is_empty() {
                    egui::Frame::new()
                        .fill(ROW_BG)
                        .stroke(Stroke::new(1.0, ROW_BORDER))
                        .corner_radius(10)
                        .inner_margin(Margin::symmetric(12, 16))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        "No builds or flashes recorded yet. Compile a project or flash a .bin file and the result will appear here.",
                                    )
                                    .size(12.5)
                                    .color(MUTED),
                                )
                                .selectable(false)
                                .wrap(),
                            );
                        });
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("history_scroll")
                        .max_height(330.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 5.0;
                            for entry in &entries {
                                history_row(ui, entry);
                            }
                        });
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if theme::danger_button(ui, "Clear history").clicked() && !entries.is_empty() {
                        clear = true;
                    }
                    if theme::secondary_button(ui, "Close").clicked() {
                        close = true;
                    }
                });
            });

        if clear {
            self.history.clear();
            match history::save(&self.history) {
                Ok(()) => self.push(Level::App, "History cleared.".into()),
                Err(e) => self.push(Level::Warn, format!("Could not clear history file: {e}")),
            }
        }
        if close {
            open = false;
        }
        self.show_history = open;
    }

    fn terms_modal(&mut self, ctx: &egui::Context) {
        let Some(mode) = self.terms else {
            return;
        };
        let mut checked = self.terms_checked;
        let mut accepted = false;
        let mut close = false;
        let mut quit = false;
        let max_text_h = (ctx.content_rect().height() - 205.0).clamp(160.0, 385.0);

        egui::Modal::new(egui::Id::unique("iflash-esp-studio.terms_modal"))
            .backdrop_color(Color32::from_black_alpha(205))
            .frame(
                egui::Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, CARD_BORDER))
                    .corner_radius(14)
                    .inner_margin(Margin::same(22)),
            )
            .show(ctx, |ui| {
                ui.set_width(640.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        draw_logo(ui);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add(
                                egui::Label::new(
                                    RichText::new("Terms of Use & Disclaimer")
                                        .size(17.0)
                                        .strong()
                                        .color(TEXT),
                                )
                                .selectable(false),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new("iFlash ESP Studio · Dev by Maze404 & Opencode · MIT License")
                                        .size(11.5)
                                        .color(MUTED),
                                )
                                .selectable(false),
                            );
                        });
                    });
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .id_salt("terms_scroll")
                        .max_height(max_text_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 5.0;
                            for (i, (heading, body)) in TERMS.iter().enumerate() {
                                if i > 0 {
                                    ui.add_space(5.0);
                                }
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(*heading).size(12.5).strong().color(ACCENT),
                                    )
                                    .selectable(false)
                                    .extend(),
                                );
                                ui.add(
                                    egui::Label::new(RichText::new(*body).size(12.0).color(OUT_TEXT))
                                        .wrap(),
                                );
                            }
                        });
                    ui.add_space(8.0);
                    if mode == TermsMode::Accept {
                        ui.checkbox(
                            &mut checked,
                            RichText::new(
                                "I have read and understood the Terms of Use and Disclaimer above.",
                            )
                            .size(12.5)
                            .color(TEXT),
                        );
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            if theme::primary_button(ui, "I understand and accept", checked).clicked() {
                                accepted = true;
                            }
                            if theme::secondary_button(ui, "Quit").clicked() {
                                quit = true;
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            if theme::secondary_button(ui, "Close").clicked() {
                                close = true;
                            }
                        });
                    }
                });
            });

        if accepted {
            self.terms = None;
            self.terms_checked = false;
            self.terms_accepted = true;
            self.save_config();
            self.push(Level::App, "Terms of Use accepted.".into());
        } else {
            self.terms_checked = checked;
            if close {
                self.terms = None;
            } else if quit {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events();
        self.drain_update_events();
        self.handle_dropped_files(&ctx);

        if self.auto_scan {
            let due = self
                .last_scan_time
                .map(|t| t.elapsed() >= SCAN_INTERVAL)
                .unwrap_or(true);
            if due {
                self.scan_ports(false);
            }
        }
        if matches!(
            self.update,
            UpdateState::Checking | UpdateState::Downloading { .. }
        ) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if self.auto_scan {
            // Keep checking the ports periodically even without user input.
            ctx.request_repaint_after(SCAN_INTERVAL);
        }

        // The terminal panel is created after the window has reached its final
        // size, so its initial height is proportional to the screen.
        if self.terminal_default.is_none() && ctx.cumulative_pass_nr() >= 2 {
            let h = ctx.content_rect().height();
            self.terminal_default = Some((h * 0.26).clamp(130.0, 320.0));
        }

        self.header(ui);
        if let Some(terminal_h) = self.terminal_default {
            self.terminal_panel(ui, terminal_h);
        }
        self.central(ui);
        if self.terminal_default.is_none() {
            ctx.request_repaint();
        }
        self.picker_window(&ctx);
        self.settings_window(&ctx);
        self.history_window(&ctx);
        self.terms_modal(&ctx);
    }

}

// ---- Detail drawing --------------------------------------------------------

fn history_row(ui: &mut Ui, entry: &HistoryEntry) {
    let kind_color = match entry.kind {
        HistoryKind::Build => ACCENT,
        HistoryKind::FlashBin => INFO,
        HistoryKind::FlashImages => ACCENT,
    };
    let outcome_color = match entry.outcome {
        HistoryOutcome::Success => SUCCESS,
        HistoryOutcome::Failed => ERROR,
        HistoryOutcome::Cancelled => WARN,
    };
    egui::Frame::new()
        .fill(ROW_BG)
        .stroke(Stroke::new(1.0, ROW_BORDER))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                theme::pill(ui, entry.kind.label(), kind_color);
                ui.add(
                    egui::Label::new(
                        RichText::new(entry.time_text())
                            .monospace()
                            .size(11.0)
                            .color(MUTED),
                    )
                    .selectable(false),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::pill(ui, entry.outcome.label(), outcome_color);
                    ui.add(
                        egui::Label::new(
                            RichText::new(entry.duration_text()).size(11.0).color(DIM),
                        )
                        .selectable(false),
                    );
                });
            });
            ui.add(
                egui::Label::new(RichText::new(&entry.detail).size(12.5).strong().color(TEXT))
                    .selectable(false)
                    .truncate(),
            );
            if !entry.target.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(&entry.target).size(11.0).color(MUTED))
                        .selectable(false)
                        .truncate(),
                );
            }
        });
}

fn small_warning(ui: &mut Ui, text: &str) {
    ui.add(
        egui::Label::new(RichText::new(text).size(11.5).color(WARN))
            .selectable(false)
            .wrap(),
    );
}

fn non_recommended_warning(ui: &mut Ui) {
    small_warning(
        ui,
        "The selected port does not look like an ESP32 device: flashing may fail.",
    );
}

fn draw_logo(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(9), ACCENT);
    let c = rect.center();
    let dark = Color32::from_rgb(6, 15, 30);
    let body = egui::Rect::from_center_size(c, egui::vec2(13.0, 13.0));
    p.rect_filled(body, CornerRadius::same(3), dark);
    let stroke = Stroke::new(1.8, dark);
    for off in [-4.0f32, 0.0, 4.0] {
        p.line_segment(
            [
                egui::pos2(c.x + off, body.top() - 3.5),
                egui::pos2(c.x + off, body.top()),
            ],
            stroke,
        );
        p.line_segment(
            [
                egui::pos2(c.x + off, body.bottom()),
                egui::pos2(c.x + off, body.bottom() + 3.5),
            ],
            stroke,
        );
        p.line_segment(
            [
                egui::pos2(body.left() - 3.5, c.y + off),
                egui::pos2(body.left(), c.y + off),
            ],
            stroke,
        );
        p.line_segment(
            [
                egui::pos2(body.right(), c.y + off),
                egui::pos2(body.right() + 3.5, c.y + off),
            ],
            stroke,
        );
    }
    p.rect_filled(
        egui::Rect::from_center_size(c, egui::vec2(4.5, 4.5)),
        CornerRadius::same(1),
        ACCENT,
    );
}

fn port_row(ui: &mut Ui, p: &PortInfo, selected: bool) -> egui::Response {
    let compat = p.compat();
    let badge_color = match compat {
        Compat::Espressif => ACCENT,
        Compat::Bridge(_) => SUCCESS,
        Compat::OtherUsb => INFO,
        Compat::NotUsb => MUTED,
    };
    let dot = if selected {
        ACCENT
    } else if p.is_recommended() {
        SUCCESS
    } else {
        DIM
    };
    let (resp, _) = theme::row_frame(ui, selected, |ui| {
        ui.horizontal(|ui| {
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(9.0, 16.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.5, dot);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&p.label).size(13.0).strong().color(TEXT),
                        )
                        .selectable(false)
                        .extend(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("· {}", p.title())).size(12.0).color(MUTED),
                        )
                        .selectable(false)
                        .truncate(),
                    );
                });
                ui.add(
                    egui::Label::new(RichText::new(p.details()).size(10.5).color(DIM))
                        .selectable(false)
                        .extend(),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                theme::pill(ui, compat.badge(), badge_color);
            });
        });
    });
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_project_name() {
        let cmake = "# comment\ncmake_minimum_required(VERSION 3.16)\ninclude($ENV{IDF_PATH}/tools/cmake/project.cmake)\nproject(\"mash-ink\")\n";
        assert_eq!(parse_project_name(cmake).as_deref(), Some("mash-ink"));
        assert_eq!(parse_project_name("project(my_app C)").as_deref(), Some("my_app"));
        assert_eq!(parse_project_name("add_project(foo)"), None);
    }

    #[test]
    fn classifies_output() {
        assert_eq!(classify(Stream::Out, "Project build complete."), Level::Ok);
        assert_eq!(classify(Stream::Err, "error: expected ';'"), Level::Error);
        assert_eq!(classify(Stream::Out, "warning: unused variable"), Level::Warn);
        assert_eq!(classify(Stream::Out, "Compiling main.c"), Level::Out);
        assert_eq!(classify(Stream::App, "error: fake"), Level::App);
    }

    #[test]
    fn hints_for_common_failures() {
        let lines = vec!["esptool: error: Could not open port /dev/ttyACM0".to_string()];
        assert!(failure_hint(&lines).unwrap().contains("dialout"));
        assert!(failure_hint(&["all good".to_string()]).is_none());
    }

    #[test]
    fn parses_flash_offsets() {
        assert_eq!(parse_offset("0x0"), Some(0));
        assert_eq!(parse_offset("0x10000"), Some(0x10000));
        assert_eq!(parse_offset(" 0X8000 "), Some(0x8000));
        assert_eq!(parse_offset("4096"), Some(4096));
        assert_eq!(parse_offset("0x1002"), None); // not a multiple of 4
        assert_eq!(parse_offset("0x"), None);
        assert_eq!(parse_offset("nope"), None);
        assert_eq!(parse_offset(""), None);
        assert_eq!(format_offset(0x10000), "0x10000");
    }

    #[test]
    fn validates_bin_files() {
        assert_eq!(validate_bin("   "), BinState::Empty);
        assert!(matches!(validate_bin("/definitely/not/here.bin"), BinState::Problem(p) if p.starts_with("File not found")));
        let dir = std::env::temp_dir().join("esp_flash_studio_test_bin");
        let _ = std::fs::create_dir_all(&dir);
        let txt = dir.join("firmware.txt");
        let _ = std::fs::write(&txt, b"hello");
        assert!(matches!(validate_bin(txt.to_str().unwrap()), BinState::Problem(p) if p.starts_with("Not a .bin")));
        let empty = dir.join("empty.bin");
        let _ = std::fs::write(&empty, b"");
        assert!(matches!(validate_bin(empty.to_str().unwrap()), BinState::Problem(p) if p.starts_with("File is empty")));
        let good = dir.join("app.BIN");
        let _ = std::fs::write(&good, vec![0xAAu8; 2048]);
        assert_eq!(
            validate_bin(good.to_str().unwrap()),
            BinState::Valid {
                size: 2048,
                path: good.clone()
            }
        );
        assert_eq!(format_size(2048), "2.0 KB");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
