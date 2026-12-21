//! Ported from apps/desktop/src/main/shell/external-links.ts (108 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkAction {
    Allow,
    OpenExternal,
    Deny,
}

impl LinkAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::OpenExternal => "open-external",
            Self::Deny => "deny",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerRequestTarget {
    pub base_url: String,
    pub authorization: Option<String>,
}

/// external-links.ts: isHttpUrl
pub fn is_http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// external-links.ts: originOf — scheme://host[:port], lowercased.
pub fn origin_of(url: &str) -> Option<String> {
    let scheme_end = url.find("://")?;
    let scheme = url[..scheme_end].to_ascii_lowercase();
    let rest = &url[scheme_end + 3..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return None;
    }
    let host_end = authority.rfind(':').unwrap_or(authority.len());
    let port = &authority[host_end..];
    let host = &authority[..host_end];
    if host.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{host}{port}").to_ascii_lowercase())
}

/// external-links.ts: isServerApiUrl — same origin and a pathname under
/// `<basePath>/api/`.
pub fn is_server_api_url(url: &str, server_base_url: &str) -> bool {
    let (Some(target_origin), Some(base_origin)) = (origin_of(url), origin_of(server_base_url)) else {
        return false;
    };
    if target_origin != base_origin {
        return false;
    }
    let target_path = url_path(url);
    let base_path = url_path(server_base_url);
    let base_path = base_path.trim_end_matches('/');
    target_path.starts_with(&format!("{base_path}/api/"))
}

fn url_path(url: &str) -> String {
    let Some(scheme_end) = url.find("://") else {
        return String::new();
    };
    let rest = &url[scheme_end + 3..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let mut path = if authority_end < rest.len() { &rest[authority_end..] } else { "" };
    if let Some(idx) = path.find(['?', '#']) {
        path = &path[..idx];
    }
    path.to_string()
}

/// external-links.ts: decideWindowOpen
pub fn decide_window_open(url: &str) -> LinkAction {
    if url.is_empty() || url == "about:blank" {
        return LinkAction::Allow;
    }
    if is_http_url(url) {
        return LinkAction::OpenExternal;
    }
    LinkAction::Deny
}

/// external-links.ts: decideNavigation
pub fn decide_navigation(current_url: &str, target_url: &str) -> LinkAction {
    if target_url.len() >= 5 && target_url[..5].eq_ignore_ascii_case("file:") {
        return LinkAction::Deny;
    }
    if is_http_url(target_url) && origin_of(target_url) != origin_of(current_url) {
        return LinkAction::OpenExternal;
    }
    LinkAction::Allow
}

pub fn external_links_self_checks() -> Result<(), String> {
    if !is_http_url("https://a.test/x") || !is_http_url("http://a.test") || is_http_url("file:///x") {
        return Err("is_http_url".into());
    }
    if decide_window_open("") != LinkAction::Allow || decide_window_open("about:blank") != LinkAction::Allow {
        return Err("window open allow".into());
    }
    if decide_window_open("https://a.test") != LinkAction::OpenExternal {
        return Err("window open external".into());
    }
    if decide_window_open("kimi-code://x") != LinkAction::Deny {
        return Err("window open deny".into());
    }
    if decide_navigation("https://a.test/app", "file:///etc/passwd") != LinkAction::Deny {
        return Err("navigation file deny".into());
    }
    if decide_navigation("https://a.test/app", "https://b.test/x") != LinkAction::OpenExternal {
        return Err("navigation cross origin".into());
    }
    if decide_navigation("https://a.test/app", "https://a.test/other") != LinkAction::Allow {
        return Err("navigation same origin".into());
    }
    if !is_server_api_url("http://127.0.0.1:8787/api/v1/sessions", "http://127.0.0.1:8787") {
        return Err("server api url".into());
    }
    if is_server_api_url("http://127.0.0.1:8787/v1/sessions", "http://127.0.0.1:8787") {
        return Err("non api path".into());
    }
    if is_server_api_url("http://127.0.0.1:9999/api/v1/sessions", "http://127.0.0.1:8787") {
        return Err("cross origin api".into());
    }
    if !is_server_api_url("http://127.0.0.1:8787/base/api/v1/x", "http://127.0.0.1:8787/base/") {
        return Err("base path".into());
    }
    if origin_of("not a url").is_some() {
        return Err("origin of invalid".into());
    }
    Ok(())
}
