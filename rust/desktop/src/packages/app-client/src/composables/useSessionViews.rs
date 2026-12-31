//! Port of `packages/app-client/src/composables/useSessionViews.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::packages::app_core::src::api::types::AppSession;
use crate::packages::app_core::src::lib::session_display_status::{
    session_display_status, LastTurnReason, PendingInteraction, SessionDisplayStatus,
    SessionDisplayStatusInput,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionViews.ts";
pub const TS_LINES: usize = 381;

pub const TS_FUNCTIONS: &[&str] = &["useSessionViews"];

pub fn is_main_turn_active(in_flight: bool, listed_main_turn_active: bool) -> bool {
    in_flight || listed_main_turn_active
}

pub fn row_title(session: &AppSession, held_first_prompt: Option<&Value>) -> String {
    if !session.title.is_empty() {
        return session.title.clone();
    }
    let Some(held) = held_first_prompt else { return session.title.clone() };
    let Some(content) = held.get("content").and_then(Value::as_array) else { return session.title.clone() };
    let joined: Vec<String> = content
        .iter()
        .map(|part| {
            if part.get("type").and_then(Value::as_str) == Some("text") {
                part.get("text").and_then(Value::as_str).unwrap_or("").to_string()
            } else {
                String::new()
            }
        })
        .collect();
    let text = joined.join(" ");
    let trimmed = text.trim();
    trimmed.split('\n').next().unwrap_or("").chars().take(80).collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingCounts {
    pub approvals: usize,
    pub questions: usize,
}

pub fn pending_by_session(
    local_approval_counts: &HashMap<String, usize>,
    approvals_by_session: &HashMap<String, usize>,
    questions_by_session: &HashMap<String, usize>,
) -> HashMap<String, PendingCounts> {
    let mut out: HashMap<String, PendingCounts> = local_approval_counts
        .iter()
        .map(|(sid, count)| (sid.clone(), PendingCounts { approvals: *count, questions: 0 }))
        .collect();
    for (sid, count) in approvals_by_session {
        if *count > 0 {
            out.entry(sid.clone()).or_default().approvals += *count;
        }
    }
    for (sid, count) in questions_by_session {
        if *count > 0 {
            out.entry(sid.clone()).or_default().questions = *count;
        }
    }
    out
}

pub fn attention_by_session(
    local_approval_counts: &HashMap<String, usize>,
    approvals_by_session: &HashMap<String, usize>,
    questions_by_session: &HashMap<String, usize>,
) -> HashMap<String, usize> {
    let mut out = local_approval_counts.clone();
    for (sid, count) in approvals_by_session {
        if *count > 0 {
            *out.entry(sid.clone()).or_insert(0) += *count;
        }
    }
    for (sid, count) in questions_by_session {
        if *count > 0 {
            *out.entry(sid.clone()).or_insert(0) += *count;
        }
    }
    out
}

pub fn attention_by_workspace(
    listed_sessions: &[AppSession],
    attention_by_session: &HashMap<String, usize>,
    visible_workspace_ids: &HashSet<String>,
    workspace_id_for_session: &mut dyn FnMut(&AppSession) -> String,
) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for session in listed_sessions {
        let count = attention_by_session.get(&session.id).copied().unwrap_or(0);
        if count == 0 {
            continue;
        }
        let wid = workspace_id_for_session(session);
        if !visible_workspace_ids.contains(&wid) {
            continue;
        }
        *out.entry(wid).or_insert(0) += count;
    }
    out
}

pub fn display_status_input(
    session: &AppSession,
    main_turn_active: bool,
    unread: bool,
    pending: PendingCounts,
) -> SessionDisplayStatusInput {
    let pending_interaction = match session.pendingInteraction.as_str() {
        "approval" => Some(PendingInteraction::Approval),
        "question" => Some(PendingInteraction::Question),
        _ => None,
    };
    let last_turn_reason = Some(match session.lastTurnReason.as_str() {
        "completed" => LastTurnReason::Completed,
        "cancelled" | "aborted" => LastTurnReason::Cancelled,
        "failed" | "timeout" => LastTurnReason::Failed,
        _ => LastTurnReason::Completed,
    });
    SessionDisplayStatusInput {
        busy: main_turn_active,
        unread,
        question_count: pending.questions,
        approval_count: pending.approvals,
        pending_interaction,
        last_turn_reason,
    }
}

pub fn row_has_status(
    session: &AppSession,
    main_turn_active: bool,
    unread: bool,
    pending: PendingCounts,
) -> bool {
    session_display_status(display_status_input(session, main_turn_active, unread, pending))
        != SessionDisplayStatus::Idle
}

pub fn active_session_title(sessions: &[AppSession], active_session_id: Option<&str>) -> String {
    sessions
        .iter()
        .find(|session| Some(session.id.as_str()) == active_session_id)
        .map(|session| session.title.clone())
        .unwrap_or_default()
}

pub fn active_session_pinned(pinned_session_ids: &[String], active_session_id: Option<&str>) -> bool {
    active_session_id.is_some_and(|id| pinned_session_ids.iter().any(|pinned| pinned == id))
}

pub fn active_last_turn_reason(sessions: &[AppSession], active_session_id: Option<&str>) -> Option<String> {
    sessions
        .iter()
        .find(|session| Some(session.id.as_str()) == active_session_id)
        .map(|session| session.lastTurnReason.clone())
}

pub fn filter_by_pinned_workspaces(rows: &[AppSession], pinned_workspace_ids: &HashSet<String>) -> Vec<AppSession> {
    if pinned_workspace_ids.is_empty() {
        return rows.to_vec();
    }
    rows.iter()
        .filter(|session| !pinned_workspace_ids.contains(&session.workspaceId))
        .cloned()
        .collect()
}

/// Controller mirroring `createSessionViews()` in `useSessionViews.ts`.
#[derive(Clone, Debug, Default)]
pub struct SessionViewsController {
    pub pinned_session_ids: Vec<String>,
    pub pinned_workspace_ids: HashSet<String>,
}

impl SessionViewsController {
    pub fn by_updated_desc(a: &AppSession, b: &AppSession) -> std::cmp::Ordering {
        b.updatedAt.cmp(&a.updatedAt)
    }

    pub fn base_row(&self, session: &AppSession, held_prompt: Option<&Value>) -> (String, String, bool) {
        let title = row_title(session, held_prompt);
        let pinned = self.pinned_session_ids.iter().any(|id| id == &session.id);
        (session.id.clone(), title, pinned)
    }

    pub fn placed_row<'a>(&self, session: &'a AppSession) -> (&'a str, &'a str) {
        (&session.id, &session.workspaceId)
    }

    pub fn to_row(&self, session: &AppSession, held_prompt: Option<&Value>) -> (String, String, bool) {
        self.base_row(session, held_prompt)
    }

    pub fn build_workspace_groups(&self, rows: &[AppSession]) -> std::collections::BTreeMap<String, Vec<AppSession>> {
        let mut groups: std::collections::BTreeMap<String, Vec<AppSession>> = std::collections::BTreeMap::new();
        for row in rows {
            if row.archived {
                continue;
            }
            groups.entry(row.workspaceId.clone()).or_default().push(row.clone());
        }
        for list in groups.values_mut() {
            list.sort_by(Self::by_updated_desc);
        }
        groups
    }

    pub fn recent_sessions_for_workspace(
        &self,
        rows: &[AppSession],
        workspace_id: &str,
        limit: usize,
    ) -> Vec<AppSession> {
        let mut list: Vec<AppSession> = rows
            .iter()
            .filter(|s| s.workspaceId == workspace_id)
            .cloned()
            .collect();
        list.sort_by(Self::by_updated_desc);
        list.truncate(limit);
        list
    }
}

pub fn create_session_views() -> SessionViewsController {
    SessionViewsController::default()
}

pub fn use_session_views() -> SessionViewsController {
    create_session_views()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session(id: &str, title: &str) -> AppSession {
        AppSession { id: id.into(), title: title.into(), workspaceId: "w1".into(), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn resolves_titles_and_active_summaries() {
        let held = json!({"content": [{"type": "text", "text": "  fix   bug\nsecond line"}, {"type": "image"}]});
        assert_eq!(row_title(&session("s1", "Title"), Some(&held)), "Title");
        assert_eq!(row_title(&session("s1", ""), Some(&held)), "fix   bug");
        assert_eq!(row_title(&session("s1", ""), None), "");
        let sessions = vec![session("s1", "Title")];
        assert_eq!(active_session_title(&sessions, Some("s1")), "Title");
        assert_eq!(active_session_title(&sessions, None), "");
        assert!(active_session_pinned(&["s1".into()], Some("s1")));
        assert!(!active_session_pinned(&[], Some("s1")));
        assert!(!active_session_pinned(&["s1".into()], None));
        assert_eq!(active_last_turn_reason(&sessions, Some("s1")).as_deref(), Some(""));
    }

    #[core::prelude::v1::test]
    fn merges_pending_counts_and_detects_row_status() {
        let mut local = HashMap::new();
        local.insert("s1".to_string(), 1);
        let mut approvals = HashMap::new();
        approvals.insert("s1".to_string(), 2);
        approvals.insert("s2".to_string(), 1);
        let mut questions = HashMap::new();
        questions.insert("s2".to_string(), 3);
        let pending = pending_by_session(&local, &approvals, &questions);
        assert_eq!(pending.get("s1"), Some(&PendingCounts { approvals: 3, questions: 0 }));
        assert_eq!(pending.get("s2"), Some(&PendingCounts { approvals: 1, questions: 3 }));
        let attention = attention_by_session(&local, &approvals, &questions);
        assert_eq!(attention.get("s1").copied(), Some(3));
        assert_eq!(attention.get("s2").copied(), Some(4));
        let listed = vec![session("s1", "A"), session("s2", "B")];
        let mut visible = HashSet::new();
        visible.insert("w1".to_string());
        let by_ws = attention_by_workspace(&listed, &attention, &visible, &mut |s| s.workspaceId.clone());
        assert_eq!(by_ws.get("w1").copied(), Some(7));
        let mut hidden = HashSet::new();
        hidden.insert("w9".to_string());
        assert!(attention_by_workspace(&listed, &attention, &hidden, &mut |s| s.workspaceId.clone()).is_empty());

        assert!(row_has_status(&session("s1", "A"), true, false, PendingCounts::default()));
        assert!(!row_has_status(&session("s1", "A"), false, false, PendingCounts::default()));
        assert!(row_has_status(&session("s1", "A"), false, true, PendingCounts::default()));
        let mut pending_interaction = session("s1", "A");
        pending_interaction.pendingInteraction = "approval".into();
        assert!(row_has_status(&pending_interaction, false, false, PendingCounts::default()));
        let filtered = filter_by_pinned_workspaces(&[session("s1", "A")], &["w1".to_string()].into_iter().collect());
        assert!(filtered.is_empty());
    }
}
