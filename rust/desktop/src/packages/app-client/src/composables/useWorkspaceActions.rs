//! Port of `packages/app-client/src/composables/useWorkspaceActions.ts`.
//!
//! The TS composable talks to Pinia stores and the daemon API. Rust keeps the
//! pure helpers: root-change detection, the duplicate-directory error message,
//! idempotency payloads, additional-dir telemetry and the name-override rescue.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

use crate::packages::app_core::src::api::errors::DaemonApiError;
use crate::packages::app_core::src::api::types::AppWorkspace;
use crate::packages::app_core::src::lib::workspace_path_input::normalize_ws_key as workspace_root_key;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceActions.ts";
pub const TS_LINES: usize = 235;

pub const TS_FUNCTIONS: &[&str] = &["useWorkspaceActions"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WorkspaceSaveInput", "interface"),
    ("WorkspaceCreateInput", "interface"),
    ("UseWorkspaceActionsOptions", "interface"),
    ("useWorkspaceActions", "function"),
];

pub const WORKSPACE_NOT_FOUND_CODE: i64 = 40410;
pub const WORKSPACE_DUPLICATE_DIR_CODE: i64 = 40006;

/// `workspaceRootsChanged`: a new workspace, or a different root, host or
/// ordered additional dirs.
pub fn workspace_roots_changed(previous: Option<&AppWorkspace>, next: &AppWorkspace) -> bool {
    let Some(previous) = previous else {
        return true;
    };
    previous.root != next.root
        || previous.hostId != next.hostId
        || previous.additionalDirs.len() != next.additionalDirs.len()
        || previous
            .additionalDirs
            .iter()
            .zip(next.additionalDirs.iter())
            .any(|(a, b)| a != b)
}

/// `workspaceErrorMessage`: only 40006 with a `details[0].directory` produces
/// the duplicate-directory message.
pub fn workspace_error_message(
    translate: impl Fn(&str, Option<&Value>) -> String,
    error: Option<&DaemonApiError>,
) -> Option<String> {
    let error = error?;
    if error.code != Some(WORKSPACE_DUPLICATE_DIR_CODE) {
        return None;
    }
    let details = error.details.as_ref()?.as_array()?;
    let directory = details.first()?.get("directory")?.as_str()?;
    if directory.is_empty() {
        return None;
    }
    Some(translate("workspace.dialog.duplicateDir", Some(&json!({ "directory": directory }))))
}

/// `createAttemptKey(JSON.stringify({ paths: [root], name: null }))` for the
/// single-path add.
pub fn add_workspace_attempt_payload(root: &str) -> String {
    format!("{{\"paths\":{},\"name\":null}}", serde_json::to_string(&[root]).unwrap_or_else(|_| "[]".to_string()))
}

/// `createAttemptKey(JSON.stringify({ paths, name, hostId }))` for creation.
pub fn create_workspace_attempt_payload(paths: &[String], name: Option<&str>, host_id: Option<&str>) -> String {
    format!(
        "{{\"paths\":{},\"name\":{},\"hostId\":{}}}",
        serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_string()),
        serde_json::to_string(&name).unwrap_or_else(|_| "null".to_string()),
        serde_json::to_string(&host_id).unwrap_or_else(|_| "null".to_string()),
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirTelemetry {
    pub added: Vec<&'static str>,
    pub removed: Vec<&'static str>,
}

/// `workspace_dir_added` / `workspace_dir_removed` sources when additional
/// dirs were saved: new dirs are attributed to project config when listed
/// there, otherwise the registry.
pub fn workspace_dir_telemetry(
    previous_dirs: &[String],
    next_dirs: &[String],
    project_config_dirs: &[String],
) -> DirTelemetry {
    let ordered_keys = |dirs: &[String]| -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for dir in dirs {
            let key = workspace_root_key(dir);
            if seen.insert(key.clone()) {
                out.push(key);
            }
        }
        out
    };
    let previous_keys = ordered_keys(previous_dirs);
    let next_keys = ordered_keys(next_dirs);
    let previous: std::collections::HashSet<&String> = previous_keys.iter().collect();
    let next: std::collections::HashSet<&String> = next_keys.iter().collect();
    let project: std::collections::HashSet<String> = project_config_dirs.iter().map(|dir| workspace_root_key(dir)).collect();
    let mut telemetry = DirTelemetry::default();
    for dir in &next_keys {
        if !previous.contains(dir) {
            telemetry.added.push(if project.contains(dir) { "project-config" } else { "registry" });
        }
    }
    for dir in &previous_keys {
        if !next.contains(dir) {
            telemetry.removed.push("registry");
        }
    }
    telemetry
}

/// `saveWorkspace` rescue: an unregistered workspace that only renames and
/// hits 40410 keeps a local name override instead of failing.
pub fn should_override_name(
    additional_dirs_undefined: bool,
    name: Option<&str>,
    registered: bool,
    error: Option<&DaemonApiError>,
) -> bool {
    additional_dirs_undefined && name.is_some() && registered && error.and_then(|error| error.code) == Some(WORKSPACE_NOT_FOUND_CODE)
}

/// `resolveWorktreeProject` outcome before any dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeResolution {
    /// Known local project, no lookup API, lookup failed, or same root.
    Proceed,
    /// A different project owns the worktree: ask the user.
    Prompt,
}

pub fn worktree_resolution(
    already_known_local: bool,
    has_lookup_api: bool,
    lookup_failed: bool,
    lookup_workspace_root: Option<&str>,
    root: &str,
) -> WorktreeResolution {
    if already_known_local || !has_lookup_api || lookup_failed {
        return WorktreeResolution::Proceed;
    }
    match lookup_workspace_root {
        None => WorktreeResolution::Proceed,
        Some(existing_root) => {
            if workspace_root_key(existing_root) == workspace_root_key(root) {
                WorktreeResolution::Proceed
            } else {
                WorktreeResolution::Prompt
            }
        }
    }
}

/// The three choices from the worktree-project prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreePromptChoice {
    Create,
    Switch,
    Dismiss,
}

/// What the caller does with the choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreePromptOutcome {
    Proceed,
    Cancelled,
    Switched,
}

pub fn worktree_prompt_outcome(choice: WorktreePromptChoice) -> WorktreePromptOutcome {
    match choice {
        WorktreePromptChoice::Create => WorktreePromptOutcome::Proceed,
        WorktreePromptChoice::Dismiss => WorktreePromptOutcome::Cancelled,
        WorktreePromptChoice::Switch => WorktreePromptOutcome::Switched,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(id: &str, root: &str, host: &str, dirs: &[&str]) -> AppWorkspace {
        AppWorkspace {
            id: id.to_string(),
            root: root.to_string(),
            hostId: host.to_string(),
            additionalDirs: dirs.iter().map(|dir| dir.to_string()).collect(),
            ..Default::default()
        }
    }

    fn api_error(code: i64, details: Option<Value>) -> DaemonApiError {
        DaemonApiError { code: Some(code), message: "x".into(), request_id: "r".into(), details, timestamp: None, duration_ms: None }
    }

    #[core::prelude::v1::test]
    fn detects_root_changes() {
        let previous = workspace("w1", "/repo", "", &["/a", "/b"]);
        assert!(workspace_roots_changed(None, &previous));
        assert!(!workspace_roots_changed(Some(&previous), &previous.clone()));
        assert!(workspace_roots_changed(Some(&previous), &workspace("w1", "/repo2", "", &["/a", "/b"])));
        assert!(workspace_roots_changed(Some(&previous), &workspace("w1", "/repo", "h1", &["/a", "/b"])));
        assert!(workspace_roots_changed(Some(&previous), &workspace("w1", "/repo", "", &["/a"])));
        assert!(workspace_roots_changed(Some(&previous), &workspace("w1", "/repo", "", &["/b", "/a"])));
    }

    #[core::prelude::v1::test]
    fn formats_only_duplicate_dir_errors() {
        let translate = |key: &str, params: Option<&Value>| {
            let dir = params.and_then(|p| p.get("directory")).and_then(Value::as_str).unwrap_or("");
            format!("{key}:{dir}")
        };
        let duplicate = api_error(WORKSPACE_DUPLICATE_DIR_CODE, Some(json!([{ "directory": "/repo" }])));
        assert_eq!(workspace_error_message(translate, Some(&duplicate)), Some("workspace.dialog.duplicateDir:/repo".to_string()));
        let other = api_error(WORKSPACE_NOT_FOUND_CODE, Some(json!([{ "directory": "/repo" }])));
        assert_eq!(workspace_error_message(translate, Some(&other)), None);
        let no_details = api_error(WORKSPACE_DUPLICATE_DIR_CODE, None);
        assert_eq!(workspace_error_message(translate, Some(&no_details)), None);
        let empty_dir = api_error(WORKSPACE_DUPLICATE_DIR_CODE, Some(json!([{ "directory": "" }])));
        assert_eq!(workspace_error_message(translate, Some(&empty_dir)), None);
        assert_eq!(workspace_error_message(translate, None), None);
    }

    #[core::prelude::v1::test]
    fn builds_attempt_payloads() {
        assert_eq!(add_workspace_attempt_payload("/repo"), "{\"paths\":[\"/repo\"],\"name\":null}");
        let paths = vec!["/repo".to_string(), "/other".to_string()];
        assert_eq!(
            create_workspace_attempt_payload(&paths, Some("N"), None),
            "{\"paths\":[\"/repo\",\"/other\"],\"name\":\"N\",\"hostId\":null}"
        );
    }

    #[core::prelude::v1::test]
    fn attributes_dir_telemetry() {
        let telemetry = workspace_dir_telemetry(&["/a".to_string()], &["/a".to_string(), "/b".to_string(), "/c".to_string()], &["/c".to_string()]);
        assert_eq!(telemetry.added, vec!["registry", "project-config"]);
        assert!(telemetry.removed.is_empty());
        let removed = workspace_dir_telemetry(&["/a".to_string(), "/b".to_string()], &["/a".to_string()], &[]);
        assert_eq!(removed.removed, vec!["registry"]);
        assert!(removed.added.is_empty());
    }

    #[core::prelude::v1::test]
    fn rescues_unregistered_renames_and_resolves_worktrees() {
        let not_found = api_error(WORKSPACE_NOT_FOUND_CODE, None);
        assert!(should_override_name(true, Some("N"), true, Some(&not_found)));
        assert!(!should_override_name(false, Some("N"), true, Some(&not_found)));
        assert!(!should_override_name(true, None, true, Some(&not_found)));
        assert!(!should_override_name(true, Some("N"), false, Some(&not_found)));
        assert!(!should_override_name(true, Some("N"), true, Some(&api_error(500, None))));

        assert_eq!(worktree_resolution(true, true, false, Some("/other"), "/repo"), WorktreeResolution::Proceed);
        assert_eq!(worktree_resolution(false, false, false, Some("/other"), "/repo"), WorktreeResolution::Proceed);
        assert_eq!(worktree_resolution(false, true, true, Some("/other"), "/repo"), WorktreeResolution::Proceed);
        assert_eq!(worktree_resolution(false, true, false, None, "/repo"), WorktreeResolution::Proceed);
        assert_eq!(worktree_resolution(false, true, false, Some("/repo/"), "/repo"), WorktreeResolution::Proceed);
        assert_eq!(worktree_resolution(false, true, false, Some("/other"), "/repo"), WorktreeResolution::Prompt);
        assert_eq!(worktree_prompt_outcome(WorktreePromptChoice::Create), WorktreePromptOutcome::Proceed);
        assert_eq!(worktree_prompt_outcome(WorktreePromptChoice::Dismiss), WorktreePromptOutcome::Cancelled);
        assert_eq!(worktree_prompt_outcome(WorktreePromptChoice::Switch), WorktreePromptOutcome::Switched);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceSaveInput {
    pub id: String,
    pub name: Option<String>,
    pub additional_dirs: Option<Vec<String>>,
    pub primary: Option<String>,
    pub project_config_dirs: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceCreateInput {
    pub paths: Vec<String>,
    pub name: Option<String>,
    pub host_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeLookupResult {
    pub workspace: Option<AppWorkspace>,
    pub session_count: usize,
    pub branch: Option<String>,
}

pub trait WorkspaceActionsHost {
    fn merged_workspaces(&self) -> Vec<AppWorkspace>;
    fn workspaces(&self) -> Vec<AppWorkspace>;
    fn workspace_name_by_id(&self, id: &str) -> Option<String>;
    fn has_lookup_worktree(&self) -> bool;
    fn lookup_worktree(&mut self, path: &str) -> Result<Option<WorktreeLookupResult>, DaemonApiError>;
    fn ask_existing_worktree_project(
        &mut self,
        project: &str,
        session_count: usize,
        branch: Option<&str>,
    ) -> WorktreePromptChoice;
    fn upsert_workspace_preserve_order(&mut self, ws: &AppWorkspace);
    fn open_workspace_draft(&mut self, workspace_id: &str);
    fn toast_switched_to_project(&mut self, project: &str);
    fn set_add_workspace_cancelled(&mut self, cancelled: bool);
    fn create_attempt_key(&mut self, payload: &str) -> String;
    fn reset_create_workspace_attempt(&mut self);
    fn add_workspace(
        &mut self,
        root: &str,
        name: Option<&str>,
        additional_dirs: Option<&[String]>,
        idempotency_key: &str,
        host_id: Option<&str>,
    ) -> Result<AppWorkspace, DaemonApiError>;
    fn set_workspace_primary_api(
        &mut self,
        id: &str,
        path: &str,
    ) -> Result<AppWorkspace, DaemonApiError>;
    fn update_workspace_api(
        &mut self,
        id: &str,
        name: Option<&str>,
        additional_dirs: Option<&[String]>,
    ) -> Result<AppWorkspace, DaemonApiError>;
    fn forget_workspace_name_override(&mut self, id: &str);
    fn override_workspace_name(&mut self, id: &str, name: &str);
    fn refresh_workspace_skills(&mut self, next: &AppWorkspace, previous: Option<&AppWorkspace>);
    fn track(&mut self, event: &str, payload: Value);
    fn push_operation_failure(&mut self, operation: &str, err: &DaemonApiError, message: Option<&str>);
    fn log_warn(&mut self, msg: &str);
    fn translate(&self, key: &str, params: Option<&Value>) -> String;
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorktreeProjectResolution {
    Proceed,
    Cancelled,
    Existing(AppWorkspace),
}

#[derive(Clone, Debug, Default)]
pub struct WorkspaceActionsController;

impl WorkspaceActionsController {
    pub fn resolve_worktree_project(
        &self,
        host: &mut dyn WorkspaceActionsHost,
        root: &str,
    ) -> WorktreeProjectResolution {
        let root_key = workspace_root_key(root);
        let already_known_local = host
            .merged_workspaces()
            .iter()
            .any(|ws| ws.hostId.is_empty() && workspace_root_key(&ws.root) == root_key);
        let has_lookup = host.has_lookup_worktree();
        if already_known_local || !has_lookup {
            return WorktreeProjectResolution::Proceed;
        }
        let lookup = match host.lookup_worktree(root) {
            Ok(Some(found)) => found,
            Ok(None) | Err(_) => return WorktreeProjectResolution::Proceed,
        };
        let Some(existing) = lookup.workspace else {
            return WorktreeProjectResolution::Proceed;
        };
        if worktree_resolution(false, true, false, Some(&existing.root), root)
            == WorktreeResolution::Proceed
        {
            return WorktreeProjectResolution::Proceed;
        }
        let project = host
            .workspace_name_by_id(&existing.id)
            .unwrap_or_else(|| existing.name.clone());
        let choice = host.ask_existing_worktree_project(
            &project,
            lookup.session_count,
            lookup.branch.as_deref(),
        );
        match worktree_prompt_outcome(choice) {
            WorktreePromptOutcome::Proceed => WorktreeProjectResolution::Proceed,
            WorktreePromptOutcome::Cancelled => WorktreeProjectResolution::Cancelled,
            WorktreePromptOutcome::Switched => {
                host.upsert_workspace_preserve_order(&existing);
                host.open_workspace_draft(&existing.id);
                let final_name = host
                    .workspace_name_by_id(&existing.id)
                    .unwrap_or(project);
                host.toast_switched_to_project(&final_name);
                WorktreeProjectResolution::Existing(existing)
            }
        }
    }

    pub fn add_workspace_by_path(
        &self,
        host: &mut dyn WorkspaceActionsHost,
        root: &str,
    ) -> bool {
        let trimmed = root
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .trim()
            .to_string();
        if trimmed.is_empty() {
            return false;
        }
        host.set_add_workspace_cancelled(false);
        match self.resolve_worktree_project(host, &trimmed) {
            WorktreeProjectResolution::Cancelled => {
                host.set_add_workspace_cancelled(true);
                return false;
            }
            WorktreeProjectResolution::Existing(_) => return true,
            WorktreeProjectResolution::Proceed => {}
        }
        let key = host.create_attempt_key(&add_workspace_attempt_payload(&trimmed));
        match host.add_workspace(&trimmed, None, None, &key, None) {
            Ok(ws) => {
                host.upsert_workspace_preserve_order(&ws);
                host.open_workspace_draft(&ws.id);
                host.reset_create_workspace_attempt();
                true
            }
            Err(err) => {
                host.log_warn(&format!("addWorkspaceByPath failed for {trimmed}: {}", err.message));
                false
            }
        }
    }

    pub fn create_workspace(
        &self,
        host: &mut dyn WorkspaceActionsHost,
        input: &WorkspaceCreateInput,
    ) -> Option<AppWorkspace> {
        let root = input.paths.first()?;
        if input.host_id.is_none() {
            match self.resolve_worktree_project(host, root) {
                WorktreeProjectResolution::Cancelled => return None,
                WorktreeProjectResolution::Existing(ws) => return Some(ws),
                WorktreeProjectResolution::Proceed => {}
            }
        }
        let key = host.create_attempt_key(&create_workspace_attempt_payload(
            &input.paths,
            input.name.as_deref(),
            input.host_id.as_deref(),
        ));
        let extra = if input.paths.len() > 1 {
            Some(&input.paths[1..])
        } else {
            None
        };
        match host.add_workspace(
            root,
            input.name.as_deref(),
            extra,
            &key,
            input.host_id.as_deref(),
        ) {
            Ok(ws) => {
                host.upsert_workspace_preserve_order(&ws);
                host.track(
                    "workspace_created",
                    json!({ "roots_count": 1 + ws.additionalDirs.len() }),
                );
                host.open_workspace_draft(&ws.id);
                host.reset_create_workspace_attempt();
                Some(ws)
            }
            Err(err) => {
                let msg = workspace_error_message(|k, p| host.translate(k, p), Some(&err));
                host.push_operation_failure("createWorkspace", &err, msg.as_deref());
                None
            }
        }
    }

    pub fn set_workspace_primary(
        &self,
        host: &mut dyn WorkspaceActionsHost,
        id: &str,
        path: &str,
    ) -> bool {
        let previous = host.workspaces().into_iter().find(|w| w.id == id);
        match host.set_workspace_primary_api(id, path) {
            Ok(ws) => {
                host.upsert_workspace_preserve_order(&ws);
                if workspace_roots_changed(previous.as_ref(), &ws) {
                    host.refresh_workspace_skills(&ws, previous.as_ref());
                }
                true
            }
            Err(err) => {
                host.push_operation_failure("setWorkspacePrimary", &err, None);
                false
            }
        }
    }

    pub fn save_workspace(
        &self,
        host: &mut dyn WorkspaceActionsHost,
        input: &WorkspaceSaveInput,
    ) -> bool {
        let list = host.workspaces();
        let current = list.iter().find(|w| w.id == input.id).cloned();
        if let (Some(primary), Some(cur)) = (&input.primary, &current) {
            let primary_key = workspace_root_key(primary);
            if primary_key != workspace_root_key(&cur.root) {
                if !cur
                    .additionalDirs
                    .iter()
                    .any(|dir| workspace_root_key(dir) == primary_key)
                {
                    let mut next_dirs = cur.additionalDirs.clone();
                    next_dirs.push(primary.clone());
                    let nested = WorkspaceSaveInput {
                        id: input.id.clone(),
                        name: None,
                        additional_dirs: Some(next_dirs),
                        primary: None,
                        project_config_dirs: input.project_config_dirs.clone(),
                    };
                    if !self.save_workspace(host, &nested) {
                        return false;
                    }
                }
                if !self.set_workspace_primary(host, &input.id, primary) {
                    return false;
                }
            }
        }
        let registered = current.is_some();
        let prev_dirs = current
            .as_ref()
            .map(|w| w.additionalDirs.clone())
            .unwrap_or_default();
        let project_dirs = input.project_config_dirs.clone().unwrap_or_default();
        match host.update_workspace_api(
            &input.id,
            input.name.as_deref(),
            input.additional_dirs.as_deref(),
        ) {
            Ok(ws) => {
                host.forget_workspace_name_override(&input.id);
                host.upsert_workspace_preserve_order(&ws);
                if input.additional_dirs.is_some() {
                    let telemetry =
                        workspace_dir_telemetry(&prev_dirs, &ws.additionalDirs, &project_dirs);
                    for source in telemetry.added {
                        host.track("workspace_dir_added", json!({ "source": source }));
                    }
                    for source in telemetry.removed {
                        host.track("workspace_dir_removed", json!({ "source": source }));
                    }
                    if workspace_roots_changed(current.as_ref(), &ws) {
                        host.refresh_workspace_skills(&ws, current.as_ref());
                    }
                }
                true
            }
            Err(err) => {
                if should_override_name(
                    input.additional_dirs.is_none(),
                    input.name.as_deref(),
                    registered,
                    Some(&err),
                ) {
                    if let Some(name) = &input.name {
                        host.override_workspace_name(&input.id, name);
                        return true;
                    }
                }
                let msg = workspace_error_message(|k, p| host.translate(k, p), Some(&err));
                host.push_operation_failure("saveWorkspace", &err, msg.as_deref());
                false
            }
        }
    }

    pub fn rename_workspace(
        &self,
        host: &mut dyn WorkspaceActionsHost,
        id: &str,
        name: &str,
    ) -> bool {
        self.save_workspace(
            host,
            &WorkspaceSaveInput {
                id: id.to_string(),
                name: Some(name.to_string()),
                ..WorkspaceSaveInput::default()
            },
        )
    }
}

pub fn use_workspace_actions() -> WorkspaceActionsController {
    WorkspaceActionsController
}
