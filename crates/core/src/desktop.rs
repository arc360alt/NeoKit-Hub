//! Puts installed apps in the system's app menu, so they start like any other
//! program, without opening the hub first.
//!
//! Linux:   ~/.local/share/applications/neokit-<id>.desktop (+ an icon)
//! Windows: Start menu > NeoKit > <App>.cmd shortcut
//! macOS:   ~/Applications/NeoKit/<App>.app (a tiny launcher bundle)
//!
//! Every entry runs the hub with `--open <id>`, which starts the runtime and
//! exits; so the entries keep working when the runtime moves or updates.

use crate::AppEntry;
#[allow(unused_imports)]
use std::{fs, path::PathBuf};

/// The program the menu entries run: the AppImage when running from one
/// (its mount point changes every launch), else this executable.
pub fn launcher_path() -> PathBuf {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_else(|| PathBuf::from("neokit"))
}

/// An app icon: the single-colour logo on a dark rounded tile.
pub fn icon_svg(logo_svg: &str) -> String {
    let inner = logo_svg
        .find('>')
        .and_then(|start| {
            let end = logo_svg.rfind("</svg>")?;
            Some(&logo_svg[start + 1..end])
        })
        .unwrap_or("");
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
<rect x="8" y="8" width="240" height="240" rx="56" fill="#232323"/>
<g transform="translate(64 64) scale(4)">{inner}</g>
</svg>
"##
    )
}

/// Creates or refreshes an app's menu entry. `logo_svg` is its logo file.
pub fn install(entry: &AppEntry, logo_svg: &str) -> anyhow::Result<()> {
    platform::install(entry, logo_svg)
}

/// Removes an app's menu entry (no error if there is none).
pub fn remove(id: &str) {
    platform::remove(id)
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use super::*;

    fn applications_dir() -> PathBuf {
        dirs::data_dir().unwrap_or_default().join("applications")
    }

    fn icon_path(id: &str) -> PathBuf {
        dirs::data_dir()
            .unwrap_or_default()
            .join("icons/hicolor/scalable/apps")
            .join(format!("neokit-{id}.svg"))
    }

    fn desktop_path(id: &str) -> PathBuf {
        applications_dir().join(format!("neokit-{id}.desktop"))
    }

    /// Quotes an Exec argument as the desktop entry spec asks.
    fn quote(arg: &str) -> String {
        if !arg.contains(|c: char| c.is_whitespace() || "\"'`$\\<>~|&;*?#()".contains(c)) {
            return arg.to_string();
        }
        let mut out = String::from("\"");
        for c in arg.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                out.push('\\');
            }
            out.push(c);
        }
        out.push('"');
        // The Exec key is itself an escaped string: backslashes double again.
        out.replace('\\', "\\\\")
    }

    pub fn install(entry: &AppEntry, logo_svg: &str) -> anyhow::Result<()> {
        let icon = icon_path(&entry.id);
        fs::create_dir_all(icon.parent().unwrap())?;
        fs::write(&icon, icon_svg(logo_svg))?;
        let file = desktop_file(entry, &launcher_path().to_string_lossy(), &icon.to_string_lossy());
        let path = desktop_path(&entry.id);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, file)?;
        // Most launchers notice new files by themselves; this makes sure.
        let _ = std::process::Command::new("update-desktop-database")
            .arg(applications_dir())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        Ok(())
    }

    /// The .desktop file for an app, run through `launcher`.
    fn desktop_file(entry: &AppEntry, launcher: &str, icon: &str) -> String {
        let launcher = quote(launcher);
        let exec = format!("{launcher} --open {}", entry.id);
        // Right-click actions on the launcher entry: one per shortcut.
        let actions: String = entry
            .shortcuts
            .iter()
            .map(|s| {
                format!(
                    "\n[Desktop Action {}]\nName={}\nExec={launcher} --open {} --path {}\n",
                    s.id,
                    s.name.replace(['\n', '\r'], " "),
                    s.target(&entry.id),
                    quote(&s.path)
                )
            })
            .collect();
        let action_ids: String = entry.shortcuts.iter().map(|s| format!("{};", s.id)).collect();
        let one_line = |s: &str| s.replace(['\n', '\r'], " ");
        format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name={name}\n\
             GenericName={kind}\n\
             Comment={tagline}\n\
             Exec={exec}\n\
             Icon={icon}\n\
             Terminal=false\n\
             Categories={categories}\n\
             StartupWMClass={wm_class}\n\
             X-NeoKit-App={id}\n\
             {action_line}{actions}",
            name = one_line(&entry.name),
            kind = one_line(&entry.kind),
            tagline = one_line(&entry.tagline),
            icon = icon,
            categories = if entry.desktop_categories.is_empty() {
                "Utility;"
            } else {
                &entry.desktop_categories
            },
            id = entry.id,
            wm_class = entry.wm_class(),
            action_line = if action_ids.is_empty() { String::new() } else { format!("Actions={action_ids}\n") },
        )
    }

    pub fn remove(id: &str) {
        let _ = fs::remove_file(desktop_path(id));
        let _ = fs::remove_file(icon_path(id));
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn desktop_entry_with_tool_actions() {
            let registry = crate::Registry::load();
            let file = super::desktop_file(registry.app("neotool").unwrap(), "/opt/neo kit/neokit", "/i.svg");
            assert!(file.contains("Exec=\"/opt/neo kit/neokit\" --open neotool\n"), "{file}");
            assert!(file.contains("Actions=record;palette;convert;h264;font;\n"), "{file}");
            assert!(file.contains("[Desktop Action record]\nName=Screen Recorder\nExec=\"/opt/neo kit/neokit\" --open neotool --path /record\n"), "{file}");
            assert!(file.contains("StartupWMClass=neokit-neotool\n"));
            let scatter = super::desktop_file(registry.app("scatter").unwrap(), "/usr/bin/neokit", "/i.svg");
            assert!(scatter.contains("StartupWMClass=scatter\n"), "{scatter}");
            assert!(scatter.contains("Exec=/usr/bin/neokit --open scatter\n"), "{scatter}");
            let cut = super::desktop_file(registry.app("neocut").unwrap(), "/usr/bin/neokit", "/i.svg");
            assert!(cut.contains("Actions=h264;\n"), "{cut}");
            assert!(cut.contains("Exec=/usr/bin/neokit --open neotool --path /h264\n"), "{cut}");
            let image = super::desktop_file(registry.app("neoimage").unwrap(), "/usr/bin/neokit", "/i.svg");
            assert!(!image.contains("Actions="));
        }

        #[test]
        fn quotes_exec_args() {
            assert_eq!(super::quote("/usr/bin/neokit"), "/usr/bin/neokit");
            assert_eq!(
                super::quote("/home/a b/neokit"),
                "\"/home/a b/neokit\""
            );
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;

    fn shortcut_path(entry_name: &str) -> PathBuf {
        dirs::data_dir()
            .unwrap_or_default()
            .join(r"Microsoft\Windows\Start Menu\Programs\NeoKit")
            .join(format!("{entry_name}.cmd"))
    }

    pub fn install(entry: &AppEntry, _logo_svg: &str) -> anyhow::Result<()> {
        // A .cmd keeps this dependency-free; it opens no console window
        // because the hub is a GUI program and `start` returns immediately.
        let path = shortcut_path(&entry.name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(
            &path,
            format!(
                "@start \"\" \"{}\" --open {}\r\n",
                launcher_path().display(),
                entry.id
            ),
        )?;
        Ok(())
    }

    pub fn remove(id: &str) {
        let registry = crate::Registry::load();
        if let Some(entry) = registry.app(id) {
            let _ = fs::remove_file(shortcut_path(&entry.name));
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;

    fn bundle_path(entry_name: &str) -> PathBuf {
        dirs::home_dir()
            .unwrap_or_default()
            .join("Applications/NeoKit")
            .join(format!("{entry_name}.app"))
    }

    pub fn install(entry: &AppEntry, _logo_svg: &str) -> anyhow::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let bundle = bundle_path(&entry.name);
        let macos = bundle.join("Contents/MacOS");
        fs::create_dir_all(&macos)?;
        fs::write(
            bundle.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>{name}</string>
<key>CFBundleIdentifier</key><string>org.neokit.app.{id}</string>
<key>CFBundleExecutable</key><string>launch</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
"#,
                name = entry.name,
                id = entry.id
            ),
        )?;
        let script = macos.join("launch");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nexec \"{}\" --open {}\n",
                launcher_path().display(),
                entry.id
            ),
        )?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
        Ok(())
    }

    pub fn remove(id: &str) {
        let registry = crate::Registry::load();
        if let Some(entry) = registry.app(id) {
            let _ = fs::remove_dir_all(bundle_path(&entry.name));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn wraps_logo_in_tile() {
        let svg = super::icon_svg(r#"<svg viewBox="0 0 32 32"><path d="M0 0"/></svg>"#);
        assert!(svg.contains(r#"<g transform="translate(64 64) scale(4)"><path d="M0 0"/></g>"#));
    }
}
