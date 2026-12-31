//! Port of `packages/app-client/src/composables/useWorkspaceNavigation.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::root_key::workspaceRootKey;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceNavigation.ts";
pub const TS_LINES: usize = 61;

pub const TS_FUNCTIONS: &[&str] = &["useWorkspaceNavigation"];

pub trait WorkspaceNavigationActions {
    fn select_session(&mut self, session_id: &str, skip_track: bool);
    fn open_draft(&mut self, entry: Option<&str>);
    fn leave_to_draft(&mut self);
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceNavEntry {
    pub id: String,
    pub root: String,
    pub host_id: Option<String>,
    pub recency: f64,
}

pub trait WorkspaceNavigationBackend {
    fn select_workspace(&mut self, id: &str);
    fn most_recent_session_in(&self, workspace_id: &str) -> Option<String>;
    fn is_host_blocked(&self, host_id: Option<&str>) -> bool;
    fn active_workspace_id(&self) -> Option<String>;
    fn merged_workspaces(&self) -> Vec<WorkspaceNavEntry>;
    fn workspaces_view(&self) -> Vec<WorkspaceNavEntry>;
    fn stored_active_workspace_id(&self) -> Option<String>;
    fn workspace_id_for_session_or_default(&self, session_id: &str) -> String;
}

pub fn open_workspace(
    navigation: &mut dyn WorkspaceNavigationActions,
    backend: &mut dyn WorkspaceNavigationBackend,
    id: &str,
) {
    backend.select_workspace(id);
    match backend.most_recent_session_in(id) {
        Some(session_id) => navigation.select_session(&session_id, true),
        None => navigation.open_draft(None),
    }
}

pub fn open_workspace_draft(
    navigation: &mut dyn WorkspaceNavigationActions,
    backend: &mut dyn WorkspaceNavigationBackend,
    workspace_id: &str,
    entry: Option<&str>,
) -> bool {
    let Some(workspace) = backend.merged_workspaces().into_iter().find(|workspace| workspace.id == workspace_id) else {
        return false;
    };
    if backend.is_host_blocked(workspace.host_id.as_deref()) {
        return false;
    }
    backend.select_workspace(workspace_id);
    navigation.open_draft(entry);
    true
}

pub fn open_new_session_draft(
    navigation: &mut dyn WorkspaceNavigationActions,
    backend: &mut dyn WorkspaceNavigationBackend,
) -> bool {
    let active = backend.active_workspace_id();
    if let Some(ws_id) = active.as_deref() {
        if open_workspace_draft(navigation, backend, ws_id, Some("newChat")) {
            return true;
        }
    }
    let fallback = backend
        .workspaces_view()
        .into_iter()
        .find(|workspace| !backend.is_host_blocked(workspace.host_id.as_deref()));
    if let Some(fallback) = fallback {
        return open_workspace_draft(navigation, backend, &fallback.id, Some("newChat"));
    }
    if active.is_some() {
        return false;
    }
    navigation.open_draft(None);
    true
}

pub fn open_most_recent_workspace_by_root(
    navigation: &mut dyn WorkspaceNavigationActions,
    backend: &mut dyn WorkspaceNavigationBackend,
    root: &str,
    new_chat: bool,
) -> Option<WorkspaceNavEntry> {
    let root_key = workspaceRootKey(root);
    let mut candidates: Vec<WorkspaceNavEntry> = backend
        .merged_workspaces()
        .into_iter()
        .filter(|workspace| workspace.host_id.is_none() && workspaceRootKey(&workspace.root) == root_key)
        .collect();
    candidates.sort_by(|a, b| b.recency.partial_cmp(&a.recency).unwrap_or(std::cmp::Ordering::Equal));
    let existing = candidates.into_iter().next()?;
    if new_chat {
        open_workspace_draft(navigation, backend, &existing.id, Some("newChat"));
    } else {
        open_workspace(navigation, backend, &existing.id);
    }
    Some(existing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Nav {
        calls: Vec<String>,
    }
    impl WorkspaceNavigationActions for Nav {
        fn select_session(&mut self, session_id: &str, skip_track: bool) {
            self.calls.push(format!("session:{session_id}:{skip_track}"));
        }
        fn open_draft(&mut self, entry: Option<&str>) {
            self.calls.push(format!("draft:{}", entry.unwrap_or("")));
        }
        fn leave_to_draft(&mut self) {
            self.calls.push("leave".into());
        }
    }

    #[derive(Default)]
    struct Backend {
        active: Option<String>,
        selected: Vec<String>,
        blocked_hosts: Vec<String>,
        workspaces: Vec<WorkspaceNavEntry>,
        sessions: Vec<(String, String)>,
        stored_active: Option<String>,
    }
    impl WorkspaceNavigationBackend for Backend {
        fn select_workspace(&mut self, id: &str) {
            self.selected.push(id.to_string());
        }
        fn most_recent_session_in(&self, workspace_id: &str) -> Option<String> {
            self.sessions.iter().find(|(ws, _)| ws == workspace_id).map(|(_, sid)| sid.clone())
        }
        fn is_host_blocked(&self, host_id: Option<&str>) -> bool {
            host_id.is_some_and(|host| self.blocked_hosts.iter().any(|blocked| blocked == host))
        }
        fn active_workspace_id(&self) -> Option<String> {
            self.active.clone()
        }
        fn merged_workspaces(&self) -> Vec<WorkspaceNavEntry> {
            self.workspaces.clone()
        }
        fn workspaces_view(&self) -> Vec<WorkspaceNavEntry> {
            self.workspaces.clone()
        }
        fn stored_active_workspace_id(&self) -> Option<String> {
            self.stored_active.clone()
        }
        fn workspace_id_for_session_or_default(&self, session_id: &str) -> String {
            self.sessions.iter().find(|(_, sid)| sid == session_id).map(|(ws, _)| ws.clone()).unwrap_or_default()
        }
    }

    fn workspace(id: &str, root: &str, host: Option<&str>, recency: f64) -> WorkspaceNavEntry {
        WorkspaceNavEntry { id: id.into(), root: root.into(), host_id: host.map(str::to_string), recency }
    }

    #[core::prelude::v1::test]
    fn opens_session_or_draft_and_respects_blocked_hosts() {
        let mut nav = Nav::default();
        let mut backend = Backend {
            workspaces: vec![workspace("ws1", "/a", None, 5.0)],
            sessions: vec![("ws1".into(), "s1".into())],
            ..Default::default()
        };
        open_workspace(&mut nav, &mut backend, "ws1");
        assert_eq!(backend.selected, vec!["ws1"]);
        assert_eq!(nav.calls, vec!["session:s1:true"]);

        let mut nav = Nav::default();
        let mut backend = Backend { workspaces: vec![workspace("ws2", "/b", Some("h1"), 1.0)], blocked_hosts: vec!["h1".into()], ..Default::default() };
        assert!(!open_workspace_draft(&mut nav, &mut backend, "ws2", Some("workspace")));
        assert!(nav.calls.is_empty());
        assert!(backend.selected.is_empty());
    }

    #[core::prelude::v1::test]
    fn opens_new_session_draft_with_fallback_and_recent_by_root() {
        let mut nav = Nav::default();
        let mut backend = Backend {
            workspaces: vec![workspace("ws1", "/a", Some("h1"), 1.0), workspace("ws2", "/b", None, 2.0)],
            blocked_hosts: vec!["h1".into()],
            active: Some("ws1".into()),
            ..Default::default()
        };
        assert!(open_new_session_draft(&mut nav, &mut backend));
        assert_eq!(backend.selected, vec!["ws2"]);
        assert_eq!(nav.calls, vec!["draft:newChat"]);

        let mut nav = Nav::default();
        let mut backend = Backend { workspaces: vec![workspace("ws1", "/a", Some("h1"), 1.0)], blocked_hosts: vec!["h1".into()], active: Some("ws1".into()), ..Default::default() };
        assert!(!open_new_session_draft(&mut nav, &mut backend));
        let mut nav = Nav::default();
        let mut backend = Backend::default();
        assert!(open_new_session_draft(&mut nav, &mut backend));
        assert_eq!(nav.calls, vec!["draft:"]);

        let mut nav = Nav::default();
        let mut backend = Backend {
            workspaces: vec![workspace("old", "/repo", None, 1.0), workspace("new", "/repo/", None, 9.0), workspace("hosted", "/repo", Some("h"), 100.0)],
            ..Default::default()
        };
        let picked = open_most_recent_workspace_by_root(&mut nav, &mut backend, "/repo", true).unwrap();
        assert_eq!(picked.id, "new");
        assert_eq!(backend.selected, vec!["new"]);
        assert_eq!(nav.calls, vec!["draft:newChat"]);
    }
}
