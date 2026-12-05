mod commands;
mod launcher;
mod menu;
mod packs;
mod registry;
mod settings;

use launcher::HubState;
use tauri::{Manager, RunEvent, WindowEvent};

pub const HUB_LABEL: &str = "hub";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default();

    // macOS keeps a single instance itself; elsewhere, focus the running hub.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            launcher::show_hub(app);
        }));
    }

    // Each app gets its own URL scheme (and so its own storage origin) for its
    // offline copy: neocut://localhost, neoimage://localhost, ...
    for entry in registry::load() {
        let id = entry.id.clone();
        builder = builder.register_asynchronous_uri_scheme_protocol(
            id,
            move |ctx, request, responder| {
                let app = ctx.app_handle().clone();
                let entry = entry.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let state = app.state::<HubState>();
                    responder.respond(state.packs.serve(&entry, &request));
                });
            },
        );
    }

    let app = builder
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_window_state::Builder::new()
                // Windows open hidden-then-shown by the app; don't let the plugin fight that.
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::POSITION
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED,
                )
                .build(),
        )
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = settings::SettingsStore::load(&handle);
            let packs = packs::PackStore::new(&handle);
            app.manage(HubState::new(registry::load(), settings, packs));
            // The menu bar is a macOS thing. On Windows/Linux it would be drawn
            // inside every window, so there the same shortcuts are handled by the
            // pages instead (see `commands::menu_action`).
            #[cfg(target_os = "macos")]
            {
                let menu = menu::build(&handle)?;
                app.set_menu(menu)?;
                app.on_menu_event(menu::handle_event);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match event {
                // Closing the hub while apps are open just hides it (like a dock app).
                WindowEvent::CloseRequested { api, .. } if window.label() == HUB_LABEL => {
                    let state = app.state::<HubState>();
                    if cfg!(target_os = "macos") || state.has_app_windows() {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
                WindowEvent::Destroyed if window.label() != HUB_LABEL => {
                    let state = app.state::<HubState>();
                    if state.window_closed(window.label()) {
                        launcher::notify_apps_changed(app);
                    }
                    // On Windows/Linux there is no dock: once the last app closes
                    // with the hub hidden, quit instead of lingering invisibly.
                    #[cfg(not(target_os = "macos"))]
                    if !state.has_app_windows() {
                        let hub_visible = app
                            .get_webview_window(HUB_LABEL)
                            .and_then(|h| h.is_visible().ok())
                            .unwrap_or(false);
                        if !hub_visible {
                            app.exit(0);
                        }
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_apps,
            commands::open_app,
            commands::open_in_browser,
            commands::open_external,
            commands::get_settings,
            commands::set_settings,
            commands::shell_bridge,
            commands::pack_status,
            commands::check_packs,
            commands::install_pack,
            commands::uninstall_pack,
            commands::menu_action,
        ])
        .build(tauri::generate_context!())
        .expect("error while building NeoKit Hub");

    app.run(|app, event| {
        // Clicking the dock icon brings the hub back.
        #[cfg(target_os = "macos")]
        if let RunEvent::Reopen {
            has_visible_windows,
            ..
        } = event
        {
            if !has_visible_windows {
                launcher::show_hub(app);
            }
        }
        let _ = (app, &event);
    });
}
