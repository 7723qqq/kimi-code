//! Ported from apps/desktop/src/main/browser/browser-favicon.ts (39 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const FAVICON_MAX_BYTES: usize = 64 * 1024;
pub const FAVICON_MAX_URLS: usize = 4;
pub const FAVICON_MIME_TYPES: [&str; 8] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/svg+xml",
    "image/x-icon",
    "image/vnd.microsoft.icon",
    "image/avif",
];

/// browser-favicon.ts: the MIME is taken from the response when it is in the
/// allow-list, otherwise sniffed from the magic bytes.
pub fn favicon_mime(content_type: Option<&str>, bytes: &[u8]) -> Option<&'static str> {
    if let Some(content_type) = content_type {
        let mime = content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if FAVICON_MIME_TYPES.contains(&mime.as_str()) {
            return FAVICON_MIME_TYPES.iter().find(|m| **m == mime).copied();
        }
    }
    if bytes.len() >= 4 && bytes[..4] == [0, 0, 1, 0] {
        return Some("image/x-icon");
    }
    if bytes.len() >= 8 && bytes[..8] == [137, 80, 78, 71, 13, 10, 26, 10] {
        return Some("image/png");
    }
    None
}

/// browser-favicon.ts: the data URL built from the accepted bytes.
pub fn favicon_data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64_encode(bytes))
}

/// browser-favicon.ts: loadBrowserFavicon accepts a candidate only when the
/// body is non-empty and within the byte budget.
pub fn favicon_accepts(size: usize) -> bool {
    size > 0 && size <= FAVICON_MAX_BYTES
}

/// A fetched favicon response as the host reports it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserFaviconResponse {
    pub ok: bool,
    pub content_length: Option<f64>,
    pub content_type: Option<String>,
    pub bytes: Vec<u8>,
}

/// `loadBrowserFavicon`: dedupe up to four valid URLs, resolve data URLs
/// immediately, fetch the rest and accept only a non-empty body within the
/// byte budget whose MIME type is allowed (or sniffable as ICO/PNG).
pub fn load_browser_favicon(
    urls: &[String],
    fetcher: &mut dyn FnMut(&str) -> Result<BrowserFaviconResponse, String>,
    aborted: &dyn Fn() -> bool,
) -> Option<String> {
    let mut seen = std::collections::HashSet::new();
    let mut candidates = Vec::new();
    for url in urls {
        if candidates.len() >= FAVICON_MAX_URLS {
            break;
        }
        if seen.insert(url.clone()) {
            candidates.push(url.clone());
        }
    }
    for url in candidates {
        if aborted() {
            return None;
        }
        let valid = as_browser_favicon(&Value::String(url))?;
        if valid.starts_with("data:image/") {
            return Some(valid);
        }
        let response = match fetcher(&valid) {
            Ok(response) => response,
            Err(_) => {
                if aborted() {
                    return None;
                }
                continue;
            }
        };
        if !response.ok {
            continue;
        }
        if response
            .content_length
            .map(|length| length > FAVICON_MAX_BYTES as f64)
            .unwrap_or(false)
        {
            continue;
        }
        if response.bytes.is_empty()
            || response.bytes.len() > FAVICON_MAX_BYTES
            || aborted()
        {
            continue;
        }
        let Some(mime) = favicon_mime(response.content_type.as_deref(), &response.bytes) else {
            continue;
        };
        return Some(favicon_data_url(mime, &response.bytes));
    }
    None
}

pub fn favicon_self_checks() -> Result<(), String> {
    if favicon_mime(Some("image/png; charset=binary"), b"") != Some("image/png") {
        return Err("content type".into());
    }
    if favicon_mime(Some("text/html"), &[0, 0, 1, 0]) != Some("image/x-icon") {
        return Err("icon sniff".into());
    }
    if favicon_mime(Some("text/html"), &[137, 80, 78, 71, 13, 10, 26, 10]) != Some("image/png") {
        return Err("png sniff".into());
    }
    if favicon_mime(Some("text/html"), b"hello") .is_some() {
        return Err("unknown bytes".into());
    }
    if favicon_mime(Some("image/svg+xml"), b"") != Some("image/svg+xml") {
        return Err("svg".into());
    }
    if favicon_data_url("image/png", &[1, 2, 3]) != "data:image/png;base64,AQID" {
        return Err(format!("data url: {}", favicon_data_url("image/png", &[1, 2, 3])));
    }
    if favicon_accepts(0) || !favicon_accepts(1) || !favicon_accepts(FAVICON_MAX_BYTES) || favicon_accepts(FAVICON_MAX_BYTES + 1) {
        return Err("byte budget".into());
    }
    Ok(())
}
