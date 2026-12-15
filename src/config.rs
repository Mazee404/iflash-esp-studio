//! Minimal configuration persisted as key=value pairs.

use crate::util;

#[derive(Clone, Debug)]
pub struct Config {
    pub project_dir: String,
    pub idf_path: String,
    pub python_env: String,
    pub auto_scan: bool,
    pub terms_accepted: bool,
    pub use_bin: bool,
    pub bin_path: String,
    pub bin_offset: String,
    pub auto_update: bool,
    /// Optional custom update feed URL. Empty means the built-in default
    /// (still overridable with the `IFLASH_UPDATE_API` environment variable).
    pub update_api: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            project_dir: String::new(),
            idf_path: String::new(),
            python_env: String::new(),
            auto_scan: true,
            terms_accepted: false,
            use_bin: false,
            bin_path: String::new(),
            bin_offset: "0x0".to_string(),
            auto_update: true,
            update_api: String::new(),
        }
    }
}

pub fn load() -> Config {
    let mut cfg = Config::default();
    let Some(path) = util::config_path() else {
        return cfg;
    };
    // Migrate the configuration of older versions if the new file is missing.
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => {
            let Some(legacy) = util::legacy_config_path() else {
                return cfg;
            };
            let Ok(old) = std::fs::read_to_string(legacy) else {
                return cfg;
            };
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&path, &old);
            old
        }
    };
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim() {
            "project_dir" => cfg.project_dir = v.to_string(),
            "idf_path" => cfg.idf_path = v.to_string(),
            "python_env" => cfg.python_env = v.to_string(),
            "auto_scan" => cfg.auto_scan = v != "false",
            "terms_accepted" => cfg.terms_accepted = v == "true",
            "use_bin" => cfg.use_bin = v == "true",
            "bin_path" => cfg.bin_path = v.to_string(),
            "bin_offset" if !v.is_empty() => cfg.bin_offset = v.to_string(),
            "auto_update" => cfg.auto_update = v != "false",
            "update_api" => cfg.update_api = v.to_string(),
            _ => {}
        }
    }
    cfg
}

pub fn save(cfg: &Config) {
    let Some(path) = util::config_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text = format!(
        "project_dir={}\nidf_path={}\npython_env={}\nauto_scan={}\nterms_accepted={}\nuse_bin={}\nbin_path={}\nbin_offset={}\nauto_update={}\nupdate_api={}\n",
        cfg.project_dir.trim(),
        cfg.idf_path.trim(),
        cfg.python_env.trim(),
        cfg.auto_scan,
        cfg.terms_accepted,
        cfg.use_bin,
        cfg.bin_path.trim(),
        cfg.bin_offset.trim(),
        cfg.auto_update,
        cfg.update_api.trim(),
    );
    let _ = std::fs::write(path, text);
}
