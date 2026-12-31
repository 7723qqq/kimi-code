//! Port of `packages/app-client/src/stores/sessionInfo.ts` (529 lines).
//!
//! The TS store is a Pinia store that reads `sessionsStore` / `workspacesStore`,
//! awaits git-status, pull-request and context-summary batches and guards every
//! response with per-session generations. Rust keeps the whole state machine
//! (folder states, loading flags, request identities, generations, in-flight
//! loads, queued refreshes and the context summary state) and injects the two
//! boundaries as small host traits: `SessionInfoApi` for the daemon calls and
//! `SessionInfoSessions` for the session/workspace store reads.
//!
//! Promise choreography maps to tokens: a load is `begin_*` (records the
//! in-flight token and runs the request) plus `settle_*` (the `.finally`
//! cleanup and the queued-refresh continuation). `load` / `load_context` run
//! both halves at once, exactly like awaiting the TS promise.
//!
//! `GitStatusEntry`'s optional TS fields are concrete in the shared Rust port,
//! so the destructured-away `pullRequestStatus` / `pullRequestError` are
//! represented by empty strings.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::packages::app_client::src::composables::useSessionInfo::WorktreeMissingSync;use crate::packages::app_client::src::stores::models::{AbortSignal, ReadRequestOptions};
use crate::packages::app_core::src::api::errors::{
    is_daemon_api_error, DaemonError, FS_DIRECTORY_NOT_FOUND_CODE, FS_GIT_UNAVAILABLE_CODE,
};
use crate::packages::app_core::src::api::types::{
    AppSession, AppSessionWorktree, GitBatchError, GitStatusEntry, PullRequestBatchResult,
    SessionContextSummary,
};
use crate::packages::app_core::src::client::workspace_folders::WorkspaceFolder;
use crate::packages::app_core::src::lib::session_worktree::{SessionWorktree, WorktreeSetup};

pub const TS_SOURCE: &str = "packages/app-client/src/stores/sessionInfo.ts";
pub const TS_LINES: usize = 529;

pub const TS_FUNCTIONS: &[&str] = &["sessionInfoStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SessionFolderInfoRow", "interface"),
    ("SessionInfoRefreshError", "interface"),
    ("SessionFolderGitState", "type"),
    ("SessionContextInfoState", "type"),
    ("KimiContextSummaryGetter", "type"),
    ("sessionInfoStore", "function"),
];

/// `options?.background ?? true`: the shared options type carries a plain
/// `bool`, so the caller passes the already-defaulted value.
pub fn effective_background(background: bool) -> bool {
    background
}

/// `options?.signal?.aborted === true` for the shared options type.
pub fn options_aborted(options: Option<&ReadRequestOptions>) -> bool {
    options
        .and_then(|options| options.signal.as_ref())
        .map(AbortSignal::aborted)
        .unwrap_or(false)
}

/// `SessionFolderGitState`.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionFolderGitState {
    Loading,
    Ready { value: GitStatusEntry },
    NonGit,
    Missing,
    Error { output: Option<String> },
}

impl Default for SessionFolderGitState {
    fn default() -> Self {
        Self::Loading
    }
}

impl SessionFolderGitState {
    pub fn status(&self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Ready { .. } => "ready",
            Self::NonGit => "non-git",
            Self::Missing => "missing",
            Self::Error { .. } => "error",
        }
    }

    pub fn ready_value(&self) -> Option<&GitStatusEntry> {
        match self {
            Self::Ready { value } => Some(value),
            _ => None,
        }
    }

    pub fn error_output(&self) -> Option<&str> {
        match self {
            Self::Error { output } => output.as_deref(),
            _ => None,
        }
    }
}

/// `SessionFolderInfoRow` (`WorkspaceFolder` plus the git row fields).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionFolderInfoRow {
    pub path: String,
    pub primary: bool,
    pub state: SessionFolderGitState,
    pub statusLoading: bool,
    pub pullRequestLoading: bool,
}

/// `SessionInfoRefreshError`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionInfoRefreshError {
    pub output: String,
}

/// `SessionContextInfoState`.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionContextInfoState {
    Loading { value: Option<SessionContextSummary> },
    Ready { value: SessionContextSummary },
    Error { message: String, value: Option<SessionContextSummary> },
}

impl Default for SessionContextInfoState {
    fn default() -> Self {
        Self::Loading { value: None }
    }
}

impl SessionContextInfoState {
    /// The carried-over summary, if any.
    pub fn value(&self) -> Option<&SessionContextSummary> {
        match self {
            Self::Loading { value } | Self::Error { value, .. } => value.as_ref(),
            Self::Ready { value } => Some(value),
        }
    }
}

/// The `{ code?, output }` argument of `setFolderLoadError`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitLoadError {
    pub code: Option<f64>,
    pub output: String,
}

/// `GitStatusBatchResult` with typed maps. The app-core port keeps the batch
/// payloads as `Value`; the store consumes the typed shape the TS store sees.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitStatusBatch {
    pub results: BTreeMap<String, GitStatusEntry>,
    pub errors: BTreeMap<String, GitBatchError>,
}

/// `KimiContextSummaryGetter`: `(sessionId, agentId?, options?) => Promise<SessionContextSummary>`.
pub type KimiContextSummaryGetter = Box<
    dyn Fn(
        &str,
        Option<&str>,
        Option<&ReadRequestOptions>,
    ) -> Result<SessionContextSummary, SessionInfoApiError>,
>;

/// Caught error value: an `Error` (name + message) or `String(error)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionInfoApiError {
    pub name: Option<String>,
    pub message: String,
    /// The structured daemon error, when the boundary has one, so
    /// `isDaemonApiError(error)` can expose its code.
    pub daemon: Option<DaemonError>,
}

impl SessionInfoApiError {
    /// `String(error)` / an `Error` with no daemon shape.
    pub fn from_message(message: impl Into<String>) -> Self {
        Self {
            name: None,
            message: message.into(),
            daemon: None,
        }
    }

    pub fn from_daemon(error: DaemonError) -> Self {
        Self {
            name: Some("DaemonApiError".to_string()),
            message: error.message(),
            daemon: Some(error),
        }
    }

    /// An `Error` named `AbortError`.
    pub fn aborted(message: impl Into<String>) -> Self {
        Self {
            name: Some("AbortError".to_string()),
            message: message.into(),
            daemon: None,
        }
    }

    /// `error instanceof Error && error.name === 'AbortError'`.
    pub fn is_abort(&self) -> bool {
        self.name.as_deref() == Some("AbortError")
    }

    /// `isDaemonApiError(error) ? error.code : undefined`.
    pub fn code(&self) -> Option<f64> {
        let error = self.daemon.as_ref()?;
        if !is_daemon_api_error(error) {
            return None;
        }
        match error {
            DaemonError::Api(api) => api.code.map(|code| code as f64),
            _ => None,
        }
    }
}

/// The `getKimiWebApi()` calls this store makes, as typed methods.
pub trait SessionInfoApi {
    /// `getGitStatusBatch(sessionId, { roots, includePullRequest }, options)`.
    fn get_git_status_batch(
        &self,
        session_id: &str,
        roots: &[String],
        include_pull_request: bool,
        options: Option<&ReadRequestOptions>,
    ) -> Result<GitStatusBatch, SessionInfoApiError>;

    /// `getPullRequestBatch(sessionId, { roots }, options)`.
    fn get_pull_request_batch(
        &self,
        session_id: &str,
        roots: &[String],
        options: Option<&ReadRequestOptions>,
    ) -> Result<PullRequestBatchResult, SessionInfoApiError>;

    /// `typeof api.getSessionContextSummary === 'function'` together with its
    /// result: `None` is the unavailable method (the TS store returns silently).
    fn get_session_context_summary(
        &self,
        session_id: &str,
        agent_id: Option<&str>,
        options: Option<&ReadRequestOptions>,
    ) -> Option<Result<SessionContextSummary, SessionInfoApiError>> {
        let _ = (session_id, agent_id, options);
        None
    }
}

#[derive(Default)]
pub struct DesktopSessionInfoApi;

impl DesktopSessionInfoApi {
    fn call(&self, method: &str, params: Value, options: Option<&ReadRequestOptions>) -> Result<Value, SessionInfoApiError> {
        if options_aborted(options) { return Err(SessionInfoApiError::aborted("aborted")); }
        let result = crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| api.call(method, &params)).map_err(|message| {
            if let Some(code) = message.strip_prefix("api code ").and_then(|rest| rest.split_once(':')).and_then(|(code, _)| code.parse::<i64>().ok()) {
                SessionInfoApiError::from_daemon(DaemonError::Api(crate::packages::app_core::src::api::errors::DaemonApiError::new(Some(code), message, "")))
            } else { SessionInfoApiError::from_message(message) }
        });
        if options_aborted(options) { return Err(SessionInfoApiError::aborted("aborted")); }
        result
    }
}

impl SessionInfoApi for DesktopSessionInfoApi {
    fn get_git_status_batch(&self, session_id: &str, roots: &[String], include_pull_request: bool, options: Option<&ReadRequestOptions>) -> Result<GitStatusBatch, SessionInfoApiError> {
        let data = self.call("getGitStatusBatch", json!([session_id, { "roots": roots, "includePullRequest": include_pull_request }, { "background": options.map(|options| options.background).unwrap_or(true) }]), options)?;
        let results = data.get("results").and_then(Value::as_object).ok_or_else(|| SessionInfoApiError::from_message("getGitStatusBatch: missing results"))?.iter()
            .map(|(root, status)| (root.clone(), crate::packages::app_core::src::api::daemon::mappers::app_git_status_from_value(status))).collect();
        let errors = data.get("errors").and_then(Value::as_object).into_iter().flatten().map(|(root, error)| (root.clone(), GitBatchError {
            code: error.get("code").and_then(Value::as_f64).unwrap_or(0.0), msg: error.get("msg").and_then(Value::as_str).unwrap_or("").into(),
        })).collect();
        Ok(GitStatusBatch { results, errors })
    }
    fn get_pull_request_batch(&self, session_id: &str, roots: &[String], options: Option<&ReadRequestOptions>) -> Result<PullRequestBatchResult, SessionInfoApiError> {
        let data = self.call("getPullRequestBatch", json!([session_id, { "roots": roots }, { "background": options.map(|options| options.background).unwrap_or(true) }]), options)?;
        Ok(PullRequestBatchResult { results: data.get("results").cloned().unwrap_or(json!({})), statuses: data.get("statuses").cloned().unwrap_or(json!({})), errors: data.get("errors").cloned().unwrap_or(json!({})) })
    }
    fn get_session_context_summary(&self, session_id: &str, agent_id: Option<&str>, options: Option<&ReadRequestOptions>) -> Option<Result<SessionContextSummary, SessionInfoApiError>> {
        Some(self.call("getSessionContextSummary", json!([session_id, agent_id, { "background": options.map(|options| options.background).unwrap_or(true) }]), options).and_then(|data| {
            let groups = data.get("groups").and_then(Value::as_array).into_iter().flatten().map(|group| crate::packages::app_core::src::api::types::SessionContextGroup {
                role: group.get("role").and_then(Value::as_str).unwrap_or("").into(), count: group.get("count").and_then(Value::as_f64).unwrap_or(0.0), tokens: group.get("tokens").and_then(Value::as_f64).unwrap_or(0.0),
            }).collect();
            let tokens = data.get("tokens").cloned().unwrap_or(Value::Null);
            Ok(SessionContextSummary { session_id: data.get("session_id").and_then(Value::as_str).ok_or_else(|| SessionInfoApiError::from_message("context summary requires session_id"))?.into(),
                agent_id: data.get("agent_id").and_then(Value::as_str).unwrap_or("main").into(), captured_at: data.get("captured_at").and_then(Value::as_f64).unwrap_or(0.0),
                model: data.get("model").and_then(Value::as_str).unwrap_or("").into(), used: tokens.get("used").and_then(Value::as_f64).unwrap_or(0.0),
                max: tokens.get("max").and_then(Value::as_f64).unwrap_or(0.0), tokens, groups })
        }))
    }
}

/// The `sessionsStore()` / `workspacesStore()` reads and writes this store
/// performs. `workspace_for_session` is the host's
/// `workspacesStore().sessionPanelRoots(session)`: it resolves
/// `workspaceIdForSession(session)` and returns that workspace's panel roots.
pub trait SessionInfoSessions {
    fn session(&self, session_id: &str) -> Option<AppSession>;
    fn workspace_for_session(&self, session: &AppSession) -> Option<PanelRootWorkspace>;
    /// `updateSession(id, current => current.worktree === undefined ? current
    /// : { ...current, worktree: { ...current.worktree, missing } })`.
    fn update_session_worktree_missing(&mut self, session_id: &str, missing: bool);
}

/// `folderSignature`: `[[path, primary], ...]` as JSON. The `useSessionInfo`
/// composable has a same-named helper over its own local folder type; this
/// store works on the `app-core` `WorkspaceFolder`.
pub fn folder_signature(folders: &[WorkspaceFolder]) -> String {
    let pairs: Vec<Value> = folders
        .iter()
        .map(|folder| json!([folder.path, folder.primary]))
        .collect();
    Value::Array(pairs).to_string()
}

/// The `AppSession` worktree as the `app-core/lib` helpers read it.
pub fn session_worktree_view(worktree: &AppSessionWorktree) -> SessionWorktree {
    SessionWorktree {
        path: if worktree.path.is_empty() {
            None
        } else {
            Some(worktree.path.clone())
        },
        setup: WorktreeSetup {
            status: worktree
                .setup
                .status
                .as_str()
                .unwrap_or("local")
                .to_string(),
            failure: None,
        },
        missing: worktree.missing,
        branch_missing: worktree.branchMissing,
    }
}

/// `isWorktreeSession(session)` for an `AppSession`.
pub fn is_worktree_session_of(session: &AppSession) -> bool {
    is_worktree_session(Some(&session_worktree_view(&session.worktree)))
}

/// `sessionWorkingDirectory(session)` for an `AppSession`.
pub fn session_working_directory_of(session: &AppSession) -> String {
    session_working_directory(&session.cwd, Some(&session_worktree_view(&session.worktree)))
}

/// `foldersForSession`: the session's panel roots as workspace folders, with the
/// working directory first and the remaining roots as additional directories.
pub fn folders_from_session(
    session: Option<&AppSession>,
    workspace: Option<&PanelRootWorkspace>,
) -> Vec<WorkspaceFolder> {
    let Some(session) = session else {
        return Vec::new();
    };
    let roots = panel_roots(
        Some(&PanelRootSession {
            cwd: session_working_directory_of(session),
        }),
        workspace,
    );
    let additional: Vec<String> = roots.roots.iter().skip(1).cloned().collect();
    workspaceFolders(&roots.root, Some(&additional))
}

/// `syncWorktreeMissing`'s rule: only a worktree session whose cwd is the
/// primary folder, with a settled primary status, flips `worktree.missing`.
/// The outcome enum is the shared one from `useSessionInfo`.
pub fn worktree_missing_update(
    folders: &[WorkspaceFolder],
    session: Option<&AppSession>,
    primary_status: Option<&SessionFolderGitState>,
) -> WorktreeMissingSync {
    let Some(primary) = folders.iter().find(|folder| folder.primary) else {
        return WorktreeMissingSync::Skip;
    };
    let Some(session) = session else {
        return WorktreeMissingSync::Skip;
    };
    if !is_worktree_session_of(session) || session.cwd != primary.path {
        return WorktreeMissingSync::Skip;
    }
    let Some(status) = primary_status else {
        return WorktreeMissingSync::NotApplicable;
    };
    let status = status.status();
    if status != "missing" && status != "ready" && status != "non-git" {
        return WorktreeMissingSync::NotApplicable;
    }
    let missing = status == "missing";
    if session.worktree.missing == missing {
        return WorktreeMissingSync::Unchanged;
    }
    WorktreeMissingSync::Update(missing)
}

/// Outcome of `refresh`: the context and folder loads it started or joined.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RefreshOutcome {
    pub context: Option<u64>,
    pub folder: Option<u64>,
}

/// Every ref/map of the TS store closure, plus the private request counters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionInfoState {
    pub observedBySession: BTreeMap<String, Vec<WorkspaceFolder>>,
    pub foldersBySession: BTreeMap<String, Vec<WorkspaceFolder>>,
    pub stateBySession: BTreeMap<String, BTreeMap<String, SessionFolderGitState>>,
    pub pullRequestLoadingBySession: BTreeMap<String, BTreeMap<String, bool>>,
    pub refreshingBySession: BTreeMap<String, bool>,
    pub statusLoadingBySession: BTreeMap<String, bool>,
    pub statusRequestBySession: BTreeMap<String, u64>,
    pub refreshErrorBySession: BTreeMap<String, SessionInfoRefreshError>,
    /// `Record<string, true>`: the observed context sessions.
    pub observedContextBySession: BTreeSet<String>,
    pub contextBySession: BTreeMap<String, SessionContextInfoState>,
    pub generationBySession: HashMap<String, u64>,
    pub folderInFlightBySession: HashMap<String, u64>,
    pub folderQueuedRefreshBySession: HashMap<String, u64>,
    pub contextGenerationBySession: HashMap<String, u64>,
    pub contextInFlightBySession: HashMap<String, u64>,
    pub contextQueuedRefreshBySession: HashMap<String, u64>,
    folderInFlightOptionsBySession: HashMap<String, Option<ReadRequestOptions>>,
    folderQueuedRefreshOptionsBySession: HashMap<String, Option<ReadRequestOptions>>,
    contextInFlightOptionsBySession: HashMap<String, Option<ReadRequestOptions>>,
    contextQueuedRefreshOptionsBySession: HashMap<String, Option<ReadRequestOptions>>,
    /// The promise each queued refresh token continues (the in-flight
    /// promise it was chained onto).
    folderQueuedRefreshOwnerBySession: HashMap<String, u64>,
    contextQueuedRefreshOwnerBySession: HashMap<String, u64>,
    nextStatusRequest: u64,
    nextInFlight: u64,
}

/// The `kimi.sessionInfo` store over injectable host boundaries.
pub struct SessionInfoStore<'a> {
    pub state: SessionInfoState,
    api: &'a mut dyn SessionInfoApi,
    sessions: &'a mut dyn SessionInfoSessions,
}

impl<'a> SessionInfoStore<'a> {
    pub fn new(api: &'a mut dyn SessionInfoApi, sessions: &'a mut dyn SessionInfoSessions) -> Self {
        Self {
            state: SessionInfoState::default(),
            api,
            sessions,
        }
    }

    fn next_in_flight(&mut self) -> u64 {
        self.state.nextInFlight += 1;
        self.state.nextInFlight
    }

    // ----- folders -------------------------------------------------------

    /// `foldersForSession`: resolve the session, then its panel roots.
    pub fn folders_for_session(&self, session_id: &str) -> Vec<WorkspaceFolder> {
        let Some(session) = self.sessions.session(session_id) else {
            return Vec::new();
        };
        let workspace = self.sessions.workspace_for_session(&session);
        folders_from_session(Some(&session), workspace.as_ref())
    }

    /// `rows`: observed folders (or the last folders) with their git state.
    pub fn rows(&self, session_id: &str) -> Vec<SessionFolderInfoRow> {
        let folders = self
            .state
            .observedBySession
            .get(session_id)
            .or_else(|| self.state.foldersBySession.get(session_id));
        let Some(folders) = folders else {
            return Vec::new();
        };
        folders
            .iter()
            .map(|folder| SessionFolderInfoRow {
                path: folder.path.clone(),
                primary: folder.primary,
                state: self
                    .state
                    .stateBySession
                    .get(session_id)
                    .and_then(|states| states.get(&folder.path))
                    .cloned()
                    .unwrap_or_default(),
                statusLoading: self.state.statusLoadingBySession.get(session_id) == Some(&true),
                pullRequestLoading: self
                    .state
                    .pullRequestLoadingBySession
                    .get(session_id)
                    .and_then(|map| map.get(&folder.path))
                    == Some(&true),
            })
            .collect()
    }

    /// `refreshing`.
    pub fn refreshing(&self, session_id: &str) -> bool {
        self.state.refreshingBySession.get(session_id) == Some(&true)
    }

    /// `refreshError`.
    pub fn refresh_error(&self, session_id: &str) -> Option<SessionInfoRefreshError> {
        self.state.refreshErrorBySession.get(session_id).cloned()
    }

    /// `setRefreshing`: `true` records, `false` deletes.
    pub fn set_refreshing(&mut self, session_id: &str, value: bool) {
        if value {
            self.state
                .refreshingBySession
                .insert(session_id.to_string(), true);
        } else {
            self.state.refreshingBySession.remove(session_id);
        }
    }

    /// `beginStatusRequest`: a fresh request identity, marked loading.
    pub fn begin_status_request(&mut self, session_id: &str) -> u64 {
        self.state.nextStatusRequest += 1;
        let request = self.state.nextStatusRequest;
        self.state
            .statusRequestBySession
            .insert(session_id.to_string(), request);
        self.state
            .statusLoadingBySession
            .insert(session_id.to_string(), true);
        request
    }

    /// `endStatusRequest`: only the current request clears the loading flag.
    pub fn end_status_request(&mut self, session_id: &str, request: u64) {
        if self.state.statusRequestBySession.get(session_id) != Some(&request) {
            return;
        }
        self.state.statusRequestBySession.remove(session_id);
        self.state.statusLoadingBySession.remove(session_id);
    }

    /// `setPullRequestLoading`: set or clear the flag for each path.
    pub fn set_pull_request_loading(&mut self, session_id: &str, paths: &[String], loading: bool) {
        let mut next = self
            .state
            .pullRequestLoadingBySession
            .get(session_id)
            .cloned()
            .unwrap_or_default();
        for path in paths {
            if loading {
                next.insert(path.clone(), true);
            } else {
                next.remove(path);
            }
        }
        self.state
            .pullRequestLoadingBySession
            .insert(session_id.to_string(), next);
    }

    /// `setRefreshError`: `null` clears.
    pub fn set_refresh_error(&mut self, session_id: &str, output: Option<&str>) {
        match output {
            None => {
                self.state.refreshErrorBySession.remove(session_id);
            }
            Some(output) => {
                self.state.refreshErrorBySession.insert(
                    session_id.to_string(),
                    SessionInfoRefreshError {
                        output: output.to_string(),
                    },
                );
            }
        }
    }

    /// `observedFolders`.
    pub fn observed_folders(&self, session_id: &str) -> Option<&[WorkspaceFolder]> {
        self.state
            .observedBySession
            .get(session_id)
            .map(Vec::as_slice)
    }

    /// `observedFolderSessionIds`.
    pub fn observed_folder_session_ids(&self) -> Vec<String> {
        self.state.observedBySession.keys().cloned().collect()
    }

    /// `setFolderState`: `{ ...stateBySession[sessionId], [path]: state }`.
    pub fn set_folder_state(&mut self, session_id: &str, path: &str, state: SessionFolderGitState) {
        self.state
            .stateBySession
            .entry(session_id.to_string())
            .or_default()
            .insert(path.to_string(), state);
    }

    /// `setObservedFolders`: keeps per-folder state when the folder set is
    /// unchanged, otherwise resets it, then seeds loading for unknown folders.
    pub fn set_observed_folders(&mut self, session_id: &str, folders: &[WorkspaceFolder]) {
        let next_folders: Vec<WorkspaceFolder> =
            folders.iter().map(|folder| folder.clone()).collect();
        let next_signature = folder_signature(&next_folders);
        let previous_folders = self.state.foldersBySession.get(session_id).cloned();
        self.state
            .observedBySession
            .insert(session_id.to_string(), next_folders.clone());
        self.state
            .foldersBySession
            .insert(session_id.to_string(), next_folders.clone());
        if previous_folders
            .as_ref()
            .map(|previous| folder_signature(previous))
            != Some(next_signature)
        {
            self.state
                .stateBySession
                .insert(session_id.to_string(), BTreeMap::new());
            self.state
                .pullRequestLoadingBySession
                .insert(session_id.to_string(), BTreeMap::new());
            self.set_refresh_error(session_id, None);
        }
        let mut pending_pull_requests: Vec<String> = Vec::new();
        for folder in &next_folders {
            let known = self
                .state
                .stateBySession
                .get(session_id)
                .map(|states| states.contains_key(&folder.path))
                .unwrap_or(false);
            if !known {
                self.set_folder_state(session_id, &folder.path, SessionFolderGitState::Loading);
                pending_pull_requests.push(folder.path.clone());
            }
        }
        self.set_pull_request_loading(session_id, &pending_pull_requests, true);
    }

    /// `folderState`.
    pub fn folder_state(&self, session_id: &str, path: &str) -> Option<&SessionFolderGitState> {
        self.state
            .stateBySession
            .get(session_id)
            .and_then(|states| states.get(path))
    }

    /// `setFolderLoadError`: maps the daemon codes to non-git/missing, keeps an
    /// already-ready entry (returning `true`), otherwise records the error.
    pub fn set_folder_load_error(
        &mut self,
        session_id: &str,
        path: &str,
        error: &GitLoadError,
    ) -> bool {
        if error.code == Some(FS_GIT_UNAVAILABLE_CODE as f64) {
            self.set_folder_state(session_id, path, SessionFolderGitState::NonGit);
            return false;
        }
        if error.code == Some(FS_DIRECTORY_NOT_FOUND_CODE as f64) {
            self.set_folder_state(session_id, path, SessionFolderGitState::Missing);
            return false;
        }
        if self
            .folder_state(session_id, path)
            .map(SessionFolderGitState::status)
            == Some("ready")
        {
            return true;
        }
        self.set_folder_state(
            session_id,
            path,
            SessionFolderGitState::Error {
                output: Some(error.output.clone()),
            },
        );
        false
    }

    /// `nextFolderGeneration`.
    pub fn next_folder_generation(&mut self, session_id: &str) -> u64 {
        let generation = self
            .state
            .generationBySession
            .get(session_id)
            .copied()
            .unwrap_or(0)
            + 1;
        self.state
            .generationBySession
            .insert(session_id.to_string(), generation);
        generation
    }

    /// `isFolderGenerationCurrent`.
    pub fn is_folder_generation_current(&self, session_id: &str, generation: u64) -> bool {
        self.state.generationBySession.get(session_id).copied() == Some(generation)
    }

    /// `isFolderLoadCurrent`: the generation is current, the folder is still
    /// observed and the request was not aborted.
    pub fn is_folder_load_current(
        &self,
        session_id: &str,
        generation: u64,
        path: &str,
        options: Option<&ReadRequestOptions>,
    ) -> bool {
        self.is_folder_generation_current(session_id, generation)
            && self
                .state
                .observedBySession
                .get(session_id)
                .map(|folders| folders.iter().any(|folder| folder.path == path))
                .unwrap_or(false)
            && !options_aborted(options)
    }

    /// `syncWorktreeMissing`: flips the session worktree's missing flag when the
    /// primary folder state disagrees with it.
    pub fn sync_worktree_missing(&mut self, session_id: &str, folders: &[WorkspaceFolder]) {
        let session = self.sessions.session(session_id);
        let primary = folders.iter().find(|folder| folder.primary);
        let primary_status = primary
            .and_then(|folder| self.folder_state(session_id, &folder.path))
            .cloned();
        if let WorktreeMissingSync::Update(missing) = worktree_missing_update(
            folders,
            session.as_ref(),
            primary_status.as_ref(),
        ) {
            self.sessions
                .update_session_worktree_missing(session_id, missing);
        }
    }

    /// First half of `load`: sets refreshing, records the in-flight token and
    /// runs the git-status and pull-request batches.
    pub fn begin_load(
        &mut self,
        session_id: &str,
        generation: u64,
        options: Option<&ReadRequestOptions>,
    ) -> u64 {
        let folders = self
            .state
            .observedBySession
            .get(session_id)
            .cloned()
            .unwrap_or_default();
        self.set_refreshing(session_id, true);
        let token = self.next_in_flight();
        self.state
            .folderInFlightBySession
            .insert(session_id.to_string(), token);
        self.state
            .folderInFlightOptionsBySession
            .insert(session_id.to_string(), options.cloned());
        self.load_body(session_id, generation, options, &folders);
        token
    }

    /// The `.finally` of `load`: clears the in-flight entry and refreshing when
    /// this token is still current, then runs a queued refresh chained onto it.
    pub fn settle_load(&mut self, session_id: &str, token: u64) {
        if self.state.folderInFlightBySession.get(session_id) == Some(&token) {
            self.state.folderInFlightBySession.remove(session_id);
            self.state.folderInFlightOptionsBySession.remove(session_id);
            self.set_refreshing(session_id, false);
        }
        if self
            .state
            .folderQueuedRefreshOwnerBySession
            .get(session_id)
            .copied()
            != Some(token)
        {
            return;
        }
        self.state.folderQueuedRefreshBySession.remove(session_id);
        self.state.folderQueuedRefreshOwnerBySession.remove(session_id);
        let options = self
            .state
            .folderQueuedRefreshOptionsBySession
            .remove(session_id)
            .flatten();
        if self.state.observedBySession.contains_key(session_id) {
            let generation = self.next_folder_generation(session_id);
            self.load(session_id, generation, options.as_ref());
        }
    }

    /// `load`: begin plus settle.
    pub fn load(
        &mut self,
        session_id: &str,
        generation: u64,
        options: Option<&ReadRequestOptions>,
    ) -> u64 {
        let token = self.begin_load(session_id, generation, options);
        self.settle_load(session_id, token);
        token
    }

    fn load_body(
        &mut self,
        session_id: &str,
        generation: u64,
        options: Option<&ReadRequestOptions>,
        folders: &[WorkspaceFolder],
    ) {
        if folders.is_empty() {
            return;
        }
        let roots: Vec<String> = folders.iter().map(|folder| folder.path.clone()).collect();
        let request = self.begin_status_request(session_id);
        let batch = self
            .api
            .get_git_status_batch(session_id, &roots, false, options);
        self.end_status_request(session_id, request);
        let batch = match batch {
            Ok(batch) => batch,
            Err(error) => {
                self.handle_load_error(session_id, generation, options, folders, &roots, &error);
                return;
            }
        };
        let mut stale_output: Option<String> = None;
        for folder in folders {
            if !self.is_folder_load_current(session_id, generation, &folder.path, options) {
                return;
            }
            match batch.results.get(&folder.path) {
                Some(value) => {
                    let previous = self.folder_state(session_id, &folder.path).cloned();
                    let mut status = value.clone();
                    status.pullRequestStatus = String::new();
                    status.pullRequestError = String::new();
                    let next = match &previous {
                        Some(SessionFolderGitState::Ready { value: previous }) => {
                            let mut next = status;
                            next.pullRequest = previous.pullRequest.clone();
                            next.pullRequestStatus = previous.pullRequestStatus.clone();
                            next.pullRequestError = previous.pullRequestError.clone();
                            next
                        }
                        _ => status,
                    };
                    self.set_folder_state(
                        session_id,
                        &folder.path,
                        SessionFolderGitState::Ready { value: next },
                    );
                }
                None => {
                    let root_error = batch.errors.get(&folder.path);
                    let kept = self.set_folder_load_error(
                        session_id,
                        &folder.path,
                        &GitLoadError {
                            code: root_error.map(|error| error.code),
                            output: root_error
                                .map(|error| error.msg.clone())
                                .unwrap_or_default(),
                        },
                    );
                    if kept {
                        stale_output =
                            Some(root_error.map(|error| error.msg.clone()).unwrap_or_default());
                    }
                }
            }
        }
        self.set_refresh_error(session_id, stale_output.as_deref());
        self.sync_worktree_missing(session_id, folders);
        let pull_request_roots: Vec<String> = roots
            .iter()
            .filter(|root| batch.results.contains_key(*root))
            .cloned()
            .collect();
        let missing_pull_request_roots: Vec<String> = roots
            .iter()
            .filter(|root| !pull_request_roots.contains(*root))
            .cloned()
            .collect();
        self.set_pull_request_loading(session_id, &missing_pull_request_roots, false);
        if pull_request_roots.is_empty() {
            return;
        }
        let pull_requests =
            match self
                .api
                .get_pull_request_batch(session_id, &pull_request_roots, options)
            {
                Ok(pull_requests) => pull_requests,
                Err(_) => {
                    if self.is_folder_generation_current(session_id, generation) {
                        self.set_pull_request_loading(
                            session_id,
                            &pull_request_roots,
                            false,
                        );
                    }
                    return;
                }
            };
        let results = pull_requests
            .results
            .as_object()
            .cloned()
            .unwrap_or_default();
        for root in &pull_request_roots {
            let current = self.folder_state(session_id, root).cloned();
            let is_ready = matches!(current, Some(SessionFolderGitState::Ready { .. }));
            if self.is_folder_load_current(session_id, generation, root, options)
                && is_ready
                && results.contains_key(root)
            {
                let Some(SessionFolderGitState::Ready { value }) = current else {
                    continue;
                };
                let mut value = value;
                value.pullRequest = results.get(root).cloned().unwrap_or(Value::Null);
                self.set_folder_state(session_id, root, SessionFolderGitState::Ready { value });
            }
        }
        if self.is_folder_generation_current(session_id, generation) {
            self.set_pull_request_loading(session_id, &pull_request_roots, false);
        }
    }

    fn handle_load_error(
        &mut self,
        session_id: &str,
        generation: u64,
        options: Option<&ReadRequestOptions>,
        folders: &[WorkspaceFolder],
        roots: &[String],
        error: &SessionInfoApiError,
    ) {
        if error.is_abort() {
            return;
        }
        let output = error.message.clone();
        let code = error.code();
        let mut stale = false;
        for folder in folders {
            if !self.is_folder_load_current(session_id, generation, &folder.path, options) {
                return;
            }
            if self.set_folder_load_error(
                session_id,
                &folder.path,
                &GitLoadError {
                    code,
                    output: output.clone(),
                },
            ) {
                stale = true;
            }
        }
        self.set_refresh_error(session_id, if stale { Some(output.as_str()) } else { None });
        self.set_pull_request_loading(session_id, roots, false);
        self.sync_worktree_missing(session_id, folders);
    }

    /// `observe`: keeps one observed session, deduplicates an identical folder
    /// set into the in-flight load, otherwise stores the folders and loads.
    pub fn observe(&mut self, session_id: &str, folders: &[WorkspaceFolder]) -> Option<u64> {
        if folders.is_empty() {
            self.unobserve(session_id);
            return None;
        }
        let observed_ids: Vec<String> = self.state.observedBySession.keys().cloned().collect();
        for observed_id in observed_ids {
            if observed_id != session_id {
                self.unobserve(&observed_id);
            }
        }
        let next_signature = folder_signature(folders);
        if let Some(existing) = self.state.observedBySession.get(session_id) {
            if folder_signature(existing) == next_signature {
                return self
                    .state
                    .folderInFlightBySession
                    .get(session_id)
                    .copied();
            }
        }
        self.set_observed_folders(session_id, folders);
        let generation = self.next_folder_generation(session_id);
        Some(self.load(session_id, generation, None))
    }

    /// `refresh`: refresh the context when observed, join or queue a folder
    /// refresh while one is in flight, otherwise load.
    pub fn refresh(
        &mut self,
        session_id: &str,
        options: Option<&ReadRequestOptions>,
    ) -> RefreshOutcome {
        let mut outcome = RefreshOutcome::default();
        if self.is_observing_context(session_id) {
            outcome.context = self.refresh_context(session_id, options);
        }
        if !self.state.observedBySession.contains_key(session_id) {
            return outcome;
        }
        if let Some(queued) = self
            .state
            .folderQueuedRefreshBySession
            .get(session_id)
            .copied()
        {
            outcome.folder = Some(queued);
            return outcome;
        }
        if let Some(existing) = self
            .state
            .folderInFlightBySession
            .get(session_id)
            .copied()
        {
            let pending = self.next_in_flight();
            self.state
                .folderQueuedRefreshBySession
                .insert(session_id.to_string(), pending);
            self.state
                .folderQueuedRefreshOwnerBySession
                .insert(session_id.to_string(), existing);
            self.state
                .folderQueuedRefreshOptionsBySession
                .insert(session_id.to_string(), options.cloned());
            outcome.folder = Some(pending);
            return outcome;
        }
        let generation = self.next_folder_generation(session_id);
        outcome.folder = Some(self.load(session_id, generation, options));
        outcome
    }

    // ----- context -------------------------------------------------------

    /// `contextState`.
    pub fn context_state(&self, session_id: &str) -> Option<SessionContextInfoState> {
        self.state.contextBySession.get(session_id).cloned()
    }

    /// `existingContextValue`.
    pub fn existing_context_value(&self, session_id: &str) -> Option<SessionContextSummary> {
        self.state
            .contextBySession
            .get(session_id)
            .and_then(SessionContextInfoState::value)
            .cloned()
    }

    /// `isObservingContext`.
    pub fn is_observing_context(&self, session_id: &str) -> bool {
        self.state.observedContextBySession.contains(session_id)
    }

    /// `observedContextSessionIds`.
    pub fn observed_context_session_ids(&self) -> Vec<String> {
        self.state
            .observedContextBySession
            .iter()
            .cloned()
            .collect()
    }

    /// `markContextObserved`: observing plus a loading state carrying the
    /// previous summary, if any.
    pub fn mark_context_observed(&mut self, session_id: &str) {
        self.state
            .observedContextBySession
            .insert(session_id.to_string());
        let previous = self.existing_context_value(session_id);
        self.state.contextBySession.insert(
            session_id.to_string(),
            SessionContextInfoState::Loading { value: previous },
        );
    }

    /// `markContextLoading`: only rewrites the state when a value exists.
    pub fn mark_context_loading(&mut self, session_id: &str) {
        let Some(previous) = self.existing_context_value(session_id) else {
            return;
        };
        self.state.contextBySession.insert(
            session_id.to_string(),
            SessionContextInfoState::Loading {
                value: Some(previous),
            },
        );
    }

    /// `setContextState`.
    pub fn set_context_state(&mut self, session_id: &str, state: SessionContextInfoState) {
        self.state
            .contextBySession
            .insert(session_id.to_string(), state);
    }

    /// `nextContextGeneration`.
    pub fn next_context_generation(&mut self, session_id: &str) -> u64 {
        let generation = self
            .state
            .contextGenerationBySession
            .get(session_id)
            .copied()
            .unwrap_or(0)
            + 1;
        self.state
            .contextGenerationBySession
            .insert(session_id.to_string(), generation);
        generation
    }

    /// `isContextLoadCurrent`.
    pub fn is_context_load_current(
        &self,
        session_id: &str,
        generation: u64,
        options: Option<&ReadRequestOptions>,
    ) -> bool {
        self.state.contextGenerationBySession.get(session_id).copied() == Some(generation)
            && self.state.observedContextBySession.contains(session_id)
            && !options_aborted(options)
    }

    /// `isContextCurrent`.
    pub fn is_context_current(
        &self,
        session_id: &str,
        generation: u64,
        options: Option<&ReadRequestOptions>,
    ) -> bool {
        self.is_context_load_current(session_id, generation, options)
    }

    /// First half of `loadContext`: records the in-flight token, then reads the
    /// summary (background defaults to true) and stores ready/error.
    pub fn begin_context_load(
        &mut self,
        session_id: &str,
        generation: u64,
        options: Option<&ReadRequestOptions>,
    ) -> u64 {
        let token = self.next_in_flight();
        self.state
            .contextInFlightBySession
            .insert(session_id.to_string(), token);
        self.state
            .contextInFlightOptionsBySession
            .insert(session_id.to_string(), options.cloned());
        if !session_id.is_empty() {
            let effective = ReadRequestOptions {
                background: effective_background(options.map(|options| options.background).unwrap_or(true)),
                signal: options.and_then(|options| options.signal.clone()),
            };            match self
                .api
                .get_session_context_summary(session_id, None, Some(&effective))
            {
                None => {}
                Some(Ok(value)) => {
                    if self.is_context_current(session_id, generation, options) {
                        self.state.contextBySession.insert(
                            session_id.to_string(),
                            SessionContextInfoState::Ready { value },
                        );
                    }
                }
                Some(Err(error)) => {
                    if !error.is_abort() && self.is_context_current(session_id, generation, options)
                    {
                        let message = error.message.clone();
                        let value = self.existing_context_value(session_id);
                        self.state.contextBySession.insert(
                            session_id.to_string(),
                            SessionContextInfoState::Error { message, value },
                        );
                    }
                }
            }
        }
        token
    }

    /// The `.finally` of `loadContext`: clears the in-flight entry, then runs a
    /// queued reload (success or failure both continue the chain).
    pub fn settle_context_load(&mut self, session_id: &str, token: u64) {
        if self.state.contextInFlightBySession.get(session_id) == Some(&token) {
            self.state.contextInFlightBySession.remove(session_id);
            self.state.contextInFlightOptionsBySession.remove(session_id);
        }
        if self
            .state
            .contextQueuedRefreshOwnerBySession
            .get(session_id)
            .copied()
            != Some(token)
        {
            return;
        }
        self.state.contextQueuedRefreshBySession.remove(session_id);
        self.state.contextQueuedRefreshOwnerBySession.remove(session_id);
        let options = self
            .state
            .contextQueuedRefreshOptionsBySession
            .remove(session_id)
            .flatten();
        self.reload_context(session_id, options.as_ref());
    }

    /// `loadContext`: begin plus settle.
    pub fn load_context(
        &mut self,
        session_id: &str,
        generation: u64,
        options: Option<&ReadRequestOptions>,
    ) -> u64 {
        let token = self.begin_context_load(session_id, generation, options);
        self.settle_context_load(session_id, token);
        token
    }

    /// `observeContext`: keeps one observed context session and loads on a new
    /// one.
    pub fn observe_context(
        &mut self,
        session_id: &str,
        options: Option<&ReadRequestOptions>,
    ) -> Option<u64> {
        if session_id.is_empty() {
            return None;
        }
        let observed_ids: Vec<String> = self
            .state
            .observedContextBySession
            .iter()
            .cloned()
            .collect();
        for observed_id in observed_ids {
            if observed_id != session_id {
                self.unobserve_context(&observed_id);
            }
        }
        if self.is_observing_context(session_id) {
            return self
                .state
                .contextInFlightBySession
                .get(session_id)
                .copied();
        }
        self.mark_context_observed(session_id);
        let generation = self.next_context_generation(session_id);
        Some(self.load_context(session_id, generation, options))
    }

    /// `refreshContext`: joins or queues behind an in-flight context load.
    pub fn refresh_context(
        &mut self,
        session_id: &str,
        options: Option<&ReadRequestOptions>,
    ) -> Option<u64> {
        if !self.is_observing_context(session_id) {
            return None;
        }
        if let Some(queued) = self
            .state
            .contextQueuedRefreshBySession
            .get(session_id)
            .copied()
        {
            return Some(queued);
        }
        if let Some(existing) = self
            .state
            .contextInFlightBySession
            .get(session_id)
            .copied()
        {
            let pending = self.next_in_flight();
            self.state
                .contextQueuedRefreshBySession
                .insert(session_id.to_string(), pending);
            self.state
                .contextQueuedRefreshOwnerBySession
                .insert(session_id.to_string(), existing);
            self.state
                .contextQueuedRefreshOptionsBySession
                .insert(session_id.to_string(), options.cloned());
            return Some(pending);
        }
        self.reload_context(session_id, options)
    }

    /// `reloadContext`: marks loading (keeping the value) and loads again.
    pub fn reload_context(
        &mut self,
        session_id: &str,
        options: Option<&ReadRequestOptions>,
    ) -> Option<u64> {
        if !self.is_observing_context(session_id) {
            return None;
        }
        self.mark_context_loading(session_id);
        let generation = self.next_context_generation(session_id);
        Some(self.load_context(session_id, generation, options))
    }

    /// `unobserveContext`.
    pub fn unobserve_context(&mut self, session_id: &str) {
        self.state.observedContextBySession.remove(session_id);
        self.next_context_generation(session_id);
        self.state.contextInFlightBySession.remove(session_id);
        self.state.contextInFlightOptionsBySession.remove(session_id);
    }

    // ----- lifecycle -----------------------------------------------------

    /// `unobserve`: stops observing folders and invalidates the generation.
    pub fn unobserve(&mut self, session_id: &str) {
        self.state.observedBySession.remove(session_id);
        self.next_folder_generation(session_id);
        self.state.folderInFlightBySession.remove(session_id);
        self.state.folderInFlightOptionsBySession.remove(session_id);
        self.state.refreshingBySession.remove(session_id);
        self.state.statusRequestBySession.remove(session_id);
        self.state.statusLoadingBySession.remove(session_id);
    }

    /// `$resetSession`.
    pub fn reset_session(&mut self, session_id: &str) {
        self.unobserve(session_id);
        self.unobserve_context(session_id);
        self.state.folderQueuedRefreshBySession.remove(session_id);
        self.state
            .folderQueuedRefreshOptionsBySession
            .remove(session_id);
        self.state.contextQueuedRefreshBySession.remove(session_id);
        self.state
            .contextQueuedRefreshOptionsBySession
            .remove(session_id);
        self.state.foldersBySession.remove(session_id);
        self.state.stateBySession.remove(session_id);
        self.state.pullRequestLoadingBySession.remove(session_id);
        self.state.refreshErrorBySession.remove(session_id);
        self.state.contextBySession.remove(session_id);
    }

    /// `discard`.
    pub fn discard(&mut self, session_id: &str) {
        self.reset_session(session_id);
    }
}

/// `sessionInfoStore()`: the store over the injected client deps (the TS
/// function binds it to `clientPinia`).
pub fn sessionInfoStore<'a>(
    api: &'a mut dyn SessionInfoApi,
    sessions: &'a mut dyn SessionInfoSessions,
) -> SessionInfoStore<'a> {
    SessionInfoStore::new(api, sessions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::VecDeque;

    #[derive(Default)]
    struct FakeApiInner {
        status: VecDeque<Result<GitStatusBatch, SessionInfoApiError>>,
        pull: VecDeque<Result<PullRequestBatchResult, SessionInfoApiError>>,
        context: VecDeque<Option<Result<SessionContextSummary, SessionInfoApiError>>>,
        status_calls: Vec<(String, Vec<String>, bool)>,
        pull_calls: Vec<(String, Vec<String>)>,
        context_calls: Vec<(String, Option<bool>)>,
    }

    #[derive(Default)]
    struct FakeApi {
        inner: std::cell::RefCell<FakeApiInner>,
    }

    impl FakeApi {
        fn push_status(&self, result: Result<GitStatusBatch, SessionInfoApiError>) {
            self.inner.borrow_mut().status.push_back(result);
        }
        fn push_pull(&self, result: Result<PullRequestBatchResult, SessionInfoApiError>) {
            self.inner.borrow_mut().pull.push_back(result);
        }
        fn push_context(&self, result: Option<Result<SessionContextSummary, SessionInfoApiError>>) {
            self.inner.borrow_mut().context.push_back(result);
        }
    }

    impl SessionInfoApi for FakeApi {
        fn get_git_status_batch(
            &self,
            session_id: &str,
            roots: &[String],
            include_pull_request: bool,
            _options: Option<&ReadRequestOptions>,
        ) -> Result<GitStatusBatch, SessionInfoApiError> {
            let mut inner = self.inner.borrow_mut();
            inner
                .status_calls
                .push((session_id.to_string(), roots.to_vec(), include_pull_request));
            inner
                .status
                .pop_front()
                .unwrap_or_else(|| Ok(GitStatusBatch::default()))
        }

        fn get_pull_request_batch(
            &self,
            session_id: &str,
            roots: &[String],
            _options: Option<&ReadRequestOptions>,
        ) -> Result<PullRequestBatchResult, SessionInfoApiError> {
            let mut inner = self.inner.borrow_mut();
            inner
                .pull_calls
                .push((session_id.to_string(), roots.to_vec()));
            inner
                .pull
                .pop_front()
                .unwrap_or_else(|| Ok(PullRequestBatchResult::default()))
        }

        fn get_session_context_summary(
            &self,
            session_id: &str,
            _agent_id: Option<&str>,
            options: Option<&ReadRequestOptions>,
        ) -> Option<Result<SessionContextSummary, SessionInfoApiError>> {
            let mut inner = self.inner.borrow_mut();
            inner
                .context_calls
                .push((session_id.to_string(), options.map(|options| options.background)));
            inner.context.pop_front().flatten()
        }
    }

    #[derive(Default)]
    struct FakeSessions {
        by_id: BTreeMap<String, AppSession>,
        workspaces: BTreeMap<String, PanelRootWorkspace>,
        updates: Vec<(String, bool)>,
    }

    impl SessionInfoSessions for FakeSessions {
        fn session(&self, session_id: &str) -> Option<AppSession> {
            self.by_id.get(session_id).cloned()
        }
        fn workspace_for_session(&self, session: &AppSession) -> Option<PanelRootWorkspace> {
            self.workspaces
                .get(&session.workspaceId)
                .map(|workspace| PanelRootWorkspace {
                    root: workspace.root.clone(),
                    additional_dirs: workspace.additional_dirs.clone(),
                })
        }
        fn update_session_worktree_missing(&mut self, session_id: &str, missing: bool) {
            self.updates.push((session_id.to_string(), missing));
        }
    }

    fn folder(path: &str, primary: bool) -> WorkspaceFolder {
        WorkspaceFolder {
            path: path.to_string(),
            primary,
        }
    }

    fn status(branch: &str) -> GitStatusEntry {
        GitStatusEntry {
            branch: branch.to_string(),
            ..Default::default()
        }
    }

    fn status_batch(results: &[(&str, GitStatusEntry)]) -> GitStatusBatch {
        GitStatusBatch {
            results: results
                .iter()
                .map(|(path, entry)| (path.to_string(), entry.clone()))
                .collect(),
            errors: BTreeMap::new(),
        }
    }

    fn status_batch_with_errors(
        results: &[(&str, GitStatusEntry)],
        errors: &[(&str, f64, &str)],
    ) -> GitStatusBatch {
        GitStatusBatch {
            results: results
                .iter()
                .map(|(path, entry)| (path.to_string(), entry.clone()))
                .collect(),
            errors: errors
                .iter()
                .map(|(path, code, msg)| {
                    (
                        path.to_string(),
                        GitBatchError {
                            code: *code,
                            msg: msg.to_string(),
                        },
                    )
                })
                .collect(),
        }
    }

    fn pr_batch(results: Value) -> PullRequestBatchResult {
        PullRequestBatchResult {
            results,
            ..Default::default()
        }
    }

    fn summary(id: &str) -> SessionContextSummary {
        SessionContextSummary {
            session_id: id.to_string(),
            ..Default::default()
        }
    }

    fn app_session(id: &str, cwd: &str, workspace_id: &str) -> AppSession {
        let mut session = AppSession::default();
        session.id = id.to_string();
        session.cwd = cwd.to_string();
        session.workspaceId = workspace_id.to_string();
        session
    }

    fn worktree_session(id: &str, cwd: &str) -> AppSession {
        let mut session = app_session(id, cwd, "ws1");
        session.worktree.path = "/wt".to_string();
        session.worktree.setup.status = json!("ready");
        session
    }

    fn panel_workspace(root: &str, additional: &[&str]) -> PanelRootWorkspace {
        PanelRootWorkspace {
            root: root.to_string(),
            additional_dirs: additional.iter().map(|dir| dir.to_string()).collect(),
        }
    }

    fn paths(folders: &[WorkspaceFolder]) -> Vec<(&str, bool)> {
        folders
            .iter()
            .map(|folder| (folder.path.as_str(), folder.primary))
            .collect()
    }

    #[core::prelude::v1::test]
    fn resolves_folders_from_panel_roots() {
        let workspace = panel_workspace("/shared", &["/one"]);
        let session = app_session("s1", "/shared", "ws1");
        assert_eq!(
            paths(&folders_from_session(Some(&session), Some(&workspace))),
            vec![("/shared", true), ("/one", false)]
        );
        assert!(folders_from_session(None, Some(&workspace)).is_empty());

        // A session whose cwd is outside the project root lists its working
        // directory first instead of the project root.
        let workspace = panel_workspace("/repo", &["/shared"]);
        let elsewhere = app_session("s1", "/repo-wt", "ws1");
        assert_eq!(
            paths(&folders_from_session(Some(&elsewhere), Some(&workspace))),
            vec![("/repo-wt", true), ("/shared", false)]
        );
        let plain = app_session("s2", "/repo", "ws1");
        assert_eq!(
            paths(&folders_from_session(Some(&plain), Some(&workspace))),
            vec![("/repo", true), ("/shared", false)]
        );

        // A worktree session uses its worktree path as the working directory.
        let mut worktree = app_session("s3", "/repo", "ws1");
        worktree.worktree.path = "/repo-wt".to_string();
        worktree.worktree.setup.status = json!("ready");
        assert_eq!(
            paths(&folders_from_session(Some(&worktree), Some(&workspace))),
            vec![("/repo-wt", true), ("/shared", false)]
        );
    }

    #[core::prelude::v1::test]
    fn folders_for_session_reads_the_injected_stores() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        sessions.by_id.insert(
            "s1".to_string(),
            app_session("s1", "/shared", "ws1"),
        );
        sessions
            .workspaces
            .insert("ws1".to_string(), panel_workspace("/shared", &["/one"]));
        let store = SessionInfoStore::new(&mut api, &mut sessions);
        assert_eq!(
            paths(&store.folders_for_session("s1")),
            vec![("/shared", true), ("/one", false)]
        );
        assert!(store.folders_for_session("missing").is_empty());
    }

    #[core::prelude::v1::test]
    fn observed_folders_seed_loading_and_reset_on_change() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        let mut store = SessionInfoStore::new(&mut api, &mut sessions);

        store.set_observed_folders("s1", &[folder("/a", true)]);
        assert_eq!(
            store.folder_state("s1", "/a"),
            Some(&SessionFolderGitState::Loading)
        );
        assert_eq!(
            store
                .state
                .pullRequestLoadingBySession
                .get("s1")
                .and_then(|map| map.get("/a")),
            Some(&true)
        );

        store.set_folder_state("s1", "/a", SessionFolderGitState::NonGit);
        store.set_refresh_error("s1", Some("boom"));
        // Same folder set: state and refresh error survive.
        store.set_observed_folders("s1", &[folder("/a", true)]);
        assert_eq!(store.folder_state("s1", "/a").map(|state| state.status()), Some("non-git"));
        assert_eq!(store.refresh_error("s1").unwrap().output, "boom");

        // Changed folder set: per-folder state, loading flags and error reset.
        store.set_observed_folders("s1", &[folder("/b", true)]);
        assert!(store.folder_state("s1", "/a").is_none());
        assert_eq!(
            store.folder_state("s1", "/b"),
            Some(&SessionFolderGitState::Loading)
        );
        assert!(store.refresh_error("s1").is_none());
        assert_eq!(
            store.state.pullRequestLoadingBySession.get("s1"),
            Some(&BTreeMap::from([("/b".to_string(), true)]))
        );
    }

    #[core::prelude::v1::test]
    fn rows_carry_state_and_loading_flags() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        let mut store = SessionInfoStore::new(&mut api, &mut sessions);
        store.set_observed_folders("s1", &[folder("/a", true), folder("/b", false)]);
        let request = store.begin_status_request("s1");
        store.set_folder_state(
            "s1",
            "/b",
            SessionFolderGitState::Ready {
                value: status("main"),
            },
        );
        let rows = store.rows("s1");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].path, "/a");
        assert!(rows[0].primary);
        assert_eq!(rows[0].state, SessionFolderGitState::Loading);
        assert!(rows[0].statusLoading);
        assert!(rows[0].pullRequestLoading);
        assert_eq!(rows[1].state.ready_value().unwrap().branch, "main");

        // A stale request identity does not clear the loading flag.
        store.end_status_request("s1", request + 1);
        assert!(store.rows("s1")[0].statusLoading);
        store.end_status_request("s1", request);
        assert!(!store.rows("s1")[0].statusLoading);
        assert!(store.rows("missing").is_empty());
    }

    #[core::prelude::v1::test]
    fn maps_load_errors_to_folder_states() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        let mut store = SessionInfoStore::new(&mut api, &mut sessions);

        let not_git = GitLoadError { code: Some(FS_GIT_UNAVAILABLE_CODE as f64), output: "x".into() };
        assert!(!store.set_folder_load_error("s1", "/a", &not_git));
        assert_eq!(store.folder_state("s1", "/a").unwrap().status(), "non-git");

        let gone = GitLoadError { code: Some(FS_DIRECTORY_NOT_FOUND_CODE as f64), output: "x".into() };
        assert!(!store.set_folder_load_error("s1", "/b", &gone));
        assert_eq!(store.folder_state("s1", "/b").unwrap().status(), "missing");

        let offline = GitLoadError { code: Some(50001.0), output: "offline".into() };
        assert!(!store.set_folder_load_error("s1", "/c", &offline));
        assert_eq!(store.folder_state("s1", "/c").unwrap().error_output(), Some("offline"));

        store.set_folder_state("s1", "/d", SessionFolderGitState::Ready { value: status("main") });
        assert!(store.set_folder_load_error("s1", "/d", &offline));
        assert_eq!(store.folder_state("s1", "/d").unwrap().status(), "ready");
    }

    #[core::prelude::v1::test]
    fn loads_git_status_then_merges_pull_requests() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        let pull_request = json!({ "number": 7, "state": "open" });
        api.push_status(Ok(status_batch(&[
            ("/a", status("branch-a")),
            ("/b", status("branch-b")),
        ])));
        api.push_pull(Ok(pr_batch(json!({ "/a": pull_request.clone(), "/b": null }))));
        {
            let mut store = SessionInfoStore::new(&mut api, &mut sessions);
            store.observe("s1", &[folder("/a", true), folder("/b", false)]);
            let rows = store.rows("s1");
            assert_eq!(rows[0].state.ready_value().unwrap().branch, "branch-a");
            assert_eq!(rows[0].state.ready_value().unwrap().pullRequest, pull_request);
            assert_eq!(rows[1].state.ready_value().unwrap().pullRequest, Value::Null);
            assert!(!rows[0].statusLoading);
            assert!(!rows[0].pullRequestLoading);
            assert!(!store.refreshing("s1"));
        }
        let inner = api.inner.borrow();
        assert_eq!(inner.status_calls.len(), 1);
        assert_eq!(inner.status_calls[0].0, "s1");
        assert_eq!(inner.status_calls[0].1, vec!["/a".to_string(), "/b".to_string()]);
        assert!(!inner.status_calls[0].2);
        assert_eq!(inner.pull_calls, vec![("s1".to_string(), vec!["/a".to_string(), "/b".to_string()])]);
    }

    #[core::prelude::v1::test]
    fn isolates_batch_errors_and_keeps_ready_state() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        api.push_status(Ok(status_batch_with_errors(
            &[("/c", status("main"))],
            &[("/a", FS_GIT_UNAVAILABLE_CODE as f64, "not a repo"), ("/b", 50001.0, "offline")],
        )));
        // A later failed batch keeps the ready entry and reports its output.
        api.push_status(Ok(status_batch_with_errors(&[], &[("/c", 50001.0, "offline")])));
        {
            let mut store = SessionInfoStore::new(&mut api, &mut sessions);
            store.observe("s1", &[folder("/a", true), folder("/b", false), folder("/c", false)]);
            let states: Vec<&str> = store.rows("s1").iter().map(|row| row.state.status()).collect();
            assert_eq!(states, vec!["non-git", "error", "ready"]);
            assert_eq!(store.rows("s1")[1].state.error_output(), Some("offline"));
            assert!(store.refresh_error("s1").is_none());

            store.refresh("s1", None);
            assert_eq!(store.folder_state("s1", "/c").unwrap().status(), "ready");
            assert_eq!(store.refresh_error("s1").unwrap().output, "offline");
        }
    }

    #[core::prelude::v1::test]
    fn generation_and_abort_guards_drop_stale_loads() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        api.push_status(Ok(status_batch(&[("/old", status("old"))])));
        let mut store = SessionInfoStore::new(&mut api, &mut sessions);
        store.set_observed_folders("s1", &[folder("/old", true)]);
        let stale_generation = store.next_folder_generation("s1");
        let current_generation = store.next_folder_generation("s1");
        assert!(store.is_folder_generation_current("s1", current_generation));
        assert!(!store.is_folder_generation_current("s1", stale_generation));
        store.begin_load("s1", stale_generation, None);
        // The stale response never applies.
        assert_eq!(store.folder_state("s1", "/old").unwrap().status(), "loading");

        assert!(store.is_folder_load_current("s1", current_generation, "/old", None));
        assert!(!store.is_folder_load_current("s1", current_generation, "/other", None));
        let signal = AbortSignal::new();
        let options = ReadRequestOptions { background: true, signal: Some(signal.clone()) };
        assert!(store.is_folder_load_current("s1", current_generation, "/old", Some(&options)));
        signal.abort();
        assert!(!store.is_folder_load_current("s1", current_generation, "/old", Some(&options)));
    }

    #[core::prelude::v1::test]
    fn deduplicates_identical_observes_and_unobserves_others() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        api.push_status(Ok(GitStatusBatch::default()));
        {
            let mut store = SessionInfoStore::new(&mut api, &mut sessions);
            let generation = store.next_folder_generation("s1");
            store.set_observed_folders("s1", &[folder("/a", true)]);
            let token = store.begin_load("s1", generation, None);
            // Identical folder set joins the in-flight load.
            assert_eq!(store.observe("s1", &[folder("/a", true)]), Some(token));
            store.settle_load("s1", token);
            // Settled: nothing left to join.
            assert_eq!(store.observe("s1", &[folder("/a", true)]), None);
            // Observing another session drops the first.
            store.observe("s2", &[folder("/b", true)]);
            assert_eq!(store.observed_folder_session_ids(), vec!["s2".to_string()]);
            // An empty folder list unobserves.
            store.observe("s2", &[]);
            assert!(store.observed_folder_session_ids().is_empty());
        }
    }

    #[core::prelude::v1::test]
    fn runs_queued_refresh_after_the_in_flight_load() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        api.push_status(Ok(status_batch(&[("/a", status("main"))])));
        api.push_pull(Ok(pr_batch(json!({ "/a": null }))));
        api.push_status(Ok(status_batch(&[("/a", status("feature"))])));
        api.push_pull(Ok(pr_batch(json!({ "/a": null }))));
        {
            let mut store = SessionInfoStore::new(&mut api, &mut sessions);
            let generation = store.next_folder_generation("s1");
            store.set_observed_folders("s1", &[folder("/a", true)]);
            let token = store.begin_load("s1", generation, None);
            let queued = store.refresh("s1", None);
            assert!(queued.folder.is_some());
            // While in flight the ready state is already published.
            assert_eq!(store.folder_state("s1", "/a").unwrap().ready_value().unwrap().branch, "main");
            store.settle_load("s1", token);
            assert_eq!(store.folder_state("s1", "/a").unwrap().ready_value().unwrap().branch, "feature");
        }
        assert_eq!(api.inner.borrow().status_calls.len(), 2);
    }

    #[core::prelude::v1::test]
    fn refresh_does_nothing_after_unobserve() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        api.push_status(Ok(status_batch(&[("/a", status("main"))])));
        api.push_pull(Ok(pr_batch(json!({ "/a": null }))));
        {
            let mut store = SessionInfoStore::new(&mut api, &mut sessions);
            store.observe("s1", &[folder("/a", true)]);
            store.unobserve("s1");
            store.refresh("s1", None);
            // Rows fall back to the last known folders and keep the ready state.
            assert_eq!(store.rows("s1")[0].state.status(), "ready");
        }
        let inner = api.inner.borrow();
        assert_eq!(inner.status_calls.len(), 1);
        assert_eq!(inner.pull_calls.len(), 1);
    }

    #[core::prelude::v1::test]
    fn failed_pull_request_batch_keeps_the_previous_value() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        let pull_request = json!({ "number": 7 });
        api.push_status(Ok(status_batch(&[("/a", status("main"))])));
        api.push_pull(Ok(pr_batch(json!({ "/a": pull_request.clone() }))));
        api.push_status(Ok(status_batch(&[("/a", status("main"))])));
        api.push_pull(Err(SessionInfoApiError::from_message("offline")));
        {
            let mut store = SessionInfoStore::new(&mut api, &mut sessions);
            store.observe("s1", &[folder("/a", true)]);
            store.refresh("s1", None);
            let state = store.folder_state("s1", "/a").unwrap();
            assert_eq!(state.ready_value().unwrap().pullRequest, pull_request);
            // The failed PR batch only clears the loading flag.
            assert_eq!(
                store.state.pullRequestLoadingBySession.get("s1"),
                Some(&BTreeMap::new())
            );
            // No refresh error is recorded for a PR-only failure.
            assert!(store.refresh_error("s1").is_none());
        }
    }

    #[core::prelude::v1::test]
    fn aborted_status_batch_leaves_state_untouched() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        api.push_status(Err(SessionInfoApiError::aborted("aborted")));
        {
            let mut store = SessionInfoStore::new(&mut api, &mut sessions);
            store.observe("s1", &[folder("/a", true)]);
            assert_eq!(store.folder_state("s1", "/a").unwrap().status(), "loading");
            assert!(store.refresh_error("s1").is_none());
            assert!(!store.refreshing("s1"));
        }
    }

    #[core::prelude::v1::test]
    fn worktree_missing_rule() {
        let folders = vec![folder("/repo", false), folder("/wt/x", true)];
        let mut session = worktree_session("s1", "/wt/x");
        assert_eq!(
            worktree_missing_update(&folders, Some(&session), Some(&SessionFolderGitState::Missing)),
            WorktreeMissingSync::Update(true)
        );
        assert_eq!(
            worktree_missing_update(&folders, Some(&session), Some(&SessionFolderGitState::Ready { value: status("main") })),
            WorktreeMissingSync::Unchanged
        );
        assert_eq!(
            worktree_missing_update(&folders, Some(&session), Some(&SessionFolderGitState::NonGit)),
            WorktreeMissingSync::Unchanged
        );
        assert_eq!(
            worktree_missing_update(&folders, Some(&session), Some(&SessionFolderGitState::Error { output: None })),
            WorktreeMissingSync::NotApplicable
        );
        assert_eq!(
            worktree_missing_update(&folders, Some(&session), None),
            WorktreeMissingSync::NotApplicable
        );
        session.worktree.missing = true;
        assert_eq!(
            worktree_missing_update(&folders, Some(&session), Some(&SessionFolderGitState::Missing)),
            WorktreeMissingSync::Unchanged
        );
        let other_cwd = worktree_session("s1", "/elsewhere");
        assert_eq!(
            worktree_missing_update(&folders, Some(&other_cwd), Some(&SessionFolderGitState::Missing)),
            WorktreeMissingSync::Skip
        );
        let plain = app_session("s1", "/wt/x", "ws1");
        assert_eq!(
            worktree_missing_update(&folders, Some(&plain), Some(&SessionFolderGitState::Missing)),
            WorktreeMissingSync::Skip
        );
        assert_eq!(
            worktree_missing_update(&[], Some(&session), Some(&SessionFolderGitState::Missing)),
            WorktreeMissingSync::Skip
        );
        assert_eq!(worktree_missing_update(&folders, None, None), WorktreeMissingSync::Skip);
    }

    #[core::prelude::v1::test]
    fn load_updates_the_session_worktree_flag() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        sessions
            .by_id
            .insert("s1".to_string(), worktree_session("s1", "/wt"));
        api.push_status(Ok(status_batch_with_errors(&[], &[("/wt", FS_DIRECTORY_NOT_FOUND_CODE as f64, "gone")])));
        {
            let mut store = SessionInfoStore::new(&mut api, &mut sessions);
            store.observe("s1", &[folder("/wt", true)]);
        }
        assert_eq!(sessions.updates, vec![("s1".to_string(), true)]);
    }

    #[core::prelude::v1::test]
    fn context_observe_refresh_and_error_keep_the_value() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        api.push_context(Some(Ok(summary("s1"))));
        api.push_context(None);
        api.push_context(Some(Err(SessionInfoApiError::from_message("offline"))));
        api.push_context(Some(Err(SessionInfoApiError::aborted("aborted"))));
        {
            let mut store = SessionInfoStore::new(&mut api, &mut sessions);
            assert!(store.observe_context("", None).is_none());
            assert!(store.observe_context("s1", None).is_some());
            assert!(store.is_observing_context("s1"));
            assert_eq!(store.observed_context_session_ids(), vec!["s1".to_string()]);
            assert_eq!(
                store.context_state("s1"),
                Some(SessionContextInfoState::Ready { value: summary("s1") })
            );
            assert_eq!(store.existing_context_value("s1"), Some(summary("s1")));

            // An unsupported summary method leaves the loading state with the
            // carried value (markContextLoading ran first).
            store.refresh_context("s1", None);
            assert_eq!(
                store.context_state("s1"),
                Some(SessionContextInfoState::Loading { value: Some(summary("s1")) })
            );

            // A failure keeps the previous value alongside the message.
            store.refresh_context("s1", None);
            assert_eq!(
                store.context_state("s1"),
                Some(SessionContextInfoState::Error {
                    message: "offline".to_string(),
                    value: Some(summary("s1")),
                })
            );

            // An abort leaves the loading state with its carried value.
            store.refresh_context("s1", None);
            assert_eq!(
                store.context_state("s1"),
                Some(SessionContextInfoState::Loading { value: Some(summary("s1")) })
            );

            store.unobserve_context("s1");
            assert!(!store.is_observing_context("s1"));
            assert!(store.refresh_context("s1", None).is_none());
        }
        let inner = api.inner.borrow();
        assert_eq!(inner.context_calls[0], ("s1".to_string(), Some(true)));
    }

    #[core::prelude::v1::test]
    fn queued_context_refresh_runs_after_settle() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        api.push_context(Some(Ok(summary("s1"))));
        api.push_context(Some(Ok(summary("s1b"))));
        {
            let mut store = SessionInfoStore::new(&mut api, &mut sessions);
            store.mark_context_observed("s1");
            let generation = store.next_context_generation("s1");
            let token = store.begin_context_load("s1", generation, None);
            let queued = store.refresh_context("s1", None);
            assert!(queued.is_some());
            // Joins the queued entry instead of queueing twice.
            assert_eq!(store.refresh_context("s1", None), queued);
            store.settle_context_load("s1", token);
            assert_eq!(
                store.context_state("s1"),
                Some(SessionContextInfoState::Ready { value: summary("s1b") })
            );
        }
        assert_eq!(api.inner.borrow().context_calls.len(), 2);
    }

    #[core::prelude::v1::test]
    fn reset_and_discard_clear_all_session_state() {
        let mut api = FakeApi::default();
        let mut sessions = FakeSessions::default();
        api.push_status(Ok(status_batch(&[("/a", status("main"))])));
        api.push_pull(Ok(pr_batch(json!({ "/a": null }))));
        api.push_context(Some(Ok(summary("s1"))));
        {
            let mut store = SessionInfoStore::new(&mut api, &mut sessions);
            store.observe("s1", &[folder("/a", true)]);
            store.observe_context("s1", None);
            store.set_refreshing("s1", true);
            store.set_refresh_error("s1", Some("oops"));
            let generation = store.next_folder_generation("s1");
            let token = store.begin_load("s1", generation, None);
            store.refresh("s1", None);
            store.settle_load("s1", token);

            store.reset_session("s1");
            assert!(store.observed_folders("s1").is_none());
            assert!(store.state.foldersBySession.get("s1").is_none());
            assert!(store.state.stateBySession.get("s1").is_none());
            assert!(store.state.pullRequestLoadingBySession.get("s1").is_none());
            assert!(store.state.refreshErrorBySession.get("s1").is_none());
            assert!(store.context_state("s1").is_none());
            assert!(!store.is_observing_context("s1"));
            assert!(!store.refreshing("s1"));

            store.set_refresh_error("s1", Some("oops"));
            store.discard("s1");
            assert!(store.state.refreshErrorBySession.get("s1").is_none());
        }
    }
}
