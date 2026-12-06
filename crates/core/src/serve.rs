//! Serves an installed app's files to the runtime, the way a static host
//! would: `/projects` -> `projects.html`, `/editor/<id>` -> the placeholder
//! page, byte ranges for media.

use crate::{paths, AppEntry};
use std::{
    fs,
    path::{Component, Path},
};

pub struct Response {
    pub status: u16,
    pub mime: &'static str,
    pub body: Vec<u8>,
    /// Extra headers (Content-Range, ...).
    pub headers: Vec<(&'static str, String)>,
}

impl Response {
    fn text(status: u16, body: &str) -> Self {
        Self {
            status,
            mime: "text/plain; charset=utf-8",
            body: body.as_bytes().to_vec(),
            headers: vec![],
        }
    }
}

/// Answers a request for `path` (URL path, still percent-encoded).
pub fn serve(entry: &AppEntry, path: &str, range: Option<&str>) -> Response {
    serve_from(&paths::app_dir(&entry.id), entry, path, range)
}

pub fn serve_from(dir: &Path, entry: &AppEntry, path: &str, range: Option<&str>) -> Response {
    if !dir.join(crate::packs::PACK_INFO_FILE).is_file() {
        return Response::text(
            404,
            &format!("{} isn't installed. Open NeoKit Hub to install it.", entry.name),
        );
    }
    let decoded = percent_encoding::percent_decode_str(path)
        .decode_utf8_lossy()
        .into_owned();
    let Some(rel) = safe_relative(&decoded) else {
        return Response::text(400, "bad path");
    };

    let mut candidates = file_candidates(&rel);
    for fb in &entry.offline_fallbacks {
        let prefix = fb.prefix.trim_matches('/');
        if let Some(rest) = rel.strip_prefix(prefix).and_then(|r| r.strip_prefix('/')) {
            let end = rest.find(['/', '.']).unwrap_or(rest.len());
            if end > 0 && rest[..end] != fb.placeholder {
                candidates.extend(file_candidates(&format!(
                    "{prefix}/{}{}",
                    fb.placeholder,
                    &rest[end..]
                )));
            }
        }
    }

    for candidate in candidates {
        let file = dir.join(&candidate);
        if file.is_file() {
            return file_response(&file, range);
        }
    }
    match fs::read(dir.join("404.html")) {
        Ok(body) => Response {
            status: 404,
            mime: "text/html; charset=utf-8",
            body,
            headers: vec![],
        },
        Err(_) => Response::text(404, "not found"),
    }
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
    Some(parts.join("/"))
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

fn file_response(path: &Path, range: Option<&str>) -> Response {
    let body = match fs::read(path) {
        Ok(b) => b,
        Err(e) => return Response::text(500, &e.to_string()),
    };
    let mime = mime_for(path);
    let mut headers = vec![("Accept-Ranges", "bytes".to_string())];
    if let Some((start, end)) = range.and_then(|r| parse_range(r, body.len() as u64)) {
        headers.push(("Content-Range", format!("bytes {start}-{end}/{}", body.len())));
        return Response {
            status: 206,
            mime,
            body: body[start as usize..=end as usize].to_vec(),
            headers,
        };
    }
    Response { status: 200, mime, body, headers }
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
        let end = if e.is_empty() { len - 1 } else { e.parse::<u64>().ok()?.min(len - 1) };
        (start, end)
    };
    (start <= end && start < len).then_some((start, end))
}

pub fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html",
        "js" | "mjs" | "cjs" => "text/javascript",
        "css" => "text/css",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "txt" => "text/plain",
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
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal() {
        assert_eq!(safe_relative("/projects").as_deref(), Some("projects"));
        assert_eq!(safe_relative("/").as_deref(), Some(""));
        assert!(safe_relative("/../etc/passwd").is_none());
        assert!(safe_relative("/a/../../b").is_none());
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range("bytes=900-", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=2000-", 1000), None);
    }

    #[test]
    fn serves_dynamic_routes_from_placeholder() {
        let dir = std::env::temp_dir().join(format!("neokit-serve-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("editor")).unwrap();
        fs::write(dir.join(crate::packs::PACK_INFO_FILE), r#"{"version":"1"}"#).unwrap();
        fs::write(dir.join("editor/_.html"), "EDITOR").unwrap();
        fs::write(dir.join("editor/_.txt"), "RSC").unwrap();
        fs::write(dir.join("projects.html"), "PROJECTS").unwrap();
        fs::write(dir.join("clip.mp4"), "0123456789").unwrap();
        let registry = crate::Registry::load();
        let entry = registry.app("neocut").unwrap();
        let get = |p: &str, r: Option<&str>| {
            let res = serve_from(&dir, entry, p, r);
            (res.status, String::from_utf8(res.body).unwrap())
        };
        assert_eq!(get("/projects", None), (200, "PROJECTS".into()));
        assert_eq!(get("/editor/abc123", None), (200, "EDITOR".into()));
        assert_eq!(get("/editor/abc123.txt", None), (200, "RSC".into()));
        assert_eq!(get("/clip.mp4", Some("bytes=2-4")), (206, "234".into()));
        assert_eq!(get("/nope", None).0, 404);
        assert_eq!(get("/../secret", None).0, 400);
        fs::remove_dir_all(dir).unwrap();
    }
}
