//! Native menu bar. The "Apps" entries are generated from the registry, so a
//! new app in `apps.json` gets a menu item and shortcut automatically.

use crate::{
    launcher::{self, HubState},
    HUB_LABEL,
};
use tauri::{
    menu::{
        AboutMetadata, Menu, MenuBuilder, MenuEvent, MenuItemBuilder, PredefinedMenuItem,
        SubmenuBuilder,
    },
    AppHandle, Emitter, Manager, Wry,
};

const OPEN_PREFIX: &str = "open:";
const NEW_WINDOW_PREFIX: &str = "new-window:";

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let apps = app.state::<HubState>().apps.clone();

    let about = PredefinedMenuItem::about(
        app,
        Some("About NeoKit Hub"),
        Some(AboutMetadata {
            name: Some("NeoKit Hub".into()),
            version: Some(app.package_info().version.to_string()),
            comments: Some("Free, open source creative apps.".into()),
            website: Some("https://neokit.org".into()),
            website_label: Some("neokit.org".into()),
            license: Some("MIT".into()),
            ..Default::default()
        }),
    )?;

    let app_menu = SubmenuBuilder::new(app, "NeoKit Hub")
        .item(&about)
        .separator()
        .item(
            &MenuItemBuilder::with_id("settings", "Settings…")
                .accelerator("CmdOrCtrl+,")
                .build(app)?,
        )
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;

    let mut file = SubmenuBuilder::new(app, "File").item(
        &MenuItemBuilder::with_id("show-hub", "Show NeoKit Hub")
            .accelerator("CmdOrCtrl+0")
            .build(app)?,
    );
    file = file.separator();
    for (i, entry) in apps.iter().enumerate() {
        let mut item = MenuItemBuilder::with_id(
            format!("{OPEN_PREFIX}{}", entry.id),
            format!("Open {}", entry.name),
        );
        if i < 9 {
            item = item.accelerator(format!("CmdOrCtrl+{}", i + 1));
        }
        file = file.item(&item.build(app)?);
    }
    let mut new_window = SubmenuBuilder::new(app, "New Window");
    for entry in &apps {
        new_window = new_window.item(
            &MenuItemBuilder::with_id(format!("{NEW_WINDOW_PREFIX}{}", entry.id), &entry.name)
                .build(app)?,
        );
    }
    let file = file
        .item(&new_window.build()?)
        .separator()
        .close_window()
        .build()?;

    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;

    let view = SubmenuBuilder::new(app, "View")
        .item(
            &MenuItemBuilder::with_id("reload", "Reload")
                .accelerator("CmdOrCtrl+R")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("back", "Back")
                .accelerator("CmdOrCtrl+[")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("forward", "Forward")
                .accelerator("CmdOrCtrl+]")
                .build(app)?,
        )
        .separator()
        .item(
            &MenuItemBuilder::with_id("zoom-reset", "Actual Size")
                .accelerator("CmdOrCtrl+Shift+0")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("zoom-in", "Zoom In")
                .accelerator("CmdOrCtrl+Plus")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("zoom-out", "Zoom Out")
                .accelerator("CmdOrCtrl+-")
                .build(app)?,
        )
        .separator()
        .fullscreen()
        .build()?;

    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .separator()
        .close_window()
        .build()?;

    let help = SubmenuBuilder::new(app, "Help")
        .item(&MenuItemBuilder::with_id("help:site", "NeoKit Website").build(app)?)
        .item(&MenuItemBuilder::with_id("help:github", "NeoKit on GitHub").build(app)?)
        .build()?;

    MenuBuilder::new(app)
        .items(&[&app_menu, &file, &edit, &view, &window, &help])
        .build()
}

fn focused_app_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    app.webview_windows()
        .into_values()
        .find(|w| w.label() != HUB_LABEL && w.is_focused().unwrap_or(false))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn handle_event(app: &AppHandle, event: MenuEvent) {
    run_action(app, event.id().as_ref(), None);
}

/// Runs a menu item's action. `from` is the window a keyboard shortcut was
/// pressed in; menu clicks act on the focused window.
pub fn run_action(app: &AppHandle, id: &str, from: Option<&tauri::WebviewWindow>) {
    if let Some(n) = id
        .strip_prefix("open-nth:")
        .and_then(|n| n.parse::<usize>().ok())
    {
        let target = app
            .state::<HubState>()
            .apps
            .get(n.wrapping_sub(1))
            .map(|a| a.id.clone());
        if let Some(app_id) = target {
            let _ = launcher::open_app(app, &app_id, false);
        }
        return;
    }
    if let Some(app_id) = id.strip_prefix(OPEN_PREFIX) {
        let _ = launcher::open_app(app, app_id, false);
        return;
    }
    if let Some(app_id) = id.strip_prefix(NEW_WINDOW_PREFIX) {
        let _ = launcher::open_app(app, app_id, true);
        return;
    }
    match id {
        "show-hub" => launcher::show_hub(app),
        "settings" => {
            launcher::show_hub(app);
            let _ = app.emit_to(HUB_LABEL, "navigate", "settings");
        }
        "help:site" => {
            let _ = launcher::open_external(app, "https://neokit.org");
        }
        "help:github" => {
            let _ = launcher::open_external(app, "https://github.com/arc360alt/NeoKit");
        }
        "reload" | "back" | "forward" => {
            // The hub reloads too; handy while developing.
            let target = from.cloned().or_else(|| {
                focused_app_window(app).or_else(|| {
                    app.get_webview_window(HUB_LABEL)
                        .filter(|w| w.is_focused().unwrap_or(false))
                })
            });
            if let Some(w) = target {
                let _ = match id {
                    "reload" => w.reload(),
                    "back" => w.eval("history.back()"),
                    _ => w.eval("history.forward()"),
                };
            }
        }
        "zoom-in" | "zoom-out" | "zoom-reset" => {
            let target = match from {
                Some(w) => Some(w.clone()).filter(|w| w.label() != HUB_LABEL),
                None => focused_app_window(app),
            };
            if let Some(w) = target {
                let step = match id {
                    "zoom-in" => Some(0.1),
                    "zoom-out" => Some(-0.1),
                    _ => None,
                };
                let level = app.state::<HubState>().adjust_zoom(w.label(), step);
                let _ = w.set_zoom(level);
            }
        }
        "fullscreen" => {
            if let Some(w) = from {
                let on = w.is_fullscreen().unwrap_or(false);
                let _ = w.set_fullscreen(!on);
            }
        }
        _ => {}
    }
}
