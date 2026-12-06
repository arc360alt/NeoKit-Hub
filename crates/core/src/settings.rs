//! Hub settings, stored as JSON in the config directory.

use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    /// Download new versions of installed apps when the hub starts.
    pub auto_update: bool,
    /// Close the hub after opening an app.
    pub close_hub_on_launch: bool,
    /// Advanced: another pack list (URL or file path). Empty = the official one.
    pub packs_manifest_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            auto_update: true,
            close_hub_on_launch: false,
            packs_manifest_url: String::new(),
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        fs::read_to_string(crate::paths::settings_file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = crate::paths::settings_file();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, path)?;
        Ok(())
    }

    /// `NEOKIT_PACKS_MANIFEST`, else the setting, else the official list.
    pub fn manifest_url(&self, registry: &crate::Registry) -> String {
        std::env::var("NEOKIT_PACKS_MANIFEST")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| Some(self.packs_manifest_url.trim().to_string()).filter(|s| !s.is_empty()))
            .unwrap_or_else(|| registry.packs_manifest.clone())
    }
}
