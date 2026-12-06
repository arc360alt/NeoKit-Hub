fn main() {
    // Declaring the app's commands generates `allow-<command>` permissions, so
    // the hub UI and the app windows can each be granted only what they need.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "list_apps",
            "open_app",
            "open_in_browser",
            "open_external",
            "get_settings",
            "set_settings",
            "shell_bridge",
            "pack_status",
            "check_packs",
            "install_pack",
            "uninstall_pack",
            "menu_action",
        ]),
    ))
    .expect("failed to run tauri-build");
}
