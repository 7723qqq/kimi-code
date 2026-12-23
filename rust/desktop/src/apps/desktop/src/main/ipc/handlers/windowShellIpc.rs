//! Port of `apps/desktop/src/main/ipc/handlers/windowShellIpc.ts`.
//!
//! `registerWindowShellIpc` wires `ipcMain` to the window, tray, menu and
//! shortcut services. Rust keeps the pure input predicates each listener
//! applies before calling a service.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/handlers/windowShellIpc.ts";
pub const TS_LINES: usize = 190;

pub const TS_FUNCTIONS: &[&str] = &["registerWindowShellIpc"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("registerWindowShellIpc", "function")];

pub const COLOR_SCHEMES: &[&str] = &["light", "dark", "system"];
pub const WINDOWS_MENU_IDS: &[&str] = &["file", "edit", "view", "help"];
pub const QUIT_CONFIRM_CHOICES: &[&str] = &["quit", "cancel", "unavailable"];
pub const GLOBAL_SHORTCUT_ACTIONS: &[&str] = &["summonApp", "captureScreenshot"];

pub fn is_color_scheme(value: Option<&str>) -> bool {
    value.is_some_and(|value| COLOR_SCHEMES.contains(&value))
}

pub fn is_windows_menu_id(value: Option<&str>) -> bool {
    value.is_some_and(|value| WINDOWS_MENU_IDS.contains(&value))
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuPopupRequest {
    pub id: String,
    pub x: f64,
    pub y: f64,
}

/// `IPC.menuPopup` request gate: object with a known menu id and numeric x/y.
/// Returns `Err(false)` for every rejected shape (`{ opened: false }` in TS).
pub fn parse_menu_popup_request(request: &Value) -> Option<MenuPopupRequest> {
    let record = request.as_object()?;
    let id = record.get("id").and_then(Value::as_str)?;
    if !is_windows_menu_id(Some(id)) {
        return None;
    }
    let x = record.get("x").and_then(Value::as_f64)?;
    let y = record.get("y").and_then(Value::as_f64)?;
    Some(MenuPopupRequest { id: id.to_string(), x, y })
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuitConfirmResponse {
    pub choice: String,
    pub request_id: f64,
    pub continue_sessions: bool,
}

/// `IPC.quitConfirmResponse` gate: a known choice with a numeric request id;
/// `continueSessions` is normalized to `=== true`.
pub fn parse_quit_confirm_response(payload: &Value) -> Option<QuitConfirmResponse> {
    let record = payload.as_object()?;
    let choice = record.get("choice").and_then(Value::as_str)?;
    if !QUIT_CONFIRM_CHOICES.contains(&choice) {
        return None;
    }
    let request_id = record.get("requestId").and_then(Value::as_f64)?;
    Some(QuitConfirmResponse {
        choice: choice.to_string(),
        request_id,
        continue_sessions: record.get("continueSessions").and_then(Value::as_bool) == Some(true),
    })
}

/// `IPC.menuShortcut` map: string or null values only, everything else dropped.
pub fn parse_menu_shortcuts(payload: &Value) -> Option<Vec<(String, Option<String>)>> {
    let record = payload.as_object()?;
    let mut bindings = Vec::new();
    for (id, value) in record {
        match value {
            Value::String(text) => bindings.push((id.clone(), Some(text.clone()))),
            Value::Null => bindings.push((id.clone(), None)),
            _ => {}
        }
    }
    Some(bindings)
}

#[derive(Clone, Debug, PartialEq)]
pub struct GlobalShortcutRequest {
    pub action: String,
    pub binding: Option<String>,
}

/// `IPC.globalShortcut` gate: only `summonApp`/`captureScreenshot` with a string or null binding.
pub fn parse_global_shortcut(payload: &Value) -> Option<GlobalShortcutRequest> {
    let record = payload.as_object()?;
    let action = record.get("action").and_then(Value::as_str)?;
    if !GLOBAL_SHORTCUT_ACTIONS.contains(&action) {
        return None;
    }
    let binding = match record.get("binding") {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Null) => None,
        Some(_) | None => return None,
    };
    Some(GlobalShortcutRequest { action: action.to_string(), binding })
}

pub fn is_locale(value: Option<&str>) -> bool {
    matches!(value, Some("en" | "zh"))
}

/// The outcome object the Linux titlebar toggle reports after a relaunch request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinuxTitleBarOutcome {
    Unavailable,
    Cancelled,
    Error,
    Relaunching,
}

impl LinuxTitleBarOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::Cancelled => "cancelled",
            Self::Error => "error",
            Self::Relaunching => "relaunching",
        }
    }
}

/// `IPC.linuxNativeTitleBar` decision order: platform gate, sender gate,
/// blocked quit, then apply + verify before relaunching.
pub fn linux_title_bar_outcome(
    is_linux: bool,
    enabled: Option<bool>,
    from_main_renderer: bool,
    quit_blocked: bool,
    applied_mismatch: bool,
) -> LinuxTitleBarOutcome {
    if !is_linux || enabled.is_none() || !from_main_renderer {
        return LinuxTitleBarOutcome::Unavailable;
    }
    if quit_blocked {
        return LinuxTitleBarOutcome::Cancelled;
    }
    if applied_mismatch {
        return LinuxTitleBarOutcome::Error;
    }
    LinuxTitleBarOutcome::Relaunching
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn validates_ids_and_schemes() {
        assert!(is_color_scheme(Some("dark")));
        assert!(!is_color_scheme(Some("auto")));
        assert!(!is_color_scheme(None));
        assert!(is_windows_menu_id(Some("view")));
        assert!(!is_windows_menu_id(Some("tools")));
        assert!(is_locale(Some("zh")));
        assert!(!is_locale(Some("fr")));
    }

    #[core::prelude::v1::test]
    fn parses_menu_and_quit_payloads() {
        assert_eq!(
            parse_menu_popup_request(&json!({ "id": "file", "x": 1, "y": 2.5 })),
            Some(MenuPopupRequest { id: "file".into(), x: 1.0, y: 2.5 })
        );
        assert_eq!(parse_menu_popup_request(&json!({ "id": "nope", "x": 1, "y": 2 })), None);
        assert_eq!(parse_menu_popup_request(&json!({ "id": "file", "x": "1", "y": 2 })), None);
        assert_eq!(parse_menu_popup_request(&json!(null)), None);

        assert_eq!(
            parse_quit_confirm_response(&json!({ "choice": "quit", "requestId": 7, "continueSessions": true })),
            Some(QuitConfirmResponse { choice: "quit".into(), request_id: 7.0, continue_sessions: true })
        );
        assert_eq!(
            parse_quit_confirm_response(&json!({ "choice": "quit", "requestId": 7, "continueSessions": 1 })),
            Some(QuitConfirmResponse { choice: "quit".into(), request_id: 7.0, continue_sessions: false })
        );
        assert_eq!(parse_quit_confirm_response(&json!({ "choice": "later", "requestId": 7 })), None);
        assert_eq!(parse_quit_confirm_response(&json!({ "choice": "cancel" })), None);
    }

    #[core::prelude::v1::test]
    fn parses_shortcut_payloads() {
        assert_eq!(
            parse_menu_shortcuts(&json!({ "a": "Ctrl+A", "b": null, "c": 3 })),
            Some(vec![("a".to_string(), Some("Ctrl+A".to_string())), ("b".to_string(), None)])
        );
        assert_eq!(parse_menu_shortcuts(&json!([1])), None);
        assert_eq!(
            parse_global_shortcut(&json!({ "action": "summonApp", "binding": "Ctrl+Shift+K" })),
            Some(GlobalShortcutRequest { action: "summonApp".into(), binding: Some("Ctrl+Shift+K".into()) })
        );
        assert_eq!(
            parse_global_shortcut(&json!({ "action": "captureScreenshot", "binding": null })),
            Some(GlobalShortcutRequest { action: "captureScreenshot".into(), binding: None })
        );
        assert_eq!(parse_global_shortcut(&json!({ "action": "quit", "binding": null })), None);
        assert_eq!(parse_global_shortcut(&json!({ "action": "summonApp", "binding": 5 })), None);
    }

    #[core::prelude::v1::test]
    fn decides_linux_titlebar_outcomes_in_order() {
        assert_eq!(linux_title_bar_outcome(false, Some(true), true, false, false), LinuxTitleBarOutcome::Unavailable);
        assert_eq!(linux_title_bar_outcome(true, None, true, false, false), LinuxTitleBarOutcome::Unavailable);
        assert_eq!(linux_title_bar_outcome(true, Some(true), false, false, false), LinuxTitleBarOutcome::Unavailable);
        assert_eq!(linux_title_bar_outcome(true, Some(true), true, true, false), LinuxTitleBarOutcome::Cancelled);
        assert_eq!(linux_title_bar_outcome(true, Some(true), true, false, true), LinuxTitleBarOutcome::Error);
        assert_eq!(linux_title_bar_outcome(true, Some(false), true, false, false), LinuxTitleBarOutcome::Relaunching);
        assert_eq!(LinuxTitleBarOutcome::Relaunching.as_str(), "relaunching");
    }
}
