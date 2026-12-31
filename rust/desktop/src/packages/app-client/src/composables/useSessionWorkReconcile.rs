//! Port of `packages/app-client/src/composables/useSessionWorkReconcile.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

use crate::packages::app_core::src::api::types::{AppSession, ExternalSessionOwner};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionWorkReconcile.ts";
pub const TS_LINES: usize = 121;

pub const TS_FUNCTIONS: &[&str] = &["useSessionWorkReconcile"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionWorkBaselineRun {
    pub work_event_sessions: HashSet<String>,
    pub title_event_sessions: HashSet<String>,
    pub pending_event_source_by_session: HashMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionWorkReconcileOutcome {
    pub sessions: Vec<AppSession>,
    pub authoritative_pending: Vec<(String, String)>,
    pub changed: bool,
}

fn same_owner(left: &ExternalSessionOwner, right: &ExternalSessionOwner) -> bool {
    left.pid == right.pid
        && left.clientIdentity == right.clientIdentity
        && left.clientDisplayName == right.clientDisplayName
}

pub fn apply_session_work_baseline(
    current_sessions: &[AppSession],
    baseline_sessions: &[AppSession],
    run: &SessionWorkBaselineRun,
    approvals_by_session: &HashMap<String, usize>,
    questions_by_session: &HashMap<String, usize>,
) -> SessionWorkReconcileOutcome {
    let mut authoritative_pending: Vec<(String, String)> = Vec::new();
    let mut changed = false;
    let mut next_sessions = Vec::with_capacity(current_sessions.len());
    for session in current_sessions {
        let Some(baseline) = baseline_sessions.iter().find(|baseline| baseline.id == session.id) else {
            next_sessions.push(session.clone());
            continue;
        };
        let work_changed = run.work_event_sessions.contains(&session.id);
        let pending_source = run.pending_event_source_by_session.get(&session.id).map(String::as_str);
        let busy = if work_changed { session.busy || session.mainTurnActive } else { baseline.busy };
        let main_turn_active = if work_changed {
            session.mainTurnActive
        } else {
            baseline.mainTurnActive || (busy && session.mainTurnActive)
        };
        let pending_interaction = match pending_source {
            Some("work") => session.pendingInteraction.clone(),
            Some("interaction") => {
                if approvals_by_session.get(&session.id).copied().unwrap_or(0) > 0 {
                    "approval".to_string()
                } else if questions_by_session.get(&session.id).copied().unwrap_or(0) > 0 {
                    "question".to_string()
                } else {
                    "none".to_string()
                }
            }
            _ => {
                if !baseline.pendingInteraction.is_empty() {
                    baseline.pendingInteraction.clone()
                } else if busy {
                    session.pendingInteraction.clone()
                } else {
                    "none".to_string()
                }
            }
        };
        if (pending_source == Some("work")
            || (pending_source.is_none() && (!baseline.pendingInteraction.is_empty() || !baseline.busy)))
            && !pending_interaction.is_empty()
        {
            authoritative_pending.push((session.id.clone(), pending_interaction.clone()));
        }
        let last_turn_reason = if work_changed { session.lastTurnReason.clone() } else { baseline.lastTurnReason.clone() };
        let title = if run.title_event_sessions.contains(&session.id) {
            session.title.clone()
        } else {
            baseline.title.clone()
        };
        let cwd = if work_changed { session.cwd.clone() } else { baseline.cwd.clone() };
        let worktree = if work_changed || session.worktree == baseline.worktree {
            session.worktree.clone()
        } else {
            baseline.worktree.clone()
        };
        let external_owner = if work_changed { session.externalOwner.clone() } else { baseline.externalOwner.clone() };
        let unchanged = session.busy == busy
            && session.mainTurnActive == main_turn_active
            && session.pendingInteraction == pending_interaction
            && session.lastTurnReason == last_turn_reason
            && session.title == title
            && session.cwd == cwd
            && session.worktree == worktree
            && same_owner(&session.externalOwner, &external_owner);
        if unchanged {
            next_sessions.push(session.clone());
            continue;
        }
        changed = true;
        next_sessions.push(AppSession {
            busy,
            mainTurnActive: main_turn_active,
            pendingInteraction: pending_interaction,
            lastTurnReason: last_turn_reason,
            title,
            cwd,
            worktree,
            externalOwner: external_owner,
            ..session.clone()
        });
    }
    SessionWorkReconcileOutcome { sessions: next_sessions, authoritative_pending, changed }
}

/// `reconcileSessionWorkAfterReconnect`.
pub fn reconcile_session_work_after_reconnect(
    current_sessions: &[AppSession],
    baseline_sessions: &[AppSession],
    run: &SessionWorkBaselineRun,
    approvals_by_session: &HashMap<String, usize>,
    questions_by_session: &HashMap<String, usize>,
) -> SessionWorkReconcileOutcome {
    apply_session_work_baseline(
        current_sessions,
        baseline_sessions,
        run,
        approvals_by_session,
        questions_by_session,
    )
}

/// `retrySessionWorkBaseline`.
pub fn retry_session_work_baseline(
    run: &mut SessionWorkBaselineRun,
    fetch: &mut dyn FnMut() -> Result<Vec<AppSession>, String>,
) -> Result<Vec<AppSession>, String> {
    let _ = run;
    fetch()
}

pub fn use_session_work_reconcile() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str) -> AppSession {
        AppSession { id: id.into(), title: "t".into(), cwd: "/a".into(), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn baseline_events_override_stale_session_work() {
        let mut baseline = session("s1");
        baseline.busy = false;
        baseline.pendingInteraction = "none".into();
        let mut current = session("s1");
        current.busy = true;
        current.mainTurnActive = true;
        current.title = "new".into();
        let mut run = SessionWorkBaselineRun::default();
        run.work_event_sessions.insert("s1".into());
        run.title_event_sessions.insert("s1".into());
        run.pending_event_source_by_session.insert("s1".into(), "interaction".into());
        let mut approvals = HashMap::new();
        approvals.insert("s1".to_string(), 1);
        let outcome = apply_session_work_baseline(&[current.clone()], &[baseline.clone()], &run, &approvals, &HashMap::new());
        assert!(outcome.changed);
        let merged = &outcome.sessions[0];
        assert!(merged.busy);
        assert!(merged.mainTurnActive);
        assert_eq!(merged.title, "new");
        assert_eq!(merged.pendingInteraction, "approval");
        assert!(outcome.authoritative_pending.is_empty());
        let unchanged = apply_session_work_baseline(&[merged.clone()], &[baseline.clone()], &run, &approvals, &HashMap::new());
        assert!(!unchanged.changed);
    }

    #[core::prelude::v1::test]
    fn interaction_source_and_approval_overrides() {
        let baseline = session("s1");
        let mut current = session("s1");
        current.busy = true;
        let mut run = SessionWorkBaselineRun::default();
        run.pending_event_source_by_session.insert("s1".into(), "interaction".into());
        let mut approvals = HashMap::new();
        approvals.insert("s1".to_string(), 1);
        let mut questions = HashMap::new();
        questions.insert("s1".to_string(), 1);
        let outcome = apply_session_work_baseline(&[current.clone()], &[baseline.clone()], &run, &approvals, &questions);
        assert_eq!(outcome.sessions[0].pendingInteraction, "approval");
        let outcome = apply_session_work_baseline(&[current.clone()], &[baseline.clone()], &run, &HashMap::new(), &questions);
        assert_eq!(outcome.sessions[0].pendingInteraction, "question");
        let outcome = apply_session_work_baseline(&[current.clone()], &[baseline.clone()], &run, &HashMap::new(), &HashMap::new());
        assert_eq!(outcome.sessions[0].pendingInteraction, "none");
        assert!(outcome.authoritative_pending.is_empty());
        // Untouched session falls back to baseline without recording changes.
        let outcome = apply_session_work_baseline(&[current], &[baseline], &SessionWorkBaselineRun::default(), &HashMap::new(), &HashMap::new());
        assert_eq!(outcome.sessions[0].busy, false);
        assert_eq!(outcome.authoritative_pending, vec![("s1".to_string(), "none".to_string())]);
    }
}
