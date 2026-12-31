//! Port of `packages/app-client/src/composables/useWorkspaceSkillsRefresh.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, HashSet};

use crate::packages::app_core::src::api::types::{AppSession, AppWorkspace};
use crate::packages::app_core::src::lib::root_key::workspaceRootKey;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceSkillsRefresh.ts";
pub const TS_LINES: usize = 89;

pub const TS_FUNCTIONS: &[&str] = &["useWorkspaceSkillsRefresh"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillRootsRefreshState {
    pub roots_key: String,
    pub failed: bool,
}

pub fn skill_roots_key(workspace: &AppWorkspace) -> String {
    let host = (!workspace.hostId.is_empty()).then_some(workspace.hostId.as_str());
    let dirs = serde_json::to_string(&workspace.additionalDirs).unwrap_or_else(|_| "[]".into());
    format!(
        "[{}, {}, {}]",
        match host {
            Some(host) => serde_json::to_string(host).unwrap_or_else(|_| "null".into()),
            None => "null".to_string(),
        },
        serde_json::to_string(&workspace.root).unwrap_or_else(|_| "\"\"".into()),
        dirs.trim_start_matches('[').trim_end_matches(']')
    )
}

pub fn session_belongs_to_roots(session: &AppSession, workspace: &AppWorkspace) -> bool {
    if !session.workspaceId.is_empty() {
        return session.workspaceId == workspace.id;
    }
    let session_root = workspaceRootKey(&session.cwd);
    std::iter::once(workspace.root.as_str())
        .chain(workspace.additionalDirs.iter().map(String::as_str))
        .any(|dir| workspaceRootKey(dir) == session_root)
}

pub trait SkillsRefreshHost {
    fn invalidate_skills_for_workspace(&mut self, workspace_id: &str);
    fn invalidate_skills_for_session(&mut self, session_id: &str);
    fn load_skills_for_workspace(&mut self, workspace_id: &str) -> bool;
    fn load_skills_for_session(&mut self, session_id: &str) -> bool;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopSkillsRefreshHost {
    pub invalidated_workspaces: Vec<String>,
    pub invalidated_sessions: Vec<String>,
}

impl SkillsRefreshHost for DesktopSkillsRefreshHost {
    fn invalidate_skills_for_workspace(&mut self, workspace_id: &str) {
        self.invalidated_workspaces.push(workspace_id.to_string());
    }
    fn invalidate_skills_for_session(&mut self, session_id: &str) {
        self.invalidated_sessions.push(session_id.to_string());
    }
    fn load_skills_for_workspace(&mut self, _workspace_id: &str) -> bool { false }
    fn load_skills_for_session(&mut self, _session_id: &str) -> bool { false }
}

#[derive(Default)]
pub struct WorkspaceSkillsRefresh {
    refreshed: BTreeMap<String, SkillRootsRefreshState>,
}

impl WorkspaceSkillsRefresh {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has_failed_skills_refresh(&self, workspace: &AppWorkspace) -> bool {
        self.refreshed
            .get(&workspace.id)
            .is_some_and(|state| state.failed && state.roots_key == skill_roots_key(workspace))
    }

    pub fn forget_workspace_skill_roots(&mut self, workspace_id: &str) {
        self.refreshed.remove(workspace_id);
    }

    pub fn refresh_skills_for_roots(
        &mut self,
        workspace: &AppWorkspace,
        previous_workspace: Option<&AppWorkspace>,
        sessions: &[AppSession],
        active_workspace_id: Option<&str>,
        active_workspace_trusted: Option<bool>,
        active_session_id: Option<&str>,
        host: &mut dyn SkillsRefreshHost,
    ) {
        let roots_key = skill_roots_key(workspace);
        if let Some(previous) = self.refreshed.get(&workspace.id) {
            if previous.roots_key == roots_key && !previous.failed {
                return;
            }
        }
        let mut session_ids: Vec<String> = Vec::new();
        let mut push = |id: String| {
            if !session_ids.contains(&id) {
                session_ids.push(id);
            }
        };
        for roots in [previous_workspace, Some(workspace)].into_iter().flatten() {
            for session in sessions {
                if session_belongs_to_roots(session, roots) {
                    push(session.id.clone());
                }
            }
        }
        host.invalidate_skills_for_workspace(&workspace.id);
        for session_id in &session_ids {
            host.invalidate_skills_for_session(session_id);
        }
        let state = SkillRootsRefreshState { roots_key, failed: false };
        self.refreshed.insert(workspace.id.clone(), state.clone());
        if active_workspace_id != Some(workspace.id.as_str()) || active_workspace_trusted != Some(true) {
            return;
        }
        let mut results = Vec::new();
        results.push(host.load_skills_for_workspace(&workspace.id));
        if let Some(sid) = active_session_id {
            let belongs = sessions
                .iter()
                .any(|session| session.id == sid && session_belongs_to_roots(session, workspace));
            if belongs {
                results.push(host.load_skills_for_session(sid));
            }
        }
        if results.iter().any(|ok| !ok) {
            if self.refreshed.get(&workspace.id) == Some(&state) {
                self.refreshed.insert(workspace.id.clone(), SkillRootsRefreshState { failed: true, ..state });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        calls: Vec<String>,
        fail_session: bool,
        fail_workspace: bool,
    }
    impl SkillsRefreshHost for Host {
        fn invalidate_skills_for_workspace(&mut self, workspace_id: &str) {
            self.calls.push(format!("invalidate-ws:{workspace_id}"));
        }
        fn invalidate_skills_for_session(&mut self, session_id: &str) {
            self.calls.push(format!("invalidate-session:{session_id}"));
        }
        fn load_skills_for_workspace(&mut self, workspace_id: &str) -> bool {
            self.calls.push(format!("load-ws:{workspace_id}"));
            !self.fail_workspace
        }
        fn load_skills_for_session(&mut self, session_id: &str) -> bool {
            self.calls.push(format!("load-session:{session_id}"));
            !self.fail_session
        }
    }

    fn workspace(id: &str, root: &str) -> AppWorkspace {
        AppWorkspace { id: id.into(), root: root.into(), ..Default::default() }
    }

    fn session(id: &str, workspace_id: &str, cwd: &str) -> AppSession {
        AppSession { id: id.into(), workspaceId: workspace_id.into(), cwd: cwd.into(), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn builds_roots_key_and_matches_sessions_by_id_or_root() {
        let ws = workspace("w1", "/repo");
        assert_eq!(skill_roots_key(&ws), "[null, \"/repo\", ]");
        let mut hosted = ws.clone();
        hosted.hostId = "h1".into();
        hosted.additionalDirs = vec!["/extra".into()];
        assert_eq!(skill_roots_key(&hosted), "[\"h1\", \"/repo\", \"/extra\"]");
        assert!(session_belongs_to_roots(&session("s1", "w1", "/other"), &ws));
        assert!(!session_belongs_to_roots(&session("s1", "w2", "/other"), &ws));
        assert!(session_belongs_to_roots(&session("s1", "", "/repo/"), &ws));
        let with_dirs = AppWorkspace { additionalDirs: vec!["/extra".into()], ..ws.clone() };
        assert!(session_belongs_to_roots(&session("s1", "", "/extra"), &with_dirs));
        let _ = HashSet::<String>::new();
    }

    #[core::prelude::v1::test]
    fn refreshes_active_workspace_once_and_marks_failures() {
        let ws = workspace("w1", "/repo");
        let sessions = vec![session("s1", "w1", "/repo")];
        let mut host = Host::default();
        let mut state = WorkspaceSkillsRefresh::new();
        state.refresh_skills_for_roots(&ws, None, &sessions, Some("w1"), Some(true), Some("s1"), &mut host);
        assert_eq!(
            host.calls,
            vec![
                "invalidate-ws:w1",
                "invalidate-session:s1",
                "load-ws:w1",
                "load-session:s1"
            ]
        );
        host.calls.clear();
        state.refresh_skills_for_roots(&ws, None, &sessions, Some("w1"), Some(true), Some("s1"), &mut host);
        assert!(host.calls.is_empty());

        let mut failing = Host { fail_workspace: true, ..Default::default() };
        let ws2 = workspace("w2", "/two");
        state.refresh_skills_for_roots(&ws2, None, &sessions, Some("w2"), Some(true), Some("s1"), &mut failing);
        assert_eq!(failing.calls, vec!["invalidate-ws:w2", "load-ws:w2"]);
        assert!(state.has_failed_skills_refresh(&ws2));
        state.forget_workspace_skill_roots("w2");
        assert!(!state.has_failed_skills_refresh(&ws2));

        let ws3 = workspace("w3", "/three");
        let mut inactive = Host::default();
        state.refresh_skills_for_roots(&ws3, None, &[], Some("other"), Some(true), None, &mut inactive);
        assert_eq!(inactive.calls, vec!["invalidate-ws:w3"]);
    }
}
