//! Port of packages/app-core/src/api/daemon/superagentWs.ts.
//! Mirrors the observable protocol helpers; socket ownership itself stays in
//! the desktop transport layer.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::Value;

pub const WS_BEARER_PROTOCOL_PREFIX: &str = "kimi-code.bearer.";
pub const HEARTBEAT_INTERVAL_MS: u64 = 10_000;
pub const RECONNECT_BASE_DELAY_MS: u64 = 1_000;
pub const RECONNECT_MAX_DELAY_MS: u64 = 30_000;
pub const DEFAULT_UNAVAILABLE_CODE: f64 = 40423.0;

pub fn ws_bearer_protocols(token: Option<&str>) -> Option<Vec<String>> {
    token.map(|token| vec![format!("{WS_BEARER_PROTOCOL_PREFIX}{token}")])
}

pub fn reconnect_delay_ms(attempts: u32) -> u64 {
    let factor = 1u64.checked_shl(attempts).unwrap_or(u64::MAX);
    RECONNECT_BASE_DELAY_MS
        .saturating_mul(factor)
        .min(RECONNECT_MAX_DELAY_MS)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconnectBackoff {
    attempts: u32,
}

impl ReconnectBackoff {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    /// `ws.onopen` resets the attempt counter.
    pub fn on_open(&mut self) {
        self.attempts = 0;
    }

    /// `scheduleReconnect`: delay is computed from the current attempts value,
    /// then attempts is incremented.
    pub fn next_delay_ms(&mut self) -> u64 {
        let delay = reconnect_delay_ms(self.attempts);
        self.attempts = self.attempts.saturating_add(1);
        delay
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SuperAgentFrameRoute {
    Snapshot(Value),
    Attention(Value),
    Unavailable(f64),
    Ignore,
}

/// Mirrors the `ws.onmessage` dispatch block. JSON parse failures and `null`
/// frames are errors (TS throws reading `.type` on null).
pub fn route_super_agent_frame(raw: &str) -> Result<SuperAgentFrameRoute, String> {
    let parsed: Value = serde_json::from_str(raw).map_err(|error| error.to_string())?;
    if parsed.is_null() {
        return Err("Cannot read properties of null".to_string());
    }
    let Some(object) = parsed.as_object() else {
        return Ok(SuperAgentFrameRoute::Ignore);
    };
    let frame_type = object.get("type").and_then(Value::as_str);
    match frame_type {
        Some("superagent.snapshot") => {
            if let Some(data) = object.get("data") {
                return Ok(SuperAgentFrameRoute::Snapshot(data.clone()));
            }
        }
        Some("superagent.attention") => {
            if let Some(data) = object.get("data") {
                return Ok(SuperAgentFrameRoute::Attention(data.clone()));
            }
        }
        Some("superagent.unavailable") => {
            let code = object
                .get("code")
                .and_then(Value::as_f64)
                .unwrap_or(DEFAULT_UNAVAILABLE_CODE);
            return Ok(SuperAgentFrameRoute::Unavailable(code));
        }
        _ => {}
    }
    Ok(SuperAgentFrameRoute::Ignore)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn builds_bearer_protocols_like_ts() {
        assert_eq!(ws_bearer_protocols(None), None);
        assert_eq!(ws_bearer_protocols(Some("")), Some(vec![WS_BEARER_PROTOCOL_PREFIX.to_string()]));
        assert_eq!(
            ws_bearer_protocols(Some("tok")),
            Some(vec!["kimi-code.bearer.tok".to_string()])
        );
    }

    #[core::prelude::v1::test]
    fn computes_exponential_reconnect_delays_with_cap() {
        let mut backoff = ReconnectBackoff::new();
        assert_eq!(backoff.next_delay_ms(), 1_000);
        assert_eq!(backoff.next_delay_ms(), 2_000);
        assert_eq!(backoff.next_delay_ms(), 4_000);
        assert_eq!(backoff.next_delay_ms(), 8_000);
        assert_eq!(backoff.next_delay_ms(), 16_000);
        assert_eq!(backoff.next_delay_ms(), 30_000);
        assert_eq!(backoff.attempts(), 6);
        backoff.on_open();
        assert_eq!(backoff.attempts(), 0);
        assert_eq!(backoff.next_delay_ms(), 1_000);
        assert_eq!(reconnect_delay_ms(100), 30_000);
    }

    #[core::prelude::v1::test]
    fn routes_frames_and_logs_parse_errors() {
        assert_eq!(
            route_super_agent_frame(r#"{"type":"superagent.snapshot","data":{"a":1}}"#),
            Ok(SuperAgentFrameRoute::Snapshot(json!({"a": 1})))
        );
        assert_eq!(
            route_super_agent_frame(r#"{"type":"superagent.attention","data":null}"#),
            Ok(SuperAgentFrameRoute::Attention(json!(null)))
        );
        assert_eq!(
            route_super_agent_frame(r#"{"type":"superagent.unavailable","code":500}"#),
            Ok(SuperAgentFrameRoute::Unavailable(500.0))
        );
        assert_eq!(
            route_super_agent_frame(r#"{"type":"superagent.unavailable"}"#),
            Ok(SuperAgentFrameRoute::Unavailable(40423.0))
        );
        assert_eq!(
            route_super_agent_frame(r#"{"type":"superagent.snapshot"}"#),
            Ok(SuperAgentFrameRoute::Ignore)
        );
        assert_eq!(route_super_agent_frame("[1,2]"), Ok(SuperAgentFrameRoute::Ignore));
        assert!(route_super_agent_frame("not json").is_err());
        assert!(route_super_agent_frame("null").is_err());
    }
}