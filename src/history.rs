//! Persistent history of completed builds and flashes.
//!
//! Entries are stored as a simple tab-separated file (`history.tsv`) in the
//! configuration directory, newest first, and capped to [`MAX_ENTRIES`].

use std::fs;
use std::path::Path;

use crate::util;

/// Maximum number of history entries kept on disk.
pub const MAX_ENTRIES: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryKind {
    Build,
    FlashBin,
    FlashImages,
}

impl HistoryKind {
    pub fn label(self) -> &'static str {
        match self {
            HistoryKind::Build => "Build",
            HistoryKind::FlashBin => "Flash .bin",
            HistoryKind::FlashImages => "Flash images",
        }
    }

    fn key(self) -> &'static str {
        match self {
            HistoryKind::Build => "build",
            HistoryKind::FlashBin => "flash_bin",
            HistoryKind::FlashImages => "flash_images",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        match key {
            "build" => Some(HistoryKind::Build),
            "flash_bin" => Some(HistoryKind::FlashBin),
            "flash_images" => Some(HistoryKind::FlashImages),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryOutcome {
    Success,
    Failed,
    Cancelled,
}

impl HistoryOutcome {
    pub fn label(self) -> &'static str {
        match self {
            HistoryOutcome::Success => "Success",
            HistoryOutcome::Failed => "Failed",
            HistoryOutcome::Cancelled => "Cancelled",
        }
    }

    fn key(self) -> &'static str {
        match self {
            HistoryOutcome::Success => "success",
            HistoryOutcome::Failed => "failed",
            HistoryOutcome::Cancelled => "cancelled",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        match key {
            "success" => Some(HistoryOutcome::Success),
            "failed" => Some(HistoryOutcome::Failed),
            "cancelled" => Some(HistoryOutcome::Cancelled),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Unix timestamp (seconds) of when the operation finished.
    pub timestamp: i64,
    pub kind: HistoryKind,
    /// Primary description: project name, or firmware file and offset.
    pub detail: String,
    /// Secondary information: project folder for builds, serial port for flashes.
    pub target: String,
    pub outcome: HistoryOutcome,
    pub duration_ms: u64,
}

impl HistoryEntry {
    pub fn time_text(&self) -> String {
        util::format_datetime(self.timestamp)
    }

    pub fn duration_text(&self) -> String {
        let secs = self.duration_ms as f64 / 1000.0;
        if secs >= 60.0 {
            format!("{}m {:02}s", (secs / 60.0) as u64, (secs % 60.0) as u64)
        } else {
            format!("{secs:.1}s")
        }
    }
}

fn clean_field(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\t' | '\n' | '\r' => ' ',
            _ => c,
        })
        .collect()
}

fn format_line(entry: &HistoryEntry) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}",
        entry.timestamp,
        entry.kind.key(),
        clean_field(&entry.detail),
        clean_field(&entry.target),
        entry.outcome.key(),
        entry.duration_ms
    )
}

fn parse_line(line: &str) -> Option<HistoryEntry> {
    let mut parts = line.split('\t');
    let timestamp = parts.next()?.trim().parse::<i64>().ok()?;
    let kind = HistoryKind::from_key(parts.next()?.trim())?;
    let detail = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let outcome = HistoryOutcome::from_key(parts.next()?.trim())?;
    let duration_ms = parts.next()?.trim().parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(HistoryEntry {
        timestamp,
        kind,
        detail,
        target,
        outcome,
        duration_ms,
    })
}

/// Parses a full `history.tsv` document (newest entries first).
pub fn parse(text: &str) -> Vec<HistoryEntry> {
    let mut entries: Vec<HistoryEntry> = text.lines().filter_map(parse_line).collect();
    entries.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    entries.truncate(MAX_ENTRIES);
    entries
}

/// Serialises history entries (newest first) into the TSV format.
pub fn serialize(entries: &[HistoryEntry]) -> String {
    let mut out = String::new();
    for entry in entries.iter().take(MAX_ENTRIES) {
        out.push_str(&format_line(entry));
        out.push('\n');
    }
    out
}

/// Loads the history file. Returns an empty list if the file does not exist.
pub fn load() -> Vec<HistoryEntry> {
    let Some(path) = util::history_path() else {
        return Vec::new();
    };
    load_from(&path)
}

pub fn load_from(path: &Path) -> Vec<HistoryEntry> {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(_) => Vec::new(),
    }
}

/// Saves the history file, creating its directory if needed.
pub fn save(entries: &[HistoryEntry]) -> Result<(), String> {
    let Some(path) = util::history_path() else {
        return Ok(());
    };
    save_to(&path, entries)
}

pub fn save_to(path: &Path, entries: &[HistoryEntry]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("tsv.tmp");
    fs::write(&tmp, serialize(entries))
        .map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    if fs::rename(&tmp, path).is_err() {
        // On Windows rename cannot overwrite an existing file.
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path)
            .map_err(|e| format!("Could not replace {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Inserts `entry` at the top of `entries` (newest first) and caps the list.
pub fn push_entry(entries: &mut Vec<HistoryEntry>, entry: HistoryEntry) {
    entries.insert(0, entry);
    entries.truncate(MAX_ENTRIES);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> HistoryEntry {
        HistoryEntry {
            timestamp: 1_765_000_000,
            kind: HistoryKind::FlashBin,
            detail: "pocketos.bin @ 0x10000".into(),
            target: "/dev/ttyACM0".into(),
            outcome: HistoryOutcome::Success,
            duration_ms: 2500,
        }
    }

    #[test]
    fn roundtrips_entries_and_sanitizes_fields() {
        let mut entry = sample();
        entry.detail = "line1\nline2\twith tab".into();
        let text = serialize(&[entry.clone()]);
        let parsed = parse(&text);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].kind, entry.kind);
        assert_eq!(parsed[0].outcome, entry.outcome);
        assert_eq!(parsed[0].detail, "line1 line2 with tab");
        assert_eq!(parsed[0].target, entry.target);
        assert_eq!(parsed[0].timestamp, entry.timestamp);
        assert_eq!(parsed[0].duration_ms, entry.duration_ms);
    }

    #[test]
    fn ignores_malformed_lines() {
        let good = format_line(&sample());
        let text = format!("bad line\n{good}\n\t\t\t\t\t\n123\tbuild\tx\ty\tsuccess\tnotnum\n");
        let parsed = parse(&text);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0], sample());
    }

    #[test]
    fn caps_and_sorts_entries() {
        let mut entries = Vec::new();
        for i in 0..(MAX_ENTRIES + 5) {
            let mut e = sample();
            e.timestamp = 1_000 + i as i64;
            push_entry(&mut entries, e);
        }
        assert_eq!(entries.len(), MAX_ENTRIES);
        assert_eq!(entries[0].timestamp, 1_000 + MAX_ENTRIES as i64 + 4);
        let reparsed = parse(&serialize(&entries));
        assert_eq!(reparsed.len(), MAX_ENTRIES);
        assert_eq!(reparsed[0].timestamp, entries[0].timestamp);
        assert!(reparsed.windows(2).all(|w| w[0].timestamp >= w[1].timestamp));
    }

    #[test]
    fn saves_and_loads_file() {
        let dir = std::env::temp_dir().join(format!("iflash_history_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("history.tsv");
        let entries = vec![sample()];
        save_to(&path, &entries).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded, entries);
        // Saving twice must overwrite cleanly.
        let mut second = sample();
        second.kind = HistoryKind::Build;
        second.outcome = HistoryOutcome::Failed;
        save_to(&path, &[second.clone()]).unwrap();
        assert_eq!(load_from(&path), vec![second]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn formats_time_and_duration() {
        let e = sample();
        assert_eq!(e.time_text().len(), 19);
        assert_eq!(e.duration_text(), "2.5s");
        let mut long = sample();
        long.duration_ms = 125_300;
        assert_eq!(long.duration_text(), "2m 05s");
    }
}
