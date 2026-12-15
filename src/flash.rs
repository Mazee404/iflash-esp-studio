//! Native flashing with the `espflash` crate compiled into the binary.
//!
//! No Python and no `esptool` are needed to write firmware: the serial
//! connection, the flasher stub and verification are handled in-process.
//!
//! Two sources are supported:
//! - a prebuilt `.bin` file written at an arbitrary flash offset;
//! - the images of an ESP-IDF build (`build/flasher_args.json`), produced by
//!   the Compile step.

use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use espflash::connection::{Connection, ResetAfterOperation, ResetBeforeOperation};
use espflash::flasher::Flasher;
use espflash::image_format::Segment;
use espflash::target::ProgressCallbacks;
use serialport::{FlowControl, UsbPortInfo};

use crate::job::{self, Job, JobEvent, JobKind, Stream};

/// Serial baud rate used while writing flash memory.
const BAUD: u32 = 460_800;

#[derive(Clone, Debug)]
pub enum FlashRequest {
    /// Write a prebuilt `.bin` file at `offset` (no compilation).
    Bin {
        port: String,
        pid: Option<u16>,
        offset: u32,
        file: PathBuf,
    },
    /// Write the images produced by the last ESP-IDF build of `project_dir`.
    Project {
        port: String,
        project_dir: PathBuf,
        pid: Option<u16>,
    },
}

impl FlashRequest {
    pub fn label(&self) -> String {
        match self {
            FlashRequest::Bin {
                port, offset, file, ..
            } => {
                let name = file
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| file.display().to_string());
                format!("espflash write {name} at 0x{offset:x} on {port}")
            }
            FlashRequest::Project { port, .. } => {
                format!("espflash build images on {port}")
            }
        }
    }
}

fn emit(tx: &Sender<JobEvent>, stream: Stream, text: impl Into<String>) {
    let _ = tx.send(JobEvent::Line {
        stream,
        text: text.into(),
    });
}

/// Starts a native flash job on a background thread. Output and the final
/// result arrive on `tx` as normal [`JobEvent`]s.
pub fn spawn(request: FlashRequest, tx: Sender<JobEvent>) -> Job {
    job::spawn_background(JobKind::Flash, tx, move |tx| match run(request, tx) {
        Ok(()) => true,
        Err(err) => {
            emit(tx, Stream::Err, format!("error: {err}"));
            false
        }
    })
}

fn open_flasher(port: &str, pid: u16) -> Result<Flasher, String> {
    let serial = serialport::new(port, 115_200)
        .flow_control(FlowControl::None)
        .open_native()
        .map_err(|e| format!("Could not open serial port {port}: {e}"))?;
    let port_info = UsbPortInfo {
        vid: 0,
        pid,
        serial_number: None,
        manufacturer: None,
        product: None,
    };
    let connection = Connection::new(
        serial,
        port_info,
        ResetAfterOperation::HardReset,
        ResetBeforeOperation::DefaultReset,
        BAUD,
    );
    Flasher::connect(connection, true, true, false, None, Some(BAUD))
        .map_err(|e| format!("Could not connect to the device on {port}: {e}"))
}

fn run(request: FlashRequest, tx: &Sender<JobEvent>) -> Result<(), String> {
    match request {
        FlashRequest::Bin {
            port,
            pid,
            offset,
            file,
        } => {
            let data = fs::read(&file)
                .map_err(|e| format!("Could not read {}: {e}", file.display()))?;
            emit(
                tx,
                Stream::Out,
                format!("Opening {port} with native espflash ({BAUD} baud)…"),
            );
            let mut flasher = open_flasher(&port, pid.unwrap_or(0))?;
            emit(
                tx,
                Stream::Out,
                format!(
                    "Connected to {} — writing {} at 0x{offset:x}…",
                    flasher.chip(),
                    crate::util::format_size(data.len() as u64)
                ),
            );
            let mut progress = FlashProgress::new(tx.clone());
            flasher
                .write_bin_to_flash(offset, &data, &mut progress)
                .map_err(|e| format!("Flash failed: {e}"))?;
            emit(tx, Stream::Out, "Flash written and verified successfully.");
            Ok(())
        }
        FlashRequest::Project {
            port,
            pid,
            project_dir,
        } => {
            let build_dir = project_dir.join("build");
            let args_path = build_dir.join("flasher_args.json");
            if !args_path.is_file() {
                return Err(format!(
                    "No build output found ({} is missing). Press Compile first, then Flash.",
                    args_path.display()
                ));
            }
            let json = fs::read_to_string(&args_path)
                .map_err(|e| format!("Could not read {}: {e}", args_path.display()))?;
            let segments = parse_build_segments(&json, &build_dir)?;
            let total: u64 = segments.iter().map(|s| s.data.len() as u64).sum();
            emit(
                tx,
                Stream::Out,
                format!(
                    "Opening {port} with native espflash ({BAUD} baud)…"
                ),
            );
            let mut flasher = open_flasher(&port, pid.unwrap_or(0))?;
            emit(
                tx,
                Stream::Out,
                format!(
                    "Connected to {} — flashing {} image(s) from build/ ({})…",
                    flasher.chip(),
                    segments.len(),
                    crate::util::format_size(total)
                ),
            );
            let mut progress = FlashProgress::new(tx.clone());
            flasher
                .write_bins_to_flash(&segments, &mut progress)
                .map_err(|e| format!("Flash failed: {e}"))?;
            emit(tx, Stream::Out, "Flash written and verified successfully.");
            Ok(())
        }
    }
}

/// Reports flash progress to the terminal in ~10% steps (one line per step).
struct FlashProgress {
    tx: Sender<JobEvent>,
    total: usize,
    last_bucket: i32,
}

impl FlashProgress {
    fn new(tx: Sender<JobEvent>) -> Self {
        Self {
            tx,
            total: 0,
            last_bucket: -1,
        }
    }
}

impl ProgressCallbacks for FlashProgress {
    fn init(&mut self, addr: u32, total: usize) {
        self.total = total;
        self.last_bucket = -1;
        emit(
            &self.tx,
            Stream::Out,
            format!("Writing at 0x{addr:x}…"),
        );
    }

    fn update(&mut self, current: usize) {
        if self.total == 0 {
            return;
        }
        let pct = ((current as f64 * 100.0) / self.total as f64).floor() as i32;
        let pct = pct.clamp(0, 100);
        let bucket = pct / 10;
        if bucket > self.last_bucket {
            self.last_bucket = bucket;
            emit(
                &self.tx,
                Stream::Out,
                format!("  Writing… {pct}% ({current}/{} blocks)", self.total),
            );
        }
    }

    fn verifying(&mut self) {
        emit(&self.tx, Stream::Out, "Verifying flash contents…");
    }

    fn finish(&mut self, skipped: bool) {
        if skipped {
            emit(
                &self.tx,
                Stream::Out,
                "  Contents already up to date (checksum matches), skipped.",
            );
        }
    }
}

/// Parses a flash offset from `flasher_args.json` (hex `0x…` or decimal).
pub fn parse_addr(text: &str) -> Option<u32> {
    let s = text.trim();
    let (digits, radix) = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(hex) => (hex, 16),
        None => (s, 10),
    };
    if digits.is_empty() {
        return None;
    }
    u32::from_str_radix(digits, radix).ok()
}

/// Reads the `flash_files` map from an ESP-IDF `flasher_args.json` and loads
/// the referenced binaries relative to `build_dir`.
pub fn parse_build_segments(
    json: &str,
    build_dir: &Path,
) -> Result<Vec<Segment<'static>>, String> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| format!("Invalid build/flasher_args.json: {e}"))?;
    let files = value
        .get("flash_files")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "build/flasher_args.json has no \"flash_files\" section".to_string())?;
    let mut segments: Vec<Segment<'static>> = Vec::new();
    for (offset_txt, rel) in files {
        let addr = parse_addr(offset_txt)
            .ok_or_else(|| format!("Invalid flash offset in flasher_args.json: {offset_txt}"))?;
        let rel = rel
            .as_str()
            .ok_or_else(|| format!("Invalid file entry for offset {offset_txt}"))?;
        let path = build_dir.join(rel);
        let data = fs::read(&path)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        segments.push(Segment {
            addr,
            data: Cow::Owned(data),
        });
    }
    if segments.is_empty() {
        return Err("build/flasher_args.json lists no files to flash.".into());
    }
    segments.sort_by_key(|s| s.addr);
    Ok(segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_offsets() {
        assert_eq!(parse_addr("0x0"), Some(0));
        assert_eq!(parse_addr("0x8000"), Some(0x8000));
        assert_eq!(parse_addr("0X10000"), Some(0x10000));
        assert_eq!(parse_addr("4096"), Some(4096));
        assert_eq!(parse_addr(""), None);
        assert_eq!(parse_addr("0x"), None);
        assert_eq!(parse_addr("xyz"), None);
    }

    #[test]
    fn reports_missing_serial_port_without_panicking() {
        let err = run(
            FlashRequest::Bin {
                port: "/dev/iflash-no-such-port".into(),
                pid: Some(0x1001),
                offset: 0x10000,
                file: PathBuf::from("/dev/null"),
            },
            &std::sync::mpsc::channel().0,
        )
        .unwrap_err();
        assert!(err.contains("Could not open serial port"), "{err}");
    }

    #[test]
    fn reports_missing_build_output() {
        let err = run(
            FlashRequest::Project {
                port: "/dev/iflash-no-such-port".into(),
                project_dir: PathBuf::from("/tmp/iflash-no-such-project"),
                pid: None,
            },
            &std::sync::mpsc::channel().0,
        )
        .unwrap_err();
        assert!(err.contains("flasher_args.json"), "{err}");
    }

    #[test]
    fn parses_flasher_args_and_sorts_segments() {
        let dir = std::env::temp_dir().join(format!(
            "iflash_test_build_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bootloader")).unwrap();
        fs::create_dir_all(dir.join("partition_table")).unwrap();
        fs::write(dir.join("bootloader/bootloader.bin"), [1u8, 2, 3]).unwrap();
        fs::write(dir.join("partition_table/partition-table.bin"), [4u8, 5]).unwrap();
        fs::write(dir.join("app.bin"), [6u8, 7, 8, 9]).unwrap();
        let json = r#"{
            "flash_files": {
                "0x10000": "app.bin",
                "0x0": "bootloader/bootloader.bin",
                "0x8000": "partition_table/partition-table.bin"
            },
            "flash_settings": {"flash_mode": "dio", "flash_size": "8MB", "flash_freq": "80m"}
        }"#;
        let segs = parse_build_segments(json, &dir).unwrap();
        let addrs: Vec<u32> = segs.iter().map(|s| s.addr).collect();
        assert_eq!(addrs, vec![0x0, 0x8000, 0x10000]);
        assert_eq!(&segs[0].data[..], &[1, 2, 3]);
        assert_eq!(&segs[2].data[..], &[6, 7, 8, 9]);

        assert!(parse_build_segments("{}", &dir).is_err());
        assert!(parse_build_segments("not json", &dir).is_err());
        let missing = r#"{"flash_files": {"0x0": "nope.bin"}}"#;
        assert!(parse_build_segments(missing, &dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
