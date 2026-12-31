//! Port of `packages/app-client/src/composables/useHostWorkspaceRefresh.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useHostWorkspaceRefresh.ts";
pub const TS_LINES: usize = 66;

pub const TS_FUNCTIONS: &[&str] = &["useHostWorkspaceRefresh"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostWorkspace {
    pub id: String,
    pub host_id: Option<String>,
    pub root: String,
}

pub fn host_sessions_to_load(workspaces: &[HostWorkspace], host_id: &str) -> Vec<String> {
    workspaces
        .iter()
        .filter(|workspace| workspace.host_id.as_deref() == Some(host_id))
        .map(|workspace| workspace.id.clone())
        .collect()
}

pub fn should_load_host_models(host_id: &str, visible_host_id: Option<&str>, host_status: Option<&str>) -> bool {
    Some(host_id) == visible_host_id && host_status == Some("ready")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActiveHostWorkspaceRefreshPlan {
    pub observe_workspace: Option<String>,
    pub refresh_skills: bool,
    pub git_status_session: Option<String>,
    pub refresh_file_tree_key: Option<String>,
}

pub struct ActiveHostWorkspaceRefreshInput<'a> {
    pub host_id: &'a str,
    pub active_workspace_id: Option<&'a str>,
    pub workspaces: &'a [HostWorkspace],
    pub active_workspace_trust: Option<bool>,
    pub skills_refresh_failed: bool,
    pub active_session_id: Option<&'a str>,
    pub has_session_file_tree: bool,
    pub has_workspace_file_tree: bool,
}

pub fn refresh_active_host_workspace_plan(
    input: &ActiveHostWorkspaceRefreshInput<'_>,
) -> Option<ActiveHostWorkspaceRefreshPlan> {
    let workspace = input.workspaces.iter().find(|workspace| {
        Some(workspace.id.as_str()) == input.active_workspace_id
            && workspace.host_id.as_deref() == Some(input.host_id)
    })?;
    let mut plan = ActiveHostWorkspaceRefreshPlan::default();
    if input.active_workspace_trust.is_none() {
        plan.observe_workspace = Some(workspace.id.clone());
    }
    plan.refresh_skills = input.skills_refresh_failed;
    match input.active_session_id {
        Some(session_id) => {
            plan.git_status_session = Some(session_id.to_string());
            if input.has_session_file_tree {
                plan.refresh_file_tree_key = Some(session_id.to_string());
            }
        }
        None => {
            if input.has_workspace_file_tree {
                plan.refresh_file_tree_key = Some(format!("workspace:{}", workspace.root));
            }
        }
    }
    Some(plan)
}

/// `loadHostSessions(workspaces, hostId)`.
pub fn load_host_sessions(
    workspaces: &[HostWorkspace],
    host_id: &str,
    load_workspace_sessions: &mut dyn FnMut(&str),
) -> Vec<String> {
    let ids = host_sessions_to_load(workspaces, host_id);
    for id in &ids {
        load_workspace_sessions(id);
    }
    ids
}

/// `loadActiveHostModels(hostId, activeHostId, hostStatus)`.
pub fn load_active_host_models(
    host_id: &str,
    active_host_id: Option<&str>,
    host_status: Option<&str>,
    load_models: &mut dyn FnMut(&str),
) -> bool {
    if !should_load_host_models(host_id, active_host_id, host_status) {
        return false;
    }
    load_models(host_id);
    true
}

/// `observeActiveHostModels(activeHostId, hostStatus)`.
pub fn observe_active_host_models(
    active_host_id: Option<&str>,
    host_status: Option<&str>,
    load_models: &mut dyn FnMut(&str),
) -> bool {
    let Some(host_id) = active_host_id else { return false };
    load_active_host_models(host_id, active_host_id, host_status, load_models)
}

pub fn use_host_workspace_refresh() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn lists_host_workspaces_and_checks_model_loading() {
        let workspaces = vec![
            HostWorkspace { id: "w1".into(), host_id: Some("h1".into()), root: "/a".into() },
            HostWorkspace { id: "w2".into(), host_id: None, root: "/b".into() },
            HostWorkspace { id: "w3".into(), host_id: Some("h1".into()), root: "/c".into() },
        ];
        assert_eq!(host_sessions_to_load(&workspaces, "h1"), vec!["w1", "w3"]);
        assert!(host_sessions_to_load(&workspaces, "h2").is_empty());
        assert!(should_load_host_models("h1", Some("h1"), Some("ready")));
        assert!(!should_load_host_models("h1", Some("h2"), Some("ready")));
        assert!(!should_load_host_models("h1", Some("h1"), Some("unavailable")));
    }

    #[core::prelude::v1::test]
    fn builds_refresh_plan_for_session_and_workspace_trees() {
        let workspaces = vec![HostWorkspace { id: "w1".into(), host_id: Some("h1".into()), root: "/repo".into() }];
        let with_session = refresh_active_host_workspace_plan(&ActiveHostWorkspaceRefreshInput {
            host_id: "h1",
            active_workspace_id: Some("w1"),
            workspaces: &workspaces,
            active_workspace_trust: None,
            skills_refresh_failed: true,
            active_session_id: Some("s1"),
            has_session_file_tree: true,
            has_workspace_file_tree: false,
        })
        .unwrap();
        assert_eq!(with_session.observe_workspace.as_deref(), Some("w1"));
        assert!(with_session.refresh_skills);
        assert_eq!(with_session.git_status_session.as_deref(), Some("s1"));
        assert_eq!(with_session.refresh_file_tree_key.as_deref(), Some("s1"));

        let draft = refresh_active_host_workspace_plan(&ActiveHostWorkspaceRefreshInput {
            host_id: "h1",
            active_workspace_id: Some("w1"),
            workspaces: &workspaces,
            active_workspace_trust: Some(true),
            skills_refresh_failed: false,
            active_session_id: None,
            has_session_file_tree: false,
            has_workspace_file_tree: true,
        })
        .unwrap();
        assert_eq!(draft.observe_workspace, None);
        assert!(!draft.refresh_skills);
        assert_eq!(draft.git_status_session, None);
        assert_eq!(draft.refresh_file_tree_key.as_deref(), Some("workspace:/repo"));

        assert!(refresh_active_host_workspace_plan(&ActiveHostWorkspaceRefreshInput {
            host_id: "h2",
            active_workspace_id: Some("w1"),
            workspaces: &workspaces,
            active_workspace_trust: None,
            skills_refresh_failed: false,
            active_session_id: None,
            has_session_file_tree: false,
            has_workspace_file_tree: false,
        }).is_none());
    }
}
