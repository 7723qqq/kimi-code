//! Port of `packages/app-client/src/stores/workspaces.ts` (862 lines).
//!
//! The TS store is a Pinia setup store over Vue refs and computeds. The Rust
//! twin keeps the reactive state in `WorkspacesStoreState`, the storage reads
//! and writes in `WorkspacePreferences` (the `PREF` table of
//! `app-core/src/lib/storage.ts` over `StringStorage`, with the server copy read
//! from a shared `UiPrefSync` when one is attached), and the external stores
//! behind the `WorkspacesHosts` / `WorkspacesSessions` / `WorkspacesApi` seams.
//! Every action keeps its TS name.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use serde_json::{json, Map, Value};

use crate::packages::app_client::src::client::deps::{get_kimi_web_api, KimiWebApi};
use crate::packages::app_client::src::contracts::track;
use crate::packages::app_client::src::stores::hosts::hostsStore;
use crate::packages::app_client::src::stores::models::AbortSignal;
use crate::packages::app_client::src::stores::pinned_order::shallow_equal_array;
use crate::packages::app_client::src::stores::sessionInfo::session_working_directory_of;
use crate::packages::app_client::src::stores::sessions::{
    active_session_id as sessions_active_session_id, sessions_store_snapshot,
};
use crate::packages::app_core::src::api::types::{AppSession, AppWorkspace};
use crate::packages::app_core::src::client::types::WorkspaceView;
use crate::packages::app_core::src::composables::useHostProfile::use_host_profile;
use crate::packages::app_core::src::lib::client_visibility::ClientVisible;
use crate::packages::app_core::src::lib::ui_preferences::UiPrefSync;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/workspaces.ts";
pub const TS_LINES: usize = 862;

pub const TS_FUNCTIONS: &[&str] = &["setWorkspacesHooks", "useWorkspacesStore", "workspacesStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WorkspaceTrustError", "interface"),
    ("WorkspaceTrustRequest", "interface"),
    ("WorkspacesHooks", "interface"),
    ("SessionGroupsMapping", "interface"),
    ("WorkspaceTrustResult", "type"),
    ("WorkspaceLifecycleEvent", "type"),
    ("SESSIONS_INITIAL_PAGE_SIZE", "const"),
    ("setWorkspacesHooks", "function"),
    ("useWorkspacesStore", "function"),
    ("workspacesStore", "function"),
];

pub const SESSIONS_INITIAL_PAGE_SIZE: i64 = 5;

// ---------------------------------------------------------------------------
// Store-visible types.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceTrustError {
    pub operation: String,
    pub message: String,
    pub originalError: Value,
    pub code: Option<i64>,
    pub requestId: Option<String>,
    pub status: Option<f64>,
    pub cause: Option<Value>,
}

/// `WorkspaceTrustRequest`: the TS `promise` is represented by the request
/// `id`; the store hands results back to the caller that started the request.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceTrustRequest {
    pub id: u64,
    pub signal: Option<AbortSignal>,
}

impl PartialEq for WorkspaceTrustRequest {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum WorkspaceTrustResult {
    Success {
        trusted: bool,
    },
    Error {
        error: WorkspaceTrustError,
    },
    #[default]
    Aborted,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceLifecycleEvent {
    WorkspaceCreated {
        workspace: AppWorkspace,
    },
    WorkspaceUpdated {
        workspace: AppWorkspace,
    },
    WorkspaceDeleted {
        workspaceId: String,
        root: String,
    },
}

pub type WorkspacesSelectSession = Arc<dyn Fn(&str, bool) + Send + Sync>;
pub type WorkspacesOpenDraft = Arc<dyn Fn(Option<&str>) + Send + Sync>;
pub type WorkspacesLeaveToDraft = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Default)]
pub struct WorkspacesHooks {
    pub selectSession: Option<WorkspacesSelectSession>,
    pub openDraft: Option<WorkspacesOpenDraft>,
    pub leaveToDraft: Option<WorkspacesLeaveToDraft>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionGroupsMapping {
    pub loaded: Vec<AppSession>,
    pub hasMore: BTreeMap<String, bool>,
    pub cursors: BTreeMap<String, Option<String>>,
    pub counts: BTreeMap<String, f64>,
    pub liveIds: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceLocalOverridesMigration {
    pub hiddenWorkspaceIds: Vec<String>,
    pub nameOverrides: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreateAttempt {
    pub fingerprint: String,
    pub idempotencyKey: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostSelection {
    pub sessionAffected: bool,
    pub workspaceAffected: bool,
}

// ---------------------------------------------------------------------------
// Storage: the subset of app-core/lib/storage.ts the workspaces store uses.
// ---------------------------------------------------------------------------

pub const STORAGE_KEY_ACTIVE_WORKSPACE: &str = "kimi-active-workspace";
pub const STORAGE_KEY_HIDDEN_WORKSPACES: &str = "kimi-web.hidden-workspaces";
pub const STORAGE_KEY_HIDDEN_WORKSPACE_IDS: &str = "kimi-web.hidden-workspace-ids";
pub const STORAGE_KEY_WORKSPACE_ORDER: &str = "kimi-web.workspace-order";
pub const STORAGE_KEY_WORKSPACE_SORT: &str = "kimi-web.workspace-sort";
pub const STORAGE_KEY_WORKSPACE_RECENCY_FLOOR: &str = "kimi-web.workspace-recency-floor";
pub const STORAGE_KEY_PINNED_WORKSPACES: &str = "kimi-web.pinned-workspaces";
pub const STORAGE_KEY_WORKSPACE_NAME_OVERRIDES: &str = "kimi-web.workspace-name-overrides";
pub const STORAGE_KEY_WORKSPACE_NAME_OVERRIDES_BY_ID: &str = "kimi-web.workspace-name-overrides-by-id";

/// `decodeStringList`.
pub fn decode_string_list(value: &Value) -> Option<Vec<String>> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_string)).collect())
}

/// `decodeOneOf<'manual' | 'recent'>`.
pub fn decode_workspace_sort(value: &Value) -> Option<WorkspaceSortMode> {
    match value.as_str()? {
        "manual" => Some(WorkspaceSortMode::Manual),
        "recent" => Some(WorkspaceSortMode::Recent),
        _ => None,
    }
}

/// `decodeRecencyFloor`: arrays are objects in JS, so they decode entry by
/// entry (index keys) like any other object.
pub fn decode_recency_floor(value: &Value) -> Option<HashMap<String, f64>> {
    let truthy = match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().map(|number| number != 0.0).unwrap_or(false),
        Value::String(text) => !text.is_empty(),
        _ => true,
    };
    if !truthy {
        return None;
    }
    let mut out = HashMap::new();
    match value {
        Value::Object(map) => {
            for (id, at) in map {
                if let Some(at) = at.as_f64() {
                    if at.is_finite() {
                        out.insert(id.clone(), at);
                    }
                }
            }
            Some(out)
        }
        Value::Array(items) => {
            for (index, at) in items.iter().enumerate() {
                if let Some(at) = at.as_f64() {
                    if at.is_finite() {
                        out.insert(index.to_string(), at);
                    }
                }
            }
            Some(out)
        }
        _ => None,
    }
}

/// `readPreference` + `writePreference` over one `StringStorage`.
///
/// Without an attached `UiPrefSync` this is the local mode of the TS engine
/// (legacy localStorage keys). With one attached, server values win and writes
/// go through `UiPrefSync::write` first, exactly like `writePreference`.
pub struct WorkspacePreferences {
    storage: Box<dyn StringStorage + Send>,
    ui: Option<Arc<Mutex<UiPrefSync>>>,
}

impl WorkspacePreferences {
    pub fn new(storage: Box<dyn StringStorage + Send>) -> Self {
        Self { storage, ui: None }
    }

    pub fn with_ui_preferences(storage: Box<dyn StringStorage + Send>, ui: Arc<Mutex<UiPrefSync>>) -> Self {
        Self { storage, ui: Some(ui) }
    }

    fn read_pref_value(&self, key: &str, legacy_key: &str, legacy_json: bool) -> Option<Value> {
        if let Some(ui) = &self.ui {
            let guard = ui.lock().unwrap_or_else(|error| error.into_inner());
            if guard.server_mode {
                // None of the keys this store reads are V2 keys, so the
                // imported-version fallback of readPreference never applies.
                return guard.value(key).cloned();
            }
        }
        if legacy_json {
            safe_get_json(&*self.storage, legacy_key)
        } else {
            safe_get_string(&*self.storage, legacy_key).map(Value::String)
        }
    }

    fn write_pref_value(&mut self, key: &str, legacy_key: &str, legacy_json: bool, value: Option<Value>) {
        let mut queued = false;
        let mut server = false;
        if let Some(ui) = &self.ui {
            let mut guard = ui.lock().unwrap_or_else(|error| error.into_inner());
            server = guard.server_mode;
            queued = guard.write(key, value.clone());
        }
        if queued && server {
            return;
        }
        match value {
            None => safe_remove(&mut *self.storage, legacy_key),
            Some(Value::String(text)) if !legacy_json => safe_set_string(&mut *self.storage, legacy_key, &text),
            Some(value) if legacy_json => safe_set_json(&mut *self.storage, legacy_key, &value),
            Some(value) => safe_set_string(&mut *self.storage, legacy_key, &js_string(&value)),
        }
    }

    pub fn load_active_workspace(&self) -> Option<String> {
        safe_get_string(&*self.storage, STORAGE_KEY_ACTIVE_WORKSPACE)
    }

    pub fn save_active_workspace(&mut self, id: &str) {
        safe_set_string(&mut *self.storage, STORAGE_KEY_ACTIVE_WORKSPACE, id);
    }

    pub fn remove_active_workspace(&mut self) {
        safe_remove(&mut *self.storage, STORAGE_KEY_ACTIVE_WORKSPACE);
    }

    pub fn load_hidden_workspace_ids(&self) -> Vec<String> {
        self.read_pref_value(UI_PREF_KEY_HIDDEN_WORKSPACE_IDS, STORAGE_KEY_HIDDEN_WORKSPACE_IDS, true)
            .as_ref()
            .and_then(decode_string_list)
            .unwrap_or_default()
    }

    pub fn save_hidden_workspace_ids(&mut self, ids: &[String]) {
        self.write_pref_value(
            UI_PREF_KEY_HIDDEN_WORKSPACE_IDS,
            STORAGE_KEY_HIDDEN_WORKSPACE_IDS,
            true,
            Some(json!(ids)),
        );
    }

    pub fn load_workspace_order(&self) -> Vec<String> {
        self.read_pref_value(UI_PREF_KEY_WORKSPACE_ORDER, STORAGE_KEY_WORKSPACE_ORDER, true)
            .as_ref()
            .and_then(decode_string_list)
            .unwrap_or_default()
    }

    pub fn save_workspace_order(&mut self, ids: &[String]) {
        self.write_pref_value(UI_PREF_KEY_WORKSPACE_ORDER, STORAGE_KEY_WORKSPACE_ORDER, true, Some(json!(ids)));
    }

    pub fn load_workspace_sort(&self) -> WorkspaceSortMode {
        self.read_pref_value(UI_PREF_KEY_WORKSPACE_SORT, STORAGE_KEY_WORKSPACE_SORT, false)
            .as_ref()
            .and_then(decode_workspace_sort)
            .unwrap_or(WorkspaceSortMode::Manual)
    }

    pub fn save_workspace_sort(&mut self, mode: WorkspaceSortMode) {
        let value = match mode {
            WorkspaceSortMode::Manual => "manual",
            WorkspaceSortMode::Recent => "recent",
        };
        self.write_pref_value(
            UI_PREF_KEY_WORKSPACE_SORT,
            STORAGE_KEY_WORKSPACE_SORT,
            false,
            Some(Value::String(value.to_string())),
        );
    }

    pub fn load_workspace_recency_floor(&self) -> HashMap<String, f64> {
        self.read_pref_value(
            UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR,
            STORAGE_KEY_WORKSPACE_RECENCY_FLOOR,
            true,
        )
        .as_ref()
        .and_then(decode_recency_floor)
        .unwrap_or_default()
    }

    pub fn save_workspace_recency_floor(&mut self, floor: &HashMap<String, f64>) {
        let value = serde_json::to_value(floor).unwrap_or(Value::Null);
        self.write_pref_value(
            UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR,
            STORAGE_KEY_WORKSPACE_RECENCY_FLOOR,
            true,
            Some(value),
        );
    }

    pub fn load_pinned_workspaces(&self) -> Vec<String> {
        self.read_pref_value(UI_PREF_KEY_PINNED_WORKSPACES, STORAGE_KEY_PINNED_WORKSPACES, true)
            .as_ref()
            .and_then(decode_string_list)
            .unwrap_or_default()
    }

    pub fn save_pinned_workspaces(&mut self, ids: &[String]) {
        self.write_pref_value(UI_PREF_KEY_PINNED_WORKSPACES, STORAGE_KEY_PINNED_WORKSPACES, true, Some(json!(ids)));
    }

    pub fn load_workspace_name_overrides_by_id(&self) -> BTreeMap<String, String> {
        let parsed = safe_get_json(&*self.storage, STORAGE_KEY_WORKSPACE_NAME_OVERRIDES_BY_ID);
        match parsed {
            Some(Value::Object(map)) => map
                .into_iter()
                .filter_map(|(id, name)| name.as_str().map(|name| (id, name.to_string())))
                .collect(),
            Some(Value::Array(items)) => items
                .iter()
                .enumerate()
                .filter_map(|(index, name)| name.as_str().map(|name| (index.to_string(), name.to_string())))
                .collect(),
            _ => BTreeMap::new(),
        }
    }

    pub fn save_workspace_name_overrides_by_id(&mut self, overrides: &BTreeMap<String, String>) {
        let value = Value::Object(
            overrides
                .iter()
                .map(|(id, name)| (id.clone(), Value::String(name.clone())))
                .collect(),
        );
        safe_set_json(&mut *self.storage, STORAGE_KEY_WORKSPACE_NAME_OVERRIDES_BY_ID, &value);
    }

    pub fn load_legacy_hidden_workspaces(&self) -> Option<Value> {
        safe_get_json(&*self.storage, STORAGE_KEY_HIDDEN_WORKSPACES)
    }

    pub fn load_legacy_workspace_name_overrides(&self) -> Option<Value> {
        safe_get_json(&*self.storage, STORAGE_KEY_WORKSPACE_NAME_OVERRIDES)
    }

    pub fn remove_legacy_hidden_workspaces(&mut self) {
        safe_remove(&mut *self.storage, STORAGE_KEY_HIDDEN_WORKSPACES);
    }

    pub fn remove_legacy_workspace_name_overrides(&mut self) {
        safe_remove(&mut *self.storage, STORAGE_KEY_WORKSPACE_NAME_OVERRIDES);
    }

    /// `migrateWorkspaceLocalOverrides`: moves the legacy root-keyed hidden
    /// list and name overrides onto workspace ids. `workspaces` holds
    /// `(id, root)` pairs.
    pub fn migrate_workspace_local_overrides(
        &mut self,
        workspaces: &[(String, String)],
    ) -> Option<WorkspaceLocalOverridesMigration> {
        let legacy_hidden = self.load_legacy_hidden_workspaces();
        let legacy_overrides = self.load_legacy_workspace_name_overrides();
        if legacy_hidden.is_none() && legacy_overrides.is_none() {
            return None;
        }
        let mut id_by_root_key: HashMap<String, String> = HashMap::new();
        for (id, root) in workspaces {
            let key = workspaceRootKey(root);
            id_by_root_key.entry(key).or_insert_with(|| id.clone());
        }
        let mut hidden = self.load_hidden_workspace_ids();
        if let Some(legacy_hidden) = legacy_hidden {
            if let Value::Array(items) = &legacy_hidden {
                let mapped: Vec<String> = items
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|root| id_by_root_key.get(&workspaceRootKey(root)).cloned())
                    .collect();
                if !mapped.is_empty() {
                    let mut seen: HashSet<String> = hidden.iter().cloned().collect();
                    for id in mapped {
                        if seen.insert(id.clone()) {
                            hidden.push(id);
                        }
                    }
                }
            }
            self.remove_legacy_hidden_workspaces();
            self.save_hidden_workspace_ids(&hidden);
        }
        let mut overrides = self.load_workspace_name_overrides_by_id();
        if let Some(legacy_overrides) = legacy_overrides {
            if let Value::Object(entries) = &legacy_overrides {
                let mut changed = false;
                let mut next = overrides.clone();
                for (root, name) in entries {
                    let Some(name) = name.as_str() else { continue };
                    let Some(id) = id_by_root_key.get(&workspaceRootKey(root)) else {
                        continue;
                    };
                    next.insert(id.clone(), name.to_string());
                    changed = true;
                }
                if changed {
                    overrides = next;
                }
            }
            self.remove_legacy_workspace_name_overrides();
            self.save_workspace_name_overrides_by_id(&overrides);
        }
        Some(WorkspaceLocalOverridesMigration {
            hiddenWorkspaceIds: hidden,
            nameOverrides: overrides,
        })
    }
}

fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

/// `followUiPreferences(keys, reload)` trigger rule: the listener reloads when
/// any watched key is among the changed keys.
pub fn ui_preferences_watched(changed: &[String], watched: &[&str]) -> bool {
    let watched: HashSet<&str> = watched.iter().copied().collect();
    changed.iter().any(|key| watched.contains(key.as_str()))
}

// ---------------------------------------------------------------------------
// External store seams.
// ---------------------------------------------------------------------------

pub trait WorkspacesHosts: Send + Sync {
    fn unavailable(&self, host_id: Option<&str>) -> bool;
    fn blocked(&self, host_id: Option<&str>) -> bool;
    fn hosts(&self) -> Vec<Value>;
    fn host_label(&self, host_id: &str, tr: &dyn Fn(&str) -> String) -> String;
}

pub trait WorkspacesSessions: Send + Sync {
    fn sessions(&self) -> Vec<AppSession>;
    fn active_session_id(&self) -> Option<String>;
}

pub trait WorkspacesApi: Send + Sync {
    fn delete_workspace(&self, id: &str) -> Result<(), String>;
}

pub struct GlobalWorkspacesHosts;

impl WorkspacesHosts for GlobalWorkspacesHosts {
    fn unavailable(&self, host_id: Option<&str>) -> bool {
        hostsStore().unavailable(host_id)
    }
    fn blocked(&self, host_id: Option<&str>) -> bool {
        hostsStore().blocked(host_id)
    }
    fn hosts(&self) -> Vec<Value> {
        hostsStore().hosts()
    }
    fn host_label(&self, host_id: &str, tr: &dyn Fn(&str) -> String) -> String {
        hostsStore().host_label(host_id, tr)
    }
}

pub struct GlobalWorkspacesSessions;

impl WorkspacesSessions for GlobalWorkspacesSessions {
    fn sessions(&self) -> Vec<AppSession> {
        sessions_store_snapshot().sessions
    }
    fn active_session_id(&self) -> Option<String> {
        sessions_active_session_id()
    }
}

pub struct KimiWebApiWorkspacesApi;

impl WorkspacesApi for KimiWebApiWorkspacesApi {
    fn delete_workspace(&self, id: &str) -> Result<(), String> {
        let api = get_kimi_web_api()?;
        api.call("deleteWorkspace", &json!([id])).map(|_| ())
    }
}

pub struct WorkspacesSeams {
    pub hosts: Arc<dyn WorkspacesHosts>,
    pub sessions: Arc<dyn WorkspacesSessions>,
    pub api: Arc<dyn WorkspacesApi>,
    pub visibilityKind: Option<String>,
    pub warn: Arc<dyn Fn(&str, &[Value]) + Send + Sync>,
}

impl Default for WorkspacesSeams {
    fn default() -> Self {
        Self {
            hosts: Arc::new(GlobalWorkspacesHosts),
            sessions: Arc::new(GlobalWorkspacesSessions),
            api: Arc::new(KimiWebApiWorkspacesApi),
            // This module belongs to the native desktop host.
            visibilityKind: Some(use_host_profile(true, false).visibility_kind.to_string()),
            warn: Arc::new(|message: &str, rest: &[Value]| eprintln!("{message} {rest:?}")),
        }
    }
}

// ---------------------------------------------------------------------------
// Module-level hooks (`let workspacesHooks`).
// ---------------------------------------------------------------------------

fn workspaces_hooks_slot() -> &'static Mutex<Option<WorkspacesHooks>> {
    static HOOKS: OnceLock<Mutex<Option<WorkspacesHooks>>> = OnceLock::new();
    HOOKS.get_or_init(|| Mutex::new(None))
}

pub fn setWorkspacesHooks(next: Option<WorkspacesHooks>) {
    *workspaces_hooks_slot().lock().unwrap_or_else(|error| error.into_inner()) = next;
}

fn current_workspaces_hooks() -> Option<WorkspacesHooks> {
    workspaces_hooks_slot()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

fn call_open_draft(entry: Option<&str>) {
    if let Some(hooks) = current_workspaces_hooks() {
        if let Some(callback) = &hooks.openDraft {
            callback(entry);
        }
    }
}

fn call_leave_to_draft() {
    if let Some(hooks) = current_workspaces_hooks() {
        if let Some(callback) = &hooks.leaveToDraft {
            callback();
        }
    }
}

fn call_select_session(session_id: &str, skip_track: bool) {
    if let Some(hooks) = current_workspaces_hooks() {
        if let Some(callback) = &hooks.selectSession {
            callback(session_id, skip_track);
        }
    }
}

// ---------------------------------------------------------------------------
// State.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspacesStoreState {
    pub workspaces: Vec<AppWorkspace>,
    pub storedActiveWorkspaceId: Option<String>,
    pub fsHome: Option<String>,
    pub recentRoots: Vec<String>,
    pub hiddenWorkspaceIds: Vec<String>,
    pub workspaceOrder: Vec<String>,
    pub pinnedWorkspaceIds: Vec<String>,
    pub workspaceSortMode: WorkspaceSortMode,
    pub workspaceRecencyFloor: HashMap<String, f64>,
    pub sessionsHasMoreByWorkspace: BTreeMap<String, bool>,
    pub sessionsLoadingMoreByWorkspace: BTreeMap<String, bool>,
    pub sessionsCursorByWorkspace: BTreeMap<String, Option<String>>,
    pub sessionsInitialCountByWorkspace: BTreeMap<String, f64>,
    pub trustByWorkspaceId: BTreeMap<String, bool>,
    pub trustErrorByWorkspaceId: BTreeMap<String, WorkspaceTrustError>,
    pub trustLoadingByWorkspaceId: BTreeMap<String, bool>,
    pub trustInflight: HashMap<String, WorkspaceTrustRequest>,
    pub trustErrorNotificationSignatures: HashMap<String, HashSet<String>>,
    pub nextTrustRequestId: u64,
    pub createAttempt: Option<CreateAttempt>,
    pub addWorkspaceCancelled: bool,
    pub requestedWorkspaceIds: HashSet<String>,
    pub removalSettledAt: HashMap<String, f64>,
    pub removalClock: u64,
    // `workspaceViewRows` memo state (createRowMemo<WorkspaceView>).
    pub workspaceViewRows: Vec<WorkspaceView>,
    pub workspaceViewRowsByKey: HashMap<String, WorkspaceView>,
}

impl Default for WorkspacesStoreState {
    fn default() -> Self {
        Self {
            workspaces: Vec::new(),
            storedActiveWorkspaceId: None,
            fsHome: None,
            recentRoots: Vec::new(),
            hiddenWorkspaceIds: Vec::new(),
            workspaceOrder: Vec::new(),
            pinnedWorkspaceIds: Vec::new(),
            workspaceSortMode: WorkspaceSortMode::Manual,
            workspaceRecencyFloor: HashMap::new(),
            sessionsHasMoreByWorkspace: BTreeMap::new(),
            sessionsLoadingMoreByWorkspace: BTreeMap::new(),
            sessionsCursorByWorkspace: BTreeMap::new(),
            sessionsInitialCountByWorkspace: BTreeMap::new(),
            trustByWorkspaceId: BTreeMap::new(),
            trustErrorByWorkspaceId: BTreeMap::new(),
            trustLoadingByWorkspaceId: BTreeMap::new(),
            trustInflight: HashMap::new(),
            trustErrorNotificationSignatures: HashMap::new(),
            nextTrustRequestId: 0,
            createAttempt: None,
            addWorkspaceCancelled: false,
            requestedWorkspaceIds: HashSet::new(),
            removalSettledAt: HashMap::new(),
            removalClock: 0,
            workspaceViewRows: Vec::new(),
            workspaceViewRowsByKey: HashMap::new(),
        }
    }
}

/// `hostId` is optional in TS; the fork type keeps an empty string for absent.
fn app_workspace_host_id(workspace: &AppWorkspace) -> Option<&str> {
    (!workspace.hostId.is_empty()).then_some(workspace.hostId.as_str())
}

/// `session.workspaceId` as the optional TS field.
fn session_workspace_id(session: &AppSession) -> Option<&str> {
    (!session.workspaceId.is_empty()).then_some(session.workspaceId.as_str())
}

/// `session.hostId` as the optional TS field.
fn session_host_id(session: &AppSession) -> Option<&str> {
    (!session.hostId.is_empty()).then_some(session.hostId.as_str())
}

fn workspace_visibility(workspace: &AppWorkspace) -> Option<&[String]> {
    (!workspace.visibility.is_empty()).then_some(workspace.visibility.as_slice())
}

impl ClientVisible for AppSession {
    fn visibility(&self) -> Option<&[String]> {
        (!self.visibility.is_empty()).then_some(self.visibility.as_slice())
    }
}

fn string_field(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn string_list_field(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

fn bool_map_to_value(map: &BTreeMap<String, bool>) -> Value {
    Value::Object(
        map.iter()
            .map(|(key, value)| (key.clone(), Value::Bool(*value)))
            .collect(),
    )
}

/// The fields of `AppWorkspace` the merge reads and keeps.
fn workspace_to_value(workspace: &AppWorkspace) -> Value {
    json!({
        "id": &workspace.id,
        "root": &workspace.root,
        "hostId": &workspace.hostId,
        "name": &workspace.name,
        "kind": &workspace.kind,
        "additionalDirs": &workspace.additionalDirs,
        "lastOpenedAt": &workspace.lastOpenedAt,
        "sessionCount": workspace.sessionCount,
        "clientKind": &workspace.clientKind,
        "visibility": &workspace.visibility,
    })
}

pub fn merged_workspace_from_value(value: &Value) -> AppWorkspace {
    AppWorkspace {
        id: string_field(value, "id"),
        root: string_field(value, "root"),
        hostId: string_field(value, "hostId"),
        name: string_field(value, "name"),
        kind: string_field(value, "kind"),
        additionalDirs: string_list_field(value, "additionalDirs"),
        lastOpenedAt: string_field(value, "lastOpenedAt"),
        sessionCount: value.get("sessionCount").and_then(Value::as_f64).unwrap_or(0.0),
        clientKind: string_field(value, "clientKind"),
        visibility: string_list_field(value, "visibility"),
    }
}

/// `mergeWorkspaces` reads `{ id, cwd, workspaceId, hostId }` from sessions;
/// absent optional fields must stay absent so the bucket falls back to cwd.
fn session_to_merge_value(session: &AppSession) -> Value {
    let mut object = Map::new();
    object.insert("id".to_string(), Value::String(session.id.clone()));
    object.insert("cwd".to_string(), Value::String(session.cwd.clone()));
    if let Some(workspace_id) = session_workspace_id(session) {
        object.insert("workspaceId".to_string(), Value::String(workspace_id.to_string()));
    }
    if let Some(host_id) = session_host_id(session) {
        object.insert("hostId".to_string(), Value::String(host_id.to_string()));
    }
    Value::Object(object)
}

/// `createRowMemo<WorkspaceView>((view) => view.id)` with the row equality of
/// the fork value type (the TS default `shallowEqualRow` compares each field).
fn stabilize_workspace_rows(
    prev_rows: &mut Vec<WorkspaceView>,
    prev_by_key: &mut HashMap<String, WorkspaceView>,
    next: &[WorkspaceView],
) -> Vec<WorkspaceView> {
    let mut by_key: HashMap<String, WorkspaceView> = HashMap::new();
    let mut unchanged = next.len() == prev_rows.len();
    let mut rows = Vec::with_capacity(next.len());
    for (index, row) in next.iter().enumerate() {
        let kept = match prev_by_key.get(&row.id) {
            Some(prev) if prev == row => prev.clone(),
            _ => row.clone(),
        };
        by_key.insert(kept.id.clone(), kept.clone());
        if unchanged && prev_rows.get(index) != Some(&kept) {
            unchanged = false;
        }
        rows.push(kept);
    }
    *prev_by_key = by_key;
    if unchanged {
        return prev_rows.clone();
    }
    *prev_rows = rows.clone();
    rows
}

impl WorkspacesStoreState {
    /// `workspaceIdByRoot`.
    pub fn workspace_id_by_root(&self) -> HashMap<String, String> {
        let mut map: HashMap<String, String> = HashMap::new();
        for workspace in &self.workspaces {
            let key = workspaceRootKey(&workspace.root);
            if !map.contains_key(&key) {
                map.insert(key, workspace.id.clone());
            }
        }
        map
    }

    /// `workspaceIdForSession({ workspaceId, cwd })`.
    pub fn workspace_id_for_session_parts(&self, workspace_id: Option<&str>, cwd: &str) -> String {
        if let Some(workspace_id) = workspace_id {
            return workspace_id.to_string();
        }
        if let Some(id) = self.workspace_id_by_root().get(&workspaceRootKey(cwd)) {
            return id.clone();
        }
        cwd.to_string()
    }

    pub fn workspace_id_for_session(&self, session: &AppSession) -> String {
        self.workspace_id_for_session_parts(session_workspace_id(session), &session.cwd)
    }

    /// `sessionBelongsToWorkspace`: an explicit id wins; without one the cwd
    /// must resolve to the workspace.
    pub fn session_belongs_to_workspace(&self, session: &AppSession, workspace_id: &str) -> bool {
        if session_workspace_id(session) == Some(workspace_id) {
            return true;
        }
        session_workspace_id(session).is_none() && self.workspace_id_for_session_parts(None, &session.cwd) == workspace_id
    }

    /// `mergedWorkspaces`.
    pub fn merged_workspaces(&self, sessions: &[AppSession], visibility_kind: Option<&str>) -> Vec<AppWorkspace> {
        let listed = filter_listed_sessions(sessions, visibility_kind);
        let session_values: Vec<Value> = listed.iter().map(|session| session_to_merge_value(session)).collect();
        let workspace_values: Vec<Value> = self.workspaces.iter().map(workspace_to_value).collect();
        let has_more = bool_map_to_value(&self.sessionsHasMoreByWorkspace);
        mergeWorkspaces(
            &workspace_values,
            &session_values,
            &self.hiddenWorkspaceIds,
            &has_more,
        )
        .iter()
        .map(merged_workspace_from_value)
        .collect()
    }

    /// `workspaceRecencyKeys`.
    pub fn workspace_recency_keys(&self, merged: &[AppWorkspace]) -> HashMap<String, f64> {
        buildWorkspaceRecencyKeys(merged, &self.workspaceRecencyFloor, |workspace: &AppWorkspace| {
            (
                workspace.id.clone(),
                (!workspace.lastOpenedAt.is_empty()).then_some(workspace.lastOpenedAt.as_str()),
            )
        })
    }

    /// `workspacesView` before the row memo.
    pub fn workspaces_view(&self, sessions: &[AppSession], visibility_kind: Option<&str>) -> Vec<WorkspaceView> {
        let merged = self.merged_workspaces(sessions, visibility_kind);
        let views: Vec<WorkspaceView> = merged
            .iter()
            .filter(|workspace| is_visible_to_client(workspace_visibility(workspace), visibility_kind))
            .map(|workspace| WorkspaceView {
                id: workspace.id.clone(),
                name: workspace.name.clone(),
                root: workspace.root.clone(),
                hostId: workspace.hostId.clone(),
                shortPath: if app_workspace_host_id(workspace).is_none() {
                    shortenHome(&workspace.root, self.fsHome.as_deref())
                } else {
                    native_path(&workspace.root)
                },
                additionalDirs: workspace.additionalDirs.clone(),
                sessionCount: workspace.sessionCount,
            })
            .collect();
        if self.workspaceSortMode == WorkspaceSortMode::Recent {
            let keys = self.workspace_recency_keys(&merged);
            sortWorkspacesByRecent(&views, |view: &WorkspaceView| view.id.as_str(), &keys)
        } else {
            sortByWorkspaceOrder(&views, |view: &WorkspaceView| view.id.as_str(), &self.workspaceOrder)
        }
    }
}

/// `shortenHome`: display form of a workspace root relative to the home dir.
fn shortenHome(path: &str, home: Option<&str>) -> String {
    let display = native_path(path);
    let Some(home) = home.filter(|home| !home.is_empty()) else {
        return match unix_home_suffix(path) {
            Some(rest) => format!("~{rest}"),
            None => display,
        };
    };
    let home_key = workspaceRootKey(home);
    let path_key = workspaceRootKey(path);
    if path_key == home_key {
        return "~".to_string();
    }
    if !path_key.starts_with(&format!("{home_key}/")) {
        return display;
    }
    let trimmed_home = home.trim_end_matches(['/', '\\']);
    format!("~{}", js_slice_from_utf16(&display, trimmed_home.encode_utf16().count()))
}

/// `path.match(/^\/(?:Users|home)\/[^/]+(\/.*)?$/)` capture group 1.
fn unix_home_suffix(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/Users/").or_else(|| path.strip_prefix("/home/"))?;
    let mut parts = rest.splitn(2, '/');
    let user = parts.next().unwrap_or("");
    if user.is_empty() {
        return None;
    }
    match parts.next() {
        Some(tail) => Some(format!("/{tail}")),
        None => Some(String::new()),
    }
}

/// JS `String.prototype.slice(start)` with a UTF-16 index.
fn js_slice_from_utf16(value: &str, start: usize) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    String::from_utf16_lossy(&units[start.min(units.len())..])
}

// ---------------------------------------------------------------------------
// The store.
// ---------------------------------------------------------------------------

pub struct ProcessWorkspacesStorage(Arc<Mutex<HashMap<String, String>>>);

impl Default for ProcessWorkspacesStorage {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(HashMap::new())))
    }
}

impl StringStorage for ProcessWorkspacesStorage {
    fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
        Ok(self.0.lock().unwrap_or_else(|error| error.into_inner()).get(key).cloned())
    }
    fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(key.to_string(), value.to_string());
        Ok(())
    }
    fn remove_item(&mut self, key: &str) -> Result<(), ()> {
        self.0.lock().unwrap_or_else(|error| error.into_inner()).remove(key);
        Ok(())
    }
}

/// Handle to the ported `kimi.workspaces` store (the TS Pinia singleton proxy).
#[derive(Clone)]
pub struct WorkspacesStore {
    state: Arc<Mutex<WorkspacesStoreState>>,
    prefs: Arc<Mutex<WorkspacePreferences>>,
    seams: Arc<WorkspacesSeams>,
}

impl WorkspacesStore {
    pub fn new(prefs: WorkspacePreferences, seams: WorkspacesSeams) -> Self {
        let mut state = WorkspacesStoreState::default();
        state.storedActiveWorkspaceId = prefs.load_active_workspace();
        state.hiddenWorkspaceIds = prefs.load_hidden_workspace_ids();
        state.workspaceOrder = prefs.load_workspace_order();
        state.pinnedWorkspaceIds = prefs.load_pinned_workspaces();
        state.workspaceSortMode = prefs.load_workspace_sort();
        state.workspaceRecencyFloor = prefs.load_workspace_recency_floor();
        Self {
            state: Arc::new(Mutex::new(state)),
            prefs: Arc::new(Mutex::new(prefs)),
            seams: Arc::new(seams),
        }
    }

    pub fn with_default_seams(prefs: WorkspacePreferences) -> Self {
        Self::new(prefs, WorkspacesSeams::default())
    }

    fn lock_state(&self) -> MutexGuard<'_, WorkspacesStoreState> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn lock_prefs(&self) -> MutexGuard<'_, WorkspacePreferences> {
        self.prefs.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn seams(&self) -> &WorkspacesSeams {
        &self.seams
    }

    // --- exposed refs ------------------------------------------------------

    pub fn workspaces(&self) -> Vec<AppWorkspace> {
        self.lock_state().workspaces.clone()
    }

    pub fn set_workspaces(&self, next: Vec<AppWorkspace>) {
        self.lock_state().workspaces = next;
    }

    pub fn storedActiveWorkspaceId(&self) -> Option<String> {
        self.lock_state().storedActiveWorkspaceId.clone()
    }

    pub fn fsHome(&self) -> Option<String> {
        self.lock_state().fsHome.clone()
    }

    pub fn recentRoots(&self) -> Vec<String> {
        self.lock_state().recentRoots.clone()
    }

    pub fn hiddenWorkspaceIds(&self) -> Vec<String> {
        self.lock_state().hiddenWorkspaceIds.clone()
    }

    pub fn workspaceOrder(&self) -> Vec<String> {
        self.lock_state().workspaceOrder.clone()
    }

    pub fn pinnedWorkspaceIds(&self) -> Vec<String> {
        self.lock_state().pinnedWorkspaceIds.clone()
    }

    pub fn workspaceSortMode(&self) -> WorkspaceSortMode {
        self.lock_state().workspaceSortMode
    }

    pub fn workspaceRecencyFloor(&self) -> HashMap<String, f64> {
        self.lock_state().workspaceRecencyFloor.clone()
    }

    pub fn sessionsHasMoreByWorkspace(&self) -> BTreeMap<String, bool> {
        self.lock_state().sessionsHasMoreByWorkspace.clone()
    }

    pub fn sessionsLoadingMoreByWorkspace(&self) -> BTreeMap<String, bool> {
        self.lock_state().sessionsLoadingMoreByWorkspace.clone()
    }

    pub fn sessionsCursorByWorkspace(&self) -> BTreeMap<String, Option<String>> {
        self.lock_state().sessionsCursorByWorkspace.clone()
    }

    pub fn sessionsInitialCountByWorkspace(&self) -> BTreeMap<String, f64> {
        self.lock_state().sessionsInitialCountByWorkspace.clone()
    }

    pub fn trustByWorkspaceId(&self) -> BTreeMap<String, bool> {
        self.lock_state().trustByWorkspaceId.clone()
    }

    pub fn trustErrorByWorkspaceId(&self) -> BTreeMap<String, WorkspaceTrustError> {
        self.lock_state().trustErrorByWorkspaceId.clone()
    }

    pub fn trustLoadingByWorkspaceId(&self) -> BTreeMap<String, bool> {
        self.lock_state().trustLoadingByWorkspaceId.clone()
    }

    pub fn trustOf(&self, workspace_id: &str) -> Option<bool> {
        self.lock_state().trustByWorkspaceId.get(workspace_id).copied()
    }

    pub fn trustError(&self, workspace_id: &str) -> Option<WorkspaceTrustError> {
        self.lock_state().trustErrorByWorkspaceId.get(workspace_id).cloned()
    }

    pub fn trustLoading(&self, workspace_id: &str) -> bool {
        self.lock_state()
            .trustLoadingByWorkspaceId
            .get(workspace_id)
            .copied()
            .unwrap_or(false)
    }

    // --- computed values ---------------------------------------------------

    pub fn workspaceIdByRoot(&self) -> HashMap<String, String> {
        self.lock_state().workspace_id_by_root()
    }

    pub fn workspaceIdForSession(&self, session: &AppSession) -> String {
        self.lock_state().workspace_id_for_session(session)
    }

    pub fn sessionBelongsToWorkspace(&self, session: &AppSession, workspace_id: &str) -> bool {
        self.lock_state().session_belongs_to_workspace(session, workspace_id)
    }

    pub fn mergedWorkspaces(&self) -> Vec<AppWorkspace> {
        let sessions = self.seams.sessions.sessions();
        let state = self.lock_state();
        state.merged_workspaces(&sessions, self.seams.visibilityKind.as_deref())
    }

    pub fn workspaceRecencyKeys(&self) -> HashMap<String, f64> {
        let merged = self.mergedWorkspaces();
        let floor = self.lock_state().workspaceRecencyFloor.clone();
        buildWorkspaceRecencyKeys(&merged, &floor, |workspace: &AppWorkspace| {
            (
                workspace.id.clone(),
                (!workspace.lastOpenedAt.is_empty()).then_some(workspace.lastOpenedAt.as_str()),
            )
        })
    }

    fn workspaces_view_unmemoized(&self) -> Vec<WorkspaceView> {
        let sessions = self.seams.sessions.sessions();
        let state = self.lock_state();
        state.workspaces_view(&sessions, self.seams.visibilityKind.as_deref())
    }

    /// `workspacesView` through the row memo.
    pub fn workspacesView(&self) -> Vec<WorkspaceView> {
        let next = self.workspaces_view_unmemoized();
        let mut state = self.lock_state();
        let WorkspacesStoreState {
            workspaceViewRows,
            workspaceViewRowsByKey,
            ..
        } = &mut *state;
        stabilize_workspace_rows(workspaceViewRows, workspaceViewRowsByKey, &next)
    }

    pub fn workspaceById(&self) -> HashMap<String, WorkspaceView> {
        self.workspacesView()
            .into_iter()
            .map(|workspace| (workspace.id.clone(), workspace))
            .collect()
    }

    pub fn visibleWorkspaceIds(&self) -> HashSet<String> {
        self.workspacesView()
            .into_iter()
            .filter(|workspace| !self.seams.hosts.unavailable(workspace.host_id()))
            .map(|workspace| workspace.id)
            .collect()
    }

    pub fn activeWorkspaceId(&self) -> Option<String> {
        let visible = self.visibleWorkspaceIds();
        if let Some(id) = self.storedActiveWorkspaceId() {
            if !id.is_empty() && visible.contains(&id) {
                return Some(id);
            }
        }
        self.workspacesView()
            .into_iter()
            .find(|workspace| !self.seams.hosts.unavailable(workspace.host_id()))
            .map(|workspace| workspace.id)
    }

    pub fn visibleWorkspace(&self) -> Option<WorkspaceView> {
        // TS `id ? workspaceById.get(id) ?? null : null`: an empty id is falsy.
        let id = self.activeWorkspaceId().filter(|id| !id.is_empty())?;
        self.workspaceById().get(&id).cloned()
    }

    /// `visibleWorkspace.value?.hostId === undefined`: also true with no
    /// visible workspace (optional chaining yields undefined).
    pub fn isLocalWorkspace(&self) -> bool {
        self.visibleWorkspace()
            .and_then(|workspace| workspace.host_id().map(str::to_string))
            .is_none()
    }

    pub fn sessionPanelRoots(&self, session: &AppSession) -> PanelRoots {
        let id = self.workspaceIdForSession(session);
        let workspace = { self.lock_state().workspaces.iter().find(|w| w.id == id).cloned() };
        let session_input = PanelRootSession {
            cwd: session_working_directory_of(session),
        };
        let workspace_input = workspace.map(|workspace| PanelRootWorkspace {
            root: workspace.root,
            additional_dirs: workspace.additionalDirs,
        });
        panel_roots(Some(&session_input), workspace_input.as_ref())
    }

    pub fn activePanelRoots(&self) -> PanelRoots {
        let sessions = self.seams.sessions.sessions();
        let session_id = self.seams.sessions.active_session_id();
        let session = session_id
            .as_ref()
            .filter(|id| !id.is_empty())
            .and_then(|id| sessions.iter().find(|s| &s.id == id));
        match session {
            Some(session) => self.sessionPanelRoots(session),
            None => {
                let workspace_input = self.visibleWorkspace().map(|workspace| PanelRootWorkspace {
                    root: workspace.root,
                    additional_dirs: workspace.additionalDirs,
                });
                panel_roots(None, workspace_input.as_ref())
            }
        }
    }

    pub fn activePanelRoot(&self) -> String {
        self.activePanelRoots().root
    }

    // --- preferences and watchers -----------------------------------------

    /// The five `followUiPreferences` registrations of the store setup.
    pub fn followUiPreferences(&self, changed: &[String]) {
        if ui_preferences_watched(changed, &[UI_PREF_KEY_HIDDEN_WORKSPACE_IDS]) {
            let next = self.lock_prefs().load_hidden_workspace_ids();
            self.lock_state().hiddenWorkspaceIds = next;
        }
        if ui_preferences_watched(changed, &[UI_PREF_KEY_WORKSPACE_ORDER]) {
            let next = self.lock_prefs().load_workspace_order();
            self.lock_state().workspaceOrder = next;
        }
        if ui_preferences_watched(changed, &[UI_PREF_KEY_PINNED_WORKSPACES]) {
            let next = self.lock_prefs().load_pinned_workspaces();
            self.lock_state().pinnedWorkspaceIds = next;
        }
        if ui_preferences_watched(changed, &[UI_PREF_KEY_WORKSPACE_SORT]) {
            let next = self.lock_prefs().load_workspace_sort();
            self.lock_state().workspaceSortMode = next;
        }
        if ui_preferences_watched(changed, &[UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR]) {
            let next = self.lock_prefs().load_workspace_recency_floor();
            self.lock_state().workspaceRecencyFloor = next;
        }
    }

    /// `watch(() => sessionsStore().sessions, ...)`: raise the recency floor.
    pub fn reconcileWorkspaceRecencyFloor(&self) {
        let sessions = self.seams.sessions.sessions();
        let workspace_by_session: HashMap<String, String> = {
            let state = self.lock_state();
            sessions
                .iter()
                .map(|session| (session.id.clone(), state.workspace_id_for_session(session)))
                .collect()
        };
        let current = currentActivityKeys(&sessions, |session: &AppSession| {
            (
                (!session.parentSessionId.is_empty()).then_some(session.parentSessionId.as_str()),
                session.archived,
                session.updatedAt.as_str(),
                workspace_by_session
                    .get(&session.id)
                    .cloned()
                    .unwrap_or_else(|| session.cwd.clone()),
            )
        });
        let floor = self.lock_state().workspaceRecencyFloor.clone();
        let (next, changed) = reconcileRecencyFloor(&floor, &current);
        if !changed {
            return;
        }
        self.lock_state().workspaceRecencyFloor = next.clone();
        self.lock_prefs().save_workspace_recency_floor(&next);
    }

    // --- trust state -------------------------------------------------------

    /// `trustErrorSignature`: `[operation, code, status, message, cause.name,
    /// cause.message].join('\0')`; absent fields join as empty strings.
    pub fn trustErrorSignature(error: &WorkspaceTrustError) -> String {
        let (cause_name, cause_message) = match &error.cause {
            Some(cause) => errorInfo(cause),
            None => (None, None),
        };
        [
            error.operation.clone(),
            error.code.map(|code| code.to_string()).unwrap_or_default(),
            error.status.map(js_number_to_string).unwrap_or_default(),
            error.message.clone(),
            cause_name.unwrap_or_default(),
            cause_message.unwrap_or_default(),
        ]
        .join("\0")
    }

    pub fn setTrustError(&self, workspace_id: &str, error: Option<WorkspaceTrustError>) {
        let mut state = self.lock_state();
        match error {
            Some(error) => {
                state
                    .trustErrorByWorkspaceId
                    .insert(workspace_id.to_string(), error);
            }
            None => {
                state.trustErrorNotificationSignatures.remove(workspace_id);
                state.trustErrorByWorkspaceId.remove(workspace_id);
            }
        }
    }

    pub fn hasTrustErrorNotified(&self, workspace_id: &str, error: &WorkspaceTrustError) -> bool {
        let signature = Self::trustErrorSignature(error);
        self.lock_state()
            .trustErrorNotificationSignatures
            .get(workspace_id)
            .map(|notified| notified.contains(&signature))
            .unwrap_or(false)
    }

    pub fn markTrustErrorNotified(&self, workspace_id: &str, error: &WorkspaceTrustError) {
        let signature = Self::trustErrorSignature(error);
        self.lock_state()
            .trustErrorNotificationSignatures
            .entry(workspace_id.to_string())
            .or_default()
            .insert(signature);
    }

    pub fn recordWorkspaceTrust(&self, workspace_id: &str, trusted: bool) {
        self.lock_state()
            .trustByWorkspaceId
            .insert(workspace_id.to_string(), trusted);
        self.setTrustError(workspace_id, None);
    }

    pub fn newTrustRequest(&self, signal: Option<AbortSignal>) -> WorkspaceTrustRequest {
        let mut state = self.lock_state();
        state.nextTrustRequestId += 1;
        WorkspaceTrustRequest {
            id: state.nextTrustRequestId,
            signal,
        }
    }

    pub fn trustRequest(&self, workspace_id: &str) -> Option<WorkspaceTrustRequest> {
        self.lock_state().trustInflight.get(workspace_id).cloned()
    }

    pub fn beginTrustRequest(&self, workspace_id: &str, request: &WorkspaceTrustRequest) {
        self.lock_state()
            .trustInflight
            .insert(workspace_id.to_string(), request.clone());
        self.setTrustLoading(workspace_id, true);
    }

    pub fn settleTrustRequest(&self, workspace_id: &str, request: &WorkspaceTrustRequest) {
        let settled = {
            let mut state = self.lock_state();
            if state.trustInflight.get(workspace_id) == Some(request) {
                state.trustInflight.remove(workspace_id);
                true
            } else {
                false
            }
        };
        if settled {
            self.setTrustLoading(workspace_id, false);
        }
    }

    pub fn dropTrustRequest(&self, workspace_id: &str) {
        self.lock_state().trustInflight.remove(workspace_id);
        self.setTrustLoading(workspace_id, false);
    }

    fn setTrustLoading(&self, workspace_id: &str, loading: bool) {
        self.lock_state()
            .trustLoadingByWorkspaceId
            .insert(workspace_id.to_string(), loading);
    }

    fn clearWorkspaceTrustState(&self, workspace_ids: &[String], clear_cached: bool) {
        let mut state = self.lock_state();
        let mut trust_changed = false;
        let mut next_trust = clear_cached.then(|| state.trustByWorkspaceId.clone());
        for id in workspace_ids {
            state.trustInflight.remove(id);
            state.trustErrorNotificationSignatures.remove(id);
            state.trustErrorByWorkspaceId.remove(id);
            if state.trustLoadingByWorkspaceId.get(id).copied() == Some(true) {
                state.trustLoadingByWorkspaceId.insert(id.clone(), false);
            }
            if let Some(next) = next_trust.as_mut() {
                if next.remove(id).is_some() {
                    trust_changed = true;
                }
            }
        }
        if let Some(next) = next_trust {
            if trust_changed {
                state.trustByWorkspaceId = next;
            }
        }
    }

    fn clearWorkspacePaginationState(&self, workspace_ids: &[String]) {
        fn omit<T: Clone>(record: &BTreeMap<String, T>, stale: &HashSet<&str>) -> Option<BTreeMap<String, T>> {
            let mut changed = false;
            let mut next = record.clone();
            for id in stale {
                if next.remove(*id).is_some() {
                    changed = true;
                }
            }
            changed.then_some(next)
        }
        let stale: HashSet<&str> = workspace_ids.iter().map(String::as_str).collect();
        let mut state = self.lock_state();
        let next = omit(&state.sessionsHasMoreByWorkspace, &stale);
        if let Some(next) = next {
            state.sessionsHasMoreByWorkspace = next;
        }
        let next = omit(&state.sessionsLoadingMoreByWorkspace, &stale);
        if let Some(next) = next {
            state.sessionsLoadingMoreByWorkspace = next;
        }
        let next = omit(&state.sessionsCursorByWorkspace, &stale);
        if let Some(next) = next {
            state.sessionsCursorByWorkspace = next;
        }
        let next = omit(&state.sessionsInitialCountByWorkspace, &stale);
        if let Some(next) = next {
            state.sessionsInitialCountByWorkspace = next;
        }
    }

    // --- host selection ----------------------------------------------------

    fn inspectHostSelection(&self, host_set: &HashSet<String>, affected_workspace_ids: &HashSet<String>) -> HostSelection {
        let sessions = self.seams.sessions.sessions();
        let active_sid = self.seams.sessions.active_session_id();
        let active_session = active_sid
            .as_ref()
            .filter(|id| !id.is_empty())
            .and_then(|id| sessions.iter().find(|session| &session.id == id));
        let session_ws_id: Option<String> = match active_session {
            Some(session) => session_workspace_id(session)
                .map(str::to_string)
                .or_else(|| Some(self.workspaceIdForSession(session))),
            None => None,
        };
        let session_host_id: Option<String> = match active_session {
            Some(session) => match session_host_id(session) {
                Some(host_id) => Some(host_id.to_string()),
                None => session_ws_id
                    .as_ref()
                    .filter(|workspace_id| !workspace_id.is_empty())
                    .and_then(|workspace_id| {
                        self.mergedWorkspaces()
                            .into_iter()
                            .find(|workspace| &workspace.id == workspace_id)
                            .and_then(|workspace| app_workspace_host_id(&workspace).map(str::to_string))
                    }),
            },
            None => None,
        };
        let stored_id = self.storedActiveWorkspaceId();
        let stored_host_id = stored_id
            .as_ref()
            .filter(|id| !id.is_empty())
            .and_then(|id| {
                self.workspaceById()
                    .get(id)
                    .and_then(|workspace| workspace.host_id().map(str::to_string))
            });
        HostSelection {
            sessionAffected: session_host_id
                .as_ref()
                .map(|host_id| host_set.contains(host_id))
                .unwrap_or(false)
                || session_ws_id
                    .as_ref()
                    .map(|workspace_id| affected_workspace_ids.contains(workspace_id))
                    .unwrap_or(false),
            workspaceAffected: stored_host_id
                .as_ref()
                .map(|host_id| host_set.contains(host_id))
                .unwrap_or(false)
                || stored_id
                    .as_ref()
                    .map(|workspace_id| affected_workspace_ids.contains(workspace_id))
                    .unwrap_or(false),
        }
    }

    /// Returns whether `leaveToDraft` should run.
    fn applyHostSelectionExit(&self, selection: HostSelection, excluded: Option<&HashSet<String>>) -> bool {
        if selection.workspaceAffected {
            self.migrateActiveWorkspaceAfterRemoval(excluded);
        }
        selection.sessionAffected || selection.workspaceAffected
    }

    pub fn migrateActiveWorkspaceAfterRemoval(&self, excluded_ids: Option<&HashSet<String>>) {
        let next_workspace = self
            .workspacesView()
            .into_iter()
            .find(|workspace| {
                !excluded_ids
                    .map(|excluded| excluded.contains(&workspace.id))
                    .unwrap_or(false)
                    && !self.seams.hosts.unavailable(workspace.host_id())
            })
            .map(|workspace| workspace.id);
        self.lock_state().storedActiveWorkspaceId = next_workspace.clone();
        match next_workspace {
            Some(id) if !id.is_empty() => self.lock_prefs().save_active_workspace(&id),
            _ => self.lock_prefs().remove_active_workspace(),
        }
    }

    pub fn handleUnavailableHosts(&self, host_ids: &[String]) {
        if host_ids.is_empty() {
            return;
        }
        let host_set: HashSet<String> = host_ids.iter().cloned().collect();
        let affected: Vec<String> = self
            .mergedWorkspaces()
            .into_iter()
            .filter(|workspace| {
                app_workspace_host_id(workspace)
                    .map(|host_id| host_set.contains(host_id))
                    .unwrap_or(false)
            })
            .map(|workspace| workspace.id)
            .collect();
        let affected_set: HashSet<String> = affected.iter().cloned().collect();
        let selection = self.inspectHostSelection(&host_set, &affected_set);
        self.clearWorkspaceTrustState(&affected, false);
        if self.applyHostSelectionExit(selection, Some(&affected_set)) {
            call_leave_to_draft();
        }
    }

    pub fn removeHostWorkspaces(&self, host_ids: &[String]) -> Vec<String> {
        if host_ids.is_empty() {
            return Vec::new();
        }
        let host_set: HashSet<String> = host_ids.iter().cloned().collect();
        let affected: Vec<String> = self
            .mergedWorkspaces()
            .into_iter()
            .filter(|workspace| {
                app_workspace_host_id(workspace)
                    .map(|host_id| host_set.contains(host_id))
                    .unwrap_or(false)
            })
            .map(|workspace| workspace.id)
            .collect();
        let affected_set: HashSet<String> = affected.iter().cloned().collect();
        let selection = self.inspectHostSelection(&host_set, &affected_set);
        {
            let mut state = self.lock_state();
            state.workspaces.retain(|workspace| match app_workspace_host_id(workspace) {
                Some(host_id) => !host_set.contains(host_id),
                None => true,
            });
        }
        self.clearWorkspaceTrustState(&affected, true);
        self.clearWorkspacePaginationState(&affected);
        if self.applyHostSelectionExit(selection, Some(&affected_set)) {
            call_leave_to_draft();
        }
        affected
    }

    // -- unseen workspace ids ----------------------------------------------

    fn claim_unseen<I: IntoIterator<Item = Option<String>>>(&self, workspace_ids: I) -> Vec<String> {
        let mut state = self.lock_state();
        let mut seen: HashSet<String> = state.workspaces.iter().map(|workspace| workspace.id.clone()).collect();
        seen.extend(state.requestedWorkspaceIds.iter().cloned());
        let mut unseen = Vec::new();
        for id in workspace_ids {
            if let Some(id) = id {
                if !seen.contains(&id) {
                    unseen.push(id);
                }
            }
        }
        for id in &unseen {
            state.requestedWorkspaceIds.insert(id.clone());
        }
        unseen
    }

    pub fn claimUnseenWorkspaceIds(&self, sessions: &[AppSession]) -> Vec<String> {
        self.claim_unseen(sessions.iter().map(|session| session_workspace_id(session).map(str::to_string)))
    }

    /// The `useWorkspaceLoader` host passes plain workspace ids.
    pub fn claimUnseenWorkspaceIdsFromIds(&self, ids: &[String]) -> Vec<String> {
        self.claim_unseen(ids.iter().map(|id| Some(id.clone())))
    }

    pub fn releaseUnseenWorkspaceIds(&self, ids: &[String]) {
        let mut state = self.lock_state();
        for id in ids {
            state.requestedWorkspaceIds.remove(id);
        }
    }

    pub fn mergeListedWorkspaces(&self, list: Vec<AppWorkspace>, requested_at: u64) {
        {
            let mut state = self.lock_state();
            for workspace in &list {
                state.requestedWorkspaceIds.remove(&workspace.id);
            }
        }
        self.showRelistedWorkspaces(&list, requested_at);
        let overrides = self.lock_prefs().load_workspace_name_overrides_by_id();
        let mut state = self.lock_state();
        let known: HashSet<String> = state
            .workspaces
            .iter()
            .map(|workspace| workspace.id.clone())
            .chain(state.hiddenWorkspaceIds.iter().cloned())
            .collect();
        let added: Vec<AppWorkspace> = list
            .into_iter()
            .filter(|workspace| !known.contains(&workspace.id))
            .collect();
        if !added.is_empty() {
            let mut next = apply_workspace_name_overrides(&overrides, added);
            next.extend(state.workspaces.iter().cloned());
            state.workspaces = next;
        }
    }

    // -- selection and ordering --------------------------------------------

    pub fn selectWorkspace(&self, id: &str) {
        self.lock_state().storedActiveWorkspaceId = Some(id.to_string());
        self.lock_prefs().save_active_workspace(id);
    }

    pub fn setWorkspaceSortMode(&self, mode: WorkspaceSortMode) {
        {
            let mut state = self.lock_state();
            if state.workspaceSortMode == mode {
                return;
            }
            state.workspaceSortMode = mode;
        }
        self.lock_prefs().save_workspace_sort(mode);
    }

    pub fn reorderWorkspaces(&self, ids: &[String]) {
        self.lock_state().workspaceOrder = ids.to_vec();
        self.lock_prefs().save_workspace_order(ids);
    }

    pub fn setPinnedWorkspaceIds(&self, ids: &[String]) {
        {
            let mut state = self.lock_state();
            if shallow_equal_array(&state.pinnedWorkspaceIds, ids) {
                return;
            }
            state.pinnedWorkspaceIds = ids.to_vec();
        }
        self.lock_prefs().save_pinned_workspaces(ids);
    }

    pub fn reconcileOrder(&self, current_ids: &[String]) {
        let recency = self.workspaceRecencyKeys();
        let (order, floor) = {
            let state = self.lock_state();
            (state.workspaceOrder.clone(), state.workspaceRecencyFloor.clone())
        };
        let next = reconcileWorkspaceOrder(current_ids, &order, Some(&recency));
        let alive: HashSet<String> = current_ids.iter().cloned().collect();
        let (pruned_floor, floor_changed) = pruneRecencyFloor(&floor, &alive);
        {
            let mut state = self.lock_state();
            if let Some(next) = &next {
                state.workspaceOrder = next.clone();
            }
            if floor_changed {
                state.workspaceRecencyFloor = pruned_floor.clone();
            }
        }
        if let Some(next) = next {
            self.lock_prefs().save_workspace_order(&next);
        }
        if floor_changed {
            self.lock_prefs().save_workspace_recency_floor(&pruned_floor);
        }
    }

    // -- lists --------------------------------------------------------------

    pub fn applyWorkspaceList(&self, list: Vec<AppWorkspace>, requested_at: u64) {
        self.showRelistedWorkspaces(&list, requested_at);
        let identities: Vec<(String, String)> = list
            .iter()
            .map(|workspace| (workspace.id.clone(), workspace.root.clone()))
            .collect();
        let migrated = self.lock_prefs().migrate_workspace_local_overrides(&identities);
        if let Some(migrated) = migrated {
            self.lock_state().hiddenWorkspaceIds = migrated.hiddenWorkspaceIds;
        }
        let overrides = self.lock_prefs().load_workspace_name_overrides_by_id();
        self.lock_state().workspaces = apply_workspace_name_overrides(&overrides, list);
    }

    pub fn clearWorkspaces(&self) {
        self.lock_state().workspaces.clear();
    }

    pub fn setFsHome(&self, home: Option<String>, roots: Vec<String>) {
        let mut state = self.lock_state();
        state.fsHome = home;
        state.recentRoots = roots;
    }

    pub fn nameOverridesById(&self) -> BTreeMap<String, String> {
        self.lock_prefs().load_workspace_name_overrides_by_id()
    }

    pub fn forgetWorkspaceNameOverride(&self, id: &str) {
        let mut overrides = self.lock_prefs().load_workspace_name_overrides_by_id();
        if !overrides.contains_key(id) {
            return;
        }
        overrides.remove(id);
        self.lock_prefs().save_workspace_name_overrides_by_id(&overrides);
    }

    pub fn upsertWorkspacePreserveOrder(&self, workspace: &AppWorkspace) {
        let override_name = self
            .lock_prefs()
            .load_workspace_name_overrides_by_id()
            .get(&workspace.id)
            .cloned();
        let mut next_workspace = workspace.clone();
        if let Some(name) = override_name {
            next_workspace.name = name;
        }
        let hidden_next = {
            let mut state = self.lock_state();
            if state.hiddenWorkspaceIds.iter().any(|id| id == &next_workspace.id) {
                state.hiddenWorkspaceIds.retain(|id| id != &next_workspace.id);
                Some(state.hiddenWorkspaceIds.clone())
            } else {
                None
            }
        };
        if let Some(hidden) = hidden_next {
            self.lock_prefs().save_hidden_workspace_ids(&hidden);
        }
        let mut state = self.lock_state();
        match state.workspaces.iter().position(|workspace| workspace.id == next_workspace.id) {
            None => {
                let mut next = vec![next_workspace];
                next.extend(state.workspaces.iter().cloned());
                state.workspaces = next;
            }
            Some(index) => {
                state.workspaces[index] = next_workspace;
            }
        }
    }

    pub fn hideWorkspace(&self, id: &str) {
        let (pinned_next, hidden_next) = {
            let mut state = self.lock_state();
            let pinned: Vec<String> = state
                .pinnedWorkspaceIds
                .iter()
                .filter(|existing| existing.as_str() != id)
                .cloned()
                .collect();
            let pinned_changed = !shallow_equal_array(&state.pinnedWorkspaceIds, &pinned);
            if pinned_changed {
                state.pinnedWorkspaceIds = pinned.clone();
            }
            state.requestedWorkspaceIds.remove(id);
            let hidden = if !id.is_empty()
                && !state.hiddenWorkspaceIds.iter().any(|existing| existing == id)
            {
                state.hiddenWorkspaceIds.push(id.to_string());
                Some(state.hiddenWorkspaceIds.clone())
            } else {
                None
            };
            (pinned_changed.then_some(pinned), hidden)
        };
        if let Some(pinned) = pinned_next {
            self.lock_prefs().save_pinned_workspaces(&pinned);
        }
        if let Some(hidden) = hidden_next {
            self.lock_prefs().save_hidden_workspace_ids(&hidden);
        }
    }

    // -- removal bookkeeping ------------------------------------------------

    pub fn removalCheckpoint(&self) -> u64 {
        self.lock_state().removalClock
    }

    pub fn holdRemoval(&self, id: &str) {
        self.lock_state()
            .removalSettledAt
            .insert(id.to_string(), f64::INFINITY);
    }

    pub fn setStoredActiveWorkspaceId(&self, id: Option<String>) {
        self.lock_state().storedActiveWorkspaceId = id.clone();
        match id {
            Some(id) if !id.is_empty() => self.lock_prefs().save_active_workspace(&id),
            _ => self.lock_prefs().remove_active_workspace(),
        }
    }

    pub fn setWorkspaceRecencyFloor(&self, next: HashMap<String, f64>) {
        self.lock_state().workspaceRecencyFloor = next.clone();
        self.lock_prefs().save_workspace_recency_floor(&next);
    }

    pub fn removeHostWorkspaceEntries(&self, host_ids: &HashSet<String>, workspace_ids: &[String]) {
        self.lock_state()
            .workspaces
            .retain(|w| w.hostId.is_empty() || !host_ids.contains(&w.hostId));
        self.clearWorkspaceTrustState(workspace_ids, true);
        self.clearWorkspacePaginationState(workspace_ids);
    }

    pub fn settleRemoval(&self, id: &str) {
        let mut state = self.lock_state();
        state.removalClock += 1;
        let clock = state.removalClock as f64;
        state.removalSettledAt.insert(id.to_string(), clock);
    }

    pub fn showRelistedWorkspaces(&self, list: &[AppWorkspace], requested_at: u64) {
        let hidden_next = {
            let state = self.lock_state();
            let relisted: HashSet<&str> = list
                .iter()
                .filter(|workspace| {
                    workspace.kind == "implicit"
                        && state.removalSettledAt.get(&workspace.id).copied().unwrap_or(0.0)
                            <= requested_at as f64
                })
                .map(|workspace| workspace.id.as_str())
                .collect();
            let hidden: Vec<String> = state
                .hiddenWorkspaceIds
                .iter()
                .filter(|id| !relisted.contains(id.as_str()))
                .cloned()
                .collect();
            if hidden.len() == state.hiddenWorkspaceIds.len() {
                return;
            }
            hidden
        };
        self.lock_state().hiddenWorkspaceIds = hidden_next.clone();
        self.lock_prefs().save_hidden_workspace_ids(&hidden_next);
    }

    pub fn removeWorkspaceEntries(&self, id: &str, _root: Option<&str>) {
        let pinned_next = {
            let state = self.lock_state();
            let next: Vec<String> = state
                .pinnedWorkspaceIds
                .iter()
                .filter(|existing| existing.as_str() != id)
                .cloned()
                .collect();
            (!shallow_equal_array(&state.pinnedWorkspaceIds, &next)).then_some(next)
        };
        if let Some(next) = pinned_next {
            self.lock_state().pinnedWorkspaceIds = next.clone();
            self.lock_prefs().save_pinned_workspaces(&next);
        }
        {
            let mut state = self.lock_state();
            state.workspaces.retain(|workspace| workspace.id != id);
            state.trustInflight.remove(id);
            state.trustByWorkspaceId.remove(id);
        }
        self.setTrustError(id, None);
        self.setTrustLoading(id, false);
    }

    pub fn applyWorkspaceRename(&self, id: &str, name: &str) {
        let mut state = self.lock_state();
        for workspace in state.workspaces.iter_mut() {
            if workspace.id == id {
                workspace.name = name.to_string();
            }
        }
    }

    // -- session group pagination ------------------------------------------

    pub fn commitSessionGroupPagination(&self, mapped: SessionGroupsMapping, prior: Option<SessionGroupsMapping>) {
        let Some(prior) = prior else {
            let mut state = self.lock_state();
            state.sessionsHasMoreByWorkspace = mapped.hasMore;
            state.sessionsCursorByWorkspace = mapped.cursors;
            state.sessionsInitialCountByWorkspace = mapped.counts;
            return;
        };
        let mut state = self.lock_state();
        let mut has_more = state.sessionsHasMoreByWorkspace.clone();
        let mut cursors = state.sessionsCursorByWorkspace.clone();
        let mut counts = state.sessionsInitialCountByWorkspace.clone();
        let workspace_ids: Vec<String> = state.workspaces.iter().map(|workspace| workspace.id.clone()).collect();
        for workspace_id in workspace_ids {
            if state.sessionsCursorByWorkspace.get(&workspace_id).cloned().flatten()
                != prior.cursors.get(&workspace_id).cloned().flatten()
            {
                continue;
            }
            has_more.insert(
                workspace_id.clone(),
                mapped.hasMore.get(&workspace_id).copied().unwrap_or(false),
            );
            cursors.insert(
                workspace_id.clone(),
                mapped.cursors.get(&workspace_id).cloned().flatten(),
            );
            counts.insert(
                workspace_id.clone(),
                mapped
                    .counts
                    .get(&workspace_id)
                    .copied()
                    .unwrap_or(SESSIONS_INITIAL_PAGE_SIZE as f64),
            );
        }
        state.sessionsHasMoreByWorkspace = has_more;
        state.sessionsCursorByWorkspace = cursors;
        state.sessionsInitialCountByWorkspace = counts;
    }

    pub fn resetSessionGroupPagination(&self) {
        let mut state = self.lock_state();
        state.sessionsHasMoreByWorkspace = BTreeMap::new();
        state.sessionsCursorByWorkspace = BTreeMap::new();
        state.sessionsInitialCountByWorkspace = BTreeMap::new();
    }

    pub fn clearSessionsHasMore(&self) {
        let mut state = self.lock_state();
        let cleared: BTreeMap<String, bool> = state
            .workspaces
            .iter()
            .map(|workspace| (workspace.id.clone(), false))
            .collect();
        state.sessionsHasMoreByWorkspace = cleared;
    }

    pub fn setSessionHasMore(&self, workspace_id: &str, has_more: bool) {
        self.lock_state()
            .sessionsHasMoreByWorkspace
            .insert(workspace_id.to_string(), has_more);
    }

    pub fn setSessionLoadingMore(&self, workspace_id: &str, loading: bool) {
        self.lock_state()
            .sessionsLoadingMoreByWorkspace
            .insert(workspace_id.to_string(), loading);
    }

    pub fn setSessionCursor(&self, workspace_id: &str, cursor: Option<String>) {
        self.lock_state()
            .sessionsCursorByWorkspace
            .insert(workspace_id.to_string(), cursor);
    }

    // -- opening -------------------------------------------------------------

    pub fn openWorkspace(&self, id: &str) {
        self.selectWorkspace(id);
        let sessions = self.seams.sessions.sessions();
        let most_recent = sessions
            .iter()
            .find(|session| self.workspaceIdForSession(session) == id)
            .cloned();
        match most_recent {
            None => call_open_draft(None),
            Some(session) => call_select_session(&session.id, true),
        }
    }

    pub fn applyWorkspaceEvent(&self, event: &WorkspaceLifecycleEvent) {
        match event {
            WorkspaceLifecycleEvent::WorkspaceCreated { workspace }
            | WorkspaceLifecycleEvent::WorkspaceUpdated { workspace } => {
                self.upsertWorkspacePreserveOrder(workspace);
            }
            WorkspaceLifecycleEvent::WorkspaceDeleted { workspaceId, root } => {
                let resolved_root = {
                    self.lock_state()
                        .workspaces
                        .iter()
                        .find(|workspace| &workspace.id == workspaceId)
                        .map(|workspace| workspace.root.clone())
                        .unwrap_or_else(|| root.clone())
                };
                self.hideWorkspace(workspaceId);
                self.settleRemoval(workspaceId);
                self.removeWorkspaceEntries(workspaceId, None);
                let removing_active = {
                    let state = self.lock_state();
                    state.storedActiveWorkspaceId.as_deref() == Some(workspaceId.as_str())
                        || state.storedActiveWorkspaceId.as_deref() == Some(resolved_root.as_str())
                };
                if removing_active {
                    self.migrateActiveWorkspaceAfterRemoval(None);
                    call_leave_to_draft();
                }
            }
        }
    }

    pub fn openWorkspaceDraft(&self, workspace_id: &str, entry: Option<&str>) -> bool {
        let host_id = self
            .mergedWorkspaces()
            .into_iter()
            .find(|workspace| workspace.id == workspace_id)
            .and_then(|workspace| app_workspace_host_id(&workspace).map(str::to_string));
        if self.seams.hosts.blocked(host_id.as_deref()) {
            return false;
        }
        self.selectWorkspace(workspace_id);
        call_open_draft(entry);
        true
    }

    pub fn openNewSessionDraft(&self) -> bool {
        // TS `if (wsId ...)`: an empty id is falsy, and empty means absent here.
        let ws_id = self.activeWorkspaceId().filter(|id| !id.is_empty());
        if let Some(ws_id) = ws_id.as_ref() {
            if self.openWorkspaceDraft(ws_id, Some("newChat")) {
                return true;
            }
        }
        let fallback = self
            .workspacesView()
            .into_iter()
            .find(|workspace| !self.seams.hosts.blocked(workspace.host_id()))
            .map(|workspace| workspace.id);
        if let Some(id) = fallback {
            return self.openWorkspaceDraft(&id, Some("newChat"));
        }
        if ws_id.is_some() {
            return false;
        }
        call_open_draft(None);
        true
    }

    pub fn defaultCreateHostId(&self) -> Option<String> {
        let current_host_id = self
            .visibleWorkspace()
            .and_then(|workspace| workspace.host_id().map(str::to_string));
        let usable: Vec<Value> = self
            .seams
            .hosts
            .hosts()
            .into_iter()
            .filter(|host| !self.seams.hosts.blocked(app_host_id(host).as_deref()))
            .collect();
        if let Some(current) = &current_host_id {
            if usable
                .iter()
                .any(|host| app_host_id(host).as_deref() == Some(current.as_str()))
            {
                return Some(current.clone());
            }
        }
        if self.workspacesView().is_empty() && usable.len() == 1 && app_host_status(&usable[0]) == Some("ready") {
            return app_host_id(&usable[0]);
        }
        None
    }

    pub fn removeWorkspaceMessage(
        &self,
        id: &str,
        tr: &dyn Fn(&str, Option<&Value>) -> String,
    ) -> String {
        let workspace = self
            .mergedWorkspaces()
            .into_iter()
            .find(|workspace| workspace.id == id);
        let name = self
            .workspaceById()
            .get(id)
            .map(|workspace| workspace.name.clone())
            .unwrap_or_else(|| id.to_string());
        let host_id = workspace
            .as_ref()
            .and_then(|workspace| app_workspace_host_id(workspace).map(str::to_string));
        if let Some(host_id) = host_id {
            let device = self
                .seams
                .hosts
                .host_label(&host_id, &|key: &str| tr(key, None));
            let key = if self.seams.hosts.unavailable(Some(&host_id)) {
                "workspace.removeWorkspaceConfirmHostOffline"
            } else {
                "workspace.removeWorkspaceConfirmHost"
            };
            return tr(key, Some(&json!({ "name": name, "device": device })));
        }
        let key = if workspace.as_ref().map(|workspace| workspace.kind.as_str()) == Some("managed") {
            "workspace.removeWorkspaceConfirmProject"
        } else {
            "workspace.removeWorkspaceConfirmDir"
        };
        tr(key, Some(&json!({ "name": name })))
    }

    pub fn openMostRecentWorkspaceByRoot(&self, root: &str, new_chat: bool) -> Option<AppWorkspace> {
        let root_key = workspaceRootKey(root);
        let candidates: Vec<AppWorkspace> = self
            .mergedWorkspaces()
            .into_iter()
            .filter(|workspace| {
                app_workspace_host_id(workspace).is_none()
                    && workspaceRootKey(&workspace.root) == root_key
            })
            .collect();
        let recency = self.workspaceRecencyKeys();
        let existing = sortWorkspacesByRecent(&candidates, |workspace: &AppWorkspace| workspace.id.as_str(), &recency)
            .into_iter()
            .next()?;
        if new_chat {
            self.openWorkspaceDraft(&existing.id, Some("newChat"));
        } else {
            self.openWorkspace(&existing.id);
        }
        Some(existing)
    }

    // -- add-workspace bookkeeping -----------------------------------------

    pub fn takeAddWorkspaceCancelled(&self) -> bool {
        let mut state = self.lock_state();
        let cancelled = state.addWorkspaceCancelled;
        state.addWorkspaceCancelled = false;
        cancelled
    }

    pub fn setAddWorkspaceCancelled(&self, cancelled: bool) {
        self.lock_state().addWorkspaceCancelled = cancelled;
    }

    pub fn createAttemptKey(&self, fingerprint: &str) -> String {
        let mut state = self.lock_state();
        let reuse = state
            .createAttempt
            .as_ref()
            .map(|attempt| attempt.fingerprint.as_str() == fingerprint)
            .unwrap_or(false);
        if !reuse {
            state.createAttempt = Some(CreateAttempt {
                fingerprint: fingerprint.to_string(),
                idempotencyKey: uuid_v4_string(),
            });
        }
        state
            .createAttempt
            .as_ref()
            .map(|attempt| attempt.idempotencyKey.clone())
            .unwrap_or_default()
    }

    pub fn resetCreateWorkspaceAttempt(&self) {
        self.lock_state().createAttempt = None;
    }

    pub fn overrideWorkspaceName(&self, id: &str, name: &str) {
        let mut overrides = self.lock_prefs().load_workspace_name_overrides_by_id();
        overrides.insert(id.to_string(), name.to_string());
        self.lock_prefs().save_workspace_name_overrides_by_id(&overrides);
        self.applyWorkspaceRename(id, name);
    }

    pub fn deleteWorkspace(&self, id: &str) {
        let (root, kind, removing_active, active_session_in_removed) = {
            let workspace = {
                self.lock_state()
                    .workspaces
                    .iter()
                    .find(|workspace| workspace.id == id)
                    .cloned()
            }
            .or_else(|| {
                self.mergedWorkspaces()
                    .into_iter()
                    .find(|workspace| workspace.id == id)
            });
            let root = workspace
                .as_ref()
                .map(|workspace| workspace.root.clone())
                .unwrap_or_else(|| id.to_string());
            let kind = if workspace.as_ref().map(|workspace| workspace.kind.as_str()) == Some("managed") {
                "wm"
            } else {
                "wd"
            };
            let active_sid = self.seams.sessions.active_session_id();
            let active_session = active_sid.filter(|id| !id.is_empty()).and_then(|session_id| {
                self.seams
                    .sessions
                    .sessions()
                    .into_iter()
                    .find(|session| session.id == session_id)
            });
            let stored = self.storedActiveWorkspaceId();
            let removing_active =
                stored.as_deref() == Some(id) || stored.as_deref() == Some(root.as_str());
            let active_session_in_removed = active_session
                .as_ref()
                .map(|session| self.sessionBelongsToWorkspace(session, id))
                .unwrap_or(false);
            (root, kind.to_string(), removing_active, active_session_in_removed)
        };
        self.hideWorkspace(id);
        self.lock_state()
            .removalSettledAt
            .insert(id.to_string(), f64::INFINITY);
        let mut removed = false;
        match self.seams.api.delete_workspace(id) {
            Ok(()) => {
                removed = true;
                self.settleRemoval(id);
            }
            Err(error) => {
                (self.seams.warn)(
                    "[kimi-code] deleteWorkspace registry cleanup failed for",
                    &[Value::String(id.to_string()), Value::String(error)],
                );
            }
        }
        self.removeWorkspaceEntries(id, None);
        if removed {
            let workspace_count = self.workspacesView().len();
            track(
                "workspace_removed",
                Some(&json!({ "workspace_count": workspace_count, "kind": kind })),
            );
        }
        if removing_active || active_session_in_removed {
            self.migrateActiveWorkspaceAfterRemoval(None);
            call_leave_to_draft();
        }
    }
}

fn app_host_id(host: &Value) -> Option<String> {
    host.get("id").and_then(Value::as_str).map(str::to_string)
}

fn app_host_status(host: &Value) -> Option<&str> {
    host.get("status").and_then(Value::as_str)
}

fn apply_workspace_name_overrides(overrides: &BTreeMap<String, String>, workspaces: Vec<AppWorkspace>) -> Vec<AppWorkspace> {
    if overrides.is_empty() {
        return workspaces;
    }
    workspaces
        .into_iter()
        .map(|mut workspace| {
            if let Some(name) = overrides.get(&workspace.id) {
                workspace.name = name.clone();
            }
            workspace
        })
        .collect()
}

fn trust_error_signature(error: &WorkspaceTrustError) -> String {
    WorkspacesStore::trustErrorSignature(error)
}

fn js_number_to_string(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        value.to_string()
    }
}

// ---------------------------------------------------------------------------
// Global store.
// ---------------------------------------------------------------------------

fn global_workspaces_store() -> &'static Mutex<Option<WorkspacesStore>> {
    static STORE: OnceLock<Mutex<Option<WorkspacesStore>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(None))
}

pub fn useWorkspacesStore() -> WorkspacesStore {
    let mut guard = global_workspaces_store()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if guard.is_none() {
        #[cfg(test)]
        let storage = Box::new(ProcessWorkspacesStorage::default());
        #[cfg(not(test))]
        let storage = Box::new(crate::packages::app_core::src::lib::safe_storage::DesktopStringStorage::shared());
        let prefs = WorkspacePreferences::new(storage);
        *guard = Some(WorkspacesStore::with_default_seams(prefs));
    }
    guard.as_ref().unwrap().clone()
}

pub fn workspacesStore() -> WorkspacesStore {
    useWorkspacesStore()
}

pub fn reset_workspaces_store_for_tests() {
    *global_workspaces_store()
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = None;
}

pub fn observe_recency(store: &WorkspacesStore) -> bool {
    crate::packages::app_client::src::composables::useWorkspaceRecency::observe_workspace_recency(store)
}

pub fn workspace_views_snapshot(
    store: &WorkspacesStore,
) -> crate::packages::app_client::src::composables::useWorkspaceViews::WorkspaceViewsSnapshot {
    crate::packages::app_client::src::composables::useWorkspaceViews::use_workspace_views(store)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::contracts::{
        product_tracker_test_lock, set_product_tracker, NoopProductTracker, ProductTracker,
    };

    fn test_lock() -> MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(|error| error.into_inner())
    }

    #[derive(Default)]
    struct MemoryStorageInner {
        data: HashMap<String, String>,
    }

    #[derive(Clone, Default)]
    struct MemoryStorage(Arc<Mutex<MemoryStorageInner>>);

    impl MemoryStorage {
        fn insert(&self, key: &str, value: &str) {
            self.0
                .lock()
                .unwrap()
                .data
                .insert(key.to_string(), value.to_string());
        }
        fn get(&self, key: &str) -> Option<String> {
            self.0.lock().unwrap().data.get(key).cloned()
        }
    }

    impl StringStorage for MemoryStorage {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.0.lock().unwrap().data.get(key).cloned())
        }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            self.0
                .lock()
                .unwrap()
                .data
                .insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            self.0.lock().unwrap().data.remove(key);
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeHostsInner {
        unavailable: HashSet<String>,
        blocked: HashSet<String>,
        hosts: Vec<Value>,
    }

    #[derive(Clone, Default)]
    struct FakeHosts(Arc<Mutex<FakeHostsInner>>);

    impl FakeHosts {
        fn set_unavailable(&self, ids: &[&str]) {
            let mut inner = self.0.lock().unwrap();
            inner.unavailable = ids.iter().map(|id| id.to_string()).collect();
        }
        fn set_blocked(&self, ids: &[&str]) {
            let mut inner = self.0.lock().unwrap();
            inner.blocked = ids.iter().map(|id| id.to_string()).collect();
        }
        fn set_hosts(&self, hosts: Vec<Value>) {
            self.0.lock().unwrap().hosts = hosts;
        }
    }

    impl WorkspacesHosts for FakeHosts {
        fn unavailable(&self, host_id: Option<&str>) -> bool {
            host_id
                .map(|id| self.0.lock().unwrap().unavailable.contains(id))
                .unwrap_or(false)
        }
        fn blocked(&self, host_id: Option<&str>) -> bool {
            host_id
                .map(|id| self.0.lock().unwrap().blocked.contains(id))
                .unwrap_or(false)
        }
        fn hosts(&self) -> Vec<Value> {
            self.0.lock().unwrap().hosts.clone()
        }
        fn host_label(&self, host_id: &str, tr: &dyn Fn(&str) -> String) -> String {
            if host_id == "missing" {
                tr("workspace.deletedHost")
            } else {
                format!("Host {host_id}")
            }
        }
    }

    #[derive(Default)]
    struct FakeSessionsInner {
        sessions: Vec<AppSession>,
        active: Option<String>,
    }

    #[derive(Clone, Default)]
    struct FakeSessions(Arc<Mutex<FakeSessionsInner>>);

    impl FakeSessions {
        fn set_sessions(&self, sessions: Vec<AppSession>) {
            self.0.lock().unwrap().sessions = sessions;
        }
        fn set_active(&self, id: Option<String>) {
            self.0.lock().unwrap().active = id;
        }
    }

    impl WorkspacesSessions for FakeSessions {
        fn sessions(&self) -> Vec<AppSession> {
            self.0.lock().unwrap().sessions.clone()
        }
        fn active_session_id(&self) -> Option<String> {
            self.0.lock().unwrap().active.clone()
        }
    }

    #[derive(Default)]
    struct FakeApiInner {
        result: Option<Result<(), String>>,
        deleted: Vec<String>,
    }

    #[derive(Clone, Default)]
    struct FakeApi(Arc<Mutex<FakeApiInner>>);

    impl FakeApi {
        fn fail(&self, message: &str) {
            self.0.lock().unwrap().result = Some(Err(message.to_string()));
        }
        fn succeed(&self) {
            self.0.lock().unwrap().result = Some(Ok(()));
        }
        fn deleted(&self) -> Vec<String> {
            self.0.lock().unwrap().deleted.clone()
        }
    }

    impl WorkspacesApi for FakeApi {
        fn delete_workspace(&self, id: &str) -> Result<(), String> {
            let mut inner = self.0.lock().unwrap();
            inner.deleted.push(id.to_string());
            inner.result.clone().unwrap_or(Ok(()))
        }
    }

    struct Harness {
        store: WorkspacesStore,
        storage: MemoryStorage,
        hosts: FakeHosts,
        sessions: FakeSessions,
        api: FakeApi,
        warnings: Arc<Mutex<Vec<String>>>,
    }

    impl Harness {
        fn new() -> Self {
            Self::with_visibility(None)
        }

        fn with_visibility(visibility_kind: Option<&str>) -> Self {
            let storage = MemoryStorage::default();
            let hosts = FakeHosts::default();
            let sessions = FakeSessions::default();
            let api = FakeApi::default();
            let warnings: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
            let captured = warnings.clone();
            let warn: Arc<dyn Fn(&str, &[Value]) + Send + Sync> =
                Arc::new(move |message: &str, rest: &[Value]| {
                    let detail: Vec<String> = rest.iter().map(|value| value.to_string()).collect();
                    captured
                        .lock()
                        .unwrap()
                        .push(format!("{message} {}", detail.join(" ")));
                });
            let seams = WorkspacesSeams {
                hosts: Arc::new(hosts.clone()),
                sessions: Arc::new(sessions.clone()),
                api: Arc::new(api.clone()),
                visibilityKind: visibility_kind.map(str::to_string),
                warn,
            };
            let prefs = WorkspacePreferences::new(Box::new(storage.clone()));
            let store = WorkspacesStore::new(prefs, seams);
            Self {
                store,
                storage,
                hosts,
                sessions,
                api,
                warnings,
            }
        }
    }

    fn workspace(id: &str, root: &str, name: &str) -> AppWorkspace {
        AppWorkspace {
            id: id.to_string(),
            root: root.to_string(),
            name: name.to_string(),
            kind: "managed".to_string(),
            ..Default::default()
        }
    }

    fn implicit_workspace(id: &str, root: &str) -> AppWorkspace {
        AppWorkspace {
            id: id.to_string(),
            root: root.to_string(),
            name: root.to_string(),
            kind: "implicit".to_string(),
            ..Default::default()
        }
    }

    fn session(id: &str, cwd: &str) -> AppSession {
        AppSession {
            id: id.to_string(),
            cwd: cwd.to_string(),
            ..Default::default()
        }
    }

    fn session_in(id: &str, workspace_id: &str, cwd: &str) -> AppSession {
        AppSession {
            id: id.to_string(),
            workspaceId: workspace_id.to_string(),
            cwd: cwd.to_string(),
            ..Default::default()
        }
    }

    fn ids(views: &[WorkspaceView]) -> Vec<&str> {
        views.iter().map(|view| view.id.as_str()).collect()
    }

    #[core::prelude::v1::test]
    fn shortens_home_and_decodes_preferences() {
        assert_eq!(shortenHome("/Users/me/repo", None), "~/repo");
        assert_eq!(shortenHome("/home/me", None), "~");
        assert_eq!(shortenHome("/home/me/", None), "~/");
        assert_eq!(shortenHome("/tmp/x", None), "/tmp/x");
        assert_eq!(shortenHome("/home/me/repo", Some("/home/me/")), "~/repo");
        assert_eq!(shortenHome("/home/me", Some("/home/me")), "~");
        assert_eq!(shortenHome("/home/me/x", Some("/home/other")), "/home/me/x");
        assert_eq!(shortenHome("C:/Users/me/repo", Some("C:\\Users\\me")), "~\\repo");

        assert_eq!(
            decode_string_list(&json!(["a", 1, "b"])),
            Some(vec!["a".to_string(), "b".to_string()])
        );
        assert_eq!(decode_string_list(&json!("x")), None);
        assert_eq!(decode_workspace_sort(&json!("recent")), Some(WorkspaceSortMode::Recent));
        assert_eq!(decode_workspace_sort(&json!("manual")), Some(WorkspaceSortMode::Manual));
        assert_eq!(decode_workspace_sort(&json!("other")), None);
        let floor = decode_recency_floor(&json!({ "a": 1, "b": "x", "c": 2.5 })).unwrap();
        assert_eq!(floor.get("a"), Some(&1.0));
        assert_eq!(floor.get("c"), Some(&2.5));
        assert!(!floor.contains_key("b"));
        assert_eq!(decode_recency_floor(&json!([3])), Some(HashMap::from([("0".to_string(), 3.0)])));
        assert_eq!(decode_recency_floor(&json!(0)), None);
        assert_eq!(decode_recency_floor(&json!(null)), None);
    }

    #[core::prelude::v1::test]
    fn preferences_round_trip_and_server_mode() {
        let storage = MemoryStorage::default();
        let handle = storage.clone();
        let mut prefs = WorkspacePreferences::new(Box::new(storage));
        prefs.save_workspace_order(&["w1".to_string(), "w2".to_string()]);
        assert_eq!(
            handle.get(STORAGE_KEY_WORKSPACE_ORDER).as_deref(),
            Some("[\"w1\",\"w2\"]")
        );
        assert_eq!(prefs.load_workspace_order(), vec!["w1".to_string(), "w2".to_string()]);
        prefs.save_workspace_sort(WorkspaceSortMode::Recent);
        assert_eq!(handle.get(STORAGE_KEY_WORKSPACE_SORT).as_deref(), Some("recent"));
        assert_eq!(prefs.load_workspace_sort(), WorkspaceSortMode::Recent);
        prefs.save_pinned_workspaces(&["w9".to_string()]);
        assert_eq!(prefs.load_pinned_workspaces(), vec!["w9".to_string()]);
        prefs.save_hidden_workspace_ids(&["w3".to_string()]);
        assert_eq!(prefs.load_hidden_workspace_ids(), vec!["w3".to_string()]);
        prefs.save_active_workspace("w4");
        assert_eq!(prefs.load_active_workspace().as_deref(), Some("w4"));
        prefs.remove_active_workspace();
        assert_eq!(prefs.load_active_workspace(), None);
        // Invalid JSON decodes to the TS defaults.
        handle.insert(STORAGE_KEY_WORKSPACE_ORDER, "not json");
        assert!(prefs.load_workspace_order().is_empty());
        assert_eq!(prefs.load_workspace_sort(), WorkspaceSortMode::Recent);

        // Server mode: values come from UiPrefSync and writes go there first.
        let ui = Arc::new(Mutex::new(UiPrefSync {
            server_key: "test-server".to_string(),
            client_id: "test-client".to_string(),
            server_mode: true,
            revision: Some(0),
            values: Map::new(),
            queued: Vec::new(),
            unconfirmed: Vec::new(),
            inflight: HashMap::new(),
            skipped: HashMap::new(),
            imported: true,
            persist: false,
        }));
        ui.lock()
            .unwrap()
            .values
            .insert(UI_PREF_KEY_WORKSPACE_SORT.to_string(), json!("recent"));
        let storage = MemoryStorage::default();
        let handle = storage.clone();
        let mut prefs = WorkspacePreferences::with_ui_preferences(Box::new(storage), ui.clone());
        assert_eq!(prefs.load_workspace_sort(), WorkspaceSortMode::Recent);
        prefs.save_workspace_sort(WorkspaceSortMode::Manual);
        let manual = ui
            .lock()
            .unwrap()
            .value(UI_PREF_KEY_WORKSPACE_SORT)
            .cloned();
        assert_eq!(manual, Some(json!("manual")));
        assert_eq!(handle.get(STORAGE_KEY_WORKSPACE_SORT), None);
    }

    #[core::prelude::v1::test]
    fn migrates_legacy_workspace_overrides() {
        let storage = MemoryStorage::default();
        let handle = storage.clone();
        handle.insert(STORAGE_KEY_HIDDEN_WORKSPACES, "[\"/repo/a\", \"/unknown\"]");
        handle.insert(
            STORAGE_KEY_WORKSPACE_NAME_OVERRIDES,
            "{\"/repo/a\":\"Mine\",\"/unknown\":\"Other\"}",
        );
        let mut prefs = WorkspacePreferences::new(Box::new(storage));
        let migrated = prefs
            .migrate_workspace_local_overrides(&[("w1".to_string(), "/repo/a/".to_string())])
            .unwrap();
        assert_eq!(migrated.hiddenWorkspaceIds, vec!["w1".to_string()]);
        assert_eq!(migrated.nameOverrides.get("w1").map(String::as_str), Some("Mine"));
        assert_eq!(handle.get(STORAGE_KEY_HIDDEN_WORKSPACES), None);
        assert_eq!(handle.get(STORAGE_KEY_WORKSPACE_NAME_OVERRIDES), None);
        assert_eq!(prefs.load_hidden_workspace_ids(), vec!["w1".to_string()]);
        assert!(prefs.migrate_workspace_local_overrides(&[]).is_none());

        // A non-object legacy override is dropped but its key is still removed.
        let storage = MemoryStorage::default();
        let handle = storage.clone();
        handle.insert(STORAGE_KEY_HIDDEN_WORKSPACES, "[]");
        handle.insert(STORAGE_KEY_WORKSPACE_NAME_OVERRIDES, "[1,2]");
        let mut prefs = WorkspacePreferences::new(Box::new(storage));
        let migrated = prefs
            .migrate_workspace_local_overrides(&[("w1".to_string(), "/repo/a".to_string())])
            .unwrap();
        assert!(migrated.hiddenWorkspaceIds.is_empty());
        assert!(migrated.nameOverrides.is_empty());
        assert_eq!(handle.get(STORAGE_KEY_WORKSPACE_NAME_OVERRIDES), None);
    }

    #[core::prelude::v1::test]
    fn workspace_ids_and_session_grouping() {
        let harness = Harness::new();
        harness
            .store
            .applyWorkspaceList(vec![workspace("w1", "/repo/a", "A")], 0);
        let by_cwd = session("s1", "/repo/a");
        assert_eq!(harness.store.workspaceIdForSession(&by_cwd), "w1");
        let explicit = session_in("s2", "w9", "/repo/a");
        assert_eq!(harness.store.workspaceIdForSession(&explicit), "w9");
        assert!(harness.store.sessionBelongsToWorkspace(&explicit, "w9"));
        assert!(!harness.store.sessionBelongsToWorkspace(&explicit, "w1"));
        assert!(harness.store.sessionBelongsToWorkspace(&by_cwd, "w1"));
        assert!(!harness.store.sessionBelongsToWorkspace(&by_cwd, "w2"));

        harness.sessions.set_sessions(vec![session("s3", "/elsewhere")]);
        let merged = harness.store.mergedWorkspaces();
        let derived = merged
            .iter()
            .find(|workspace| workspace.id == "/elsewhere")
            .unwrap();
        assert_eq!(derived.kind, "implicit");
        assert_eq!(derived.sessionCount, 1.0);
        assert_eq!(derived.name, "elsewhere");
    }

    #[core::prelude::v1::test]
    fn client_visibility_filters_sessions_and_workspaces() {
        let harness = Harness::with_visibility(Some("desktop"));
        harness.sessions.set_sessions(vec![
            AppSession {
                id: "s1".to_string(),
                cwd: "/repo/a".to_string(),
                visibility: vec!["cli".to_string()],
                ..Default::default()
            },
            session("s2", "/repo/a"),
        ]);
        let merged = harness.store.mergedWorkspaces();
        let workspace = merged.iter().find(|workspace| workspace.id == "/repo/a").unwrap();
        assert_eq!(workspace.sessionCount, 1.0);

        harness.store.applyWorkspaceList(
            vec![AppWorkspace {
                id: "w-cli".to_string(),
                root: "/repo/b".to_string(),
                visibility: vec!["cli".to_string()],
                ..Default::default()
            }],
            0,
        );
        assert!(harness
            .store
            .workspacesView()
            .iter()
            .all(|workspace| workspace.id != "w-cli"));
    }

    #[core::prelude::v1::test]
    fn merges_sorts_and_hides_workspace_views() {
        let harness = Harness::new();
        harness.store.setFsHome(Some("/Users/me".to_string()), Vec::new());
        harness.store.applyWorkspaceList(
            vec![
                AppWorkspace {
                    lastOpenedAt: "2026-01-02T00:00:00Z".to_string(),
                    ..workspace("w1", "/Users/me/repo-a", "A")
                },
                AppWorkspace {
                    lastOpenedAt: "2026-01-01T00:00:00Z".to_string(),
                    ..workspace("w2", "/Users/me/repo-b", "B")
                },
            ],
            0,
        );
        assert_eq!(ids(&harness.store.workspacesView()), vec!["w1", "w2"]);
        assert_eq!(harness.store.workspacesView()[0].shortPath, "~/repo-a");
        harness.store.setWorkspaceSortMode(WorkspaceSortMode::Recent);
        assert_eq!(ids(&harness.store.workspacesView()), vec!["w1", "w2"]);
        harness.store.hideWorkspace("w2");
        assert_eq!(ids(&harness.store.workspacesView()), vec!["w1"]);
        assert!(harness.store.isLocalWorkspace());

        // A remote workspace shows its native path and is not local.
        harness.store.applyWorkspaceList(
            vec![AppWorkspace {
                hostId: "h1".to_string(),
                ..workspace("w3", "C:/remote/repo", "Remote")
            }],
            0,
        );
        harness.store.selectWorkspace("w3");
        let view = harness.store.visibleWorkspace().unwrap();
        assert_eq!(view.id, "w3");
        assert_eq!(view.shortPath, "C:\\remote\\repo");
        assert!(!harness.store.isLocalWorkspace());

        // No visible workspace is local (the optional-chaining edge).
        harness.store.clearWorkspaces();
        assert!(harness.store.visibleWorkspace().is_none());
        assert!(harness.store.isLocalWorkspace());
    }

    #[core::prelude::v1::test]
    fn trust_errors_dedupe_and_requests_settle() {
        let harness = Harness::new();
        let error = WorkspaceTrustError {
            operation: "read".to_string(),
            message: "denied".to_string(),
            code: Some(40903),
            cause: Some(json!({ "name": "Error", "message": "denied" })),
            ..Default::default()
        };
        harness.store.setTrustError("w1", Some(error.clone()));
        assert!(!harness.store.hasTrustErrorNotified("w1", &error));
        harness.store.markTrustErrorNotified("w1", &error);
        assert!(harness.store.hasTrustErrorNotified("w1", &error));
        let mut other_cause = error.clone();
        other_cause.cause = Some(json!({ "name": "Error", "message": "other" }));
        assert!(!harness.store.hasTrustErrorNotified("w1", &other_cause));
        let mut other_status = error.clone();
        other_status.status = Some(502.0);
        assert!(!harness.store.hasTrustErrorNotified("w1", &other_status));
        harness.store.setTrustError("w1", None);
        assert!(harness.store.trustErrorByWorkspaceId().get("w1").is_none());
        assert!(!harness.store.hasTrustErrorNotified("w1", &error));

        let request = harness.store.newTrustRequest(None);
        harness.store.beginTrustRequest("w1", &request);
        assert_eq!(harness.store.trustLoading("w1"), true);
        assert_eq!(harness.store.trustRequest("w1"), Some(request.clone()));
        let stale = harness.store.newTrustRequest(None);
        harness.store.settleTrustRequest("w1", &stale);
        assert!(harness.store.trustRequest("w1").is_some());
        harness.store.settleTrustRequest("w1", &request);
        assert!(harness.store.trustRequest("w1").is_none());
        assert_eq!(harness.store.trustLoadingByWorkspaceId().get("w1"), Some(&false));

        harness.store.setTrustError("w2", Some(error.clone()));
        harness.store.recordWorkspaceTrust("w2", true);
        assert_eq!(harness.store.trustOf("w2"), Some(true));
        assert!(harness.store.trustErrorByWorkspaceId().get("w2").is_none());
        harness.store.dropTrustRequest("w2");
        assert_eq!(harness.store.trustLoading("w2"), false);
    }

    #[core::prelude::v1::test]
    fn claims_unseen_workspace_ids() {
        let harness = Harness::new();
        harness.store.applyWorkspaceList(vec![workspace("w1", "/a", "A")], 0);
        let sessions = vec![
            session_in("s1", "w2", "/x"),
            session_in("s2", "w2", "/x"),
            session_in("s3", "w1", "/a"),
            session("s4", "/x"),
        ];
        assert_eq!(
            harness.store.claimUnseenWorkspaceIds(&sessions),
            vec!["w2".to_string(), "w2".to_string()]
        );
        assert!(harness.store.claimUnseenWorkspaceIds(&sessions).is_empty());
        harness.store.releaseUnseenWorkspaceIds(&["w2".to_string()]);
        assert_eq!(
            harness.store.claimUnseenWorkspaceIds(&sessions),
            vec!["w2".to_string(), "w2".to_string()]
        );
        // The loader host passes ids directly.
        assert_eq!(
            harness.store.claimUnseenWorkspaceIdsFromIds(&["w3".to_string()]),
            vec!["w3".to_string()]
        );
    }

    #[core::prelude::v1::test]
    fn removal_clock_controls_relisting() {
        let harness = Harness::new();
        harness.store.applyWorkspaceList(vec![workspace("w1", "/a", "A")], 0);
        harness.store.hideWorkspace("w1");
        assert_eq!(harness.store.hiddenWorkspaceIds(), vec!["w1".to_string()]);
        let checkpoint = harness.store.removalCheckpoint();
        harness.store.settleRemoval("w1");
        assert_eq!(harness.store.removalCheckpoint(), checkpoint + 1);
        // A listing requested before the removal settled keeps it hidden.
        harness
            .store
            .mergeListedWorkspaces(vec![implicit_workspace("w1", "/a")], checkpoint);
        assert_eq!(harness.store.hiddenWorkspaceIds(), vec!["w1".to_string()]);
        // A later listing sees the settled removal and relists it.
        let checkpoint = harness.store.removalCheckpoint();
        harness
            .store
            .mergeListedWorkspaces(vec![implicit_workspace("w1", "/a")], checkpoint);
        assert!(harness.store.hiddenWorkspaceIds().is_empty());
    }

    #[core::prelude::v1::test]
    fn commits_session_group_pagination() {
        let harness = Harness::new();
        harness.store.applyWorkspaceList(
            vec![
                workspace("w1", "/a", "A"),
                workspace("w2", "/b", "B"),
                workspace("w3", "/c", "C"),
            ],
            0,
        );
        let mut prior = SessionGroupsMapping::default();
        prior.hasMore.insert("w1".to_string(), true);
        prior.cursors.insert("w1".to_string(), Some("c1".to_string()));
        prior.counts.insert("w1".to_string(), 5.0);
        prior.cursors.insert("w2".to_string(), Some("c2".to_string()));
        harness.store.commitSessionGroupPagination(prior.clone(), None);
        assert_eq!(
            harness
                .store
                .sessionsCursorByWorkspace()
                .get("w1")
                .cloned()
                .flatten()
                .as_deref(),
            Some("c1")
        );

        // A newer load changed w1's cursor: the prior-keyed commit skips it.
        harness.store.setSessionCursor("w1", Some("newer".to_string()));
        let mut mapped = SessionGroupsMapping::default();
        mapped.hasMore.insert("w1".to_string(), false);
        mapped.cursors.insert("w1".to_string(), Some("changed".to_string()));
        mapped.counts.insert("w1".to_string(), 9.0);
        mapped.hasMore.insert("w2".to_string(), true);
        mapped.cursors.insert("w2".to_string(), Some("c3".to_string()));
        harness.store.commitSessionGroupPagination(mapped, Some(prior));
        let state = harness.store.sessionsCursorByWorkspace();
        assert_eq!(state.get("w1").cloned().flatten().as_deref(), Some("newer"));
        assert_eq!(state.get("w2").cloned().flatten().as_deref(), Some("c3"));
        assert_eq!(state.get("w3").cloned().flatten(), None);
        assert_eq!(harness.store.sessionsHasMoreByWorkspace().get("w1"), Some(&true));
        assert_eq!(harness.store.sessionsHasMoreByWorkspace().get("w2"), Some(&true));
        assert_eq!(harness.store.sessionsHasMoreByWorkspace().get("w3"), Some(&false));
        assert_eq!(harness.store.sessionsInitialCountByWorkspace().get("w3"), Some(&5.0));

        harness.store.resetSessionGroupPagination();
        assert!(harness.store.sessionsCursorByWorkspace().is_empty());
        harness.store.setSessionHasMore("w1", true);
        harness.store.setSessionLoadingMore("w1", true);
        harness.store.setSessionCursor("w1", None);
        harness.store.clearSessionsHasMore();
        assert_eq!(harness.store.sessionsHasMoreByWorkspace().get("w1"), Some(&false));
        assert_eq!(harness.store.sessionsLoadingMoreByWorkspace().get("w1"), Some(&true));
    }

    #[core::prelude::v1::test]
    fn reconciles_order_and_prunes_recency_floor() {
        let harness = Harness::new();
        harness.store.applyWorkspaceList(
            vec![workspace("w1", "/a", "A"), workspace("w2", "/b", "B")],
            0,
        );
        harness
            .storage
            .insert(STORAGE_KEY_WORKSPACE_RECENCY_FLOOR, "{\"w1\":1,\"gone\":2}");
        harness
            .store
            .followUiPreferences(&[UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR.to_string()]);
        assert_eq!(harness.store.workspaceRecencyFloor().len(), 2);
        harness
            .store
            .reorderWorkspaces(&["gone".to_string(), "w2".to_string()]);
        harness
            .store
            .reconcileOrder(&["w1".to_string(), "w2".to_string()]);
        assert_eq!(
            harness.store.workspaceOrder(),
            vec!["w1".to_string(), "w2".to_string()]
        );
        let floor = harness.store.workspaceRecencyFloor();
        assert_eq!(floor.len(), 1);
        assert_eq!(floor.get("w1"), Some(&1.0));
        // No change -> no rewrite of the stored order.
        harness.store.reorderWorkspaces(&["w1".to_string(), "w2".to_string()]);
        harness
            .store
            .reconcileOrder(&["w1".to_string(), "w2".to_string()]);
        assert_eq!(harness.store.workspaceOrder(), vec!["w1".to_string(), "w2".to_string()]);
    }

    #[core::prelude::v1::test]
    fn raises_recency_floor_from_sessions() {
        let harness = Harness::new();
        harness.store.applyWorkspaceList(vec![workspace("w1", "/a", "A")], 0);
        harness.sessions.set_sessions(vec![AppSession {
            id: "s1".to_string(),
            workspaceId: "w1".to_string(),
            cwd: "/a".to_string(),
            updatedAt: "2026-01-02T00:00:00Z".to_string(),
            ..Default::default()
        }]);
        harness.store.reconcileWorkspaceRecencyFloor();
        let floor = harness.store.workspaceRecencyFloor();
        assert!(floor.get("w1").copied().unwrap() > 0.0);
        let first = floor.get("w1").copied().unwrap();
        // Unchanged sessions do not raise it further.
        harness.store.reconcileWorkspaceRecencyFloor();
        assert_eq!(harness.store.workspaceRecencyFloor().get("w1").copied(), Some(first));
    }

    #[core::prelude::v1::test]
    fn applies_workspace_lifecycle_events() {
        let _guard = test_lock();
        setWorkspacesHooks(None);
        let harness = Harness::new();
        harness.store.selectWorkspace("w1");
        harness.store.applyWorkspaceEvent(&WorkspaceLifecycleEvent::WorkspaceCreated {
            workspace: workspace("w1", "/repo/a", "A"),
        });
        assert_eq!(harness.store.workspaces().len(), 1);
        harness.store.overrideWorkspaceName("w1", "Custom");
        harness.store.applyWorkspaceEvent(&WorkspaceLifecycleEvent::WorkspaceUpdated {
            workspace: workspace("w1", "/repo/a", "Server"),
        });
        assert_eq!(harness.store.workspaces()[0].name, "Custom");
        harness.store.applyWorkspaceEvent(&WorkspaceLifecycleEvent::WorkspaceDeleted {
            workspaceId: "w1".to_string(),
            root: "/repo/a".to_string(),
        });
        assert!(harness.store.workspaces().is_empty());
        assert_eq!(harness.store.hiddenWorkspaceIds(), vec!["w1".to_string()]);
        assert_eq!(harness.store.storedActiveWorkspaceId(), None);
        assert_eq!(harness.store.removalCheckpoint(), 1);
        setWorkspacesHooks(None);
    }

    #[core::prelude::v1::test]
    fn deletes_workspace_tracks_and_leaves_draft() {
        let _guard = test_lock();
        let _tracker_guard = product_tracker_test_lock();
        setWorkspacesHooks(None);
        let harness = Harness::new();
        harness.store.applyWorkspaceList(
            vec![workspace("w1", "/repo/a", "A"), workspace("w2", "/repo/b", "B")],
            0,
        );
        harness
            .sessions
            .set_sessions(vec![session_in("s1", "w1", "/repo/a")]);
        harness.sessions.set_active(Some("s1".to_string()));
        harness.store.selectWorkspace("w1");

        let left = Arc::new(Mutex::new(0usize));
        let left_sink = left.clone();
        let leave: WorkspacesLeaveToDraft = Arc::new(move || {
            *left_sink.lock().unwrap() += 1;
        });
        setWorkspacesHooks(Some(WorkspacesHooks {
            leaveToDraft: Some(leave),
            ..Default::default()
        }));

        let events: Arc<Mutex<Vec<(String, Option<Value>)>>> = Arc::new(Mutex::new(Vec::new()));
        struct CaptureTracker(Arc<Mutex<Vec<(String, Option<Value>)>>>);
        impl ProductTracker for CaptureTracker {
            fn track(&self, event: &str, payload: Option<&Value>) {
                self.0.lock().unwrap().push((event.to_string(), payload.cloned()));
            }
        }
        set_product_tracker(Arc::new(CaptureTracker(events.clone())));

        // A failed registry delete still removes local entries and warns.
        harness.api.fail("boom");
        harness.store.deleteWorkspace("w1");
        assert_eq!(harness.api.deleted(), vec!["w1".to_string()]);
        assert_eq!(harness.warnings.lock().unwrap().len(), 1);
        assert!(harness.warnings.lock().unwrap()[0]
            .contains("deleteWorkspace registry cleanup failed"));
        assert_eq!(*left.lock().unwrap(), 1);
        assert!(events.lock().unwrap().is_empty());
        assert!(harness.store.workspaces().iter().all(|workspace| workspace.id != "w1"));

        // A successful delete tracks the event with the post-removal count.
        harness.api.succeed();
        harness.store.selectWorkspace("w2");
        harness.store.deleteWorkspace("w2");
        assert_eq!(*left.lock().unwrap(), 2);
        let recorded = events.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, "workspace_removed");
        let payload = recorded[0].1.as_ref().unwrap();
        assert_eq!(payload["kind"], json!("wm"));
        assert_eq!(payload["workspace_count"], json!(0));

        setWorkspacesHooks(None);
        set_product_tracker(Arc::new(NoopProductTracker));
    }

    #[core::prelude::v1::test]
    fn opens_workspaces_and_drafts_through_hooks() {
        let _guard = test_lock();
        setWorkspacesHooks(None);
        let harness = Harness::new();
        harness.store.applyWorkspaceList(
            vec![workspace("w1", "/repo/a", "A"), workspace("w2", "/repo/b", "B")],
            0,
        );
        harness.sessions.set_sessions(vec![session_in("s1", "w2", "/repo/b")]);

        let opened: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let drafts: Arc<Mutex<Vec<Option<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let opened_sink = opened.clone();
        let drafts_sink = drafts.clone();
        let select: WorkspacesSelectSession = Arc::new(move |session_id: &str, skip_track: bool| {
            opened_sink
                .lock()
                .unwrap()
                .push(format!("{session_id}:{skip_track}"));
        });
        let open_draft: WorkspacesOpenDraft = Arc::new(move |entry: Option<&str>| {
            drafts_sink.lock().unwrap().push(entry.map(str::to_string));
        });
        setWorkspacesHooks(Some(WorkspacesHooks {
            selectSession: Some(select),
            openDraft: Some(open_draft),
            ..Default::default()
        }));

        harness.store.openWorkspace("w2");
        assert_eq!(harness.store.storedActiveWorkspaceId().as_deref(), Some("w2"));
        assert_eq!(*opened.lock().unwrap(), vec!["s1:true".to_string()]);
        harness.store.openWorkspace("w1");
        assert_eq!(*drafts.lock().unwrap(), vec![None]);
        harness.store.openWorkspaceDraft("w1", Some("newChat"));
        assert_eq!(
            *drafts.lock().unwrap(),
            vec![None, Some("newChat".to_string())]
        );
        assert!(harness.store.openNewSessionDraft());
        assert_eq!(
            *drafts.lock().unwrap(),
            vec![None, Some("newChat".to_string()), Some("newChat".to_string())]
        );

        // A blocked host refuses the draft.
        harness.hosts.set_blocked(&["h1"]);
        harness.store.applyWorkspaceList(
            vec![AppWorkspace {
                hostId: "h1".to_string(),
                ..workspace("w3", "/repo/c", "C")
            }],
            0,
        );
        assert!(!harness.store.openWorkspaceDraft("w3", None));

        // Most recent by root picks the newest workspace.
        harness.store.applyWorkspaceList(
            vec![
                AppWorkspace {
                    lastOpenedAt: "2026-01-01T00:00:00Z".to_string(),
                    ..workspace("w4", "/repo/d", "D")
                },
                AppWorkspace {
                    lastOpenedAt: "2026-01-02T00:00:00Z".to_string(),
                    ..workspace("w5", "/repo/d", "E")
                },
            ],
            0,
        );
        let picked = harness.store.openMostRecentWorkspaceByRoot("/repo/d/", false).unwrap();
        assert_eq!(picked.id, "w5");

        setWorkspacesHooks(None);
    }

    #[core::prelude::v1::test]
    fn removes_host_workspaces_and_migrates_selection() {
        let _guard = test_lock();
        setWorkspacesHooks(None);
        let harness = Harness::new();
        harness.store.applyWorkspaceList(
            vec![
                AppWorkspace { hostId: "h1".to_string(), ..workspace("w1", "/a", "A") },
                AppWorkspace { hostId: "h2".to_string(), ..workspace("w2", "/b", "B") },
            ],
            0,
        );
        harness.store.selectWorkspace("w1");
        let removed = harness.store.removeHostWorkspaces(&["h1".to_string()]);
        assert_eq!(removed, vec!["w1".to_string()]);
        assert!(harness.store.workspaces().iter().all(|workspace| workspace.id != "w1"));
        assert_eq!(harness.store.storedActiveWorkspaceId().as_deref(), Some("w2"));
        assert!(harness.store.removeHostWorkspaces(&[]).is_empty());

        // Unavailable hosts only clear trust state for the affected workspaces.
        harness.hosts.set_unavailable(&["h2"]);
        harness.store.handleUnavailableHosts(&["h2".to_string()]);
        harness.store.handleUnavailableHosts(&[]);
        setWorkspacesHooks(None);
    }

    #[core::prelude::v1::test]
    fn formats_remove_workspace_messages() {
        let harness = Harness::new();
        harness.store.applyWorkspaceList(
            vec![
                AppWorkspace { hostId: "h1".to_string(), ..workspace("w1", "/a", "A") },
                workspace("w2", "/b", "B"),
                implicit_workspace("w3", "/c"),
            ],
            0,
        );
        let tr = |key: &str, params: Option<&Value>| {
            format!(
                "{key}|{}",
                params.map(|params| params.to_string()).unwrap_or_default()
            )
        };
        assert_eq!(
            harness.store.removeWorkspaceMessage("w1", &tr),
            "workspace.removeWorkspaceConfirmHost|{\"name\":\"A\",\"device\":\"Host h1\"}"
        );
        assert_eq!(
            harness.store.removeWorkspaceMessage("w2", &tr),
            "workspace.removeWorkspaceConfirmProject|{\"name\":\"B\"}"
        );
        assert_eq!(
            harness.store.removeWorkspaceMessage("w3", &tr),
            // An implicit workspace with no sessions is dropped by
            // mergeWorkspaces, so the view has no name and the id is used.
            "workspace.removeWorkspaceConfirmDir|{\"name\":\"w3\"}"
        );
        assert_eq!(
            harness.store.removeWorkspaceMessage("missing", &tr),
            "workspace.removeWorkspaceConfirmDir|{\"name\":\"missing\"}"
        );
        harness.hosts.set_unavailable(&["h1"]);
        assert!(harness
            .store
            .removeWorkspaceMessage("w1", &tr)
            .starts_with("workspace.removeWorkspaceConfirmHostOffline|"));
    }

    #[core::prelude::v1::test]
    fn creates_idempotency_keys_per_fingerprint() {
        let harness = Harness::new();
        let first = harness.store.createAttemptKey("{\"paths\":[\"/a\"]}");
        assert_eq!(harness.store.createAttemptKey("{\"paths\":[\"/a\"]}"), first);
        let second = harness.store.createAttemptKey("{\"paths\":[\"/b\"]}");
        assert_ne!(first, second);
        harness.store.resetCreateWorkspaceAttempt();
        let third = harness.store.createAttemptKey("{\"paths\":[\"/b\"]}");
        assert_ne!(second, third);
        harness.store.setAddWorkspaceCancelled(true);
        assert!(harness.store.takeAddWorkspaceCancelled());
        assert!(!harness.store.takeAddWorkspaceCancelled());
    }

    #[core::prelude::v1::test]
    fn defaults_to_the_only_ready_host() {
        let harness = Harness::new();
        harness.hosts.set_hosts(vec![json!({ "id": "h1", "status": "ready" })]);
        assert_eq!(harness.store.defaultCreateHostId(), Some("h1".to_string()));
        harness.hosts.set_blocked(&["h1"]);
        assert_eq!(harness.store.defaultCreateHostId(), None);
        harness.hosts.set_blocked(&[]);
        harness.hosts.set_hosts(vec![json!({ "id": "h1", "status": "idle" })]);
        assert_eq!(harness.store.defaultCreateHostId(), None);
    }
}
