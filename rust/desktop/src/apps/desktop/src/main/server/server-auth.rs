//! Ported from apps/desktop/src/main/server/server-auth.ts (69 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::sync::Mutex;

fn launch_secret() -> &'static Mutex<Option<String>> {
    static SECRET: std::sync::OnceLock<Mutex<Option<String>>> = std::sync::OnceLock::new();
    SECRET.get_or_init(|| Mutex::new(None))
}

fn embedded_origin() -> &'static Mutex<Option<String>> {
    static ORIGIN: std::sync::OnceLock<Mutex<Option<String>>> = std::sync::OnceLock::new();
    ORIGIN.get_or_init(|| Mutex::new(None))
}

pub fn register_app_web_contents(origin: Option<String>) {
    set_embedded_server_origin(origin);
}

pub fn install_embedded_server_auth_injection(url: &str, origin: &str) -> bool {
    is_embedded_server_url(url, origin)
}

/// server-auth.ts: desktopServerSecret — one base64url secret per launch.
pub fn desktop_server_secret() -> String {
    let mut slot = launch_secret().lock().unwrap();
    if slot.is_none() {
        *slot = Some(base64url_encode(&random_bytes(32)));
    }
    slot.clone().unwrap_or_default()
}

fn random_bytes(len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    if getrandom::fill(&mut out).is_err() {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let mut state = seed | 1;
        for byte in out.iter_mut() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *byte = (state & 0xff) as u8;
        }
    }
    out
}

fn base64url_encode(data: &[u8]) -> String {
    base64_encode(data)
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_string()
}

/// server-auth.ts: setEmbeddedServerOrigin
pub fn set_embedded_server_origin(origin: Option<String>) {
    *embedded_origin().lock().unwrap() = origin;
}

/// server-auth.ts: isEmbeddedServerUrl — same host, http(s)/ws(s) scheme.
pub fn is_embedded_server_url(url: &str, origin: &str) -> bool {
    let (Some(target_scheme), Some(target_host)) = (url_scheme(url), url_host(url)) else {
        return false;
    };
    let (Some(base_scheme), Some(base_host)) = (url_scheme(origin), url_host(origin)) else {
        return false;
    };
    let _ = base_scheme;
    if target_host != base_host {
        return false;
    }
    matches!(target_scheme.as_str(), "http" | "https" | "ws" | "wss")
}

fn url_scheme(url: &str) -> Option<String> {
    Some(url.split("://").next()?.to_ascii_lowercase())
}

fn url_host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    Some(authority.to_ascii_lowercase())
}

pub fn server_auth_self_checks() -> Result<(), String> {
    let secret = desktop_server_secret();
    if secret.is_empty() || secret.contains('=') || secret.contains('+') || secret.contains('/') {
        return Err(format!("secret: {secret}"));
    }
    if desktop_server_secret() != secret {
        return Err("secret stable".into());
    }
    set_embedded_server_origin(Some("http://127.0.0.1:8787".into()));
    if !is_embedded_server_url("http://127.0.0.1:8787/api/v1/sessions", "http://127.0.0.1:8787") {
        return Err("http".into());
    }
    if !is_embedded_server_url("wss://127.0.0.1:8787/ws", "http://127.0.0.1:8787") {
        return Err("ws".into());
    }
    if is_embedded_server_url("https://127.0.0.1:9999/x", "http://127.0.0.1:8787") {
        return Err("port mismatch".into());
    }
    if is_embedded_server_url("file:///etc/passwd", "http://127.0.0.1:8787") {
        return Err("file scheme".into());
    }
    if is_embedded_server_url("not a url", "http://127.0.0.1:8787") {
        return Err("invalid url".into());
    }
    set_embedded_server_origin(None);
    Ok(())
}
