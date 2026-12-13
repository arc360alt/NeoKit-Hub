//! The NeoKit apps, from `apps.json` at the repository root (built in).

use serde::Deserialize;

const APPS_JSON: &str = include_str!("../../../apps.json");

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registry {
    /// Where the list of installable app packs lives.
    pub packs_manifest: String,
    pub apps: Vec<AppEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub tagline: String,
    /// May contain `{device}` ("Linux PC", "Windows PC", "Mac").
    pub description: String,
    /// Asset path of a single-colour SVG logo, e.g. `logos/neocut.svg`.
    pub logo: String,
    #[serde(default)]
    pub badge: String,
    /// freedesktop.org menu categories for the Linux launcher entry.
    #[serde(default)]
    pub desktop_categories: String,
    pub repo: String,
    /// The app's website; links to its web-only pages open there.
    pub origin: String,
    pub start_path: String,
    #[serde(default)]
    pub home_paths: Vec<String>,
    #[serde(default)]
    pub web_only_paths: Vec<String>,
    #[serde(default = "default_background")]
    pub background: String,
    pub window: WindowSize,
    #[serde(default)]
    pub offline_fallbacks: Vec<Fallback>,
    /// Parts of the app that can be opened directly (NeoTool's tools): shown
    /// on the hub card and as actions of the app's menu entry.
    #[serde(default)]
    pub shortcuts: Vec<Shortcut>,
    /// A native program (Scatter) instead of a web app: installed from the
    /// latest GitHub release of `native.repo` and started directly, not in
    /// the NeoKit runtime. The web fields above are then unused.
    #[serde(default)]
    pub native: Option<Native>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Native {
    /// `owner/name` of the GitHub repository whose latest release is installed.
    pub repo: String,
    /// The program's window class on Linux (StartupWMClass of its menu entry).
    #[serde(default)]
    pub wm_class: String,
    /// Per system (`<os>-<arch>` as Rust names them, e.g. `linux-x86_64`,
    /// `macos-aarch64`, `windows-x86_64`): the release file and the program in it.
    pub platforms: std::collections::BTreeMap<String, NativeBuild>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NativeBuild {
    /// The release asset's file name: a `.zip` or `.tar.gz`.
    pub asset: String,
    /// The program to run, relative to the unpacked asset.
    pub exe: String,
}

/// This computer's key in [`Native::platforms`].
pub fn platform_key() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

#[derive(Debug, Clone, Deserialize)]
pub struct Shortcut {
    /// Letters and digits only; used in menu entry ids.
    pub id: String,
    pub name: String,
    /// A path inside the app, e.g. `/record`.
    pub path: String,
    /// Opens this page of another app instead (NeoCut's link to NeoTool's
    /// H.265 converter).
    #[serde(default)]
    pub app: Option<String>,
}

impl Shortcut {
    /// The app the shortcut opens, given the app it belongs to.
    pub fn target<'a>(&'a self, owner: &'a str) -> &'a str {
        self.app.as_deref().unwrap_or(owner)
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSize {
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
}

/// A dynamic route (e.g. `/editor/<project id>`) pre-rendered once for a
/// placeholder id; every id is served from the placeholder's files.
#[derive(Debug, Clone, Deserialize)]
pub struct Fallback {
    pub prefix: String,
    pub placeholder: String,
}

fn default_background() -> String {
    "#0d0d0d".into()
}

impl Registry {
    pub fn load() -> Self {
        serde_json::from_str(APPS_JSON).expect("apps.json is invalid")
    }

    pub fn app(&self, id: &str) -> Option<&AppEntry> {
        self.apps.iter().find(|a| a.id == id)
    }
}

/// What to call this computer: "Linux PC", "Windows PC" or "Mac".
pub fn device_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "Mac"
    } else if cfg!(target_os = "windows") {
        "Windows PC"
    } else {
        "Linux PC"
    }
}

impl AppEntry {
    /// This system's build of a native app; `None` for web apps, and for
    /// native apps with no build for this system.
    pub fn native_build(&self) -> Option<&NativeBuild> {
        self.native.as_ref()?.platforms.get(&platform_key())
    }

    /// Whether this app can be installed on this system.
    pub fn supported_here(&self) -> bool {
        self.native.is_none() || self.native_build().is_some()
    }

    /// The window class its windows have on Linux.
    pub fn wm_class(&self) -> String {
        match &self.native {
            Some(n) if !n.wm_class.is_empty() => n.wm_class.clone(),
            _ => format!("neokit-{}", self.id),
        }
    }

    pub fn description(&self) -> String {
        self.description.replace("{device}", device_name())
    }

    pub fn is_home_path(&self, path: &str) -> bool {
        let path = normalize(path);
        path != normalize(&self.start_path) && self.home_paths.iter().any(|h| normalize(h) == path)
    }

    pub fn is_web_only_path(&self, path: &str) -> bool {
        let path = normalize(path);
        self.web_only_paths.iter().any(|w| {
            let w = normalize(w);
            path == w || path.starts_with(&format!("{w}/"))
        })
    }

    pub fn background_rgb(&self) -> (u8, u8, u8) {
        let hex = self.background.trim_start_matches('#');
        let byte = |i: usize| hex.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok());
        match (byte(0), byte(2), byte(4)) {
            (Some(r), Some(g), Some(b)) if hex.len() == 6 => (r, g, b),
            _ => (13, 13, 13),
        }
    }
}

/// Strips a trailing slash so "/projects/" and "/projects" compare equal.
pub fn normalize(path: &str) -> &str {
    if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_loads() {
        let r = Registry::load();
        assert!(r.app("neocut").is_some());
        let cut = r.app("neocut").unwrap();
        assert!(cut.is_home_path("/"));
        assert!(!cut.is_home_path("/projects"));
        assert!(cut.is_web_only_path("/blog/post"));
        assert!(!cut.is_web_only_path("/blogger"));
        assert!(!cut.description().contains("{device}"));
        assert_eq!(cut.background_rgb(), (13, 13, 13));
        for app in &r.apps {
            for s in &app.shortcuts {
                assert!(s.id.chars().all(|c| c.is_ascii_alphanumeric()), "{}: shortcut id {}", app.id, s.id);
                assert!(s.path.starts_with('/'), "{}: shortcut path {}", app.id, s.path);
            }
        }
    }
}
