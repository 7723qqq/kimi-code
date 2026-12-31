//! Port of `packages/app-client/src/composables/useWorkspaceLifecycle.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, HashSet};

use crate::packages::app_core::src::api::types::{AppSession, AppWorkspace};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceLifecycle.ts";
pub const TS_LINES: usize = 137;

pub const TS_FUNCTIONS: &[&str] = &["useWorkspaceLifecycle"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostSelection {
    pub session_affected: bool,
    pub workspace_affected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceLifecycleSummary {
    pub cleared_trust_for: Vec<String>,
    pub removed_entries_for: Vec<String>,
    pub migrated_active: bool,
    pub left_to_draft: bool,
    pub removed_workspaces: Vec<String>,
}

pub fn host_workspace_ids(workspaces: &[AppWorkspace], host_ids: &HashSet<String>) -> Vec<String> {
    workspaces
        .iter()
        .filter(|workspace| !workspace.hostId.is_empty() && host_ids.contains(&workspace.hostId))
        .map(|workspace| workspace.id.clone())
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn inspect_host_selection(
    active_session: Option<&AppSession>,
    workspaces: &[AppWorkspace],
    stored_active_workspace_id: Option<&str>,
    host_set: &HashSet<String>,
    affected_workspace_ids: &HashSet<String>,
    workspace_id_for_session: &mut dyn FnMut(&AppSession) -> String,
) -> HostSelection {
    let session_ws_id = active_session.map(|session| {
        if !session.workspaceId.is_empty() {
            Some(session.workspaceId.clone())
        } else if !session.cwd.is_empty() {
            Some(workspace_id_for_session(session))
        } else {
            None
        }
    }).flatten();
    let session_host_id = active_session.and_then(|session| {
        if !session.hostId.is_empty() {
            Some(session.hostId.clone())
        } else {
            session_ws_id.as_ref().and_then(|ws_id| {
                workspaces
                    .iter()
                    .find(|workspace| &workspace.id == ws_id)
                    .and_then(|workspace| (!workspace.hostId.is_empty()).then(|| workspace.hostId.clone()))
            })
        }
    });
    let stored_host_id = stored_active_workspace_id.and_then(|stored| {
        workspaces
            .iter()
            .find(|workspace| workspace.id == stored)
            .and_then(|workspace| (!workspace.hostId.is_empty()).then(|| workspace.hostId.clone()))
    });
    HostSelection {
        session_affected: session_host_id.as_deref().is_some_and(|host| host_set.contains(host))
            || session_ws_id
                .as_deref()
                .is_some_and(|ws| affected_workspace_ids.contains(ws)),
        workspace_affected: stored_host_id.as_deref().is_some_and(|host| host_set.contains(host))
            || stored_active_workspace_id
                .is_some_and(|stored| affected_workspace_ids.contains(stored)),
    }
}

pub fn apply_host_selection_exit(
    selection: HostSelection,
    excluded_workspace_ids: &HashSet<String>,
    migrate_active_workspace: &mut dyn FnMut(&HashSet<String>),
    leave_to_draft: &mut dyn FnMut(),
) {
    if selection.workspace_affected {
        migrate_active_workspace(excluded_workspace_ids);
    }
    if selection.session_affected || selection.workspace_affected {
        leave_to_draft();
    }
}

pub fn is_stored_active_workspace(stored_active_workspace_id: Option<&str>, id: &str, root: &str) -> bool {
    stored_active_workspace_id.is_some_and(|stored| stored == id || stored == root)
}

fn active_session<'a>(sessions: &'a [AppSession], active_id: Option<&str>) -> Option<&'a AppSession> {
    let id = active_id?;
    sessions.iter().find(|s| s.id == id)
}

pub fn apply_workspace_event(
    workspaces: &mut BTreeMap<String, AppWorkspace>,
    event_kind: &str,
    workspace: Option<AppWorkspace>,
    workspace_id: Option<&str>,
    root: Option<&str>,
    stored_active_workspace_id: Option<&str>,
    migrate_active_workspace: &mut dyn FnMut(),
    leave_to_draft: &mut dyn FnMut(),
) -> bool {
    merge_workspace_event(
        workspaces,
        event_kind,
        workspace,
        workspace_id,
        root,
        stored_active_workspace_id,
        migrate_active_workspace,
        leave_to_draft,
    )
}

pub fn merge_workspace_event(
    workspaces: &mut BTreeMap<String, AppWorkspace>,
    event_kind: &str,
    workspace: Option<AppWorkspace>,
    workspace_id: Option<&str>,
    root: Option<&str>,
    stored_active_workspace_id: Option<&str>,
    migrate_active_workspace: &mut dyn FnMut(),
    leave_to_draft: &mut dyn FnMut(),
) -> bool {
    match event_kind {
        "workspaceCreated" | "workspaceUpdated" => {
            if let Some(workspace) = workspace {
                workspaces.insert(workspace.id.clone(), workspace);
            }
            false
        }
        "workspaceDeleted" => {
            let Some(workspace_id) = workspace_id else { return false };
            let root = workspaces
                .get(workspace_id)
                .map(|workspace| workspace.root.clone())
                .or_else(|| root.map(str::to_string))
                .unwrap_or_default();
            workspaces.remove(workspace_id);
            if is_stored_active_workspace(stored_active_workspace_id, workspace_id, &root) {
                migrate_active_workspace();
                leave_to_draft();
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

/// `migrateActiveWorkspaceAfterRemoval(removedIds)`.
pub fn migrate_active_workspace_after_removal(
    removed_ids: &HashSet<String>,
    active_workspace_id: &mut Option<String>,
    remaining: &[AppWorkspace],
) -> bool {
    let needs_migration = active_workspace_id
        .as_deref()
        .is_some_and(|id| removed_ids.contains(id));
    if !needs_migration {
        return false;
    }
    *active_workspace_id = remaining.first().map(|w| w.id.clone());
    true
}

/// `removeHostWorkspaces(hostIds, workspaces)`.
pub fn remove_host_workspaces(host_ids: &HashSet<String>, workspaces: &mut Vec<AppWorkspace>) -> usize {
    let before = workspaces.len();
    workspaces.retain(|w| !host_ids.contains(&w.hostId));
    before.saturating_sub(workspaces.len())
}

/// `handleUnavailableHosts(hostIds)`.
pub fn handle_unavailable_hosts(
    host_ids: &HashSet<String>,
    workspaces: &mut Vec<AppWorkspace>,
    active_workspace_id: &mut Option<String>,
) -> bool {
    let removed_ids: HashSet<String> = workspaces
        .iter()
        .filter(|w| host_ids.contains(&w.hostId))
        .map(|w| w.id.clone())
        .collect();
    if removed_ids.is_empty() {
        return false;
    }
    remove_host_workspaces(host_ids, workspaces);
    migrate_active_workspace_after_removal(&removed_ids, active_workspace_id, workspaces)
}

/// `deleteWorkspace(id)`.
pub fn delete_workspace(
    id: &str,
    unpin: &mut dyn FnMut(&str),
    remove: &mut dyn FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    unpin(id);
    let result = remove(id);
    unpin(id);
    result
}

pub fn use_workspace_lifecycle() -> WorkspaceLifecycleSummary {
    WorkspaceLifecycleSummary::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(id: &str, host: Option<&str>) -> AppWorkspace {
        AppWorkspace { id: id.into(), root: format!("/{id}"), hostId: host.unwrap_or("").to_string(), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn lists_and_inspects_host_selection() {
        let workspaces = vec![workspace("w1", Some("h1")), workspace("w2", Some("h2")), workspace("w3", None)];
        let mut host_set = HashSet::new();
        host_set.insert("h1".to_string());
        assert_eq!(host_workspace_ids(&workspaces, &host_set), vec!["w1"]);
        let affected: HashSet<String> = ["w1".to_string()].into_iter().collect();
        let mut ws_for_session = |session: &AppSession| session.workspaceId.clone();
        let session = AppSession { id: "s1".into(), workspaceId: "w1".into(), ..Default::default() };
        let selection = inspect_host_selection(Some(&session), &workspaces, Some("w1"), &host_set, &affected, &mut ws_for_session);
        assert!(selection.session_affected);
        assert!(selection.workspace_affected);
        let stored_host_only = inspect_host_selection(None, &workspaces, Some("w2"), &host_set, &affected, &mut ws_for_session);
        assert!(!stored_host_only.workspace_affected);
        let stored_by_root = is_stored_active_workspace(Some("/legacy"), "w1", "/legacy");
        assert!(stored_by_root);
        assert!(!is_stored_active_workspace(None, "w1", "/legacy"));
    }

    #[core::prelude::v1::test]
    fn applies_exit_and_workspace_events() {
        let affected: HashSet<String> = ["w1".to_string()].into_iter().collect();
        let migrated = std::cell::RefCell::new(Vec::new());
        let left = std::cell::Cell::new(0);
        {
            let mut migrate = |excluded: &HashSet<String>| migrated.borrow_mut().push(excluded.len());
            let mut leave = || left.set(left.get() + 1);
            apply_host_selection_exit(
                HostSelection { session_affected: false, workspace_affected: true },
                &affected,
                &mut migrate,
                &mut leave,
            );
            apply_host_selection_exit(HostSelection::default(), &affected, &mut migrate, &mut leave);
        }
        assert_eq!(*migrated.borrow(), vec![1]);
        assert_eq!(left.get(), 1);

        let mut map = BTreeMap::new();
        map.insert("w1".to_string(), workspace("w1", None));
        let left_flag = std::cell::Cell::new(0);
        let mut migrate = || {};
        let mut leave = || left_flag.set(left_flag.get() + 1);
        assert!(!merge_workspace_event(&mut map, "workspaceCreated", Some(workspace("w2", None)), None, None, None, &mut migrate, &mut leave));
        assert_eq!(map.len(), 2);
        assert!(merge_workspace_event(&mut map, "workspaceDeleted", None, Some("w1"), Some("/w1"), Some("w1"), &mut migrate, &mut leave));
        assert_eq!(left_flag.get(), 1);
        assert_eq!(map.len(), 1);
        assert!(!merge_workspace_event(&mut map, "workspaceDeleted", None, Some("w2"), None, Some("other"), &mut migrate, &mut leave));
        assert_eq!(left_flag.get(), 1);
    }
}
