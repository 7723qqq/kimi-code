//! Port of `apps/desktop/src/main/ipc/handlers/releaseIpc.ts`.
//!
//! `registerReleaseIpc` only wires `ipcMain.handle` calls to the updater,
//! canary, PR-preview and runtime-environment services. Rust keeps the pure
//! input rules each handler enforces before calling its service.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::apps::desktop::src::shared::runtime_environment::{
    as_runtime_environment_overrides, RuntimeEnvironmentOverrides,
};

pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/handlers/releaseIpc.ts";
pub const TS_LINES: usize = 202;

pub const TS_FUNCTIONS: &[&str] = &["registerReleaseIpc"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("registerReleaseIpc", "function")];

#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeEnvironmentSavePayload {
    pub enabled: bool,
    pub raw_json: String,
}

/// `IPC.runtimeEnvironmentSave` payload gate: an object with a boolean
/// `enabled` and a string `rawJson`, otherwise an `invalid-shape` rejection.
pub fn parse_save_payload(payload: &Value) -> Result<RuntimeEnvironmentSavePayload, (&'static str, &'static str)> {
    let Some(record) = payload.as_object() else {
        return Err(("invalid-shape", "Expected save payload"));
    };
    let Some(enabled) = record.get("enabled").and_then(Value::as_bool) else {
        return Err(("invalid-shape", "Expected enabled boolean and rawJson string"));
    };
    let Some(raw_json) = record.get("rawJson").and_then(Value::as_str) else {
        return Err(("invalid-shape", "Expected enabled boolean and rawJson string"));
    };
    Ok(RuntimeEnvironmentSavePayload { enabled, raw_json: raw_json.to_string() })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteControlRestorePatch {
    pub restore_enabled: Option<bool>,
    pub previous_enabled: Option<bool>,
}

/// `IPC.remoteControlRestoreStateSet` patch gate: only boolean fields are applied.
pub fn parse_restore_patch(patch: &Value) -> RemoteControlRestorePatch {
    let Some(record) = patch.as_object() else {
        return RemoteControlRestorePatch::default();
    };
    RemoteControlRestorePatch {
        restore_enabled: record.get("restoreEnabled").and_then(Value::as_bool),
        previous_enabled: record.get("previousEnabled").and_then(Value::as_bool),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PrPreviewStartInput {
    Valid(String),
    Invalid,
}

/// `IPC.prPreviewStart` input gate: a string is forwarded, anything else is
/// rejected as `invalid-pr`.
pub fn parse_pr_preview_start(input: &Value) -> PrPreviewStartInput {
    match input.as_str() {
        Some(text) => PrPreviewStartInput::Valid(text.to_string()),
        None => PrPreviewStartInput::Invalid,
    }
}

/// `runtimeEnvironmentGetState` fallback for non-main-renderer senders.
pub fn unavailable_runtime_environment_state() -> Value {
    serde_json::json!({
        "available": false,
        "enabled": false,
        "overrides": {},
        "appliedEnabled": false,
        "appliedOverrides": {},
    })
}

/// `prPreviewGetState` fallback for non-main-renderer senders.
pub fn unavailable_pr_preview_state(host_version: &str) -> Value {
    serde_json::json!({
        "available": false,
        "hostVersion": host_version,
        "active": null,
        "lastRollback": null,
        "update": null,
    })
}

/// Whether saving needs a relaunch: enabled flag changed or resolved
/// overrides differ from what is applied.
pub fn runtime_environment_needs_relaunch(
    parsed_enabled: bool,
    next_resolved: &RuntimeEnvironmentOverrides,
    applied_enabled: bool,
    applied_overrides: &RuntimeEnvironmentOverrides,
) -> bool {
    parsed_enabled != applied_enabled || next_resolved != applied_overrides
}

/// Resolved overrides for a save: empty when disabled, otherwise the parsed map.
pub fn resolve_save_overrides(enabled: bool, overrides: &RuntimeEnvironmentOverrides) -> RuntimeEnvironmentOverrides {
    if enabled {
        overrides.clone()
    } else {
        RuntimeEnvironmentOverrides::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn validates_save_payloads() {
        assert_eq!(
            parse_save_payload(&json!({ "enabled": true, "rawJson": "{}" })),
            Ok(RuntimeEnvironmentSavePayload { enabled: true, raw_json: "{}".to_string() })
        );
        assert_eq!(parse_save_payload(&json!(null)), Err(("invalid-shape", "Expected save payload")));
        assert_eq!(
            parse_save_payload(&json!({ "enabled": "yes", "rawJson": "{}" })),
            Err(("invalid-shape", "Expected enabled boolean and rawJson string"))
        );
        assert_eq!(
            parse_save_payload(&json!({ "enabled": true })),
            Err(("invalid-shape", "Expected enabled boolean and rawJson string"))
        );
    }

    #[core::prelude::v1::test]
    fn parses_restore_patches_and_preview_inputs() {
        assert_eq!(
            parse_restore_patch(&json!({ "restoreEnabled": true, "previousEnabled": "x" })),
            RemoteControlRestorePatch { restore_enabled: Some(true), previous_enabled: None }
        );
        assert_eq!(parse_restore_patch(&json!("nope")), RemoteControlRestorePatch::default());
        assert_eq!(parse_pr_preview_start(&json!("https://github.com/o/r/pull/1")), PrPreviewStartInput::Valid("https://github.com/o/r/pull/1".to_string()));
        assert_eq!(parse_pr_preview_start(&json!(42)), PrPreviewStartInput::Invalid);
    }

    #[core::prelude::v1::test]
    fn builds_fallbacks_and_relaunch_decisions() {
        assert_eq!(unavailable_runtime_environment_state()["available"], json!(false));
        assert_eq!(unavailable_pr_preview_state("1.2.3")["hostVersion"], json!("1.2.3"));
        let empty = RuntimeEnvironmentOverrides::new();
        let mut overrides = RuntimeEnvironmentOverrides::new();
        overrides.insert("KIMI_CODE_HOME".to_string(), "/h".to_string());
        assert!(!runtime_environment_needs_relaunch(true, &overrides, true, &overrides.clone()));
        assert!(runtime_environment_needs_relaunch(false, &empty, true, &overrides));
        assert!(runtime_environment_needs_relaunch(true, &overrides, true, &empty));
        assert_eq!(resolve_save_overrides(false, &overrides), empty);
        assert_eq!(resolve_save_overrides(true, &overrides), overrides);
    }
}
