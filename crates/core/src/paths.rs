//! Where NeoKit keeps things.
//!
//! Linux:   ~/.local/share/neokit/{apps,profiles}, ~/.config/neokit/settings.json
//! macOS:   ~/Library/Application Support/neokit/...
//! Windows: %APPDATA%\neokit\...

use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("neokit")
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("neokit")
}

/// Installed app files.
pub fn apps_dir() -> PathBuf {
    data_dir().join("apps")
}

pub fn app_dir(id: &str) -> PathBuf {
    apps_dir().join(id)
}

/// Each app's browser profile: its projects, settings and caches.
pub fn profile_dir(id: &str) -> PathBuf {
    data_dir().join("profiles").join(id)
}

pub fn settings_file() -> PathBuf {
    config_dir().join("settings.json")
}

pub fn downloads_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
        .unwrap_or_else(std::env::temp_dir)
}

/// A program shipped next to the running executable (`neokit-runtime`).
pub fn sibling_exe(name: &str) -> PathBuf {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(&file)))
        .unwrap_or_else(|| PathBuf::from(file))
}
