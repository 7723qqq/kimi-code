//! Ported from apps/desktop/src/main/release/configuredChannel.ts (32 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const CONFIG_FETCH_TIMEOUT_MS: u64 = 3_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfiguredUpdateChannel {
    Latest,
    Canary,
    Stable,
}

impl ConfiguredUpdateChannel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Latest => "latest",
            Self::Canary => "canary",
            Self::Stable => "stable",
        }
    }
}

/// configuredChannel.ts: parseConfiguredUpdateChannel — `{data:{update_channel}}`.
pub fn parse_configured_update_channel(body: &Value) -> Option<ConfiguredUpdateChannel> {
    let data = body.as_object()?.get("data")?.as_object()?;
    match data.get("update_channel")?.as_str()? {
        "latest" => Some(ConfiguredUpdateChannel::Latest),
        "canary" => Some(ConfiguredUpdateChannel::Canary),
        "stable" => Some(ConfiguredUpdateChannel::Stable),
        _ => None,
    }
}

/// configuredChannel.ts: fetchConfiguredUpdateChannel (blocking port).
pub fn fetch_configured_update_channel(
    base_url: &str,
    authorization: Option<&str>,
    timeout_ms: u64,
) -> Result<Option<ConfiguredUpdateChannel>, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_millis(timeout_ms.max(1)))
        .build()
        .map_err(|e| e.to_string())?;
    let mut builder = client.get(format!("{}/api/v1/config", base_url.trim_end_matches('/')));
    if let Some(authorization) = authorization {
        builder = builder.header("Authorization", authorization);
    }
    let response = builder.send().map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("config request returned HTTP {}", response.status().as_u16()));
    }
    let body: Value = response.json().map_err(|e| e.to_string())?;
    Ok(parse_configured_update_channel(&body))
}

pub fn configured_channel_self_checks() -> Result<(), String> {
    if parse_configured_update_channel(&json!({"data":{"update_channel":"latest"}}))
        != Some(ConfiguredUpdateChannel::Latest)
    {
        return Err("latest".into());
    }
    if parse_configured_update_channel(&json!({"data":{"update_channel":"canary"}}))
        != Some(ConfiguredUpdateChannel::Canary)
    {
        return Err("canary".into());
    }
    if parse_configured_update_channel(&json!({"data":{"update_channel":"stable"}}))
        != Some(ConfiguredUpdateChannel::Stable)
    {
        return Err("stable".into());
    }
    for bad in [
        json!(null),
        json!([]),
        json!({}),
        json!({"data":null}),
        json!({"data":{}}),
        json!({"data":{"update_channel":"beta"}}),
        json!({"data":{"update_channel":1}}),
    ] {
        if parse_configured_update_channel(&bad).is_some() {
            return Err(format!("should reject {bad}"));
        }
    }
    Ok(())
}
