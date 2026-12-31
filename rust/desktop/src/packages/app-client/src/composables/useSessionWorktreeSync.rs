//! Port of `packages/app-client/src/composables/useSessionWorktreeSync.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppSession;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionWorktreeSync.ts";
pub const TS_LINES: usize = 83;

pub const TS_FUNCTIONS: &[&str] = &["useSessionWorktreeSync"];

fn held_prompt_entry(session: &AppSession) -> Option<String> {
    let held = &session.worktree.heldPrompt;
    if held.promptId.is_empty() {
        return None;
    }
    let state = if held.failure.is_null() { "held" } else { "failed" };
    Some(format!("{} {} {state}", session.id, held.promptId))
}

pub fn held_prompt_entries(sessions: &[AppSession]) -> Vec<String> {
    sessions.iter().filter_map(held_prompt_entry).collect()
}

pub fn changed_held_sessions(next: &[String], previous: &[String]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for entry in next.iter().chain(previous.iter()) {
        let in_next = next.iter().any(|candidate| candidate == entry);
        let in_previous = previous.iter().any(|candidate| candidate == entry);
        if in_next == in_previous {
            continue;
        }
        if let Some(id) = entry.split(' ').next() {
            if !id.is_empty() && !ids.iter().any(|existing| existing == id) {
                ids.push(id.to_string());
            }
        }
    }
    ids
}

pub fn gated_session_ids(previous: &[String], next: &[String]) -> Vec<String> {
    previous
        .iter()
        .filter(|id| !next.iter().any(|candidate| candidate == *id))
        .cloned()
        .collect()
}

pub fn sessions_with_gate(sessions: &[AppSession], holds: impl Fn(&AppSession) -> bool, blocks: impl Fn(&AppSession) -> bool) -> Vec<String> {
    sessions
        .iter()
        .filter(|session| holds(session) || blocks(session))
        .map(|session| session.id.clone())
        .collect()
}

pub fn sessions_with_changed_cwd(previous: &[(String, String)], next: &[(String, String)]) -> Vec<String> {
    let mut changed = Vec::new();
    for (id, cwd) in next {
        if let Some((_, before)) = previous.iter().find(|(prev_id, _)| prev_id == id) {
            if before != cwd {
                changed.push(id.clone());
            }
        }
    }
    changed
}

/// `reloadSessionDirectoryViews(reloadSessions, reloadWorktrees)`.
pub fn reload_session_directory_views(
    reload_sessions: &mut dyn FnMut(),
    reload_worktrees: &mut dyn FnMut(),
) {
    reload_sessions();
    reload_worktrees();
}

/// `observeSessionWorktrees(previous, next, onChanged)`.
pub fn observe_session_worktrees(
    previous: &[(String, String)],
    next: &[(String, String)],
    on_changed: &mut dyn FnMut(&[String]),
) -> Vec<String> {
    let changed = sessions_with_changed_cwd(previous, next);
    if !changed.is_empty() {
        on_changed(&changed);
    }
    changed
}

pub fn use_session_worktree_sync() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session(id: &str, cwd: &str) -> AppSession {
        AppSession { id: id.into(), cwd: cwd.into(), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn diffs_held_prompt_entries_and_gated_sessions() {
        let mut held = session("s1", "/repo");
        held.worktree.heldPrompt.promptId = "p1".into();
        let mut failed = session("s2", "/repo");
        failed.worktree.heldPrompt.promptId = "p2".into();
        failed.worktree.heldPrompt.failure = json!({"reason": "x"});
        let plain = session("s3", "/repo");
        let entries = held_prompt_entries(&[held.clone(), failed.clone(), plain]);
        assert_eq!(entries, vec!["s1 p1 held", "s2 p2 failed"]);

        let next = vec!["s1 p1 held".to_string()];
        let previous = vec!["s1 p1 held".to_string(), "s2 p2 failed".to_string()];
        assert_eq!(changed_held_sessions(&next, &previous), vec!["s2"]);
        assert_eq!(gated_session_ids(&["s1".to_string(), "s2".to_string()], &["s1".to_string()]), vec!["s2"]);
        assert_eq!(
            sessions_with_gate(&[session("a", "/x"), session("b", "/x")], |s| s.id == "a", |s| s.id == "b"),
            vec!["a", "b"]
        );
        assert_eq!(
            sessions_with_changed_cwd(&[("s1".into(), "/a".into()), ("s2".into(), "/b".into())], &[("s1".into(), "/a2".into()), ("s2".into(), "/b".into())]),
            vec!["s1"]
        );
    }
}
