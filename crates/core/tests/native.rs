//! Installs the real latest Scatter release from GitHub into a temporary data
//! folder. Needs the network, so it only runs when asked:
//!
//!   cargo test -p neokit-core --features net --test native -- --ignored
//!
//! (One test per file: it sets XDG_DATA_HOME.)
#![cfg(feature = "net")]

use neokit_core::{packs, paths, Registry};
use std::fs;

#[test]
#[ignore = "downloads Scatter's latest release from GitHub"]
fn installs_latest_native_release() {
    let root = std::env::temp_dir().join(format!("neokit-native-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    std::env::set_var("XDG_DATA_HOME", root.join("data"));
    std::env::set_var("HOME", &root);

    let registry = Registry::load();
    let scatter = registry.app("scatter").unwrap();
    let Some(build) = scatter.native_build() else {
        eprintln!("Scatter has no build for this system; nothing to test");
        return;
    };

    // The pack list fails to load here (no such file); Scatter still shows up.
    let (list, error) = packs::fetch_available(&root.join("missing.json").to_string_lossy(), &registry.apps);
    assert!(error.is_some());
    let pack = list.get("scatter").expect("Scatter's latest release");
    assert!(pack.native_archive.is_some());
    println!("latest: {} ({} bytes, sha256 {})", pack.version, pack.size, pack.sha256);

    let mut phases = Vec::new();
    let info = packs::install("scatter", pack, |p| {
        if phases.last() != Some(&p.phase) {
            phases.push(p.phase);
        }
    })
    .unwrap();
    assert_eq!(info.version, pack.version);
    assert_eq!(packs::installed("scatter").unwrap().version, pack.version);

    let exe = paths::app_dir("scatter").join(&build.exe);
    assert!(exe.is_file(), "{} is missing", exe.display());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&exe).unwrap().permissions().mode();
        assert!(mode & 0o111 != 0, "{} isn't executable ({mode:o})", exe.display());
    }

    packs::uninstall("scatter", true).unwrap();
    assert!(packs::installed("scatter").is_none());
    let _ = fs::remove_dir_all(&root);
}
