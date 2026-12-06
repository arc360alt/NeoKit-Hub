//! Commands the hub UI (and, for `shell_bridge`, the app windows) can call.

use crate::{
    launcher::{self, HubState},
    packs::{InstalledPack, PackStatus},
    registry::AppEntry,
    settings::Settings,
};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State, Url};
use tauri_plugin_opener::OpenerExt;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    #[serde(flatten)]
    pub entry: AppEntry,
    /// The origin actually used (offline copy, settings override or official site).
    pub effective_origin: String,
    /// "offline", "web" or "custom".
    pub source: &'static str,
    pub running: bool,
}

#[tauri::command]
pub fn list_apps(state: State<'_, HubState>) -> Vec<AppInfo> {
    let running = state.running_ids();
    state
        .apps
        .iter()
        .map(|entry| {
            let source = state.source_for(entry);
            AppInfo {
                effective_origin: source.origin().to_string(),
                source: source.kind(),
                running: running.contains(&entry.id),
                entry: entry.clone(),
            }
        })
        .collect()
}

#[tauri::command]
pub fn open_app(app: AppHandle, id: String, new_window: Option<bool>) -> Result<String, String> {
    launcher::open_app(&app, &id, new_window.unwrap_or(false))
}

#[tauri::command]
pub fn open_in_browser(
    state: State<'_, HubState>,
    app: AppHandle,
    id: String,
) -> Result<(), String> {
    let entry = state.app(&id).ok_or("unknown app")?;
    // Always the website here, even when an offline copy is installed.
    let origin = match state.source_for(entry) {
        launcher::Source::Offline(_) => entry.origin.trim_end_matches('/').to_string(),
        other => other.origin().to_string(),
    };
    let url = format!("{origin}{}", entry.start_path);
    launcher::open_external(&app, &url)
}

#[tauri::command]
pub fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    launcher::open_external(&app, &url)
}

#[tauri::command]
pub fn get_settings(state: State<'_, HubState>) -> Settings {
    state.settings.get()
}

#[tauri::command]
pub fn set_settings(
    app: AppHandle,
    state: State<'_, HubState>,
    settings: Settings,
) -> Result<Settings, String> {
    for (id, origin) in &settings.origin_overrides {
        let origin = origin.trim();
        if origin.is_empty() {
            continue;
        }
        let url =
            Url::parse(origin).map_err(|_| format!("{id}: \"{origin}\" is not a valid URL"))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(format!("{id}: only http and https addresses are supported"));
        }
    }
    let mut clean = settings;
    clean.origin_overrides.retain(|_, v| !v.trim().is_empty());
    state.settings.save(clean.clone())?;
    launcher::notify_apps_changed(&app);
    Ok(clean)
}

/// Called from inside app windows by the injected desktop shell.
#[tauri::command]
pub fn shell_bridge(
    app: AppHandle,
    state: State<'_, HubState>,
    webview: tauri::WebviewWindow,
    action: String,
    value: String,
) -> Result<(), String> {
    if state.app_id_for_window(webview.label()).is_none() {
        return Err("not an app window".into());
    }
    match action.as_str() {
        "openExternal" => launcher::open_external(&app, &value),
        "reveal" => {
            let path = PathBuf::from(&value);
            if !state.can_reveal(&path) {
                return Err("can only reveal files downloaded in this session".into());
            }
            app.opener()
                .reveal_item_in_dir(path)
                .map_err(|e| e.to_string())
        }
        "showHub" => {
            launcher::show_hub(&app);
            Ok(())
        }
        other => Err(format!("unknown action {other}")),
    }
}

/// Keyboard shortcuts on Windows/Linux, which have no menu bar: runs the
/// same action the macOS menu item would, for the window it was pressed in.
#[tauri::command]
pub fn menu_action(app: AppHandle, webview: tauri::WebviewWindow, action: String) {
    crate::menu::run_action(&app, &action, Some(&webview));
}

fn statuses(state: &HubState) -> Vec<PackStatus> {
    state
        .apps
        .iter()
        .map(|a| state.packs.status(&a.id))
        .collect()
}

/// Offline-copy status of every app, without touching the network.
#[tauri::command]
pub fn pack_status(state: State<'_, HubState>) -> Vec<PackStatus> {
    statuses(&state)
}

/// Fetches the pack list, then installs updates in the background if enabled.
/// Returns the statuses and, if the list couldn't be fetched, why.
#[tauri::command]
pub async fn check_packs(
    app: AppHandle,
    state: State<'_, HubState>,
) -> Result<(Vec<PackStatus>, Option<String>), String> {
    let error = state
        .packs
        .refresh_manifest(&state.packs_manifest_url())
        .await
        .err();
    let list = statuses(&state);
    if error.is_none() && state.settings.get().auto_update_packs {
        for status in list.iter().filter(|s| s.update_available && !s.busy) {
            let app = app.clone();
            let id = status.id.clone();
            tauri::async_runtime::spawn(async move {
                let state = app.state::<HubState>();
                if state.packs.install(&app, &id).await.is_ok() {
                    launcher::notify_apps_changed(&app);
                }
            });
        }
    }
    Ok((list, error))
}

#[tauri::command]
pub async fn install_pack(
    app: AppHandle,
    state: State<'_, HubState>,
    id: String,
) -> Result<InstalledPack, String> {
    state.app(&id).ok_or("unknown app")?;
    if state.packs.status(&id).available.is_none() {
        state
            .packs
            .refresh_manifest(&state.packs_manifest_url())
            .await?;
    }
    let installed = state.packs.install(&app, &id).await?;
    launcher::notify_apps_changed(&app);
    Ok(installed)
}

#[tauri::command]
pub fn uninstall_pack(
    app: AppHandle,
    state: State<'_, HubState>,
    id: String,
) -> Result<(), String> {
    if state.running_ids().contains(&id) {
        return Err("close the app's windows before removing its offline copy".into());
    }
    state.packs.uninstall(&id)?;
    launcher::notify_apps_changed(&app);
    Ok(())
}
