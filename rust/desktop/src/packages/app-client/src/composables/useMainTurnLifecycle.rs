//! Port of `packages/app-client/src/composables/useMainTurnLifecycle.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useMainTurnLifecycle.ts";
pub const TS_LINES: usize = 302;

pub const TS_FUNCTIONS: &[&str] = &["useMainTurnLifecycle"];

pub fn latest_compaction_of(turns: &[Value]) -> Option<(String, Value)> {
    for turn in turns.iter().rev() {
        let Some(items) = turn.get("items").and_then(Value::as_array) else { continue };
        if let Some(item) = items.iter().rev().find(|item| {
            item.get("type").and_then(Value::as_str) == Some("system")
                && item.get("kind").and_then(Value::as_str) == Some("compaction")
        }) {
            let key = format!(
                "{}\u{0}{}",
                turn.get("turn_id").and_then(Value::as_str).unwrap_or(""),
                item.get("item_id").and_then(Value::as_str).unwrap_or("")
            );
            return Some((key, item.clone()));
        }
    }
    None
}

pub fn extract_notice_provider_error_code(detail: Option<&str>) -> Option<String> {
    let detail = detail?;
    let parsed: Value = serde_json::from_str(detail).ok()?;
    let code = parsed.get("details")?.get("providerErrorCode")?.as_str()?;
    if code.is_empty() {
        None
    } else {
        Some(code.to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactionSettlement {
    pub note_compaction_settled: bool,
    pub note_auto_compacted: bool,
    pub resume_after_compaction: bool,
    pub gate_owns_resume: bool,
}

pub fn settle_compaction_effects(
    outcome: &str,
    trigger: Option<&str>,
    gate_owns_resume: bool,
) -> CompactionSettlement {
    CompactionSettlement {
        note_compaction_settled: true,
        note_auto_compacted: outcome == "completed" && trigger != Some("manual"),
        gate_owns_resume,
        resume_after_compaction: !gate_owns_resume,
    }
}

pub fn turn_should_settle_end(
    phase: Option<&str>,
    ordinal: i64,
    frontier: i64,
    ours: bool,
    status_running: bool,
) -> bool {
    let fresh = phase == Some("running") || (phase.is_none() && (ordinal > frontier || ours));
    !status_running && fresh
}

pub fn frontier_after(previous_ordinals: &[i64], initial: bool) -> i64 {
    if initial {
        i64::MAX
    } else {
        previous_ordinals.iter().copied().max().unwrap_or(-1)
    }
}

pub fn settle_main_turn_end_plan(
    turn_kind: &str,
    ordinal: i64,
    result_completed: bool,
    first_turn_rating: bool,
) -> Option<(&'static str, bool)> {
    if turn_kind != "agent" {
        return None;
    }
    let status = if result_completed { "idle" } else { "aborted" };
    Some((status, first_turn_rating || ordinal == 0))
}

pub fn notice_action(
    level: &str,
    code: Option<&str>,
    title: &str,
    active_session: bool,
    failed_compaction_settled: bool,
    failed_compaction_error_due: bool,
) -> (&'static str, bool) {
    if code == Some("compaction.cancelled") {
        if failed_compaction_settled {
            return ("defer_error", true);
        }
        return ("settle_cancelled", false);
    }
    if level == "error" {
        let compaction_failure = failed_compaction_error_due;
        return if compaction_failure || active_session { ("warn_none", false) } else { ("push_compaction_failure", false) };
    }
    let _ = title;
    ("push_note", false)
}

pub fn notice_is_model_turn_error_like(level: &str, code: Option<&str>) -> bool {
    level == "error" && code.is_some_and(|code| code == "model.turn_error")
}

/// Stateful controller mirroring `createMainTurnLifecycle()` in
/// `packages/app-client/src/composables/useMainTurnLifecycle.ts`.
#[derive(Clone, Debug, Default)]
pub struct MainTurnLifecycle {
    pub failed_compaction_settled: std::collections::HashSet<String>,
    pub failed_compaction_error_due: std::collections::HashSet<String>,
    pub latest_compaction_key_by_session: std::collections::HashMap<String, Option<String>>,
    pub turn_phases_by_session:
        std::collections::HashMap<String, std::collections::HashMap<String, &'static str>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MainNoticeOutcome {
    MembershipRevoked,
    ModelNotConfigured { session_id: String, model: String },
    CompactionDeferred,
    CompactionCancelled,
    WarnNone,
    PushError { compaction_failure: bool },
    PushNote,
}

impl MainTurnLifecycle {
    pub fn new() -> Self {
        Self::default()
    }

    /// `observeMainCompaction(sessionId)`.
    pub fn observe_main_compaction(
        &mut self,
        session_id: &str,
        compacting: bool,
        note_compaction_started: &mut dyn FnMut(&str),
    ) {
        if !compacting {
            return;
        }
        self.failed_compaction_settled.remove(session_id);
        self.failed_compaction_error_due.remove(session_id);
        note_compaction_started(session_id);
    }

    /// `forgetMainTurnState(sessionId)`.
    pub fn forget_main_turn_state(&mut self, session_id: &str) {
        self.failed_compaction_settled.remove(session_id);
        self.failed_compaction_error_due.remove(session_id);
        self.latest_compaction_key_by_session.remove(session_id);
        self.turn_phases_by_session.remove(session_id);
    }

    /// `turnPhasesOf(entry)`.
    pub fn turn_phases_of(
        &mut self,
        session_id: &str,
    ) -> &mut std::collections::HashMap<String, &'static str> {
        self.turn_phases_by_session
            .entry(session_id.to_string())
            .or_default()
    }

    /// `settleMainCompaction(entry, initial)`.
    pub fn settle_main_compaction(
        &mut self,
        session_id: &str,
        turns: &[Value],
        initial: bool,
        on_settle: &mut dyn FnMut(&str, &'static str, Option<&str>),
    ) {
        let latest = latest_compaction_of(turns);
        let next_key = latest.as_ref().map(|(k, _)| k.clone());
        let seen = self
            .latest_compaction_key_by_session
            .insert(session_id.to_string(), next_key.clone())
            .flatten();
        if initial {
            return;
        }
        let Some((key, item)) = latest else { return };
        if seen.as_deref() == Some(key.as_str()) {
            return;
        }
        let trigger = item.get("trigger").and_then(Value::as_str);
        if item.get("error").is_none() || item.get("error").is_some_and(Value::is_null) {
            on_settle(session_id, "completed", trigger);
            return;
        }
        self.failed_compaction_settled.insert(session_id.to_string());
        on_settle(session_id, "cancelled", trigger);
    }

    /// `observeMainRating(sessionId)`.
    pub fn observe_main_rating(
        &self,
        session_id: &str,
        turns: &[Value],
        observe_turn: &mut dyn FnMut(&str, Option<&str>, bool),
    ) {
        let last = turns
            .iter()
            .rev()
            .find(|t| t.get("kind").and_then(Value::as_str) == Some("agent"));
        let turn_id = last.and_then(|t| t.get("turn_id")).and_then(Value::as_str);
        let running = last.and_then(|t| t.get("status")).and_then(Value::as_str) == Some("running");
        observe_turn(session_id, turn_id, running);
    }

    /// `pruneEchoedPrompts(sid)`.
    pub fn prune_echoed_prompts(
        &self,
        session_id: &str,
        has_held_first_prompt: bool,
        sync_worktree_hold: &mut dyn FnMut(&str),
        prune_optimistic: &mut dyn FnMut(&str),
    ) {
        if has_held_first_prompt {
            sync_worktree_hold(session_id);
        }
        prune_optimistic(session_id);
    }

    /// `onMainTurnStarted(entry, turn)`.
    pub fn on_main_turn_started(
        &mut self,
        session_id: &str,
        turn_id: &str,
        on_prediction_started: &mut dyn FnMut(&str),
        schedule_row_refresh: &mut dyn FnMut(&str),
    ) {
        on_prediction_started(session_id);
        self.turn_phases_of(session_id)
            .insert(turn_id.to_string(), "running");
        schedule_row_refresh(session_id);
    }

    /// `onMainTurnsRemoved(entry, turnIds)`.
    pub fn on_main_turns_removed(
        &mut self,
        session_id: &str,
        turn_ids: &[String],
        settle_continue_turn_start: &mut dyn FnMut(&str),
        handle_prediction_removed: &mut dyn FnMut(&str, &[String]),
        clear_turn_file_history: &mut dyn FnMut(&str),
        prune_prompts: &mut dyn FnMut(&str),
    ) {
        settle_continue_turn_start(session_id);
        handle_prediction_removed(session_id, turn_ids);
        let phases = self.turn_phases_of(session_id);
        for turn_id in turn_ids {
            phases.remove(turn_id);
        }
        clear_turn_file_history(session_id);
        prune_prompts(session_id);
    }

    /// `settleMainTurnEnd(entry, turn)`.
    pub fn settle_main_turn_end(
        &mut self,
        session_id: &str,
        turn: &Value,
        is_local_managed: bool,
        on_membership_revoked: &mut dyn FnMut(),
        on_settle_continue: &mut dyn FnMut(&str),
        prune_prompts: &mut dyn FnMut(&str),
        resume_queue_if_idle: &mut dyn FnMut(&str),
        reduce_prediction_ended: &mut dyn FnMut(&str, &Value),
        schedule_row_refresh: &mut dyn FnMut(&str),
        on_main_turn_end: &mut dyn FnMut(&str, &'static str, bool, Option<&str>, &str),
    ) {
        let turn_id = turn.get("turn_id").and_then(Value::as_str).unwrap_or("");
        on_settle_continue(session_id);
        self.turn_phases_of(session_id)
            .insert(turn_id.to_string(), "settled");
        prune_prompts(session_id);
        resume_queue_if_idle(session_id);
        reduce_prediction_ended(session_id, turn);
        let provider_error_code = turn
            .get("error")
            .and_then(|e| e.get("provider_error_code"))
            .and_then(Value::as_str);
        if is_local_managed && provider_error_code == Some("business_membership_revoked") {
            on_membership_revoked();
        }
        let kind = turn.get("kind").and_then(Value::as_str).unwrap_or("");
        let ordinal = turn.get("ordinal").and_then(Value::as_i64).unwrap_or(0);
        let completed = turn.get("result").and_then(Value::as_str) == Some("completed")
            || turn.get("status").and_then(Value::as_str) == Some("completed");
        if let Some((status, first_turn)) = settle_main_turn_end_plan(kind, ordinal, completed, false) {
            schedule_row_refresh(session_id);
            let prompt_id = turn
                .get("items")
                .and_then(Value::as_array)
                .and_then(|items| {
                    items.iter().find(|it| {
                        it.get("type").and_then(Value::as_str) == Some("user_message")
                            && it.get("placement").and_then(Value::as_str) == Some("opener")
                    })
                })
                .and_then(|it| it.get("prompt_ids").and_then(Value::as_array))
                .and_then(|ids| ids.first())
                .and_then(Value::as_str);
            on_main_turn_end(session_id, status, first_turn, prompt_id, turn_id);
        }
    }

    /// `onMainTurnEnded(entry, turn)`.
    pub fn on_main_turn_ended(
        &mut self,
        session_id: &str,
        turn: &Value,
        settle: &mut dyn FnMut(&mut Self, &str, &Value),
    ) {
        let turn_id = turn.get("turn_id").and_then(Value::as_str).unwrap_or("");
        let is_running = self
            .turn_phases_by_session
            .get(session_id)
            .and_then(|m| m.get(turn_id))
            .copied()
            == Some("running");
        if is_running {
            settle(self, session_id, turn);
        }
    }

    /// `onMainPage(entry, previous, initial)`.
    pub fn on_main_page(
        &mut self,
        session_id: &str,
        previous_ordinals: &[i64],
        turns: &[Value],
        pending_prompt_ids: &std::collections::HashSet<String>,
        initial: bool,
        has_unsettled_compaction: bool,
        main_compacting: bool,
        main_turn_running: bool,
        has_pending_compaction: bool,
        in_flight: bool,
        on_settle_compaction: &mut dyn FnMut(&str, &'static str, Option<&str>),
        on_clear_file_history: &mut dyn FnMut(&str),
        on_settle_turn_end: &mut dyn FnMut(&mut Self, &str, &Value),
        on_prediction_started: &mut dyn FnMut(&str),
        on_prediction_ended: &mut dyn FnMut(&str, &Value),
        on_prune_prompts: &mut dyn FnMut(&str),
        on_keep_queued_optimistic: &mut dyn FnMut(&str),
        on_resume_queue: &mut dyn FnMut(&str),
    ) {
        self.settle_main_compaction(session_id, turns, initial, on_settle_compaction);
        if !initial {
            if has_unsettled_compaction && !main_compacting {
                on_settle_compaction(session_id, "cancelled", None);
            }
            on_clear_file_history(session_id);
        }
        let frontier = frontier_after(previous_ordinals, initial);
        for turn in turns {
            let turn_id = turn.get("turn_id").and_then(Value::as_str).unwrap_or("");
            let ordinal = turn.get("ordinal").and_then(Value::as_i64).unwrap_or(0);
            let status_running = turn.get("status").and_then(Value::as_str) == Some("running");
            let opener = turn
                .get("items")
                .and_then(Value::as_array)
                .and_then(|items| {
                    items.iter().find(|it| {
                        it.get("type").and_then(Value::as_str) == Some("user_message")
                            && it.get("placement").and_then(Value::as_str) == Some("opener")
                    })
                })
                .and_then(|it| it.get("prompt_ids").and_then(Value::as_array))
                .and_then(|ids| ids.first())
                .and_then(Value::as_str);
            let ours = opener.is_some_and(|id| pending_prompt_ids.contains(id));
            let phase = self
                .turn_phases_by_session
                .get(session_id)
                .and_then(|m| m.get(turn_id))
                .copied();
            if status_running {
                self.turn_phases_of(session_id)
                    .insert(turn_id.to_string(), "running");
            } else if turn_should_settle_end(phase, ordinal, frontier, ours, false) {
                on_settle_turn_end(self, session_id, turn);
            } else {
                self.turn_phases_of(session_id)
                    .insert(turn_id.to_string(), "settled");
            }
        }
        if let Some(tail) = turns
            .iter()
            .rev()
            .find(|t| t.get("kind").and_then(Value::as_str) == Some("agent"))
        {
            if tail.get("status").and_then(Value::as_str) == Some("running") {
                on_prediction_started(session_id);
            } else {
                on_prediction_ended(session_id, tail);
            }
        }
        if initial || main_turn_running || main_compacting || has_pending_compaction || in_flight {
            on_prune_prompts(session_id);
            return;
        }
        on_keep_queued_optimistic(session_id);
        on_resume_queue(session_id);
    }

    /// `onMainNotice(sessionId, notice)`.
    pub fn on_main_notice(
        &mut self,
        session_id: &str,
        level: &str,
        code: Option<&str>,
        title: &str,
        detail: Option<&str>,
        is_local_managed: bool,
        is_active_session: bool,
        is_membership_revoked: &dyn Fn(Option<&str>) -> bool,
    ) -> MainNoticeOutcome {
        if level == "error" && is_local_managed {
            let provider_code = extract_notice_provider_error_code(detail);
            if is_membership_revoked(provider_code.as_deref()) {
                return MainNoticeOutcome::MembershipRevoked;
            }
        }
        if code == Some("model.not_configured") {
            return MainNoticeOutcome::ModelNotConfigured {
                session_id: session_id.to_string(),
                model: title.to_string(),
            };
        }
        if code == Some("compaction.cancelled") {
            if self.failed_compaction_settled.remove(session_id) {
                self.failed_compaction_error_due.insert(session_id.to_string());
                return MainNoticeOutcome::CompactionDeferred;
            }
            return MainNoticeOutcome::CompactionCancelled;
        }
        if level == "error" {
            let compaction_failure = self.failed_compaction_error_due.remove(session_id);
            if !compaction_failure && notice_is_model_turn_error_like(level, code) {
                return MainNoticeOutcome::WarnNone;
            }
            if is_active_session {
                return MainNoticeOutcome::WarnNone;
            }
            return MainNoticeOutcome::PushError { compaction_failure };
        }
        MainNoticeOutcome::PushNote
    }
}

/// Entry point matching `createMainTurnLifecycle()`.
pub fn create_main_turn_lifecycle() -> MainTurnLifecycle {
    MainTurnLifecycle::new()
}

/// Entry point matching `useMainTurnLifecycle()`.
pub fn use_main_turn_lifecycle() -> MainTurnLifecycle {
    create_main_turn_lifecycle()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn finds_latest_compaction_and_extracts_provider_error() {
        let turns = vec![
            json!({"turn_id":"t1","items":[{"type":"system","kind":"compaction","item_id":"c1"}]}),
            json!({"turn_id":"t2","items":[{"type":"user_message"},{"type":"system","kind":"compaction","item_id":"c2","error":"x"}]}),
        ];
        let (key, item) = latest_compaction_of(&turns).unwrap();
        assert_eq!(key, "t2\u{0}c2");
        assert_eq!(item.get("error").and_then(Value::as_str), Some("x"));
        assert!(latest_compaction_of(&[json!({"items": []})]).is_none());
        assert_eq!(
            extract_notice_provider_error_code(Some(r#"{"details":{"providerErrorCode":"MEMBERSHIP_REVOKED"}}"#)),
            Some("MEMBERSHIP_REVOKED".into())
        );
        assert_eq!(extract_notice_provider_error_code(Some(r#"{"details":{"providerErrorCode":""}}"#)), None);
        assert_eq!(extract_notice_provider_error_code(Some(r#"{"details":{}}"#)), None);
        assert_eq!(extract_notice_provider_error_code(Some("not json")), None);
        assert_eq!(extract_notice_provider_error_code(None), None);
    }

    #[core::prelude::v1::test]
    fn plans_compaction_settlement_and_turn_phases() {
        let manual = settle_compaction_effects("completed", Some("manual"), false);
        assert!(manual.note_compaction_settled);
        assert!(!manual.note_auto_compacted);
        assert!(manual.resume_after_compaction);
        let auto_gated = settle_compaction_effects("completed", Some("auto"), true);
        assert!(auto_gated.note_auto_compacted);
        assert!(auto_gated.gate_owns_resume);
        assert!(!auto_gated.resume_after_compaction);
        let cancelled = settle_compaction_effects("cancelled", None, false);
        assert!(!cancelled.note_auto_compacted);

        assert!(turn_should_settle_end(None, 3, 2, false, false));
        assert!(!turn_should_settle_end(None, 2, 2, false, false));
        assert!(turn_should_settle_end(None, 1, 5, true, false));
        assert!(!turn_should_settle_end(Some("running"), 1, 5, true, true));
        assert!(turn_should_settle_end(Some("running"), 1, 5, true, false));
        assert_eq!(frontier_after(&[1, 4, 2], false), 4);
        assert_eq!(frontier_after(&[], false), -1);
        assert_eq!(frontier_after(&[1], true), i64::MAX);
        assert_eq!(settle_main_turn_end_plan("agent", 0, true, false), Some(("idle", true)));
        assert_eq!(settle_main_turn_end_plan("agent", 1, false, false), Some(("aborted", false)));
        assert_eq!(settle_main_turn_end_plan("compaction", 0, true, false), None);
        assert_eq!(notice_action("error", Some("compaction.cancelled"), "t", false, true, false), ("defer_error", true));
        assert_eq!(notice_action("error", Some("compaction.cancelled"), "t", false, false, false), ("settle_cancelled", false));
        assert_eq!(notice_action("error", None, "t", true, false, false), ("warn_none", false));
        assert_eq!(notice_action("error", None, "t", false, false, true), ("warn_none", false));
        assert_eq!(notice_action("error", None, "t", false, false, false), ("push_compaction_failure", false));
        assert_eq!(notice_action("warn", None, "t", false, false, false), ("push_note", false));
        assert!(notice_is_model_turn_error_like("error", Some("model.turn_error")));
        assert!(!notice_is_model_turn_error_like("warn", Some("model.turn_error")));
    }
}
