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
