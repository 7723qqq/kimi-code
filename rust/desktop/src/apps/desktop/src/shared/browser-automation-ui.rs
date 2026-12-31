//! Port of apps/desktop/src/shared/browser-automation-ui.ts.

use super::browser_run::{as_browser_controller, BrowserController};
use serde_json::{Map, Value};

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn is_browser_id(value: &Value) -> bool {
    let Some(text) = value.as_str() else {
        return false;
    };
    let units = utf16_len(text);
    (1..=128).contains(&units)
        && text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '-'))
}

fn is_nullable_id(value: &Value) -> bool {
    value.is_null() || is_browser_id(value)
}

fn exact_keys(obj: &Map<String, Value>, keys: &[&str]) -> bool {
    obj.len() == keys.len() && keys.iter().all(|key| obj.contains_key(*key))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserUiTab {
    pub tab_id: String,
    pub browser_id: String,
}

fn parse_tab(value: &Value) -> Option<BrowserUiTab> {
    let obj = value.as_object()?;
    if !exact_keys(obj, &["tabId", "browserId"]) {
        return None;
    }
    let tab_id = obj.get("tabId")?;
    let browser_id = obj.get("browserId")?;
    if !is_browser_id(tab_id) || !is_browser_id(browser_id) {
        return None;
    }
    Some(BrowserUiTab {
        tab_id: tab_id.as_str()?.to_string(),
        browser_id: browser_id.as_str()?.to_string(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserUiState {
    pub turn_id: Option<String>,
    pub panel_visible: bool,
    pub active_tab_id: Option<String>,
    pub tabs: Vec<BrowserUiTab>,
    pub workspace_root: Option<Option<String>>,
    pub permission_mode: Option<String>,
    pub controlled_controller: Option<BrowserController>,
    pub controlled_tab_id: Option<String>,
    pub controlled_lease_id: Option<String>,
}

pub fn as_browser_ui_state(value: &Value) -> Option<BrowserUiState> {
    let obj = value.as_object()?;
    let turn_id = obj.get("turnId")?;
    if !is_nullable_id(turn_id) {
        return None;
    }
    let panel_visible = obj.get("panelVisible")?.as_bool()?;
    let active_tab_id = obj.get("activeTabId")?;
    if !is_nullable_id(active_tab_id) {
        return None;
    }
    let tabs_value = obj.get("tabs")?.as_array()?;
    let mut tabs = Vec::with_capacity(tabs_value.len());
    for tab in tabs_value {
        tabs.push(parse_tab(tab)?);
    }
    let workspace_root = match obj.get("workspaceRoot") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) => {
            if utf16_len(text) > 4096 {
                return None;
            }
            Some(Some(text.clone()))
        }
        Some(_) => return None,
    };
    let permission_mode = match obj.get("permissionMode") {
        None => None,
        Some(value) => {
            let text = value.as_str()?;
            if !matches!(text, "manual" | "auto" | "yolo" | "unrestricted") {
                return None;
            }
            Some(text.to_string())
        }
    };
    let controlled_controller = match obj.get("controlledController") {
        None => None,
        Some(value) => Some(as_browser_controller(value)?),
    };
    let controlled_tab_value = obj.get("controlledTabId")?;
    let controlled_lease_value = obj.get("controlledLeaseId")?;
    let (controlled_tab_id, controlled_lease_id) = if controlled_tab_value.is_null()
        && controlled_lease_value.is_null()
    {
        (None, None)
    } else if is_browser_id(controlled_tab_value) && is_browser_id(controlled_lease_value) {
        (
            Some(controlled_tab_value.as_str()?.to_string()),
            Some(controlled_lease_value.as_str()?.to_string()),
        )
    } else {
        return None;
    };
    Some(BrowserUiState {
        turn_id: turn_id.as_str().map(str::to_string),
        panel_visible,
        active_tab_id: active_tab_id.as_str().map(str::to_string),
        tabs,
        workspace_root,
        permission_mode,
        controlled_controller,
        controlled_tab_id,
        controlled_lease_id,
    })
}

pub fn is_browser_ui_state(value: &Value) -> bool {
    as_browser_ui_state(value).is_some()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserUiCommand {
    GetState,
    ActivatePanel,
    CreateTab,
    ReleaseTab { tab_id: String, expected_lease_id: String },
    ActivateTab { tab_id: String },
    SwitchTab { tab_id: String },
    CloseTab { tab_id: String, expected_lease_id: String },
}

pub fn as_browser_ui_command(value: &Value) -> Option<BrowserUiCommand> {
    let obj = value.as_object()?;
    let action = obj.get("action")?.as_str()?;
    match action {
        "get_state" => exact_keys(obj, &["action"]).then_some(BrowserUiCommand::GetState),
        "activate_panel" => exact_keys(obj, &["action"]).then_some(BrowserUiCommand::ActivatePanel),
        "create_tab" => exact_keys(obj, &["action"]).then_some(BrowserUiCommand::CreateTab),
        "release_tab" => {
            if !exact_keys(obj, &["action", "tabId", "expectedLeaseId"]) {
                return None;
            }
            let tab_id = obj.get("tabId")?;
            let lease = obj.get("expectedLeaseId")?;
            if !is_browser_id(tab_id) || !is_browser_id(lease) {
                return None;
            }
            Some(BrowserUiCommand::ReleaseTab {
                tab_id: tab_id.as_str()?.to_string(),
                expected_lease_id: lease.as_str()?.to_string(),
            })
        }
        "activate_tab" | "switch_tab" => {
            if !exact_keys(obj, &["action", "tabId"]) {
                return None;
            }
            let tab_id = obj.get("tabId")?;
            if !is_browser_id(tab_id) {
                return None;
            }
            let id = tab_id.as_str()?.to_string();
            Some(if action == "activate_tab" {
                BrowserUiCommand::ActivateTab { tab_id: id }
            } else {
                BrowserUiCommand::SwitchTab { tab_id: id }
            })
        }
        "close_tab" => {
            if !exact_keys(obj, &["action", "tabId", "expectedLeaseId"]) {
                return None;
            }
            let tab_id = obj.get("tabId")?;
            let lease = obj.get("expectedLeaseId")?;
            if !is_browser_id(tab_id) || !is_browser_id(lease) {
                return None;
            }
            Some(BrowserUiCommand::CloseTab {
                tab_id: tab_id.as_str()?.to_string(),
                expected_lease_id: lease.as_str()?.to_string(),
            })
        }
        _ => None,
    }
}

fn positive_integer(value: &Value) -> Option<u64> {
    if let Some(number) = value.as_u64() {
        return (number >= 1).then_some(number);
    }
    let number = value.as_f64()?;
    if number.is_finite() && number.fract() == 0.0 && number >= 1.0 && number <= u64::MAX as f64 {
        Some(number as u64)
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserUiRequest {
    Command {
        request_id: u64,
        session_id: Option<String>,
        controller: Option<BrowserController>,
        main_turn_number: Option<u64>,
        command: BrowserUiCommand,
    },
    Cancel {
        request_id: u64,
    },
}

pub fn as_browser_ui_request(value: &Value) -> Option<BrowserUiRequest> {
    let obj = value.as_object()?;
    let request_id = positive_integer(obj.get("requestId")?)?;
    if obj.get("cancel") == Some(&Value::Bool(true)) {
        if !exact_keys(obj, &["requestId", "cancel"]) {
            return None;
        }
        return Some(BrowserUiRequest::Cancel { request_id });
    }
    let command = as_browser_ui_command(obj.get("command")?)?;
    if obj.contains_key("mainTurnNumber") {
        if !obj.keys().all(|k| matches!(k.as_str(), "requestId" | "sessionId" | "mainTurnNumber" | "command")) {
            return None;
        }
        let session_val = obj.get("sessionId")?;
        if !is_browser_id(session_val) {
            return None;
        }
        let session_id = session_val.as_str()?.to_string();
        let turn_num = obj.get("mainTurnNumber")?.as_f64()?;
        if !turn_num.is_finite() || turn_num.fract() != 0.0 || !(0.0..=9_007_199_254_740_991.0).contains(&turn_num) {
            return None;
        }
        return Some(BrowserUiRequest::Command {
            request_id,
            session_id: Some(session_id),
            controller: None,
            main_turn_number: Some(turn_num as u64),
            command,
        });
    }
    if !obj.keys().all(|k| matches!(k.as_str(), "requestId" | "sessionId" | "controller" | "command")) {
        return None;
    }
    let session_id = match obj.get("sessionId") {
        None => None,
        Some(value) => {
            if !is_browser_id(value) {
                return None;
            }
            Some(value.as_str()?.to_string())
        }
    };
    let controller = match obj.get("controller") {
        None => None,
        Some(value) => Some(as_browser_controller(value)?),
    };
    Some(BrowserUiRequest::Command {
        request_id,
        session_id,
        controller,
        main_turn_number: None,
        command,
    })
}

pub fn is_browser_ui_request(value: &Value) -> bool {
    as_browser_ui_request(value).is_some()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserUiResponse {
    pub request_id: u64,
    pub ok: bool,
    pub state: Option<BrowserUiState>,
    pub error: Option<String>,
}

pub fn as_browser_ui_response(value: &Value) -> Option<BrowserUiResponse> {
    let obj = value.as_object()?;
    for key in obj.keys() {
        if !matches!(key.as_str(), "requestId" | "ok" | "state" | "error") {
            return None;
        }
    }
    let request_id = positive_integer(obj.get("requestId")?)?;
    let ok = obj.get("ok")?.as_bool()?;
    let state = match obj.get("state") {
        None => None,
        Some(value) => Some(as_browser_ui_state(value)?),
    };
    let error = match obj.get("error") {
        None => None,
        Some(value) => Some(value.as_str()?.to_string()),
    };
    Some(BrowserUiResponse { request_id, ok, state, error })
}

pub fn is_browser_ui_response(value: &Value) -> bool {
    as_browser_ui_response(value).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state() -> serde_json::Value {
        json!({
            "turnId": null,
            "panelVisible": true,
            "activeTabId": "t1",
            "tabs": [{"tabId": "t1", "browserId": "b1"}],
            "workspaceRoot": null,
            "permissionMode": "auto",
            "controlledTabId": "t1",
            "controlledLeaseId": "lease-1",
            "extra": 1
        })
    }

    #[core::prelude::v1::test]
    fn validates_ui_state_with_lease_pairs() {
        let parsed = as_browser_ui_state(&state()).unwrap();
        assert_eq!(parsed.tabs.len(), 1);
        assert_eq!(parsed.controlled_tab_id.as_deref(), Some("t1"));
        assert_eq!(parsed.workspace_root, Some(None));
        let mut invalid = state();
        invalid.as_object_mut().unwrap().insert("controlledLeaseId".to_string(), json!(null));
        assert!(as_browser_ui_state(&invalid).is_none());
        let mut bad_mode = state();
        bad_mode.as_object_mut().unwrap().insert("permissionMode".to_string(), json!("x"));
        assert!(as_browser_ui_state(&bad_mode).is_none());
    }

    #[core::prelude::v1::test]
    fn validates_commands_and_requests() {
        let request = json!({
            "requestId": 1,
            "sessionId": "s1",
            "command": {"action": "close_tab", "tabId": "t1", "expectedLeaseId": "l1"}
        });
        assert!(is_browser_ui_request(&request));
        assert_eq!(
            as_browser_ui_request(&request),
            Some(BrowserUiRequest::Command {
                request_id: 1,
                session_id: Some("s1".to_string()),
                controller: None,
                main_turn_number: None,
                command: BrowserUiCommand::CloseTab {
                    tab_id: "t1".to_string(),
                    expected_lease_id: "l1".to_string(),
                },
            })
        );
        assert_eq!(
            as_browser_ui_request(&json!({
                "requestId": 5,
                "sessionId": "s1",
                "mainTurnNumber": 0,
                "command": {"action": "get_state"}
            })),
            Some(BrowserUiRequest::Command {
                request_id: 5,
                session_id: Some("s1".to_string()),
                controller: None,
                main_turn_number: Some(0),
                command: BrowserUiCommand::GetState,
            })
        );
        assert!(!is_browser_ui_request(&json!({
            "requestId": 6,
            "mainTurnNumber": 1,
            "command": {"action": "get_state"}
        })));
        assert!(!is_browser_ui_request(&json!({
            "requestId": 7,
            "sessionId": "s1",
            "extra": true,
            "command": {"action": "get_state"}
        })));
        assert_eq!(
            as_browser_ui_request(&json!({"requestId": 2, "cancel": true})),
            Some(BrowserUiRequest::Cancel { request_id: 2 })
        );
        assert!(!is_browser_ui_request(&json!({"requestId": 0, "cancel": true})));
        assert!(!is_browser_ui_request(&json!({
            "requestId": 3, "cancel": true, "extra": 1
        })));
        assert!(!is_browser_ui_request(&json!({
            "requestId": 4, "command": {"action": "get_state", "extra": 1}
        })));
    }

    #[core::prelude::v1::test]
    fn validates_responses() {
        let response = json!({
            "requestId": 1, "ok": true, "state": state(), "error": null
        });
        assert!(as_browser_ui_response(&response).is_none());
        let ok = json!({"requestId": 1, "ok": false, "error": "boom"});
        let parsed = as_browser_ui_response(&ok).unwrap();
        assert!(!parsed.ok);
        assert_eq!(parsed.error.as_deref(), Some("boom"));
        assert!(as_browser_ui_response(&json!({"requestId": 1, "ok": true, "extra": 1})).is_none());
    }
}