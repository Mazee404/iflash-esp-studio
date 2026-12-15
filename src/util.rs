//! Small helpers without external dependencies.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Application identifier (window app_id, config folder, desktop entry).
pub const APP_ID: &str = "iflash-esp-studio";
/// Human-readable application name.
pub const APP_NAME: &str = "iFlash ESP Studio";

pub fn home_dir() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
        return Some(PathBuf::from(h));
    }
    #[cfg(windows)]
    if let Some(p) = std::env::var_os("USERPROFILE").filter(|h| !h.is_empty()) {
        return Some(PathBuf::from(p));
    }
    None
}

/// Expands `~` and `~/...` into an absolute path.
pub fn expand_tilde(input: &str) -> PathBuf {
    let s = input.trim();
    if s == "~" {
        if let Some(h) = home_dir() {
            return h;
        }
    }
    if let Some(rest) = s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")) {
        if let Some(h) = home_dir() {
            return h.join(rest);
        }
    }
    PathBuf::from(s)
}

/// Current local time as HH:MM:SS.
pub fn now_hms() -> String {
    #[cfg(unix)]
    unsafe {
        let mut t = libc::time(std::ptr::null_mut());
        let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
        if !libc::localtime_r(&mut t, tm.as_mut_ptr()).is_null() {
            let tm = tm.assume_init();
            return format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec);
        }
    }
    #[cfg(windows)]
    unsafe {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        extern "system" {
            fn GetLocalTime(out: *mut SystemTime);
        }
        let mut st = std::mem::zeroed::<SystemTime>();
        GetLocalTime(&mut st);
        return format!("{:02}:{:02}:{:02}", st.hour, st.minute, st.second);
    }
    #[allow(unreachable_code)]
    {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let s = secs % 86_400;
        format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    }
}

fn config_base_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("APPDATA").filter(|v| !v.is_empty())?;
        Some(PathBuf::from(base))
    }
    #[cfg(target_os = "macos")]
    {
        let home = home_dir()?;
        Some(home.join("Library").join("Application Support"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|h| h.join(".config")))
    }
}

/// Path of the configuration file, following each platform's conventions.
pub fn config_path() -> Option<PathBuf> {
    Some(config_base_dir()?.join(APP_ID).join("config.txt"))
}

/// Path of the build/flash history file.
pub fn history_path() -> Option<PathBuf> {
    Some(config_base_dir()?.join(APP_ID).join("history.tsv"))
}

/// Configuration file used by older versions (before the rename to iFlash ESP Studio).
pub fn legacy_config_path() -> Option<PathBuf> {
    Some(config_base_dir()?.join("esp-flash-studio").join("config.txt"))
}

/// Human-readable size (B / KB / MB).
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= MB {
        format!("{:.2} MB", bytes as f64 / MB)
    } else if bytes as f64 >= KB {
        format!("{:.1} KB", bytes as f64 / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Formats a flash offset as lowercase hex with `0x` prefix.
pub fn format_offset(value: u32) -> String {
    format!("0x{value:x}")
}

/// Current Unix timestamp in seconds.
pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Formats a Unix timestamp as local `YYYY-MM-DD HH:MM:SS`.
pub fn format_datetime(secs: i64) -> String {
    #[cfg(unix)]
    unsafe {
        let t = secs as libc::time_t;
        let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
        if !libc::localtime_r(&t, tm.as_mut_ptr()).is_null() {
            let tm = tm.assume_init();
            return format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                tm.tm_year + 1900,
                tm.tm_mon + 1,
                tm.tm_mday,
                tm.tm_hour,
                tm.tm_min,
                tm.tm_sec
            );
        }
    }
    // Portable UTC fallback (used on non-Unix platforms).
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 146);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}
