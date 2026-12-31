//! Port of `packages/app-client/src/composables/useWorkspaceFiles.ts`.
//!
//! Workspace file operations use shared session/workspace stores and owner-routed
//! daemon APIs, with request sequencing, image caching and suggest fallback.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;
use crate::packages::app_client::src::client::deps::{HttpBinaryOptions, HttpBinaryResponse};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceFiles.ts";
pub const TS_LINES: usize = 460;

pub const TS_FUNCTIONS: &[&str] = &["useWorkspaceFiles"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("useWorkspaceFiles", "function")];

pub const IMAGE_STREAM_MAX_BYTES: usize = 50 * 1024 * 1024;
pub const IMAGE_BLOB_CACHE_MAX_ENTRIES: usize = 8;
pub const IMAGE_BLOB_CACHE_MAX_BYTES: usize = 64 * 1024 * 1024;
pub const FS_TOO_LARGE_CODE: i64 = 41302;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub state: String,
    pub url: String,
}

/// `toSessionPullRequest`: null for missing input or an unknown state.
pub fn to_session_pull_request(pr: Option<&Value>) -> Option<PullRequest> {
    let pr = pr?;
    if pr.is_null() {
        return None;
    }
    let state = pr.get("state").and_then(Value::as_str)?;
    if !matches!(state, "open" | "closed" | "merged") {
        return None;
    }
    Some(PullRequest {
        number: pr.get("number").and_then(Value::as_u64)?,
        state: state.to_string(),
        url: pr.get("url").and_then(Value::as_str)?.to_string(),
    })
}

/// `samePullRequest`: both missing is equal; otherwise all three fields match.
pub fn same_pull_request(a: Option<&PullRequest>, b: Option<&PullRequest>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.number == b.number && a.state == b.state && a.url == b.url,
        _ => false,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileReadError {
    pub is_file_too_large: bool,
    pub api_code: Option<i64>,
}

/// `isImageTooLargeError`: the file-too-large error or the 41302 daemon code.
pub fn is_image_too_large_error(error: &FileReadError) -> bool {
    error.is_file_too_large || error.api_code == Some(FS_TOO_LARGE_CODE)
}

/// LRU of object URLs keyed by file, bounded by entry count and total bytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImageBlobCache {
    entries: Vec<(String, (String, usize))>,
    bytes: usize,
    pub revoked: Vec<String>,
}

impl ImageBlobCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn url(&self, key: &str) -> Option<&str> {
        self.entries.iter().find(|(existing, _)| existing == key).map(|(_, (url, _))| url.as_str())
    }

    /// A hit refreshes recency; a miss loads (null when the blob is too large)
    /// and evicts down to both limits, keeping at least one entry.
    pub fn get_or_insert(&mut self, key: &str, load: impl FnOnce() -> Option<(String, usize)>) -> Option<String> {
        if let Some(index) = self.entries.iter().position(|(existing, _)| existing == key) {
            let entry = self.entries.remove(index);
            let url = entry.1 .0.clone();
            self.entries.push(entry);
            return Some(url);
        }
        let (url, size) = load()?;
        if size > IMAGE_STREAM_MAX_BYTES {
            return None;
        }
        self.entries.push((key.to_string(), (url.clone(), size)));
        self.bytes += size;
        while self.entries.len() > IMAGE_BLOB_CACHE_MAX_ENTRIES
            || (self.bytes > IMAGE_BLOB_CACHE_MAX_BYTES && self.entries.len() > 1)
        {
            let (_, (oldest_url, oldest_bytes)) = self.entries.remove(0);
            self.bytes -= oldest_bytes;
            if self.revoked.len() == IMAGE_BLOB_CACHE_MAX_ENTRIES { self.revoked.remove(0); }
            self.revoked.push(if oldest_url.starts_with("data:") { "native-image-released".into() } else { oldest_url });
        }
        Some(url)
    }
}

/// Suggest endpoint fallback state: after one 404 the daemon is known to lack
/// `suggestFiles` and `searchFiles` is used instead.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SuggestFallback {
    pub unavailable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestRoute {
    Suggest,
    Search,
    Rethrow,
}

/// `suggestInWorkspace` branch: use suggest until a 404 flips to search.
pub fn suggest_route(unavailable: bool, error_code: Option<i64>) -> SuggestRoute {
    if unavailable {
        return SuggestRoute::Search;
    }
    match error_code {
        None => SuggestRoute::Suggest,
        Some(404) => SuggestRoute::Search,
        Some(_) => SuggestRoute::Rethrow,
    }
}

/// After a roots-suggest failure with several roots, only the roots that still
/// answer are retried together with the work dir (single roots rethrow).
pub fn reachable_roots_retry(root_count: usize, reachable: &[bool]) -> Option<Vec<bool>> {
    if root_count <= 1 {
        return None;
    }
    Some(reachable.to_vec())
}

pub fn roots_unless_in_primary(
    project_root: Option<&str>,
    session_root: &str,
    roots: &[String],
) -> Vec<String> {
    if let Some(primary) = project_root {
        if primary.trim_end_matches(['/', '\\']) == session_root.trim_end_matches(['/', '\\']) {
            return Vec::new();
        }
    }
    roots.to_vec()
}

pub fn toggle_file_tree_dir(
    expanded: &mut std::collections::BTreeSet<String>,
    path: &str,
) -> bool {
    if expanded.remove(path) {
        false
    } else {
        expanded.insert(path.to_string());
        true
    }
}

pub fn reset_files_search(suggest_unavailable: &mut bool) {
    *suggest_unavailable = false;
}

pub const FS_PATH_NOT_FOUND_CODE: i64 = 40409;
pub const FS_DIRECTORY_NOT_FOUND_CODE: i64 = 40427;
pub const IMAGE_READ_MAX_BYTES: usize = 10_485_760;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceFileItem {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub match_positions: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadHostFileResult {
    pub is_binary: bool,
    pub encoding: String,
    pub mime: String,
    pub content: String,
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTreeScope {
    pub workspace_id: Option<String>,
    pub root: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceFilesError {
    pub code: Option<i64>,
    pub message: String,
    pub is_file_too_large: bool,
}

impl WorkspaceFilesError {
    pub fn is_image_too_large(&self) -> bool {
        self.is_file_too_large || self.code == Some(FS_TOO_LARGE_CODE)
    }

    pub fn is_path_not_found(&self) -> bool {
        self.code == Some(FS_PATH_NOT_FOUND_CODE)
    }

    pub fn is_dir_not_found(&self) -> bool {
        self.code == Some(FS_DIRECTORY_NOT_FOUND_CODE)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceSessionView {
    pub id: String,
    pub cwd: String,
    pub host_id: Option<String>,
    pub workspace_id: Option<String>,
    pub workspace_root: Option<String>,
    pub panel_root: String,
    pub panel_roots: Vec<String>,
    pub worktree_ready: bool,
    pub worktree_setup: Option<crate::packages::app_core::src::api::types::AppWorktreeSetup>,
    pub worktree_path: Option<String>,
    pub worktree_missing: bool,
    pub worktree_branch_missing: bool,
    pub pull_request: Option<PullRequest>,
}

pub trait WorkspaceFilesHost {
    fn active_session_id(&self) -> Option<String>;
    fn active_workspace_id(&self) -> Option<String>;
    fn workspace_host_id(&self, workspace_id: &str) -> Option<String>;
    fn workspace_root(&self, workspace_id: &str) -> Option<String>;
    fn visible_workspace(&self) -> Option<(String, Option<String>)>;
    fn session(&self, session_id: &str) -> Option<WorkspaceSessionView>;
    fn all_sessions(&self) -> Vec<(String, String)>;
    fn set_worktree_availability(&mut self, session_id: &str, checkout: &WorkspaceSessionView, missing: bool, branch_missing: bool);
    fn set_session_pull_request(&mut self, session_id: &str, pr: Option<PullRequest>);
    fn set_session_git_status(&mut self, session_id: &str, root: Option<&str>, status: Value);
    fn clear_session_git_status(&mut self, session_id: &str);
    fn push_operation_failure(&mut self, operation: &str, message: &str, session_id: &str);
    fn fs_home(&self, host_id: Option<&str>) -> Option<String>;
    fn get_git_status(&self, session_id: &str, root: Option<&str>) -> Result<Value, WorkspaceFilesError>;
    fn get_session(&self, session_id: &str) -> Result<Option<WorkspaceSessionView>, WorkspaceFilesError>;
    fn list_directory(&self, session_id: &str, path: &str) -> Result<Vec<Value>, WorkspaceFilesError>;
    fn list_workspace_directory(&self, target: &str, path: &str) -> Result<Vec<Value>, WorkspaceFilesError>;
    fn read_file(&self, session_id: &str, path: &str, length: usize) -> Result<ReadHostFileResult, WorkspaceFilesError>;
    fn read_host_file_content(&self, host_id: Option<&str>, path: &str) -> Result<ReadHostFileResult, WorkspaceFilesError>;
    fn download_session_file(&self, session_id: &str, path: &str, prefix_bytes: Option<usize>, max_bytes: Option<usize>) -> Result<HttpBinaryResponse, WorkspaceFilesError>;
    fn download_host_file(&self, host_id: Option<&str>, path: &str, prefix_bytes: Option<usize>, max_bytes: Option<usize>) -> Result<HttpBinaryResponse, WorkspaceFilesError>;
    fn get_file_download_url(&self, session_id: &str, path: &str) -> Option<String>;
    fn open_file(&self, session_id: &str, path: &str, line: Option<usize>) -> Result<(), WorkspaceFilesError>;
    fn reveal_file(&self, session_id: &str, path: &str) -> Result<(), WorkspaceFilesError>;
    fn suggest_files(&self, workspace_id: &str, query: &str, limit: usize) -> Result<Vec<WorkspaceFileItem>, WorkspaceFilesError>;
    fn search_files(&self, workspace_id: &str, query: &str, limit: usize) -> Result<Vec<WorkspaceFileItem>, WorkspaceFilesError>;
    fn suggest_files_at_roots(&self, host_id: Option<&str>, roots: &[String], query: &str, limit: usize) -> Result<Vec<WorkspaceFileItem>, WorkspaceFilesError>;
}

#[derive(Clone, Default)]
pub struct DesktopWorkspaceFilesHost {
    pub active_session: Option<String>,
    pub active_workspace: Option<String>,
    api: Option<std::sync::Arc<dyn crate::packages::app_client::src::client::deps::KimiWebApi>>,
    device_apis: std::collections::BTreeMap<Option<String>, std::sync::Arc<dyn crate::packages::app_client::src::client::deps::KimiWebApi>>,
}

impl std::fmt::Debug for DesktopWorkspaceFilesHost {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("DesktopWorkspaceFilesHost").field("active_session", &self.active_session).field("active_workspace", &self.active_workspace).finish_non_exhaustive()
    }
}

pub(crate) fn workspace_files_error(message: String) -> WorkspaceFilesError {
    let code = message.strip_prefix("api code ").and_then(|rest| rest.split_once(':')).and_then(|(code, _)| code.parse().ok())
        .or_else(|| message.strip_prefix("HTTP ").and_then(|rest| rest.split(|ch: char| !ch.is_ascii_digit()).next()).and_then(|status| status.parse().ok()));
    WorkspaceFilesError { is_file_too_large: code == Some(FS_TOO_LARGE_CODE) || message.starts_with("FileTooLargeError:"), code, message }
}

fn workspace_file_items(value: Value) -> Result<Vec<WorkspaceFileItem>, WorkspaceFilesError> {
    value.get("items").and_then(Value::as_array).ok_or_else(|| workspace_files_error("file suggestions: missing items".into()))?.iter().map(|item| {
        let string = |key| item.get(key).and_then(Value::as_str).map(str::to_string).ok_or_else(|| workspace_files_error(format!("file suggestions: missing {key}")));
        Ok(WorkspaceFileItem { path: string("path")?, name: string("name")?, kind: string("kind")?,
            match_positions: item.get("matchPositions").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64).filter_map(|value| usize::try_from(value).ok()).collect() })
    }).collect()
}

pub(crate) fn workspace_read_result(value: &Value) -> Result<ReadHostFileResult, WorkspaceFilesError> {
    let string = |key| value.get(key).and_then(Value::as_str).map(str::to_string).ok_or_else(|| workspace_files_error(format!("file content: missing {key}")));
    Ok(ReadHostFileResult { is_binary: value.get("isBinary").and_then(Value::as_bool).ok_or_else(|| workspace_files_error("file content: missing isBinary".into()))?,
        encoding: string("encoding")?, mime: string("mime")?, content: string("content")?, truncated: value.get("truncated").and_then(Value::as_bool).unwrap_or(false) })
}

impl DesktopWorkspaceFilesHost {
    fn call(&self, method: &str, params: Value) -> Result<Value, WorkspaceFilesError> {
        self.api.clone().map(Ok).unwrap_or_else(crate::packages::app_client::src::client::deps::get_kimi_web_api)
            .and_then(|api| api.call(method, &params)).map_err(workspace_files_error)
    }

    fn device_call(&self, host_id: Option<&str>, method: &str, params: Value) -> Result<Value, WorkspaceFilesError> {
        self.device_apis.get(&host_id.map(str::to_string)).cloned().map(Ok)
            .unwrap_or_else(|| crate::packages::app_client::src::client::deps::get_device_api(host_id))
            .and_then(|api| api.call(method, &params)).map_err(workspace_files_error)
    }

    fn view(&self, session: &crate::packages::app_core::src::api::types::AppSession) -> WorkspaceSessionView {
        let workspaces = crate::packages::app_client::src::stores::workspaces::workspacesStore();
        let workspace_id = workspaces.workspaceIdForSession(session);
        let panel = workspaces.sessionPanelRoots(session);
        WorkspaceSessionView { id: session.id.clone(), cwd: session.cwd.clone(), host_id: (!session.hostId.is_empty()).then(|| session.hostId.clone()),
            workspace_id: (!workspace_id.is_empty()).then(|| workspace_id.clone()), workspace_root: self.workspace_root(&workspace_id),
            panel_root: panel.root, panel_roots: panel.roots, worktree_ready: session.worktree.setup.status == "ready", worktree_setup: Some(session.worktree.setup.clone()),
            worktree_path: (!session.worktree.path.is_empty()).then(|| session.worktree.path.clone()),
            worktree_missing: session.worktree.missing, worktree_branch_missing: session.worktree.branchMissing,
            pull_request: to_session_pull_request(Some(&session.pullRequest)) }
    }

    fn directory(&self, method: &str, target: &str, path: &str) -> Result<Vec<Value>, WorkspaceFilesError> {
        self.call(method, serde_json::json!([target, { "path": path, "showHidden": true,
            "allowIgnoredGlobs": [".tmp", ".tmp/**"], "allowExternalSymlinks": true }]))?
            .get("items").and_then(Value::as_array).cloned().ok_or_else(|| workspace_files_error(format!("{method}: missing items")))
    }

    fn unavailable() -> WorkspaceFilesError {
        WorkspaceFilesError { code: None, message: "workspace files RPC client is not attached".to_string(), is_file_too_large: false }
    }
}

impl WorkspaceFilesHost for DesktopWorkspaceFilesHost {
    fn active_session_id(&self) -> Option<String> { self.active_session.clone().or_else(crate::packages::app_client::src::stores::sessions::active_session_id) }
    fn active_workspace_id(&self) -> Option<String> { self.active_workspace.clone().or_else(|| crate::packages::app_client::src::stores::workspaces::workspacesStore().activeWorkspaceId()) }
    fn workspace_host_id(&self, workspace_id: &str) -> Option<String> {
        crate::packages::app_client::src::stores::workspaces::workspacesStore().mergedWorkspaces().into_iter()
            .find(|workspace| workspace.id == workspace_id).map(|workspace| workspace.hostId).filter(|host| !host.is_empty())
    }
    fn workspace_root(&self, workspace_id: &str) -> Option<String> {
        crate::packages::app_client::src::stores::workspaces::workspacesStore().mergedWorkspaces().into_iter()
            .find(|workspace| workspace.id == workspace_id).map(|workspace| workspace.root)
    }
    fn visible_workspace(&self) -> Option<(String, Option<String>)> {
        let workspace = self.active_workspace_id()?;
        Some((self.workspace_root(&workspace)?, self.workspace_host_id(&workspace)))
    }
    fn session(&self, session_id: &str) -> Option<WorkspaceSessionView> {
        crate::packages::app_client::src::stores::sessions::sessions_store_snapshot().sessions.iter()
            .find(|session| session.id == session_id).map(|session| self.view(session))
    }
    fn all_sessions(&self) -> Vec<(String, String)> {
        crate::packages::app_client::src::stores::sessions::sessions_store_snapshot().sessions.into_iter().map(|session| (session.id, session.cwd)).collect()
    }
    fn set_worktree_availability(&mut self, session_id: &str, checkout: &WorkspaceSessionView, missing: bool, branch_missing: bool) {
        crate::packages::app_client::src::stores::sessions::update_session(session_id, |session| {
            let mut next = session.clone();
            if next.worktree.setup.status == "ready" && checkout.worktree_path.as_deref() == Some(next.worktree.path.as_str())
                && checkout.worktree_setup.as_ref() == Some(&next.worktree.setup) {
                next.worktree.missing = missing;
                next.worktree.branchMissing = branch_missing;
            }
            next
        });
    }
    fn set_session_pull_request(&mut self, session_id: &str, pr: Option<PullRequest>) {
        let pr = pr.map(|pr| serde_json::json!({ "number": pr.number, "state": pr.state, "url": pr.url })).unwrap_or(Value::Null);
        crate::packages::app_client::src::stores::sessions::update_session(session_id, |session| {
            let mut session = session.clone(); session.pullRequest = pr; session
        });
    }
    fn set_session_git_status(&mut self, session_id: &str, root: Option<&str>, status: Value) {
        use crate::packages::app_core::src::api::types::GitStatusEntry;
        let string = |key| status.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        let number = |key| status.get(key).and_then(Value::as_f64).unwrap_or(0.0);
        let status = GitStatusEntry { branch: string("branch"), ahead: number("ahead"), behind: number("behind"),
            entries: status.get("entries").cloned().unwrap_or_else(|| serde_json::json!({})), additions: number("additions"), deletions: number("deletions"),
            pullRequest: status.get("pullRequest").cloned().unwrap_or(Value::Null), upstream: string("upstream"), head: string("head"),
            detached: status.get("detached").and_then(Value::as_bool).unwrap_or(false), statsError: string("statsError"),
            pullRequestStatus: string("pullRequestStatus"), pullRequestError: string("pullRequestError") };
        let files = crate::packages::app_client::src::stores::files::files_store();
        if let Some(root) = root { files.set_session_root_git_status(session_id, root, status); }
        else { files.set_session_git_status(session_id, status); }
    }
    fn clear_session_git_status(&mut self, session_id: &str) {
        crate::packages::app_client::src::stores::files::files_store().clear_session_git_status(session_id);
    }
    fn push_operation_failure(&mut self, operation: &str, message: &str, session_id: &str) {
        crate::packages::app_client::src::stores::warnings::push_shared_operation_failure(operation, message, Some(session_id));
    }
    fn fs_home(&self, host_id: Option<&str>) -> Option<String> {
        self.device_call(host_id, "getFsHome", serde_json::json!([])).ok()?.get("home").and_then(Value::as_str).map(str::to_string)
    }
    fn get_git_status(&self, session_id: &str, root: Option<&str>) -> Result<Value, WorkspaceFilesError> {
        let mut input = serde_json::Map::new();
        if let Some(root) = root { input.insert("root".into(), serde_json::json!(root)); }
        self.call("getGitStatus", serde_json::json!([session_id, input]))
    }
    fn get_session(&self, session_id: &str) -> Result<Option<WorkspaceSessionView>, WorkspaceFilesError> {
        let value = self.call("getSession", serde_json::json!([session_id]))?;
        if value.is_null() { return Ok(None); }
        let id = value.get("id").and_then(Value::as_str).ok_or_else(|| workspace_files_error("getSession: missing id".into()))?;
        let worktree = value.get("worktree");
        Ok(Some(WorkspaceSessionView { id: id.into(), cwd: value.get("cwd").and_then(Value::as_str).unwrap_or("").into(),
            host_id: value.get("hostId").and_then(Value::as_str).filter(|id| !id.is_empty()).map(str::to_string),
            workspace_id: value.get("workspaceId").and_then(Value::as_str).filter(|id| !id.is_empty()).map(str::to_string),
            worktree_ready: worktree.and_then(|value| value.get("setup")).and_then(|value| value.get("status")).and_then(Value::as_str) == Some("ready"),
            worktree_path: worktree.and_then(|value| value.get("path")).and_then(Value::as_str).map(str::to_string),
            worktree_missing: worktree.and_then(|value| value.get("missing")).and_then(Value::as_bool).unwrap_or(false),
            worktree_branch_missing: worktree.and_then(|value| value.get("branchMissing")).and_then(Value::as_bool).unwrap_or(false),
            pull_request: to_session_pull_request(value.get("pullRequest")), ..WorkspaceSessionView::default() }))
    }
    fn list_directory(&self, session_id: &str, path: &str) -> Result<Vec<Value>, WorkspaceFilesError> { self.directory("listDirectory", session_id, path) }
    fn list_workspace_directory(&self, target: &str, path: &str) -> Result<Vec<Value>, WorkspaceFilesError> { self.directory("listWorkspaceDirectory", target, path) }
    fn read_file(&self, session_id: &str, path: &str, length: usize) -> Result<ReadHostFileResult, WorkspaceFilesError> {
        workspace_read_result(&self.call("readFile", serde_json::json!([session_id, { "path": path, "length": length, "allowExternalSymlinks": true }]))?)
    }
    fn read_host_file_content(&self, host_id: Option<&str>, path: &str) -> Result<ReadHostFileResult, WorkspaceFilesError> {
        workspace_read_result(&self.device_call(host_id, "readHostFileContent", serde_json::json!([path]))?)
    }
    fn download_session_file(&self, session_id: &str, path: &str, prefix_bytes: Option<usize>, max_bytes: Option<usize>) -> Result<HttpBinaryResponse, WorkspaceFilesError> {
        self.api.clone().map(Ok).unwrap_or_else(crate::packages::app_client::src::client::deps::get_kimi_web_api)
            .and_then(|api| api.download_file(session_id, path, HttpBinaryOptions { prefix_bytes, max_bytes, no_store: false }))
            .map_err(workspace_files_error)
    }
    fn download_host_file(&self, host_id: Option<&str>, path: &str, prefix_bytes: Option<usize>, max_bytes: Option<usize>) -> Result<HttpBinaryResponse, WorkspaceFilesError> {
        self.device_apis.get(&host_id.map(str::to_string)).cloned().map(Ok)
            .unwrap_or_else(|| crate::packages::app_client::src::client::deps::get_device_api(host_id))
            .and_then(|api| api.download_host_file(path, HttpBinaryOptions { prefix_bytes, max_bytes, no_store: false }))
            .map_err(workspace_files_error)
    }
    fn get_file_download_url(&self, session_id: &str, path: &str) -> Option<String> {
        self.call("getFileDownloadUrl", serde_json::json!([session_id, path, { "allowExternalSymlinks": true }])).ok()?.as_str().map(str::to_string)
    }
    fn open_file(&self, session_id: &str, path: &str, line: Option<usize>) -> Result<(), WorkspaceFilesError> {
        let mut input = serde_json::json!({ "path": path });
        if let Some(line) = line { input["line"] = serde_json::json!(line); }
        self.call("openFile", serde_json::json!([session_id, input])).map(|_| ())
    }
    fn reveal_file(&self, session_id: &str, path: &str) -> Result<(), WorkspaceFilesError> { self.call("revealFile", serde_json::json!([session_id, { "path": path }])).map(|_| ()) }
    fn suggest_files(&self, workspace_id: &str, query: &str, limit: usize) -> Result<Vec<WorkspaceFileItem>, WorkspaceFilesError> {
        workspace_file_items(self.call("suggestFiles", serde_json::json!([workspace_id, { "query": query, "limit": limit }]))?)
    }
    fn search_files(&self, workspace_id: &str, query: &str, limit: usize) -> Result<Vec<WorkspaceFileItem>, WorkspaceFilesError> {
        workspace_file_items(self.call("searchFiles", serde_json::json!([workspace_id, { "query": query, "limit": limit }]))?)
    }
    fn suggest_files_at_roots(&self, host_id: Option<&str>, roots: &[String], query: &str, limit: usize) -> Result<Vec<WorkspaceFileItem>, WorkspaceFilesError> {
        workspace_file_items(self.device_call(host_id, "suggestFilesAtRoots", serde_json::json!([roots, { "query": query, "limit": limit }]))?)
    }
}

fn is_absolute_local_path(path: &str) -> bool {
    if path.starts_with('/') || path.starts_with("\\\\") {
        return true;
    }
    let bytes = path.as_bytes();
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/')
}

fn strip_file_url(candidate: &str) -> Option<String> {
    if candidate.len() >= 5 && candidate[..5].eq_ignore_ascii_case("file:") {
        let rest = candidate[5..].trim_start_matches('/');
        if rest.is_empty() {
            return None;
        }
        return Some(format!("/{rest}"));
    }
    Some(candidate.to_string())
}

fn expand_tilde(path: &str, home: &str) -> String {
    if path == "~" {
        return home.to_string();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return format!("{}/{}", home.trim_end_matches(['/', '\\']), rest);
    }
    path.to_string()
}

fn path_relative_to(path: &str, cwd: &str) -> Option<String> {
    let norm_path = path.replace('\\', "/");
    let norm_cwd = cwd.replace('\\', "/").trim_end_matches('/').to_string();
    if norm_path == norm_cwd {
        return Some(String::new());
    }
    let prefix = format!("{norm_cwd}/");
    norm_path.strip_prefix(&prefix).map(str::to_string)
}

#[derive(Clone, Debug, Default)]
pub struct WorkspaceFilesState {
    pub image_blob_cache: ImageBlobCache,
    pub suggest_unavailable: bool,
    pub git_status_seq: std::collections::BTreeMap<String, u64>,
    pub file_tree_seq: std::collections::BTreeMap<String, u64>,
    pub file_tree_loading: std::collections::BTreeSet<String>,
    pub file_tree_expanded: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    pub file_tree_children: std::collections::BTreeMap<String, std::collections::BTreeMap<String, Vec<Value>>>,
    pub last_session_cwds: std::collections::BTreeMap<String, String>,
}

impl WorkspaceFilesState {
    pub fn session_host_id(&self, host: &dyn WorkspaceFilesHost, session: Option<&WorkspaceSessionView>) -> Option<String> {
        if let Some(s) = session {
            if s.host_id.is_some() {
                return s.host_id.clone();
            }
            if let Some(ws_id) = s.workspace_id.as_deref() {
                return host.workspace_host_id(ws_id);
            }
            return None;
        }
        host.active_workspace_id().and_then(|id| host.workspace_host_id(&id))
    }

    pub fn workspace_machine_api<'a>(&self, host: &'a dyn WorkspaceFilesHost, workspace_id: Option<&str>) -> Option<String> {
        workspace_id.and_then(|id| host.workspace_host_id(id))
    }

    pub fn stream_image_blob<F>(&mut self, key: &str, load: F) -> Option<String>
    where
        F: FnOnce() -> Result<HttpBinaryResponse, WorkspaceFilesError>,
    {
        if let Some(existing) = self.image_blob_cache.url(key).map(str::to_string) {
            return self.image_blob_cache.get_or_insert(key, || Some((existing, 0)));
        }
        let blob = load().ok()?;
        if blob.bytes.len() > IMAGE_STREAM_MAX_BYTES {
            return None;
        }
        let url = format!("data:{};base64,{}", blob.mime, crate::packages::app_core::src::api::daemon::client::blob_to_base64(&blob.bytes));
        self.image_blob_cache.get_or_insert(key, || Some((url, blob.bytes.len())))
    }

    pub fn suggest_in_workspace(
        &mut self,
        host: &dyn WorkspaceFilesHost,
        workspace_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<WorkspaceFileItem>, WorkspaceFilesError> {
        if !self.suggest_unavailable {
            match host.suggest_files(workspace_id, query, limit) {
                Ok(items) => return Ok(items),
                Err(err) if matches!(suggest_route(false, err.code), SuggestRoute::Search) => {
                    self.suggest_unavailable = true;
                }
                Err(err) => return Err(err),
            }
        }
        host.search_files(workspace_id, query, limit)
    }

    pub fn suggest_at_roots(
        &self,
        host: &dyn WorkspaceFilesHost,
        host_id: Option<&str>,
        roots: &[String],
        query: &str,
        limit: usize,
    ) -> Result<Vec<WorkspaceFileItem>, WorkspaceFilesError> {
        match host.suggest_files_at_roots(host_id, roots, query, limit) {
            Ok(items) => Ok(items),
            Err(err) if roots.len() > 1 && err.code.is_some() => {
                let work_dir = roots[0].clone();
                let mut filtered = vec![work_dir];
                for root in &roots[1..] {
                    if host.suggest_files_at_roots(host_id, std::slice::from_ref(root), query, 1).is_ok() {
                        filtered.push(root.clone());
                    }
                }
                host.suggest_files_at_roots(host_id, &filtered, query, limit)
            }
            Err(err) => Err(err),
        }
    }

    pub fn load_git_status(&mut self, host: &mut dyn WorkspaceFilesHost, session_id: &str, root: Option<&str>, aborted: bool) {
        if aborted {
            return;
        }
        let request_key = match root {
            None => session_id.to_string(),
            Some(r) => format!("{session_id}\0{r}"),
        };
        let seq = self.git_status_seq.get(&request_key).copied().unwrap_or(0) + 1;
        self.git_status_seq.insert(request_key.clone(), seq);
        let checkout = if root.is_none() { host.session(session_id) } else { None };
        let is_current = |state: &Self| !aborted && state.git_status_seq.get(&request_key).copied() == Some(seq);

        let update_availability = |host: &mut dyn WorkspaceFilesHost, state: &Self, missing: bool, branch_missing: bool| {
            let Some(ref co) = checkout else { return; };
            if !co.worktree_ready || !is_current(state) {
                return;
            }
            let Some(ref path) = co.worktree_path else { return; };
            if path.is_empty() {
                return;
            }
            host.set_worktree_availability(session_id, co, missing, branch_missing);
        };

        match host.get_git_status(session_id, root) {
            Ok(result) => {
                if !is_current(self) {
                    return;
                }
                host.set_session_git_status(session_id, root, result.clone());
                if root.is_some() {
                    return;
                }
                if checkout.as_ref().is_some_and(|co| co.worktree_missing || co.worktree_branch_missing) {
                    update_availability(host, self, false, false);
                }
                let pr = to_session_pull_request(result.get("pullRequest"));
                let prev = checkout.as_ref().and_then(|co| co.pull_request.as_ref());
                if !same_pull_request(prev, pr.as_ref()) {
                    host.set_session_pull_request(session_id, pr);
                }
            }
            Err(err) if err.is_dir_not_found() && is_current(self) => {
                let Some(ref co) = checkout else { return; };
                if !co.worktree_ready || co.worktree_path.as_deref().unwrap_or("").is_empty() {
                    return;
                }
                if let Ok(Some(fresh)) = host.get_session(session_id) {
                    if fresh.id == session_id && fresh.worktree_ready && fresh.worktree_path == co.worktree_path {
                        update_availability(host, self, fresh.worktree_missing, fresh.worktree_branch_missing);
                    }
                }
            }
            Err(_) => {}
        }
    }

    pub fn load_file_tree_children(&mut self, host: &dyn WorkspaceFilesHost, session_id: &str, path: &str, workspace: Option<&FileTreeScope>) {
        let key = format!("{session_id}:{path}");
        if self.file_tree_loading.contains(&key) {
            return;
        }
        let seq = self.file_tree_seq.get(&key).copied().unwrap_or(0) + 1;
        self.file_tree_seq.insert(key.clone(), seq);
        self.file_tree_loading.insert(key.clone());
        let result = match workspace {
            None => host.list_directory(session_id, path),
            Some(scope) => host.list_workspace_directory(scope.workspace_id.as_deref().unwrap_or(&scope.root), path),
        };
        if self.file_tree_seq.get(&key).copied() == Some(seq) {
            if let Ok(items) = result {
                self.file_tree_children
                    .entry(session_id.to_string())
                    .or_default()
                    .insert(path.to_string(), items);
            }
            self.file_tree_loading.remove(&key);
        }
    }

    pub fn toggle_file_tree_dir_loaded(&mut self, host: &dyn WorkspaceFilesHost, session_id: &str, path: &str, workspace: Option<&FileTreeScope>) {
        let expanded = self.file_tree_expanded.entry(session_id.to_string()).or_default();
        if toggle_file_tree_dir(expanded, path) {
            let has_children = self.file_tree_children.get(session_id).is_some_and(|m| m.contains_key(path));
            if !has_children {
                self.load_file_tree_children(host, session_id, path, workspace);
            }
        }
    }

    pub fn refresh_file_tree(&mut self, host: &dyn WorkspaceFilesHost, session_id: &str, workspace: Option<&FileTreeScope>) {
        let paths: Vec<String> = self
            .file_tree_expanded
            .get(session_id)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        if let Some(children) = self.file_tree_children.get_mut(session_id) {
            children.retain(|k, _| paths.iter().any(|p| p == k));
        }
        for path in paths {
            self.load_file_tree_children(host, session_id, &path, workspace);
        }
    }

    pub fn on_session_moved(&mut self, host: &mut dyn WorkspaceFilesHost, sid: &str) {
        if host.active_session_id().as_deref() != Some(sid) {
            self.file_tree_expanded.remove(sid);
            self.file_tree_children.remove(sid);
            host.clear_session_git_status(sid);
            return;
        }
        self.load_git_status(host, sid, None, false);
        if self.file_tree_children.remove(sid).is_none() && !self.file_tree_expanded.contains_key(sid) {
            return;
        }
        self.refresh_file_tree(host, sid, None);
    }

    pub fn observe_session_moves(&mut self, host: &mut dyn WorkspaceFilesHost) -> Vec<String> {
        let next: std::collections::BTreeMap<String, String> = host.all_sessions().into_iter().collect();
        let mut moved = Vec::new();
        for (sid, cwd) in &next {
            if let Some(prev) = self.last_session_cwds.get(sid) {
                if prev != cwd {
                    moved.push(sid.clone());
                }
            }
        }
        self.last_session_cwds = next;
        for sid in &moved {
            self.on_session_moved(host, sid);
        }
        moved
    }

    pub fn read_workspace_file_blob(&self, host: &dyn WorkspaceFilesHost, path: &str, prefix_bytes: Option<usize>) -> Result<Option<HttpBinaryResponse>, WorkspaceFilesError> {
        if let Some(sid) = host.active_session_id() {
            return host.download_session_file(&sid, path, prefix_bytes, Some(IMAGE_STREAM_MAX_BYTES)).map(Some);
        }
        let Some((root, host_id)) = host.visible_workspace() else { return Ok(None); };
        if root.is_empty() { return Ok(None); }
        let abs = if is_absolute_local_path(path) {
            path.to_string()
        } else {
            format!("{}/{}", root.trim_end_matches(['/', '\\']), path)
        };
        host.download_host_file(host_id.as_deref(), &abs, prefix_bytes, Some(IMAGE_STREAM_MAX_BYTES)).map(Some)
    }

    pub fn read_host_file_content(&self, host: &dyn WorkspaceFilesHost, path: &str) -> Result<ReadHostFileResult, WorkspaceFilesError> {
        let host_id = self.workspace_machine_api(host, host.active_workspace_id().as_deref());
        host.read_host_file_content(host_id.as_deref(), path)
    }

    pub fn probe_workspace_path(&self, host: &dyn WorkspaceFilesHost, path: &str, kind: &str) -> bool {
        let Some(sid) = host.active_session_id() else {
            let abs = if is_absolute_local_path(path) {
                path.to_string()
            } else {
                let Some(wid) = host.active_workspace_id() else { return true; };
                let Some(root) = host.workspace_root(&wid) else { return true; };
                format!("{}/{}", root.trim_end_matches(['/', '\\']), path)
            };
            return match self.read_host_file_content(host, &abs) {
                Ok(_) => true,
                Err(err) => !err.is_path_not_found(),
            };
        };
        if is_absolute_local_path(path) {
            return match self.read_host_file_content(host, path) {
                Ok(_) => true,
                Err(err) => !err.is_path_not_found(),
            };
        }
        let res = if kind == "folder" {
            host.list_directory(&sid, path).map(|_| ())
        } else {
            host.read_file(&sid, path, 1).map(|_| ())
        };
        match res {
            Ok(()) => true,
            Err(err) => !err.is_path_not_found(),
        }
    }

    pub fn get_file_download_url(&self, host: &dyn WorkspaceFilesHost, path: &str) -> Option<String> {
        let sid = host.active_session_id()?;
        host.get_file_download_url(&sid, path)
    }

    pub fn open_workspace_file(&self, host: &mut dyn WorkspaceFilesHost, path: &str, line: Option<usize>) -> bool {
        let Some(sid) = host.active_session_id() else { return false; };
        match host.open_file(&sid, path, line) {
            Ok(()) => true,
            Err(err) => {
                host.push_operation_failure("openFile", &err.message, &sid);
                false
            }
        }
    }

    pub fn reveal_workspace_file(&self, host: &mut dyn WorkspaceFilesHost, path: &str) -> bool {
        let Some(sid) = host.active_session_id() else { return false; };
        match host.reveal_file(&sid, path) {
            Ok(()) => true,
            Err(err) => {
                host.push_operation_failure("revealFile", &err.message, &sid);
                false
            }
        }
    }

    pub fn resolve_local_image(&mut self, host: &dyn WorkspaceFilesHost, candidate: &str) -> Option<String> {
        let sid = host.active_session_id()?;
        let session = host.session(&sid);
        let host_id = self.session_host_id(host, session.as_ref());
        let mut path = strip_file_url(candidate)?;
        if path == "~" || path.starts_with("~/") {
            let home = host.fs_home(host_id.as_deref())?;
            if home.is_empty() {
                return None;
            }
            path = expand_tilde(&path, &home);
        }
        let relative = if is_absolute_local_path(&path) {
            session.as_ref().and_then(|s| path_relative_to(&path, &s.cwd))
        } else {
            None
        };
        if is_absolute_local_path(&path) && relative.is_none() {
            match host.read_host_file_content(host_id.as_deref(), &path) {
                Ok(result) => {
                    if !result.is_binary || result.encoding != "base64" {
                        return None;
                    }
                    return Some(format!("data:{};base64,{}", result.mime, result.content));
                }
                Err(err) if !err.is_image_too_large() => return None,
                Err(_) => {}
            }
            let key = format!("{}\0{}", host_id.as_deref().unwrap_or(""), path);
            let h = host_id.as_deref();
            return self.stream_image_blob(&key, || host.download_host_file(h, &path, None, Some(IMAGE_STREAM_MAX_BYTES)));
        }
        let session_path = relative.unwrap_or(path);
        match host.read_file(&sid, &session_path, IMAGE_READ_MAX_BYTES) {
            Ok(result) => {
                if !result.is_binary || result.encoding != "base64" {
                    return None;
                }
                if !result.truncated {
                    return Some(format!("data:{};base64,{}", result.mime, result.content));
                }
            }
            Err(err) if !err.is_image_too_large() => return None,
            Err(_) => {}
        }
        let key = format!("{sid}\0{session_path}");
        self.stream_image_blob(&key, || host.download_session_file(&sid, &session_path, None, Some(IMAGE_STREAM_MAX_BYTES)))
    }

    pub fn resolve_image_url(&mut self, host: &dyn WorkspaceFilesHost, src: &str) -> String {
        let lower = src.to_ascii_lowercase();
        if lower.starts_with("https:") || lower.starts_with("http:") || lower.starts_with("data:") || lower.starts_with("blob:") {
            return src.to_string();
        }
        self.resolve_local_image(host, src).unwrap_or_else(|| src.to_string())
    }

    pub fn search_files_with_root(&mut self, host: &dyn WorkspaceFilesHost, query: &str, root: Option<&str>) -> Vec<WorkspaceFileItem> {
        let session = host.active_session_id().and_then(|sid| host.session(&sid));
        let workspace_id = match &session {
            None => host.active_workspace_id(),
            Some(s) => s.workspace_id.clone(),
        };
        let target_ws_id = workspace_id.as_deref().unwrap_or("");
        if root.unwrap_or(target_ws_id).is_empty() {
            return Vec::new();
        }
        let roots: Vec<String> = match root {
            Some(r) => vec![r.to_string()],
            None => match &session {
                None => Vec::new(),
                Some(s) => roots_unless_in_primary(s.workspace_root.as_deref(), &s.panel_root, &s.panel_roots),
            },
        };
        let result = if !roots.is_empty() {
            let host_id = self.workspace_machine_api(host, workspace_id.as_deref());
            self.suggest_at_roots(host, host_id.as_deref(), &roots, query, 20)
        } else {
            self.suggest_in_workspace(host, target_ws_id, query, 20)
        };
        result.unwrap_or_default()
    }

    pub fn reset_files_search(&mut self) {
        reset_files_search(&mut self.suggest_unavailable);
    }
}

pub fn use_workspace_files() -> WorkspaceFilesState {
    WorkspaceFilesState::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn desktop_file_host_routes_directory_search_and_device_requests() {
        use crate::packages::app_client::src::client::deps::KimiWebApi;
        struct Api { requests: std::sync::Mutex<Vec<(String, Value)>>, missing_suggest: bool }
        impl KimiWebApi for Api {
            fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
                self.requests.lock().unwrap().push((method.into(), params.clone()));
                match method {
                    "suggestFiles" if self.missing_suggest => Err("HTTP 404: missing endpoint".into()),
                    "listDirectory" => Ok(json!({ "items": [{ "path": "src/main.rs", "kind": "file" }] })),
                    "suggestFiles" | "searchFiles" | "suggestFilesAtRoots" => Ok(json!({ "items": [{ "path": "src/main.rs", "name": "main.rs", "kind": "file", "matchPositions": [4, 5] }] })),
                    "getFsHome" => Ok(json!({ "home": "/remote/home" })),
                    "openFile" | "revealFile" => Ok(Value::Null),
                    method => Err(format!("unexpected method {method}")),
                }
            }
        }
        let api = std::sync::Arc::new(Api { requests: Default::default(), missing_suggest: true });
        let remote = std::sync::Arc::new(Api { requests: Default::default(), missing_suggest: false });
        let mut host = DesktopWorkspaceFilesHost { api: Some(api.clone()), ..Default::default() };
        host.device_apis.insert(Some("remote-host".into()), remote.clone());
        let mut files = use_workspace_files();
        files.load_file_tree_children(&host, "directory-session", "src", None);
        assert_eq!(files.file_tree_children["directory-session"]["src"][0]["path"], "src/main.rs");
        assert!(files.file_tree_loading.is_empty());
        for _ in 0..2 {
            let items = files.suggest_in_workspace(&host, "workspace-one", "ma", 20).unwrap();
            assert_eq!(items[0].match_positions, vec![4, 5]);
        }
        assert_eq!(host.suggest_files_at_roots(Some("remote-host"), &["/remote/project".into()], "ma", 20).unwrap()[0].path, "src/main.rs");
        assert_eq!(host.fs_home(Some("remote-host")).as_deref(), Some("/remote/home"));
        host.open_file("directory-session", "src/main.rs", Some(7)).unwrap();
        host.reveal_file("directory-session", "src/main.rs").unwrap();
        let requests = api.requests.lock().unwrap();
        assert_eq!(requests[0], ("listDirectory".into(), json!(["directory-session", { "path": "src", "showHidden": true, "allowIgnoredGlobs": [".tmp", ".tmp/**"], "allowExternalSymlinks": true }])));
        assert_eq!(requests.iter().filter(|(method, _)| method == "suggestFiles").count(), 1);
        assert_eq!(requests.iter().filter(|(method, _)| method == "searchFiles").count(), 2);
        assert_eq!(requests[4], ("openFile".into(), json!(["directory-session", { "path": "src/main.rs", "line": 7 }])));
        assert_eq!(remote.requests.lock().unwrap()[0], ("suggestFilesAtRoots".into(), json!([["/remote/project"], { "query": "ma", "limit": 20 }])));
    }

    #[core::prelude::v1::test]
    fn desktop_file_host_commits_git_and_matching_worktree_state() {
        use crate::packages::app_client::src::stores::{files, sessions};
        use crate::packages::app_core::src::api::types::AppSession;
        let sid = "workspace-file-host-state";
        let mut session = AppSession { id: sid.into(), cwd: "/project".into(), ..Default::default() };
        session.worktree.path = "/worktree".into();
        session.worktree.setup.status = "ready".into();
        sessions::append_session(session);
        let mut host = DesktopWorkspaceFilesHost::default();
        let checkout = host.session(sid).unwrap();
        let mut different = checkout.clone();
        different.worktree_path = Some("/different".into());
        host.set_worktree_availability(sid, &different, true, true);
        assert!(!host.session(sid).unwrap().worktree_missing);
        host.set_worktree_availability(sid, &checkout, true, false);
        assert!(host.session(sid).unwrap().worktree_missing);
        sessions::update_session(sid, |session| {
            let mut next = session.clone(); next.worktree.setup.startedAt = "next-setup".into(); next
        });
        host.set_worktree_availability(sid, &checkout, false, false);
        assert!(host.session(sid).unwrap().worktree_missing);
        host.set_session_pull_request(sid, Some(PullRequest { number: 12, state: "open".into(), url: "https://example.test/pr/12".into() }));
        assert_eq!(host.session(sid).unwrap().pull_request.unwrap().number, 12);
        host.set_session_git_status(sid, Some("/worktree"), json!({ "branch": "feature", "ahead": 2, "behind": 1, "entries": { "src/main.rs": "M" }, "additions": 3, "deletions": 4, "detached": false }));
        let status = files::files_store().git_status_for_root(sid, "/worktree").unwrap();
        assert_eq!(status.branch, "feature");
        assert_eq!(status.entries["src/main.rs"], "M");
        host.clear_session_git_status(sid);
        assert!(files::files_store().git_status_for_root(sid, "/worktree").is_none());
        sessions::remove_session(sid);
    }

    #[core::prelude::v1::test]
    fn normalizes_and_compares_pull_requests() {
        let open = json!({ "number": 1, "state": "open", "url": "u" });
        let normalized = to_session_pull_request(Some(&open)).unwrap();
        assert_eq!(normalized, PullRequest { number: 1, state: "open".into(), url: "u".into() });
        assert!(to_session_pull_request(None).is_none());
        assert!(to_session_pull_request(Some(&Value::Null)).is_none());
        assert!(to_session_pull_request(Some(&json!({ "number": 1, "state": "weird", "url": "u" }))).is_none());
        assert!(to_session_pull_request(Some(&json!({ "state": "open", "url": "u" }))).is_none());
        assert!(same_pull_request(None, None));
        assert!(!same_pull_request(None, Some(&normalized)));
        assert!(same_pull_request(Some(&normalized), Some(&normalized.clone())));
        assert!(!same_pull_request(Some(&normalized), Some(&PullRequest { state: "closed".into(), ..PullRequest { number: 1, state: "open".into(), url: "u".into() } })));
    }

    #[core::prelude::v1::test]
    fn classifies_too_large_errors() {
        assert!(is_image_too_large_error(&FileReadError { is_file_too_large: true, api_code: None }));
        assert!(is_image_too_large_error(&FileReadError { is_file_too_large: false, api_code: Some(FS_TOO_LARGE_CODE) }));
        assert!(!is_image_too_large_error(&FileReadError { is_file_too_large: false, api_code: Some(404) }));
    }

    #[core::prelude::v1::test]
    fn caches_images_with_lru_and_limits() {
        let mut cache = ImageBlobCache::new();
        assert_eq!(cache.get_or_insert("a", || Some(("blob:a".into(), 10))), Some("blob:a".into()));
        assert_eq!(cache.get_or_insert("b", || Some(("blob:b".into(), 10))), Some("blob:b".into()));
        // A hit refreshes recency.
        assert_eq!(cache.get_or_insert("a", || None), Some("blob:a".into()));
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.bytes(), 20);
        // Oversized blobs are dropped.
        assert_eq!(cache.get_or_insert("huge", || Some(("blob:h".into(), IMAGE_STREAM_MAX_BYTES + 1))), None);
        // The entry cap evicts the least recently used.
        for index in 0..IMAGE_BLOB_CACHE_MAX_ENTRIES {
            cache.get_or_insert(&format!("k{index}"), || Some((format!("blob:{index}"), 1)));
        }
        assert!(cache.len() <= IMAGE_BLOB_CACHE_MAX_ENTRIES);
        assert!(!cache.revoked.is_empty());
        // The byte cap keeps at least one entry.
        let mut heavy = ImageBlobCache::new();
        heavy.get_or_insert("one", || Some(("blob:1".into(), IMAGE_STREAM_MAX_BYTES)));
        assert_eq!(heavy.len(), 1);
        heavy.get_or_insert("two", || Some(("blob:2".into(), IMAGE_STREAM_MAX_BYTES)));
        assert_eq!(heavy.len(), 1);
        assert_eq!(heavy.url("two"), Some("blob:2"));
    }

    #[core::prelude::v1::test]
    fn routes_suggest_fallbacks() {
        assert_eq!(suggest_route(false, None), SuggestRoute::Suggest);
        assert_eq!(suggest_route(false, Some(404)), SuggestRoute::Search);
        assert_eq!(suggest_route(false, Some(500)), SuggestRoute::Rethrow);
        assert_eq!(suggest_route(true, Some(500)), SuggestRoute::Search);
        assert_eq!(reachable_roots_retry(1, &[false]), None);
        assert_eq!(reachable_roots_retry(3, &[true, false, true]), Some(vec![true, false, true]));

        assert!(roots_unless_in_primary(Some("/repo/"), "/repo", &["/a".into()]).is_empty());
        assert_eq!(roots_unless_in_primary(Some("/repo"), "/wt", &["/a".into()]), vec!["/a".to_string()]);
        let mut expanded = std::collections::BTreeSet::new();
        assert!(toggle_file_tree_dir(&mut expanded, "src"));
        assert!(!toggle_file_tree_dir(&mut expanded, "src"));
        let mut unavailable = true;
        reset_files_search(&mut unavailable);
        assert!(!unavailable);
    }
}
