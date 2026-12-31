//! Ported from apps/desktop/src/main/app/protocol.ts (167 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::HashSet;
use std::sync::Mutex;

pub const RENDERER_SCHEME: &str = "app";
pub const RENDERER_HOST: &str = "renderer";
pub const DEFAULT_RENDERER_BASE: &str = "app://renderer/index.html";
pub const MAX_REPORTED_ASSET_FAILURES: usize = 200;

/// protocol.ts: MIME table (extension -> content type).
pub fn mime_for(file_path: &str) -> &'static str {
    let ext = std::path::Path::new(file_path)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_default();
    match ext.as_str() {
        ".html" => "text/html; charset=utf-8",
        ".js" | ".mjs" => "text/javascript; charset=utf-8",
        ".css" => "text/css; charset=utf-8",
        ".json" | ".map" => "application/json; charset=utf-8",
        ".svg" => "image/svg+xml",
        ".png" => "image/png",
        ".jpg" | ".jpeg" => "image/jpeg",
        ".gif" => "image/gif",
        ".webp" => "image/webp",
        ".ico" => "image/x-icon",
        ".woff" => "font/woff",
        ".woff2" => "font/woff2",
        ".ttf" => "font/ttf",
        _ => "application/octet-stream",
    }
}

fn form_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => out.push(*byte as char),
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// protocol.ts: rendererUrl — `kimi_desktop`, `platform`, `kimi_origin`, then
/// the optional flags, then the `#token=` fragment.
pub fn renderer_url(
    origin: &str,
    token: Option<&str>,
    base: Option<&str>,
    platform: &str,
    onboarded: bool,
    vibrancy: bool,
    embedded: bool,
    native_title_bar: bool,
) -> String {
    let base = base.unwrap_or(DEFAULT_RENDERER_BASE);
    let mut params: Vec<(String, String)> = vec![
        ("kimi_desktop".into(), "1".into()),
        ("platform".into(), platform.to_string()),
        ("kimi_origin".into(), origin.to_string()),
    ];
    if embedded {
        params.push(("kimi_embedded".into(), "1".into()));
    }
    if onboarded {
        params.push(("kimi_onboarded".into(), "1".into()));
    }
    params.push(("kimi_vibrancy".into(), if vibrancy { "1".into() } else { "0".into() }));
    if native_title_bar {
        params.push(("kimi_native_titlebar".into(), "1".into()));
    }
    let query = params
        .iter()
        .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let hash = match token {
        Some(token) => format!("#token={}", form_encode(token)),
        None => String::new(),
    };
    format!("{base}?{query}{hash}")
}

/// protocol.ts: rendererDevBase — only http(s), normalized through `new URL`.
pub fn renderer_dev_base(raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    let (scheme, rest) = raw.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return None;
    }
    let mut tail = if authority_end < rest.len() { &rest[authority_end..] } else { "" };
    if let Some(idx) = tail.find('#') {
        tail = &tail[..idx];
    }
    if tail.is_empty() {
        return Some(format!("{scheme}://{authority}/"));
    }
    Some(format!("{scheme}://{authority}{tail}"))
}

/// protocol.ts: hasTraversalSegment — any `..` path segment, `/` or `\`.
pub fn has_traversal_segment(path: &str) -> bool {
    path.split(['/', '\\']).any(|segment| segment == "..")
}

fn reported_failures() -> &'static Mutex<HashSet<String>> {
    static SET: std::sync::OnceLock<Mutex<HashSet<String>>> = std::sync::OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

/// protocol.ts: createAssetFailureReporter — one line per `status path`, capped
/// at 200 distinct keys.
pub fn report_asset_failure(status: u16, request_url: &str, mut report: impl FnMut(&str)) -> bool {
    let path = request_url
        .split_once("://")
        .and_then(|(_, rest)| rest.find('/').map(|idx| &rest[idx..]))
        .map(|p| p.split(['?', '#']).next().unwrap_or(p))
        .unwrap_or("?")
        .to_string();
    let key = format!("{status} {path}");
    let mut reported = reported_failures().lock().unwrap();
    if reported.contains(&key) || reported.len() >= MAX_REPORTED_ASSET_FAILURES {
        return false;
    }
    reported.insert(key.clone());
    drop(reported);
    report(&format!("[asset] {key}"));
    true
}

pub fn register_app_schemes() -> [&'static str; 2] {
    [RENDERER_SCHEME, "shot"]
}

pub fn is_regular_file(path: &std::path::Path) -> bool {
    std::fs::metadata(path).map(|m| m.is_file()).unwrap_or(false)
}

pub fn create_asset_failure_reporter() -> impl FnMut(u16, &str) -> Option<String> {
    let mut reported: HashSet<String> = HashSet::new();
    move |status: u16, request_url: &str| {
        let path = request_url
            .split_once("://")
            .and_then(|(_, rest)| rest.find('/').map(|idx| &rest[idx..]))
            .map(|p| p.split(['?', '#']).next().unwrap_or(p))
            .unwrap_or("?");
        let key = format!("{status} {path}");
        if reported.contains(&key) || reported.len() >= MAX_REPORTED_ASSET_FAILURES {
            return None;
        }
        reported.insert(key.clone());
        Some(format!("[asset] {key}"))
    }
}

pub fn handle_renderer_request(
    request_url: &str,
    dist_root: Option<&std::path::Path>,
) -> (u16, &'static str, Option<std::path::PathBuf>) {
    let rest = match request_url.split_once("://") {
        Some((_, r)) => r,
        None => return (403, "text/plain; charset=utf-8", None),
    };
    let raw_target = rest.find('/').map(|i| &rest[i..]).unwrap_or("/");
    let raw_path = raw_target.split(['?', '#']).next().unwrap_or("/");
    if has_traversal_segment(raw_path) {
        return (403, "text/plain; charset=utf-8", None);
    }
    let decoded = percent_decode(raw_path);
    if has_traversal_segment(&decoded) {
        return (403, "text/plain; charset=utf-8", None);
    }
    let Some(root) = dist_root else {
        return (404, "text/plain; charset=utf-8", None);
    };
    let rel = if decoded == "/" {
        "index.html"
    } else {
        decoded.trim_start_matches('/')
    };
    let candidate = root.join(rel);
    if is_regular_file(&candidate) {
        let mime = mime_for(&candidate.to_string_lossy());
        return (200, mime, Some(candidate));
    }
    if std::path::Path::new(&decoded).extension().is_some() {
        return (404, "text/plain; charset=utf-8", None);
    }
    let index = root.join("index.html");
    if is_regular_file(&index) {
        (200, mime_for("index.html"), Some(index))
    } else {
        (404, "text/plain; charset=utf-8", None)
    }
}

pub fn register_renderer_protocol() -> &'static str {
    RENDERER_SCHEME
}

pub fn protocol_self_checks() -> Result<(), String> {
    if mime_for("/a/b/index.html") != "text/html; charset=utf-8" || mime_for("x.JS") != "text/javascript; charset=utf-8" {
        return Err("mime".into());
    }
    if mime_for("x.unknown") != "application/octet-stream" {
        return Err("mime fallback".into());
    }
    let url = renderer_url("http://127.0.0.1:8787", Some("a b&c"), None, "win32", true, false, true, true);
    if !url.starts_with("app://renderer/index.html?kimi_desktop=1&platform=win32&kimi_origin=http%3A%2F%2F127.0.0.1%3A8787") {
        return Err(format!("url prefix: {url}"));
    }
    if !url.contains("&kimi_embedded=1&kimi_onboarded=1&kimi_vibrancy=0&kimi_native_titlebar=1") {
        return Err(format!("url flags: {url}"));
    }
    if !url.ends_with("#token=a+b%26c") {
        return Err(format!("url token: {url}"));
    }
    let plain = renderer_url("http://h", None, Some("app://renderer/other.html"), "darwin", false, true, false, false);
    if plain != "app://renderer/other.html?kimi_desktop=1&platform=darwin&kimi_origin=http%3A%2F%2Fh&kimi_vibrancy=1" {
        return Err(format!("plain url: {plain}"));
    }
    if renderer_dev_base(Some("http://localhost:5173")) != Some("http://localhost:5173/".into()) {
        return Err(format!("dev base: {:?}", renderer_dev_base(Some("http://localhost:5173"))));
    }
    if renderer_dev_base(Some("http://localhost:5173/app")) != Some("http://localhost:5173/app".into()) {
        return Err("dev base path".into());
    }
    for bad in [None, Some(""), Some("  "), Some("ftp://x"), Some("not a url"), Some("http://")] {
        if renderer_dev_base(bad).is_some() {
            return Err(format!("dev base should reject {bad:?}"));
        }
    }
    if !has_traversal_segment("/a/../b") || !has_traversal_segment("..\\b") || has_traversal_segment("/a/b") {
        return Err("traversal".into());
    }
    let mut lines = Vec::new();
    if !report_asset_failure(404, "app://renderer/a.png", |line| lines.push(line.to_string())) {
        return Err("first report".into());
    }
    if report_asset_failure(404, "app://renderer/a.png", |line| lines.push(line.to_string())) {
        return Err("dedupe".into());
    }
    if report_asset_failure(500, "app://renderer/a.png", |line| lines.push(line.to_string())) {
        // distinct status is a distinct key
    } else {
        return Err("status key".into());
    }
    if lines.len() != 2 || lines[0] != "[asset] 404 /a.png" {
        return Err(format!("lines: {lines:?}"));
    }
    Ok(())
}
