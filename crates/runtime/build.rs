//! Puts Electron next to the built binaries: `target/<profile>/electron/`.
//!
//! Downloads the pinned release from GitHub once (cached in
//! `target/electron-cache/`), checks it against Electron's published
//! SHA-256 sums, unpacks it, and installs `electron/main.js` as its app.
//! Set NEOKIT_ELECTRON_ZIP to a downloaded zip to build offline.

use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};

const ELECTRON_VERSION: &str = "45.6.1";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=electron/main.js");
    println!("cargo:rerun-if-env-changed=NEOKIT_ELECTRON_ZIP");

    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let platform = match (os.as_str(), arch.as_str()) {
        ("linux", "x86_64") => "linux-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("windows", "x86_64") => "win32-x64",
        ("windows", "aarch64") => "win32-arm64",
        ("macos", "x86_64") => "darwin-x64",
        ("macos", "aarch64") => "darwin-arm64",
        other => panic!("Electron has no build for {other:?}"),
    };
    let zip_name = format!("electron-v{ELECTRON_VERSION}-{platform}.zip");

    // OUT_DIR is target/<profile>/build/<pkg>/out.
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let profile_dir = out.ancestors().nth(3).unwrap().to_path_buf();
    let target_dir = profile_dir.parent().unwrap().to_path_buf();
    let dest = profile_dir.join("electron");
    let stamp = dest.join("neokit-electron-version");
    // Electron lives outside Cargo's own build files, so caches (e.g. CI's
    // rust-cache) and `rm -rf target/*/electron` can drop it while Cargo still
    // thinks this script is up to date. Watching the stamp brings it back:
    // Cargo reruns the script when the file is missing.
    println!("cargo:rerun-if-changed={}", stamp.display());

    if fs::read_to_string(&stamp).ok().as_deref() != Some(ELECTRON_VERSION) {
        let zip = match env::var_os("NEOKIT_ELECTRON_ZIP") {
            Some(path) => fs::read(&path).expect("NEOKIT_ELECTRON_ZIP: can't read file"),
            None => cached_download(&target_dir.join("electron-cache"), &zip_name),
        };
        let _ = fs::remove_dir_all(&dest);
        extract(&zip, &dest);
        fs::write(&stamp, ELECTRON_VERSION).unwrap();
    }

    // The NeoKit app Electron runs: main.js plus a minimal package.json.
    let app_dir = if os == "macos" {
        dest.join("Electron.app/Contents/Resources/app")
    } else {
        dest.join("resources/app")
    };
    fs::create_dir_all(&app_dir).unwrap();
    fs::copy("electron/main.js", app_dir.join("main.js")).unwrap();
    fs::write(
        app_dir.join("package.json"),
        format!(
            r#"{{ "name": "neokit-runtime", "version": "{}", "main": "main.js" }}"#,
            env::var("CARGO_PKG_VERSION").unwrap()
        ),
    )
    .unwrap();
}

fn cached_download(cache: &Path, zip_name: &str) -> Vec<u8> {
    let cached = cache.join(ELECTRON_VERSION).join(zip_name);
    if let Ok(bytes) = fs::read(&cached) {
        return bytes;
    }
    let base = format!("https://github.com/electron/electron/releases/download/v{ELECTRON_VERSION}");
    println!("cargo:warning=Downloading Electron {ELECTRON_VERSION} ({zip_name}), once");

    let sums = get(&format!("{base}/SHASUMS256.txt"));
    let sums = String::from_utf8_lossy(&sums);
    let expected = sums
        .lines()
        .find_map(|l| {
            let (hash, name) = l.split_once(' ')?;
            (name.trim_start_matches([' ', '*']) == zip_name).then(|| hash.to_string())
        })
        .unwrap_or_else(|| panic!("{zip_name} isn't listed in Electron's SHASUMS256.txt"));

    let zip = get(&format!("{base}/{zip_name}"));
    let actual: String = Sha256::digest(&zip).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(actual, expected, "{zip_name}: checksum mismatch, refusing to use it");

    fs::create_dir_all(cached.parent().unwrap()).unwrap();
    fs::write(&cached, &zip).unwrap();
    zip
}

fn get(url: &str) -> Vec<u8> {
    let mut body = Vec::new();
    ureq::get(url)
        .call()
        .unwrap_or_else(|e| panic!("couldn't download {url}: {e}"))
        .into_body()
        .into_reader()
        .read_to_end(&mut body)
        .unwrap_or_else(|e| panic!("couldn't download {url}: {e}"));
    body
}

fn extract(zip: &[u8], dest: &Path) {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).expect("Electron zip is invalid");
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        let Some(rel) = entry.enclosed_name() else { continue };
        let path = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&path).unwrap();
            continue;
        }
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        #[cfg(unix)]
        if entry.is_symlink() {
            // macOS framework bundles are full of symlinks.
            let mut target = String::new();
            entry.read_to_string(&mut target).unwrap();
            let _ = fs::remove_file(&path);
            std::os::unix::fs::symlink(target, &path).unwrap();
            continue;
        }
        let mut file = fs::File::create(&path).unwrap();
        std::io::copy(&mut entry, &mut file).unwrap();
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(mode & 0o777)).unwrap();
        }
    }
}
