//! Opens NeoKit apps in their own native windows and makes them behave like
//! desktop apps: landing pages skipped, foreign links sent to the browser,
//! downloads saved to the Downloads folder.

use crate::{
    packs::{pack_origin, PackStore},
    registry::AppEntry,
    settings::SettingsStore,
    HUB_LABEL,
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Mutex,
};
use tauri::{
    ipc::CapabilityBuilder,
    webview::{DownloadEvent, NewWindowResponse},
    AppHandle, Emitter, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_opener::OpenerExt;

const SHELL_JS: &str = include_str!("../inject/desktop-shell.js");
pub const APP_LABEL_PREFIX: &str = "app-";
pub const APPS_CHANGED_EVENT: &str = "apps-changed";

pub struct HubState {
    pub apps: Vec<AppEntry>,
    pub settings: SettingsStore,
    pub packs: PackStore,
    /// Window label -> app id, for every open app window.
    windows: Mutex<HashMap<String, String>>,
    /// Download URL -> where it is being saved (macOS doesn't report the path on finish).
    downloads: Mutex<HashMap<String, PathBuf>>,
    /// Files this session downloaded; the only paths "Show in Finder/folder" may reveal.
    downloaded: Mutex<HashSet<PathBuf>>,
    /// Window label -> zoom factor.
    zoom: Mutex<HashMap<String, f64>>,
}

impl HubState {
    pub fn new(apps: Vec<AppEntry>, settings: SettingsStore, packs: PackStore) -> Self {
        Self {
            apps,
            settings,
            packs,
            windows: Default::default(),
            downloads: Default::default(),
            downloaded: Default::default(),
            zoom: Default::default(),
        }
    }

    pub fn app(&self, id: &str) -> Option<&AppEntry> {
        self.apps.iter().find(|a| a.id == id)
    }

    /// Where an app window loads from: the user's custom source, else the
    /// installed offline copy, else the official site.
    pub fn source_for(&self, app: &AppEntry) -> Source {
        let settings = self.settings.get();
        if let Some(custom) = settings
            .origin_overrides
            .get(&app.id)
            .map(|o| o.trim().trim_end_matches('/').to_string())
            .filter(|o| Url::parse(o).is_ok_and(|u| matches!(u.scheme(), "http" | "https")))
        {
            return Source::Custom(custom);
        }
        if self.packs.installed(&app.id).is_some() {
            return Source::Offline(pack_origin(&app.id));
        }
        Source::Web(app.origin.trim_end_matches('/').to_string())
    }

    /// The offline-pack list: `NEOKIT_PACKS_MANIFEST`, else Settings, else the official one.
    pub fn packs_manifest_url(&self) -> String {
        std::env::var("NEOKIT_PACKS_MANIFEST")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                Some(self.settings.get().packs_manifest_url).filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(crate::registry::default_packs_manifest)
    }

    pub fn app_id_for_window(&self, label: &str) -> Option<String> {
        self.windows.lock().unwrap().get(label).cloned()
    }

    pub fn running_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.windows.lock().unwrap().values().cloned().collect();
        ids.sort();
        ids.dedup();
        ids
    }

    pub fn window_closed(&self, label: &str) -> bool {
        self.zoom.lock().unwrap().remove(label);
        self.windows.lock().unwrap().remove(label).is_some()
    }

    pub fn has_app_windows(&self) -> bool {
        !self.windows.lock().unwrap().is_empty()
    }

    pub fn can_reveal(&self, path: &PathBuf) -> bool {
        self.downloaded.lock().unwrap().contains(path)
    }

    pub fn adjust_zoom(&self, label: &str, change: Option<f64>) -> f64 {
        let mut zoom = self.zoom.lock().unwrap();
        let level = zoom.entry(label.to_string()).or_insert(1.0);
        *level = match change {
            Some(step) => (*level + step).clamp(0.5, 2.5),
            None => 1.0,
        };
        *level
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Installed offline copy, served by the hub.
    Offline(String),
    /// The official website.
    Web(String),
    /// A URL set in Settings → App sources.
    Custom(String),
}

impl Source {
    pub fn origin(&self) -> &str {
        match self {
            Source::Offline(o) | Source::Web(o) | Source::Custom(o) => o,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Source::Offline(_) => "offline",
            Source::Web(_) => "web",
            Source::Custom(_) => "custom",
        }
    }
}

/// `scheme://host[:port]`. Unlike `Url::origin`, this also works for the
/// hub's own schemes (`neocut://localhost`), which the URL spec treats as opaque.
pub fn origin_string(url: &Url) -> String {
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    format!(
        "{}://{}{}",
        url.scheme(),
        url.host_str().unwrap_or(""),
        port
    )
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppsChanged {
    pub running: Vec<String>,
}

pub fn notify_apps_changed(app: &AppHandle) {
    let running = app.state::<HubState>().running_ids();
    let _ = app.emit_to(HUB_LABEL, APPS_CHANGED_EVENT, AppsChanged { running });
}

fn shell_script(entry: &AppEntry, origin: &str) -> String {
    let reveal_label = if cfg!(target_os = "macos") {
        "Show in Finder"
    } else if cfg!(target_os = "windows") {
        "Show in Explorer"
    } else {
        "Show in folder"
    };
    let config = serde_json::json!({
        "id": entry.id,
        "name": entry.name,
        "origin": origin,
        "startPath": entry.start_path,
        "homePaths": entry.home_paths,
        "webOnlyPaths": entry.web_only_paths,
        "hideSelectors": entry.hide_selectors,
        "revealLabel": reveal_label,
        // No menu bar outside macOS, so the shell handles the shortcuts.
        "shortcuts": !cfg!(target_os = "macos"),
    });
    format!("window.__NEOKIT_SHELL__ = {config};\n{SHELL_JS}")
}

fn parse_hex_color(hex: &str) -> Option<tauri::window::Color> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(tauri::window::Color(byte(0)?, byte(2)?, byte(4)?, 255))
}

pub fn open_external(app: &AppHandle, url: &str) -> Result<(), String> {
    let parsed = Url::parse(url).map_err(|e| e.to_string())?;
    if !matches!(parsed.scheme(), "http" | "https" | "mailto" | "tel") {
        return Err(format!("refusing to open {} links", parsed.scheme()));
    }
    app.opener()
        .open_url(parsed.as_str(), None::<&str>)
        .map_err(|e| e.to_string())
}

pub fn show_hub(app: &AppHandle) {
    if let Some(hub) = app.get_webview_window(HUB_LABEL) {
        let _ = hub.unminimize();
        let _ = hub.show();
        let _ = hub.set_focus();
    }
}

/// Opens (or focuses) an app. With `new_window`, always opens another window.
pub fn open_app(app: &AppHandle, id: &str, new_window: bool) -> Result<String, String> {
    let state = app.state::<HubState>();
    let entry = state
        .app(id)
        .cloned()
        .ok_or_else(|| format!("unknown app \"{id}\""))?;

    let base_label = format!("{APP_LABEL_PREFIX}{}", entry.id);
    if !new_window {
        if let Some(window) = app.get_webview_window(&base_label) {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            return Ok(base_label);
        }
    }
    let label = (1..)
        .map(|n| {
            if n == 1 {
                base_label.clone()
            } else {
                format!("{base_label}-{n}")
            }
        })
        .find(|l| app.get_webview_window(l).is_none())
        .unwrap();

    let source = state.source_for(&entry);
    let origin = source.origin().to_string();
    let start_url =
        Url::parse(&format!("{origin}{}", entry.start_path)).map_err(|e| e.to_string())?;
    let app_origin = origin_string(&start_url);
    let app_scheme = start_url.scheme().to_string();

    // Let the injected shell (and only it, in this window) talk to the hub.
    let capability = CapabilityBuilder::new(format!("shell-{label}-{}", source.kind()))
        .window(label.clone())
        .permission("allow-shell-bridge")
        .permission("allow-menu-action");
    let capability = match &source {
        // Offline pages come from the hub's own URL scheme, which Tauri treats as local.
        Source::Offline(_) => capability.local(true),
        _ => capability.local(false).remote(format!("{app_origin}/*")),
    };
    app.add_capability(capability).map_err(|e| e.to_string())?;

    let nav_app = app.clone();
    let nav_label = label.clone();
    let nav_entry = entry.clone();
    let nav_origin = app_origin.clone();
    let nav_start = start_url.clone();

    let win_app = app.clone();
    let dl_app = app.clone();

    // Never open larger than the screen (leave room for the menu bar and Dock).
    let (mut width, mut height) = (entry.window.width, entry.window.height);
    if let Ok(Some(monitor)) = app.primary_monitor() {
        let area = monitor
            .work_area()
            .size
            .to_logical::<f64>(monitor.scale_factor());
        width = width
            .min(area.width * 0.94)
            .max(entry.window.min_width.min(area.width));
        height = height
            .min(area.height * 0.92)
            .max(entry.window.min_height.min(area.height));
    }

    let mut builder =
        WebviewWindowBuilder::new(app, &label, WebviewUrl::External(start_url.clone()))
            .title(&entry.name)
            .inner_size(width, height)
            .min_inner_size(entry.window.min_width, entry.window.min_height)
            .center()
            .focused(true)
            .initialization_script(shell_script(&entry, &app_origin))
            .on_navigation(move |url| {
                match url.scheme() {
                    s if s == app_scheme => {}
                    "http" | "https" => {}
                    "about" | "blob" | "data" | "javascript" => return true,
                    // Internal schemes (tauri://, ipc://, asset://...) are fine.
                    "tauri" | "ipc" | "asset" | "http+tauri" => return true,
                    "mailto" | "tel" => {
                        let _ = open_external(&nav_app, url.as_str());
                        return false;
                    }
                    _ => return false,
                }
                if origin_string(url) != nav_origin {
                    // Other sites (embeds, auth providers, CDNs in iframes) load normally;
                    // top-level links to them are sent to the browser by the shell script.
                    return true;
                }
                if nav_entry.is_home_path(url.path()) {
                    let app = nav_app.clone();
                    let label = nav_label.clone();
                    let start = nav_start.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Some(w) = app.get_webview_window(&label) {
                            let _ = w.navigate(start);
                        }
                    });
                    return false;
                }
                if nav_entry.is_web_only_path(url.path()) {
                    let _ = open_external(&nav_app, url.as_str());
                    return false;
                }
                true
            })
            .on_new_window(move |url, _features| {
                // window.open / target="_blank": NeoKit pages open as another app
                // window is overkill; send everything to the system browser.
                let _ = open_external(&win_app, url.as_str());
                NewWindowResponse::Deny
            })
            .on_document_title_changed(|window, title| {
                let title = title.trim();
                if !title.is_empty() {
                    let _ = window.set_title(title);
                }
            })
            .on_download(move |webview, event| {
                let state = dl_app.state::<HubState>();
                match event {
                    DownloadEvent::Requested { url, destination } => {
                        state
                            .downloads
                            .lock()
                            .unwrap()
                            .insert(url.to_string(), destination.clone());
                    }
                    DownloadEvent::Finished { url, path, success } => {
                        let saved = state
                            .downloads
                            .lock()
                            .unwrap()
                            .remove(url.as_str())
                            .or(path);
                        let (message, reveal) = match (&saved, success) {
                            (Some(p), true) => {
                                state.downloaded.lock().unwrap().insert(p.clone());
                                let name = p
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "File".into());
                                (format!("Saved {name} to Downloads"), Some(p.clone()))
                            }
                            (_, true) => ("Download finished".to_string(), None),
                            (_, false) => ("Download failed".to_string(), None),
                        };
                        let payload = serde_json::json!({
                            "message": message,
                            "path": reveal.map(|p| p.to_string_lossy().into_owned()),
                        });
                        let _ = webview.eval(format!(
                            "window.__neokitShell && window.__neokitShell.toast({payload})"
                        ));
                    }
                    _ => {}
                }
                true
            });

    if let Some(color) = parse_hex_color(&entry.background) {
        builder = builder.background_color(color);
    }

    let window: WebviewWindow = builder.build().map_err(|e| e.to_string())?;
    state
        .windows
        .lock()
        .unwrap()
        .insert(label.clone(), entry.id.clone());
    let _ = window.set_focus();
    notify_apps_changed(app);

    if state.settings.get().hide_hub_on_launch {
        if let Some(hub) = app.get_webview_window(HUB_LABEL) {
            let _ = hub.hide();
        }
    }
    Ok(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_background_colors() {
        let c = parse_hex_color("#0d0d0d").unwrap();
        assert_eq!((c.0, c.1, c.2, c.3), (13, 13, 13, 255));
        assert!(parse_hex_color("nope").is_none());
    }

    #[test]
    fn shell_script_embeds_config() {
        let apps = crate::registry::load();
        let script = shell_script(&apps[0], "https://cut.neokit.org");
        assert!(script.starts_with("window.__NEOKIT_SHELL__ = {"));
        assert!(script.contains("\"startPath\":\"/projects\""));
        assert!(script.contains("NeoKit desktop shell"));
    }
}
