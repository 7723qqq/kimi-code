//! Port of `packages/app-client/src/composables/useNewSessionEnvironment.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useNewSessionEnvironment.ts";
pub const TS_LINES: usize = 13;

pub const TS_FUNCTIONS: &[&str] = &["useNewSessionEnvironment"];

pub trait WorkspacesStore {
    fn merged_workspace_exists(&self, workspace_id: &str) -> bool;
    fn active_workspace_id(&self) -> Option<String>;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopWorkspacesStore {
    pub active_workspace: Option<String>,
    pub workspace_ids: std::collections::BTreeSet<String>,
}

impl WorkspacesStore for DesktopWorkspacesStore {
    fn merged_workspace_exists(&self, workspace_id: &str) -> bool {
        self.workspace_ids.contains(workspace_id)
    }
    fn active_workspace_id(&self) -> Option<String> {
        self.active_workspace.clone()
    }
}

pub trait NewSessionEnvironmentStore {
    fn bind_host(&mut self, host: &dyn NewSessionEnvironmentHost);
}

#[derive(Default)]
pub struct DesktopNewSessionEnvironmentStore;

impl NewSessionEnvironmentStore for DesktopNewSessionEnvironmentStore {
    fn bind_host(&mut self, _host: &dyn NewSessionEnvironmentHost) {}
}

pub trait NewSessionEnvironmentHost {
    fn workspace(&self, workspace_id: &str) -> Option<String>;
    fn active_workspace_id(&self) -> Option<String>;
}

pub struct ClientHost<'a> {
    pub workspaces: &'a dyn WorkspacesStore,
}

impl<'a> NewSessionEnvironmentHost for ClientHost<'a> {
    fn workspace(&self, workspace_id: &str) -> Option<String> {
        if self.workspaces.merged_workspace_exists(workspace_id) {
            Some(workspace_id.to_string())
        } else {
            None
        }
    }
    fn active_workspace_id(&self) -> Option<String> {
        self.workspaces.active_workspace_id()
    }
}

pub fn use_new_session_environment(
    store: &mut dyn NewSessionEnvironmentStore,
    workspaces: &dyn WorkspacesStore,
) {
    let host = ClientHost { workspaces };
    store.bind_host(&host);
}

#[cfg(test)]
mod tests {
    use super::{use_new_session_environment, NewSessionEnvironmentHost, NewSessionEnvironmentStore, WorkspacesStore};

    struct Ws;
    impl WorkspacesStore for Ws {
        fn merged_workspace_exists(&self, id: &str) -> bool { id == "w1" }
        fn active_workspace_id(&self) -> Option<String> { Some("w1".into()) }
    }
    #[derive(Default)]
    struct Store {
        workspace: Option<String>,
        active: Option<String>,
    }
    impl NewSessionEnvironmentStore for Store {
        fn bind_host(&mut self, host: &dyn NewSessionEnvironmentHost) {
            self.workspace = host.workspace("w1");
            self.active = host.active_workspace_id();
        }
    }

    #[test]
    fn binds_client_host_from_workspaces() {
        let mut store = Store::default();
        use_new_session_environment(&mut store, &Ws);
        assert_eq!(store.workspace.as_deref(), Some("w1"));
        assert_eq!(store.active.as_deref(), Some("w1"));
    }
}