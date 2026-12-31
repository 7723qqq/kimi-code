//! Port of `packages/app-client/src/composables/useWorkspaceViews.ts`.
//!
//! In this port the reactive workspace view derivations live on
//! `stores::workspaces::WorkspacesStore`; this module exposes the same
//! snapshot shape the TS composable returns.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

use crate::packages::app_client::src::stores::workspaces::WorkspacesStore;
use crate::packages::app_core::src::api::types::AppWorkspace;
use crate::packages::app_core::src::client::types::WorkspaceView;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceViews.ts";
pub const TS_LINES: usize = 155;

pub const TS_FUNCTIONS: &[&str] = &["useWorkspaceViews"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceViewsSnapshot {
    pub workspaces_view: Vec<WorkspaceView>,
    pub merged_workspaces: Vec<AppWorkspace>,
    pub workspace_recency_keys: HashMap<String, f64>,
    pub visible_workspace_ids: HashSet<String>,
    pub workspace_by_id: HashMap<String, WorkspaceView>,
    pub visible_workspaces: Vec<WorkspaceView>,
}

impl WorkspaceViewsSnapshot {
    pub fn active_workspace(&self, active_workspace_id: Option<&str>) -> Option<&WorkspaceView> {
        self.workspace_by_id.get(active_workspace_id?)
    }

    pub fn is_workspace_visible(&self, workspace_id: &str) -> bool {
        self.visible_workspace_ids.contains(workspace_id)
    }
}

pub fn shorten_home(path: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|h| !h.is_empty()) else {
        let stripped = path
            .strip_prefix("/Users/")
            .or_else(|| path.strip_prefix("/home/"));
        if let Some(rest) = stripped {
            return match rest.find('/') {
                Some(idx) => format!("~{}", &rest[idx..]),
                None => "~".to_string(),
            };
        }
        return path.to_string();
    };
    let trimmed_home = home.trim_end_matches(&['/', '\\'][..]);
    if path == trimmed_home || path == home {
        return "~".to_string();
    }
    if let Some(rest) = path.strip_prefix(trimmed_home) {
        if rest.starts_with('/') || rest.starts_with('\\') {
            return format!("~{rest}");
        }
    }
    path.to_string()
}

pub fn create_workspace_views(store: &WorkspacesStore) -> WorkspaceViewsSnapshot {
    use_workspace_views(store)
}

pub fn first_available_workspace_id(
    snapshot: &WorkspaceViewsSnapshot,
    excluded_ids: Option<&HashSet<String>>,
) -> Option<String> {
    snapshot
        .workspaces_view
        .iter()
        .find(|w| {
            !excluded_ids.is_some_and(|ex| ex.contains(&w.id))
                && snapshot.visible_workspace_ids.contains(&w.id)
        })
        .map(|w| w.id.clone())
}

pub fn default_create_host_id(
    current_host_id: Option<&str>,
    usable_hosts: &[(String, bool)],
    workspace_count: usize,
) -> Option<String> {
    if let Some(cur) = current_host_id {
        if usable_hosts.iter().any(|(id, _)| id == cur) {
            return Some(cur.to_string());
        }
    }
    if workspace_count == 0 && usable_hosts.len() == 1 && usable_hosts[0].1 {
        return Some(usable_hosts[0].0.clone());
    }
    None
}

pub fn remove_workspace_message(
    workspace_kind: Option<&str>,
    host_id: Option<&str>,
    host_unavailable: bool,
) -> &'static str {
    if host_id.is_some() {
        if host_unavailable {
            "workspace.removeWorkspaceConfirmHostOffline"
        } else {
            "workspace.removeWorkspaceConfirmHost"
        }
    } else if workspace_kind == Some("managed") {
        "workspace.removeWorkspaceConfirmProject"
    } else {
        "workspace.removeWorkspaceConfirmDir"
    }
}

pub fn use_workspace_views(store: &WorkspacesStore) -> WorkspaceViewsSnapshot {
    let workspaces_view = store.workspacesView();
    let workspace_by_id = store.workspaceById();
    let visible_workspace_ids = store.visibleWorkspaceIds();
    let visible_workspaces: Vec<WorkspaceView> = workspaces_view
        .iter()
        .filter(|workspace| visible_workspace_ids.contains(&workspace.id))
        .cloned()
        .collect();
    WorkspaceViewsSnapshot {
        workspaces_view,
        merged_workspaces: store.mergedWorkspaces(),
        workspace_recency_keys: store.workspaceRecencyKeys(),
        visible_workspace_ids,
        workspace_by_id,
        visible_workspaces,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::stores::workspaces::WorkspacePreferences;
    use crate::packages::app_core::src::lib::safe_storage::StringStorage;

    #[derive(Default)]
    struct MemStore;
    impl StringStorage for MemStore {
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
    fn snapshots_empty_store() {
        let store = WorkspacesStore::with_default_seams(WorkspacePreferences::new(Box::new(MemStore)));
        let snapshot = use_workspace_views(&store);
        assert!(snapshot.workspaces_view.is_empty());
        assert!(snapshot.visible_workspace_ids.is_empty());
        assert!(snapshot.workspace_by_id.is_empty());
        assert!(snapshot.active_workspace(None).is_none());
        assert!(!snapshot.is_workspace_visible("missing"));
        assert!(snapshot.visible_workspaces.is_empty());
    }
}
