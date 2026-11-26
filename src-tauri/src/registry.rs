//! The NeoKit app registry: which apps exist, where they live and how the
//! desktop shell should present them. Loaded from `apps.json`, embedded at
//! compile time so the shipped binary needs no extra files.

use serde::{Deserialize, Serialize};

const REGISTRY_JSON: &str = include_str!("../apps.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSpec {
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub tagline: String,
    pub description: String,
    /// Path of the logo inside the hub's frontend assets.
    pub logo: String,
    /// Colour of the kind badge in the hub ("blue" or "amber").
    pub badge: String,
    pub repo: String,
    /// Where the app is served from, e.g. `https://cut.neokit.org`.
    pub origin: String,
    /// The first page shown when the app opens. Marketing home pages are skipped.
    pub start_path: String,
    /// Paths that are the website's landing page. Any navigation to them is
    /// sent to `start_path` instead, and links to them are hidden.
    pub home_paths: Vec<String>,
    /// Paths that only make sense on the website (blog, changelog...). They
    /// open in the system browser instead of inside the app window.
    pub web_only_paths: Vec<String>,
    /// Extra CSS selectors to hide in the desktop shell.
    pub hide_selectors: Vec<String>,
    /// Dynamic routes in the offline pack, pre-rendered once for a placeholder
    /// id and served for every id (e.g. `/editor/<project id>`).
    #[serde(default)]
    pub offline_fallbacks: Vec<OfflineFallback>,
    /// Window background shown while the app loads (avoids a white flash).
    pub background: String,
    pub window: WindowSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineFallback {
    pub prefix: String,
    pub placeholder: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistryFile {
    packs_manifest: String,
    apps: Vec<AppEntry>,
}

fn file() -> RegistryFile {
    serde_json::from_str(REGISTRY_JSON).expect("apps.json is not a valid NeoKit app registry")
}

pub fn load() -> Vec<AppEntry> {
    file().apps
}

/// Where the list of offline packs is published.
pub fn default_packs_manifest() -> String {
    file().packs_manifest
}

/// Strips a trailing slash so "/projects/" and "/projects" compare equal.
pub fn normalize_path(path: &str) -> &str {
    if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        path
    }
}

impl AppEntry {
    pub fn is_home_path(&self, path: &str) -> bool {
        let path = normalize_path(path);
        path != normalize_path(&self.start_path)
            && self.home_paths.iter().any(|p| normalize_path(p) == path)
    }

    pub fn is_web_only_path(&self, path: &str) -> bool {
        let path = normalize_path(path);
        self.web_only_paths.iter().any(|p| {
            let p = normalize_path(p);
            path == p || path.starts_with(&format!("{p}/"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_parses_and_ids_are_unique() {
        let apps = load();
        assert!(apps.len() >= 3);
        let mut ids: Vec<_> = apps.iter().map(|a| a.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), apps.len());
        for app in &apps {
            tauri::Url::parse(&app.origin).expect("origin must be a URL");
            assert!(app.start_path.starts_with('/'));
        }
    }

    #[test]
    fn path_rules() {
        let apps = load();
        let cut = apps.iter().find(|a| a.id == "neocut").unwrap();
        assert!(cut.is_home_path("/"));
        assert!(!cut.is_home_path("/projects"));
        assert!(!cut.is_home_path("/editor/abc"));
        assert!(cut.is_web_only_path("/blog"));
        assert!(cut.is_web_only_path("/blog/some-post"));
        assert!(!cut.is_web_only_path("/blogger"));
        let scatter = apps.iter().find(|a| a.id == "scatter").unwrap();
        assert!(!scatter.is_home_path("/"));
    }
}
