//! Port of `apps/desktop/src/main/browser/browser-local-file.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::path::{Path, PathBuf};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-local-file.ts";
pub const TS_LINES: usize = 61;
pub const BROWSER_STATE_URL_MAX: usize = 4_096;

pub fn local_file_error(message: &str) -> String {
    format!("browser-open-local-file: {message}")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(v) = s.get(i + 1..i + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_file_url(target: &str) -> Result<(String, String), String> {
    let after_scheme = &target[5..];
    let rest = after_scheme.strip_prefix("//").unwrap_or(after_scheme);
    let (path_part, suffix) = match rest.find(['?', '#']) {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, String::new()),
    };
    if after_scheme.starts_with("//") {
        let (host, path) = match path_part.find('/') {
            Some(i) => (&path_part[..i], &path_part[i..]),
            None => (path_part, ""),
        };
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return Err(local_file_error("invalid file URL"));
        }
        return Ok((percent_decode(path), suffix));
    }
    Ok((percent_decode(path_part), suffix))
}

fn local_target(target: &str) -> Result<(String, String), String> {
    if target.get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("file:")) {
        parse_file_url(target).map_err(|_| local_file_error("invalid file URL"))
    } else {
        Ok((target.to_string(), String::new()))
    }
}

fn stat_is_file(path: &Path) -> Result<bool, String> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            if meta.is_file() { Ok(true) } else { Err(local_file_error("not a file")) }
        }
        Err(_) => Err(local_file_error("file not found")),
    }
}

fn encode_file_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let raw = if raw.starts_with('/') { raw } else { format!("/{raw}") };
    let mut encoded = String::new();
    for byte in raw.bytes() {
        let c = byte as char;
        if c.is_ascii_alphanumeric() || "/:-._~!$&'()*+,;=@".contains(c) {
            encoded.push(c);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("file://{encoded}")
}

pub fn resolve_local_html_file_url(target: &str, url_suffix: &str) -> Result<String, String> {
    if !url_suffix.is_empty() && !url_suffix.starts_with('?') && !url_suffix.starts_with('#') {
        return Err(local_file_error("invalid URL suffix"));
    }
    let (raw, suffix) = local_target(target.trim())?;
    #[cfg(windows)]
    let raw = if raw.starts_with('/') && raw.as_bytes().get(1).is_some_and(u8::is_ascii_alphabetic) && raw.as_bytes().get(2) == Some(&b':') && raw.as_bytes().get(3) == Some(&b'/') { raw[1..].to_string() } else { raw };
    if raw.contains('\0') || !Path::new(&raw).is_absolute() {
        return Err(local_file_error("path must be absolute"));
    }
    let path: PathBuf = Path::new(&raw).to_path_buf();
    let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
    if ext != "html" && ext != "htm" {
        return Err(local_file_error("not an HTML file"));
    }
    if !stat_is_file(&path)? {
        return Err(local_file_error("file not found"));
    }
    let url = format!("{}{}{}", encode_file_path(&path), suffix, url_suffix);
    if url.len() > BROWSER_STATE_URL_MAX {
        return Err(local_file_error("path is too long"));
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_targets_and_files() {
        assert_eq!(local_target("file:///tmp/a.html?x=1#h").unwrap(), ("/tmp/a.html".into(), "?x=1#h".into()));
        assert!(local_target("file://host/a.html").is_err());
        let txt = std::env::temp_dir().join("kimi-probe.txt");
        assert_eq!(resolve_local_html_file_url(txt.to_str().unwrap(), "").unwrap_err(), "browser-open-local-file: not an HTML file");
        assert_eq!(resolve_local_html_file_url("/tmp/a.html", "x").unwrap_err(), "browser-open-local-file: invalid URL suffix");
        assert_eq!(resolve_local_html_file_url("relative/a.html", "").unwrap_err(), "browser-open-local-file: path must be absolute");
        let tmp = std::env::temp_dir().join(format!("kimi-local-{}.html", std::process::id()));
        std::fs::write(&tmp, "<html></html>").unwrap();
        let url = resolve_local_html_file_url(tmp.to_str().unwrap(), "?a=1").unwrap();
        assert!(url.starts_with("file:///"));
        assert!(url.ends_with(".html?a=1"));
        let _ = std::fs::remove_file(&tmp);
    }
}