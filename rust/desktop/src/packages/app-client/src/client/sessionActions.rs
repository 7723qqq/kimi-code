//! Port of `packages/app-client/src/client/sessionActions.ts`.
//!
//! The TS creator runs daemon calls and UI side effects. Rust keeps the pure
//! decisions: the compact request routing, the reload merge and its result
//! classification, and the export guard.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/client/sessionActions.ts";
pub const TS_LINES: usize = 246;

pub const TS_FUNCTIONS: &[&str] = &["createSessionActions"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CompactRequestResult", "type"),
    ("SessionActionsDeps", "interface"),
    ("createSessionActions", "function"),
];

pub const COMPACT_REQUEST_RESULT_VALUES: &[&str] = &["sent", "queued", "duplicate", "compacting"];

pub const SESSION_BUSY_CODE: i64 = 40901;
pub const SESSION_EXPORT_TOO_LARGE_CODE: i64 = 41301;

/// Where a compact request goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompactRoute {
    /// No active session: nothing happens.
    NoSession,
    /// A compaction already runs.
    Compacting,
    /// The same compact is already queued.
    Duplicate,
    /// Queue it (and flush the queue when prompts are lined up).
    Queued { flush: bool },
    /// Start it now and hold a grace period on success.
    Sent,
}

/// `compact` routing given the active session, running state and prompt backlog
/// (`busy` / `lined-up` / `clear`) plus whether a compact is queued.
pub fn compact_route(has_active_session: bool, compaction_running: bool, backlog: &str, has_queued_compact: bool) -> CompactRoute {
    if !has_active_session {
        return CompactRoute::NoSession;
    }
    if compaction_running {
        return CompactRoute::Compacting;
    }
    if backlog != "clear" {
        if has_queued_compact {
            return CompactRoute::Duplicate;
        }
        return CompactRoute::Queued { flush: backlog == "lined-up" };
    }
    CompactRoute::Sent
}

/// `compact` rejection: an occupied session is silent, other errors report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompactRejection {
    Silent,
    Report,
}

pub fn compact_rejection(is_occupied: bool) -> CompactRejection {
    if is_occupied {
        CompactRejection::Silent
    } else {
        CompactRejection::Report
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionRow {
    pub archived: bool,
    pub pullRequest: Value,
    pub usage: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceholderUsage {
    Placeholder,
    Real,
}

/// `isPlaceholderSessionUsage` result for a usage object.
pub fn usage_is_placeholder(usage: &Value) -> bool {
    if usage.is_null() {
        return true;
    }
    let zero = |key: &str| usage.get(key).and_then(Value::as_f64).unwrap_or(0.0) == 0.0;
    zero("inputTokens") && zero("outputTokens") && zero("contextTokens")
}

/// `reloadSession` merge: keep the old pull request when the reload has none,
/// and the old usage when the reload reports a placeholder but the old one is real.
pub fn merge_reloaded_session(existing: Option<&SessionRow>, reloaded: &SessionRow) -> SessionRow {
    let mut merged = reloaded.clone();
    if let Some(existing) = existing {
        let has_existing_pr = !existing.pullRequest.is_null();
        let reloaded_has_pr = !reloaded.pullRequest.is_null();
        if has_existing_pr && !reloaded_has_pr {
            merged.pullRequest = existing.pullRequest.clone();
        }
        let existing_placeholder = usage_is_placeholder(&existing.usage);
        if !existing_placeholder && usage_is_placeholder(&reloaded.usage) {
            merged.usage = existing.usage.clone();
        }
    }
    merged
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReloadResult {
    Archived,
    Success,
    Busy,
    Error,
}

/// `session_reload_result` classification: an archived row is rejected first,
/// then success, a busy daemon code, or a generic error.
pub fn reload_result(existing: Option<&SessionRow>, succeeded: bool, error_code: Option<i64>) -> ReloadResult {
    if existing.map(|row| row.archived) == Some(true) {
        return ReloadResult::Archived;
    }
    if succeeded {
        return ReloadResult::Success;
    }
    if error_code == Some(SESSION_BUSY_CODE) {
        ReloadResult::Busy
    } else {
        ReloadResult::Error
    }
}

/// `exportSession` guard: a second export while one is in flight is refused.
pub fn can_start_export(export_in_flight: bool) -> bool {
    !export_in_flight
}

/// `exportSession` failure message: the too-large code gets a specific text.
pub fn export_failure_message(is_daemon_error: bool, code: Option<i64>) -> Option<&'static str> {
    if is_daemon_error && code == Some(SESSION_EXPORT_TOO_LARGE_CODE) {
        Some("commands.export.tooLarge")
    } else {
        None
    }
}

/// `undo` failure classification: occupied and stale are silent, others report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndoFailure {
    SilentOccupied,
    SilentStale,
    Report,
}

pub fn undo_failure(is_occupied: bool, is_stale: bool) -> UndoFailure {
    if is_occupied {
        UndoFailure::SilentOccupied
    } else if is_stale {
        UndoFailure::SilentStale
    } else {
        UndoFailure::Report
    }
}

/// `forkSession` guard: no active session or a fork already in flight.
pub fn can_fork(has_active_session: bool, fork_in_flight: bool) -> bool {
    has_active_session && !fork_in_flight
}

#[derive(Clone, Debug, Default)]
pub struct SessionActions {
    pub export_in_flight: bool,
    pub fork_in_flight: bool,
}

impl SessionActions {
    pub fn export_session(&mut self, has_active_session: bool) -> bool {
        if !can_start_export(self.export_in_flight) || !has_active_session {
            return false;
        }
        self.export_in_flight = true;
        true
    }

    pub fn compact(
        &self,
        has_active_session: bool,
        compaction_running: bool,
        backlog: &str,
        has_queued_compact: bool,
    ) -> CompactRoute {
        compact_route(has_active_session, compaction_running, backlog, has_queued_compact)
    }

    pub fn fork_session(&mut self, has_active_session: bool) -> bool {
        if !can_fork(has_active_session, self.fork_in_flight) {
            return false;
        }
        self.fork_in_flight = true;
        true
    }

    pub fn undo(&self, is_occupied: bool, is_stale: bool) -> UndoFailure {
        undo_failure(is_occupied, is_stale)
    }

    pub fn reload_session(
        &self,
        existing: Option<&SessionRow>,
        reloaded: &SessionRow,
        succeeded: bool,
        error_code: Option<i64>,
    ) -> (ReloadResult, SessionRow) {
        let result = reload_result(existing, succeeded, error_code);
        let merged = merge_reloaded_session(existing, reloaded);
        (result, merged)
    }
}

pub fn create_session_actions() -> SessionActions {
    SessionActions::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(archived: bool, pr: Value, usage: Value) -> SessionRow {
        SessionRow { archived, pullRequest: pr, usage }
    }

    fn real_usage() -> Value {
        json!({ "inputTokens": 10, "outputTokens": 5, "contextTokens": 3 })
    }

    fn placeholder_usage() -> Value {
        json!({ "inputTokens": 0, "outputTokens": 0, "contextTokens": 0 })
    }

    #[core::prelude::v1::test]
    fn routes_compact_requests() {
        assert_eq!(compact_route(false, false, "clear", false), CompactRoute::NoSession);
        assert_eq!(compact_route(true, true, "clear", false), CompactRoute::Compacting);
        assert_eq!(compact_route(true, false, "busy", true), CompactRoute::Duplicate);
        assert_eq!(compact_route(true, false, "busy", false), CompactRoute::Queued { flush: false });
        assert_eq!(compact_route(true, false, "lined-up", false), CompactRoute::Queued { flush: true });
        assert_eq!(compact_route(true, false, "clear", false), CompactRoute::Sent);
        assert_eq!(compact_rejection(true), CompactRejection::Silent);
        assert_eq!(compact_rejection(false), CompactRejection::Report);
    }

    #[core::prelude::v1::test]
    fn detects_placeholder_usage() {
        assert!(usage_is_placeholder(&Value::Null));
        assert!(usage_is_placeholder(&placeholder_usage()));
        assert!(!usage_is_placeholder(&real_usage()));
        assert!(!usage_is_placeholder(&json!({ "inputTokens": 0, "outputTokens": 0, "contextTokens": 4 })));
    }

    #[core::prelude::v1::test]
    fn merges_reloaded_sessions() {
        let existing = row(false, json!({ "number": 3 }), real_usage());
        let reloaded = row(false, Value::Null, placeholder_usage());
        let merged = merge_reloaded_session(Some(&existing), &reloaded);
        assert_eq!(merged.pullRequest, json!({ "number": 3 }));
        assert_eq!(merged.usage, real_usage());

        // A real reloaded value wins.
        let reloaded = row(false, json!({ "number": 4 }), real_usage());
        let merged = merge_reloaded_session(Some(&existing), &reloaded);
        assert_eq!(merged.pullRequest, json!({ "number": 4 }));

        // Placeholder over placeholder keeps the reloaded one.
        let existing = row(false, Value::Null, placeholder_usage());
        let reloaded = row(false, json!({ "number": 9 }), placeholder_usage());
        let merged = merge_reloaded_session(Some(&existing), &reloaded);
        assert_eq!(merged.pullRequest, json!({ "number": 9 }));

        // No existing row: pass through.
        let merged = merge_reloaded_session(None, &row(false, Value::Null, placeholder_usage()));
        assert_eq!(merged, row(false, Value::Null, placeholder_usage()));
    }

    #[core::prelude::v1::test]
    fn classifies_reload_results() {
        let archived = row(true, Value::Null, Value::Null);
        assert_eq!(reload_result(Some(&archived), true, None), ReloadResult::Archived);
        let open = row(false, Value::Null, Value::Null);
        assert_eq!(reload_result(Some(&open), true, None), ReloadResult::Success);
        assert_eq!(reload_result(Some(&open), false, Some(SESSION_BUSY_CODE)), ReloadResult::Busy);
        assert_eq!(reload_result(Some(&open), false, Some(500)), ReloadResult::Error);
        assert_eq!(reload_result(None, false, None), ReloadResult::Error);
    }

    #[core::prelude::v1::test]
    fn guards_exports_forks_and_undo_failures() {
        assert!(can_start_export(false));
        assert!(!can_start_export(true));
        assert_eq!(export_failure_message(true, Some(SESSION_EXPORT_TOO_LARGE_CODE)), Some("commands.export.tooLarge"));
        assert_eq!(export_failure_message(false, Some(SESSION_EXPORT_TOO_LARGE_CODE)), None);
        assert_eq!(export_failure_message(true, Some(500)), None);
        assert_eq!(undo_failure(true, true), UndoFailure::SilentOccupied);
        assert_eq!(undo_failure(false, true), UndoFailure::SilentStale);
        assert_eq!(undo_failure(false, false), UndoFailure::Report);
        assert!(can_fork(true, false));
        assert!(!can_fork(false, false));
        assert!(!can_fork(true, true));
    }
}
