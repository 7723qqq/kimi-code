//! Port of `packages/app-client/src/composables/useFlatSessions.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::packages::app_core::src::api::types::AppSession;
use crate::packages::product::src::resource_configs::common::rules::parse_iso_time_ms;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useFlatSessions.ts";
pub const TS_LINES: usize = 171;

pub const TS_FUNCTIONS: &[&str] = &["useFlatSessions"];

pub const FLAT_LOAD_MORE_MAX_PAGES: usize = 5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionsPage {
    pub items: Vec<AppSession>,
    pub next_page_token: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpsertFlatSessionsOutcome {
    pub fresh_sessions: Vec<AppSession>,
    pub pull_request_updates: Vec<(String, serde_json::Value)>,
    pub frontier: Option<f64>,
    pub next_page_token: Option<String>,
    pub has_more: bool,
    pub added_visible_count: usize,
}

#[allow(clippy::too_many_arguments)]
pub fn upsert_flat_sessions_page(
    existing_sessions: &[AppSession],
    page: &SessionsPage,
    previous_frontier: Option<f64>,
    reset_frontier: bool,
    exclude_pinned_workspaces: Option<&HashSet<String>>,
    visible_workspace_ids: &HashSet<String>,
    pinned_workspace_ids: Option<&HashSet<String>>,
    is_tombstoned: &mut dyn FnMut(&str) -> bool,
    workspace_id_for_session: &mut dyn FnMut(&AppSession) -> String,
) -> UpsertFlatSessionsOutcome {
    let existing_ids: HashSet<&str> = existing_sessions.iter().map(|session| session.id.as_str()).collect();
    let fresh: Vec<AppSession> = page
        .items
        .iter()
        .filter(|session| {
            !existing_ids.contains(session.id.as_str())
                && !is_tombstoned(&session.id)
                && !session.lastPrompt.is_empty()
        })
        .cloned()
        .collect();
    let mut pull_request_updates = Vec::new();
    for item in &page.items {
        if existing_ids.contains(item.id.as_str()) && !item.pullRequest.is_null() {
            pull_request_updates.push((item.id.clone(), item.pullRequest.clone()));
        }
    }
    let page_oldest = page
        .items
        .iter()
        .filter_map(|session| parse_iso_time_ms(&session.updatedAt))
        .fold(None::<f64>, |acc, value| Some(acc.map(|current| current.min(value)).unwrap_or(value)));
    let frontier = match (reset_frontier || previous_frontier.is_none(), page_oldest) {
        (true, Some(oldest)) => Some(oldest),
        (false, Some(oldest)) => Some(previous_frontier.unwrap_or(oldest).min(oldest)),
        (false, None) => previous_frontier,
        (true, None) => None,
    };
    let exclude_pinned = exclude_pinned_workspaces.or(if exclude_pinned_workspaces.is_some() { pinned_workspace_ids } else { None });
    let mut added_visible_count = 0;
    for session in &page.items {
        if session.lastPrompt.is_empty() || is_tombstoned(&session.id) {
            continue;
        }
        let wid = workspace_id_for_session(session);
        if !visible_workspace_ids.contains(&wid) {
            continue;
        }
        if let Some(exclude) = exclude_pinned {
            if exclude.contains(&wid) {
                continue;
            }
        }
        added_visible_count += 1;
    }
    UpsertFlatSessionsOutcome {
        fresh_sessions: fresh,
        pull_request_updates,
        frontier,
        next_page_token: page.next_page_token.clone(),
        has_more: page.has_more,
        added_visible_count,
    }
}

pub fn load_more_pages_needed(
    has_more: bool,
    next_page_token: Option<&str>,
) -> bool {
    has_more && next_page_token.is_some()
}

/// `fetchFlatSessionsFirstPage`.
pub fn fetch_flat_sessions_first_page(
    fetch: &mut dyn FnMut() -> Result<SessionsPage, String>,
) -> Result<SessionsPage, String> {
    fetch()
}

/// `ensureFlatSessions(loaded)`.
pub fn ensure_flat_sessions(
    loaded: bool,
    fetch: &mut dyn FnMut() -> Result<SessionsPage, String>,
) -> Result<Option<SessionsPage>, String> {
    if loaded {
        return Ok(None);
    }
    fetch_flat_sessions_first_page(fetch).map(Some)
}

/// `loadMoreFlatSessions(hasMore, nextPageToken)`.
pub fn load_more_flat_sessions(
    has_more: bool,
    next_page_token: Option<&str>,
    fetch_page: &mut dyn FnMut(&str) -> Result<SessionsPage, String>,
) -> Result<Option<SessionsPage>, String> {
    if !load_more_pages_needed(has_more, next_page_token) {
        return Ok(None);
    }
    let token = next_page_token.unwrap_or("");
    fetch_page(token).map(Some)
}

/// `ensureSidebarFlatSessions(loaded, visibleCount)`.
pub fn ensure_sidebar_flat_sessions(
    loaded: bool,
    visible_count: usize,
    ensure: &mut dyn FnMut(usize),
) {
    if !loaded || visible_count > 0 {
        ensure(visible_count);
    }
}

pub fn use_flat_sessions() -> bool {
    true
}

fn is_tombstoned(has_archive_tombstone: bool, has_deleted_tombstone: bool) -> bool {
    has_archive_tombstone || has_deleted_tombstone
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session(id: &str, workspace: &str, prompt: &str, updated: &str) -> AppSession {
        AppSession {
            id: id.into(),
            workspaceId: workspace.into(),
            lastPrompt: prompt.into(),
            updatedAt: updated.into(),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn upserts_fresh_rows_pr_updates_and_frontier() {
        let existing = vec![session("old", "w1", "hi", "2026-01-03T00:00:00Z")];
        let mut page = SessionsPage {
            items: vec![
                session("old", "w1", "hi", "2026-01-03T00:00:00Z"),
                session("new1", "w1", "prompt", "2026-01-02T00:00:00Z"),
                session("tomb", "w1", "prompt", "2026-01-01T00:00:00Z"),
                session("noprompt", "w1", "", "2026-01-01T00:00:00Z"),
                session("hidden", "w9", "prompt", "2026-01-01T00:00:00Z"),
                session("pinned", "w2", "prompt", "2026-01-01T00:00:00Z"),
            ],
            next_page_token: Some("tok".into()),
            has_more: true,
        };
        page.items[0].pullRequest = json!({"number": 7});
        let visible: HashSet<String> = ["w1".to_string(), "w2".to_string()].into_iter().collect();
        let pinned: HashSet<String> = ["w2".to_string()].into_iter().collect();
        let outcome = upsert_flat_sessions_page(
            &existing,
            &page,
            Some(100.0),
            false,
            Some(&pinned),
            &visible,
            Some(&pinned),
            &mut |id| id == "tomb",
            &mut |session| session.workspaceId.clone(),
        );
        assert_eq!(outcome.fresh_sessions.len(), 3);
        assert_eq!(outcome.fresh_sessions[0].id, "new1");
        assert_eq!(outcome.pull_request_updates.len(), 1);
        assert_eq!(outcome.pull_request_updates[0].0, "old");
        assert_eq!(outcome.added_visible_count, 2);
        assert_eq!(outcome.frontier, Some(100.0));
        assert_eq!(outcome.next_page_token.as_deref(), Some("tok"));
        assert!(outcome.has_more);

        let reset = upsert_flat_sessions_page(
            &existing,
            &SessionsPage { items: vec![session("old", "w1", "hi", "2026-01-03T00:00:00Z")], next_page_token: None, has_more: false },
            Some(1.0),
            true,
            None,
            &visible,
            None,
            &mut |_| false,
            &mut |s| s.workspaceId.clone(),
        );
        assert_eq!(reset.frontier, Some(parse_iso_time_ms("2026-01-03T00:00:00Z").unwrap()));
        assert_eq!(reset.added_visible_count, 1);
        assert!(load_more_pages_needed(true, Some("tok")));
        assert!(!load_more_pages_needed(true, None));
        assert!(!load_more_pages_needed(false, Some("tok")));
    }
}
