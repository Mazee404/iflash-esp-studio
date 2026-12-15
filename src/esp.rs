//! ESP-IDF environment: auto-detection and construction of the `idf.py build` command.
//! Flashing is done natively in-process with `espflash` (see `flash.rs`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::util;

#[derive(Clone, Debug, Default)]
pub struct EspEnv {
    pub idf_path: Option<PathBuf>,
    pub export_script: Option<PathBuf>,
    pub python_env: Option<PathBuf>,
    pub version: Option<String>,
    pub note: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Action {
    /// `idf.py build` (compile the project; needs the ESP-IDF Python environment).
    Build,
}

#[cfg(windows)]
const EXPORT_SCRIPT: &str = "export.bat";
#[cfg(not(windows))]
const EXPORT_SCRIPT: &str = "export.sh";

impl Action {
    /// Program and arguments executed once the ESP-IDF environment is loaded.
    fn program_and_args(&self) -> (String, Vec<String>) {
        match self {
            Action::Build => ("idf.py".into(), vec!["build".into()]),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Action::Build => "idf.py build".into(),
        }
    }
}

impl EspEnv {
    /// Detects ESP-IDF and the Python environment. If `idf_override` / `python_override`
    /// are filled in they are used verbatim, otherwise detection is automatic.
    pub fn detect(idf_override: &str, python_override: &str) -> Self {
        let mut env = EspEnv::default();
        env.idf_path = find_idf(idf_override);
        match &env.idf_path {
            Some(idf) => {
                let script = idf.join(EXPORT_SCRIPT);
                if script.is_file() {
                    env.export_script = Some(script);
                } else {
                    env.note = Some(format!(
                        "Environment script not found: {}",
                        script.display()
                    ));
                }
                env.version = idf_version(idf);
                env.python_env = find_python_env(python_override);
            }
            None => {
                env.note = Some(if idf_override.trim().is_empty() {
                    "ESP-IDF not found. Set its path in the Settings window.".into()
                } else {
                    format!("Invalid ESP-IDF path: {}", idf_override.trim())
                });
            }
        }
        env
    }

    pub fn is_ready(&self) -> bool {
        self.export_script.is_some()
    }
}

fn find_idf(ov: &str) -> Option<PathBuf> {
    let ov = ov.trim();
    if !ov.is_empty() {
        let p = util::expand_tilde(ov);
        return p.join(EXPORT_SCRIPT).is_file().then_some(p);
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("IDF_PATH").filter(|s| !s.is_empty()) {
        candidates.push(PathBuf::from(p));
    }
    if let Some(home) = util::home_dir() {
        candidates.push(home.join("esp").join("esp-idf"));
        candidates.push(home.join("esp-idf"));
        candidates.push(home.join(".espressif").join("esp-idf"));
    }
    candidates.push(PathBuf::from("/opt/esp-idf"));
    candidates.push(PathBuf::from("/usr/local/esp-idf"));
    #[cfg(windows)]
    candidates.push(PathBuf::from("C:\\Espressif\\frameworks\\esp-idf"));
    candidates
        .into_iter()
        .find(|p| p.join(EXPORT_SCRIPT).is_file())
}

fn python_bin(env_dir: &Path) -> Option<PathBuf> {
    let cands: Vec<PathBuf> = if cfg!(windows) {
        vec![env_dir.join("Scripts").join("python.exe")]
    } else {
        vec![
            env_dir.join("bin").join("python"),
            env_dir.join("bin").join("python3"),
        ]
    };
    cands.into_iter().find(|p| p.is_file())
}

fn probe_python(env_dir: &Path) -> bool {
    let Some(py) = python_bin(env_dir) else {
        return false;
    };
    Command::new(py)
        .args(["-c", "import idf_component_manager, click"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn find_python_env(ov: &str) -> Option<PathBuf> {
    let ov = ov.trim();
    if !ov.is_empty() {
        let p = util::expand_tilde(ov);
        return python_bin(&p).map(|_| p);
    }
    if let Some(p) = std::env::var_os("IDF_PYTHON_ENV_PATH").filter(|s| !s.is_empty()) {
        let p = PathBuf::from(p);
        if python_bin(&p).is_some() {
            return Some(p);
        }
    }
    let home = util::home_dir()?;
    let root = home.join(".espressif").join("python_env");
    let rd = std::fs::read_dir(root).ok()?;
    let mut envs: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && python_bin(p).is_some())
        .collect();
    envs.sort();
    // Prefer a complete environment (with idf_component_manager and click
    // importable): avoids half-installed venvs that would make export.sh fail.
    if let Some(ok) = envs.iter().find(|e| probe_python(e)) {
        return Some(ok.clone());
    }
    envs.into_iter().next()
}

fn idf_version(idf: &Path) -> Option<String> {
    let text = std::fs::read_to_string(
        idf.join("tools").join("cmake").join("version.cmake"),
    )
    .ok()?;
    let get = |key: &str| -> Option<String> {
        text.lines().find_map(|l| {
            let rest = l.trim().strip_prefix("set(")?.strip_suffix(')')?;
            let mut it = rest.split_whitespace();
            if it.next()? == key {
                it.next().map(|v| v.trim_matches('"').to_string())
            } else {
                None
            }
        })
    };
    let major = get("IDF_VERSION_MAJOR")?;
    let minor = get("IDF_VERSION_MINOR")?;
    let patch = get("IDF_VERSION_PATCH").unwrap_or_default();
    if patch.is_empty() || patch == "0" {
        Some(format!("v{major}.{minor}"))
    } else {
        Some(format!("v{major}.{minor}.{patch}"))
    }
}

/// Builds the `Command` that runs the requested ESP-IDF action (currently
/// `idf.py build`) with the ESP-IDF environment loaded. The process starts in
/// its own session/process group so cancellation also terminates the children
/// (ninja, python, compiler...). Flashing does not use this path: it runs
/// natively in-process through `espflash` (see `flash.rs`).
pub fn build_command(env: &EspEnv, project: &Path, action: &Action) -> Result<Command, String> {
    let export = env
        .export_script
        .as_ref()
        .ok_or_else(|| {
            "ESP-IDF is not configured: open Settings and set its path.".to_string()
        })?;
    let (program, args) = action.program_and_args();

    let mut cmd = if cfg!(windows) {
        let quoted: Vec<String> = args
            .iter()
            .map(|a| format!("\"{}\"", a.replace('"', "")))
            .collect();
        let script = format!(
            "call \"{}\" && {} {}",
            export.display(),
            program,
            quoted.join(" ")
        );
        let mut c = Command::new("cmd");
        c.arg("/C").arg(script);
        c
    } else {
        // $1 = export.sh; the rest is the program to run with its arguments.
        // export.sh output is shown only if it fails.
        const SCRIPT: &str = r#". "$1" >/dev/null 2>&1 || { echo "Failed to load the ESP-IDF environment: $1"; . "$1"; exit 1; }; shift; exec "$@""#;
        let mut c = Command::new("bash");
        c.arg("-c").arg(SCRIPT).arg(util::APP_ID).arg(export).arg(&program);
        for a in &args {
            c.arg(a);
        }
        c
    };

    cmd.current_dir(project);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    if let Some(idf) = &env.idf_path {
        cmd.env("IDF_PATH", idf);
    }
    if let Some(py) = &env.python_env {
        cmd.env("IDF_PYTHON_ENV_PATH", py);
    }

    #[cfg(unix)]
    {
        // Minimal guaranteed PATH even when the app is launched from a menu/desktop entry.
        let path = std::env::var("PATH").unwrap_or_default();
        if !path.split(':').any(|p| p == "/usr/bin") {
            let base = if path.is_empty() {
                "/usr/local/bin:/usr/bin:/bin".to_string()
            } else {
                format!("{path}:/usr/local/bin:/usr/bin:/bin")
            };
            cmd.env("PATH", base);
        }
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_build_action() {
        let act = Action::Build;
        let (program, args) = act.program_and_args();
        assert_eq!(program, "idf.py");
        assert_eq!(args, vec!["build"]);
        assert_eq!(act.label(), "idf.py build");
    }

    #[test]
    fn passes_arguments_separately_to_bash() {
        let env = EspEnv {
            export_script: Some(PathBuf::from("/tmp/export.sh")),
            ..Default::default()
        };
        let cmd = build_command(&env, Path::new("/tmp/project"), &Action::Build).unwrap();
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert_eq!(args[0], "-c");
        assert!(args[1].contains("exec \"$@\""));
        assert_eq!(args[2], util::APP_ID);
        assert_eq!(&args[3..], &["/tmp/export.sh", "idf.py", "build"]);
    }

    #[test]
    fn requires_configured_environment() {
        let env = EspEnv::default();
        let err = build_command(&env, Path::new("/tmp/project"), &Action::Build).unwrap_err();
        assert!(err.contains("ESP-IDF"));
    }
}
