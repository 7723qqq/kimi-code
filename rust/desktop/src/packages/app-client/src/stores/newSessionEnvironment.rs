//! Port of `packages/app-client/src/stores/newSessionEnvironment.ts` (267 lines).
//! Full state store for new-session environment selection: preferred/effective
//! environment, per-workspace branch check state with stale-request guards,
//! persisted worktree source and remote toggles, and view/request derivation.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};

use crate::packages::app_client::src::client::deps::KimiWebApi;
use crate::packages::app_core::src::api::types::{AppGitBranch, WorkspaceGitBranches};
use crate::packages::app_core::src::lib::safe_storage::{
    safe_get_json, safe_set_json, StringStorage,
};
use crate::packages::app_core::src::lib::session_worktree::{
    build_worktree_setup_request, can_include_local_changes as lib_can_include_local_changes,
    effective_new_session_environment, resolve_worktree_source, worktree_unavailable_reason,
    AppGitBranch as LibAppGitBranch, AppWorktreeSetupRequest, NewSessionEnvironment,
    WorktreeAvailability, WorktreeSourcePreference as LibSourcePreference,
    WorktreeSourceSelection as LibSourceSelection, WorkspaceGitBranches as LibWorkspaceGitBranches,
};

pub const TS_SOURCE: &str = "packages/app-client/src/stores/newSessionEnvironment.ts";
pub const TS_LINES: usize = 267;

pub const TS_FUNCTIONS: &[&str] = &["newSessionEnvironmentStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WorkspaceBranchesState", "interface"),
    ("NewSessionEnvironmentView", "interface"),
    ("NewSessionEnvironmentHost", "interface"),
    ("useNewSessionEnvironmentStore", "function"),
    ("newSessionEnvironmentStore", "function"),
];

pub const STORAGE_KEY_WORKTREE_SOURCE_BY_WORKSPACE: &str = "kimi-web.worktree-source-by-workspace";
pub const STORAGE_KEY_WORKTREE_USE_REMOTE_BY_WORKSPACE: &str = "kimi-web.worktree-use-remote-by-workspace";

pub type BranchStatus = String;
pub type ErrorKind = String;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceBranchesState {
    pub status: BranchStatus,
    pub info: Option<WorkspaceGitBranches>,
    pub errorKind: Option<ErrorKind>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewSessionEnvironmentView {
    pub preferred: String,
    pub effective: String,
    pub availability: String,
    pub unavailableReason: Option<String>,
    pub hasCachedCheck: bool,
    pub headBranch: Option<String>,
    pub branches: Vec<AppGitBranch>,
    pub remotes: Vec<String>,
    pub selection: Option<LibSourceSelection>,
    pub canIncludeLocalChanges: bool,
    pub remoteAvailable: bool,
    pub useRemote: bool,
    pub usesRemote: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceHostInfo {
    pub hostId: Option<String>,
}

pub trait NewSessionEnvironmentHost: Send + Sync {
    fn workspace(&self, workspace_id: &str) -> Option<WorkspaceHostInfo>;
    fn active_workspace_id(&self) -> Option<String>;
}

pub struct DetachedHost;
impl NewSessionEnvironmentHost for DetachedHost {
    fn workspace(&self, _workspace_id: &str) -> Option<WorkspaceHostInfo> {
        None
    }
    fn active_workspace_id(&self) -> Option<String> {
        None
    }
}

#[derive(Clone)]
struct BoundHost {
    host: Arc<dyn NewSessionEnvironmentHost>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeSourcePreference {
    pub branch: String,
    pub includeLocalChanges: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct StoreState {
    pub preferred: NewSessionEnvironment,
    pub branchesByWorkspace: Vec<(String, WorkspaceBranchesState)>,
    pub sourceByWorkspace: Vec<(String, WorktreeSourcePreference)>,
    pub useRemoteByWorkspace: Vec<(String, bool)>,
    request_seq_by_workspace: Vec<(String, u64)>,
}

impl Default for StoreState {
    fn default() -> Self {
        Self {
            preferred: NewSessionEnvironment::Local,
            branchesByWorkspace: Vec::new(),
            sourceByWorkspace: Vec::new(),
            useRemoteByWorkspace: Vec::new(),
            request_seq_by_workspace: Vec::new(),
        }
    }
}

fn map_get<'a, T>(entries: &'a [(String, T)], key: &str) -> Option<&'a T> {
    entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn map_set<T>(entries: &mut Vec<(String, T)>, key: &str, value: T) {
    if let Some((_, existing)) = entries.iter_mut().find(|(k, _)| k == key) {
        *existing = value;
    } else {
        entries.push((key.to_string(), value));
    }
}

fn load_record<T>(
    storage: &dyn StringStorage,
    key: &str,
    accept: fn(&Value) -> Option<T>,
) -> Vec<(String, T)> {
    let Some(Value::Object(raw)) = safe_get_json(storage, key) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (id, value) in raw {
        if let Some(accepted) = accept(&value) {
            out.push((id, accepted));
        }
    }
    out
}

fn accept_source(value: &Value) -> Option<WorktreeSourcePreference> {
    let object = value.as_object()?;
    let branch = object.get("branch")?.as_str()?;
    if branch.is_empty() {
        return None;
    }
    Some(WorktreeSourcePreference {
        branch: branch.to_string(),
        includeLocalChanges: (object.get("includeLocalChanges").and_then(Value::as_bool) == Some(true))
            .then_some(true),
    })
}

fn accept_bool(value: &Value) -> Option<bool> {
    value.as_bool()
}

fn source_entries_to_json(entries: &[(String, WorktreeSourcePreference)]) -> Value {
    let mut object = Map::new();
    for (workspace_id, source) in entries {
        let mut entry = Map::new();
        entry.insert("branch".into(), Value::String(source.branch.clone()));
        if source.includeLocalChanges == Some(true) {
            entry.insert("includeLocalChanges".into(), Value::Bool(true));
        }
        object.insert(workspace_id.clone(), Value::Object(entry));
    }
    Value::Object(object)
}

fn bool_entries_to_json(entries: &[(String, bool)]) -> Value {
    let mut object = Map::new();
    for (workspace_id, value) in entries {
        object.insert(workspace_id.clone(), Value::Bool(*value));
    }
    Value::Object(object)
}

fn parse_git_branch(value: &Value) -> Option<AppGitBranch> {
    let object = value.as_object()?;
    let name = object.get("name")?.as_str()?.to_string();
    Some(AppGitBranch {
        name,
        committedAt: object
            .get("committedAt")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        remoteRef: object
            .get("remoteRef")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        remote: object
            .get("remote")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        remoteSource: object
            .get("remoteSource")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    })
}

fn parse_workspace_git_branches(value: &Value) -> WorkspaceGitBranches {
    let object = value.as_object();
    let field = |key: &str| object.and_then(|o| o.get(key));
    WorkspaceGitBranches {
        isRepo: field("isRepo").and_then(Value::as_bool).unwrap_or(false),
        dirty: field("dirty").and_then(Value::as_bool).unwrap_or(false),
        headBranch: field("headBranch")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        remotes: field("remotes")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        branches: field("branches")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(parse_git_branch).collect())
            .unwrap_or_default(),
        worktreeUnavailableReason: field("worktreeUnavailableReason")
            .cloned()
            .unwrap_or(Value::Null),
    }
}

fn to_lib_info(info: &WorkspaceGitBranches) -> LibWorkspaceGitBranches {
    LibWorkspaceGitBranches {
        is_repo: info.isRepo,
        dirty: info.dirty,
        head_branch: (!info.headBranch.is_empty()).then(|| info.headBranch.clone()),
        branches: info
            .branches
            .iter()
            .map(|branch| LibAppGitBranch {
                name: branch.name.clone(),
                remote_ref: (!branch.remoteRef.is_empty()).then(|| branch.remoteRef.clone()),
            })
            .collect(),
        worktree_unavailable_reason: info
            .worktreeUnavailableReason
            .as_str()
            .map(str::to_string),
    }
}

fn to_lib_preference(source: &WorktreeSourcePreference) -> LibSourcePreference {
    LibSourcePreference {
        branch: source.branch.clone(),
        include_local_changes: source.includeLocalChanges,
    }
}

fn environment_id(environment: NewSessionEnvironment) -> &'static str {
    match environment {
        NewSessionEnvironment::Local => "local",
        NewSessionEnvironment::Worktree => "worktree",
    }
}

#[derive(Clone)]
pub struct NewSessionEnvironmentStore {
    state: Arc<Mutex<StoreState>>,
    storage: Arc<Mutex<Box<dyn StringStorage + Send>>>,
    api: Arc<dyn KimiWebApi>,
    host: Arc<Mutex<BoundHost>>,
}

impl std::fmt::Debug for NewSessionEnvironmentStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewSessionEnvironmentStore").finish()
    }
}

fn lock_state(state: &Mutex<StoreState>) -> std::sync::MutexGuard<'_, StoreState> {
    state.lock().unwrap_or_else(|error| error.into_inner())
}

impl NewSessionEnvironmentStore {
    pub fn new(api: Arc<dyn KimiWebApi>, storage: Box<dyn StringStorage + Send>) -> Self {
        let sources = load_record(
            &*storage,
            STORAGE_KEY_WORKTREE_SOURCE_BY_WORKSPACE,
            accept_source,
        );
        let remotes = load_record(
            &*storage,
            STORAGE_KEY_WORKTREE_USE_REMOTE_BY_WORKSPACE,
            accept_bool,
        );
        let state = StoreState {
            preferred: NewSessionEnvironment::Local,
            branchesByWorkspace: Vec::new(),
            sourceByWorkspace: sources,
            useRemoteByWorkspace: remotes,
            request_seq_by_workspace: Vec::new(),
        };
        Self {
            state: Arc::new(Mutex::new(state)),
            storage: Arc::new(Mutex::new(storage)),
            api,
            host: Arc::new(Mutex::new(BoundHost {
                host: Arc::new(DetachedHost),
            })),
        }
    }

    pub fn snapshot(&self) -> StoreState {
        lock_state(&self.state).clone()
    }

    fn storage_lock(&self) -> std::sync::MutexGuard<'_, Box<dyn StringStorage + Send>> {
        self.storage.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn bind_host(&self, next: Arc<dyn NewSessionEnvironmentHost>) {
        *self.host.lock().unwrap_or_else(|e| e.into_inner()) = BoundHost { host: next };
        let should_ensure = lock_state(&self.state).preferred == NewSessionEnvironment::Worktree;
        if should_ensure {
            let active = self
                .host
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .host
                .active_workspace_id();
            self.ensure_branches(active.as_deref());
        }
    }

    fn workspace_of(&self, workspace_id: &str) -> Option<WorkspaceHostInfo> {
        self.host
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .host
            .workspace(workspace_id)
    }

    pub fn supports_worktree(&self, workspace_id: &str) -> bool {
        match self.workspace_of(workspace_id) {
            Some(workspace) => workspace.hostId.is_none(),
            None => false,
        }
    }

    pub fn preferred(&self) -> NewSessionEnvironment {
        lock_state(&self.state).preferred
    }

    pub fn select_environment(&self, environment: NewSessionEnvironment) {
        lock_state(&self.state).preferred = environment;
        if environment == NewSessionEnvironment::Worktree {
            let active = self
                .host
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .host
                .active_workspace_id();
            self.ensure_branches(active.as_deref());
        }
    }

    fn load_branches_sync(&self, workspace_id: &str) {
        let seq = {
            let mut state = lock_state(&self.state);
            let seq = map_get(&state.request_seq_by_workspace, workspace_id)
                .copied()
                .unwrap_or(0)
                + 1;
            map_set(&mut state.request_seq_by_workspace, workspace_id, seq);
            let previous_info = map_get(&state.branchesByWorkspace, workspace_id)
                .and_then(|state| state.info.clone());
            map_set(
                &mut state.branchesByWorkspace,
                workspace_id,
                WorkspaceBranchesState {
                    status: "loading".to_string(),
                    info: previous_info,
                    errorKind: None,
                },
            );
            seq
        };
        let current = map_get(&lock_state(&self.state).request_seq_by_workspace, workspace_id)
            .copied()
            .unwrap_or(0);
        match self.api.call("getWorkspaceGitBranches", &json!([workspace_id])) {
            Ok(raw) => {
                if current != seq {
                    return;
                }
                let info = parse_workspace_git_branches(&raw);
                let mut state = lock_state(&self.state);
                if map_get(&state.request_seq_by_workspace, workspace_id).copied() != Some(seq) {
                    return;
                }
                map_set(
                    &mut state.branchesByWorkspace,
                    workspace_id,
                    WorkspaceBranchesState {
                        status: "ready".to_string(),
                        info: Some(info),
                        errorKind: None,
                    },
                );
            }
            Err(_) => {
                if current != seq {
                    return;
                }
                let mut state = lock_state(&self.state);
                if map_get(&state.request_seq_by_workspace, workspace_id).copied() != Some(seq) {
                    return;
                }
                let previous_info = map_get(&state.branchesByWorkspace, workspace_id)
                    .and_then(|state| state.info.clone());
                map_set(
                    &mut state.branchesByWorkspace,
                    workspace_id,
                    WorkspaceBranchesState {
                        status: "failed".to_string(),
                        info: previous_info,
                        errorKind: Some("request_failed".to_string()),
                    },
                );
            }
        }
    }

    pub fn load_branches(&self, workspace_id: &str) {
        self.load_branches_sync(workspace_id);
    }

    pub fn ensure_branches(&self, workspace_id: Option<&str>) {
        let Some(workspace_id) = workspace_id else {
            return;
        };
        if !self.supports_worktree(workspace_id) {
            return;
        }
        let status = lock_state(&self.state)
            .branchesByWorkspace
            .iter()
            .find(|(id, _)| id == workspace_id)
            .map(|(_, state)| state.status.clone());
        if status.as_deref() == Some("ready") {
            return;
        }
        self.load_branches_sync(workspace_id);
    }

    pub fn refresh_branches(&self, workspace_id: Option<&str>) {
        let Some(workspace_id) = workspace_id else {
            return;
        };
        if !self.supports_worktree(workspace_id) {
            return;
        }
        self.load_branches_sync(workspace_id);
    }

    pub fn availability(&self, workspace_id: Option<&str>) -> WorktreeAvailability {
        let Some(workspace_id) = workspace_id else {
            return WorktreeAvailability::Loading;
        };
        let Some(workspace) = self.workspace_of(workspace_id) else {
            return WorktreeAvailability::Loading;
        };
        if workspace.hostId.is_some() {
            return WorktreeAvailability::RemoteHost;
        }
        let state = lock_state(&self.state)
            .branchesByWorkspace
            .iter()
            .find(|(id, _)| id == workspace_id)
            .map(|(_, state)| state.clone());
        let Some(state) = state else {
            return WorktreeAvailability::Loading;
        };
        if state.status == "loading" {
            let lib_info = state.info.as_ref().map(to_lib_info);
            return if resolve_worktree_source(lib_info.as_ref(), None).is_none() {
                WorktreeAvailability::Loading
            } else {
                WorktreeAvailability::Available
            };
        }
        let Some(info) = state.info.as_ref() else {
            return WorktreeAvailability::Failed;
        };
        if !info.isRepo {
            return WorktreeAvailability::NotGitRepo;
        }
        let lib_info = to_lib_info(info);
        if resolve_worktree_source(Some(&lib_info), None).is_none() {
            WorktreeAvailability::Failed
        } else {
            WorktreeAvailability::Available
        }
    }

    pub fn effective_environment(&self, workspace_id: Option<&str>) -> NewSessionEnvironment {
        let preferred = self.preferred();
        effective_new_session_environment(preferred, self.availability(workspace_id))
    }

    pub fn selection(&self, workspace_id: Option<&str>) -> Option<LibSourceSelection> {
        let workspace_id = workspace_id?;
        let state = lock_state(&self.state);
        let lib_info = state
            .branchesByWorkspace
            .iter()
            .find(|(id, _)| id == workspace_id)
            .and_then(|(_, state)| state.info.as_ref())
            .map(to_lib_info);
        let remembered = state
            .sourceByWorkspace
            .iter()
            .find(|(id, _)| id == workspace_id)
            .map(|(_, source)| to_lib_preference(source));
        let _ = &state;
        resolve_worktree_source(lib_info.as_ref(), remembered.as_ref())
    }

    pub fn select_source(&self, workspace_id: &str, source: &WorktreeSourcePreference) -> bool {
        let info = {
            let state = lock_state(&self.state);
            state
                .branchesByWorkspace
                .iter()
                .find(|(id, _)| id == workspace_id)
                .and_then(|(_, state)| state.info.clone())
        };
        let Some(info) = info else {
            return false;
        };
        if !info.branches.iter().any(|branch| branch.name == source.branch) {
            return false;
        }
        let lib_info = to_lib_info(&info);
        let include_local_changes = source.includeLocalChanges == Some(true)
            && lib_can_include_local_changes(&lib_info, &source.branch);
        let stored = WorktreeSourcePreference {
            branch: source.branch.clone(),
            includeLocalChanges: include_local_changes.then_some(true),
        };
        let value = {
            let mut state = lock_state(&self.state);
            map_set(&mut state.sourceByWorkspace, workspace_id, stored);
            source_entries_to_json(&state.sourceByWorkspace)
        };
        safe_set_json(
            &mut **self.storage_lock(),
            STORAGE_KEY_WORKTREE_SOURCE_BY_WORKSPACE,
            &value,
        );
        true
    }

    pub fn use_remote(&self, workspace_id: Option<&str>) -> bool {
        let Some(workspace_id) = workspace_id else {
            return false;
        };
        map_get(&lock_state(&self.state).useRemoteByWorkspace, workspace_id)
            .copied()
            .unwrap_or(false)
    }

    pub fn set_use_remote(&self, workspace_id: &str, value: bool) {
        let json_value = {
            let mut state = lock_state(&self.state);
            map_set(&mut state.useRemoteByWorkspace, workspace_id, value);
            bool_entries_to_json(&state.useRemoteByWorkspace)
        };
        safe_set_json(
            &mut **self.storage_lock(),
            STORAGE_KEY_WORKTREE_USE_REMOTE_BY_WORKSPACE,
            &json_value,
        );
    }

    pub fn worktree_request(
        &self,
        workspace_id: Option<&str>,
    ) -> Option<AppWorktreeSetupRequest> {
        if self.effective_environment(workspace_id) != NewSessionEnvironment::Worktree {
            return None;
        }
        let selected = self.selection(workspace_id)?;
        Some(build_worktree_setup_request(
            &selected,
            self.use_remote(workspace_id),
        ))
    }

    pub fn view(&self, workspace_id: Option<&str>) -> NewSessionEnvironmentView {
        let locked_state = lock_state(&self.state);
        let state = workspace_id.and_then(|id| {
            locked_state
                .branchesByWorkspace
                .iter()
                .find(|(key, _)| key == id)
                .map(|(_, state)| state.clone())
        });
        drop(locked_state);
        let info = state.as_ref().and_then(|state| state.info.as_ref());
        let selected = self.selection(workspace_id);
        let remote_available = selected
            .as_ref()
            .map(|selection| selection.branch.remote_ref.is_some())
            .unwrap_or(false);
        let remote_on = self.use_remote(workspace_id);
        let current_availability = self.availability(workspace_id);
        let lib_info = info.map(to_lib_info);
        let unavailable_reason = worktree_unavailable_reason(
            current_availability,
            lib_info.as_ref(),
            state.as_ref().and_then(|state| state.errorKind.as_deref()),
        );
        let can_include = match (info, lib_info.as_ref()) {
            (Some(info), Some(lib_info)) => {
                let head = (!info.headBranch.is_empty()).then(|| info.headBranch.clone());
                match head {
                    Some(head) => lib_can_include_local_changes(lib_info, &head),
                    None => false,
                }
            }
            _ => false,
        };
        NewSessionEnvironmentView {
            preferred: environment_id(self.preferred()).to_string(),
            effective: environment_id(self.effective_environment(workspace_id)).to_string(),
            availability: current_availability.id().to_string(),
            unavailableReason: unavailable_reason,
            hasCachedCheck: info.is_some(),
            headBranch: info
                .map(|info| info.headBranch.clone())
                .filter(|head| !head.is_empty()),
            branches: info.map(|info| info.branches.clone()).unwrap_or_default(),
            remotes: info.map(|info| info.remotes.clone()).unwrap_or_default(),
            selection: selected,
            canIncludeLocalChanges: can_include,
            remoteAvailable: remote_available,
            useRemote: remote_on,
            usesRemote: remote_on && remote_available,
        }
    }

    pub fn reset(&self) {
        let mut state = lock_state(&self.state);
        state.preferred = NewSessionEnvironment::Local;
        state.branchesByWorkspace.clear();
        state.sourceByWorkspace.clear();
        state.useRemoteByWorkspace.clear();
        let keys: Vec<(String, u64)> = state.request_seq_by_workspace.clone();
        for (workspace_id, seq) in keys {
            map_set(&mut state.request_seq_by_workspace, &workspace_id, seq + 1);
        }
    }
}

pub fn newSessionEnvironmentStore(
    api: Arc<dyn KimiWebApi>,
    storage: Box<dyn StringStorage + Send>,
) -> NewSessionEnvironmentStore {
    NewSessionEnvironmentStore::new(api, storage)
}

pub fn new_session_environment_store(
    api: Arc<dyn KimiWebApi>,
    storage: Box<dyn StringStorage + Send>,
) -> NewSessionEnvironmentStore {
    NewSessionEnvironmentStore::new(api, storage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex as StdMutex;

    #[derive(Clone, Default)]
    struct SharedStorage(Arc<StdMutex<Map<String, Value>>>);
    impl SharedStorage {
        fn raw(&self) -> Map<String, Value> {
            self.0.lock().unwrap().clone()
        }
    }
    impl StringStorage for SharedStorage {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.0.lock().unwrap().get(key).map(|value| value.to_string()))
        }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            let parsed: Value = serde_json::from_str(value).unwrap();
            self.0.lock().unwrap().insert(key.to_string(), parsed);
            Ok(())
        }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            self.0.lock().unwrap().remove(key);
            Ok(())
        }
    }

    struct FakeApi {
        calls: Mutex<Vec<(String, Value)>>,
        response: Result<Value, String>,
    }
    impl KimiWebApi for FakeApi {
        fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
            self.calls.lock().unwrap().push((method.to_string(), params.clone()));
            self.response.clone()
        }
    }

    struct Host {
        workspaces: Vec<(String, Option<String>)>,
        active: Option<String>,
    }
    impl NewSessionEnvironmentHost for Host {
        fn workspace(&self, workspace_id: &str) -> Option<WorkspaceHostInfo> {
            self.workspaces
                .iter()
                .find(|(id, _)| id == workspace_id)
                .map(|(_, host_id)| WorkspaceHostInfo { hostId: host_id.clone() })
        }
        fn active_workspace_id(&self) -> Option<String> {
            self.active.clone()
        }
    }

    fn branches_json() -> Value {
        json!({
            "isRepo": true,
            "headBranch": "main",
            "dirty": true,
            "remotes": ["origin"],
            "branches": [
                {"name": "main", "committedAt": "2024-01-01", "remoteRef": "origin/main"},
                {"name": "dev", "committedAt": "2024-01-02"}
            ]
        })
    }

    fn make_store(
        initial: Option<&str>,
        response: Result<Value, String>,
    ) -> (NewSessionEnvironmentStore, Arc<FakeApi>, SharedStorage) {
        let storage = SharedStorage::default();
        if let Some(raw) = initial {
            let parsed: Value = serde_json::from_str(raw).unwrap();
            storage
                .0
                .lock()
                .unwrap()
                .insert(STORAGE_KEY_WORKTREE_SOURCE_BY_WORKSPACE.to_string(), parsed);
        }
        let api = Arc::new(FakeApi { calls: Mutex::new(vec![]), response });
        (
            NewSessionEnvironmentStore::new(api.clone(), Box::new(storage.clone())),
            api,
            storage,
        )
    }

    #[core::prelude::v1::test]
    fn binds_host_loads_branches_and_computes_availability() {
        let (store, api, _) = make_store(None, Ok(branches_json()));
        store.bind_host(Arc::new(Host {
            workspaces: vec![
                ("w1".into(), None),
                ("remote".into(), Some("h1".into())),
            ],
            active: Some("w1".into()),
        }));
        assert_eq!(store.availability(None), WorktreeAvailability::Loading);
        assert_eq!(store.availability(Some("missing")), WorktreeAvailability::Loading);
        assert_eq!(store.availability(Some("remote")), WorktreeAvailability::RemoteHost);
        assert_eq!(store.availability(Some("w1")), WorktreeAvailability::Loading);
        store.select_environment(NewSessionEnvironment::Worktree);
        assert_eq!(store.availability(Some("w1")), WorktreeAvailability::Available);
        assert_eq!(api.calls.lock().unwrap().len(), 1);
        assert_eq!(api.calls.lock().unwrap()[0].1, json!(["w1"]));
        let view = store.view(Some("w1"));
        assert_eq!(view.preferred, "worktree");
        assert_eq!(view.effective, "worktree");
        assert_eq!(view.availability, "available");
        assert_eq!(view.headBranch.as_deref(), Some("main"));
        assert_eq!(view.branches.len(), 2);
        assert_eq!(view.remotes, vec!["origin"]);
        assert!(view.hasCachedCheck);
        assert!(view.canIncludeLocalChanges);
        assert!(view.selection.as_ref().unwrap().is_default);
        assert_eq!(view.selection.as_ref().unwrap().branch.name, "main");
        assert!(view.remoteAvailable);
        assert!(!view.useRemote);
        assert!(!view.usesRemote);
        let request = store.worktree_request(Some("w1")).unwrap();
        assert_eq!(request.source_branch, "main");
        assert!(!request.include_local_changes);
        assert!(!request.use_remote);
    }

    #[core::prelude::v1::test]
    fn select_source_persists_and_drives_request() {
        let initial = r#"{"w1":{"branch":"dev","includeLocalChanges":true},"bad":{"branch":""},"n":3}"#;
        let (store, _, storage) = make_store(Some(initial), Ok(branches_json()));
        store.bind_host(Arc::new(Host {
            workspaces: vec![("w1".into(), None)],
            active: Some("w1".into()),
        }));
        assert_eq!(store.snapshot().sourceByWorkspace.len(), 1);
        store.refresh_branches(Some("w1"));
        let selection = store.selection(Some("w1")).unwrap();
        assert_eq!(selection.branch.name, "dev");
        assert!(!selection.include_local_changes);
        assert!(!selection.is_default);

        assert!(!store.select_source(
            "w1",
            &WorktreeSourcePreference { branch: "nope".into(), includeLocalChanges: None }
        ));
        assert!(store.select_source(
            "w1",
            &WorktreeSourcePreference { branch: "main".into(), includeLocalChanges: Some(true) }
        ));
        let selection = store.selection(Some("w1")).unwrap();
        assert_eq!(selection.branch.name, "main");
        assert!(selection.include_local_changes);
        assert_eq!(
            storage.raw().get(STORAGE_KEY_WORKTREE_SOURCE_BY_WORKSPACE).unwrap(),
            &json!({"w1": {"branch": "main", "includeLocalChanges": true}})
        );

        store.select_environment(NewSessionEnvironment::Worktree);
        store.set_use_remote("w1", true);
        let request = store.worktree_request(Some("w1")).unwrap();
        assert_eq!(request.source_branch, "main");
        assert!(request.include_local_changes);
        assert!(request.use_remote);
        let view = store.view(Some("w1"));
        assert!(view.useRemote);
        assert!(view.usesRemote);
        assert_eq!(
            storage.raw().get(STORAGE_KEY_WORKTREE_USE_REMOTE_BY_WORKSPACE).unwrap(),
            &json!({"w1": true})
        );
    }

    #[core::prelude::v1::test]
    fn failure_preserves_previous_info_and_reports_reasons() {
        let (store, _, _) = make_store(None, Err("offline".into()));
        store.bind_host(Arc::new(Host {
            workspaces: vec![("w1".into(), None)],
            active: None,
        }));
        store.refresh_branches(Some("w1"));
        assert_eq!(store.availability(Some("w1")), WorktreeAvailability::Failed);
        let view = store.view(Some("w1"));
        assert_eq!(view.availability, "check_failed");
        assert_eq!(view.unavailableReason.as_deref(), Some("request_failed"));
        assert!(!view.hasCachedCheck);
        assert!(view.selection.is_none());

        let (store, _, _) =
            make_store(None, Ok(json!({"isRepo": false, "dirty": false, "branches": []})));
        store.bind_host(Arc::new(Host { workspaces: vec![("w1".into(), None)], active: None }));
        store.refresh_branches(Some("w1"));
        assert_eq!(store.availability(Some("w1")), WorktreeAvailability::NotGitRepo);
        assert_eq!(
            store.view(Some("w1")).unavailableReason.as_deref(),
            Some("not_git_repo")
        );

        let (store, _, _) = make_store(None, Ok(branches_json()));
        store.bind_host(Arc::new(Host { workspaces: vec![], active: None }));
        assert_eq!(store.preferred(), NewSessionEnvironment::Local);
        assert!(!store.supports_worktree("w1"));
        store.select_environment(NewSessionEnvironment::Worktree);
        assert_eq!(store.effective_environment(None), NewSessionEnvironment::Local);
        store.reset();
        assert_eq!(store.preferred(), NewSessionEnvironment::Local);
        assert!(store.snapshot().sourceByWorkspace.is_empty());
    }
}