//! Port of `packages/app-client/src/composables/useWorkspaceRecency.ts`.
//!
//! The reconciliation algorithms live on `WorkspacesStore` in this port; the
//! helpers below mirror the composable's public operations.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::stores::workspaces::WorkspacesStore;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceRecency.ts";
pub const TS_LINES: usize = 66;

pub const TS_FUNCTIONS: &[&str] = &["useWorkspaceRecency"];

pub fn reconcile_order(store: &WorkspacesStore, current_ids: &[String]) {
    store.reconcileOrder(current_ids);
}

/// Mirrors the `sessions` watch: reconcile the recency floor from activity
/// keys of the store's session seam. Returns whether the floor changed by
/// comparing snapshots before/after.
pub fn observe_workspace_recency(store: &WorkspacesStore) -> bool {
    let before = store.workspaceRecencyFloor();
    store.reconcileWorkspaceRecencyFloor();
    let after = store.workspaceRecencyFloor();
    before != after
}

/// Mirrors the `workspaceOrder` watch: skipped while loading or while not all
/// hosts are listed; otherwise reconcile order against the current merged
/// workspace ids.
pub fn observe_workspace_order(store: &WorkspacesStore, loading: bool, every_host_listed: bool) -> bool {
    if loading || !every_host_listed {
        return false;
    }
    let ids: Vec<String> = store.workspacesView().iter().map(|workspace| workspace.id.clone()).collect();
    if ids.is_empty() {
        return false;
    }
    let before = store.workspaceOrder();
    reconcile_order(store, &ids);
    store.workspaceOrder() != before
}

pub fn use_workspace_recency(store: &WorkspacesStore, loading: bool, every_host_listed: bool) -> (bool, bool) {
    (
        observe_workspace_recency(store),
        observe_workspace_order(store, loading, every_host_listed),
    )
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
    fn skips_order_reconcile_while_loading_or_hosts_unlisted() {
        let store = WorkspacesStore::with_default_seams(WorkspacePreferences::new(Box::new(Mem)));
        assert!(!observe_workspace_order(&store, true, true));
        assert!(!observe_workspace_order(&store, false, false));
        assert!(!observe_workspace_order(&store, false, true));
        assert!(!observe_workspace_recency(&store));
        reconcile_order(&store, &[]);
        assert!(store.workspaceOrder().is_empty());
    }
}
