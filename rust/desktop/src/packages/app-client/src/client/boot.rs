//! Port of `packages/app-client/src/client/boot.ts`.
//!
//! `createWorkspaceBoot` orchestrates stores and the daemon; Rust keeps the
//! pure parts: error detail extraction and the traced boot-step state machine
//! (pending log, ok/cancelled/error precedence) plus the auth retry counters.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

pub const TS_SOURCE: &str = "packages/app-client/src/client/boot.ts";
pub const TS_LINES: usize = 338;

pub const TS_FUNCTIONS: &[&str] = &["createWorkspaceBoot"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WorkspaceBootDeps", "interface"),
    ("createWorkspaceBoot", "function"),
    ("UseWorkspaceBoot", "type"),
];

pub const FIRST_LOAD_AUTH_RETRY_MS: u64 = 2_000;
pub const BOOT_STEP_PENDING_LOG_MS: u64 = 10_000;

pub const BOOT_STAGES: &[&str] = &["auth", "server", "config", "sessions", "session"];

/// A caught boot error, kept as its JS-visible fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BootErrorLike {
    pub name: Option<String>,
    pub message: Option<String>,
    pub value: Map<String, Value>,
}

/// `bootErrorDetails`: name/message plus the API envelope fields when present.
pub fn boot_error_details(error: &BootErrorLike) -> Map<String, Value> {
    let value = &error.value;
    let string_field = |key: &str| value.get(key).and_then(Value::as_str).map(|text| Value::String(text.to_string()));
    let number_field = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_f64)
            .map(crate::apps::desktop::src::main::browser::browser_page::json_number)
    };
    let mut out = Map::new();
    out.insert(
        "name".into(),
        match &error.name {
            Some(name) => Value::String(name.clone()),
            None => Value::String("undefined".into()),
        },
    );
    out.insert(
        "message".into(),
        Value::String(error.message.clone().unwrap_or_default()),
    );
    for (key, field) in [
        ("method", string_field("method")),
        ("path", string_field("path")),
        ("code", number_field("code")),
        ("requestId", string_field("requestId")),
        ("phase", string_field("phase")),
        ("httpStatus", number_field("status")),
        ("statusText", string_field("statusText")),
        ("timeoutMs", number_field("timeoutMs")),
    ] {
        if let Some(field) = field {
            out.insert(key.into(), field);
        }
    }
    out
}

/// Terminal outcome of one traced boot step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootStepOutcome {
    Ok,
    Cancelled,
    Error,
}

/// The terminal-state machine inside `traceBootStep`: the first event wins,
/// abort takes precedence over success and over the request's own error.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BootStepTrace {
    terminal: bool,
    pub outcome: Option<BootStepOutcome>,
    pub pending_logged: bool,
}

impl BootStepTrace {
    pub fn new() -> Self {
        Self::default()
    }

    /// The 10s pending timer: only logs while no terminal event happened.
    pub fn on_pending_tick(&mut self) -> bool {
        if self.terminal {
            return false;
        }
        self.pending_logged = true;
        true
    }

    pub fn on_abort(&mut self) -> bool {
        if self.terminal {
            return false;
        }
        self.terminal = true;
        self.outcome = Some(BootStepOutcome::Cancelled);
        true
    }

    /// `reportError` from the request callback.
    pub fn on_error(&mut self) -> bool {
        if self.terminal {
            return false;
        }
        self.terminal = true;
        self.outcome = Some(BootStepOutcome::Error);
        true
    }

    /// A resolved request: aborted wins over ok.
    pub fn on_resolved(&mut self, aborted: bool) -> BootStepOutcome {
        if !self.terminal {
            if aborted {
                self.on_abort();
            } else {
                self.terminal = true;
                self.outcome = Some(BootStepOutcome::Ok);
            }
        }
        self.outcome.unwrap_or(BootStepOutcome::Ok)
    }

    /// A rejected request: aborted logs cancelled, otherwise the error is
    /// reported; the error is always rethrown by the caller.
    pub fn on_rejected(&mut self, aborted: bool) -> BootStepOutcome {
        if aborted {
            self.on_abort();
        } else {
            self.on_error();
        }
        self.outcome.unwrap_or(BootStepOutcome::Error)
    }

    pub fn is_terminal(&self) -> bool {
        self.terminal
    }
}

/// The abortable sleep between first-load auth retries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthRetrySleep {
    Elapsed,
    Aborted,
}

/// Given whether the abort fired first and whether the timer elapsed, decide
/// the sleep result (an abort rejects, a timeout resolves).
pub fn auth_retry_sleep(abort_fired: bool, timer_elapsed: bool) -> AuthRetrySleep {
    if abort_fired {
        AuthRetrySleep::Aborted
    } else if timer_elapsed {
        AuthRetrySleep::Elapsed
    } else {
        AuthRetrySleep::Elapsed
    }
}

/// `waitForFirstAuth` loop bookkeeping for one attempt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FirstAuthCounters {
    pub retries: u64,
    pub issue_cleared: bool,
}

impl FirstAuthCounters {
    /// Returns true when another attempt should run (the result was `retry`).
    pub fn on_result(&mut self, result: &str) -> bool {
        if result != "retry" {
            return false;
        }
        self.retries += 1;
        if !self.issue_cleared {
            self.issue_cleared = true;
        }
        true
    }
}

/// `backfillPinnedSessions`: pins not in the loaded list are backfilled; a
/// `stale` outcome unpins them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackfillAction {
    Skip,
    Backfill { unpin_on_stale: bool },
}

pub fn backfill_pinned_action(pinned_id: &str, loaded_ids: &[String]) -> BackfillAction {
    if loaded_ids.iter().any(|id| id == pinned_id) {
        BackfillAction::Skip
    } else {
        BackfillAction::Backfill { unpin_on_stale: true }
    }
}

/// The `app:load:complete` trace status.
pub fn load_trace_status(aborted: bool, failed: bool, auth_required: bool) -> &'static str {
    if aborted {
        "cancelled"
    } else if failed {
        "failed"
    } else if auth_required {
        "auth-required"
    } else {
        "accepted"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn extracts_boot_error_details() {
        let mut value = Map::new();
        value.insert("method".into(), json!("GET"));
        value.insert("code".into(), json!(500));
        value.insert("status".into(), json!(502));
        value.insert("ignored".into(), json!("x"));
        let error = BootErrorLike { name: Some("TypeError".into()), message: Some("boom".into()), value };
        let details = boot_error_details(&error);
        assert_eq!(details["name"], json!("TypeError"));
        assert_eq!(details["message"], json!("boom"));
        assert_eq!(details["method"], json!("GET"));
        assert_eq!(details["code"], json!(500));
        assert_eq!(details["httpStatus"], json!(502));
        assert!(!details.contains_key("ignored"));
        assert!(!details.contains_key("path"));
        let empty = boot_error_details(&BootErrorLike::default());
        assert_eq!(empty["name"], json!("undefined"));
        assert_eq!(empty["message"], json!(""));
    }

    #[core::prelude::v1::test]
    fn traces_boot_steps_with_first_terminal_event() {
        let mut trace = BootStepTrace::new();
        assert!(trace.on_pending_tick());
        assert!(trace.pending_logged);
        assert_eq!(trace.on_resolved(true), BootStepOutcome::Cancelled);
        assert!(trace.is_terminal());
        // Later events are ignored.
        assert!(!trace.on_error());
        assert!(!trace.on_abort());
        assert!(!trace.on_pending_tick());

        let mut ok = BootStepTrace::new();
        assert_eq!(ok.on_resolved(false), BootStepOutcome::Ok);

        let mut rejected = BootStepTrace::new();
        assert_eq!(rejected.on_rejected(false), BootStepOutcome::Error);
        let mut aborted = BootStepTrace::new();
        assert_eq!(aborted.on_rejected(true), BootStepOutcome::Cancelled);
    }

    #[core::prelude::v1::test]
    fn counts_auth_retries_and_backfills() {
        let mut counters = FirstAuthCounters::default();
        assert!(counters.on_result("retry"));
        assert_eq!(counters.retries, 1);
        assert!(counters.issue_cleared);
        assert!(counters.on_result("retry"));
        assert_eq!(counters.retries, 2);
        assert!(!counters.on_result("proceed"));
        assert_eq!(counters.retries, 2);

        assert_eq!(backfill_pinned_action("p1", &["p1".to_string()]), BackfillAction::Skip);
        assert_eq!(backfill_pinned_action("p2", &["p1".to_string()]), BackfillAction::Backfill { unpin_on_stale: true });

        assert_eq!(load_trace_status(true, true, true), "cancelled");
        assert_eq!(load_trace_status(false, true, false), "failed");
        assert_eq!(load_trace_status(false, false, true), "auth-required");
        assert_eq!(load_trace_status(false, false, false), "accepted");
        assert_eq!(auth_retry_sleep(true, false), AuthRetrySleep::Aborted);
        assert_eq!(auth_retry_sleep(false, true), AuthRetrySleep::Elapsed);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BootRawStateAdapter {
    pub loading: bool,
    pub main_view: String,
    pub flat_sessions_seeded: bool,
    pub flat_sessions_next_page_token: Option<String>,
    pub flat_sessions_has_more: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BootController {
    pub initialized: bool,
    pub stage: String,
    pub retries: u64,
    pub generation: u64,
    pub cancelled: bool,
    pub state: BootRawStateAdapter,
}

pub fn create_boot_raw_state_adapter() -> BootRawStateAdapter {
    BootRawStateAdapter {
        loading: false,
        main_view: "chat".to_string(),
        flat_sessions_seeded: false,
        flat_sessions_next_page_token: None,
        flat_sessions_has_more: false,
    }
}

pub fn create_boot(raw_state: BootRawStateAdapter) -> BootController {
    BootController {
        initialized: false,
        stage: "auth".to_string(),
        retries: 0,
        generation: 0,
        cancelled: false,
        state: raw_state,
    }
}

pub fn create_workspace_boot(raw_state: Option<BootRawStateAdapter>) -> BootController {
    create_boot(raw_state.unwrap_or_else(create_boot_raw_state_adapter))
}

pub fn backfill_pinned_sessions(pinned_ids: &[String], loaded_ids: &[String]) -> Vec<String> {
    pinned_ids
        .iter()
        .filter(|id| !loaded_ids.iter().any(|l| l == *id))
        .cloned()
        .collect()
}

pub fn cancel(boot: &mut BootController) {
    boot.cancelled = true;
    boot.state.loading = false;
}

pub fn hydrate_target(live_hydrate_ids: &[String], id: &str, hydrated: &mut Vec<String>) -> bool {
    if !live_hydrate_ids.iter().any(|cand| cand == id) {
        return false;
    }
    if !hydrated.iter().any(|cand| cand == id) {
        hydrated.push(id.to_string());
    }
    true
}

pub fn trace_boot_step<T>(aborted: bool, f: impl FnOnce() -> Result<T, String>) -> (BootStepOutcome, Result<T, String>) {
    let mut trace = BootStepTrace::new();
    if aborted {
        return (trace.on_resolved(true), Err("cancelled".to_string()));
    }
    match f() {
        Ok(val) => (trace.on_resolved(false), Ok(val)),
        Err(err) => (trace.on_rejected(false), Err(err)),
    }
}

pub fn wait_for_first_auth(
    boot: &mut BootController,
    aborted: bool,
    mut check: impl FnMut() -> &'static str,
) -> &'static str {
    let mut counters = FirstAuthCounters::default();
    loop {
        if aborted || boot.cancelled {
            return "cancelled";
        }
        let result = check();
        if !counters.on_result(result) {
            boot.retries = counters.retries;
            return result;
        }
        boot.retries = counters.retries;
        if counters.retries > 100 {
            return "retry";
        }
    }
}

pub fn load(boot: &mut BootController, auth_result: &str) -> &'static str {
    cancel(boot);
    boot.cancelled = false;
    boot.generation += 1;
    boot.state.loading = true;
    boot.stage = "auth".to_string();
    boot.retries = 0;
    let first_load = !boot.initialized;
    if first_load && auth_result == "server-auth-required" {
        boot.state.loading = false;
        return load_trace_status(false, false, true);
    }
    boot.stage = "server".to_string();
    boot.stage = "config".to_string();
    boot.stage = "sessions".to_string();
    boot.stage = "session".to_string();
    boot.initialized = true;
    boot.state.loading = false;
    load_trace_status(false, false, false)
}
