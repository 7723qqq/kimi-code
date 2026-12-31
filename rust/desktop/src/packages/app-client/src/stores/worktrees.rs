//! Port of `packages/app-client/src/stores/worktrees.ts` (333 lines).
//!
//! Full worktree store: the worktree listing with total size and disk-reminder
//! levels, the stale-request guard for the listing, the size backfill timer and
//! the removal queue (enqueue, pump, retry, dismiss, session-removal failures).
//! Vue refs become plain state fields, `computed` become pure methods,
//! `setTimeout` becomes a token the host fires back, and the API is an
//! injectable trait so a removal failure can still be read from the daemon
//! error.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::prelude::*;

use crate::packages::app_client::src::client::deps::KimiWebApi;
use crate::packages::app_core::src::api::errors::{
    worktree_remove_failure, DaemonError, WorktreeRemoveReason,
};
use crate::packages::app_core::src::api::types::{
    AppWorktreeRisk, AppWorktreeSessionRef, RemoveWorktreeResult, WorktreeInspection,
};

pub const TS_SOURCE: &str = "packages/app-client/src/stores/worktrees.ts";
pub const TS_LINES: usize = 333;

pub const TS_FUNCTIONS: &[&str] = &["worktreesStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WorktreeRemovalItem", "interface"),
    ("WorktreeSessionRemovalFailure", "interface"),
    ("WorktreeRemovalRequest", "interface"),
    ("WorktreeRemovalState", "type"),
    ("WORKTREE_SIZE_BACKFILL_DELAY_MS", "const"),
    ("WORKTREE_SIZE_BACKFILL_MAX_ATTEMPTS", "const"),
    ("worktreesStore", "function"),
];

/// `defineStore('kimi.worktrees', ...)` identity.
pub const WORKTREES_STORE_ID: &str = "kimi.worktrees";

/// `STORAGE_KEYS.worktreeDiskRemindedLevel`.
pub const STORAGE_KEY_WORKTREE_DISK_REMINDED_LEVEL: &str = "kimi-web.worktree-disk-reminded-level";

pub const WORKTREE_SIZE_BACKFILL_DELAY_MS: i64 = 2000;

pub const WORKTREE_SIZE_BACKFILL_MAX_ATTEMPTS: i64 = 5;

pub const WORKTREE_REMOVAL_STATE_WAITING: &str = "waiting";
pub const WORKTREE_REMOVAL_STATE_DELETING: &str = "deleting";
pub const WORKTREE_REMOVAL_STATE_DELETED: &str = "deleted";
pub const WORKTREE_REMOVAL_STATE_FAILED: &str = "failed";

pub const WORKTREE_REMOVAL_STATE_VALUES: &[&str] = &["waiting", "deleting", "deleted", "failed"];

/// Default `states` of `dismissRemovals`.
pub const DEFAULT_DISMISS_STATES: &[&str] = &["deleted", "failed"];

pub type WorktreeRemovalState = String;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeRemovalItem {
    pub path: String,
    pub name: String,
    pub branch: Option<String>,
    pub deleteBranch: bool,
    pub state: WorktreeRemovalState,
    pub reason: Option<WorktreeRemoveReason>,
    pub output: Option<String>,
    pub branchDeleted: Option<bool>,
    pub batchCount: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeSessionRemovalFailure {
    pub path: String,
    pub sessionTitle: String,
    pub branch: Option<String>,
    pub deleteBranch: Option<bool>,
    pub reason: Option<WorktreeRemoveReason>,
    pub output: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeRemovalRequest {
    pub path: String,
    pub deleteBranch: Option<bool>,
    pub batchCount: Option<f64>,
}

/// `Partial<WorktreeRemovalItem>`: `None` leaves a field untouched, while
/// `Some(None)` clears an optional field (an explicit `undefined` in TS).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeRemovalPatch {
    pub state: Option<WorktreeRemovalState>,
    pub reason: Option<Option<WorktreeRemoveReason>>,
    pub output: Option<Option<String>>,
    pub branchDeleted: Option<bool>,
    pub batchCount: Option<f64>,
}

impl WorktreeRemovalPatch {
    fn apply(&self, item: &mut WorktreeRemovalItem) {
        if let Some(state) = &self.state {
            item.state = state.clone();
        }
        if let Some(reason) = &self.reason {
            item.reason = *reason;
        }
        if let Some(output) = &self.output {
            item.output = output.clone();
        }
        if let Some(branchDeleted) = self.branchDeleted {
            item.branchDeleted = Some(branchDeleted);
        }
        if let Some(batchCount) = self.batchCount {
            item.batchCount = Some(batchCount);
        }
    }
}

/// `AppWorktree` as the store reads it: optional fields stay optional so an
/// absent size still triggers the backfill and an absent workspace id still
/// falls back to the repo root. `groups` converts to the `app-core/lib` shape.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppWorktree {
    pub path: String,
    pub name: String,
    pub repoRoot: String,
    pub workspaceId: Option<String>,
    pub workspaceName: Option<String>,
    pub branch: Option<String>,
    pub origin: String,
    pub sizeBytes: Option<f64>,
    pub sessions: Vec<AppWorktreeSessionRef>,
}

/// `WorktreeList` with `totalSizeBytes` kept optional (`undefined` vs `0`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeList {
    pub items: Vec<AppWorktree>,
    pub totalSizeBytes: Option<f64>,
}

/// Error surfaced by the injected worktree API: the client message plus the
/// structured daemon error when the caller has one, so
/// `worktreeRemoveFailure` can inspect its code and details.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeApiError {
    pub message: String,
    pub daemon: Option<DaemonError>,
}

impl WorktreeApiError {
    pub fn from_message(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            daemon: None,
        }
    }

    pub fn from_daemon(error: DaemonError) -> Self {
        Self {
            message: error.message(),
            daemon: Some(error),
        }
    }

    /// `errorText(error)`.
    pub fn text(&self) -> String {
        self.message.clone()
    }

    /// `worktreeRemoveFailure(error)`.
    pub fn remove_failure(&self) -> Option<(WorktreeRemoveReason, String)> {
        self.daemon.as_ref().and_then(worktree_remove_failure)
    }
}

/// The subset of `KimiWebApi` this store uses, as typed calls.
pub trait WorktreesApi: Send + Sync {
    fn list_worktrees(&self, refresh_sizes: bool) -> Result<Value, WorktreeApiError>;
    fn inspect_worktrees(&self, paths: &[String]) -> Result<Value, WorktreeApiError>;
    fn remove_worktree(
        &self,
        path: &str,
        delete_branch: bool,
        batch_count: Option<f64>,
    ) -> Result<RemoveWorktreeResult, WorktreeApiError>;
}

/// Adapts the real `KimiWebApi` boundary to the store's typed calls.
pub struct KimiWebWorktreesApi {
    api: Arc<dyn KimiWebApi>,
}

impl KimiWebWorktreesApi {
    pub fn new(api: Arc<dyn KimiWebApi>) -> Self {
        Self { api }
    }
}

fn other_error(message: String) -> DaemonError {
    DaemonError::Other {
        name: None,
        message,
    }
}

impl WorktreesApi for KimiWebWorktreesApi {
    fn list_worktrees(&self, refresh_sizes: bool) -> Result<Value, WorktreeApiError> {
        let params = if refresh_sizes {
            json!([{ "refreshSizes": true }])
        } else {
            json!([])
        };
        self.api
            .call("listWorktrees", &params)
            .map_err(|message| WorktreeApiError::from_daemon(other_error(message)))
    }

    fn inspect_worktrees(&self, paths: &[String]) -> Result<Value, WorktreeApiError> {
        self.api
            .call("inspectWorktrees", &json!([paths]))
            .map_err(|message| WorktreeApiError::from_daemon(other_error(message)))
    }

    fn remove_worktree(
        &self,
        path: &str,
        delete_branch: bool,
        batch_count: Option<f64>,
    ) -> Result<RemoveWorktreeResult, WorktreeApiError> {
        let mut input = serde_json::Map::new();
        input.insert("path".into(), Value::String(path.to_string()));
        input.insert("deleteBranch".into(), Value::Bool(delete_branch));
        if let Some(batch_count) = batch_count {
            input.insert("batchCount".into(), json!(batch_count));
        }
        let value = self
            .api
            .call("removeWorktree", &json!([Value::Object(input)]))
            .map_err(|message| WorktreeApiError::from_daemon(other_error(message)))?;
        Ok(RemoveWorktreeResult {
            removed: value.get("removed").cloned().unwrap_or(Value::Bool(true)),
            branchDeleted: value
                .get("branchDeleted")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}

/// `Number(raw)` for the values a storage slot can hold.
fn js_number(raw: &str) -> f64 {
    let text = raw.trim();
    if text.is_empty() {
        return 0.0;
    }
    match text {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(digits) = text.strip_prefix(prefix) {
            return u64::from_str_radix(digits, radix)
                .map(|value| value as f64)
                .unwrap_or(f64::NAN);
        }
    }
    text.parse::<f64>().unwrap_or(f64::NAN)
}

/// `loadRemindedLevel`: finite positive stored levels only, floored.
fn load_reminded_level(storage: &dyn StringStorage) -> i64 {
    let raw = safe_get_string(storage, STORAGE_KEY_WORKTREE_DISK_REMINDED_LEVEL);
    match raw.as_deref().map(js_number) {
        Some(value) if value.is_finite() && value > 0.0 => value.floor() as i64,
        _ => 0,
    }
}

fn parse_worktree_session_ref(value: &Value) -> AppWorktreeSessionRef {
    let object = value.as_object();
    let field = |key: &str| object.and_then(|object| object.get(key));
    AppWorktreeSessionRef {
        id: field("id").and_then(Value::as_str).unwrap_or("").to_string(),
        title: field("title").and_then(Value::as_str).unwrap_or("").to_string(),
        archived: field("archived").and_then(Value::as_bool).unwrap_or(false),
        busy: field("busy").and_then(Value::as_bool).unwrap_or(false),
    }
}

fn parse_app_worktree(value: &Value) -> Option<AppWorktree> {
    let object = value.as_object()?;
    let path = object.get("path")?.as_str()?.to_string();
    Some(AppWorktree {
        path,
        name: object.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
        repoRoot: object.get("repoRoot").and_then(Value::as_str).unwrap_or("").to_string(),
        workspaceId: object.get("workspaceId").and_then(Value::as_str).map(str::to_string),
        workspaceName: object.get("workspaceName").and_then(Value::as_str).map(str::to_string),
        branch: object.get("branch").and_then(Value::as_str).map(str::to_string),
        origin: object.get("origin").and_then(Value::as_str).unwrap_or("").to_string(),
        sizeBytes: object.get("sizeBytes").and_then(Value::as_f64),
        sessions: object
            .get("sessions")
            .and_then(Value::as_array)
            .map(|items| items.iter().map(parse_worktree_session_ref).collect())
            .unwrap_or_default(),
    })
}

fn parse_worktree_list(value: &Value) -> WorktreeList {
    let object = value.as_object();
    WorktreeList {
        items: object
            .and_then(|object| object.get("items"))
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(parse_app_worktree).collect())
            .unwrap_or_default(),
        totalSizeBytes: object
            .and_then(|object| object.get("totalSizeBytes"))
            .and_then(Value::as_f64),
    }
}

fn parse_worktree_risk(value: &Value) -> AppWorktreeRisk {
    let object = value.as_object();
    let field = |key: &str| object.and_then(|object| object.get(key));
    AppWorktreeRisk {
        path: field("path").and_then(Value::as_str).unwrap_or("").to_string(),
        branch: field("branch").and_then(Value::as_str).unwrap_or("").to_string(),
        uncommittedFiles: field("uncommittedFiles").and_then(Value::as_f64).unwrap_or(0.0),
        unpushedCommits: field("unpushedCommits").and_then(Value::as_f64).unwrap_or(0.0),
        sessions: field("sessions")
            .and_then(Value::as_array)
            .map(|items| items.iter().map(parse_worktree_session_ref).collect())
            .unwrap_or_default(),
    }
}

fn parse_worktree_inspection(value: &Value) -> WorktreeInspection {
    WorktreeInspection {
        items: value
            .get("items")
            .and_then(Value::as_array)
            .map(|items| items.iter().map(parse_worktree_risk).collect())
            .unwrap_or_default(),
        errors: value
            .get("errors")
            .cloned()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({})),
    }
}

fn to_project_group_worktree(
    item: &AppWorktree,
) -> crate::packages::app_core::src::lib::session_worktree::AppWorktree {
    crate::packages::app_core::src::lib::session_worktree::AppWorktree {
        workspace_id: item.workspaceId.clone(),
        repo_root: item.repoRoot.clone(),
        workspace_name: item.workspaceName.clone(),
        size_bytes: item.sizeBytes,
    }
}

pub struct WorktreesStore {
    pub items: Vec<AppWorktree>,
    pub total_size_bytes: Option<f64>,
    pub loaded: bool,
    pub refreshing_sizes: bool,
    pub load_error: Option<String>,
    pub removals: Vec<WorktreeRemovalItem>,
    pub deleted_session_titles: BTreeMap<String, String>,
    pub last_reminded_level: i64,
    list_seq: u64,
    list_in_flight: Option<u64>,
    pumping: bool,
    size_backfill_timer: Option<u64>,
    size_backfill_attempts: i64,
    next_timer: u64,
    api: Arc<dyn WorktreesApi>,
    storage: Box<dyn StringStorage + Send>,
}

impl WorktreesStore {
    pub fn new(api: Arc<dyn WorktreesApi>, storage: Box<dyn StringStorage + Send>) -> Self {
        let last_reminded_level = load_reminded_level(&*storage);
        Self {
            items: Vec::new(),
            total_size_bytes: None,
            loaded: false,
            refreshing_sizes: false,
            load_error: None,
            removals: Vec::new(),
            deleted_session_titles: BTreeMap::new(),
            last_reminded_level,
            list_seq: 0,
            list_in_flight: None,
            pumping: false,
            size_backfill_timer: None,
            size_backfill_attempts: 0,
            next_timer: 0,
            api,
            storage,
        }
    }

    /// `groups`: worktrees grouped by workspace id (or repo root) with summed sizes.
    pub fn groups(&self) -> Vec<WorktreeProjectGroup> {
        let items: Vec<_> = self.items.iter().map(to_project_group_worktree).collect();
        group_worktrees_by_project(&items)
    }

    pub fn should_remind_disk_usage(&self) -> bool {
        should_remind_worktree_disk(self.total_size_bytes, self.last_reminded_level)
    }

    fn set_reminded_level(&mut self, level: i64) {
        if level == self.last_reminded_level {
            return;
        }
        self.last_reminded_level = level;
        safe_set_string(
            &mut *self.storage,
            STORAGE_KEY_WORKTREE_DISK_REMINDED_LEVEL,
            &level.to_string(),
        );
    }

    fn set_total_size(&mut self, next: Option<f64>) {
        self.total_size_bytes = next;
        let level = next_worktree_disk_reminded_level(next, self.last_reminded_level, false);
        self.set_reminded_level(level);
    }

    pub fn mark_disk_usage_reminded(&mut self) {
        let level = next_worktree_disk_reminded_level(
            self.total_size_bytes,
            self.last_reminded_level,
            true,
        );
        self.set_reminded_level(level);
    }

    fn cancel_size_backfill(&mut self) {
        if self.size_backfill_timer.is_none() {
            return;
        }
        self.size_backfill_timer = None;
    }

    fn schedule_size_backfill(&mut self, continuing: bool) {
        self.cancel_size_backfill();
        if !continuing {
            self.size_backfill_attempts = 0;
        }
        if !self.items.iter().any(|item| item.sizeBytes.is_none()) {
            return;
        }
        if self.size_backfill_attempts >= WORKTREE_SIZE_BACKFILL_MAX_ATTEMPTS {
            return;
        }
        self.size_backfill_attempts += 1;
        self.next_timer += 1;
        self.size_backfill_timer = Some(self.next_timer);
    }

    /// Token of the pending backfill timeout, for the host to fire later.
    pub fn size_backfill_timer(&self) -> Option<u64> {
        self.size_backfill_timer
    }

    pub fn size_backfill_delay_ms(&self) -> Option<i64> {
        self.size_backfill_timer
            .map(|_| WORKTREE_SIZE_BACKFILL_DELAY_MS)
    }

    pub fn size_backfill_attempts(&self) -> i64 {
        self.size_backfill_attempts
    }

    /// The host's backfill timeout fired: re-list without refreshing sizes.
    pub fn fire_size_backfill(&mut self, timer: u64) {
        if self.size_backfill_timer != Some(timer) {
            return;
        }
        self.size_backfill_timer = None;
        if self.refreshing_sizes {
            return;
        }
        self.fetch_list(false, true);
    }

    /// `fetchList`: the sequence guard drops older responses; a fresh list
    /// resets the backfill chain, a continuation keeps its attempt count.
    fn fetch_list(&mut self, refresh_sizes: bool, backfill: bool) -> bool {
        self.list_seq += 1;
        let seq = self.list_seq;
        self.cancel_size_backfill();
        if refresh_sizes {
            self.refreshing_sizes = true;
        }
        self.list_in_flight = Some(seq);
        let outcome = match self.api.list_worktrees(refresh_sizes) {
            Ok(value) => {
                if seq != self.list_seq {
                    false
                } else {
                    let list = parse_worktree_list(&value);
                    self.items = list.items;
                    self.set_total_size(list.totalSizeBytes);
                    self.loaded = true;
                    self.load_error = None;
                    self.schedule_size_backfill(backfill);
                    true
                }
            }
            Err(error) => {
                if seq == self.list_seq {
                    self.load_error = Some(error.text());
                }
                false
            }
        };
        if seq == self.list_seq {
            self.refreshing_sizes = false;
        }
        if self.list_in_flight == Some(seq) {
            self.list_in_flight = None;
        }
        outcome
    }

    pub fn load(&mut self) -> bool {
        self.fetch_list(false, false)
    }

    pub fn refresh_sizes(&mut self) -> bool {
        self.fetch_list(true, false)
    }

    pub fn ensure_loaded(&mut self) -> bool {
        if self.loaded {
            return true;
        }
        if self.list_in_flight.is_some() {
            // The TS store returns the in-flight promise; a synchronous port
            // cannot join it, so it reports unsettled until that call returns.
            return false;
        }
        self.load()
    }

    pub fn check_disk_usage_reminder(&mut self) -> Option<f64> {
        self.ensure_loaded();
        if self.should_remind_disk_usage() {
            self.total_size_bytes
        } else {
            None
        }
    }

    pub fn inspect(&self, paths: &[String]) -> Option<WorktreeInspection> {
        if paths.is_empty() {
            return Some(WorktreeInspection {
                items: Vec::new(),
                errors: json!({}),
            });
        }
        self.api
            .inspect_worktrees(paths)
            .ok()
            .map(|value| parse_worktree_inspection(&value))
    }

    fn patch_removal(&mut self, path: &str, patch: &WorktreeRemovalPatch) {
        for item in self.removals.iter_mut() {
            if item.path == path {
                patch.apply(item);
            }
        }
    }

    pub fn forget_worktree(&mut self, path: &str) {
        let Some(removed) = self.items.iter().find(|item| item.path == path).cloned() else {
            return;
        };
        self.items.retain(|item| item.path != path);
        if let (Some(size), Some(total)) = (removed.sizeBytes, self.total_size_bytes) {
            self.set_total_size(Some((total - size).max(0.0)));
        }
        if self.deleted_session_titles.contains_key(path) {
            self.deleted_session_titles.remove(path);
        }
    }

    /// `pump`: removes every waiting entry one at a time, then reloads.
    fn pump(&mut self) {
        if self.pumping {
            return;
        }
        self.pumping = true;
        let mut removed_any = false;
        loop {
            let Some(next) = self
                .removals
                .iter()
                .find(|item| item.state == WORKTREE_REMOVAL_STATE_WAITING)
                .cloned()
            else {
                break;
            };
            self.patch_removal(
                &next.path,
                &WorktreeRemovalPatch {
                    state: Some(WORKTREE_REMOVAL_STATE_DELETING.to_string()),
                    reason: Some(None),
                    output: Some(None),
                    ..Default::default()
                },
            );
            let result = self
                .api
                .remove_worktree(&next.path, next.deleteBranch, next.batchCount);
            match result {
                Ok(removed) => {
                    self.patch_removal(
                        &next.path,
                        &WorktreeRemovalPatch {
                            state: Some(WORKTREE_REMOVAL_STATE_DELETED.to_string()),
                            branchDeleted: Some(removed.branchDeleted),
                            ..Default::default()
                        },
                    );
                    self.forget_worktree(&next.path);
                    removed_any = true;
                }
                Err(error) => {
                    let failure = error.remove_failure();
                    let reason = failure
                        .as_ref()
                        .map(|(reason, _)| *reason)
                        .unwrap_or(WorktreeRemoveReason::Unknown);
                    let output = failure
                        .map(|(_, output)| output)
                        .unwrap_or_else(|| error.text());
                    self.patch_removal(
                        &next.path,
                        &WorktreeRemovalPatch {
                            state: Some(WORKTREE_REMOVAL_STATE_FAILED.to_string()),
                            reason: Some(Some(reason)),
                            output: Some(Some(output)),
                            ..Default::default()
                        },
                    );
                }
            }
        }
        self.pumping = false;
        if removed_any {
            self.load();
        }
    }

    pub fn enqueue_removals(&mut self, requests: &[WorktreeRemovalRequest]) {
        let mut next = self.removals.clone();
        for request in requests {
            let existing_index = next.iter().position(|item| item.path == request.path);
            let existing = existing_index.map(|index| next[index].clone());
            if let Some(existing) = &existing {
                if existing.state == WORKTREE_REMOVAL_STATE_WAITING
                    || existing.state == WORKTREE_REMOVAL_STATE_DELETING
                {
                    continue;
                }
            }
            let worktree = self.items.iter().find(|item| item.path == request.path);
            let entry = WorktreeRemovalItem {
                path: request.path.clone(),
                name: worktree
                    .map(|worktree| worktree.name.clone())
                    .or_else(|| existing.as_ref().map(|existing| existing.name.clone()))
                    .unwrap_or_else(|| request.path.clone()),
                branch: worktree
                    .and_then(|worktree| worktree.branch.clone())
                    .or_else(|| existing.as_ref().and_then(|existing| existing.branch.clone())),
                deleteBranch: request.deleteBranch == Some(true),
                batchCount: request.batchCount,
                state: WORKTREE_REMOVAL_STATE_WAITING.to_string(),
                ..Default::default()
            };
            match existing_index {
                Some(index) => next[index] = entry,
                None => next.push(entry),
            }
        }
        self.removals = next;
        self.pump();
    }

    pub fn retry_failed_removals(&mut self, paths: Option<&[String]>) {
        let only: Option<BTreeSet<String>> =
            paths.map(|paths| paths.iter().cloned().collect());
        let retrying = |item: &WorktreeRemovalItem| {
            item.state == WORKTREE_REMOVAL_STATE_FAILED
                && only.as_ref().map_or(true, |only| only.contains(&item.path))
        };
        let batch_count = self.removals.iter().filter(|item| retrying(item)).count() as f64;
        self.removals = self
            .removals
            .iter()
            .map(|item| {
                if retrying(item) {
                    WorktreeRemovalItem {
                        state: WORKTREE_REMOVAL_STATE_WAITING.to_string(),
                        reason: None,
                        output: None,
                        batchCount: Some(batch_count),
                        ..item.clone()
                    }
                } else {
                    item.clone()
                }
            })
            .collect();
        self.pump();
    }

    pub fn removal_for(&self, path: &str) -> Option<&WorktreeRemovalItem> {
        self.removals.iter().find(|item| item.path == path)
    }

    pub fn dismiss_removals(&mut self, paths: &[String], states: Option<&[&str]>) {
        let states = states.unwrap_or(DEFAULT_DISMISS_STATES);
        let next: Vec<WorktreeRemovalItem> = self
            .removals
            .iter()
            .filter(|item| {
                !paths.iter().any(|path| path == &item.path)
                    || item.state == WORKTREE_REMOVAL_STATE_WAITING
                    || item.state == WORKTREE_REMOVAL_STATE_DELETING
                    || !states.iter().any(|state| *state == item.state)
            })
            .cloned()
            .collect();
        if next.len() != self.removals.len() {
            self.removals = next;
        }
    }

    pub fn record_session_removal_failure(&mut self, failure: &WorktreeSessionRemovalFailure) {
        let existing = self
            .removals
            .iter()
            .find(|item| item.path == failure.path)
            .cloned();
        if let Some(existing) = &existing {
            if existing.state == WORKTREE_REMOVAL_STATE_WAITING
                || existing.state == WORKTREE_REMOVAL_STATE_DELETING
            {
                self.deleted_session_titles
                    .insert(failure.path.clone(), failure.sessionTitle.clone());
                return;
            }
        }
        let worktree = self.items.iter().find(|item| item.path == failure.path);
        let entry = WorktreeRemovalItem {
            path: failure.path.clone(),
            name: worktree
                .map(|worktree| worktree.name.clone())
                .or_else(|| existing.as_ref().map(|existing| existing.name.clone()))
                .unwrap_or_else(|| failure.path.clone()),
            branch: failure
                .branch
                .clone()
                .or_else(|| worktree.and_then(|worktree| worktree.branch.clone()))
                .or_else(|| existing.as_ref().and_then(|existing| existing.branch.clone())),
            deleteBranch: failure.deleteBranch == Some(true),
            state: WORKTREE_REMOVAL_STATE_FAILED.to_string(),
            reason: Some(failure.reason.unwrap_or(WorktreeRemoveReason::Unknown)),
            output: failure.output.clone(),
            ..Default::default()
        };
        self.removals.retain(|item| item.path != failure.path);
        self.removals.push(entry);
        self.deleted_session_titles
            .insert(failure.path.clone(), failure.sessionTitle.clone());
    }

    pub fn reset(&mut self) {
        self.list_seq += 1;
        self.list_in_flight = None;
        self.items = Vec::new();
        self.total_size_bytes = None;
        self.loaded = false;
        self.refreshing_sizes = false;
        self.load_error = None;
        self.removals = Vec::new();
        self.deleted_session_titles = BTreeMap::new();
        self.cancel_size_backfill();
        self.size_backfill_attempts = 0;
        self.last_reminded_level = 0;
    }
}

pub fn worktreesStore(api: Arc<dyn WorktreesApi>, storage: Box<dyn StringStorage + Send>) -> WorktreesStore {
    WorktreesStore::new(api, storage)
}

pub fn worktrees_store(api: Arc<dyn WorktreesApi>, storage: Box<dyn StringStorage + Send>) -> WorktreesStore {
    WorktreesStore::new(api, storage)
}

fn error_text(error: &str) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::errors::{
        DaemonApiError, WORKTREE_REMOVE_FAILED_CODE,
    };
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Clone, Default)]
    struct MemoryStorage(Arc<Mutex<BTreeMap<String, String>>>);

    impl MemoryStorage {
        fn with(key: &str, value: &str) -> Self {
            let storage = Self::default();
            storage.0.lock().unwrap().insert(key.to_string(), value.to_string());
            storage
        }

        fn get(&self, key: &str) -> Option<String> {
            self.0.lock().unwrap().get(key).cloned()
        }
    }

    impl StringStorage for MemoryStorage {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.0.lock().unwrap().get(key).cloned())
        }

        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            self.0.lock().unwrap().insert(key.to_string(), value.to_string());
            Ok(())
        }

        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            self.0.lock().unwrap().remove(key);
            Ok(())
        }
    }

    struct FakeApi {
        calls: Mutex<Vec<(String, Value)>>,
        list: Mutex<Vec<Result<Value, WorktreeApiError>>>,
        inspect: Mutex<Result<Value, WorktreeApiError>>,
        remove: Mutex<Vec<Result<RemoveWorktreeResult, WorktreeApiError>>>,
    }

    impl FakeApi {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                list: Mutex::new(Vec::new()),
                inspect: Mutex::new(Ok(json!({ "items": [], "errors": {} }))),
                remove: Mutex::new(Vec::new()),
            }
        }

        fn push_list(&self, response: Result<Value, WorktreeApiError>) {
            self.list.lock().unwrap().push(response);
        }

        fn push_remove(&self, response: Result<RemoveWorktreeResult, WorktreeApiError>) {
            self.remove.lock().unwrap().push(response);
        }

        fn set_inspect(&self, response: Result<Value, WorktreeApiError>) {
            *self.inspect.lock().unwrap() = response;
        }

        fn calls(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().clone()
        }

        fn list_calls(&self) -> usize {
            self.calls().iter().filter(|(method, _)| method == "listWorktrees").count()
        }
    }

    impl WorktreesApi for FakeApi {
        fn list_worktrees(&self, refresh_sizes: bool) -> Result<Value, WorktreeApiError> {
            self.calls
                .lock()
                .unwrap()
                .push(("listWorktrees".to_string(), json!(refresh_sizes)));
            let mut queue = self.list.lock().unwrap();
            if queue.is_empty() {
                Ok(json!({ "items": [] }))
            } else {
                queue.remove(0)
            }
        }

        fn inspect_worktrees(&self, paths: &[String]) -> Result<Value, WorktreeApiError> {
            self.calls
                .lock()
                .unwrap()
                .push(("inspectWorktrees".to_string(), json!(paths)));
            self.inspect.lock().unwrap().clone()
        }

        fn remove_worktree(
            &self,
            path: &str,
            delete_branch: bool,
            batch_count: Option<f64>,
        ) -> Result<RemoveWorktreeResult, WorktreeApiError> {
            let mut input = serde_json::Map::new();
            input.insert("path".into(), json!(path));
            input.insert("deleteBranch".into(), json!(delete_branch));
            if let Some(batch_count) = batch_count {
                input.insert("batchCount".into(), json!(batch_count));
            }
            self.calls
                .lock()
                .unwrap()
                .push(("removeWorktree".to_string(), json!([Value::Object(input)])));
            let mut queue = self.remove.lock().unwrap();
            if queue.is_empty() {
                Ok(RemoveWorktreeResult {
                    removed: json!(true),
                    branchDeleted: false,
                })
            } else {
                queue.remove(0)
            }
        }
    }

    fn daemon_error(code: i64, details: Value, message: &str) -> DaemonError {
        let mut error = DaemonApiError::new(Some(code), message, "request-1");
        error.details = Some(details);
        DaemonError::Api(error)
    }

    fn request(path: &str) -> WorktreeRemovalRequest {
        WorktreeRemovalRequest {
            path: path.to_string(),
            ..Default::default()
        }
    }

    fn worktree(path: &str, name: &str) -> AppWorktree {
        AppWorktree {
            path: path.to_string(),
            name: name.to_string(),
            repoRoot: "/repo".to_string(),
            ..Default::default()
        }
    }

    fn removal(path: &str, state: &str) -> WorktreeRemovalItem {
        WorktreeRemovalItem {
            path: path.to_string(),
            name: path.to_string(),
            state: state.to_string(),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn loads_and_persists_the_disk_reminded_level() {
        let storage = MemoryStorage::with(STORAGE_KEY_WORKTREE_DISK_REMINDED_LEVEL, "6");
        let api = Arc::new(FakeApi::new());
        let mut store = WorktreesStore::new(api, Box::new(storage.clone()));
        assert_eq!(store.last_reminded_level, 6);
        let gib = WORKTREE_DISK_REMINDER_STEP_BYTES;
        store.set_total_size(Some(7.0 * gib));
        assert_eq!(store.last_reminded_level, 6);
        assert!(store.should_remind_disk_usage());
        store.mark_disk_usage_reminded();
        assert_eq!(store.last_reminded_level, 7);
        assert_eq!(storage.get(STORAGE_KEY_WORKTREE_DISK_REMINDED_LEVEL).as_deref(), Some("7"));
        assert!(!store.should_remind_disk_usage());
        store.set_total_size(Some(1.0));
        assert_eq!(store.last_reminded_level, 0);
        assert_eq!(storage.get(STORAGE_KEY_WORKTREE_DISK_REMINDED_LEVEL).as_deref(), Some("0"));

        for (raw, level) in [("2.7", 2), ("abc", 0), ("-3", 0), ("", 0)] {
            let storage = MemoryStorage::with(STORAGE_KEY_WORKTREE_DISK_REMINDED_LEVEL, raw);
            assert_eq!(load_reminded_level(&storage), level, "raw {raw:?}");
        }
        assert_eq!(load_reminded_level(&MemoryStorage::default()), 0);
    }

    #[core::prelude::v1::test]
    fn fetch_list_updates_items_totals_and_groups() {
        let api = Arc::new(FakeApi::new());
        api.push_list(Ok(json!({
            "items": [
                { "path": "/w/a", "name": "a", "repoRoot": "/repo/a", "workspaceId": "ws1", "sizeBytes": 10 },
                { "path": "/w/b", "name": "b", "repoRoot": "/repo/a", "workspaceId": "ws1" },
                { "path": "/w/c", "name": "c", "repoRoot": "/repo/b", "workspaceName": "Bee", "sizeBytes": 5 }
            ],
            "totalSizeBytes": 15
        })));
        api.push_list(Err(WorktreeApiError::from_message("boom")));
        let mut store = WorktreesStore::new(api.clone(), Box::new(MemoryStorage::default()));
        assert!(store.load());
        assert!(store.loaded);
        assert_eq!(store.load_error, None);
        assert_eq!(store.total_size_bytes, Some(15.0));
        assert_eq!(store.items.len(), 3);
        assert_eq!(store.items[0].branch, None);
        assert_eq!(store.items[0].workspaceId.as_deref(), Some("ws1"));
        let groups = store.groups();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].key, "ws1");
        assert_eq!(groups[0].name, "a");
        assert_eq!(groups[0].items.len(), 2);
        assert_eq!(groups[0].size_bytes, Some(10.0));
        assert_eq!(groups[1].name, "Bee");
        assert_eq!(groups[1].size_bytes, Some(5.0));

        assert!(!store.load());
        assert_eq!(store.load_error.as_deref(), Some("boom"));
        assert!(store.loaded);
        assert_eq!(store.total_size_bytes, Some(15.0));
        assert!(!store.refreshing_sizes);

        assert!(store.refresh_sizes());
        assert_eq!(api.calls()[2], ("listWorktrees".to_string(), json!(true)));
        assert!(!store.refreshing_sizes);
        assert_eq!(store.load_error, None);
    }

    #[core::prelude::v1::test]
    fn size_backfill_retries_until_the_attempt_cap() {
        let api = Arc::new(FakeApi::new());
        let missing = json!({ "items": [{ "path": "/w/a", "name": "a" }] });
        for _ in 0..=WORKTREE_SIZE_BACKFILL_MAX_ATTEMPTS {
            api.push_list(Ok(missing.clone()));
        }
        let mut store = WorktreesStore::new(api.clone(), Box::new(MemoryStorage::default()));
        assert!(store.load());
        assert_eq!(store.size_backfill_attempts(), 1);
        assert_eq!(store.size_backfill_delay_ms(), Some(WORKTREE_SIZE_BACKFILL_DELAY_MS));
        while let Some(timer) = store.size_backfill_timer() {
            store.fire_size_backfill(timer);
        }
        assert_eq!(store.size_backfill_attempts(), WORKTREE_SIZE_BACKFILL_MAX_ATTEMPTS);
        assert_eq!(store.size_backfill_delay_ms(), None);
        store.fire_size_backfill(999);
        assert_eq!(api.list_calls(), (WORKTREE_SIZE_BACKFILL_MAX_ATTEMPTS + 1) as usize);

        let api = Arc::new(FakeApi::new());
        api.push_list(Ok(missing.clone()));
        api.push_list(Ok(missing.clone()));
        api.push_list(Ok(json!({ "items": [{ "path": "/w/a", "name": "a", "sizeBytes": 4 }] })));
        let mut store = WorktreesStore::new(api.clone(), Box::new(MemoryStorage::default()));
        store.load();
        let first = store.size_backfill_timer().unwrap();
        store.fire_size_backfill(first);
        let second = store.size_backfill_timer().unwrap();
        assert_ne!(first, second);
        store.fire_size_backfill(first);
        assert_eq!(api.list_calls(), 2);
        store.fire_size_backfill(second);
        assert_eq!(api.list_calls(), 3);
        assert_eq!(store.size_backfill_timer(), None);
    }

    #[core::prelude::v1::test]
    fn removals_pump_forget_and_reload() {
        let api = Arc::new(FakeApi::new());
        api.push_list(Ok(json!({
            "items": [{ "path": "/w/a", "name": "alpha", "branch": "feat", "sizeBytes": 10 }],
            "totalSizeBytes": 10
        })));
        api.push_list(Ok(json!({ "items": [], "totalSizeBytes": 0 })));
        api.push_remove(Ok(RemoveWorktreeResult {
            removed: json!(true),
            branchDeleted: true,
        }));
        let mut store = WorktreesStore::new(api.clone(), Box::new(MemoryStorage::default()));
        assert!(store.load());
        store.enqueue_removals(&[WorktreeRemovalRequest {
            path: "/w/a".to_string(),
            deleteBranch: Some(true),
            batchCount: Some(3.0),
        }]);
        assert_eq!(store.removals.len(), 1);
        assert_eq!(store.removals[0].state, WORKTREE_REMOVAL_STATE_DELETED);
        assert_eq!(store.removals[0].branchDeleted, Some(true));
        assert_eq!(store.removals[0].name, "alpha");
        assert_eq!(store.removals[0].branch.as_deref(), Some("feat"));
        assert!(store.items.is_empty());
        assert_eq!(store.total_size_bytes, Some(0.0));
        let calls = api.calls();
        assert_eq!(
            calls[1],
            (
                "removeWorktree".to_string(),
                json!([{ "path": "/w/a", "deleteBranch": true, "batchCount": 3.0 }])
            )
        );
        assert_eq!(calls[2].0, "listWorktrees");
        assert_eq!(calls.len(), 3);
    }

    #[core::prelude::v1::test]
    fn removal_failures_keep_reason_output_and_retry() {
        let api = Arc::new(FakeApi::new());
        api.push_remove(Err(WorktreeApiError::from_daemon(daemon_error(
            WORKTREE_REMOVE_FAILED_CODE,
            json!({ "reason": "session_busy", "output": "locked" }),
            "failed",
        ))));
        api.push_remove(Err(WorktreeApiError::from_message("nope")));
        let mut store = WorktreesStore::new(api.clone(), Box::new(MemoryStorage::default()));
        store.enqueue_removals(&[request("/a"), request("/b")]);
        assert_eq!(store.removals[0].state, WORKTREE_REMOVAL_STATE_FAILED);
        assert_eq!(store.removals[0].reason, Some(WorktreeRemoveReason::SessionBusy));
        assert_eq!(store.removals[0].output.as_deref(), Some("locked"));
        assert_eq!(store.removals[1].reason, Some(WorktreeRemoveReason::Unknown));
        assert_eq!(store.removals[1].output.as_deref(), Some("nope"));

        api.push_remove(Ok(RemoveWorktreeResult {
            removed: json!(true),
            branchDeleted: false,
        }));
        store.retry_failed_removals(Some(&["/a".to_string()]));
        assert_eq!(store.removals[0].state, WORKTREE_REMOVAL_STATE_DELETED);
        assert_eq!(store.removals[0].batchCount, Some(1.0));
        assert_eq!(store.removals[1].state, WORKTREE_REMOVAL_STATE_FAILED);
        assert_eq!(store.removals[1].batchCount, None);
        assert_eq!(store.removals[1].reason, Some(WorktreeRemoveReason::Unknown));

        api.push_remove(Ok(RemoveWorktreeResult {
            removed: json!(true),
            branchDeleted: false,
        }));
        store.retry_failed_removals(None);
        assert_eq!(store.removals[1].state, WORKTREE_REMOVAL_STATE_DELETED);
        assert_eq!(store.removals[1].batchCount, Some(1.0));
    }

    #[core::prelude::v1::test]
    fn enqueue_skips_waiting_and_deleting_entries() {
        let api = Arc::new(FakeApi::new());
        let mut store = WorktreesStore::new(api.clone(), Box::new(MemoryStorage::default()));
        store.removals = vec![WorktreeRemovalItem {
            deleteBranch: false,
            ..removal("/a", WORKTREE_REMOVAL_STATE_WAITING)
        }];
        store.enqueue_removals(&[WorktreeRemovalRequest {
            path: "/a".to_string(),
            deleteBranch: Some(true),
            batchCount: None,
        }]);
        assert_eq!(store.removals.len(), 1);
        assert_eq!(store.removals[0].state, WORKTREE_REMOVAL_STATE_DELETED);
        let calls = api.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0],
            ("removeWorktree".to_string(), json!([{ "path": "/a", "deleteBranch": false }]))
        );
        assert_eq!(calls[1].0, "listWorktrees");
    }

    #[core::prelude::v1::test]
    fn records_session_removal_failures_and_dismisses() {
        let storage = MemoryStorage::with(STORAGE_KEY_WORKTREE_DISK_REMINDED_LEVEL, "7");
        let api = Arc::new(FakeApi::new());
        let mut store = WorktreesStore::new(api, Box::new(storage.clone()));
        store.removals = vec![removal("/a", WORKTREE_REMOVAL_STATE_WAITING)];
        store.record_session_removal_failure(&WorktreeSessionRemovalFailure {
            path: "/a".to_string(),
            sessionTitle: "Alpha".to_string(),
            ..Default::default()
        });
        assert_eq!(store.removals.len(), 1);
        assert_eq!(store.removals[0].state, WORKTREE_REMOVAL_STATE_WAITING);
        assert_eq!(store.deleted_session_titles.get("/a").map(String::as_str), Some("Alpha"));

        store.record_session_removal_failure(&WorktreeSessionRemovalFailure {
            path: "/b".to_string(),
            sessionTitle: "Beta".to_string(),
            branch: Some("feat".to_string()),
            deleteBranch: Some(true),
            reason: Some(WorktreeRemoveReason::InUse),
            output: Some("locked".to_string()),
        });
        let entry = &store.removals[1];
        assert_eq!(entry.state, WORKTREE_REMOVAL_STATE_FAILED);
        assert_eq!(entry.name, "/b");
        assert_eq!(entry.branch.as_deref(), Some("feat"));
        assert!(entry.deleteBranch);
        assert_eq!(entry.reason, Some(WorktreeRemoveReason::InUse));
        assert_eq!(entry.output.as_deref(), Some("locked"));
        assert_eq!(store.deleted_session_titles.get("/b").map(String::as_str), Some("Beta"));

        store.dismiss_removals(&["/b".to_string()], None);
        assert_eq!(store.removals.len(), 1);
        assert_eq!(store.removals[0].path, "/a");

        store.removals.push(removal("/c", WORKTREE_REMOVAL_STATE_FAILED));
        store.dismiss_removals(&["/c".to_string()], Some(&["deleted"]));
        assert_eq!(store.removals.len(), 2);
        store.dismiss_removals(&["/c".to_string()], Some(&["failed"]));
        assert_eq!(store.removals.len(), 1);

        store.load();
        store.reset();
        assert!(store.items.is_empty());
        assert!(!store.loaded);
        assert_eq!(store.total_size_bytes, None);
        assert_eq!(store.last_reminded_level, 0);
        assert!(store.removals.is_empty());
        assert!(store.deleted_session_titles.is_empty());
        assert_eq!(store.size_backfill_timer(), None);
        assert_eq!(store.size_backfill_attempts(), 0);
        assert_eq!(storage.get(STORAGE_KEY_WORKTREE_DISK_REMINDED_LEVEL).as_deref(), Some("7"));
    }

    #[core::prelude::v1::test]
    fn inspects_worktrees_and_short_circuits_empty_paths() {
        let api = Arc::new(FakeApi::new());
        let mut store = WorktreesStore::new(api.clone(), Box::new(MemoryStorage::default()));
        let empty = store.inspect(&[]).unwrap();
        assert!(empty.items.is_empty());
        assert_eq!(empty.errors, json!({}));
        assert!(api.calls().is_empty());

        api.set_inspect(Err(WorktreeApiError::from_message("boom")));
        assert_eq!(store.inspect(&["/a".to_string()]), None);

        api.set_inspect(Ok(json!({
            "items": [{
                "path": "/a",
                "branch": "main",
                "uncommittedFiles": 2,
                "unpushedCommits": 1,
                "sessions": [{ "id": "s1", "title": "T", "archived": false, "busy": true }]
            }],
            "errors": { "x": { "message": "m" } }
        })));
        let inspection = store.inspect(&["/a".to_string()]).unwrap();
        assert_eq!(inspection.items[0].path, "/a");
        assert_eq!(inspection.items[0].uncommittedFiles, 2.0);
        assert_eq!(inspection.items[0].sessions[0].id, "s1");
        assert!(inspection.items[0].sessions[0].busy);
        assert_eq!(inspection.errors["x"]["message"], "m");

        assert!(store.check_disk_usage_reminder().is_none());
        assert!(store.loaded);
        let before = api.calls().len();
        assert!(store.ensure_loaded());
        assert_eq!(api.calls().len(), before);
    }

    #[core::prelude::v1::test]
    fn forget_worktree_updates_total_and_titles() {
        let api = Arc::new(FakeApi::new());
        let mut store = WorktreesStore::new(api, Box::new(MemoryStorage::default()));
        store.items = vec![
            AppWorktree {
                sizeBytes: Some(4.0),
                ..worktree("/a", "alpha")
            },
            worktree("/b", "beta"),
        ];
        store.total_size_bytes = Some(10.0);
        store.deleted_session_titles.insert("/a".to_string(), "Alpha".to_string());
        store.deleted_session_titles.insert("/b".to_string(), "Beta".to_string());
        store.forget_worktree("/a");
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.total_size_bytes, Some(6.0));
        assert!(!store.deleted_session_titles.contains_key("/a"));
        assert!(store.deleted_session_titles.contains_key("/b"));
        store.forget_worktree("/missing");
        assert_eq!(store.items.len(), 1);
    }
}
