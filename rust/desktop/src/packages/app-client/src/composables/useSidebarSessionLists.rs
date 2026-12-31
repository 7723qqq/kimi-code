//! Port of `packages/app-client/src/composables/useSidebarSessionLists.ts` (188 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSidebarSessionLists.ts";
pub const TS_LINES: usize = 188;

pub const TS_FUNCTIONS: &[&str] = &["useSidebarSessionLists"];

pub const FLAT_SESSIONS_PAGE_SIZE: usize = 20;

/// Mirrors `flatRenderCount`: keep the visible window, but extend it through
/// the last row that carries status.
pub fn flat_render_count(status_flags: &[bool], visible_count: usize) -> usize {
    let mut window = visible_count;
    if status_flags.len() <= window {
        return window;
    }
    let mut index = status_flags.len();
    while index > window {
        index -= 1;
        if status_flags.get(index).copied().unwrap_or(false) {
            window = index + 1;
            break;
        }
    }
    window
}

pub fn flat_sessions_has_more(store_has_more: bool, render_count: usize, total_len: usize) -> bool {
    store_has_more || render_count < total_len
}

pub fn next_flat_visible_count(render_count: usize, page_size: usize) -> usize {
    render_count + page_size
}

pub fn should_load_more_pages(
    visible_count: usize,
    all_len: usize,
    store_has_more: bool,
) -> bool {
    visible_count > all_len && store_has_more
}

pub fn done_sessions_slice<T: Clone>(all: &[T], visible_count: usize) -> Vec<T> {
    all.iter().take(visible_count).cloned().collect()
}

pub fn done_sessions_has_more(store_has_more: bool, visible_count: usize, all_len: usize) -> bool {
    store_has_more || visible_count < all_len
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PendingCounts {
    pub questions: usize,
    pub approvals: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidebarWorkspaceInfo {
    pub id: String,
    pub name: String,
    pub host_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidebarSessionRow {
    pub id: String,
    pub title: String,
    pub time: String,
    pub busy: bool,
    pub pending_interaction: Option<String>,
    pub last_turn_reason: Option<String>,
    pub last_prompt: Option<String>,
    pub updated_at: String,
    pub updated_at_ms: i64,
    pub workspace_id: String,
    pub workspace_name: Option<String>,
    pub host_id: Option<String>,
    pub archived: bool,
    pub cwd: Option<String>,
    pub cwd_label: String,
    pub pull_request: Option<String>,
    pub environment: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadMoreFlatOptions {
    pub exclude_pinned_workspaces: bool,
    pub min_unpinned_count: Option<usize>,
}

/// Mirrors `flatRowHasStatus`: returns true when display status is not `'idle'`.
pub fn flat_row_has_status(
    row: &SidebarSessionRow,
    unread: bool,
    pending: PendingCounts,
) -> bool {
    row.busy
        || unread
        || pending.questions > 0
        || pending.approvals > 0
        || row.pending_interaction.is_some()
        || matches!(
            row.last_turn_reason.as_deref(),
            Some("error") | Some("interrupted") | Some("max_steps")
        )
}

pub fn cwd_basename(cwd: Option<&str>) -> String {
    let Some(raw) = cwd.map(str::trim).filter(|s| !s.is_empty()) else {
        return "-".to_string();
    };
    let trimmed = raw.trim_end_matches(|c| c == '/' || c == '\\');
    if trimmed.is_empty() {
        return "-".to_string();
    }
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("-")
        .to_string()
}

pub fn build_done_sessions_all(
    done_rows: &[SidebarSessionRow],
    live_rows: &[SidebarSessionRow],
    visible_workspace_ids: &HashSet<String>,
    workspace_by_id: &HashMap<String, SidebarWorkspaceInfo>,
    format_time: impl Fn(&str) -> String,
    environment_tag: impl Fn(&SidebarSessionRow) -> Option<String>,
) -> Vec<SidebarSessionRow> {
    let live_by_id: HashMap<&str, &SidebarSessionRow> =
        live_rows.iter().map(|r| (r.id.as_str(), r)).collect();

    let mut out: Vec<SidebarSessionRow> = done_rows
        .iter()
        .filter(|s| visible_workspace_ids.contains(&s.workspace_id))
        .map(|s| {
            let ws = workspace_by_id.get(&s.workspace_id);
            let live = live_by_id.get(s.id.as_str()).copied();
            let (updated_at, updated_at_ms) = match live {
                Some(l) if l.updated_at_ms > s.updated_at_ms => {
                    (l.updated_at.clone(), l.updated_at_ms)
                }
                _ => (s.updated_at.clone(), s.updated_at_ms),
            };
            SidebarSessionRow {
                id: s.id.clone(),
                title: s.title.clone(),
                time: format_time(&updated_at),
                busy: live.map(|l| l.busy).unwrap_or(s.busy),
                pending_interaction: live
                    .and_then(|l| l.pending_interaction.clone())
                    .or_else(|| s.pending_interaction.clone()),
                last_turn_reason: live
                    .and_then(|l| l.last_turn_reason.clone())
                    .or_else(|| s.last_turn_reason.clone()),
                last_prompt: s.last_prompt.clone(),
                updated_at,
                updated_at_ms,
                workspace_id: s.workspace_id.clone(),
                workspace_name: ws.map(|w| w.name.clone()),
                host_id: ws.and_then(|w| w.host_id.clone()),
                archived: true,
                cwd: s.cwd.clone(),
                cwd_label: cwd_basename(s.cwd.as_deref()),
                pull_request: s.pull_request.clone(),
                environment: environment_tag(s),
            }
        })
        .collect();

    out.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
    out
}

#[derive(Clone, Debug)]
pub struct SidebarSessionListsState {
    pub flat_visible_count: usize,
    pub sidebar_flat_visible_count: usize,
    pub done_visible_count: usize,
}

impl Default for SidebarSessionListsState {
    fn default() -> Self {
        Self {
            flat_visible_count: FLAT_SESSIONS_PAGE_SIZE,
            sidebar_flat_visible_count: FLAT_SESSIONS_PAGE_SIZE,
            done_visible_count: FLAT_SESSIONS_PAGE_SIZE,
        }
    }
}

impl SidebarSessionListsState {
    pub fn flat_sessions<'a>(
        &self,
        all: &'a [SidebarSessionRow],
        unread_by_session: &HashMap<String, bool>,
        pending_by_session: &HashMap<String, PendingCounts>,
    ) -> (&'a [SidebarSessionRow], usize) {
        let flags: Vec<bool> = all
            .iter()
            .map(|r| {
                let unread = unread_by_session.get(&r.id).copied().unwrap_or(false);
                let pending = pending_by_session.get(&r.id).copied().unwrap_or_default();
                flat_row_has_status(r, unread, pending)
            })
            .collect();
        let count = flat_render_count(&flags, self.flat_visible_count);
        let slice_end = count.min(all.len());
        (&all[..slice_end], count)
    }

    pub fn load_more_flat_sessions(
        &mut self,
        render_count: usize,
        all_len: usize,
        store_has_more: bool,
    ) -> bool {
        self.flat_visible_count = next_flat_visible_count(render_count, FLAT_SESSIONS_PAGE_SIZE);
        should_load_more_pages(self.flat_visible_count, all_len, store_has_more)
    }

    pub fn load_more_sidebar_flat_sessions(
        &mut self,
        render_count: usize,
        all_len: usize,
        store_has_more: bool,
    ) -> Option<LoadMoreFlatOptions> {
        self.sidebar_flat_visible_count =
            next_flat_visible_count(render_count, FLAT_SESSIONS_PAGE_SIZE);
        if should_load_more_pages(self.sidebar_flat_visible_count, all_len, store_has_more) {
            Some(LoadMoreFlatOptions {
                exclude_pinned_workspaces: true,
                min_unpinned_count: Some(self.sidebar_flat_visible_count),
            })
        } else {
            None
        }
    }

    pub fn load_more_done_sessions(
        &mut self,
        done_all_len: usize,
        store_has_more: bool,
    ) -> bool {
        self.done_visible_count += FLAT_SESSIONS_PAGE_SIZE;
        should_load_more_pages(self.done_visible_count, done_all_len, store_has_more)
    }

    pub fn ensure_sidebar_flat_sessions(
        &self,
        ensure: &mut dyn FnMut(usize),
    ) {
        ensure(self.sidebar_flat_visible_count);
    }

    pub fn recent_sessions_for_workspace<'a>(
        &self,
        rows: &'a [SidebarSessionRow],
        workspace_id: &str,
        limit: usize,
    ) -> Vec<&'a SidebarSessionRow> {
        let mut matched: Vec<&SidebarSessionRow> = rows
            .iter()
            .filter(|row| row.workspace_id == workspace_id)
            .collect();
        matched.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        matched.truncate(limit);
        matched
    }
}

pub fn create_sidebar_session_lists() -> SidebarSessionListsState {
    SidebarSessionListsState::default()
}

pub fn use_sidebar_session_lists() -> SidebarSessionListsState {
    create_sidebar_session_lists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn extends_window_through_last_status_row() {
        assert_eq!(flat_render_count(&[], 20), 20);
        assert_eq!(flat_render_count(&[false; 5], 20), 20);
        let flags = vec![false, false, false, true, false, false, true, false];
        assert_eq!(flat_render_count(&flags, 2), 7);
        assert_eq!(flat_render_count(&flags, 10), 10);
        assert_eq!(flat_render_count(&[true, false, false], 1), 1);
        assert_eq!(flat_render_count(&[false, false, true], 2), 3);
    }

    #[core::prelude::v1::test]
    fn paginates_and_reports_has_more() {
        assert!(flat_sessions_has_more(true, 5, 10));
        assert!(flat_sessions_has_more(false, 5, 10));
        assert!(!flat_sessions_has_more(false, 10, 10));
        assert_eq!(next_flat_visible_count(20, FLAT_SESSIONS_PAGE_SIZE), 40);
        assert!(should_load_more_pages(40, 30, true));
        assert!(!should_load_more_pages(40, 30, false));
        assert!(!should_load_more_pages(10, 30, true));
        assert_eq!(done_sessions_slice(&[1, 2, 3], 2), vec![1, 2]);
        assert!(done_sessions_has_more(true, 2, 5));
        assert!(done_sessions_has_more(false, 2, 5));
        assert!(!done_sessions_has_more(false, 5, 5));
    }

    #[core::prelude::v1::test]
    fn builds_and_sorts_done_sessions_with_live_overlay() {
        let done = vec![
            SidebarSessionRow {
                id: "s1".into(),
                title: "Older".into(),
                workspace_id: "w1".into(),
                updated_at: "t1".into(),
                updated_at_ms: 100,
                cwd: Some("/repo/app".into()),
                ..Default::default()
            },
            SidebarSessionRow {
                id: "s2".into(),
                title: "Hidden".into(),
                workspace_id: "w2".into(),
                updated_at_ms: 500,
                ..Default::default()
            },
            SidebarSessionRow {
                id: "s3".into(),
                title: "Newer".into(),
                workspace_id: "w1".into(),
                updated_at: "t2".into(),
                updated_at_ms: 200,
                ..Default::default()
            },
        ];
        let live = vec![SidebarSessionRow {
            id: "s1".into(),
            busy: true,
            updated_at: "t3".into(),
            updated_at_ms: 300,
            ..Default::default()
        }];
        let mut visible = HashSet::new();
        visible.insert("w1".to_string());
        let mut ws = HashMap::new();
        ws.insert(
            "w1".to_string(),
            SidebarWorkspaceInfo { id: "w1".into(), name: "Main".into(), host_id: Some("h1".into()) },
        );
        let built = build_done_sessions_all(&done, &live, &visible, &ws, |t| format!("fmt:{t}"), |_| None);
        assert_eq!(built.len(), 2);
        assert_eq!(built[0].id, "s1");
        assert!(built[0].busy);
        assert!(built[0].archived);
        assert_eq!(built[0].time, "fmt:t3");
        assert_eq!(built[0].cwd_label, "app");
        assert_eq!(built[0].workspace_name.as_deref(), Some("Main"));
        assert_eq!(built[1].id, "s3");
        assert_eq!(built[1].cwd_label, "-");

        let mut state = SidebarSessionListsState::default();
        let req = state.load_more_sidebar_flat_sessions(20, 30, true).unwrap();
        assert!(req.exclude_pinned_workspaces);
        assert_eq!(req.min_unpinned_count, Some(40));
    }
}
