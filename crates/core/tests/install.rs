//! Installs a pack from a local manifest, serves it and removes it, in a
//! temporary data folder. (One test per file: it sets XDG_DATA_HOME.)
#![cfg(all(feature = "net", target_os = "linux"))]

use neokit_core::{packs, paths, serve, Registry};
use std::{fs, io::Write};

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn install_serve_uninstall() {
    let root = std::env::temp_dir().join(format!("neokit-install-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    std::env::set_var("XDG_DATA_HOME", root.join("data"));
    std::env::set_var("HOME", &root); // keep menu entries in the temp folder too

    // A pack zip like scripts/build-packs.mjs makes.
    let mut zip_bytes = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut zip_bytes));
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("neokit-pack.json", opts).unwrap();
        zip.write_all(br#"{"version":"7","appVersion":"1.2.3"}"#).unwrap();
        zip.start_file("projects.html", opts).unwrap();
        zip.write_all(b"PROJECTS").unwrap();
        zip.finish().unwrap();
    }
    fs::write(root.join("neocut-7.zip"), &zip_bytes).unwrap();
    let manifest = serde_json::json!({ "packs": { "neocut": {
        "version": "7", "url": "neocut-7.zip", "sha256": sha256_hex(&zip_bytes), "size": zip_bytes.len()
    }}});
    fs::write(root.join("manifest.json"), manifest.to_string()).unwrap();

    let list = packs::fetch_manifest(&root.join("manifest.json").to_string_lossy()).unwrap();
    let pack = &list["neocut"];
    assert_eq!(pack.url, root.join("neocut-7.zip").to_string_lossy());

    let mut phases = Vec::new();
    let info = packs::install("neocut", pack, |p| phases.push(p.phase)).unwrap();
    assert_eq!(info.version, "7");
    assert!(phases.contains(&packs::Phase::Installing));
    assert_eq!(paths::app_dir("neocut"), root.join("data/neokit/apps/neocut"));
    assert_eq!(packs::installed("neocut").unwrap().app_version, "1.2.3");

    let registry = Registry::load();
    let res = serve::serve(registry.app("neocut").unwrap(), "/projects", None);
    assert_eq!((res.status, res.body), (200, b"PROJECTS".to_vec()));

    // A corrupted download is refused and leaves the installed copy alone.
    let mut bad = pack.clone();
    bad.sha256 = "0".repeat(64);
    assert!(packs::install("neocut", &bad, |_| {}).is_err());
    assert!(packs::installed("neocut").is_some());

    packs::uninstall("neocut", true).unwrap();
    assert!(packs::installed("neocut").is_none());
    fs::remove_dir_all(&root).unwrap();
}
