//! Port of `apps/desktop/src/main/ipc/bridge/releaseBridge.ts` (278 lines).
//!
//! The TS bridge forwards renderer calls to `ipcRenderer` and validates every
//! reply before handing it to the caller. Rust keeps the payload validators and
//! the bridge methods over an injectable [`ReleaseIpcHost`].
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/bridge/releaseBridge.ts";
pub const TS_LINES: usize = 278;

pub const TS_FUNCTIONS: &[&str] = &[
    "asCanaryStableImportResult",
    "asCanaryInfo",
    "asUpdateStatus",
    "asUpdateCheckResult",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("UpdateStatus", "type"),
    ("UpdateCheckResult", "type"),
    ("CanaryInfo", "type"),
    ("CanaryStableImportResult", "type"),
    ("ReleaseBridge", "type"),
    ("releaseBridge", "value"),
];

pub const UPDATE_STATES: &[&str] = &["idle", "available", "downloading", "downloaded", "error"];

pub const UPDATE_CHECK_OUTCOMES: &[&str] = &["available", "latest", "unsupported", "error"];

pub const CANARY_STABLE_IMPORT_STATUSES: &[&str] = &[
    "relaunching",
    "unavailable",
    "no-stable-data",
    "stable-running",
    "error",
    "cancelled",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatusState {
    #[default]
    Idle,
    Available,
    Downloading,
    Downloaded,
    Error,
}

impl UpdateStatusState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Available => "available",
            Self::Downloading => "downloading",
            Self::Downloaded => "downloaded",
            Self::Error => "error",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "idle" => Some(Self::Idle),
            "available" => Some(Self::Available),
            "downloading" => Some(Self::Downloading),
            "downloaded" => Some(Self::Downloaded),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateReleaseNotes {
    pub zh: Option<String>,
    pub en: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateStatus {
    pub state: UpdateStatusState,
    pub version: Option<String>,
    pub percent: Option<f64>,
    pub message: Option<String>,
    pub release_date: Option<String>,
    pub release_notes: Option<UpdateReleaseNotes>,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            state: UpdateStatusState::Idle,
            version: None,
            percent: None,
            message: None,
            release_date: None,
            release_notes: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateCheckResult {
    Available { version: Option<String> },
    Latest,
    Unsupported,
    Error { message: String },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CanaryInfo {
    pub enabled: bool,
    pub is_canary_build: bool,
    pub is_real_canary_build: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanaryStableImportStatus {
    Relaunching,
    Unavailable,
    NoStableData,
    StableRunning,
    Error,
    Cancelled,
}

impl CanaryStableImportStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Relaunching => "relaunching",
            Self::Unavailable => "unavailable",
            Self::NoStableData => "no-stable-data",
            Self::StableRunning => "stable-running",
            Self::Error => "error",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "relaunching" => Some(Self::Relaunching),
            "unavailable" => Some(Self::Unavailable),
            "no-stable-data" => Some(Self::NoStableData),
            "stable-running" => Some(Self::StableRunning),
            "error" => Some(Self::Error),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanaryStableImportResult {
    pub status: CanaryStableImportStatus,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemoteControlRestoreState {
    pub restore_enabled: bool,
    pub previous_enabled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemoteControlRestorePatch {
    pub restore_enabled: Option<bool>,
    pub previous_enabled: Option<bool>,
}

/// `asCanaryStableImportResult`.
pub fn as_canary_stable_import_result(value: &Value) -> Option<CanaryStableImportResult> {
    let candidate = value.as_object()?;
    let status = CanaryStableImportStatus::parse(candidate.get("status")?.as_str()?)?;
    Some(CanaryStableImportResult {
        status,
        error: candidate.get("error").and_then(Value::as_str).map(str::to_string),
    })
}

/// `asCanaryInfo`: `enabled`/`isCanaryBuild` are required booleans,
/// `isRealCanaryBuild` counts only when exactly `true`.
pub fn as_canary_info(value: &Value) -> Option<CanaryInfo> {
    let candidate = value.as_object()?;
    let enabled = candidate.get("enabled")?.as_bool()?;
    let is_canary_build = candidate.get("isCanaryBuild")?.as_bool()?;
    Some(CanaryInfo {
        enabled,
        is_canary_build,
        is_real_canary_build: candidate.get("isRealCanaryBuild").and_then(Value::as_bool) == Some(true),
    })
}

/// `asUpdateStatus`: a known `state` is required; every other field is kept
/// only when it has the declared type.
pub fn as_update_status(value: &Value) -> Option<UpdateStatus> {
    let candidate = value.as_object()?;
    let state = UpdateStatusState::parse(candidate.get("state")?.as_str()?)?;
    let mut status = UpdateStatus { state, ..UpdateStatus::default() };
    if let Some(version) = candidate.get("version").and_then(Value::as_str) {
        status.version = Some(version.to_string());
    }
    if let Some(percent) = candidate.get("percent").and_then(Value::as_f64) {
        status.percent = Some(percent);
    }
    if let Some(message) = candidate.get("message").and_then(Value::as_str) {
        status.message = Some(message.to_string());
    }
    if let Some(release_date) = candidate.get("releaseDate").and_then(Value::as_str) {
        status.release_date = Some(release_date.to_string());
    }
    if let Some(Value::Object(notes)) = candidate.get("releaseNotes") {
        let mut release_notes = UpdateReleaseNotes::default();
        if let Some(zh) = notes.get("zh").and_then(Value::as_str) {
            release_notes.zh = Some(zh.to_string());
        }
        if let Some(en) = notes.get("en").and_then(Value::as_str) {
            release_notes.en = Some(en.to_string());
        }
        status.release_notes = Some(release_notes);
    }
    Some(status)
}

/// `asUpdateCheckResult`: an `available` outcome keeps a string version, an
/// `error` outcome defaults its message to `unknown error`.
pub fn as_update_check_result(value: &Value) -> Option<UpdateCheckResult> {
    let candidate = value.as_object()?;
    let outcome = candidate.get("outcome")?.as_str()?;
    if !UPDATE_CHECK_OUTCOMES.contains(&outcome) {
        return None;
    }
    match outcome {
        "available" => Some(UpdateCheckResult::Available {
            version: candidate.get("version").and_then(Value::as_str).map(str::to_string),
        }),
        "error" => Some(UpdateCheckResult::Error {
            message: candidate
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown error")
                .to_string(),
        }),
        "latest" => Some(UpdateCheckResult::Latest),
        _ => Some(UpdateCheckResult::Unsupported),
    }
}

/// `getRemoteControlRestoreState` coercion: only exact booleans count.
pub fn as_remote_control_restore_state(value: &Value) -> RemoteControlRestoreState {
    let state = value.as_object();
    RemoteControlRestoreState {
        restore_enabled: state.and_then(|state| state.get("restoreEnabled")).and_then(Value::as_bool) == Some(true),
        previous_enabled: state.and_then(|state| state.get("previousEnabled")).and_then(Value::as_bool) == Some(true),
    }
}

/// `setRemoteControlRestoreState` patch filter: only boolean fields survive.
pub fn parse_remote_control_restore_patch(patch: &Value) -> RemoteControlRestorePatch {
    let record = patch.as_object();
    RemoteControlRestorePatch {
        restore_enabled: record.and_then(|record| record.get("restoreEnabled")).and_then(Value::as_bool),
        previous_enabled: record.and_then(|record| record.get("previousEnabled")).and_then(Value::as_bool),
    }
}

/// Serializes a filtered patch back to the wire object sent over IPC.
pub fn remote_control_restore_patch_value(patch: &RemoteControlRestorePatch) -> Value {
    let mut value = serde_json::Map::new();
    if let Some(restore_enabled) = patch.restore_enabled {
        value.insert("restoreEnabled".to_string(), Value::Bool(restore_enabled));
    }
    if let Some(previous_enabled) = patch.previous_enabled {
        value.insert("previousEnabled".to_string(), Value::Bool(previous_enabled));
    }
    Value::Object(value)
}

fn invalid_save_payload() -> RuntimeEnvironmentSaveResult {
    RuntimeEnvironmentSaveResult::Invalid {
        code: RuntimeEnvironmentValidationCode::InvalidShape,
        message: "invalid save payload".to_string(),
        field: None,
    }
}

pub type ReleaseListenerId = u64;

/// The `ipcRenderer` surface the TS bridge calls: `invoke`, `on` and
/// `removeListener`.
pub trait ReleaseIpcHost {
    fn invoke(&mut self, channel: &str, args: Vec<Value>) -> Result<Value, String>;
    fn add_listener(&mut self, channel: &str, id: ReleaseListenerId, listener: ReleaseListener);
    fn remove_listener(&mut self, channel: &str, id: ReleaseListenerId) -> bool;
}

#[derive(Default)]
pub struct DesktopReleaseIpcHost {
    pub listeners: std::collections::HashMap<String, Vec<(ReleaseListenerId, ReleaseListener)>>,
}

impl ReleaseIpcHost for DesktopReleaseIpcHost {
    fn invoke(&mut self, channel: &str, _args: Vec<Value>) -> Result<Value, String> {
        Err(format!("release bridge channel not bound: {channel}"))
    }
    fn add_listener(&mut self, channel: &str, id: ReleaseListenerId, listener: ReleaseListener) {
        self.listeners.entry(channel.to_string()).or_default().push((id, listener));
    }
    fn remove_listener(&mut self, channel: &str, id: ReleaseListenerId) -> bool {
        let Some(list) = self.listeners.get_mut(channel) else { return false; };
        let before = list.len();
        list.retain(|(existing, _)| *existing != id);
        list.len() != before
    }
}

/// One registered event listener. Dispatching validates the payload exactly
/// like the TS listener bodies do before notifying.
pub enum ReleaseListener {
    UpdateStatus(Box<dyn Fn(UpdateStatus)>),
    RemoteControlRestoreFinished(Box<dyn Fn()>),
    PrPreviewProgress(Box<dyn Fn(PrPreviewProgress)>),
    PrPreviewState(Box<dyn Fn(PrPreviewState)>),
}

impl ReleaseListener {
    pub fn dispatch(&self, payload: &Value) {
        match self {
            Self::UpdateStatus(callback) => {
                if let Some(status) = as_update_status(payload) {
                    callback(status);
                }
            }
            Self::RemoteControlRestoreFinished(callback) => callback(),
            Self::PrPreviewProgress(callback) => {
                if let Some(progress) = as_pr_preview_progress(payload) {
                    callback(progress);
                }
            }
            Self::PrPreviewState(callback) => {
                if let Some(state) = as_pr_preview_state(payload) {
                    callback(state);
                }
            }
        }
    }
}

/// Handle returned by the `on*` subscriptions; the TS version is the
/// unsubscribe closure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseSubscription {
    pub channel: String,
    pub id: ReleaseListenerId,
}

/// `releaseBridge`: every method of the TS object over an injectable host.
pub struct ReleaseBridge<H> {
    host: H,
    next_listener_id: ReleaseListenerId,
}

impl<H: ReleaseIpcHost> ReleaseBridge<H> {
    pub fn new(host: H) -> Self {
        Self { host, next_listener_id: 1 }
    }

    fn subscribe(&mut self, channel: &str, listener: ReleaseListener) -> ReleaseSubscription {
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        self.host.add_listener(channel, id, listener);
        ReleaseSubscription { channel: channel.to_string(), id }
    }

    pub fn unsubscribe(&mut self, subscription: &ReleaseSubscription) -> bool {
        self.host.remove_listener(&subscription.channel, subscription.id)
    }

    pub fn get_update_status(&mut self) -> Result<UpdateStatus, String> {
        let status = as_update_status(&self.host.invoke(UPDATEGETSTATUS, Vec::new())?);
        Ok(status.unwrap_or_default())
    }

    pub fn check_for_updates(&mut self) -> Result<UpdateCheckResult, String> {
        let result = as_update_check_result(&self.host.invoke(UPDATECHECK, Vec::new())?);
        Ok(result.unwrap_or(UpdateCheckResult::Error {
            message: "invalid update-check response".to_string(),
        }))
    }

    pub fn on_update_status(&mut self, callback: impl Fn(UpdateStatus) + 'static) -> ReleaseSubscription {
        self.subscribe(UPDATESTATUS, ReleaseListener::UpdateStatus(Box::new(callback)))
    }

    pub fn download_update(&mut self) -> Result<Value, String> {
        self.host.invoke(UPDATEDOWNLOAD, Vec::new())
    }

    pub fn install_update(&mut self) -> Result<Value, String> {
        self.host.invoke(UPDATEINSTALL, Vec::new())
    }

    pub fn get_update_auto_download(&mut self) -> Result<bool, String> {
        let enabled = self.host.invoke(UPDATEGETAUTODOWNLOAD, Vec::new())?;
        Ok(enabled.as_bool() == Some(true))
    }

    pub fn set_update_auto_download(&mut self, enabled: &Value) -> Result<(), String> {
        let Some(enabled) = enabled.as_bool() else {
            return Ok(());
        };
        self.host.invoke(UPDATESETAUTODOWNLOAD, vec![Value::Bool(enabled)]).map(|_| ())
    }

    pub fn get_remote_control_restore_state(&mut self) -> Result<RemoteControlRestoreState, String> {
        let state = self.host.invoke(REMOTECONTROLRESTORESTATEGET, Vec::new())?;
        Ok(as_remote_control_restore_state(&state))
    }

    pub fn set_remote_control_restore_state(&mut self, patch: &Value) -> Result<(), String> {
        let patch = parse_remote_control_restore_patch(patch);
        self.host
            .invoke(REMOTECONTROLRESTORESTATESET, vec![remote_control_restore_patch_value(&patch)])
            .map(|_| ())
    }

    pub fn on_remote_control_restore_finished(&mut self, callback: impl Fn() + 'static) -> ReleaseSubscription {
        self.subscribe(
            REMOTECONTROLRESTOREFINISHED,
            ReleaseListener::RemoteControlRestoreFinished(Box::new(callback)),
        )
    }

    pub fn get_canary_info(&mut self) -> Result<CanaryInfo, String> {
        let info = as_canary_info(&self.host.invoke(CANARYGETINFO, Vec::new())?);
        Ok(info.unwrap_or_default())
    }

    pub fn canary_import_stable_settings(&mut self) -> Result<CanaryStableImportResult, String> {
        let result = as_canary_stable_import_result(&self.host.invoke(CANARYIMPORTSTABLESETTINGS, Vec::new())?);
        Ok(result.unwrap_or(CanaryStableImportResult {
            status: CanaryStableImportStatus::Error,
            error: Some("invalid canary-import-stable-settings response".to_string()),
        }))
    }

    pub fn get_pr_preview_state(&mut self) -> Result<PrPreviewState, String> {
        let state = as_pr_preview_state(&self.host.invoke(PRPREVIEWGETSTATE, Vec::new())?);
        Ok(state.unwrap_or(PrPreviewState {
            available: false,
            host_version: String::new(),
            active: None,
            last_rollback: None,
            update: None,
        }))
    }

    pub fn check_pr_preview_update(&mut self) -> Result<PrPreviewState, String> {
        let state = as_pr_preview_state(&self.host.invoke(PRPREVIEWCHECKUPDATE, Vec::new())?);
        Ok(state.unwrap_or(PrPreviewState {
            available: false,
            host_version: String::new(),
            active: None,
            last_rollback: None,
            update: None,
        }))
    }

    pub fn start_pr_preview(&mut self, input: &Value) -> Result<PrPreviewStartResult, String> {
        let Some(input) = input.as_str() else {
            return Ok(PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::InvalidPr,
                message: "invalid pull request input".to_string(),
                detail: None,
            });
        };
        let result = as_pr_preview_start_result(
            &self.host.invoke(PRPREVIEWSTART, vec![Value::String(input.to_string())])?,
        );
        Ok(result.unwrap_or(PrPreviewStartResult::Error {
            code: PrPreviewStartFailureCode::NetworkError,
            message: "invalid pr-preview-start response".to_string(),
            detail: None,
        }))
    }

    pub fn cancel_pr_preview_download(&mut self) -> Result<(), String> {
        self.host.invoke(PRPREVIEWCANCEL, Vec::new()).map(|_| ())
    }

    pub fn exit_pr_preview(&mut self) -> Result<PrPreviewExitResult, String> {
        let result = as_pr_preview_exit_result(&self.host.invoke(PRPREVIEWEXIT, Vec::new())?);
        Ok(result.unwrap_or(PrPreviewExitResult {
            status: PrPreviewExitStatus::Error,
            error: Some("invalid pr-preview-exit response".to_string()),
        }))
    }

    pub fn dismiss_pr_preview_rollback(&mut self) -> Result<(), String> {
        self.host.invoke(PRPREVIEWDISMISSROLLBACK, Vec::new()).map(|_| ())
    }

    pub fn on_pr_preview_progress(&mut self, callback: impl Fn(PrPreviewProgress) + 'static) -> ReleaseSubscription {
        self.subscribe(PRPREVIEWPROGRESS, ReleaseListener::PrPreviewProgress(Box::new(callback)))
    }

    pub fn on_pr_preview_state(&mut self, callback: impl Fn(PrPreviewState) + 'static) -> ReleaseSubscription {
        self.subscribe(PRPREVIEWSTATE, ReleaseListener::PrPreviewState(Box::new(callback)))
    }

    pub fn get_runtime_environment_state(&mut self) -> Result<RuntimeEnvironmentState, String> {
        let state = as_runtime_environment_state(&self.host.invoke(RUNTIMEENVIRONMENTGETSTATE, Vec::new())?);
        Ok(state.unwrap_or(RuntimeEnvironmentState {
            available: false,
            enabled: false,
            overrides: Default::default(),
            applied_enabled: false,
            applied_overrides: Default::default(),
            load_error: None,
            raw_json: None,
        }))
    }

    pub fn save_runtime_environment(&mut self, input: &Value) -> Result<RuntimeEnvironmentSaveResult, String> {
        let valid = input.as_object().is_some_and(|record| {
            record.get("enabled").and_then(Value::as_bool).is_some()
                && record.get("rawJson").and_then(Value::as_str).is_some()
        });
        if !valid {
            return Ok(invalid_save_payload());
        }
        let result = as_runtime_environment_save_result(
            &self.host.invoke(RUNTIMEENVIRONMENTSAVE, vec![input.clone()])?,
        );
        Ok(result.unwrap_or(RuntimeEnvironmentSaveResult::Error {
            error: "invalid runtime-environment-save response".to_string(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::rc::Rc;

    #[derive(Default)]
    struct FakeHost {
        invocations: Vec<(String, Vec<Value>)>,
        replies: BTreeMap<String, Value>,
        failure: Option<String>,
        listeners: Vec<(String, ReleaseListenerId, ReleaseListener)>,
    }

    impl FakeHost {
        fn reply(&mut self, channel: &str, value: Value) -> &mut Self {
            self.replies.insert(channel.to_string(), value);
            self
        }

        fn emit(&self, channel: &str, payload: &Value) {
            for (listener_channel, _, listener) in &self.listeners {
                if listener_channel == channel {
                    listener.dispatch(payload);
                }
            }
        }
    }

    impl ReleaseIpcHost for FakeHost {
        fn invoke(&mut self, channel: &str, args: Vec<Value>) -> Result<Value, String> {
            self.invocations.push((channel.to_string(), args));
            if let Some(failure) = &self.failure {
                return Err(failure.clone());
            }
            Ok(self.replies.get(channel).cloned().unwrap_or(Value::Null))
        }

        fn add_listener(&mut self, channel: &str, id: ReleaseListenerId, listener: ReleaseListener) {
            self.listeners.push((channel.to_string(), id, listener));
        }

        fn remove_listener(&mut self, channel: &str, id: ReleaseListenerId) -> bool {
            let before = self.listeners.len();
            self.listeners.retain(|(_, listener_id, _)| *listener_id != id);
            self.listeners.len() != before
        }
    }

    #[core::prelude::v1::test]
    fn parses_update_status_payloads() {
        let full = as_update_status(&json!({
            "state": "downloading", "version": "1.2.3", "percent": 42.5, "message": "m",
            "releaseDate": "2026-01-01", "releaseNotes": { "zh": "中文", "en": "notes", "fr": 1 }
        }))
        .unwrap();
        assert_eq!(full.state, UpdateStatusState::Downloading);
        assert_eq!(full.version.as_deref(), Some("1.2.3"));
        assert_eq!(full.percent, Some(42.5));
        assert_eq!(full.message.as_deref(), Some("m"));
        assert_eq!(full.release_date.as_deref(), Some("2026-01-01"));
        assert_eq!(
            full.release_notes,
            Some(UpdateReleaseNotes { zh: Some("中文".to_string()), en: Some("notes".to_string()) })
        );

        assert_eq!(as_update_status(&json!({ "state": "idle" })), Some(UpdateStatus::default()));
        assert_eq!(as_update_status(&json!({ "state": "bogus" })), None);
        assert_eq!(as_update_status(&json!({ "state": 1 })), None);
        assert_eq!(as_update_status(&json!({})), None);
        assert_eq!(as_update_status(&json!("idle")), None);

        let dropped = as_update_status(&json!({
            "state": "error", "version": 3, "percent": "1", "releaseNotes": []
        }))
        .unwrap();
        assert_eq!(dropped.version, None);
        assert_eq!(dropped.percent, None);
        assert_eq!(dropped.release_notes, None);

        let empty_notes = as_update_status(&json!({ "state": "available", "releaseNotes": {} })).unwrap();
        assert_eq!(empty_notes.release_notes, Some(UpdateReleaseNotes::default()));
        assert!(UPDATE_STATES.iter().all(|state| UpdateStatusState::parse(state).is_some()));
        assert_eq!(UpdateStatusState::parse("nope"), None);
    }

    #[core::prelude::v1::test]
    fn parses_update_check_results() {
        assert_eq!(
            as_update_check_result(&json!({ "outcome": "available", "version": "2.0.0" })),
            Some(UpdateCheckResult::Available { version: Some("2.0.0".to_string()) })
        );
        assert_eq!(
            as_update_check_result(&json!({ "outcome": "available", "version": 2 })),
            Some(UpdateCheckResult::Available { version: None })
        );
        assert_eq!(as_update_check_result(&json!({ "outcome": "latest" })), Some(UpdateCheckResult::Latest));
        assert_eq!(
            as_update_check_result(&json!({ "outcome": "unsupported" })),
            Some(UpdateCheckResult::Unsupported)
        );
        assert_eq!(
            as_update_check_result(&json!({ "outcome": "error" })),
            Some(UpdateCheckResult::Error { message: "unknown error".to_string() })
        );
        assert_eq!(
            as_update_check_result(&json!({ "outcome": "error", "message": "boom" })),
            Some(UpdateCheckResult::Error { message: "boom".to_string() })
        );
        assert_eq!(as_update_check_result(&json!({ "outcome": "other" })), None);
        assert_eq!(as_update_check_result(&json!(null)), None);
    }

    #[core::prelude::v1::test]
    fn parses_canary_payloads() {
        assert_eq!(
            as_canary_info(&json!({ "enabled": true, "isCanaryBuild": true, "isRealCanaryBuild": true })),
            Some(CanaryInfo { enabled: true, is_canary_build: true, is_real_canary_build: true })
        );
        assert_eq!(
            as_canary_info(&json!({ "enabled": true, "isCanaryBuild": false, "isRealCanaryBuild": "yes" })),
            Some(CanaryInfo { enabled: true, is_canary_build: false, is_real_canary_build: false })
        );
        assert_eq!(as_canary_info(&json!({ "enabled": true })), None);
        assert_eq!(as_canary_info(&json!({ "enabled": "true", "isCanaryBuild": true })), None);
        assert_eq!(as_canary_info(&json!([])), None);

        assert_eq!(
            as_canary_stable_import_result(&json!({ "status": "no-stable-data" })),
            Some(CanaryStableImportResult { status: CanaryStableImportStatus::NoStableData, error: None })
        );
        assert_eq!(
            as_canary_stable_import_result(&json!({ "status": "error", "error": "x" })),
            Some(CanaryStableImportResult { status: CanaryStableImportStatus::Error, error: Some("x".to_string()) })
        );
        assert_eq!(
            as_canary_stable_import_result(&json!({ "status": "error", "error": 3 })),
            Some(CanaryStableImportResult { status: CanaryStableImportStatus::Error, error: None })
        );
        assert_eq!(as_canary_stable_import_result(&json!({ "status": "bogus" })), None);
        assert_eq!(as_canary_stable_import_result(&json!(null)), None);
        assert!(CANARY_STABLE_IMPORT_STATUSES
            .iter()
            .all(|status| CanaryStableImportStatus::parse(status).is_some()));
    }

    #[core::prelude::v1::test]
    fn coerces_restore_state_and_filters_patches() {
        assert_eq!(
            as_remote_control_restore_state(&json!({ "restoreEnabled": true, "previousEnabled": false })),
            RemoteControlRestoreState { restore_enabled: true, previous_enabled: false }
        );
        assert_eq!(
            as_remote_control_restore_state(&json!({ "restoreEnabled": "true", "previousEnabled": 1 })),
            RemoteControlRestoreState::default()
        );
        assert_eq!(as_remote_control_restore_state(&json!(null)), RemoteControlRestoreState::default());

        assert_eq!(
            remote_control_restore_patch_value(&parse_remote_control_restore_patch(
                &json!({ "restoreEnabled": true, "previousEnabled": "x", "extra": 1 })
            )),
            json!({ "restoreEnabled": true })
        );
        assert_eq!(
            remote_control_restore_patch_value(&parse_remote_control_restore_patch(
                &json!({ "previousEnabled": false })
            )),
            json!({ "previousEnabled": false })
        );
        assert_eq!(
            remote_control_restore_patch_value(&parse_remote_control_restore_patch(&json!(null))),
            json!({})
        );
    }

    #[core::prelude::v1::test]
    fn invokes_channels_and_applies_reply_fallbacks() {
        let mut bridge = ReleaseBridge::new(FakeHost::default());
        assert_eq!(bridge.get_update_status().unwrap(), UpdateStatus::default());
        assert_eq!(
            bridge.check_for_updates().unwrap(),
            UpdateCheckResult::Error { message: "invalid update-check response".to_string() }
        );
        assert_eq!(bridge.get_canary_info().unwrap(), CanaryInfo::default());
        assert_eq!(
            bridge.canary_import_stable_settings().unwrap(),
            CanaryStableImportResult {
                status: CanaryStableImportStatus::Error,
                error: Some("invalid canary-import-stable-settings response".to_string()),
            }
        );
        assert_eq!(
            bridge.get_pr_preview_state().unwrap(),
            PrPreviewState {
                available: false,
                host_version: String::new(),
                active: None,
                last_rollback: None,
                update: None,
            }
        );
        assert_eq!(
            bridge.check_pr_preview_update().unwrap(),
            PrPreviewState {
                available: false,
                host_version: String::new(),
                active: None,
                last_rollback: None,
                update: None,
            }
        );
        assert_eq!(
            bridge.exit_pr_preview().unwrap(),
            PrPreviewExitResult {
                status: PrPreviewExitStatus::Error,
                error: Some("invalid pr-preview-exit response".to_string()),
            }
        );
        assert_eq!(
            bridge.get_runtime_environment_state().unwrap(),
            RuntimeEnvironmentState {
                available: false,
                enabled: false,
                overrides: Default::default(),
                applied_enabled: false,
                applied_overrides: Default::default(),
                load_error: None,
                raw_json: None,
            }
        );
        assert_eq!(
            bridge.save_runtime_environment(&json!({ "enabled": true, "rawJson": "{}" })).unwrap(),
            RuntimeEnvironmentSaveResult::Error { error: "invalid runtime-environment-save response".to_string() }
        );
        let channels: Vec<&str> = bridge.host.invocations.iter().map(|(channel, _)| channel.as_str()).collect();
        assert_eq!(
            channels,
            vec![
                UPDATEGETSTATUS,
                UPDATECHECK,
                CANARYGETINFO,
                CANARYIMPORTSTABLESETTINGS,
                PRPREVIEWGETSTATE,
                PRPREVIEWCHECKUPDATE,
                PRPREVIEWEXIT,
                RUNTIMEENVIRONMENTGETSTATE,
                RUNTIMEENVIRONMENTSAVE,
            ]
        );

        bridge.host.failure = Some("boom".to_string());
        assert_eq!(bridge.get_update_status(), Err("boom".to_string()));
    }

    #[core::prelude::v1::test]
    fn forwards_valid_replies() {
        let mut host = FakeHost::default();
        host.reply(UPDATECHECK, json!({ "outcome": "available", "version": "9" }))
            .reply(UPDATEGETAUTODOWNLOAD, json!(true))
            .reply(UPDATEDOWNLOAD, json!("done"))
            .reply(UPDATEGETSTATUS, json!({ "state": "available", "releaseNotes": { "en": "notes" } }))
            .reply(PRPREVIEWSTART, json!({ "status": "cancelled" }))
            .reply(RUNTIMEENVIRONMENTSAVE, json!({ "status": "unavailable" }));
        let mut bridge = ReleaseBridge::new(host);

        assert_eq!(
            bridge.check_for_updates().unwrap(),
            UpdateCheckResult::Available { version: Some("9".to_string()) }
        );
        assert!(bridge.get_update_auto_download().unwrap());
        assert_eq!(bridge.download_update().unwrap(), json!("done"));
        let status = bridge.get_update_status().unwrap();
        assert_eq!(status.state, UpdateStatusState::Available);
        assert_eq!(status.release_notes, Some(UpdateReleaseNotes { zh: None, en: Some("notes".to_string()) }));
        assert_eq!(bridge.start_pr_preview(&json!("12")).unwrap(), PrPreviewStartResult::Cancelled);
        assert_eq!(bridge.host.invocations.last().unwrap().1, vec![json!("12")]);
        assert_eq!(
            bridge.save_runtime_environment(&json!({ "enabled": false, "rawJson": "x" })).unwrap(),
            RuntimeEnvironmentSaveResult::Unavailable
        );

        let mut host = FakeHost::default();
        host.reply(UPDATEGETAUTODOWNLOAD, json!("true"));
        let mut bridge = ReleaseBridge::new(host);
        assert!(!bridge.get_update_auto_download().unwrap());
    }

    #[core::prelude::v1::test]
    fn guards_inputs_before_invoking() {
        let mut bridge = ReleaseBridge::new(FakeHost::default());
        assert_eq!(
            bridge.start_pr_preview(&json!(42)).unwrap(),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::InvalidPr,
                message: "invalid pull request input".to_string(),
                detail: None,
            }
        );
        assert!(bridge.host.invocations.is_empty());

        bridge.set_update_auto_download(&json!("yes")).unwrap();
        assert!(bridge.host.invocations.is_empty());
        bridge.set_update_auto_download(&json!(true)).unwrap();
        assert_eq!(bridge.host.invocations[0].0, UPDATESETAUTODOWNLOAD);
        assert_eq!(bridge.host.invocations[0].1, vec![json!(true)]);

        bridge.host.invocations.clear();
        assert_eq!(
            bridge.save_runtime_environment(&json!({ "enabled": "yes", "rawJson": "{}" })).unwrap(),
            RuntimeEnvironmentSaveResult::Invalid {
                code: RuntimeEnvironmentValidationCode::InvalidShape,
                message: "invalid save payload".to_string(),
                field: None,
            }
        );
        assert_eq!(
            bridge.save_runtime_environment(&json!({ "enabled": true })).unwrap(),
            RuntimeEnvironmentSaveResult::Invalid {
                code: RuntimeEnvironmentValidationCode::InvalidShape,
                message: "invalid save payload".to_string(),
                field: None,
            }
        );
        assert!(bridge.host.invocations.is_empty());

        bridge.set_remote_control_restore_state(&json!({ "restoreEnabled": true, "previousEnabled": "x" })).unwrap();
        assert_eq!(
            bridge.host.invocations[0].1,
            vec![json!({ "restoreEnabled": true })]
        );
    }

    #[core::prelude::v1::test]
    fn subscribers_validate_payloads_and_unsubscribe() {
        let mut bridge = ReleaseBridge::new(FakeHost::default());

        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = seen.clone();
        let subscription = bridge.on_update_status(move |status| sink.borrow_mut().push(status.state));
        assert_eq!(bridge.host.listeners.len(), 1);
        bridge.host.emit(UPDATESTATUS, &json!({ "state": "bogus" }));
        assert!(seen.borrow().is_empty());
        bridge.host.emit(UPDATESTATUS, &json!({ "state": "available" }));
        assert_eq!(*seen.borrow(), vec![UpdateStatusState::Available]);
        assert!(bridge.unsubscribe(&subscription));
        assert!(!bridge.unsubscribe(&subscription));

        let finished = Rc::new(Cell::new(0));
        let counter = finished.clone();
        let subscription = bridge.on_remote_control_restore_finished(move || counter.set(counter.get() + 1));
        bridge.host.emit(REMOTECONTROLRESTOREFINISHED, &json!(null));
        assert_eq!(finished.get(), 1);
        bridge.unsubscribe(&subscription);

        let progress = Rc::new(RefCell::new(Vec::new()));
        let sink = progress.clone();
        let subscription = bridge.on_pr_preview_progress(move |item| sink.borrow_mut().push(item.pr));
        bridge.host.emit(PRPREVIEWPROGRESS, &json!({ "pr": 7, "phase": "ready" }));
        bridge.host.emit(PRPREVIEWPROGRESS, &json!({ "pr": 0, "phase": "ready" }));
        assert_eq!(*progress.borrow(), vec![7]);
        bridge.unsubscribe(&subscription);
    }
}
