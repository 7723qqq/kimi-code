//! Port of `apps/desktop/src/main/server/remote-control-restore.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/main/server/remote-control-restore.ts";
pub const TS_LINES: usize = 46;
pub const RESTORE_TIMEOUT_MS: u64 = 10_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteControlRestoreState {
    pub restore_enabled: bool,
    pub previous_enabled: bool,
}

pub fn should_restore_remote_control(state: &RemoteControlRestoreState) -> bool {
    state.restore_enabled && state.previous_enabled
}

#[derive(Clone, Debug, PartialEq)]
pub struct HttpResponse {
    pub ok: bool,
    pub status: u16,
    pub payload: Option<Value>,
}

pub trait RemoteControlFetcher {
    fn post_json(&mut self, url: &str, headers: &[(String, String)], body: &Value, timeout_ms: u64) -> Result<HttpResponse, String>;
}

pub fn restore_remote_control_on_startup(
    state: &RemoteControlRestoreState,
    origin: &str,
    token: Option<&str>,
    fetcher: &mut impl RemoteControlFetcher,
    warn: &impl Fn(&str),
    on_finished: &impl Fn(),
) {
    if !should_restore_remote_control(state) {
        return;
    }
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    if let Some(token) = token {
        headers.push(("Authorization".to_string(), format!("Bearer {token}")));
    }
    let url = format!("{origin}/api/v1/remote-control");
    let outcome = (|| -> Result<(), String> {
        let response = fetcher.post_json(&url, &headers, &json!({"enabled": true}), RESTORE_TIMEOUT_MS)?;
        if !response.ok {
            let message = response
                .payload
                .as_ref()
                .and_then(|p| p.get("msg"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("HTTP {}", response.status));
            return Err(message);
        }
        let Some(code) = response.payload.as_ref().and_then(|p| p.get("code")).and_then(Value::as_f64) else {
            return Err("Invalid response".to_string());
        };
        if code != 0.0 {
            let message = response
                .payload
                .as_ref()
                .and_then(|p| p.get("msg"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("code {code}"));
            return Err(message);
        }
        Ok(())
    })();
    if let Err(error) = outcome {
        warn(&format!("[kimi-desktop] failed to restore Remote Control state: {error}"));
    }
    on_finished();
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fetcher {
        response: Result<HttpResponse, String>,
        last_url: Option<String>,
        headers: Vec<(String, String)>,
    }
    impl RemoteControlFetcher for Fetcher {
        fn post_json(&mut self, url: &str, headers: &[(String, String)], _: &Value, timeout: u64) -> Result<HttpResponse, String> {
            assert_eq!(timeout, RESTORE_TIMEOUT_MS);
            self.last_url = Some(url.to_string());
            self.headers = headers.to_vec();
            self.response.clone()
        }
    }

    #[core::prelude::v1::test]
    fn restores_only_when_enabled_and_logs_failures() {
        let disabled = RemoteControlRestoreState { restore_enabled: false, previous_enabled: true };
        assert!(!should_restore_remote_control(&disabled));
        let state = RemoteControlRestoreState { restore_enabled: true, previous_enabled: true };
        assert!(should_restore_remote_control(&state));
        let mut fetcher = Fetcher { response: Ok(HttpResponse { ok: true, status: 200, payload: Some(json!({"code": 0})) }), last_url: None, headers: vec![] };
        let warnings = std::cell::RefCell::new(Vec::<String>::new());
        let finished = std::cell::Cell::new(0);
        restore_remote_control_on_startup(&state, "http://127.0.0.1:1", Some("tok"), &mut fetcher, &|m| warnings.borrow_mut().push(m.to_string()), &|| finished.set(finished.get() + 1));
        assert_eq!(finished.get(), 1);
        assert!(warnings.borrow().is_empty());
        assert_eq!(fetcher.last_url.as_deref(), Some("http://127.0.0.1:1/api/v1/remote-control"));
        assert!(fetcher.headers.iter().any(|(k, v)| k == "Authorization" && v == "Bearer tok"));
        let mut failing = Fetcher { response: Ok(HttpResponse { ok: false, status: 500, payload: Some(json!({"msg": "nope"})) }), last_url: None, headers: vec![] };
        restore_remote_control_on_startup(&state, "http://x", None, &mut failing, &|m| warnings.borrow_mut().push(m.to_string()), &|| finished.set(finished.get() + 1));
        assert!(warnings.borrow()[0].ends_with("nope"));
        assert_eq!(finished.get(), 2);
    }
}