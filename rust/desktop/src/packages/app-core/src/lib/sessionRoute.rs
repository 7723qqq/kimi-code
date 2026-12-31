//! Port of packages/app-core/src/lib/sessionRoute.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const SESSION_PATH_PREFIX: &str = "/sessions/";
pub const SESSION_LINK_PREFIX: &str = "kimi-code://sessions/";
pub const SESSION_ADMIN_PATH: &str = "/admin/sessions";

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn encode_uri_component(input: &str) -> String {
    let mut out = String::new();
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn decode_uri_component(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_val(bytes[i + 1])?;
            let lo = hex_val(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub fn isSessionAdminLocation(pathname: &str) -> bool {
    pathname == SESSION_ADMIN_PATH
}

pub fn readSessionIdFromLocation(pathname: &str) -> Option<String> {
    let rest = pathname.strip_prefix(SESSION_PATH_PREFIX)?;
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    let id = decode_uri_component(rest)?;
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

pub fn sessionUrl(sessionId: Option<&str>) -> String {
    match sessionId {
        Some(id) if !id.is_empty() => format!("{SESSION_PATH_PREFIX}{}", encode_uri_component(id)),
        _ => "/".to_string(),
    }
}

pub fn sessionLink(sessionId: &str) -> String {
    format!("{SESSION_LINK_PREFIX}{}", encode_uri_component(sessionId))
}

fn url_pathname(input: &str) -> Option<String> {
    let lower = input.to_ascii_lowercase();
    let scheme_end = if lower.starts_with("http://") {
        "http://".len()
    } else if lower.starts_with("https://") {
        "https://".len()
    } else {
        return None;
    };
    let rest = &input[scheme_end..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let after_authority = &rest[authority_end..];
    if after_authority.starts_with('/') {
        let end = after_authority.find(['?', '#']).unwrap_or(after_authority.len());
        Some(after_authority[..end].to_string())
    } else {
        Some("/".to_string())
    }
}

pub fn parseSessionIdOrLink(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix(SESSION_LINK_PREFIX) {
        if rest.is_empty() || rest.contains('/') {
            return None;
        }
        let id = decode_uri_component(rest)?;
        return if id.is_empty() { None } else { Some(id) };
    }
    if trimmed.starts_with(SESSION_PATH_PREFIX) {
        return readSessionIdFromLocation(trimmed);
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let path = url_pathname(trimmed)?;
        return readSessionIdFromLocation(&path);
    }
    if trimmed.contains('/') {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_routes_and_links() {
        assert_eq!(readSessionIdFromLocation("/sessions/abc"), Some("abc".into()));
        assert_eq!(readSessionIdFromLocation("/sessions/a%20b"), Some("a b".into()));
        assert_eq!(readSessionIdFromLocation("/sessions/"), None);
        assert_eq!(sessionUrl(Some("a/b")), "/sessions/a%2Fb");
        assert_eq!(sessionUrl(None), "/");
        assert_eq!(parseSessionIdOrLink("kimi-code://sessions/s1"), Some("s1".into()));
        assert_eq!(parseSessionIdOrLink("https://x.test/sessions/s2?x=1"), Some("s2".into()));
        assert_eq!(parseSessionIdOrLink("s3"), Some("s3".into()));
        assert_eq!(parseSessionIdOrLink("a/b"), None);
        assert_eq!(parseSessionIdOrLink("bad id"), None);
    }
}


pub const MAIN_VIEW_SESSION_ADMIN: &str = "sessionAdmin";

pub fn main_view_from_location(pathname: &str) -> String {
    if pathname == SESSION_ADMIN_PATH {
        MAIN_VIEW_SESSION_ADMIN.to_string()
    } else {
        "chat".to_string()
    }
}

pub fn main_view_path(view: &str) -> Option<String> {
    if view == "chat" {
        None
    } else if view == MAIN_VIEW_SESSION_ADMIN {
        Some(SESSION_ADMIN_PATH.to_string())
    } else {
        None
    }
}
