//! Port of `apps/desktop/src/main/release/configuredChannel.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::main::server::region::server_request_target;
use serde_json::Value;
use std::time::Duration;

pub const TS_SOURCE: &str = "apps/desktop/src/main/release/configuredChannel.ts";
pub const TS_LINES: usize = 32;

pub type ConfiguredUpdateChannel = String;
pub const CONFIGURED_UPDATE_CHANNEL_VALUES: &[&str] = &["latest", "canary", "stable"];
const CONFIG_FETCH_TIMEOUT_MS: u64 = 3_000;

pub fn parse_configured_update_channel(body: &Value) -> Option<ConfiguredUpdateChannel> {
    let data = body.as_object()?.get("data")?.as_object()?;
    let value = data.get("update_channel")?.as_str()?;
    if CONFIGURED_UPDATE_CHANNEL_VALUES.contains(&value) {
        Some(value.to_string())
    } else {
        None
    }
}

pub fn fetch_configured_update_channel(timeout_ms: Option<u64>) -> Result<Option<ConfiguredUpdateChannel>, String> {
    let target = server_request_target().ok_or_else(|| "KAP server is unavailable".to_string())?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_millis(timeout_ms.unwrap_or(CONFIG_FETCH_TIMEOUT_MS)))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("{}/api/v1/config", target.base_url.trim_end_matches('/'));
    let mut req = client.get(url);
    if let Some(auth) = &target.authorization {
        req = req.header("Authorization", auth);
    }
    let response = req.send().map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("config request returned HTTP {}", response.status().as_u16()));
    }
    let body: Value = response.json().map_err(|e| e.to_string())?;
    Ok(parse_configured_update_channel(&body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn parses_channel() {
        assert_eq!(parse_configured_update_channel(&json!({"data":{"update_channel":"canary"}})).as_deref(), Some("canary"));
        assert_eq!(parse_configured_update_channel(&json!({"data":{"update_channel":"nightly"}})), None);
        assert_eq!(parse_configured_update_channel(&json!({"data":{}})), None);
        assert_eq!(parse_configured_update_channel(&json!(null)), None);
    }
}