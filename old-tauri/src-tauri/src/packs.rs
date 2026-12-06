//! Offline packs: static copies of the NeoKit apps that the hub downloads,
//! keeps on disk and serves to app windows through a per-app URL scheme
//! (`neocut://localhost/...` on macOS/Linux, `http://neocut.localhost/...` on
//! Windows). An installed app works with no internet connection.
//!
//! Packs are built by `scripts/build-packs.mjs` and described by a manifest:
//! `{ "packs": { "<id>": { version, url, sha256, size, unpackedSize, ... } } }`.

use crate::registry::AppEntry;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{
    http::{header, Request, Response, StatusCode},
    AppHandle, Emitter, Manager, Url,
};

pub const PROGRESS_EVENT: &str = "pack-progress";
const PACK_INFO_FILE: &str = "neokit-pack.json";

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

#[derive(Debug, Deserialize)]
struct Manifest {
    packs: HashMap<String, RemotePack>,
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackStatus {
    pub id: String,
    pub installed: Option<InstalledPack>,
    pub available: Option<RemotePack>,
    pub update_available: bool,
    pub busy: bool,
    /// Bytes on disk of the installed copy.
    pub disk_size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub id: String,
    /// "downloading", "verifying", "installing", "done" or "error".
    pub phase: &'static str,
    pub received: u64,
    pub total: u64,
    pub message: Option<String>,
}

pub struct PackStore {
    root: PathBuf,
    busy: Mutex<HashSet<String>>,
    /// Last manifest fetched, and the URL it came from.
    manifest: Mutex<Option<(String, HashMap<String, RemotePack>)>>,
    /// Installed-pack metadata, cached because the protocol handler asks often.
    installed: Mutex<HashMap<String, Option<InstalledPack>>>,
}

/// The origin app windows use for an installed pack.
pub fn pack_origin(id: &str) -> String {
    if cfg!(windows) {
        format!("http://{id}.localhost")
    } else {
        format!("{id}://localhost")
    }
}

impl PackStore {
    pub fn new(app: &AppHandle) -> Self {
        let root = app
            .path()
            .app_local_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("neokit-hub"))
            .join("packs");
        let _ = fs::create_dir_all(&root);
        // Leftovers from an install that was interrupted.
        if let Ok(entries) = fs::read_dir(&root) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    let _ = fs::remove_dir_all(e.path()).or_else(|_| fs::remove_file(e.path()));
                }
            }
        }
        Self {
            root,
            busy: Default::default(),
            manifest: Default::default(),
            installed: Default::default(),
        }
    }

    pub fn dir(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    pub fn installed(&self, id: &str) -> Option<InstalledPack> {
        let mut cache = self.installed.lock().unwrap();
        cache
            .entry(id.to_string())
            .or_insert_with(|| {
                fs::read_to_string(self.dir(id).join(PACK_INFO_FILE))
                    .ok()
                    .and_then(|s| serde_json::from_str(&s).ok())
            })
            .clone()
    }

    fn forget(&self, id: &str) {
        self.installed.lock().unwrap().remove(id);
    }

    pub fn status(&self, id: &str) -> PackStatus {
        let installed = self.installed(id);
        let available = self
            .manifest
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|(_, packs)| packs.get(id).cloned());
        let update_available =
            matches!((&installed, &available), (Some(i), Some(a)) if i.version != a.version);
        PackStatus {
            id: id.to_string(),
            disk_size: if installed.is_some() {
                dir_size(&self.dir(id))
            } else {
                0
            },
            installed,
            available,
            update_available,
            busy: self.busy.lock().unwrap().contains(id),
        }
    }

    /// Downloads the manifest. Relative pack URLs resolve against it.
    pub async fn refresh_manifest(&self, manifest_url: &str) -> Result<(), String> {
        let (text, base) = if is_http(manifest_url) {
            let resp = client()?
                .get(manifest_url)
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .map_err(|e| format!("couldn't download the pack list: {e}"))?;
            let base = resp.url().to_string();
            (resp.text().await.map_err(|e| e.to_string())?, base)
        } else {
            let path = local_path(manifest_url);
            let text = fs::read_to_string(&path)
                .map_err(|e| format!("couldn't read {}: {e}", path.display()))?;
            (text, path.to_string_lossy().into_owned())
        };
        let manifest: Manifest =
            serde_json::from_str(&text).map_err(|e| format!("invalid pack list: {e}"))?;
        let packs = manifest
            .packs
            .into_iter()
            .map(|(id, mut pack)| {
                pack.url = resolve(&base, &pack.url);
                (id, pack)
            })
            .collect();
        *self.manifest.lock().unwrap() = Some((manifest_url.to_string(), packs));
        Ok(())
    }

    pub fn uninstall(&self, id: &str) -> Result<(), String> {
        if self.busy.lock().unwrap().contains(id) {
            return Err("this app is being installed".into());
        }
        let dir = self.dir(id);
        if dir.exists() {
            // Move aside first so a half-deleted copy is never served.
            let trash = self.root.join(format!(".trash-{id}"));
            let _ = fs::remove_dir_all(&trash);
            fs::rename(&dir, &trash).map_err(|e| e.to_string())?;
            let _ = fs::remove_dir_all(&trash);
        }
        self.forget(id);
        Ok(())
    }

    /// Downloads, verifies and installs the latest pack for `id`.
    pub async fn install(&self, app: &AppHandle, id: &str) -> Result<InstalledPack, String> {
        let pack = self
            .status(id)
            .available
            .ok_or_else(|| "no offline version of this app is published yet".to_string())?;
        if !self.busy.lock().unwrap().insert(id.to_string()) {
            return Err("already installing".into());
        }
        let result = self.install_inner(app, id, &pack).await;
        self.busy.lock().unwrap().remove(id);
        let progress = |phase, message| Progress {
            id: id.to_string(),
            phase,
            received: pack.size,
            total: pack.size,
            message,
        };
        match &result {
            Ok(_) => emit(app, progress("done", None)),
            Err(e) => emit(app, progress("error", Some(e.clone()))),
        }
        result
    }

    async fn install_inner(
        &self,
        app: &AppHandle,
        id: &str,
        pack: &RemotePack,
    ) -> Result<InstalledPack, String> {
        let zip_path = self.root.join(format!(".download-{id}.zip"));
        let mut hasher = Sha256::new();
        let mut received: u64 = 0;
        let send = |phase, received| {
            emit(
                app,
                Progress {
                    id: id.to_string(),
                    phase,
                    received,
                    total: pack.size,
                    message: None,
                },
            )
        };

        {
            let mut file = fs::File::create(&zip_path).map_err(|e| e.to_string())?;
            if is_http(&pack.url) {
                let resp = client()?
                    .get(&pack.url)
                    .send()
                    .await
                    .and_then(|r| r.error_for_status())
                    .map_err(|e| format!("download failed: {e}"))?;
                let mut stream = resp.bytes_stream();
                let mut last = Instant::now();
                while let Some(chunk) = stream.next().await {
                    let chunk = chunk.map_err(|e| format!("download interrupted: {e}"))?;
                    hasher.update(&chunk);
                    file.write_all(&chunk).map_err(|e| e.to_string())?;
                    received += chunk.len() as u64;
                    if last.elapsed() > Duration::from_millis(120) {
                        last = Instant::now();
                        send("downloading", received);
                    }
                }
            } else {
                let mut src = fs::File::open(local_path(&pack.url)).map_err(|e| e.to_string())?;
                let mut buf = vec![0u8; 1 << 20];
                loop {
                    let n = src.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    hasher.update(&buf[..n]);
                    file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                    received += n as u64;
                    send("downloading", received);
                }
            }
            file.sync_all().map_err(|e| e.to_string())?;
        }

        send("verifying", received);
        let digest = hex(&hasher.finalize());
        if !digest.eq_ignore_ascii_case(&pack.sha256) {
            let _ = fs::remove_file(&zip_path);
            return Err("the download was corrupted (checksum mismatch); try again".into());
        }

        send("installing", received);
        let staging = self.root.join(format!(".staging-{id}"));
        let zip_for_task = zip_path.clone();
        let staging_for_task = staging.clone();
        tauri::async_runtime::spawn_blocking(move || extract(&zip_for_task, &staging_for_task))
            .await
            .map_err(|e| e.to_string())??;
        let _ = fs::remove_file(&zip_path);

        let info: InstalledPack = fs::read_to_string(staging.join(PACK_INFO_FILE))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .ok_or("the download isn't a NeoKit app pack")?;

        // Swap the new copy in.
        let dir = self.dir(id);
        let old = self.root.join(format!(".old-{id}"));
        let _ = fs::remove_dir_all(&old);
        if dir.exists() {
            fs::rename(&dir, &old).map_err(|e| e.to_string())?;
        }
        if let Err(e) = fs::rename(&staging, &dir) {
            let _ = fs::rename(&old, &dir);
            return Err(e.to_string());
        }
        let _ = fs::remove_dir_all(&old);
        self.forget(id);
        Ok(info)
    }

    /// Serves a file of an installed pack to an app window.
    pub fn serve(&self, entry: &AppEntry, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let dir = self.dir(&entry.id);
        if self.installed(&entry.id).is_none() {
            return text_response(
                StatusCode::NOT_FOUND,
                &format!(
                    "{} isn't installed for offline use. Open NeoKit Hub to install it.",
                    entry.name
                ),
            );
        }
        let raw = request.uri().path();
        let decoded = percent_encoding::percent_decode_str(raw)
            .decode_utf8_lossy()
            .into_owned();
        let Some(rel) = safe_relative(&decoded) else {
            return text_response(StatusCode::BAD_REQUEST, "bad path");
        };

        let mut candidates = file_candidates(&rel);
        // Dynamic routes (e.g. /editor/<project id>) are pre-rendered once for a placeholder id.
        for fb in &entry.offline_fallbacks {
            let prefix = fb.prefix.trim_matches('/');
            if let Some(rest) = rel.strip_prefix(prefix).and_then(|r| r.strip_prefix('/')) {
                let end = rest.find(|c| c == '/' || c == '.').unwrap_or(rest.len());
                if end > 0 && &rest[..end] != fb.placeholder {
                    let rewritten = format!("{prefix}/{}{}", fb.placeholder, &rest[end..]);
                    candidates.extend(file_candidates(&rewritten));
                }
            }
        }

        for candidate in candidates {
            let path = dir.join(&candidate);
            if path.is_file() {
                return file_response(&path, request);
            }
        }
        let not_found = dir.join("404.html");
        match fs::read(&not_found) {
            Ok(body) => Response::builder()
                .status(StatusCode::NOT_FOUND)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .body(body)
                .unwrap(),
            Err(_) => text_response(StatusCode::NOT_FOUND, "not found"),
        }
    }
}

fn emit(app: &AppHandle, progress: Progress) {
    let _ = app.emit(PROGRESS_EVENT, progress);
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("NeoKitHub/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())
}

fn is_http(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

fn local_path(url: &str) -> PathBuf {
    match Url::parse(url) {
        Ok(u) if u.scheme() == "file" => u.to_file_path().unwrap_or_else(|_| PathBuf::from(url)),
        _ => PathBuf::from(url),
    }
}

/// Resolves a pack URL from the manifest against the manifest's location.
fn resolve(base: &str, url: &str) -> String {
    if is_http(url) || url.starts_with("file://") || Path::new(url).is_absolute() {
        return url.to_string();
    }
    if is_http(base) {
        return Url::parse(base)
            .and_then(|b| b.join(url))
            .map(|u| u.to_string())
            .unwrap_or_else(|_| url.to_string());
    }
    Path::new(base)
        .parent()
        .map(|p| p.join(url).to_string_lossy().into_owned())
        .unwrap_or_else(|| url.to_string())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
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

/// Extracts a pack, refusing entries that would escape the target directory.
fn extract(zip_path: &Path, target: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(target);
    fs::create_dir_all(target).map_err(|e| e.to_string())?;
    let file = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("not a valid pack: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else {
            return Err(format!("unsafe path in pack: {:?}", entry.name()));
        };
        let out = target.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut dest = fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut dest).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// `/a/b` -> `a/b`, rejecting `..` and absolute components.
fn safe_relative(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for comp in Path::new(path.trim_start_matches('/')).components() {
        match comp {
            Component::Normal(p) => parts.push(p.to_str()?.to_string()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    let mut rel = parts.join("/");
    if path.ends_with('/') && !rel.is_empty() {
        rel.push('/');
    }
    Some(rel)
}

/// Files a static export may use for a path: exact, `.html`, `/index.html`.
fn file_candidates(rel: &str) -> Vec<String> {
    let trimmed = rel.trim_end_matches('/');
    if trimmed.is_empty() {
        return vec!["index.html".into()];
    }
    vec![
        trimmed.to_string(),
        format!("{trimmed}.html"),
        format!("{trimmed}/index.html"),
    ]
}

fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" | "cjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "onnx" | "bin" | "data" => "application/octet-stream",
        _ => "application/octet-stream",
    }
}

fn text_response(status: StatusCode, body: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(body.as_bytes().to_vec())
        .unwrap()
}

fn file_response(path: &Path, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let body = match fs::read(path) {
        Ok(b) => b,
        Err(e) => return text_response(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let mime = mime_for(path);
    let builder = Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-cache");

    // Media elements ask for byte ranges.
    if let Some(range) = request
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| parse_range(v, body.len() as u64))
    {
        let (start, end) = range;
        return builder
            .status(StatusCode::PARTIAL_CONTENT)
            .header(
                header::CONTENT_RANGE,
                format!("bytes {start}-{end}/{}", body.len()),
            )
            .body(body[start as usize..=end as usize].to_vec())
            .unwrap();
    }
    builder.status(StatusCode::OK).body(body).unwrap()
}

fn parse_range(value: &str, len: u64) -> Option<(u64, u64)> {
    if len == 0 {
        return None;
    }
    let spec = value.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (s, e) = spec.split_once('-')?;
    let (start, end) = if s.is_empty() {
        let suffix: u64 = e.parse().ok()?;
        (len.saturating_sub(suffix), len - 1)
    } else {
        let start: u64 = s.parse().ok()?;
        let end = if e.is_empty() {
            len - 1
        } else {
            e.parse::<u64>().ok()?.min(len - 1)
        };
        (start, end)
    };
    (start <= end && start < len).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal() {
        assert_eq!(safe_relative("/projects").as_deref(), Some("projects"));
        assert_eq!(safe_relative("/").as_deref(), Some(""));
        assert_eq!(
            safe_relative("/_next/static/a.js").as_deref(),
            Some("_next/static/a.js")
        );
        assert!(safe_relative("/../etc/passwd").is_none());
        assert!(safe_relative("/a/../../b").is_none());
    }

    #[test]
    fn candidates() {
        assert_eq!(file_candidates(""), vec!["index.html"]);
        assert_eq!(file_candidates("projects")[1], "projects.html");
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range("bytes=900-", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=2000-", 1000), None);
    }

    #[test]
    fn resolves_relative_pack_urls() {
        assert_eq!(
            resolve("https://example.com/releases/manifest.json", "neocut-1.zip"),
            "https://example.com/releases/neocut-1.zip"
        );
        assert_eq!(
            resolve("/tmp/packs/manifest.json", "a.zip"),
            "/tmp/packs/a.zip"
        );
    }

    #[test]
    fn serves_dynamic_routes_from_placeholder() {
        let root = std::env::temp_dir().join(format!("neokit-pack-test-{}", std::process::id()));
        let dir = root.join("neocut");
        fs::create_dir_all(dir.join("editor")).unwrap();
        fs::write(dir.join(PACK_INFO_FILE), r#"{"version":"1"}"#).unwrap();
        fs::write(dir.join("editor/_.html"), "EDITOR").unwrap();
        fs::write(dir.join("editor/_.txt"), "RSC").unwrap();
        fs::write(dir.join("projects.html"), "PROJECTS").unwrap();
        let store = PackStore {
            root: root.clone(),
            busy: Default::default(),
            manifest: Default::default(),
            installed: Default::default(),
        };
        let entry = crate::registry::load()
            .into_iter()
            .find(|a| a.id == "neocut")
            .unwrap();
        let get = |p: &str| {
            let req = Request::builder()
                .uri(format!("neocut://localhost{p}"))
                .body(Vec::new())
                .unwrap();
            let r = store.serve(&entry, &req);
            (
                r.status().as_u16(),
                String::from_utf8(r.body().clone()).unwrap(),
            )
        };
        assert_eq!(get("/projects"), (200, "PROJECTS".into()));
        assert_eq!(get("/editor/abc123"), (200, "EDITOR".into()));
        assert_eq!(get("/editor/abc123.txt"), (200, "RSC".into()));
        assert_eq!(get("/nope").0, 404);
        assert_eq!(get("/../secret").0, 400);
        fs::remove_dir_all(root).unwrap();
    }
}
