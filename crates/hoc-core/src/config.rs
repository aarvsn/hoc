//! Global application configuration (`hoc.toml`) plus path helpers.
//!
//! The config directory is `%APPDATA%\Hoc` (`Roaming`), containing:
//!
//! ```text
//! hoc.toml              global settings (this file)
//! profiles/Default.toml the stock profile
//! profiles/<name>.toml  user profiles
//! ```
//!
//! On first run the files are created with defaults.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Root of `hoc.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// DSUDP server options.
    pub udp: UdpConfig,
    /// Logging verbosity.
    pub logging: LoggingConfig,
    /// Auto-profile bindings (process -> profile).
    pub auto_profiles: Vec<AutoProfileEntry>,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            udp: UdpConfig::default(),
            logging: LoggingConfig::default(),
            auto_profiles: Vec::new(),
        }
    }
}

/// DSUDP server options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UdpConfig {
    /// Serve pad data to DSUDP clients (PS4 Remote Play and friends).
    pub enabled: bool,
    /// Listen port.
    pub port: u16,
}

impl Default for UdpConfig {
    fn default() -> Self {
        UdpConfig { enabled: true, port: crate::DSUDP_DEFAULT_PORT }
    }
}

/// Logging options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggingConfig {
    /// Verbose per-report diagnostics (also logs every enumerated HID node).
    pub verbose: bool,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        LoggingConfig { verbose: false }
    }
}

/// One auto-profile binding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoProfileEntry {
    /// Executable file name, compared case-insensitively (e.g. `game.exe`).
    pub process: String,
    /// Profile to apply while that process is in the foreground.
    pub profile: String,
}

/// Resolve the Hoc config directory (`%APPDATA%\Hoc`).
pub fn config_dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        if !appdata.is_empty() {
            return PathBuf::from(appdata).join(crate::APP_NAME);
        }
    }
    // Fallback for unusual setups: a `Hoc` folder next to the binary.
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()));
    if let Some(dir) = exe_dir {
        return dir.join(crate::APP_NAME);
    }
    PathBuf::from(".").join(crate::APP_NAME)
}

/// Profiles directory inside the config directory.
pub fn profiles_dir() -> PathBuf {
    config_dir().join("profiles")
}

/// Path of the global config file.
pub fn config_file() -> PathBuf {
    config_dir().join("hoc.toml")
}

/// Load `hoc.toml`, creating defaults when missing.
pub fn load_or_create() -> Result<AppConfig, String> {
    let path = config_file();
    if !path.exists() {
        let cfg = AppConfig::default();
        save(&cfg)?;
        return Ok(cfg);
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("parse {}: {e}", path.display()))
}

/// Persist `hoc.toml`.
pub fn save(cfg: &AppConfig) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let text = toml::to_string_pretty(cfg)
        .map_err(|e| format!("serialize config: {e}"))?;
    fs::write(config_file(), text).map_err(|e| format!("write config: {e}"))
}

/// Ensure the profiles directory exists and contains a stock profile.
///
/// Returns the list of profile names found on disk (file stems).
pub fn ensure_profiles_dir(default_profile: &crate::profile::Profile) -> Result<Vec<String>, String> {
    let dir = profiles_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let stock = dir.join("Default.toml");
    if !stock.exists() {
        let text = default_profile
            .to_toml_string()
            .map_err(|e| format!("serialize default profile: {e}"))?;
        fs::write(&stock, text).map_err(|e| format!("write {}: {e}", stock.display()))?;
    }
    list_profiles()
}

/// List available profile names (file stems), always starting with `Default`
/// when it exists.
pub fn list_profiles() -> Result<Vec<String>, String> {
    let dir = profiles_dir();
    if !dir.exists() {
        return Ok(vec!["Default".into()]);
    }
    let mut names: Vec<String> = Vec::new();
    let entries = fs::read_dir(&dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("toml") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                names.push(stem.to_string());
            }
        }
    }
    names.sort_by_key(|n| (n != "Default", n.to_lowercase()));
    if names.is_empty() {
        names.push("Default".into());
    }
    Ok(names)
}

/// Load a profile by name from the profiles directory.
pub fn load_profile(name: &str) -> Result<crate::profile::Profile, String> {
    let safe = crate::profile::Profile::safe_name(name);
    let path: PathBuf = profiles_dir().join(format!("{safe}.toml"));
    if !path.exists() {
        return Ok(crate::profile::Profile {
            name: safe.clone(),
            ..Default::default()
        });
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut p: crate::profile::Profile =
        toml::from_str(&text).map_err(|e| format!("parse {}: {e}", path.display()))?;
    if p.name.trim().is_empty() {
        p.name = safe;
    }
    Ok(p)
}

/// Persist a profile by name into the profiles directory.
pub fn save_profile(profile: &crate::profile::Profile) -> Result<PathBuf, String> {
    let dir = profiles_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let safe = crate::profile::Profile::safe_name(&profile.name);
    let path = dir.join(format!("{safe}.toml"));
    let text = profile
        .to_toml_string()
        .map_err(|e| format!("serialize profile: {e}"))?;
    fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(path)
}

/// True when a path refers to a `.toml` profile file.
pub fn is_profile_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some("toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_roundtrip() {
        let cfg = AppConfig::default();
        let s = toml::to_string_pretty(&cfg).unwrap();
        let back: AppConfig = toml::from_str(&s).unwrap();
        assert_eq!(back.udp.enabled, true);
        assert_eq!(back.udp.port, 26760);
        assert_eq!(back.logging.verbose, false);
        assert!(back.auto_profiles.is_empty());
    }

    #[test]
    fn auto_profiles_parse() {
        let src = r#"
            [[auto_profiles]]
            process = "Cyberpunk2077.exe"
            profile = "FPS"

            [[auto_profiles]]
            process = "elite.exe"
            profile = "Racing"
        "#;
        let cfg: AppConfig = toml::from_str(src).unwrap();
        assert_eq!(cfg.auto_profiles.len(), 2);
        assert_eq!(cfg.auto_profiles[0].process, "Cyberpunk2077.exe");
        // unspecified sections fall back to defaults
        assert_eq!(cfg.udp.port, 26760);
    }
}
