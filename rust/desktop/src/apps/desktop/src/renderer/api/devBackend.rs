//! Port of apps/desktop/src/renderer/api/devBackend.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/api/devBackend.ts";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendName {
    Default,
    Multi,
}

impl BackendName {
    pub fn as_str(&self) -> &'static str {
        match self {
            BackendName::Default => "default",
            BackendName::Multi => "multi",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "default" => Some(BackendName::Default),
            "multi" => Some(BackendName::Multi),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevBackendState {
    pub current: String,
    pub presets: Vec<(BackendName, String)>,
}

/// Build the initial state from injected dev globals (null when not in dev
/// mode or when no presets were injected).
pub fn initial_dev_backend_state(
    dev: bool,
    presets: Option<&Value>,
    proxy_target: Option<&str>,
) -> Option<DevBackendState> {
    if !dev {
        return None;
    }
    let presets = presets?;
    let default_url = presets.get("default").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let multi_url = presets.get("multi").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let current = match proxy_target {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => default_url.clone(),
    };
    Some(DevBackendState {
        current,
        presets: vec![
            (BackendName::Default, default_url),
            (BackendName::Multi, multi_url),
        ],
    })
}

fn parse_state(value: &Value) -> Option<DevBackendState> {
    let current = value.get("current")?.as_str()?.to_string();
    let presets = value.get("presets")?;
    let default_url = presets.get("default").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let multi_url = presets.get("multi").and_then(|v| v.as_str()).unwrap_or("").to_string();
    Some(DevBackendState {
        current,
        presets: vec![
            (BackendName::Default, default_url),
            (BackendName::Multi, multi_url),
        ],
    })
}

fn parse_state_text(text: &str) -> Option<DevBackendState> {
    let value: Value = serde_json::from_str(text).ok()?;
    parse_state(&value)
}

/// GET `/__kimi-dev/backend` (only in dev builds).
pub fn fetch_dev_backend_state(dev: bool, transport: impl Fn(&str, Option<&str>) -> Option<(u16, String)>) -> Option<DevBackendState> {
    if !dev {
        return None;
    }
    let (status, body) = transport("/__kimi-dev/backend", None)?;
    if !(200..300).contains(&status) {
        return None;
    }
    parse_state_text(&body)
}

/// POST `/__kimi-dev/backend` with `{"name": ...}`.
pub fn switch_dev_backend(
    name: &BackendName,
    transport: impl Fn(&str, Option<&str>) -> Option<(u16, String)>,
) -> Option<DevBackendState> {
    let body = format!("{{\"name\":\"{}\"}}", name.as_str());
    let (status, response) = transport("/__kimi-dev/backend", Some(&body))?;
    if !(200..300).contains(&status) {
        return None;
    }
    parse_state_text(&response)
}

pub fn short_origin(origin: &str) -> String {
    let without_scheme = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .unwrap_or(origin);
    without_scheme.trim_end_matches('/').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::json;

    #[core::prelude::v1::test]
    fn initial_state_requires_dev_and_presets() {
        assert!(initial_dev_backend_state(false, Some(&json!({"default":"a"})), None).is_none());
        assert!(initial_dev_backend_state(true, None, None).is_none());
        let presets = json!({"default":"http://a","multi":"http://b"});
        let s = initial_dev_backend_state(true, Some(&presets), Some("http://proxy")).unwrap();
        assert_eq!(s.current, "http://proxy");
        let s2 = initial_dev_backend_state(true, Some(&presets), None).unwrap();
        assert_eq!(s2.current, "http://a");
    }

    #[core::prelude::v1::test]
    fn short_origin_matches_ts() {
        assert_eq!(short_origin("https://example.com/"), "example.com");
    }

    #[core::prelude::v1::test]
    fn backend_name_round_trips() {
        assert_eq!(BackendName::parse("multi"), Some(BackendName::Multi));
        assert_eq!(BackendName::parse("x"), None);
    }
}