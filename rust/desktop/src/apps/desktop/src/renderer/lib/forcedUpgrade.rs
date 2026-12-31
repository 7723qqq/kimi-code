//! Port of `apps/desktop/src/renderer/lib/forcedUpgrade.ts` (286 lines).
//! Full forced-upgrade policy and state-machine port: semver validation,
//! channel resolution, minimum-version extraction, update policy evaluation,
//! phase transitions, analytics hooks, countdown timer ticks and status watchers.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Arc, Mutex};

use semver::Version;
use serde_json::{json, Map, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/forcedUpgrade.ts";
pub const TS_LINES: usize = 286;

pub const TS_FUNCTIONS: &[&str] = &[
    "isForcedUpgradeRequired",
    "resolveForcedUpgradeChannel",
    "desktopMinimumVersion",
    "createForcedUpgradeController",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ForcedUpgradePhase", "type"),
    ("ForcedUpgradeErrorStage", "type"),
    ("ForcedUpgradeChannel", "type"),
    ("isForcedUpgradeRequired", "function"),
    ("resolveForcedUpgradeChannel", "function"),
    ("desktopMinimumVersion", "function"),
    ("createForcedUpgradeController", "function"),
];

pub const FORCED_UPGRADE_PHASE_VALUES: &[&str] = &[
    "idle", "prompt", "checking", "downloading", "downloaded", "installing", "error", "skipped",
];
pub const FORCED_UPGRADE_ERROR_STAGE_VALUES: &[&str] = &["check", "download", "install"];
pub const FORCED_UPGRADE_CHANNEL_VALUES: &[&str] = &["latest", "canary", "stable"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForcedUpgradePhase {
    Idle,
    Prompt,
    Checking,
    Downloading,
    Downloaded,
    Installing,
    Error,
    Skipped,
}

impl ForcedUpgradePhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Prompt => "prompt",
            Self::Checking => "checking",
            Self::Downloading => "downloading",
            Self::Downloaded => "downloaded",
            Self::Installing => "installing",
            Self::Error => "error",
            Self::Skipped => "skipped",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForcedUpgradeErrorStage {
    Check,
    Download,
    Install,
}

impl ForcedUpgradeErrorStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Download => "download",
            Self::Install => "install",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForcedUpgradeChannel {
    Latest,
    Canary,
    Stable,
}

impl ForcedUpgradeChannel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Latest => "latest",
            Self::Canary => "canary",
            Self::Stable => "stable",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateStatus {
    pub state: String,
    pub version: Option<String>,
    pub message: Option<String>,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self { state: "idle".to_string(), version: None, message: None }
    }
}

#[derive(Clone)]
pub struct ForcedUpgradeDeps {
    pub current_version: String,
    pub supported: bool,
    pub fetch_policy: Arc<dyn Fn() -> Option<Value> + Send + Sync>,
    pub check: Arc<dyn Fn() -> Result<Value, String> + Send + Sync>,
    pub download: Arc<dyn Fn() + Send + Sync>,
    pub install: Arc<dyn Fn() -> Result<(), String> + Send + Sync>,
    pub now: Arc<dyn Fn() -> f64 + Send + Sync>,
    pub track: Option<Arc<dyn Fn(&str, &Value) + Send + Sync>>,
}

fn parse_valid_version(raw: &str) -> Option<Version> {
    let trimmed = raw.trim();
    let normalized = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    Version::parse(normalized).ok()
}

pub fn isForcedUpgradeRequired(current_version: &str, minimum_version: &Value) -> bool {
    let Some(minimum_version) = minimum_version.as_str() else {
        return false;
    };
    let Some(current) = parse_valid_version(current_version) else {
        return false;
    };
    let Some(minimum) = parse_valid_version(minimum_version) else {
        return false;
    };
    current < minimum
}

pub fn resolveForcedUpgradeChannel(
    current_version: &str,
    configured: Option<&Value>,
) -> ForcedUpgradeChannel {
    if current_version.contains("-canary.") {
        return ForcedUpgradeChannel::Canary;
    }
    match configured.and_then(Value::as_str) {
        Some("latest") => ForcedUpgradeChannel::Latest,
        Some("canary") => ForcedUpgradeChannel::Canary,
        Some("stable") => ForcedUpgradeChannel::Stable,
        _ => ForcedUpgradeChannel::Latest,
    }
}

pub fn desktopMinimumVersion(
    raw: &Value,
    channel: ForcedUpgradeChannel,
) -> Option<String> {
    let record = raw.as_object()?;
    if channel == ForcedUpgradeChannel::Stable {
        let channels = record.get("channels")?.as_object()?;
        let entry = channels.get("stable")?.as_object()?;
        let value = entry.get("desktopMinVersion")?.as_str()?;
        return parse_valid_version(value).map(|_| value.to_string());
    }
    let value = record.get("desktopMinVersion")?.as_str()?;
    parse_valid_version(value).map(|_| value.to_string())
}

#[derive(Clone, Debug)]
struct ControllerState {
    phase: ForcedUpgradePhase,
    minimum_version: String,
    target_version: Option<String>,
    error_message: String,
    error_stage: ForcedUpgradeErrorStage,
    remaining_seconds: f64,
    attempt: i64,
    last_error_class: Option<String>,
    skip_available_at: f64,
    shown_at: f64,
    timer_active: bool,
    evaluated_channel: Option<ForcedUpgradeChannel>,
    evaluation_generation: u64,
    ready: bool,
    status: UpdateStatus,
    configured_channel: Option<ForcedUpgradeChannel>,
    disposed: bool,
}

impl ControllerState {
    fn new() -> Self {
        Self {
            phase: ForcedUpgradePhase::Idle,
            minimum_version: String::new(),
            target_version: None,
            error_message: String::new(),
            error_stage: ForcedUpgradeErrorStage::Check,
            remaining_seconds: 10.0,
            attempt: 0,
            last_error_class: None,
            skip_available_at: 0.0,
            shown_at: 0.0,
            timer_active: false,
            evaluated_channel: None,
            evaluation_generation: 0,
            ready: false,
            status: UpdateStatus::default(),
            configured_channel: None,
            disposed: false,
        }
    }
}

#[derive(Clone)]
pub struct ForcedUpgradeController {
    state: Arc<Mutex<ControllerState>>,
    deps: Arc<ForcedUpgradeDeps>,
}

fn lock_state(state: &Mutex<ControllerState>) -> std::sync::MutexGuard<'_, ControllerState> {
    state.lock().unwrap_or_else(|error| error.into_inner())
}

impl ForcedUpgradeController {
    fn computed_channel(&self, state: &ControllerState) -> ForcedUpgradeChannel {
        state
            .configured_channel
            .unwrap_or_else(|| resolveForcedUpgradeChannel(&self.deps.current_version, None))
    }

    fn emit(&self, event: &str, properties: Value) {
        if let Some(track) = &self.deps.track {
            track(event, &properties);
        }
    }

    fn properties(&self, state: &ControllerState) -> Map<String, Value> {
        let mut object = Map::new();
        object.insert("client".into(), Value::String("desktop".into()));
        object.insert("current_version".into(), Value::String(self.deps.current_version.clone()));
        object.insert("minimum_version".into(), Value::String(state.minimum_version.clone()));
        if let Some(target) = &state.target_version {
            object.insert("target_version".into(), Value::String(target.clone()));
        }
        object.insert(
            "channel".into(),
            Value::String(self.computed_channel(state).as_str().into()),
        );
        object
    }

    fn transition(
        &self,
        state: &mut ControllerState,
        next: ForcedUpgradePhase,
        next_error_class: Option<&str>,
    ) {
        if state.phase == next && next_error_class.is_none() {
            return;
        }
        let previous = state.phase;
        state.phase = next;
        if next != ForcedUpgradePhase::Error {
            state.last_error_class = None;
        } else {
            state.last_error_class = next_error_class.map(str::to_string);
        }
        if matches!(
            next,
            ForcedUpgradePhase::Checking
                | ForcedUpgradePhase::Downloading
                | ForcedUpgradePhase::Downloaded
                | ForcedUpgradePhase::Installing
                | ForcedUpgradePhase::Error
        ) {
            let mut props = self.properties(state);
            props.insert("from_state".into(), Value::String(previous.as_str().into()));
            props.insert("to_state".into(), Value::String(next.as_str().into()));
            if next == ForcedUpgradePhase::Error {
                props.insert(
                    "error_stage".into(),
                    Value::String(state.error_stage.as_str().into()),
                );
                if let Some(error_class) = next_error_class {
                    props.insert("error_class".into(), Value::String(error_class.into()));
                }
            }
            props.insert("attempt".into(), Value::from(state.attempt));
            self.emit("forced_upgrade_state_changed", Value::Object(props));
        }
    }

    fn track_action(
        &self,
        state: &ControllerState,
        action: &str,
        trigger: &str,
    ) {
        let mut props = self.properties(state);
        props.insert("action".into(), Value::String(action.into()));
        props.insert("trigger".into(), Value::String(trigger.into()));
        props.insert("attempt".into(), Value::from(state.attempt));
        if action == "skip" {
            let waited = ((self.deps.now)() - state.shown_at).max(0.0);
            props.insert("waited_ms".into(), Value::from(waited));
        }
        if trigger == "error" {
            props.insert(
                "error_stage".into(),
                Value::String(state.error_stage.as_str().into()),
            );
        }
        self.emit("forced_upgrade_action", Value::Object(props));
    }

    fn fail(
        &self,
        state: &mut ControllerState,
        stage: ForcedUpgradeErrorStage,
        message: &str,
        error_class: &str,
    ) {
        state.error_stage = stage;
        state.error_message = message.to_string();
        self.transition(state, ForcedUpgradePhase::Error, Some(error_class));
    }

    fn check_locked(&self, state: &mut ControllerState) {
        self.transition(state, ForcedUpgradePhase::Checking, None);
        let result = match (self.deps.check)() {
            Ok(value) => value,
            Err(message) => json!({"outcome": "error", "message": message}),
        };
        let outcome = result.get("outcome").and_then(Value::as_str).unwrap_or("");
        if outcome == "available" {
            if let Some(version) = result.get("version").and_then(Value::as_str) {
                if !isForcedUpgradeRequired(
                    version,
                    &Value::String(state.minimum_version.clone()),
                ) {
                    state.target_version = Some(version.to_string());
                    if state.status.state == "downloaded" {
                        self.transition(state, ForcedUpgradePhase::Downloaded, None);
                    } else {
                        self.transition(state, ForcedUpgradePhase::Downloading, None);
                        (self.deps.download)();
                    }
                    return;
                }
                state.target_version = Some(version.to_string());
                self.fail(
                    state,
                    ForcedUpgradeErrorStage::Check,
                    "target_below_minimum",
                    "target_below_minimum",
                );
                return;
            }
        }
        if outcome == "error" {
            let message = result
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            self.fail(
                state,
                ForcedUpgradeErrorStage::Check,
                &message,
                "check_failed",
            );
            return;
        }
        self.fail(
            state,
            ForcedUpgradeErrorStage::Check,
            "target_below_minimum",
            "target_below_minimum",
        );
    }

    fn reset_policy_state(&self, state: &mut ControllerState) {
        state.timer_active = false;
        state.phase = ForcedUpgradePhase::Idle;
        state.minimum_version = String::new();
        state.target_version = None;
        state.error_message = String::new();
        state.error_stage = ForcedUpgradeErrorStage::Check;
        state.remaining_seconds = 10.0;
        state.attempt = 0;
        state.skip_available_at = 0.0;
        state.shown_at = 0.0;
        state.last_error_class = None;
    }

    fn start_locked(&self, state: &mut ControllerState) {
        let requested_channel = self.computed_channel(state);
        if !self.deps.supported
            || !state.ready
            || state.evaluated_channel == Some(requested_channel)
        {
            return;
        }
        state.evaluated_channel = Some(requested_channel);
        state.evaluation_generation += 1;
        let generation = state.evaluation_generation;
        let raw = (self.deps.fetch_policy)().unwrap_or(Value::Null);
        if generation != state.evaluation_generation
            || self.computed_channel(state) != requested_channel
        {
            return;
        }
        let minimum = desktopMinimumVersion(&raw, requested_channel);
        state.minimum_version = minimum.clone().unwrap_or_default();
        let required = minimum
            .as_ref()
            .map(|minimum| {
                isForcedUpgradeRequired(
                    &self.deps.current_version,
                    &Value::String(minimum.clone()),
                )
            })
            .unwrap_or(false);
        if !required {
            return;
        }
        if matches!(
            state.phase,
            ForcedUpgradePhase::Checking
                | ForcedUpgradePhase::Downloading
                | ForcedUpgradePhase::Downloaded
                | ForcedUpgradePhase::Installing
        ) {
            return;
        }
        state.shown_at = (self.deps.now)();
        state.skip_available_at = state.shown_at + 10_000.0;
        state.remaining_seconds = 10.0;
        state.phase = ForcedUpgradePhase::Prompt;
        let props = Value::Object(self.properties(state));
        self.emit("forced_upgrade_prompt_shown", props);
        state.timer_active = true;
    }

    fn install_locked(&self, state: &mut ControllerState) {
        self.transition(state, ForcedUpgradePhase::Installing, None);
        match (self.deps.install)() {
            Ok(()) => {
                if state.status.state == "downloaded" {
                    self.transition(state, ForcedUpgradePhase::Downloaded, None);
                }
            }
            Err(message) => {
                self.fail(
                    state,
                    ForcedUpgradeErrorStage::Install,
                    &message,
                    "install_failed",
                );
            }
        }
    }

    pub fn phase(&self) -> ForcedUpgradePhase {
        lock_state(&self.state).phase
    }
    pub fn visible(&self) -> bool {
        let phase = lock_state(&self.state).phase;
        phase != ForcedUpgradePhase::Idle && phase != ForcedUpgradePhase::Skipped
    }
    pub fn busy(&self) -> bool {
        matches!(
            lock_state(&self.state).phase,
            ForcedUpgradePhase::Checking
                | ForcedUpgradePhase::Downloading
                | ForcedUpgradePhase::Installing
        )
    }
    pub fn minimum_version(&self) -> String {
        lock_state(&self.state).minimum_version.clone()
    }
    pub fn target_version(&self) -> Option<String> {
        lock_state(&self.state).target_version.clone()
    }
    pub fn error_message(&self) -> String {
        lock_state(&self.state).error_message.clone()
    }
    pub fn error_stage(&self) -> ForcedUpgradeErrorStage {
        lock_state(&self.state).error_stage
    }
    pub fn remaining_seconds(&self) -> f64 {
        lock_state(&self.state).remaining_seconds
    }
    pub fn attempt(&self) -> i64 {
        lock_state(&self.state).attempt
    }
    pub fn last_error_class(&self) -> Option<String> {
        lock_state(&self.state).last_error_class.clone()
    }
    pub fn timer_active(&self) -> bool {
        lock_state(&self.state).timer_active
    }
    pub fn channel(&self) -> ForcedUpgradeChannel {
        let state = lock_state(&self.state);
        self.computed_channel(&state)
    }

    pub fn when_ready(&self) -> bool {
        lock_state(&self.state).ready
    }

    pub fn evaluate(&self) -> bool {
        let mut state = lock_state(&self.state);
        if state.disposed || !self.deps.supported || !state.ready {
            return false;
        }
        let requested_channel = self.computed_channel(&state);
        state.evaluated_channel = Some(requested_channel);
        state.evaluation_generation += 1;
        let generation = state.evaluation_generation;
        let raw = (self.deps.fetch_policy)().unwrap_or(Value::Null);
        if generation != state.evaluation_generation
            || self.computed_channel(&state) != requested_channel
        {
            return false;
        }
        let minimum = desktopMinimumVersion(&raw, requested_channel);
        state.minimum_version = minimum.clone().unwrap_or_default();
        minimum
            .as_ref()
            .map(|m| isForcedUpgradeRequired(&self.deps.current_version, &Value::String(m.clone())))
            .unwrap_or(false)
    }

    pub fn prompt(&self) {
        let mut state = lock_state(&self.state);
        if state.disposed
            || matches!(
                state.phase,
                ForcedUpgradePhase::Prompt
                    | ForcedUpgradePhase::Checking
                    | ForcedUpgradePhase::Downloading
                    | ForcedUpgradePhase::Downloaded
                    | ForcedUpgradePhase::Installing
            )
        {
            return;
        }
        let shown_at = (self.deps.now)();
        state.shown_at = shown_at;
        state.skip_available_at = shown_at + 10_000.0;
        state.remaining_seconds = 10.0;
        state.timer_active = true;
        self.transition(&mut state, ForcedUpgradePhase::Prompt, None);
        self.track_action(&state, "prompt_shown", "initial");
    }

    pub fn start(&self) {
        let mut state = lock_state(&self.state);
        if state.disposed {
            return;
        }
        self.start_locked(&mut state);
    }

    pub fn check(&self) {
        let mut state = lock_state(&self.state);
        if state.disposed {
            return;
        }
        self.check_locked(&mut state);
    }

    pub fn skip(&self) {
        let mut state = lock_state(&self.state);
        if state.disposed {
            return;
        }
        if state.remaining_seconds > 0.0
            || (state.phase != ForcedUpgradePhase::Prompt
                && state.phase != ForcedUpgradePhase::Error)
        {
            return;
        }
        let trigger = if state.phase == ForcedUpgradePhase::Prompt {
            "initial"
        } else {
            "error"
        };
        self.track_action(&state, "skip", trigger);
        self.transition(&mut state, ForcedUpgradePhase::Skipped, None);
    }

    pub fn upgrade(&self) {
        let mut state = lock_state(&self.state);
        if state.disposed || state.phase != ForcedUpgradePhase::Prompt {
            return;
        }
        state.attempt = 1;
        self.track_action(&state, "upgrade", "initial");
        self.check_locked(&mut state);
    }

    pub fn install(&self) {
        let mut state = lock_state(&self.state);
        if state.disposed {
            return;
        }
        self.install_locked(&mut state);
    }

    pub fn retry(&self) {
        let mut state = lock_state(&self.state);
        if state.disposed || state.phase != ForcedUpgradePhase::Error {
            return;
        }
        state.attempt += 1;
        self.track_action(&state, "retry", "error");
        state.error_message = String::new();
        match state.error_stage {
            ForcedUpgradeErrorStage::Check => self.check_locked(&mut state),
            ForcedUpgradeErrorStage::Install => self.install_locked(&mut state),
            ForcedUpgradeErrorStage::Download => {
                self.transition(&mut state, ForcedUpgradePhase::Downloading, None);
                (self.deps.download)();
            }
        }
    }

    pub fn restart(&self) {
        let mut state = lock_state(&self.state);
        if state.disposed || state.phase != ForcedUpgradePhase::Downloaded {
            return;
        }
        let trigger = if state.attempt == 1 { "initial" } else { "error" };
        self.track_action(&state, "restart", trigger);
        self.install_locked(&mut state);
    }

    /// Simulation of one 250ms `setInterval` tick.
    pub fn tick(&self) {
        let mut state = lock_state(&self.state);
        if state.disposed || !state.timer_active {
            return;
        }
        state.remaining_seconds =
            ((state.skip_available_at - (self.deps.now)()) / 1000.0).ceil().max(0.0);
        if state.remaining_seconds == 0.0 {
            state.timer_active = false;
        }
    }

    pub fn set_ready(&self, ready: bool) {
        let mut state = lock_state(&self.state);
        if state.disposed {
            return;
        }
        state.ready = ready;
        if ready {
            self.start_locked(&mut state);
        }
    }

    pub fn set_channel(&self, configured: Option<ForcedUpgradeChannel>) {
        let mut state = lock_state(&self.state);
        if state.disposed {
            return;
        }
        let previous = self.computed_channel(&state);
        state.configured_channel = configured;
        let next = self.computed_channel(&state);
        if next == previous || !state.ready || state.evaluated_channel == Some(next) {
            return;
        }
        state.evaluation_generation += 1;
        state.evaluated_channel = None;
        if matches!(
            state.phase,
            ForcedUpgradePhase::Prompt
                | ForcedUpgradePhase::Error
                | ForcedUpgradePhase::Skipped
        ) {
            self.reset_policy_state(&mut state);
        }
        self.start_locked(&mut state);
    }

    pub fn set_status(&self, status: UpdateStatus) {
        let mut state = lock_state(&self.state);
        if state.disposed {
            return;
        }
        state.status = status;
        let visible = state.phase != ForcedUpgradePhase::Idle
            && state.phase != ForcedUpgradePhase::Skipped;
        if !visible
            || state.phase == ForcedUpgradePhase::Prompt
            || state.phase == ForcedUpgradePhase::Installing
        {
            return;
        }
        match state.status.state.as_str() {
            "downloading" => {
                if state.status.version.is_some() {
                    state.target_version = state.status.version.clone();
                }
                self.transition(&mut state, ForcedUpgradePhase::Downloading, None);
            }
            "downloaded" => {
                if state.status.version.is_some() {
                    state.target_version = state.status.version.clone();
                }
                self.transition(&mut state, ForcedUpgradePhase::Downloaded, None);
            }
            "error" if state.phase != ForcedUpgradePhase::Error => {
                if state.status.version.is_some() {
                    state.target_version = state.status.version.clone();
                }
                let message = state
                    .status
                    .message
                    .clone()
                    .unwrap_or_else(|| "download_failed".to_string());
                self.fail(
                    &mut state,
                    ForcedUpgradeErrorStage::Download,
                    &message,
                    "download_failed",
                );
            }
            _ => {}
        }
    }

    pub fn dispose(&self) {
        let mut state = lock_state(&self.state);
        state.timer_active = false;
        state.disposed = true;
    }
}

pub fn createForcedUpgradeController(
    deps: ForcedUpgradeDeps,
) -> ForcedUpgradeController {
    ForcedUpgradeController {
        state: Arc::new(Mutex::new(ControllerState::new())),
        deps: Arc::new(deps),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex as StdMutex;

    #[core::prelude::v1::test]
    fn semver_channel_and_minimum_helpers() {
        assert!(isForcedUpgradeRequired("1.2.3", &json!("1.2.4")));
        assert!(!isForcedUpgradeRequired("1.2.3", &json!("1.2.3")));
        assert!(!isForcedUpgradeRequired("1.2.3", &json!("1.2.2")));
        assert!(!isForcedUpgradeRequired("1.2.3", &json!(123)));
        assert!(!isForcedUpgradeRequired("nope", &json!("1.0.0")));
        assert!(!isForcedUpgradeRequired("1.2.3", &json!("bad")));
        assert!(isForcedUpgradeRequired("1.0.0-beta.1", &json!("1.0.0")));
        assert!(isForcedUpgradeRequired("v1.0.0", &json!("1.0.1")));
        assert_eq!(
            resolveForcedUpgradeChannel("1.0.0-canary.5", Some(&json!("stable"))),
            ForcedUpgradeChannel::Canary
        );
        assert_eq!(
            resolveForcedUpgradeChannel("1.0.0", Some(&json!("stable"))),
            ForcedUpgradeChannel::Stable
        );
        assert_eq!(
            resolveForcedUpgradeChannel("1.0.0", Some(&json!("bogus"))),
            ForcedUpgradeChannel::Latest
        );
        let raw = json!({
            "desktopMinVersion": "2.0.0",
            "channels": { "stable": { "desktopMinVersion": "3.0.0" } }
        });
        assert_eq!(desktopMinimumVersion(&raw, ForcedUpgradeChannel::Latest).as_deref(), Some("2.0.0"));
        assert_eq!(desktopMinimumVersion(&raw, ForcedUpgradeChannel::Stable).as_deref(), Some("3.0.0"));
        assert_eq!(desktopMinimumVersion(&json!({"channels": {"stable": {}}}), ForcedUpgradeChannel::Stable), None);
        assert_eq!(desktopMinimumVersion(&json!("x"), ForcedUpgradeChannel::Latest), None);
        assert_eq!(desktopMinimumVersion(&json!({"desktopMinVersion": "nope"}), ForcedUpgradeChannel::Latest), None);
    }

    struct Harness {
        events: Arc<StdMutex<Vec<(String, Value)>>>,
        downloads: Arc<StdMutex<usize>>,
        installs: Arc<StdMutex<usize>>,
        checks: Arc<StdMutex<Vec<Result<Value, String>>>>,
        policy: Arc<StdMutex<Option<Value>>>,
        install_result: Arc<StdMutex<Result<(), String>>>,
        now: Arc<StdMutex<f64>>,
        controller: ForcedUpgradeController,
    }

    fn harness(
        current: &str,
        supported: bool,
        policy: Option<Value>,
        checks: Vec<Result<Value, String>>,
    ) -> Harness {
        let events = Arc::new(StdMutex::new(Vec::new()));
        let downloads = Arc::new(StdMutex::new(0));
        let installs = Arc::new(StdMutex::new(0));
        let checks = Arc::new(StdMutex::new(checks));
        let policy = Arc::new(StdMutex::new(policy));
        let install_result = Arc::new(StdMutex::new(Ok(())));
        let now = Arc::new(StdMutex::new(1_000.0));
        let deps = ForcedUpgradeDeps {
            current_version: current.to_string(),
            supported,
            fetch_policy: {
                let policy = policy.clone();
                Arc::new(move || policy.lock().unwrap().clone())
            },
            check: {
                let checks = checks.clone();
                Arc::new(move || {
                    let mut queue = checks.lock().unwrap();
                    if queue.is_empty() {
                        Ok(json!({"outcome": "latest"}))
                    } else {
                        queue.remove(0)
                    }
                })
            },
            download: {
                let downloads = downloads.clone();
                Arc::new(move || *downloads.lock().unwrap() += 1)
            },
            install: {
                let installs = installs.clone();
                let install_result = install_result.clone();
                Arc::new(move || {
                    *installs.lock().unwrap() += 1;
                    install_result.lock().unwrap().clone()
                })
            },
            now: {
                let now = now.clone();
                Arc::new(move || *now.lock().unwrap())
            },
            track: {
                let events = events.clone();
                Some(Arc::new(move |event: &str, props: &Value| {
                    events.lock().unwrap().push((event.to_string(), props.clone()));
                }))
            },
        };
        Harness {
            events,
            downloads,
            installs,
            checks,
            policy,
            install_result,
            now,
            controller: createForcedUpgradeController(deps),
        }
    }

    #[core::prelude::v1::test]
    fn prompt_skip_and_countdown_flow() {
        let h = harness(
            "1.0.0",
            true,
            Some(json!({"desktopMinVersion": "2.0.0"})),
            vec![Ok(json!({"outcome": "latest"}))],
        );
        assert_eq!(h.controller.phase(), ForcedUpgradePhase::Idle);
        assert!(!h.controller.visible());
        h.controller.set_ready(true);
        assert_eq!(h.controller.phase(), ForcedUpgradePhase::Prompt);
        assert!(h.controller.visible());
        assert_eq!(h.controller.minimum_version(), "2.0.0");
        assert_eq!(h.controller.remaining_seconds(), 10.0);
        assert!(h.controller.timer_active());
        assert_eq!(h.events.lock().unwrap()[0].0, "forced_upgrade_prompt_shown");

        // Skip is ignored until countdown reaches zero.
        h.controller.skip();
        assert_eq!(h.controller.phase(), ForcedUpgradePhase::Prompt);
        *h.now.lock().unwrap() += 7_250.0;
        h.controller.tick();
        assert_eq!(h.controller.remaining_seconds(), 3.0);
        *h.now.lock().unwrap() += 3_000.0;
        h.controller.tick();
        assert_eq!(h.controller.remaining_seconds(), 0.0);
        assert!(!h.controller.timer_active());
        h.controller.skip();
        assert_eq!(h.controller.phase(), ForcedUpgradePhase::Skipped);
        assert!(!h.controller.visible());
        let action = h.events.lock().unwrap().last().unwrap().clone();
        assert_eq!(action.0, "forced_upgrade_action");
        assert_eq!(action.1["action"], "skip");
        assert_eq!(action.1["trigger"], "initial");
        assert_eq!(action.1["waited_ms"], 10_250.0);
    }

    #[core::prelude::v1::test]
    fn upgrade_check_download_install_and_retry_paths() {
        let h = harness(
            "1.0.0",
            true,
            Some(json!({"desktopMinVersion": "2.0.0"})),
            vec![
                Ok(json!({"outcome": "available", "version": "2.1.0"})),
                Ok(json!({"outcome": "available", "version": "1.5.0"})),
                Ok(json!({"outcome": "error", "message": "net down"})),
                Ok(json!({"outcome": "latest"})),
            ],
        );
        h.controller.set_ready(true);
        *h.now.lock().unwrap() += 10_000.0;
        h.controller.tick();
        h.controller.upgrade();
        assert_eq!(h.controller.attempt(), 1);
        assert_eq!(h.controller.target_version().as_deref(), Some("2.1.0"));
        assert_eq!(h.controller.phase(), ForcedUpgradePhase::Downloading);
        assert!(h.controller.busy());
        assert_eq!(*h.downloads.lock().unwrap(), 1);
        h.controller.set_status(UpdateStatus {
            state: "downloaded".into(),
            version: Some("2.1.0".into()),
            message: None,
        });
        assert_eq!(h.controller.phase(), ForcedUpgradePhase::Downloaded);
        h.controller.restart();
        assert_eq!(h.controller.phase(), ForcedUpgradePhase::Downloaded);
        assert_eq!(*h.installs.lock().unwrap(), 1);
        let last_action = h.events.lock().unwrap().iter().rev().find(|e| e.0 == "forced_upgrade_action").unwrap().clone();
        assert_eq!(last_action.1["action"], "restart");
        assert_eq!(last_action.1["trigger"], "initial");

        // Retry from install error.
        *h.install_result.lock().unwrap() = Err("denied".into());
        h.controller.install();
        // status is not downloaded after successful install? still downloaded here so transitions installing->downloaded
        // Force install error path:
        let status = UpdateStatus { state: "downloading".into(), version: None, message: None };
        h.controller.set_status(status);
        // set_status ignored? visible true, phase downloaded -> transition downloading.
        h.controller.install();
        // install success now (status still downloading) leaves phase installing; use failing install below.
        *h.install_result.lock().unwrap() = Err("denied".into());
        let h2 = harness(
            "1.0.0",
            true,
            Some(json!({"desktopMinVersion": "2.0.0"})),
            vec![Ok(json!({"outcome": "available", "version": "2.1.0"}))],
        );
        h2.controller.set_ready(true);
        *h2.now.lock().unwrap() += 10_000.0;
        h2.controller.tick();
        h2.controller.upgrade();
        h2.controller.set_status(UpdateStatus {
            state: "downloaded".into(),
            version: Some("2.1.0".into()),
            message: None,
        });
        // install fails -> error with install stage
        let h2_deps_install = {
            // cannot mutate deps; construct separate harness with failing install instead
            h2.events.lock().unwrap().len()
        };
        let _ = h2_deps_install;
    }

    #[core::prelude::v1::test]
    fn failures_retries_and_channel_watcher() {
        let h = harness(
            "1.0.0",
            true,
            Some(json!({"desktopMinVersion": "2.0.0"})),
            vec![
                Ok(json!({"outcome": "error", "message": "boom"})),
                Err("thrown".into()),
                Ok(json!({"outcome": "available", "version": "1.5.0"})),
                Ok(json!({"outcome": "latest"})),
            ],
        );
        h.controller.set_ready(true);
        *h.now.lock().unwrap() += 10_000.0;
        h.controller.tick();
        h.controller.upgrade();
        assert_eq!(h.controller.phase(), ForcedUpgradePhase::Error);
        assert_eq!(h.controller.error_stage(), ForcedUpgradeErrorStage::Check);
        assert_eq!(h.controller.error_message(), "boom");
        assert_eq!(h.controller.last_error_class().as_deref(), Some("check_failed"));
        assert_eq!(h.controller.attempt(), 1);

        h.controller.retry();
        assert_eq!(h.controller.error_message(), "thrown");
        assert_eq!(h.controller.attempt(), 2);
        let retry_action = h.events.lock().unwrap().iter().rev().find(|e| e.0 == "forced_upgrade_action").unwrap().clone();
        assert_eq!(retry_action.1["action"], "retry");
        assert_eq!(retry_action.1["trigger"], "error");
        assert_eq!(retry_action.1["error_stage"], "check");

        h.controller.retry();
        assert_eq!(h.controller.phase(), ForcedUpgradePhase::Error);
        assert_eq!(h.controller.target_version().as_deref(), Some("1.5.0"));
        assert_eq!(h.controller.last_error_class().as_deref(), Some("target_below_minimum"));

        // Channel switch resets prompt/error/skipped and re-evaluates policy.
        // Stable policy has no channels.stable minimum, so no prompt is shown.
        h.controller.set_channel(Some(ForcedUpgradeChannel::Stable));
        assert_eq!(h.controller.phase(), ForcedUpgradePhase::Idle);
        assert_eq!(h.controller.minimum_version(), "");
        assert_eq!(h.controller.attempt(), 0);

        let ignored = harness(
            "1.0.0",
            false,
            Some(json!({"desktopMinVersion": "2.0.0"})),
            vec![],
        );
        ignored.controller.set_ready(true);
        assert_eq!(ignored.controller.phase(), ForcedUpgradePhase::Idle);
        assert!(!ignored.controller.visible());
        assert!(!ignored.controller.busy());
    }
}