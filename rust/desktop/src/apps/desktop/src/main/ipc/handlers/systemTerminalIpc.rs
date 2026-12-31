//! Port of `apps/desktop/src/main/ipc/handlers/systemTerminalIpc.ts`.
//!
//! `registerSystemTerminalIpc` wires Electron dialogs, clipboard, shell and the
//! terminal manager. Rust keeps the pure input rules each handler applies:
//! terminal option/id payloads, open-in path safety, http(s)-only external links
//! and clipboard text acceptance.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::apps::desktop::src::shared::terminal_activity::{normalize_terminal_ssh_target, NativeTerminalSshTarget};

pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/handlers/systemTerminalIpc.ts";
pub const TS_LINES: usize = 219;

pub const TS_FUNCTIONS: &[&str] = &["registerSystemTerminalIpc"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("registerSystemTerminalIpc", "function")];

pub const MAX_TERMINAL_INSPECT_IDS: usize = 512;
pub const MAX_TERMINAL_ID_LENGTH: usize = 128;

/// Paths safe to hand to an external app: no quotes and no control characters.
pub fn open_in_path_is_safe(path: &str) -> bool {
    !path
        .chars()
        .any(|ch| ch == '"' || ch.is_control())
}

/// `openInApp` gate: non-empty app id and a non-empty, safe path.
pub fn valid_open_in_arguments(app_id: Option<&str>, path: Option<&str>) -> bool {
    let (Some(app_id), Some(path)) = (app_id, path) else {
        return false;
    };
    !app_id.is_empty() && !path.trim().is_empty() && open_in_path_is_safe(path)
}

/// `openExternal` only allows http(s) URLs.
pub fn is_http_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && url.len() > "https://".len()
        && !url.chars().any(char::is_whitespace)
}

/// `writeClipboardText` accepts strings only.
pub fn clipboard_text_value(text: Option<&str>) -> Option<&str> {
    text
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerminalCreateOptions {
    pub cwd: Option<String>,
    pub cols: Option<f64>,
    pub rows: Option<f64>,
    pub ssh: Option<NativeTerminalSshTarget>,
}

/// `asTerminalCreateOptions`: non-empty cwd, finite numeric size, normalized ssh.
pub fn parse_terminal_create_options(value: &Value) -> TerminalCreateOptions {
    let Some(record) = value.as_object() else {
        return TerminalCreateOptions::default();
    };
    let mut options = TerminalCreateOptions::default();
    if let Some(cwd) = record.get("cwd").and_then(Value::as_str).filter(|cwd| !cwd.is_empty()) {
        options.cwd = Some(cwd.to_string());
    }
    if let Some(cols) = record.get("cols").and_then(Value::as_f64).filter(|cols| cols.is_finite()) {
        options.cols = Some(cols);
    }
    if let Some(rows) = record.get("rows").and_then(Value::as_f64).filter(|rows| rows.is_finite()) {
        options.rows = Some(rows);
    }
    if let Some(ssh) = normalize_terminal_ssh_target(record.get("ssh")) {
        options.ssh = Some(ssh);
    }
    options
}

/// `terminalInspect` id list: an array of at most 512 non-empty ids of length
/// <= 128, de-duplicated in first-seen order.
pub fn parse_terminal_inspect_ids(ids: &Value) -> Result<Vec<String>, &'static str> {
    let Some(items) = ids.as_array() else {
        return Err("terminal-inspect: invalid terminal ids");
    };
    if items.len() > MAX_TERMINAL_INSPECT_IDS {
        return Err("terminal-inspect: invalid terminal ids");
    }
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let Some(id) = item.as_str() else {
            return Err("terminal-inspect: invalid terminal ids");
        };
        if id.is_empty() || id.encode_utf16().count() > MAX_TERMINAL_ID_LENGTH {
            return Err("terminal-inspect: invalid terminal ids");
        }
        if !out.iter().any(|existing| existing == id) {
            out.push(id.to_string());
        }
    }
    Ok(out)
}

/// `terminalInput` gate.
pub fn parse_terminal_input(payload: &Value) -> Option<(String, String)> {
    let record = payload.as_object()?;
    let id = record.get("id").and_then(Value::as_str).filter(|id| !id.is_empty())?;
    let data = record.get("data").and_then(Value::as_str)?;
    Some((id.to_string(), data.to_string()))
}

/// `terminalResize` gate.
pub fn parse_terminal_resize(payload: &Value) -> Option<(String, f64, f64)> {
    let record = payload.as_object()?;
    let id = record.get("id").and_then(Value::as_str).filter(|id| !id.is_empty())?;
    let cols = record.get("cols").and_then(Value::as_f64).filter(|cols| cols.is_finite())?;
    let rows = record.get("rows").and_then(Value::as_f64).filter(|rows| rows.is_finite())?;
    Some((id.to_string(), cols, rows))
}

/// `terminalClose` gate.
pub fn parse_terminal_close(payload: &Value) -> Option<String> {
    let record = payload.as_object()?;
    record.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).map(str::to_string)
}

pub fn as_terminal_create_options(value: &Value) -> TerminalCreateOptions {
    parse_terminal_create_options(value)
}

pub fn as_renderer_track_event(event: &str, payload: &Value) -> Option<(String, Value)> {
    if event.trim().is_empty() || !payload.is_object() {
        return None;
    }
    Some((event.to_string(), payload.clone()))
}

pub fn renderer_log_source(os_pid: Option<u32>) -> Option<String> {
    os_pid.map(|pid| format!("r{pid}"))
}

pub const SYSTEM_TERMINAL_IPC_CHANNELS: &[&str] = &[
    "openExternal",
    "writeClipboardText",
    "collectFeedbackDiagnostics",
    "serverCredential",
    "dialogOpen",
    "dialogSave",
    "openInList",
    "openInApp",
    "providerModelsFetch",
    "screenshotCapture",
    "screenshotCancel",
    "preventSystemSleep",
    "getPreventSystemSleep",
    "preventSleepState",
    "setPreventLidSleep",
    "rendererLog",
    "track",
    "terminalInspect",
    "terminalCreate",
    "terminalInput",
    "terminalResize",
    "terminalClose",
];

pub fn register_system_terminal_ipc() -> &'static [&'static str] {
    SYSTEM_TERMINAL_IPC_CHANNELS
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn validates_open_in_and_external_urls() {
        assert!(valid_open_in_arguments(Some("code"), Some("/repo/a.rs")));
        assert!(!valid_open_in_arguments(Some("code"), Some("   ")));
        assert!(!valid_open_in_arguments(None, Some("/repo/a.rs")));
        assert!(!valid_open_in_arguments(Some(""), Some("/repo/a.rs")));
        assert!(!valid_open_in_arguments(Some("code"), Some("/repo/\"a.rs")));
        assert!(!valid_open_in_arguments(Some("code"), Some("/repo/\u{1}a.rs")));
        assert!(is_http_url("https://example.com/x"));
        assert!(is_http_url("HTTP://example.com"));
        assert!(!is_http_url("file:///etc/passwd"));
        assert!(!is_http_url("https://"));
        assert!(!is_http_url("https://exa mple.com"));
        assert_eq!(clipboard_text_value(Some("text")), Some("text"));
        assert_eq!(clipboard_text_value(None), None);
    }

    #[core::prelude::v1::test]
    fn parses_terminal_create_options() {
        let options = parse_terminal_create_options(&json!({ "cwd": "/repo", "cols": 80, "rows": 24 }));
        assert_eq!(options.cwd.as_deref(), Some("/repo"));
        assert_eq!(options.cols, Some(80.0));
        assert_eq!(options.rows, Some(24.0));
        let rejected = parse_terminal_create_options(&json!({ "cwd": "", "cols": "80", "rows": null }));
        assert_eq!(rejected, TerminalCreateOptions::default());
        assert_eq!(parse_terminal_create_options(&json!([1, 2])), TerminalCreateOptions::default());
    }

    #[core::prelude::v1::test]
    fn parses_terminal_ids_and_payloads() {
        assert_eq!(
            parse_terminal_inspect_ids(&json!(["a", "b", "a"])),
            Ok(vec!["a".to_string(), "b".to_string()])
        );
        assert!(parse_terminal_inspect_ids(&json!("a")).is_err());
        assert!(parse_terminal_inspect_ids(&json!(["a", 1])).is_err());
        assert!(parse_terminal_inspect_ids(&json!([""])).is_err());
        assert!(parse_terminal_inspect_ids(&json!([ "x".repeat(129) ])).is_err());
        let too_many: Vec<String> = (0..513).map(|i| format!("t{i}")).collect();
        assert!(parse_terminal_inspect_ids(&json!(too_many)).is_err());

        assert_eq!(parse_terminal_input(&json!({ "id": "t1", "data": "ls\n" })), Some(("t1".into(), "ls\n".into())));
        assert_eq!(parse_terminal_input(&json!({ "id": "", "data": "x" })), None);
        assert_eq!(parse_terminal_input(&json!({ "id": "t1" })), None);
        assert_eq!(parse_terminal_resize(&json!({ "id": "t1", "cols": 80, "rows": 24 })), Some(("t1".into(), 80.0, 24.0)));
        assert_eq!(parse_terminal_resize(&json!({ "id": "t1", "cols": "80", "rows": 24 })), None);
        assert_eq!(parse_terminal_close(&json!({ "id": "t1" })), Some("t1".to_string()));
        assert_eq!(parse_terminal_close(&json!({ "id": "" })), None);
    }
}
