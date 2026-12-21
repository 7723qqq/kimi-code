//! Port of packages/app-core/src/client/mcpAuthCard.ts.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpAuthRequest {
    pub server_name: Option<String>,
    pub wait_id: String,
    pub authorization_url: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpAuthPhase {
    Connected,
    Cancelled,
    ReconnectFailed,
    Expired,
    Failed,
    Approval,
    Reconnecting,
    Preparing,
    Unavailable,
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpAuthCard {
    pub server_name: String,
    pub phase: McpAuthPhase,
    pub request: Option<McpAuthRequest>,
}

fn record(value: Option<&Value>) -> Option<&serde_json::Map<String, Value>> {
    value.and_then(Value::as_object)
}

fn parse_authority(url: &str) -> Option<(String, bool)> {
    if url.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return None;
    }
    let scheme_end = url.find(':')?;
    let scheme = url[..scheme_end].to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let rest = url[scheme_end + 1..].strip_prefix("//")?;
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = if authority.starts_with('[') {
        let close = authority.find(']')?;
        let inside = &authority[..=close];
        let tail = &authority[close + 1..];
        if !tail.is_empty() {
            if !tail.starts_with(':') {
                return None;
            }
            let port = &tail[1..];
            if !port.is_empty() && !port.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
        }
        inside.to_ascii_lowercase()
    } else {
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        if let Some(port) = port {
            if !port.is_empty() && !port.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
        }
        if host.is_empty() {
            return None;
        }
        host.to_ascii_lowercase()
    };
    Some((host, scheme == "http"))
}

pub fn is_mcp_authorization_url(value: &str) -> bool {
    let Some((host, is_http)) = parse_authority(value) else {
        return false;
    };
    if is_http {
        matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]")
    } else {
        !host.is_empty()
    }
}

fn phase_for_ended(item: &serde_json::Map<String, Value>) -> McpAuthPhase {
    let outcome = item.get("outcome").and_then(Value::as_str);
    if outcome == Some("completed") {
        return McpAuthPhase::Connected;
    }
    let note = item.get("note").and_then(Value::as_str);
    if outcome == Some("interrupted") || note == Some("mcp.oauth.cancelled") {
        return McpAuthPhase::Cancelled;
    }
    if note == Some("mcp.oauth.reconnect_failed") {
        return McpAuthPhase::ReconnectFailed;
    }
    if note == Some("mcp.oauth.expired") {
        return McpAuthPhase::Expired;
    }
    McpAuthPhase::Failed
}

pub fn mcp_auth_card_of(item: &Value) -> Option<McpAuthCard> {
    let item = item.as_object()?;
    let display = record(item.get("display"))?;
    if display.get("kind").and_then(Value::as_str) != Some("generic") {
        return None;
    }
    let detail = record(display.get("detail"))?;
    if detail.get("kind").and_then(Value::as_str) != Some("mcp_oauth") {
        return None;
    }
    let server_name = detail.get("serverName").and_then(Value::as_str)?;
    if server_name.is_empty() {
        return None;
    }
    let item_name = item.get("name").and_then(Value::as_str)?;
    if !item_name.starts_with("mcp__") {
        return None;
    }
    let server_name = server_name.to_string();
    if item.get("status").and_then(Value::as_str) == Some("ended") {
        return Some(McpAuthCard { server_name, phase: phase_for_ended(item), request: None });
    }
    let stage = item.get("stage").and_then(Value::as_str);
    if stage == Some("awaiting_approval") {
        return Some(McpAuthCard { server_name, phase: McpAuthPhase::Approval, request: None });
    }
    if stage != Some("executing") {
        return None;
    }
    let fields = record(item.get("fields"));
    if fields
        .and_then(|f| f.get("mcp.oauth.reconnecting"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        return Some(McpAuthCard { server_name, phase: McpAuthPhase::Reconnecting, request: None });
    }
    let request_value = match fields.and_then(|f| f.get("mcp.oauth.authorization_url")) {
        None => {
            return Some(McpAuthCard {
                server_name,
                phase: McpAuthPhase::Preparing,
                request: None,
            })
        }
        Some(value) => value,
    };
    let Some(request) = record(Some(request_value)) else {
        return Some(McpAuthCard { server_name, phase: McpAuthPhase::Unavailable, request: None });
    };
    if request.get("serverName").and_then(Value::as_str) != Some(server_name.as_str()) {
        return Some(McpAuthCard { server_name, phase: McpAuthPhase::Unavailable, request: None });
    }
    let wait_id = request.get("waitId").and_then(Value::as_str);
    let authorization_url = request.get("authorizationUrl").and_then(Value::as_str);
    let expires_at = request.get("expiresAt");
    let expires_at = match expires_at {
        Some(Value::Number(number)) => {
            if let Some(int) = number.as_i64() {
                if number.as_f64() == Some(int as f64) && int >= -(1i64 << 53) && int <= (1i64 << 53) - 1 {
                    Some(int)
                } else {
                    None
                }
            } else if let Some(float) = number.as_f64() {
                if float.fract() == 0.0 && float.abs() <= 9007199254740991.0 {
                    Some(float as i64)
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => None,
    };
    let (Some(wait_id), Some(authorization_url), Some(expires_at)) =
        (wait_id.filter(|v| !v.is_empty()), authorization_url, expires_at)
    else {
        return Some(McpAuthCard { server_name, phase: McpAuthPhase::Unavailable, request: None });
    };
    if !is_mcp_authorization_url(authorization_url) {
        return Some(McpAuthCard { server_name, phase: McpAuthPhase::Unavailable, request: None });
    }
    Some(McpAuthCard {
        server_name: server_name.clone(),
        phase: McpAuthPhase::Waiting,
        request: Some(McpAuthRequest {
            server_name: Some(server_name),
            wait_id: wait_id.to_string(),
            authorization_url: authorization_url.to_string(),
            expires_at,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn validates_authorization_urls() {
        assert!(is_mcp_authorization_url("https://auth.example.com/oauth?x=1"));
        assert!(is_mcp_authorization_url("http://localhost:8080/cb"));
        assert!(is_mcp_authorization_url("http://127.0.0.1/cb"));
        assert!(is_mcp_authorization_url("http://[::1]:3000/cb"));
        assert!(!is_mcp_authorization_url("http://example.com/cb"));
        assert!(!is_mcp_authorization_url("https://user:pass@example.com/"));
        assert!(!is_mcp_authorization_url("javascript:alert(1)"));
        assert!(!is_mcp_authorization_url("not a url"));
    }

    #[core::prelude::v1::test]
    fn maps_ended_and_waiting_states() {
        let ended = json!({
            "name": "mcp__srv__auth",
            "status": "ended",
            "outcome": "completed",
            "display": {"kind": "generic", "detail": {"kind": "mcp_oauth", "serverName": "srv"}}
        });
        assert_eq!(mcp_auth_card_of(&ended).unwrap().phase, McpAuthPhase::Connected);

        let waiting = json!({
            "name": "mcp__srv__auth",
            "status": "running",
            "stage": "executing",
            "fields": {
                "mcp.oauth.authorization_url": {
                    "serverName": "srv",
                    "waitId": "w1",
                    "authorizationUrl": "https://auth.example.com/x",
                    "expiresAt": 1700000000000i64
                }
            },
            "display": {"kind": "generic", "detail": {"kind": "mcp_oauth", "serverName": "srv"}}
        });
        let card = mcp_auth_card_of(&waiting).unwrap();
        assert_eq!(card.phase, McpAuthPhase::Waiting);
        assert_eq!(card.request.unwrap().wait_id, "w1");

        let preparing = json!({
            "name": "mcp__srv__auth",
            "stage": "executing",
            "display": {"kind": "generic", "detail": {"kind": "mcp_oauth", "serverName": "srv"}}
        });
        assert_eq!(mcp_auth_card_of(&preparing).unwrap().phase, McpAuthPhase::Preparing);
        let wrong_name = json!({
            "name": "other",
            "stage": "executing",
            "display": {"kind": "generic", "detail": {"kind": "mcp_oauth", "serverName": "srv"}}
        });
        assert!(mcp_auth_card_of(&wrong_name).is_none());
    }
}