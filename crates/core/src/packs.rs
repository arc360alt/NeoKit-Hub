//! App packs: static builds of the NeoKit apps (from `scripts/build-packs.mjs`),
//! listed in a manifest: `{ "packs": { "<id>": { version, url, sha256, size, ... } } }`.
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
        if !digest.eq_ignore_ascii_case(&pack.sha256) {
            let _ = fs::remove_file(&zip_path);
            anyhow::bail!("the download was corrupted (checksum mismatch), try again");
        }

        progress(Progress { phase: Phase::Installing, received, total });
        let staging = root.join(format!(".staging-{id}"));
        let extracted = extract(&zip_path, &staging);
        let _ = fs::remove_file(&zip_path);
        extracted?;

        let info: InstalledPack = fs::read_to_string(staging.join(PACK_INFO_FILE))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .ok_or_else(|| anyhow::anyhow!("the download isn't a NeoKit app pack"))?;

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

    /// Extracts a pack, refusing entries that would escape the target folder.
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
            std::io::copy(&mut entry, &mut fs::File::create(&out)?)?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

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
