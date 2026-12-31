//! Port of `packages/app-client/src/testing/workspaceViews.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::stores::workspaces::WorkspacesStore;
use crate::packages::app_core::src::api::types::AppWorkspace;

pub const TS_SOURCE: &str = "packages/app-client/src/testing/workspaceViews.ts";
pub const TS_LINES: usize = 9;

pub const TS_FUNCTIONS: &[&str] = &["showOnlyWorkspace"];

pub fn show_only_workspace(store: &WorkspacesStore, id: Option<&str>, mut overrides: AppWorkspace) {
    match id {
        None => store.set_workspaces(Vec::new()),
        Some(id) => {
            overrides.id = id.to_string();
            store.set_workspaces(vec![overrides]);
            store.selectWorkspace(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::stores::workspaces::WorkspacePreferences;
    use crate::packages::app_core::src::lib::safe_storage::StringStorage;

    #[derive(Default)]
    struct Mem;
    impl StringStorage for Mem {
        fn get_item(&self, _key: &str) -> Result<Option<String>, ()> {
            Ok(None)
        }
        fn set_item(&mut self, _key: &str, _value: &str) -> Result<(), ()> {
            Ok(())
        }
        fn remove_item(&mut self, _key: &str) -> Result<(), ()> {
            Ok(())
        }
    }

    #[core::prelude::v1::test]
    fn shows_only_the_requested_workspace() {
        let store = WorkspacesStore::with_default_seams(WorkspacePreferences::new(Box::new(Mem)));
        show_only_workspace(&store, Some("ws-1"), AppWorkspace::default());
        let workspaces = store.workspaces();
        assert_eq!(workspaces.len(), 1);
        assert_eq!(workspaces[0].id, "ws-1");
        show_only_workspace(&store, None, AppWorkspace::default());
        assert!(store.workspaces().is_empty());
    }
}
