//! Hub settings, stored as JSON in the platform config directory
//! (`~/Library/Application Support/org.neokit.hub/settings.json` on macOS).

use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// "system", "light" or "dark".
    pub theme: String,
    /// Hide the hub window after an app is opened.
    pub hide_hub_on_launch: bool,
    /// Per-app custom origin (self-hosted instance, or `http://localhost:3000`
    /// while developing an app). Empty or missing means the official site.
    pub origin_overrides: HashMap<String, String>,
    /// Install updates to offline apps automatically when online.
    pub auto_update_packs: bool,
    /// Custom offline-pack list (URL or local path). Empty means the official one.
    pub packs_manifest_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            hide_hub_on_launch: false,
            origin_overrides: HashMap::new(),
            auto_update_packs: true,
            packs_manifest_url: String::new(),
        }
    }
}

pub struct SettingsStore {
    path: Option<PathBuf>,
    pub current: Mutex<Settings>,
}

impl SettingsStore {
    pub fn load(app: &AppHandle) -> Self {
        let path = app
            .path()
            .app_config_dir()
            .ok()
            .map(|dir| dir.join("settings.json"));
        let current = path
            .as_ref()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            path,
            current: Mutex::new(current),
        }
    }

    pub fn get(&self) -> Settings {
        self.current.lock().unwrap().clone()
    }

    pub fn save(&self, settings: Settings) -> Result<(), String> {
        if let Some(path) = &self.path {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
            fs::write(path, json).map_err(|e| e.to_string())?;
        }
        *self.current.lock().unwrap() = settings;
        Ok(())
    }
}
