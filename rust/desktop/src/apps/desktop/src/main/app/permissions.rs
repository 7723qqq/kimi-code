//! Ported from apps/desktop/src/main/app/permissions.ts (27 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const ALLOWED_PERMISSIONS: [&str; 3] = ["notifications", "clipboard-sanitized-write", "local-fonts"];

/// permissions.ts: isTrustedPermissionOrigin — `app://renderer` plus loopback
/// http(s).
pub fn is_trusted_permission_origin(page_url: &str) -> bool {
    let Some((scheme, rest)) = page_url.split_once("://") else {
        return false;
    };
    let scheme = scheme.to_ascii_lowercase();
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or(authority).to_ascii_lowercase();
    let host = if let Some(after_open) = host_port.strip_prefix('[') {
        match after_open.split_once(']') {
            Some((ipv6, port_part)) if port_part.is_empty() || port_part.starts_with(':') => ipv6,
            _ => return false,
        }
    } else if let Some((h, port)) = host_port.rsplit_once(':') {
        if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
            h
        } else {
            return false;
        }
    } else {
        host_port.as_str()
    };
    if scheme == "app" {
        return host == "renderer";
    }
    if scheme == "http" || scheme == "https" {
        return host == "127.0.0.1" || host == "localhost" || host == "::1";
    }
    false
}

/// permissions.ts: the permission-request decision.
pub fn permission_granted(permission: &str, page_url: &str, is_main_frame: bool, requesting_url: &str) -> bool {
    ALLOWED_PERMISSIONS.contains(&permission)
        && is_trusted_permission_origin(page_url)
        && (is_main_frame || is_trusted_permission_origin(requesting_url))
}

pub fn permissions_self_checks() -> Result<(), String> {
    if !is_trusted_permission_origin("app://renderer/index.html") {
        return Err("app renderer".into());
    }
    if is_trusted_permission_origin("app://other/index.html") {
        return Err("app other host".into());
    }
    for trusted in ["http://127.0.0.1:8787/x", "https://localhost/x", "http://[::1]:1/x"] {
        if !is_trusted_permission_origin(trusted) {
            return Err(format!("trusted {trusted}"));
        }
    }
    for untrusted in ["https://example.com", "file:///etc/passwd", "not a url", "http://127.0.0.2/x"] {
        if is_trusted_permission_origin(untrusted) {
            return Err(format!("untrusted {untrusted}"));
        }
    }
    if !permission_granted("notifications", "app://renderer/index.html", true, "") {
        return Err("main frame".into());
    }
    if permission_granted("geolocation", "app://renderer/index.html", true, "") {
        return Err("disallowed permission".into());
    }
    if permission_granted("notifications", "https://example.com", true, "") {
        return Err("untrusted page".into());
    }
    if !permission_granted("clipboard-sanitized-write", "app://renderer/index.html", false, "app://renderer/index.html") {
        return Err("trusted subframe".into());
    }
    if permission_granted("notifications", "app://renderer/index.html", false, "https://evil.test") {
        return Err("untrusted subframe".into());
    }
    Ok(())
}

pub fn install_permission_handler(permission: &str, web_contents_url: &str, is_main_frame: bool, requesting_url: &str) -> bool {
    permission_granted(permission, web_contents_url, is_main_frame, requesting_url)
}
