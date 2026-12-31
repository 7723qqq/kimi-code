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
            if name_len > 0
                && rest[..name_len].to_ascii_lowercase().ends_with("token")
                && after_name.starts_with('=')
            {
                out.push(bytes[i] as char);
                out.push_str(&rest[..name_len]);
                out.push_str("=<redacted>");
                i += 1 + name_len + 1;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && bytes[i] != b'&'
                    && bytes[i] != b'#'
                {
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
            b'h' if message[i..].starts_with("http") => {
                let tail = &message[i + 4..];
                if tail.starts_with("://") || tail.starts_with("s://") {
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
    Timeout,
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
        return WebAssetsPoll::Timeout;
    }
    WebAssetsPoll::KeepWaiting
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectHandleState {
    pub origin: String,
    pub closed: bool,
}

pub trait ConnectHost {
    fn preview_renderer_dist_root(&self) -> Option<String>;
    fn is_packaged(&self) -> bool;
    fn resources_path(&self) -> String;
    fn app_path(&self) -> String;
    fn index_html_exists(&self, dist_root: &str) -> bool;
    fn window_destroyed(&self) -> bool;
    fn load_url(&mut self, url: &str) -> Result<(), String>;
    fn read_token_file(&self) -> Option<String>;
    fn external_server_url(&self) -> Option<String>;
    fn start_desktop_server(&mut self, web_assets_dir: Option<&str>, debug_endpoints: bool) -> Result<String, String>;
    fn close_handle(&mut self);
    fn kill_child_processes_sync(&mut self);
    fn stop_child_processes(&mut self);
    fn recover_hosts(&mut self);
    fn shutdown_telemetry(&mut self);
    fn build_renderer_url(&self, origin: &str, token: Option<&str>, external: bool) -> String;
    fn sleep_ms(&mut self, ms: u64);
    fn now_ms(&self) -> u64;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopConnectHost {
    pub preview_dist_root: Option<String>,
    pub destroyed: bool,
    pub loaded_urls: Vec<String>,
}

impl ConnectHost for DesktopConnectHost {
    fn preview_renderer_dist_root(&self) -> Option<String> {
        self.preview_dist_root.clone()
    }
    fn is_packaged(&self) -> bool {
        !cfg!(debug_assertions)
    }
    fn resources_path(&self) -> String {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_string_lossy().to_string()))
            .unwrap_or_default()
    }
    fn app_path(&self) -> String {
        std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default()
    }
    fn index_html_exists(&self, dist_root: &str) -> bool {
        std::path::Path::new(dist_root).join("index.html").is_file()
    }
    fn window_destroyed(&self) -> bool {
        self.destroyed
    }
    fn load_url(&mut self, url: &str) -> Result<(), String> {
        self.loaded_urls.push(url.to_string());
        Ok(())
    }
    fn read_token_file(&self) -> Option<String> {
        let p = crate::apps::desktop::src::main::app::ui_state::default_ui_state_file()
            .parent()
            .map(|d| d.join("token"))?;
        std::fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
    fn external_server_url(&self) -> Option<String> {
        std::env::var("KIMI_SERVER_URL").ok().filter(|s| !s.trim().is_empty())
    }
    fn start_desktop_server(&mut self, _web_assets_dir: Option<&str>, _debug_endpoints: bool) -> Result<String, String> {
        Err("desktop embedded server launcher is not configured".to_string())
    }
    fn close_handle(&mut self) {}
    fn kill_child_processes_sync(&mut self) {}
    fn stop_child_processes(&mut self) {}
    fn recover_hosts(&mut self) {}
    fn shutdown_telemetry(&mut self) {}
    fn build_renderer_url(&self, origin: &str, token: Option<&str>, _external: bool) -> String {
        let base = origin.trim_end_matches('/');
        match token {
            Some(tok) if !tok.is_empty() => format!("{base}/?token={tok}"),
            _ => base.to_string(),
        }
    }
    fn sleep_ms(&mut self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectController {
    pub server_handle: Option<ConnectHandleState>,
    pub closing_server_handle: Option<ConnectHandleState>,
    pub server_close_requested: bool,
    pub consecutive_connect_failures: u32,
}

impl ConnectController {
    pub fn renderer_dist_root(&self, host: &dyn ConnectHost) -> String {
        if let Some(preview) = host.preview_renderer_dist_root() {
            return preview;
        }
        let base = if host.is_packaged() {
            host.resources_path()
        } else {
            host.app_path()
        };
        format!("{}/desktop-dist", base.trim_end_matches(['/', '\\']))
    }

    pub fn web_assets_ready(&self, host: &dyn ConnectHost) -> bool {
        let root = self.renderer_dist_root(host);
        host.index_html_exists(&root)
    }

    pub fn wait_for_web_assets(&self, host: &mut dyn ConnectHost) -> WebAssetsPoll {
        if self.web_assets_ready(host) {
            return WebAssetsPoll::Appeared;
        }
        let started_at = host.now_ms();
        loop {
            let waited = host.now_ms().saturating_sub(started_at);
            match web_assets_poll(
                self.web_assets_ready(host),
                self.server_close_requested,
                host.window_destroyed(),
                waited,
            ) {
                WebAssetsPoll::KeepWaiting => host.sleep_ms(WEB_ASSETS_WAIT_INTERVAL_MS),
                outcome => return outcome,
            }
        }
    }

    pub fn embedded_server_origin(&self) -> Option<&str> {
        self.server_handle.as_ref().map(|h| h.origin.as_str())
    }

    pub fn recover_server_hosts(&self, host: &mut dyn ConnectHost) {
        if self.server_handle.is_some() {
            host.recover_hosts();
        }
    }

    pub fn read_server_token(&self, host: &dyn ConnectHost) -> Option<String> {
        host.read_token_file()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    }

    pub fn close_server_handle(&mut self, host: &mut dyn ConnectHost) {
        self.server_close_requested = true;
        if let Some(mut handle) = self.server_handle.take() {
            handle.closed = true;
            self.closing_server_handle = Some(handle);
            host.close_handle();
        }
    }

    pub fn kill_server_child_processes_sync(&mut self, host: &mut dyn ConnectHost) {
        if self.server_handle.is_some() || self.closing_server_handle.is_some() {
            host.kill_child_processes_sync();
        }
    }

    pub fn stop_server_child_processes(&mut self, host: &mut dyn ConnectHost) {
        if self.server_handle.is_some() || self.closing_server_handle.is_some() {
            host.stop_child_processes();
        }
    }

    pub fn shutdown_server_telemetry(&mut self, host: &mut dyn ConnectHost) -> bool {
        if self.server_handle.is_none() {
            return false;
        }
        host.shutdown_telemetry();
        true
    }

    pub fn load_renderer(&self, host: &mut dyn ConnectHost, target_url: &str) -> Result<(), String> {
        match host.load_url(target_url) {
            Ok(()) => Ok(()),
            Err(err) if is_startup_page_abort(&err) => Ok(()),
            Err(err) => Err(err),
        }
    }

    pub fn connect_once(&mut self, host: &mut dyn ConnectHost) -> Result<(), String> {
        if self.server_close_requested {
            return Ok(());
        }
        let external = host.external_server_url();
        let (origin, token, is_external) = if let Some(ext) = external {
            (ext, self.read_server_token(host), true)
        } else {
            let origin = match &self.server_handle {
                Some(h) => h.origin.clone(),
                None => {
                    if host.is_packaged() {
                        match self.wait_for_web_assets(host) {
                            WebAssetsPoll::Appeared => {}
                            WebAssetsPoll::Aborted => return Ok(()),
                            WebAssetsPoll::Timeout => {
                                self.consecutive_connect_failures += 1;
                                return Err("timed out waiting for web assets".to_string());
                            }
                            WebAssetsPoll::KeepWaiting => {}
                        }
                    }
                    let dist = self.renderer_dist_root(host);
                    let assets = if self.web_assets_ready(host) { Some(dist.as_str()) } else { None };
                    match host.start_desktop_server(assets, !host.is_packaged()) {
                        Ok(o) => {
                            self.server_handle = Some(ConnectHandleState { origin: o.clone(), closed: false });
                            o
                        }
                        Err(err) => {
                            self.consecutive_connect_failures += 1;
                            return Err(redact_connect_message(&err));
                        }
                    }
                }
            };
            (origin, None, false)
        };
        if !host.window_destroyed() {
            let url = host.build_renderer_url(&origin, token.as_deref(), is_external);
            if let Err(err) = self.load_renderer(host, &url) {
                self.consecutive_connect_failures += 1;
                return Err(redact_connect_message(&err));
            }
            self.consecutive_connect_failures = 0;
        }
        Ok(())
    }

    pub fn connect(&mut self, host: &mut dyn ConnectHost) -> Result<(), String> {
        if self.server_close_requested {
            return Ok(());
        }
        self.connect_once(host)
    }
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
        assert_eq!(web_assets_poll(false, false, false, WEB_ASSETS_WAIT_TIMEOUT_MS), WebAssetsPoll::Timeout);
        assert_eq!(web_assets_poll(false, false, false, 10), WebAssetsPoll::KeepWaiting);
    }
}
