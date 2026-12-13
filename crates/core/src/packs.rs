//! App packs: static builds of the NeoKit apps (from `scripts/build-packs.mjs`),
//! listed in a manifest: `{ "packs": { "<id>": { version, url, sha256, size, ... } } }`.
//!
//! Native apps (an `AppEntry` with `native`, e.g. Scatter) come from the
//! latest GitHub release of their repository instead; they are described
//! with the same `RemotePack`, so installing and updating work the same.
//!
//! Installing downloads a pack, checks its SHA-256, unpacks it to a staging
//! folder and swaps it in, so a half-installed app is never run.

use crate::paths;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};
#[cfg(feature = "net")]
use std::collections::HashMap;

pub const PACK_INFO_FILE: &str = "neokit-pack.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePack {
    pub version: String,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub commit: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub unpacked_size: u64,
    /// Set for a native app's release download: an archive of the program
    /// (`zip` or `tar.gz`) rather than a NeoKit pack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_archive: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPack {
    pub version: String,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub commit: String,
    #[serde(default)]
    pub built_at: String,
}

/// The installed version of an app, if it is installed.
pub fn installed(id: &str) -> Option<InstalledPack> {
    fs::read_to_string(paths::app_dir(id).join(PACK_INFO_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

/// Bytes on disk of an installed app.
pub fn disk_size(id: &str) -> u64 {
    dir_size(&paths::app_dir(id))
}

/// Removes an installed app's files. Its projects (the profile) are kept
/// unless `keep_data` is false.
pub fn uninstall(id: &str, keep_data: bool) -> anyhow::Result<()> {
    let dir = paths::app_dir(id);
    if dir.exists() {
        // Move aside first so a half-deleted copy is never run.
        let trash = paths::apps_dir().join(format!(".trash-{id}"));
        let _ = fs::remove_dir_all(&trash);
        fs::rename(&dir, &trash)?;
        let _ = fs::remove_dir_all(&trash);
    }
    if !keep_data {
        let _ = fs::remove_dir_all(paths::profile_dir(id));
    }
    crate::desktop::remove(id);
    Ok(())
}

/// Clears leftovers of installs that were interrupted.
pub fn clean_leftovers() {
    if let Ok(entries) = fs::read_dir(paths::apps_dir()) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with('.') {
                let _ = fs::remove_dir_all(e.path()).or_else(|_| fs::remove_file(e.path()));
            }
        }
    }
}

fn dir_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| match e.file_type() {
                    Ok(t) if t.is_dir() => dir_size(&e.path()),
                    _ => e.metadata().map(|m| m.len()).unwrap_or(0),
                })
                .sum()
        })
        .unwrap_or(0)
}

#[cfg(feature = "net")]
pub use net::*;

#[cfg(feature = "net")]
mod net {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        io::{Read, Write},
        path::PathBuf,
        time::{Duration, Instant},
    };

    #[derive(Debug, Deserialize)]
    struct Manifest {
        packs: HashMap<String, RemotePack>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Phase {
        Downloading,
        Verifying,
        Installing,
    }

    #[derive(Debug, Clone, Copy)]
    pub struct Progress {
        pub phase: Phase,
        pub received: u64,
        pub total: u64,
    }

    fn agent() -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .user_agent(concat!("NeoKitHub/", env!("CARGO_PKG_VERSION")))
            .build()
            .into()
    }

    fn is_http(url: &str) -> bool {
        url.starts_with("http://") || url.starts_with("https://")
    }

    fn local_path(url: &str) -> PathBuf {
        PathBuf::from(url.strip_prefix("file://").unwrap_or(url))
    }

    /// Everything that can be installed: the pack list for web apps, plus the
    /// latest GitHub release of each native app that has a build for this
    /// system. Returns what it found, and an error message if part of it
    /// couldn't be fetched.
    pub fn fetch_available(
        manifest_url: &str,
        apps: &[crate::AppEntry],
    ) -> (HashMap<String, RemotePack>, Option<String>) {
        let mut errors = Vec::new();
        let mut list = fetch_manifest(manifest_url).unwrap_or_else(|e| {
            errors.push(e.to_string());
            HashMap::new()
        });
        for app in apps.iter().filter(|a| a.native.is_some()) {
            // A native app's pack-list entry (an old web build) never applies.
            list.remove(&app.id);
            if app.native_build().is_none() {
                continue;
            }
            match fetch_native(app) {
                Ok(pack) => {
                    list.insert(app.id.clone(), pack);
                }
                Err(e) => errors.push(format!("{}: {e}", app.name)),
            }
        }
        (list, (!errors.is_empty()).then(|| errors.join("; ")))
    }

    /// The latest GitHub release of a native app, as a download for this system.
    pub fn fetch_native(app: &crate::AppEntry) -> anyhow::Result<RemotePack> {
        let native = app.native.as_ref().ok_or_else(|| anyhow::anyhow!("not a native app"))?;
        let build = app
            .native_build()
            .ok_or_else(|| anyhow::anyhow!("no build for {}", crate::registry::device_name()))?;
        let url = format!("https://api.github.com/repos/{}/releases/latest", native.repo);
        let text = agent()
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .call()
            .map_err(|e| anyhow::anyhow!("couldn't check for the latest version: {e}"))?
            .body_mut()
            .read_to_string()?;
        native_pack_from_release(&text, &build.asset)
    }

    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        #[serde(default)]
        assets: Vec<Asset>,
    }

    #[derive(Deserialize)]
    struct Asset {
        name: String,
        browser_download_url: String,
        size: u64,
        /// `sha256:<hex>`, on assets uploaded since mid-2025.
        #[serde(default)]
        digest: Option<String>,
    }

    /// Picks `asset` out of a GitHub release (the API's JSON).
    pub(crate) fn native_pack_from_release(json: &str, asset: &str) -> anyhow::Result<RemotePack> {
        let release: Release =
            serde_json::from_str(json).map_err(|e| anyhow::anyhow!("unexpected reply from GitHub: {e}"))?;
        let file = release
            .assets
            .iter()
            .find(|a| a.name == asset)
            .ok_or_else(|| anyhow::anyhow!("the latest release ({}) has no {asset}", release.tag_name))?;
        let archive = if asset.ends_with(".zip") {
            "zip"
        } else if asset.ends_with(".tar.gz") || asset.ends_with(".tgz") {
            "tar.gz"
        } else {
            anyhow::bail!("{asset} is neither a .zip nor a .tar.gz");
        };
        Ok(RemotePack {
            version: release.tag_name.clone(),
            app_version: release.tag_name.clone(),
            commit: String::new(),
            url: file.browser_download_url.clone(),
            sha256: file
                .digest
                .as_deref()
                .and_then(|d| d.strip_prefix("sha256:"))
                .unwrap_or_default()
                .to_string(),
            size: file.size,
            unpacked_size: 0,
            native_archive: Some(archive.to_string()),
        })
    }

    /// Fetches the pack list. Relative pack URLs resolve against its location.
    pub fn fetch_manifest(url: &str) -> anyhow::Result<HashMap<String, RemotePack>> {
        let text = if is_http(url) {
            agent()
                .get(url)
                .call()
                .map_err(|e| anyhow::anyhow!("couldn't download the app list: {e}"))?
                .body_mut()
                .read_to_string()?
        } else {
            let path = local_path(url);
            fs::read_to_string(&path)
                .map_err(|e| anyhow::anyhow!("couldn't read {}: {e}", path.display()))?
        };
        let manifest: Manifest =
            serde_json::from_str(&text).map_err(|e| anyhow::anyhow!("invalid app list: {e}"))?;
        Ok(manifest
            .packs
            .into_iter()
            .map(|(id, mut pack)| {
                pack.url = resolve(url, &pack.url);
                (id, pack)
            })
            .collect())
    }

    /// Downloads, verifies and installs a pack. Blocking; run it off the UI thread.
    pub fn install(
        id: &str,
        pack: &RemotePack,
        mut progress: impl FnMut(Progress),
    ) -> anyhow::Result<InstalledPack> {
        let root = paths::apps_dir();
        fs::create_dir_all(&root)?;
        let zip_path = root.join(format!(".download-{id}.zip"));
        let mut hasher = Sha256::new();
        let mut received = 0u64;
        let total = pack.size;

        {
            let mut reader: Box<dyn Read> = if is_http(&pack.url) {
                let resp = agent()
                    .get(&pack.url)
                    .call()
                    .map_err(|e| anyhow::anyhow!("download failed: {e}"))?;
                Box::new(resp.into_body().into_reader())
            } else {
                Box::new(fs::File::open(local_path(&pack.url))?)
            };
            let mut file = fs::File::create(&zip_path)?;
            let mut buf = vec![0u8; 256 * 1024];
            let mut last = Instant::now();
            loop {
                let n = reader
                    .read(&mut buf)
                    .map_err(|e| anyhow::anyhow!("download interrupted: {e}"))?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                file.write_all(&buf[..n])?;
                received += n as u64;
                if last.elapsed() > Duration::from_millis(100) {
                    last = Instant::now();
                    progress(Progress { phase: Phase::Downloading, received, total });
                }
            }
            file.sync_all()?;
        }

        progress(Progress { phase: Phase::Verifying, received, total });
        let digest: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        // Old GitHub release assets have no published checksum: then at
        // least the size must match.
        let intact = if pack.sha256.is_empty() {
            pack.native_archive.is_some() && received == pack.size
        } else {
            digest.eq_ignore_ascii_case(&pack.sha256)
        };
        if !intact {
            let _ = fs::remove_file(&zip_path);
            anyhow::bail!("the download was corrupted (checksum mismatch), try again");
        }

        progress(Progress { phase: Phase::Installing, received, total });
        let staging = root.join(format!(".staging-{id}"));
        let extracted = match pack.native_archive.as_deref() {
            Some("tar.gz") => extract_tar_gz(&zip_path, &staging),
            _ => extract(&zip_path, &staging),
        };
        let _ = fs::remove_file(&zip_path);
        extracted?;

        let info = if pack.native_archive.is_some() {
            // A program from a GitHub release: record which release it is.
            let info = InstalledPack {
                version: pack.version.clone(),
                app_version: pack.app_version.clone(),
                commit: pack.commit.clone(),
                built_at: String::new(),
            };
            fs::write(staging.join(PACK_INFO_FILE), serde_json::to_string_pretty(&info)?)?;
            info
        } else {
            fs::read_to_string(staging.join(PACK_INFO_FILE))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .ok_or_else(|| anyhow::anyhow!("the download isn't a NeoKit app pack"))?
        };

        // Swap the new copy in.
        let dir = paths::app_dir(id);
        let old = root.join(format!(".old-{id}"));
        let _ = fs::remove_dir_all(&old);
        if dir.exists() {
            fs::rename(&dir, &old)?;
        }
        if let Err(e) = fs::rename(&staging, &dir) {
            let _ = fs::rename(&old, &dir);
            return Err(e.into());
        }
        let _ = fs::remove_dir_all(&old);
        Ok(info)
    }

    /// Resolves a pack URL from the manifest against the manifest's location.
    pub(crate) fn resolve(base: &str, url: &str) -> String {
        if is_http(url) || url.starts_with("file://") || Path::new(url).is_absolute() {
            return url.to_string();
        }
        if is_http(base) {
            return match base.rfind('/') {
                Some(i) if i > "https://".len() => format!("{}/{}", &base[..i], url),
                _ => format!("{}/{}", base.trim_end_matches('/'), url),
            };
        }
        local_path(base)
            .parent()
            .map(|p| p.join(url).to_string_lossy().into_owned())
            .unwrap_or_else(|| url.to_string())
    }

    /// Extracts a `.tar.gz` (a native app), keeping file permissions.
    /// Entries that would escape the target folder are refused.
    fn extract_tar_gz(path: &Path, target: &Path) -> anyhow::Result<()> {
        let _ = fs::remove_dir_all(target);
        fs::create_dir_all(target)?;
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(fs::File::open(path)?));
        archive.set_preserve_permissions(true);
        for entry in archive.entries().map_err(|e| anyhow::anyhow!("not a valid archive: {e}"))? {
            let mut entry = entry.map_err(|e| anyhow::anyhow!("not a valid archive: {e}"))?;
            if !entry.unpack_in(target)? {
                anyhow::bail!("unsafe path in archive: {:?}", entry.path()?);
            }
        }
        Ok(())
    }

    /// Extracts a zip (a pack or a native app), refusing entries that would
    /// escape the target folder. Keeps Unix permissions and symlinks
    /// (programs, and macOS app bundles).
    fn extract(zip_path: &Path, target: &Path) -> anyhow::Result<()> {
        let _ = fs::remove_dir_all(target);
        fs::create_dir_all(target)?;
        let mut archive = zip::ZipArchive::new(fs::File::open(zip_path)?)
            .map_err(|e| anyhow::anyhow!("not a valid app pack: {e}"))?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let Some(rel) = entry.enclosed_name() else {
                anyhow::bail!("unsafe path in pack: {:?}", entry.name());
            };
            let out = target.join(rel);
            if entry.is_dir() {
                fs::create_dir_all(&out)?;
                continue;
            }
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            #[cfg(unix)]
            if entry.is_symlink() {
                let mut link = String::new();
                entry.read_to_string(&mut link)?;
                let resolved = out.parent().unwrap_or(target).join(&link);
                if Path::new(&link).is_absolute() || !normalized_within(&resolved, target) {
                    anyhow::bail!("unsafe link in archive: {:?}", entry.name());
                }
                std::os::unix::fs::symlink(&link, &out)?;
                continue;
            }
            std::io::copy(&mut entry, &mut fs::File::create(&out)?)?;
            #[cfg(unix)]
            if let Some(mode) = entry.unix_mode() {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&out, fs::Permissions::from_mode(mode & 0o777))?;
            }
        }
        Ok(())
    }

    /// Whether `path` (with `..` worked out) stays inside `root`.
    #[cfg(unix)]
    fn normalized_within(path: &Path, root: &Path) -> bool {
        use std::path::Component;
        let mut parts: Vec<Component> = Vec::new();
        for c in path.components() {
            match c {
                Component::ParentDir => {
                    if parts.pop().is_none() {
                        return false;
                    }
                }
                Component::CurDir => {}
                c => parts.push(c),
            }
        }
        parts.iter().collect::<PathBuf>().starts_with(root)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn native_release_asset() {
            let json = r#"{"tag_name":"build-00cc045","assets":[
                {"name":"scatter-linux-x86_64.tar.gz","browser_download_url":"https://github.com/x/y/releases/download/build-00cc045/scatter-linux-x86_64.tar.gz","size":24274995,"digest":"sha256:bf33"},
                {"name":"scatter-windows-x86_64.zip","browser_download_url":"https://e/w.zip","size":5}]}"#;
            let pack = native_pack_from_release(json, "scatter-linux-x86_64.tar.gz").unwrap();
            assert_eq!(pack.version, "build-00cc045");
            assert_eq!(pack.sha256, "bf33");
            assert_eq!(pack.size, 24274995);
            assert_eq!(pack.native_archive.as_deref(), Some("tar.gz"));
            let win = native_pack_from_release(json, "scatter-windows-x86_64.zip").unwrap();
            assert_eq!((win.sha256.as_str(), win.native_archive.as_deref()), ("", Some("zip")));
            assert!(native_pack_from_release(json, "scatter-macos-arm64.zip").is_err());
        }

        #[cfg(unix)]
        #[test]
        fn zip_keeps_modes_and_safe_links() {
            use std::io::Write;
            use std::os::unix::fs::PermissionsExt;
            let dir = std::env::temp_dir().join(format!("neokit-zip-test-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let make = |name: &str, link: &str| {
                let path = dir.join(name);
                let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
                let exe = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
                zip.start_file("App.app/Contents/MacOS/app", exe).unwrap();
                zip.write_all(b"#!/bin/sh\n").unwrap();
                zip.add_symlink("App.app/Contents/Current", link, zip::write::SimpleFileOptions::default())
                    .unwrap();
                zip.finish().unwrap();
                path
            };

            let good = make("good.zip", "MacOS");
            extract(&good, &dir.join("good")).unwrap();
            let exe = dir.join("good/App.app/Contents/MacOS/app");
            assert_eq!(fs::metadata(&exe).unwrap().permissions().mode() & 0o777, 0o755);
            assert!(dir.join("good/App.app/Contents/Current/app").is_file());

            let bad = make("bad.zip", "../../../outside");
            assert!(extract(&bad, &dir.join("bad")).is_err());
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn resolves_relative_pack_urls() {
            assert_eq!(
                resolve("https://example.com/releases/manifest.json", "neocut-1.zip"),
                "https://example.com/releases/neocut-1.zip"
            );
            assert_eq!(resolve("/tmp/packs/manifest.json", "a.zip"), "/tmp/packs/a.zip");
            assert_eq!(resolve("/tmp/m.json", "https://x/a.zip"), "https://x/a.zip");
        }
    }
}
