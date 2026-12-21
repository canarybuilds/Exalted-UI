use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Optional explicit path to PoE2 Client.txt; auto-detected if empty.
    pub client_log_path: String,
    /// Active build profile name (matches ~/.config/exalted-ui/builds/<name>.toml).
    pub active_build: String,

    /// Optional OpenAI-compatible AI advisor settings (used only if an API key is configured).
    pub mercury_endpoint: String,
    pub mercury_model: String,
    /// "instant", "low", "medium", or "high"
    pub mercury_reasoning_effort: String,
    pub mercury_timeout_s: u64,

    /// Controller & hotkey triggers.
    pub hold_ms: u64,
    pub enable_keyboard_hotkeys: bool,
    pub only_when_game_focused: bool,

    /// Item text acquisition:
    /// - "ee2-clipboard" (default): zero-memory `Ctrl+C` + Proton 10+ clipboard capture first
    ///   (100% accurate), with automatic fallback to on-screen tooltip OCR on controller screens.
    /// - "clipboard": clipboard-only (no OCR fallback)
    /// - "ocr": tooltip OCR only (no Ctrl+C synthesis)
    /// - "auto": alias for "ee2-clipboard"
    pub capture_mode: String,
    pub clipboard_timeout_ms: u64,
    pub restore_clipboard: bool,
    pub save_debug_captures: bool,

    /// X11 overlay appearance & behavior.
    pub overlay_position: String,
    pub overlay_width: u16,
    pub overlay_opacity: f64,
    pub overlay_auto_hide_s: u64,
    pub game_window_title: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            client_log_path: String::new(),
            active_build: "default".to_string(),
            mercury_endpoint: "https://api.inceptionlabs.ai/v1/chat/completions".to_string(),
            mercury_model: "mercury-2".to_string(),
            mercury_reasoning_effort: "low".to_string(),
            mercury_timeout_s: 12,
            hold_ms: 450,
            enable_keyboard_hotkeys: true,
            only_when_game_focused: true,
            capture_mode: "ee2-clipboard".to_string(),
            clipboard_timeout_ms: 360,
            restore_clipboard: true,
            save_debug_captures: false,
            overlay_position: "beside-item".to_string(),
            overlay_width: 470,
            overlay_opacity: 0.93,
            overlay_auto_hide_s: 16,
            game_window_title: "Path of Exile 2".to_string(),
        }
    }
}

pub fn config_dir() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("exalted-ui")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn builds_dir() -> PathBuf {
    config_dir().join("builds")
}

pub fn api_key_path() -> PathBuf {
    config_dir().join("ai.key")
}

pub fn equipped_gear_path() -> PathBuf {
    config_dir().join("equipped_gear.json")
}

pub fn debug_dir() -> PathBuf {
    config_dir().join("debug")
}

pub fn ensure_dirs() -> Result<()> {
    fs::create_dir_all(config_dir())?;
    fs::create_dir_all(builds_dir())?;
    Ok(())
}

pub fn load_or_create_config() -> Result<AppConfig> {
    ensure_dirs()?;
    let path = config_path();
    if path.exists() {
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("failed reading config at {}", path.display()))?;
        let cfg: AppConfig = toml::from_str(&raw)
            .with_context(|| format!("failed parsing config at {}", path.display()))?;
        Ok(cfg)
    } else {
        let cfg = AppConfig::default();
        let serialized = toml::to_string_pretty(&cfg)?;
        fs::write(&path, serialized)?;
        Ok(cfg)
    }
}

pub fn load_api_key() -> Option<String> {
    for var in ["EXALTED_UI_API_KEY", "INCEPTION_API_KEY", "MERCURY_API_KEY"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    let path = api_key_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    None
}

pub fn save_api_key(key: &str) -> Result<PathBuf> {
    ensure_dirs()?;
    let trimmed = key.trim();
    if trimmed.is_empty() {
        anyhow::bail!("API key cannot be empty");
    }
    let path = api_key_path();
    #[cfg(unix)]
    {
        // Create atomically with mode 0600 so the secret is never world-readable.
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?;
        f.write_all(format!("{trimmed}\n").as_bytes())?;
        let mut perms = fs::metadata(&path)?.permissions();
        perms.set_mode(0o600);
        fs::set_permissions(&path, perms)?;
    }
    #[cfg(not(unix))]
    {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)?;
        f.write_all(format!("{trimmed}\n").as_bytes())?;
    }
    Ok(path)
}

pub fn resolve_client_log_path(cfg: &AppConfig) -> Option<PathBuf> {
    if !cfg.client_log_path.trim().is_empty() {
        let p = PathBuf::from(cfg.client_log_path.trim());
        if p.exists() {
            return Some(p);
        }
    }
    #[cfg(target_os = "windows")]
    {
        let mut win_candidates: Vec<PathBuf> = vec![
            PathBuf::from(r"C:\Program Files (x86)\Grinding Gear Games\Path of Exile 2\logs\Client.txt"),
            PathBuf::from(r"C:\Program Files\Grinding Gear Games\Path of Exile 2\logs\Client.txt"),
            PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common\Path of Exile 2\logs\Client.txt"),
            PathBuf::from(r"D:\SteamLibrary\steamapps\common\Path of Exile 2\logs\Client.txt"),
            PathBuf::from(r"E:\SteamLibrary\steamapps\common\Path of Exile 2\logs\Client.txt"),
            PathBuf::from(r"F:\SteamLibrary\steamapps\common\Path of Exile 2\logs\Client.txt"),
            PathBuf::from(r"C:\Program Files\Epic Games\PathOfExile2\logs\Client.txt"),
            PathBuf::from(r"D:\Games\Path of Exile 2\logs\Client.txt"),
        ];
        if let Some(local) = dirs::data_local_dir() {
            win_candidates.push(local.join("Grinding Gear Games").join("Path of Exile 2").join("logs").join("Client.txt"));
        }
        if let Some(found) = win_candidates.into_iter().find(|p| p.exists()) {
            return Some(found);
        }
    }
    let home = dirs::home_dir()?;
    let candidates = [
        home.join(".local/share/Steam/steamapps/common/Path of Exile 2/logs/Client.txt"),
        home.join(".steam/steam/steamapps/common/Path of Exile 2/logs/Client.txt"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/common/Path of Exile 2/logs/Client.txt"),
        home.join("Games/poe2/prefix/drive_c/Program Files (x86)/Grinding Gear Games/Path of Exile 2 - poe2_production/logs/Client.txt"),
        home.join("Games/path-of-exile-2/drive_c/Program Files (x86)/Grinding Gear Games/Path of Exile 2/logs/Client.txt"),
    ];
    candidates.into_iter().find(|p| Path::new(p).exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_roundtrips_toml() {
        let cfg = AppConfig::default();
        let s = toml::to_string_pretty(&cfg).unwrap();
        let parsed: AppConfig = toml::from_str(&s).unwrap();
        assert_eq!(parsed.mercury_model, "mercury-2");
        assert_eq!(parsed.hold_ms, 450);
        assert_eq!(parsed.active_build, "default");
    }
}
