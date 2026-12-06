//! NeoKit Hub: installs the NeoKit apps and opens them.
//!
//!   neokit               open the hub
//!   neokit --open <id>                start an installed app (what the system menu entries run)
//!   neokit --open <id> --path <path>  start it on one of its pages (menu entry actions)

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod hub;
mod launch;
mod theme;
mod ui;

use gpui::{px, size, App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds,
    WindowDecorations, WindowOptions};
use neokit_core::Registry;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--open") {
        let id = args.get(1).cloned().unwrap_or_default();
        let path = args
            .iter()
            .position(|a| a == "--path")
            .and_then(|i| args.get(i + 1))
            .map(String::as_str);
        {
            // Start the app and get out of the way; no hub window.
            match launch::start(&id, path) {
                Ok(_) => return,
                Err(e) => {
                    eprintln!("neokit: {e}");
                    std::process::exit(1);
                }
            }
        }
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("neokit            open NeoKit Hub\nneokit --open ID  start an installed app ({})",
            Registry::load().apps.iter().map(|a| a.id.as_str()).collect::<Vec<_>>().join(", "));
        return;
    }

    Application::new()
        .with_assets(assets::Assets)
        .run(|cx: &mut App| {
            assets::load_fonts(cx);
            let bounds = Bounds::centered(None, size(px(1180.), px(780.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("NeoKit Hub".into()),
                        ..Default::default()
                    }),
                    app_id: Some("neokit-hub".into()),
                    window_min_size: Some(size(px(860.), px(560.))),
                    window_decorations: Some(WindowDecorations::Server),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| hub::Hub::new(window, cx)),
            )
            .expect("couldn't open the NeoKit Hub window");
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
}
