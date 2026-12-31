//! Port of `packages/app-client/src/composables/useWorkspaceBoot.ts`.
//!
//! The boot state machine itself lives in `client::boot`; this composable wires
//! the resume-observation step (session read scope activation + sidecar
//! refresh + workspace trust observation).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceBoot.ts";
pub const TS_LINES: usize = 45;

pub const TS_FUNCTIONS: &[&str] = &["useWorkspaceBoot"];

pub trait WorkspaceBootHost {
    /// `sessionReadScope.activate(sid)` returns whether the scope changed.
    fn activate_session_read_scope(&mut self, session_id: Option<&str>) -> bool;
    fn refresh_session_sidecars(&mut self, session_id: &str, skip_status: bool);
    fn session_status_settled(&self, session_id: &str) -> bool;
    fn observe_workspace(&mut self, workspace_id: Option<&str>);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopWorkspaceBootHost {
    pub active_scope: Option<String>,
    pub observed_workspace: Option<String>,
}

impl WorkspaceBootHost for DesktopWorkspaceBootHost {
    fn activate_session_read_scope(&mut self, session_id: Option<&str>) -> bool {
        let next = session_id.map(str::to_string);
        if self.active_scope == next {
            false
        } else {
            self.active_scope = next;
            true
        }
    }
    fn refresh_session_sidecars(&mut self, _session_id: &str, _skip_status: bool) {}
    fn session_status_settled(&self, _session_id: &str) -> bool { true }
    fn observe_workspace(&mut self, workspace_id: Option<&str>) {
        self.observed_workspace = workspace_id.map(str::to_string);
    }
}

pub fn resume_observation_reads(
    active_session_id: Option<&str>,
    active_workspace_id: Option<&str>,
    host: &mut dyn WorkspaceBootHost,
) {
    if host.activate_session_read_scope(active_session_id) {
        if let Some(sid) = active_session_id {
            let skip_status = host.session_status_settled(sid);
            host.refresh_session_sidecars(sid, skip_status);
        }
    }
    host.observe_workspace(active_workspace_id);
}

pub fn create_shared_workspace_boot(
    active_session_id: Option<&str>,
    active_workspace_id: Option<&str>,
    host: &mut dyn WorkspaceBootHost,
) {
    resume_observation_reads(active_session_id, active_workspace_id, host);
}

pub fn use_workspace_boot(
    active_session_id: Option<&str>,
    active_workspace_id: Option<&str>,
    host: &mut dyn WorkspaceBootHost,
) {
    create_shared_workspace_boot(active_session_id, active_workspace_id, host);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        activated: Vec<Option<String>>,
        changed: bool,
        refreshed: Vec<(String, bool)>,
        settled: Vec<String>,
        observed: Vec<Option<String>>,
    }
    impl WorkspaceBootHost for Host {
        fn activate_session_read_scope(&mut self, session_id: Option<&str>) -> bool {
            self.activated.push(session_id.map(str::to_string));
            self.changed
        }
        fn refresh_session_sidecars(&mut self, session_id: &str, skip_status: bool) {
            self.refreshed.push((session_id.to_string(), skip_status));
        }
        fn session_status_settled(&self, session_id: &str) -> bool {
            self.settled.iter().any(|id| id == session_id)
        }
        fn observe_workspace(&mut self, workspace_id: Option<&str>) {
            self.observed.push(workspace_id.map(str::to_string));
        }
    }

    #[core::prelude::v1::test]
    fn resumes_sidecars_only_when_read_scope_changes() {
        let mut host = Host { changed: false, settled: vec!["s1".into()], ..Default::default() };
        resume_observation_reads(Some("s1"), Some("ws1"), &mut host);
        assert!(host.refreshed.is_empty());
        assert_eq!(host.observed, vec![Some("ws1".to_string())]);

        let mut host = Host { changed: true, settled: vec!["s1".into()], ..Default::default() };
        resume_observation_reads(Some("s1"), Some("ws1"), &mut host);
        assert_eq!(host.refreshed, vec![("s1".to_string(), true)]);
        assert_eq!(host.observed, vec![Some("ws1".to_string())]);
        assert_eq!(host.activated, vec![Some("s1".to_string())]);
    }
}
