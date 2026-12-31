//! Port of `packages/app-client/src/composables/useSessionInfo.ts`.
//!
//! The TS composable reads Pinia stores and the daemon API. Rust keeps the pure
//! helpers: the folder signature, error text/abort classification, the
//! worktree-missing sync rule and the pull-request batch application, over a
//! small store view trait.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionInfo.ts";
pub const TS_LINES: usize = 325;

pub const TS_FUNCTIONS: &[&str] = &["useSessionInfo"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("useSessionInfo", "function")];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceFolder {
    pub path: String,
    pub primary: bool,
}

/// `folderSignature`: `[[path, primary], ...]` as JSON.
pub fn folder_signature(folders: &[WorkspaceFolder]) -> String {
    let pairs: Vec<Value> = folders.iter().map(|folder| serde_json::json!([folder.path, folder.primary])).collect();
    Value::Array(pairs).to_string()
}

/// `errorOutput`: an Error yields its message, otherwise the stringified value.
pub fn error_output(error: &ErrorLike) -> String {
    match error {
        ErrorLike::Error { message, .. } => message.clone(),
        ErrorLike::Other(text) => text.clone(),
    }
}

/// `isAbort`: only Errors named `AbortError`.
pub fn is_abort(error: &ErrorLike) -> bool {
    matches!(error, ErrorLike::Error { name, .. } if name == "AbortError")
}

/// Minimal stand-in for the caught JS value.
#[derive(Clone, Debug, PartialEq)]
pub enum ErrorLike {
    Error { name: String, message: String },
    Other(String),
}

impl ErrorLike {
    pub fn error(name: &str, message: &str) -> Self {
        Self::Error { name: name.to_string(), message: message.to_string() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderStatus {
    Ready,
    Missing,
    NonGit,
    Other,
}

/// The worktree flag the session row carries.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionWorktree {
    pub missing: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InfoSession {
    pub id: String,
    pub cwd: String,
    pub is_worktree: bool,
    pub worktree: Option<SessionWorktree>,
}

/// Decisions from `syncWorktreeMissing`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeMissingSync {
    /// No primary folder, unknown session, not a worktree, or cwd differs.
    Skip,
    /// Status is not one of missing/ready/non-git.
    NotApplicable,
    /// The stored flag already matches.
    Unchanged,
    Update(bool),
}

pub fn sync_worktree_missing(session_id: &str, folders: &[WorkspaceFolder], session: Option<&InfoSession>, primary_status: Option<FolderStatus>) -> WorktreeMissingSync {
    let Some(primary) = folders.iter().find(|folder| folder.primary) else {
        return WorktreeMissingSync::Skip;
    };
    let Some(session) = session else {
        return WorktreeMissingSync::Skip;
    };
    if session.id != session_id || !session.is_worktree || session.cwd != primary.path {
        return WorktreeMissingSync::Skip;
    }
    let Some(status) = primary_status else {
        return WorktreeMissingSync::NotApplicable;
    };
    if !matches!(status, FolderStatus::Missing | FolderStatus::Ready | FolderStatus::NonGit) {
        return WorktreeMissingSync::NotApplicable;
    }
    let missing = status == FolderStatus::Missing;
    if session.worktree.as_ref().map(|worktree| worktree.missing) == Some(missing) {
        return WorktreeMissingSync::Unchanged;
    }
    WorktreeMissingSync::Update(missing)
}

/// `applyPullRequests` inputs for one root.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderState {
    pub current: bool,
    pub status_ready: bool,
    pub value: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PullRequestBatch {
    /// Set when the whole batch failed.
    pub failure: Option<String>,
    /// Per-root errors.
    pub errors: Map<String, Value>,
    /// Per-root results (may hold null).
    pub results: Map<String, Value>,
    /// Per-root reported status/error.
    pub statuses: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PullRequestApply {
    Skip,
    Set(Value),
}

/// One root's outcome: failure/error mark the status failed, a listed result
/// replaces the pull request while keeping the previous value when the status
/// is failed with no result.
pub fn apply_pull_request_for_root(current: Option<&FolderState>, result: &PullRequestBatch, root: &str, is_current: bool) -> PullRequestApply {
    let Some(current) = current else {
        return PullRequestApply::Skip;
    };
    if !is_current || !current.status_ready {
        return PullRequestApply::Skip;
    }
    let mut rest = current.value.clone();
    if let Some(object) = rest.as_object_mut() {
        object.remove("pullRequestStatus");
        object.remove("pullRequestError");
    }
    let set_failure = |rest: &Value, message: &str| -> PullRequestApply {
        let mut next = rest.clone();
        if let Some(object) = next.as_object_mut() {
            object.insert("pullRequestStatus".into(), Value::String("failed".into()));
            object.insert("pullRequestError".into(), Value::String(message.to_string()));
        }
        PullRequestApply::Set(next)
    };
    if let Some(failure) = &result.failure {
        return set_failure(&rest, failure);
    }
    if let Some(error) = result.errors.get(root) {
        let message = error.get("msg").and_then(Value::as_str).unwrap_or("").to_string();
        return set_failure(&rest, &message);
    }
    if !result.results.contains_key(root) {
        return PullRequestApply::Skip;
    }
    let mut value = rest.clone();
    let Some(object) = value.as_object_mut() else {
        return PullRequestApply::Skip;
    };
    object.insert("pullRequest".into(), result.results.get(root).cloned().unwrap_or(Value::Null));
    if let Some(reported) = result.statuses.get(root) {
        if let Some(status) = reported.get("status") {
            object.insert("pullRequestStatus".into(), status.clone());
        }
        if let Some(error) = reported.get("error") {
            object.insert("pullRequestError".into(), error.clone());
        }
        let failed = reported.get("status").and_then(Value::as_str) == Some("failed");
        let pull_request_null = object.get("pullRequest").map(Value::is_null).unwrap_or(false);
        if failed && pull_request_null {
            let previous = current.value.get("pullRequest").cloned().unwrap_or(Value::Null);
            object.insert("pullRequest".into(), previous);
        }
    }
    PullRequestApply::Set(value)
}

/// `foldersForSession`: the session root first, then the remaining panel roots.
pub fn folders_for_session(session: Option<&InfoSession>, panel_roots: Option<(String, Vec<String>)>) -> Vec<WorkspaceFolder> {
    if session.is_none() {
        return Vec::new();
    }
    let Some((root, roots)) = panel_roots else {
        return Vec::new();
    };
    let mut folders = vec![WorkspaceFolder { path: root, primary: true }];
    folders.extend(roots.into_iter().skip(1).map(|path| WorkspaceFolder { path, primary: false }));
    folders
}

use crate::packages::app_client::src::stores::models::ReadRequestOptions;
use crate::packages::app_client::src::stores::sessionInfo::{
    SessionContextInfoState, SessionFolderInfoRow, SessionInfoApi, SessionInfoRefreshError,
    SessionInfoSessions, SessionInfoStore,
};
use crate::packages::app_core::src::client::workspace_folders::WorkspaceFolder as CoreWorkspaceFolder;

pub struct UseSessionInfo<'a> {
    store: SessionInfoStore<'a>,
}

impl<'a> UseSessionInfo<'a> {
    pub fn new(api: &'a mut dyn SessionInfoApi, sessions: &'a mut dyn SessionInfoSessions) -> Self {
        Self {
            store: SessionInfoStore::new(api, sessions),
        }
    }

    pub fn folders_for_session(&self, session_id: &str) -> Vec<CoreWorkspaceFolder> {
        self.store.folders_for_session(session_id)
    }

    pub fn rows(&self, session_id: &str) -> Vec<SessionFolderInfoRow> {
        self.store.rows(session_id)
    }

    pub fn context_state(&self, session_id: &str) -> Option<SessionContextInfoState> {
        self.store.context_state(session_id)
    }

    pub fn refreshing(&self, session_id: &str) -> bool {
        self.store.refreshing(session_id)
    }

    pub fn refresh_error(&self, session_id: &str) -> Option<SessionInfoRefreshError> {
        self.store.refresh_error(session_id)
    }

    pub fn sync_worktree_missing(&mut self, session_id: &str, folders: &[CoreWorkspaceFolder]) {
        self.store.sync_worktree_missing(session_id, folders);
    }

    pub fn load(&mut self, session_id: &str, generation: u64, options: Option<&ReadRequestOptions>) {
        self.store.load(session_id, generation, options);
    }

    pub fn observe(&mut self, session_id: &str, folders: &[CoreWorkspaceFolder]) -> Option<u64> {
        self.store.observe(session_id, folders)
    }

    pub fn unobserve(&mut self, session_id: &str) {
        self.store.unobserve(session_id);
    }

    pub fn refresh(&mut self, session_id: &str, options: Option<&ReadRequestOptions>) {
        let _ = self.store.refresh(session_id, options);
    }

    pub fn load_context(&mut self, session_id: &str, generation: u64, options: Option<&ReadRequestOptions>) {
        self.store.load_context(session_id, generation, options);
    }

    pub fn observe_context(&mut self, session_id: &str, options: Option<&ReadRequestOptions>) {
        let _ = self.store.observe_context(session_id, options);
    }

    pub fn unobserve_context(&mut self, session_id: &str) {
        self.store.unobserve_context(session_id);
    }

    pub fn reload_context(&mut self, session_id: &str, options: Option<&ReadRequestOptions>) {
        let _ = self.store.reload_context(session_id, options);
    }

    pub fn refresh_context(&mut self, session_id: &str, options: Option<&ReadRequestOptions>) {
        let _ = self.store.refresh_context(session_id, options);
    }
}

pub fn use_session_info<'a>(
    api: &'a mut dyn SessionInfoApi,
    sessions: &'a mut dyn SessionInfoSessions,
) -> UseSessionInfo<'a> {
    UseSessionInfo::new(api, sessions)
}

fn apply_pull_requests(roots: &[String], current_ready: &[bool]) -> Vec<String> {
    roots
        .iter()
        .zip(current_ready.iter())
        .filter_map(|(root, ready)| if *ready { Some(root.clone()) } else { None })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder(path: &str, primary: bool) -> WorkspaceFolder {
        WorkspaceFolder { path: path.to_string(), primary }
    }

    #[core::prelude::v1::test]
    fn signatures_and_error_helpers() {
        assert_eq!(folder_signature(&[]), "[]");
        assert_eq!(folder_signature(&[folder("/a", true), folder("/b", false)]), "[[\"/a\",true],[\"/b\",false]]");
        assert_eq!(error_output(&ErrorLike::error("Error", "boom")), "boom");
        assert_eq!(error_output(&ErrorLike::Other("text".into())), "text");
        assert!(is_abort(&ErrorLike::error("AbortError", "x")));
        assert!(!is_abort(&ErrorLike::error("Error", "x")));
        assert!(!is_abort(&ErrorLike::Other("AbortError".into())));
    }

    #[core::prelude::v1::test]
    fn syncs_worktree_missing_flags() {
        let folders = vec![folder("/repo", false), folder("/wt/x", true)];
        let session = InfoSession { id: "s1".into(), cwd: "/wt/x".into(), is_worktree: true, worktree: Some(SessionWorktree { missing: false }) };
        assert_eq!(sync_worktree_missing("s1", &folders, Some(&session), Some(FolderStatus::Missing)), WorktreeMissingSync::Update(true));
        assert_eq!(sync_worktree_missing("s1", &folders, Some(&session), Some(FolderStatus::Ready)), WorktreeMissingSync::Unchanged);
        assert_eq!(sync_worktree_missing("s1", &folders, Some(&session), Some(FolderStatus::Other)), WorktreeMissingSync::NotApplicable);
        assert_eq!(sync_worktree_missing("s2", &folders, Some(&session), Some(FolderStatus::Missing)), WorktreeMissingSync::Skip);
        let non_worktree = InfoSession { is_worktree: false, ..session.clone() };
        assert_eq!(sync_worktree_missing("s1", &folders, Some(&non_worktree), Some(FolderStatus::Missing)), WorktreeMissingSync::Skip);
        let other_cwd = InfoSession { cwd: "/elsewhere".into(), ..session };
        assert_eq!(sync_worktree_missing("s1", &folders, Some(&other_cwd), Some(FolderStatus::Missing)), WorktreeMissingSync::Skip);
        assert_eq!(sync_worktree_missing("s1", &[], None, None), WorktreeMissingSync::Skip);
    }

    #[core::prelude::v1::test]
    fn applies_pull_request_batch_results() {
        let current = FolderState { current: true, status_ready: true, value: json!({ "branch": "main", "pullRequestStatus": "old", "pullRequest": { "number": 1 } }) };
        assert_eq!(apply_pull_request_for_root(None, &PullRequestBatch::default(), "/r", true), PullRequestApply::Skip);
        assert_eq!(apply_pull_request_for_root(Some(&current), &PullRequestBatch::default(), "/r", false), PullRequestApply::Skip);
        let not_ready = FolderState { status_ready: false, ..current.clone() };
        assert_eq!(apply_pull_request_for_root(Some(&not_ready), &PullRequestBatch::default(), "/r", true), PullRequestApply::Skip);

        let failure = PullRequestBatch { failure: Some("offline".into()), ..Default::default() };
        match apply_pull_request_for_root(Some(&current), &failure, "/r", true) {
            PullRequestApply::Set(value) => {
                assert_eq!(value["pullRequestStatus"], json!("failed"));
                assert_eq!(value["pullRequestError"], json!("offline"));
                assert_eq!(value["branch"], json!("main"));
                assert!(value.get("pullRequest").is_some());
            }
            other => panic!("unexpected {other:?}"),
        }
        let mut errors = Map::new();
        errors.insert("/r".into(), json!({ "msg": "bad" }));
        let with_error = PullRequestBatch { errors, ..Default::default() };
        assert!(matches!(apply_pull_request_for_root(Some(&current), &with_error, "/r", true), PullRequestApply::Set(value) if value["pullRequestError"] == json!("bad")));
        assert_eq!(apply_pull_request_for_root(Some(&current), &PullRequestBatch::default(), "/r", true), PullRequestApply::Skip);

        let mut results = Map::new();
        results.insert("/r".into(), json!({ "number": 2 }));
        let mut statuses = Map::new();
        statuses.insert("/r".into(), json!({ "status": "failed", "error": "e1" }));
        let batch = PullRequestBatch { results, statuses, ..Default::default() };
        match apply_pull_request_for_root(Some(&current), &batch, "/r", true) {
            PullRequestApply::Set(value) => {
                assert_eq!(value["pullRequestStatus"], json!("failed"));
                assert_eq!(value["pullRequestError"], json!("e1"));
                assert_eq!(value["pullRequest"], json!({ "number": 2 }));
            }
            other => panic!("unexpected {other:?}"),
        }
        // A failed status with a null result keeps the previous pull request.
        let mut results = Map::new();
        results.insert("/r".into(), Value::Null);
        let mut statuses = Map::new();
        statuses.insert("/r".into(), json!({ "status": "failed" }));
        let batch = PullRequestBatch { results, statuses, ..Default::default() };
        match apply_pull_request_for_root(Some(&current), &batch, "/r", true) {
            PullRequestApply::Set(value) => assert_eq!(value["pullRequest"], json!({ "number": 1 })),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[core::prelude::v1::test]
    fn builds_folders_for_a_session() {
        assert!(folders_for_session(None, Some(("/a".into(), vec!["/a".into()]))).is_empty());
        let session = InfoSession::default();
        assert!(folders_for_session(Some(&session), None).is_empty());
        let folders = folders_for_session(Some(&session), Some(("/a".into(), vec!["/a".into(), "/b".into()])));
        assert_eq!(folders, vec![folder("/a", true), folder("/b", false)]);
    }
}
