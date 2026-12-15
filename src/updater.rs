//! Self-update support.
//!
//! Checks the latest GitHub release (or a compatible JSON release feed), compares
//! the version with the running one, downloads the matching AppImage/binary and
//! atomically replaces the current executable. The update is applied on the next
//! start.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_API_URL: &str =
    "https://api.github.com/repos/mazee404/iflash-esp-studio/releases/latest";
pub const USER_AGENT: &str = concat!("iFlash-ESP-Studio/", env!("CARGO_PKG_VERSION"));

/// Release information returned by the update check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// Version without the leading `v` (e.g. `0.3.0`).
    pub version: String,
    /// Original tag name (e.g. `v0.3.0`).
    pub tag: String,
    /// Release notes (markdown/plain text).
    pub notes: String,
    /// Release asset matching this platform, if any.
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    /// Web page of the release.
    pub page_url: String,
}

#[derive(Clone, Debug)]
pub enum UpdateEvent {
    /// Result of a check: `Ok(Some(release))` when a newer version exists.
    Checked(Result<Option<ReleaseInfo>, String>),
    Progress {
        received: u64,
        total: Option<u64>,
    },
    Installed(Result<PathBuf, String>),
}

/// Resolves the update feed URL. Precedence: `IFLASH_UPDATE_API` environment
/// variable, then the `update_api` value saved in Settings, then
/// [`DEFAULT_API_URL`].
pub fn resolve_api_url(env_value: Option<&str>, configured: &str) -> String {
    env_value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let configured = configured.trim();
            (!configured.is_empty()).then_some(configured)
        })
        .unwrap_or(DEFAULT_API_URL)
        .to_string()
}

/// Update feed URL for the given configured override. `IFLASH_UPDATE_API`
/// takes precedence over the value saved in Settings.
pub fn api_url_with(configured: &str) -> String {
    let env_value = std::env::var("IFLASH_UPDATE_API").ok();
    resolve_api_url(env_value.as_deref(), configured)
}

fn client(timeout: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(timeout)
        .http_status_as_error(true)
        .user_agent(USER_AGENT)
        .build()
        .into()
}

/// Parses a version string like `v1.2.3`, `1.2`, `1.2.3-beta` into a tuple.
pub fn parse_version(input: &str) -> Option<(u64, u64, u64)> {
    let s = input.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next().unwrap_or("0").parse().ok()?;
    let patch = it.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// Whether `remote` is newer than `current` (semantic numeric comparison).
pub fn is_newer(remote: &str, current: &str) -> bool {
    match (parse_version(remote), parse_version(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

fn arch_aliases() -> &'static [&'static str] {
    #[cfg(target_arch = "x86_64")]
    {
        &["x86_64", "amd64"]
    }
    #[cfg(target_arch = "aarch64")]
    {
        &["aarch64", "arm64"]
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        &[]
    }
}

/// Picks the best installable asset for the current platform.
/// Returns `(name, download_url)`.
pub fn select_asset(assets: &[(String, String)]) -> Option<(String, String)> {
    let arch = arch_aliases();
    let has_arch = |name: &str| {
        let lower = name.to_lowercase();
        arch.iter().any(|a| lower.contains(a))
    };
    #[cfg(target_os = "linux")]
    {
        if let Some((n, u)) = assets
            .iter()
            .find(|(n, _)| n.ends_with(".AppImage") && has_arch(n))
        {
            return Some((n.clone(), u.clone()));
        }
        if let Some((n, u)) = assets.iter().find(|(n, _)| n.ends_with(".AppImage")) {
            return Some((n.clone(), u.clone()));
        }
    }
    let _ = (arch, has_arch);
    // Raw executable for other platforms (e.g. `iflash-esp-studio-x86_64-linux`).
    assets
        .iter()
        .find(|(n, _)| {
            let lower = n.to_lowercase();
            has_arch(n)
                && !lower.ends_with(".tar.gz")
                && !lower.ends_with(".zip")
                && !lower.ends_with(".deb")
                && !lower.ends_with(".rpm")
                && !lower.ends_with(".AppImage")
                && !lower.ends_with(".sig")
        })
        .map(|(n, u)| (n.clone(), u.clone()))
}

/// Parses a GitHub Releases API (or compatible) JSON document.
/// Returns `Ok(Some(release))` only if the release is newer than [`VERSION`].
pub fn parse_release(json: &str) -> Result<Option<ReleaseInfo>, String> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| format!("Invalid update feed response: {e}"))?;
    let tag = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Update feed has no tag_name".to_string())?
        .to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if parse_version(&version).is_none() {
        return Err(format!("Unrecognised release tag: {tag}"));
    }
    if !is_newer(&version, VERSION) {
        return Ok(None);
    }
    let notes = value
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let page_url = value
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut assets: Vec<(String, String)> = Vec::new();
    if let Some(arr) = value.get("assets").and_then(|v| v.as_array()) {
        for a in arr {
            let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let url = a
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !name.is_empty() && !url.is_empty() {
                assets.push((name.to_string(), url.to_string()));
            }
        }
    }
    let (asset_name, asset_url) = match select_asset(&assets) {
        Some((n, u)) => (Some(n), Some(u)),
        None => (None, None),
    };
    Ok(Some(ReleaseInfo {
        version,
        tag,
        notes,
        asset_name,
        asset_url,
        page_url,
    }))
}

/// Performs the update check over the network against `url`.
pub fn check_url(url: &str) -> Result<Option<ReleaseInfo>, String> {
    let resp = client(Some(Duration::from_secs(15)))
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(404) => {
                "No published release found (HTTP 404).".to_string()
            }
            ureq::Error::StatusCode(code) => format!("Update server returned HTTP {code}."),
            other => format!("Update check failed: {other}"),
        })?;
    let body = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("Could not read update feed: {e}"))?;
    parse_release(&body)
}

/// Performs the update check using the given configured URL (or the
/// environment/default fallback).
pub fn check_with(configured: &str) -> Result<Option<ReleaseInfo>, String> {
    check_url(&api_url_with(configured))
}

/// Runs [`check_with`] on a background thread and reports through `tx`.
pub fn spawn_check_with(configured: String, tx: Sender<UpdateEvent>) {
    thread::spawn(move || {
        let result = check_with(&configured);
        let _ = tx.send(UpdateEvent::Checked(result));
    });
}

/// Path of the file to replace when installing an update: the AppImage itself
/// when running from one, otherwise the current executable.
pub fn install_target() -> Result<PathBuf, String> {
    if let Some(appimage) = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(appimage));
    }
    std::env::current_exe().map_err(|e| format!("Could not locate the running executable: {e}"))
}

fn download_and_replace(
    release: &ReleaseInfo,
    tx: &Sender<UpdateEvent>,
) -> Result<PathBuf, String> {
    let url = release
        .asset_url
        .as_deref()
        .ok_or_else(|| "No compatible update asset was found in the release.".to_string())?;
    let target = install_target()?;
    let dir = target
        .parent()
        .ok_or_else(|| format!("Invalid install path: {}", target.display()))?
        .to_path_buf();
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "iflash-esp-studio".into());
    let tmp_path = dir.join(format!(".{file_name}.update-{}", std::process::id()));

    let result = (|| -> Result<(), String> {
        let resp = client(Some(Duration::from_secs(900)))
            .get(url)
            .header("Accept", "application/octet-stream")
            .call()
            .map_err(|e| format!("Download failed: {e}"))?;
        let total = resp.body().content_length();
        let mut reader = resp.into_body().into_reader();
        let mut file = File::create(&tmp_path)
            .map_err(|e| format!("Could not create {}: {e}", tmp_path.display()))?;
        let mut buf = [0u8; 64 * 1024];
        let mut received: u64 = 0;
        let mut last_report = Instant::now() - Duration::from_secs(1);
        let _ = tx.send(UpdateEvent::Progress { received, total });
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("Download interrupted: {e}"))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])
                .map_err(|e| format!("Could not write update file: {e}"))?;
            received += n as u64;
            if last_report.elapsed() >= Duration::from_millis(150) {
                last_report = Instant::now();
                let _ = tx.send(UpdateEvent::Progress { received, total });
            }
        }
        file.flush()
            .map_err(|e| format!("Could not write update file: {e}"))?;
        file.sync_all().ok();
        drop(file);
        let _ = tx.send(UpdateEvent::Progress { received, total });
        if received == 0 {
            return Err("The downloaded update file is empty.".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("Could not mark the update as executable: {e}"))?;
        }
        fs::rename(&tmp_path, &target).map_err(|e| {
            format!(
                "Could not replace {}: {e}. Check that the file is writable.",
                target.display()
            )
        })?;
        Ok(())
    })();

    if let Err(e) = result {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(target)
}

/// Downloads and installs `release` on a background thread.
pub fn spawn_install(release: ReleaseInfo, tx: Sender<UpdateEvent>) {
    thread::spawn(move || {
        let result = download_and_replace(&release, &tx);
        let _ = tx.send(UpdateEvent::Installed(result));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.3.0", "0.2.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        assert!(!is_newer("garbage", "0.2.0"));
        assert_eq!(parse_version("v1.2.3-beta"), Some((1, 2, 3)));
        assert_eq!(parse_version("2.0"), Some((2, 0, 0)));
    }

    #[test]
    fn parses_release_feed_and_selects_appimage() {
        let json = r#"{
            "tag_name": "v9.9.9",
            "html_url": "https://example.invalid/release",
            "body": "Release notes",
            "assets": [
                {"name": "iflash-esp-studio-x86_64.AppImage", "browser_download_url": "https://example.invalid/linux"},
                {"name": "iflash-esp-studio-windows.exe", "browser_download_url": "https://example.invalid/win"}
            ]
        }"#;
        let rel = parse_release(json).unwrap().unwrap();
        assert_eq!(rel.version, "9.9.9");
        assert_eq!(rel.tag, "v9.9.9");
        assert_eq!(rel.notes, "Release notes");
        #[cfg(target_os = "linux")]
        {
            assert_eq!(
                rel.asset_url.as_deref(),
                Some("https://example.invalid/linux")
            );
        }
    }

    #[test]
    fn old_release_is_not_an_update() {
        let json = r#"{"tag_name": "v0.0.1", "assets": []}"#;
        assert_eq!(parse_release(json).unwrap(), None);
        assert!(parse_release("{}").is_err());
        assert!(parse_release("not json").is_err());
    }
    #[test]
    fn resolves_update_api_precedence() {
        assert_eq!(resolve_api_url(None, ""), DEFAULT_API_URL);
        assert_eq!(resolve_api_url(Some("  "), ""), DEFAULT_API_URL);
        assert_eq!(
            resolve_api_url(None, "  https://example.test/feed  "),
            "https://example.test/feed"
        );
        assert_eq!(
            resolve_api_url(Some(" https://env.test/feed "), "https://example.test/feed"),
            "https://env.test/feed"
        );
        assert_eq!(
            resolve_api_url(Some(""), "https://example.test/feed"),
            "https://example.test/feed"
        );
    }

}
