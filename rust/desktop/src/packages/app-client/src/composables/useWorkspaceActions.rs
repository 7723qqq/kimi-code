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
    json!({ "paths": [root], "name": null }).to_string()
}

/// `createAttemptKey(JSON.stringify({ paths, name, hostId }))` for creation.
pub fn create_workspace_attempt_payload(paths: &[String], name: Option<&str>, host_id: Option<&str>) -> String {
    json!({ "paths": paths, "name": name, "hostId": host_id }).to_string()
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
    let previous: std::collections::HashSet<String> = previous_dirs.iter().map(|dir| workspace_root_key(dir)).collect();
    let next: std::collections::HashSet<String> = next_dirs.iter().map(|dir| workspace_root_key(dir)).collect();
    let project: std::collections::HashSet<String> = project_config_dirs.iter().map(|dir| workspace_root_key(dir)).collect();
    let mut telemetry = DirTelemetry::default();
    for dir in &next {
        if !previous.contains(dir) {
            telemetry.added.push(if project.contains(dir) { "project-config" } else { "registry" });
        }
    }
    for dir in &previous {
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
        assert_eq!(add_workspace_attempt_payload("/repo"), "{\"name\":null,\"paths\":[\"/repo\"]}");
        let paths = vec!["/repo".to_string(), "/other".to_string()];
        assert_eq!(
            create_workspace_attempt_payload(&paths, Some("N"), None),
            "{\"hostId\":null,\"name\":\"N\",\"paths\":[\"/repo\",\"/other\"]}"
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
