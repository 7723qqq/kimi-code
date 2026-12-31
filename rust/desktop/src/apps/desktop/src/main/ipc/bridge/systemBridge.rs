//! Port of `apps/desktop/src/main/ipc/bridge/systemBridge.ts`.
//!
//! The TS bridge forwards IPC calls between the renderer and the preload
//! bridge. Rust keeps the pure payload validators it applies to bridge replies.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::apps::desktop::src::shared::prevent_sleep::{is_sleep_prevention_mode, PreventSleepState, SleepPreventionMode};
use crate::apps::desktop::src::shared::terminal_activity::{
    is_terminal_activity_list, normalize_terminal_ssh_target, NativeTerminalSshTarget,
};

pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/bridge/systemBridge.ts";
pub const TS_LINES: usize = 322;

pub const TS_FUNCTIONS: &[&str] = &["asPreventSleepState", "asProviderModelsFetchResult", "asScreenshotCaptureResult"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DialogOptions", "type"),
    ("OpenInApp", "type"),
    ("OpenInResult", "type"),
    ("NativeTerminalInfo", "type"),
    ("ScreenshotCaptureResult", "type"),
];

/// `asPreventSleepState`: unknown shapes fall back to sleeping allowed.
pub fn as_prevent_sleep_state(value: &Value) -> PreventSleepState {
    let Some(candidate) = value.as_object() else {
        return PreventSleepState {
            system: SleepPreventionMode::AllowSleep,
            lid: false,
            lid_supported: false,
            lid_needs_repair: None,
        };
    };
    let system = match candidate.get("system").and_then(Value::as_str) {
        Some(system) if is_sleep_prevention_mode(&Value::String(system.to_string())) => {
            SleepPreventionMode::from_str(system).unwrap_or(SleepPreventionMode::AllowSleep)
        }
        _ => SleepPreventionMode::AllowSleep,
    };
    let lid = candidate.get("lid").and_then(Value::as_bool) == Some(true);
    let lid_supported = candidate.get("lidSupported").and_then(Value::as_bool) == Some(true);
    let lid_needs_repair = if candidate.get("lidNeedsRepair").and_then(Value::as_bool) == Some(true) {
        Some(true)
    } else {
        None
    };
    PreventSleepState { system, lid, lid_supported, lid_needs_repair }
}

/// `ProviderModelsFetchResult`: either a successful integer status + string
/// body, or a timeout/network failure; anything else is null.
#[derive(Clone, Debug, PartialEq)]
pub enum ProviderModelsFetchResult {
    Ok { status: i64, body: String },
    Failed { kind: String },
}

pub fn as_provider_models_fetch_result(value: &Value) -> Option<ProviderModelsFetchResult> {
    let candidate = value.as_object()?;
    match candidate.get("ok") {
        Some(Value::Bool(true)) => {
            let status = candidate.get("status")?.as_f64()?;
            if status.fract() != 0.0 {
                return None;
            }
            let body = candidate.get("body")?.as_str()?;
            Some(ProviderModelsFetchResult::Ok { status: status as i64, body: body.to_string() })
        }
        Some(Value::Bool(false)) => match candidate.get("kind").and_then(Value::as_str) {
            Some(kind @ ("timeout" | "network")) => Some(ProviderModelsFetchResult::Failed { kind: kind.to_string() }),
            _ => None,
        },
        _ => None,
    }
}

/// `ScreenshotCaptureResult`.
#[derive(Clone, Debug, PartialEq)]
pub enum ScreenshotCaptureResult {
    Ok { pngBytes: Vec<u8>, comment: String, captureId: String },
    Completed,
    Cancelled,
    Denied,
    Error { reason: String, captureId: Option<String> },
}

/// `asScreenshotCaptureResult`: `ok` requires PNG bytes and a comment string;
/// an error reason defaults to `unknown`.
pub fn as_screenshot_capture_result(value: &Value) -> Option<ScreenshotCaptureResult> {
    let candidate = value.as_object()?;
    match candidate.get("status").and_then(Value::as_str) {
        Some("ok") => {
            let png = candidate.get("pngBytes")?;
            let pngBytes = match png {
                Value::Array(items) => items.iter().map(|item| item.as_u64().map(|n| n as u8)).collect::<Option<Vec<u8>>>()?,
                Value::String(text) => text.clone().into_bytes(),
                _ => return None,
            };
            let comment = candidate.get("comment")?.as_str()?;
            let captureId = candidate.get("captureId").and_then(Value::as_str).unwrap_or("").to_string();
            Some(ScreenshotCaptureResult::Ok { pngBytes, comment: comment.to_string(), captureId })
        }
        Some("completed") => Some(ScreenshotCaptureResult::Completed),
        Some("cancelled") => Some(ScreenshotCaptureResult::Cancelled),
        Some("denied") => Some(ScreenshotCaptureResult::Denied),
        Some("error") => Some(ScreenshotCaptureResult::Error {
            reason: candidate.get("reason").and_then(Value::as_str).unwrap_or("unknown").to_string(),
            captureId: candidate.get("captureId").and_then(Value::as_str).map(str::to_string),
        }),
        _ => None,
    }
}

/// `asNativeTerminalInfo`-style normalization of a create-options payload:
/// entries are only present when valid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeTerminalCreateOptions {
    pub cwd: Option<String>,
    pub cols: Option<f64>,
    pub rows: Option<f64>,
    pub ssh: Option<NativeTerminalSshTarget>,
}

pub fn as_native_terminal_create_options(value: &Value) -> NativeTerminalCreateOptions {
    let Some(record) = value.as_object() else {
        return NativeTerminalCreateOptions::default();
    };
    NativeTerminalCreateOptions {
        cwd: record.get("cwd").and_then(Value::as_str).filter(|cwd| !cwd.is_empty()).map(str::to_string),
        cols: record.get("cols").and_then(Value::as_f64).filter(|cols| cols.is_finite()),
        rows: record.get("rows").and_then(Value::as_f64).filter(|rows| rows.is_finite()),
        ssh: normalize_terminal_ssh_target(record.get("ssh")),
    }
}

/// `isTerminalActivityList` forwarding for a bridge reply.
pub fn as_terminal_activity_list(value: &Value) -> Option<Value> {
    if is_terminal_activity_list(value) { Some(value.clone()) } else { None }
}

fn as_native_terminal_info(value: &Value) -> Option<(String, String, String)> {
    let obj = value.as_object()?;
    let id = obj.get("id").and_then(Value::as_str)?;
    if id.is_empty() {
        return None;
    }
    let shell = obj.get("shell").and_then(Value::as_str)?;
    let cwd = obj.get("cwd").and_then(Value::as_str)?;
    Some((id.to_string(), shell.to_string(), cwd.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn coerces_prevent_sleep_states() {
        let fallback = as_prevent_sleep_state(&json!("nope"));
        assert_eq!(fallback.system, SleepPreventionMode::AllowSleep);
        assert!(!fallback.lid && !fallback.lid_supported);
        assert_eq!(fallback.lid_needs_repair, None);

        let parsed = as_prevent_sleep_state(&json!({
            "system": "prevent-display-sleep", "lid": true, "lidSupported": true, "lidNeedsRepair": true
        }));
        assert_eq!(parsed.system, SleepPreventionMode::PreventDisplaySleep);
        assert!(parsed.lid && parsed.lid_supported);
        assert_eq!(parsed.lid_needs_repair, Some(true));

        let bad_system = as_prevent_sleep_state(&json!({ "system": "bogus", "lid": "yes" }));
        assert_eq!(bad_system.system, SleepPreventionMode::AllowSleep);
        assert!(!bad_system.lid);
        assert_eq!(bad_system.lid_needs_repair, None);
    }

    #[core::prelude::v1::test]
    fn validates_provider_models_results() {
        assert_eq!(
            as_provider_models_fetch_result(&json!({ "ok": true, "status": 200, "body": "{}" })),
            Some(ProviderModelsFetchResult::Ok { status: 200, body: "{}".into() })
        );
        assert_eq!(as_provider_models_fetch_result(&json!({ "ok": true, "status": 200.5, "body": "{}" })), None);
        assert_eq!(as_provider_models_fetch_result(&json!({ "ok": true, "status": 200 })), None);
        assert_eq!(
            as_provider_models_fetch_result(&json!({ "ok": false, "kind": "timeout" })),
            Some(ProviderModelsFetchResult::Failed { kind: "timeout".into() })
        );
        assert_eq!(as_provider_models_fetch_result(&json!({ "ok": false, "kind": "other" })), None);
        assert_eq!(as_provider_models_fetch_result(&json!("x")), None);
        assert_eq!(as_provider_models_fetch_result(&json!({})), None);
    }

    #[core::prelude::v1::test]
    fn validates_screenshot_capture_results() {
        assert_eq!(
            as_screenshot_capture_result(&json!({ "status": "ok", "pngBytes": [1, 2, 3], "comment": "c", "captureId": "id" })),
            Some(ScreenshotCaptureResult::Ok { pngBytes: vec![1, 2, 3], comment: "c".into(), captureId: "id".into() })
        );
        assert_eq!(
            as_screenshot_capture_result(&json!({ "status": "ok", "pngBytes": "ab", "comment": "c" })),
            Some(ScreenshotCaptureResult::Ok { pngBytes: b"ab".to_vec(), comment: "c".into(), captureId: String::new() })
        );
        assert_eq!(as_screenshot_capture_result(&json!({ "status": "ok", "comment": "c" })), None);
        assert_eq!(as_screenshot_capture_result(&json!({ "status": "ok", "pngBytes": [1], "comment": 3 })), None);
        assert_eq!(as_screenshot_capture_result(&json!({ "status": "ok", "pngBytes": ["x"], "comment": "c" })), None);
        assert_eq!(as_screenshot_capture_result(&json!({ "status": "ok", "pngBytes": [1] })), None);
        assert_eq!(as_screenshot_capture_result(&json!({ "status": "completed" })), Some(ScreenshotCaptureResult::Completed));
        assert_eq!(as_screenshot_capture_result(&json!({ "status": "cancelled" })), Some(ScreenshotCaptureResult::Cancelled));
        assert_eq!(as_screenshot_capture_result(&json!({ "status": "denied" })), Some(ScreenshotCaptureResult::Denied));
        assert_eq!(
            as_screenshot_capture_result(&json!({ "status": "error" })),
            Some(ScreenshotCaptureResult::Error { reason: "unknown".into(), captureId: None })
        );
        assert_eq!(
            as_screenshot_capture_result(&json!({ "status": "error", "reason": "boom", "captureId": "c1" })),
            Some(ScreenshotCaptureResult::Error { reason: "boom".into(), captureId: Some("c1".into()) })
        );
        assert_eq!(as_screenshot_capture_result(&json!({ "status": "weird" })), None);
        assert_eq!(as_screenshot_capture_result(&json!(null)), None);
    }

    #[core::prelude::v1::test]
    fn normalizes_terminal_create_options() {
        let options = as_native_terminal_create_options(&json!({ "cwd": "/repo", "cols": 80, "rows": 24.5, "extra": 1 }));
        assert_eq!(options.cwd.as_deref(), Some("/repo"));
        assert_eq!(options.cols, Some(80.0));
        assert_eq!(options.rows, Some(24.5));
        assert_eq!(options.ssh, None);
        let rejected = as_native_terminal_create_options(&json!({ "cwd": "", "cols": "80", "rows": null }));
        assert_eq!(rejected, NativeTerminalCreateOptions::default());
        assert_eq!(as_native_terminal_create_options(&json!([1])), NativeTerminalCreateOptions::default());
    }
}
