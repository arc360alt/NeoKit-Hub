//! NeoKit runtime: runs one installed NeoKit app in its own window.
//!
//!   neokit-runtime --app=<id>              open an installed app
//!   neokit-runtime --app=<id> --url=<url>  open another source (while developing an app)
//!   neokit-runtime --app=<id> --path=/x    open on one of the app's pages
//!   neokit-runtime --app=<id> -- <flags>   pass Chromium/Electron flags through
//!   neokit-runtime --electron-dir          print where the build put Electron (for packaging)
//!
//! This program checks the app is installed, serves its files (with the rules
//! in `neokit_core::serve`) on a private loopback port, and starts the bundled
//! Electron (`electron/` next to this executable, see build.rs) with
//! `electron/main.js` as its app. The page sees the app at
//! `https://<id>.localhost/`: main.js forwards that host's requests here.
//! Each app keeps its projects in its own profile folder. Starting an app
//! that is already running opens another window of it (Electron hands over).

// No console window on Windows (the hub starts this program).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use neokit_core::{paths, serve, AppEntry, Registry};
use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    path::PathBuf,
    process::{Command, ExitCode},
    sync::Arc,
};

fn main() -> ExitCode {
    let all: Vec<String> = std::env::args().skip(1).collect();
    if all.first().map(String::as_str) == Some("--electron-dir") {
        // For packaging: the Electron folder to ship next to this program.
        println!("{BUILT_ELECTRON_DIR}");
        return ExitCode::SUCCESS;
    }
    // Everything after `--` goes to Electron/Chromium as is (e.g. --remote-debugging-port=9222).
    let (args, passthrough) = match all.iter().position(|a| a == "--") {
        Some(i) => (all[..i].to_vec(), all[i + 1..].to_vec()),
        None => (all, Vec::new()),
    };
    let arg = |name: &str| {
        let flag = format!("--{name}");
        args.iter().enumerate().find_map(|(i, a)| {
            a.strip_prefix(&format!("{flag}="))
                .map(str::to_string)
                .or_else(|| (a == &flag).then(|| args.get(i + 1).cloned()).flatten())
        })
    };

    let registry = Registry::load();
    let id = arg("app").unwrap_or_default();
    let Some(entry) = registry.app(&id).cloned() else {
        eprintln!(
            "neokit-runtime: unknown app \"{id}\". Use --app=<id> with one of: {}",
            registry.apps.iter().map(|a| a.id.as_str()).collect::<Vec<_>>().join(", ")
        );
        return ExitCode::from(2);
    };

    let dev_url = arg("url").filter(|u| !u.is_empty());
    let (origin, start_url, server) = match &dev_url {
        Some(url) => (origin_of(url).to_string(), url.clone(), None),
        None => {
            if entry.native.is_some() {
                eprintln!("neokit-runtime: {} is a native app; start it with `neokit --open {id}`.", entry.name);
                return ExitCode::from(2);
            }
            if neokit_core::packs::installed(&id).is_none() {
                eprintln!("neokit-runtime: {} isn't installed. Install it from NeoKit Hub.", entry.name);
                return ExitCode::from(1);
            }
            let origin = neokit_core::app_origin(&id);
            let path = arg("path").filter(|p| p.starts_with('/')).unwrap_or_else(|| entry.start_path.clone());
            let start = format!("{origin}{path}");
            match start_file_server(&entry) {
                Ok(server) => (origin, start, Some(server)),
                Err(e) => {
                    eprintln!("neokit-runtime: couldn't start serving {}: {e}", entry.name);
                    return ExitCode::from(1);
                }
            }
        }
    };

    let electron = electron_path();
    if !electron.is_file() {
        eprintln!(
            "neokit-runtime: Electron is missing (looked for {}). Build with `cargo build -p neokit-runtime`.",
            electron.display()
        );
        return ExitCode::from(1);
    }

    let profile = paths::profile_dir(&id);
    let _ = std::fs::create_dir_all(&profile);
    let w = entry.window;
    let config = serde_json::json!({
        "id": entry.id,
        "name": entry.name,
        "origin": origin,
        "host": origin.split("://").nth(1).unwrap_or(""),
        "startUrl": start_url,
        "startPath": entry.start_path,
        "webOrigin": entry.origin.trim_end_matches('/'),
        "homePaths": entry.home_paths,
        "webOnlyPaths": entry.web_only_paths,
        "background": entry.background,
        "window": { "width": w.width, "height": w.height, "minWidth": w.min_width, "minHeight": w.min_height },
        "profileDir": profile,
        "downloadsDir": paths::downloads_dir(),
        "wmClass": entry.wm_class(),
        "serverUrl": server.as_ref().map(|s| s.url.clone()),
        "token": server.as_ref().map(|s| s.token.clone()),
    });

    let mut cmd = Command::new(&electron);
    if needs_no_sandbox(&electron) {
        cmd.arg("--no-sandbox");
    }
    let status = cmd
        .args(&passthrough)
        .env("NEOKIT_CONFIG", config.to_string())
        // Never let an inherited setting turn Electron into plain Node.
        .env_remove("ELECTRON_RUN_AS_NODE")
        .status();
    match status {
        Ok(s) if s.success() => ExitCode::SUCCESS,
        Ok(s) => ExitCode::from(s.code().unwrap_or(1).clamp(1, 255) as u8),
        Err(e) => {
            eprintln!("neokit-runtime: couldn't start Electron: {e}");
            ExitCode::from(1)
        }
    }
}

/// Where build.rs unpacked Electron (in Cargo's build folder).
const BUILT_ELECTRON_DIR: &str = env!("NEOKIT_ELECTRON_DIR");

/// The Electron program inside an `electron/` folder.
fn electron_in(dir: &std::path::Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        dir.join("Electron.app/Contents/MacOS/Electron")
    } else if cfg!(target_os = "windows") {
        dir.join("electron.exe")
    } else {
        dir.join("electron")
    }
}

/// NEOKIT_ELECTRON, else the packaged Electron next to this executable
/// (`electron/`, or `Contents/Frameworks/Electron.app` in the macOS app
/// bundle), else the one this build unpacked (`cargo run`).
fn electron_path() -> PathBuf {
    if let Some(p) = std::env::var_os("NEOKIT_ELECTRON") {
        return p.into();
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default();
    let candidates = [
        exe_dir.join("../Frameworks/Electron.app/Contents/MacOS/Electron"),
        electron_in(&exe_dir.join("electron")),
        electron_in(std::path::Path::new(BUILT_ELECTRON_DIR)),
    ];
    let packaged = if cfg!(target_os = "macos") { &candidates[..] } else { &candidates[1..] };
    packaged
        .iter()
        .find(|p| p.is_file())
        .cloned()
        .unwrap_or_else(|| candidates[2].clone())
}

/// Chromium's renderer sandbox on Linux needs either a setuid-root
/// `chrome-sandbox` (only a system package can install one) or unprivileged
/// user namespaces, which some distros (Ubuntu 24.04+) restrict. When neither
/// is available Electron refuses to start, so the sandbox is turned off; the
/// windows only ever run NeoKit's own app code.
fn needs_no_sandbox(electron: &std::path::Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let helper = electron.with_file_name("chrome-sandbox");
        let setuid_root = std::fs::metadata(&helper)
            .map(|m| m.uid() == 0 && m.permissions().mode() & 0o4000 != 0)
            .unwrap_or(false);
        if setuid_root {
            return false;
        }
        let read = |p: &str| std::fs::read_to_string(p).map(|s| s.trim().to_string()).ok();
        let userns_blocked = read("/proc/sys/kernel/unprivileged_userns_clone").as_deref() == Some("0")
            || read("/proc/sys/kernel/apparmor_restrict_unprivileged_userns").as_deref() == Some("1")
            || read("/proc/sys/user/max_user_namespaces").as_deref() == Some("0");
        userns_blocked
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = electron;
        false
    }
}

/// `scheme://host[:port]` of a URL.
fn origin_of(url: &str) -> &str {
    match url.find("://") {
        Some(i) => {
            let rest = &url[i + 3..];
            let end = rest.find(['/', '?', '#']).map(|j| i + 3 + j).unwrap_or(url.len());
            &url[..end]
        }
        None => url.trim_end_matches('/'),
    }
}

struct FileServer {
    url: String,
    token: String,
}

/// Serves the app's files on 127.0.0.1. Only requests carrying the secret
/// token (which main.js adds) are answered.
fn start_file_server(entry: &AppEntry) -> std::io::Result<FileServer> {
    let server = tiny_http::Server::http("127.0.0.1:0")
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    let port = server
        .server_addr()
        .to_ip()
        .map(|a| a.port())
        .ok_or_else(|| std::io::Error::other("no port"))?;
    let token = random_token();
    let server = Arc::new(server);
    for _ in 0..4 {
        let server = server.clone();
        let entry = entry.clone();
        let token = token.clone();
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let _ = answer(request, &entry, &token);
            }
        });
    }
    Ok(FileServer { url: format!("http://127.0.0.1:{port}"), token })
}

fn answer(request: tiny_http::Request, entry: &AppEntry, token: &str) -> std::io::Result<()> {
    let header = |name: &str| {
        request
            .headers()
            .iter()
            .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
            .map(|h| h.value.as_str().to_string())
    };
    if header("x-neokit-token").as_deref() != Some(token) {
        return request.respond(tiny_http::Response::from_string("forbidden").with_status_code(403));
    }
    let url = request.url().to_string();
    let path = url.split(['?', '#']).next().unwrap_or("/");
    let res = serve::serve(entry, path, header("range").as_deref());
    let mut response = tiny_http::Response::from_data(res.body)
        .with_status_code(res.status)
        .with_header(tiny_http::Header::from_bytes("Content-Type", res.mime).unwrap())
        .with_header(tiny_http::Header::from_bytes("Cache-Control", "no-cache").unwrap());
    for (name, value) in res.headers {
        if let Ok(h) = tiny_http::Header::from_bytes(name, value.as_bytes()) {
            response = response.with_header(h);
        }
    }
    request.respond(response)
}

fn random_token() -> String {
    // RandomState is seeded from the OS's random source.
    (0..2)
        .map(|i| {
            let mut h = RandomState::new().build_hasher();
            h.write_u64(i);
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
            format!("{:016x}", h.finish())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins() {
        assert_eq!(origin_of("http://localhost:3000/projects"), "http://localhost:3000");
        assert_eq!(origin_of("https://neocut.localhost"), "https://neocut.localhost");
    }

    #[test]
    fn tokens_differ() {
        assert_ne!(random_token(), random_token());
        assert_eq!(random_token().len(), 32);
    }
}
