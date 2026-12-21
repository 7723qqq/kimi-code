//! Port of `apps/desktop/src/main/server/connect.ts` (319 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/server/connect.ts";
pub const TS_LINES: usize = 319;

pub const TS_FUNCTIONS: &[&str] = &["rendererDistRoot", "embeddedServerOrigin", "recoverServerHosts", "readServerToken", "closeServerHandle", "killServerChildProcessesSync", "stopServerChildProcesses", "shutdownServerTelemetry", "connect"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ConnectFailureStage", "type"),
    ("ConnectFailurePhase", "type"),
    ("WebAssetsWaitOutcome", "type"),
    ("rendererDistRoot", "function"),
    ("embeddedServerOrigin", "function"),
    ("recoverServerHosts", "function"),
    ("readServerToken", "function"),
    ("closeServerHandle", "function"),
    ("killServerChildProcessesSync", "function"),
    ("stopServerChildProcesses", "function"),
    ("shutdownServerTelemetry", "function"),
    ("connect", "function"),
];

pub type ConnectFailureStage = String;
pub const CONNECT_FAILURE_STAGE_VALUES: &[&str] = &["server_start", "load_url"];
pub type ConnectFailurePhase = Value;
pub type WebAssetsWaitOutcome = String;
pub const WEB_ASSETS_WAIT_OUTCOME_VALUES: &[&str] = &["appeared", "timeout", "aborted"];

pub const WEB_ASSETS_WAIT_INTERVAL_MS: u64 = 2_000;
pub const WEB_ASSETS_WAIT_TIMEOUT_MS: u64 = 5 * 60 * 1000;

/// Regex-equivalent token redaction: `(?<=[?&#]name=)` ... For every
/// `[?&#]<word>token=` occurrence the value is replaced with `<redacted>`
/// (case-insensitive on `token=`, matching the TS `gi` pattern).
pub fn redact_connect_message(message: &str) -> String {
    let bytes = message.as_bytes();
    let mut out = String::with_capacity(message.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let is_sep = matches!(bytes[i], b'?' | b'&' | b'#');
        if is_sep {
            // Match [A-Za-z0-9_-]*token= right after the separator.
            let rest = &message[i + 1..];
            let name_len = rest
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
                .count();
            let after_name = &rest[name_len..];
            if after_name.len() >= 6 && after_name[..6].eq_ignore_ascii_case("token=") {
                out.push(bytes[i] as char);
                out.push_str(&rest[..name_len]);
                out.push_str("token=<redacted>");
                i += 1 + name_len + 6;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                continue;
            }
        }
        let ch = message[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// `isSameNavigationUrl`: compares the URL without its fragment.
pub fn is_same_navigation_url(current_url: &str, target_url: &str) -> bool {
    let strip = |url: &str| url.split('#').next().unwrap_or("").to_string();
    strip(current_url) == strip(target_url)
}

/// `isStartupPageAbort`: a data: page superseded by the real navigation.
pub fn is_startup_page_abort(message: &str) -> bool {
    message.contains("(-3)") && message.contains("loading 'data:")
}

/// Failure phase classification for `startup_connect_result`.
pub fn connect_failure_phase(stage: &str, message: &str) -> &'static str {
    let normalized = normalize_error_message(message);
    if regex_any(&normalized, &["401", "unauthorized", "token"]) {
        return "auth";
    }
    if regex_any(&normalized, &["err_timed_out", "timeout", "etimedout"]) {
        return "timeout";
    }
    if stage == "server_start" && regex_any(&normalized, &["eaddrinuse", "port"]) {
        return "port";
    }
    if stage == "server_start" {
        "spawn"
    } else {
        "handshake"
    }
}

/// The TS normalization `message.replace(/'[^']*'|"[^"]*"|https?:\/\/\S+/g, ' ').toLowerCase()`.
fn normalize_error_message(message: &str) -> String {
    let bytes = message.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' => {
                if let Some(close) = message[i + 1..].find('\'') {
                    out.push(' ');
                    i += close + 2;
                    continue;
                }
            }
            b'"' => {
                if let Some(close) = message[i + 1..].find('"') {
                    out.push(' ');
                    i += close + 2;
                    continue;
                }
            }
            b'h' if message[i..].to_ascii_lowercase().starts_with("http") => {
                let tail = &message[i + 4..];
                if tail.starts_with('s') || tail.starts_with("://") || tail.starts_with("://") {
                    // consume the URL run up to whitespace
                    let mut end = i;
                    while end < bytes.len() && !bytes[end].is_ascii_whitespace() {
                        end += 1;
                    }
                    out.push(' ');
                    i = end;
                    continue;
                }
            }
            _ => {}
        }
        let ch = message[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out.to_lowercase()
}

fn regex_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

/// `waitForWebAssets` loop decision for one poll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebAssetsPoll {
    Appeared,
    Aborted,
    KeepWaiting,
}

pub fn web_assets_poll(ready: bool, close_requested: bool, window_destroyed: bool, waited_ms: u64) -> WebAssetsPoll {
    if close_requested || window_destroyed {
        return WebAssetsPoll::Aborted;
    }
    if ready {
        return WebAssetsPoll::Appeared;
    }
    if waited_ms >= WEB_ASSETS_WAIT_TIMEOUT_MS {
        return WebAssetsPoll::Aborted;
    }
    WebAssetsPoll::KeepWaiting
}

#[cfg(test)]
mod connect_pure {
    use super::*;

    #[core::prelude::v1::test]
    fn redacts_token_query_values() {
        assert_eq!(redact_connect_message("GET http://x/?token=abc123 failed"), "GET http://x/?token=<redacted> failed");
        assert_eq!(redact_connect_message("url https://h/#access_token=zz&x=1"), "url https://h/#access_token=<redacted>&x=1");
        assert_eq!(redact_connect_message("no secrets here"), "no secrets here");
        assert_eq!(redact_connect_message("a?TOKEN=UP b"), "a?TOKEN=<redacted> b");
    }

    #[core::prelude::v1::test]
    fn compares_navigation_urls_and_startup_aborts() {
        assert!(is_same_navigation_url("http://a/#x", "http://a/#y"));
        assert!(is_same_navigation_url("http://a/", "http://a/"));
        assert!(!is_same_navigation_url("http://a/", "http://b/"));
        assert!(is_startup_page_abort("ERR_ABORTED (-3) loading 'data:text/html'"));
        assert!(!is_startup_page_abort("ERR_ABORTED (-3) loading 'http://x'"));
        assert!(!is_startup_page_abort("other"));
    }

    #[core::prelude::v1::test]
    fn classifies_failure_phases() {
        assert_eq!(connect_failure_phase("load_url", "HTTP 401 Unauthorized"), "auth");
        assert_eq!(connect_failure_phase("server_start", "token mismatch"), "auth");
        assert_eq!(connect_failure_phase("load_url", "net::ERR_TIMED_OUT"), "timeout");
        assert_eq!(connect_failure_phase("server_start", "EADDRINUSE: address in use"), "port");
        assert_eq!(connect_failure_phase("server_start", "spawn failed"), "spawn");
        assert_eq!(connect_failure_phase("load_url", "handshake failed"), "handshake");
        // Quotes and URLs are stripped before matching.
        assert_eq!(connect_failure_phase("load_url", "loading 'http://x:401/'"), "handshake");
    }

    #[core::prelude::v1::test]
    fn polls_web_assets_with_timeout() {
        assert_eq!(web_assets_poll(true, false, false, 0), WebAssetsPoll::Appeared);
        assert_eq!(web_assets_poll(false, true, false, 0), WebAssetsPoll::Aborted);
        assert_eq!(web_assets_poll(false, false, true, 0), WebAssetsPoll::Aborted);
        assert_eq!(web_assets_poll(false, false, false, WEB_ASSETS_WAIT_TIMEOUT_MS), WebAssetsPoll::Aborted);
        assert_eq!(web_assets_poll(false, false, false, 10), WebAssetsPoll::KeepWaiting);
    }
}
