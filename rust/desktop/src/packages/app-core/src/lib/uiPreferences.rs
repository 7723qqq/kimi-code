//! UI preferences sync engine
//! (packages/app-core/src/lib/uiPreferences.ts, app-client/src/stores/uiPreferences.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::api::*;
use crate::prelude::*;
use crate::pathEncoding::*;


pub const UI_PREF_KEY_PINNED_SESSIONS: &str = "sidebar.pinned_sessions";
pub const UI_PREF_KEY_PINNED_WORKSPACES: &str = "sidebar.pinned_workspaces";
pub const UI_PREF_KEY_PINNED_ORDER: &str = "sidebar.pinned_order";
pub const UI_PREF_KEY_WORKSPACE_ORDER: &str = "sidebar.workspace_order";
pub const UI_PREF_KEY_WORKSPACE_SORT: &str = "sidebar.workspace_sort";
pub const UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR: &str = "sidebar.workspace_recency_floor";
pub const UI_PREF_KEY_HIDDEN_WORKSPACE_IDS: &str = "sidebar.hidden_workspace_ids";
pub const UI_PREF_KEY_COLLAPSED_WORKSPACES: &str = "sidebar.collapsed_workspaces";
pub const UI_PREF_KEY_PINNED_COLLAPSED: &str = "sidebar.pinned_collapsed";
pub const UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED: &str = "sidebar.sessions_section_collapsed";
pub const UI_PREF_KEY_PINNED_SESSION_DISPLAY_MODE: &str = "sidebar.pinned_session_display_mode";
pub const UI_PREF_KEY_VIEW_MODE: &str = "sidebar.view_mode";
pub const UI_PREF_KEY_ONBOARDING_COMPLETED: &str = "onboarding.completed";
pub const UI_PREF_KEY_SIDEBAR_RECENT_EMOJIS: &str = "sidebar.recent_emojis";
pub const UI_PREF_KEY_MODELS_RECENT_IDS: &str = "models.recent_ids";
pub const UI_PREF_KEY_COMPOSER_RUNNING_SEND_MODE: &str = "composer.running_send_mode";
pub const UI_PREF_KEY_RUNNING_SEND_STEER_TIP_DISMISSED: &str = "notice.running_send_steer_tip_dismissed";
pub const UI_PREF_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED: &str = "notice.cli_session_import_dismissed";
pub const UI_PREF_EMBEDDED_SERVER_KEY: &str = "desktop-embedded";
pub const UI_PREF_MAX_DIFF_OPS: usize = 50;

pub fn ui_pref_definition_keys() -> [&'static str; 14] {
    [
        UI_PREF_KEY_PINNED_SESSIONS,
        UI_PREF_KEY_PINNED_WORKSPACES,
        UI_PREF_KEY_PINNED_ORDER,
        UI_PREF_KEY_WORKSPACE_ORDER,
        UI_PREF_KEY_WORKSPACE_SORT,
        UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR,
        UI_PREF_KEY_HIDDEN_WORKSPACE_IDS,
        UI_PREF_KEY_COLLAPSED_WORKSPACES,
        UI_PREF_KEY_PINNED_COLLAPSED,
        UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED,
        UI_PREF_KEY_PINNED_SESSION_DISPLAY_MODE,
        UI_PREF_KEY_VIEW_MODE,
        UI_PREF_KEY_ONBOARDING_COMPLETED,
        UI_PREF_KEY_MODELS_RECENT_IDS,
    ]
}

// product ui-preferences merge kinds; unknown keys are scalar (TS default).
pub fn ui_pref_merge_kind(key: &str) -> &'static str {
    match key {
        UI_PREF_KEY_PINNED_SESSIONS
        | UI_PREF_KEY_PINNED_WORKSPACES
        | UI_PREF_KEY_HIDDEN_WORKSPACE_IDS
        | UI_PREF_KEY_COLLAPSED_WORKSPACES => "set",
        UI_PREF_KEY_PINNED_ORDER | UI_PREF_KEY_WORKSPACE_ORDER => "ordered",
        UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR => "map",
        UI_PREF_KEY_ONBOARDING_COMPLETED => "flag",
        _ => "scalar",
    }
}

pub fn ui_pref_same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

pub fn ui_pref_op_kind(op: &Value) -> &str {
    op.get("op").and_then(Value::as_str).unwrap_or("")
}

pub fn ui_pref_op_key(op: &Value) -> String {
    op.get("key")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

pub fn ui_pref_is_operation(value: &Value) -> bool {
    value.is_object()
        && value.get("op").is_some_and(Value::is_string)
        && value.get("key").is_some_and(Value::is_string)
}

// Port of applyUiPreferenceOp. Ok(None) means the key becomes absent;
// Err(()) is the TS {ok:false} type mismatch (callers skip / server 409s).
pub fn ui_pref_apply_op(current: Option<&Value>, op: &Value) -> Result<Option<Value>, ()> {
    match ui_pref_op_kind(op) {
        "set" => Ok(op.get("value").cloned()),
        "unset" => Ok(None),
        "add" | "remove" => {
            let value = op.get("value").cloned().unwrap_or(Value::Null);
            match current {
                None => Ok(if ui_pref_op_kind(op) == "add" {
                    Some(Value::Array(vec![value]))
                } else {
                    None
                }),
                Some(Value::Array(items)) => {
                    let present = items.iter().any(|item| ui_pref_same(Some(item), Some(&value)));
                    if ui_pref_op_kind(op) == "add" {
                        if present {
                            Ok(current.cloned())
                        } else {
                            let mut next = items.clone();
                            next.push(value);
                            Ok(Some(Value::Array(next)))
                        }
                    } else {
                        Ok(Some(Value::Array(
                            items
                                .iter()
                                .filter(|item| !ui_pref_same(Some(item), Some(&value)))
                                .cloned()
                                .collect(),
                        )))
                    }
                }
                Some(_) => Err(()),
            }
        }
        "set_field" | "unset_field" => {
            let field = op.get("field").and_then(Value::as_str).unwrap_or("").to_string();
            match current {
                Some(Value::Object(obj)) => {
                    let mut next = obj.clone();
                    if ui_pref_op_kind(op) == "set_field" {
                        let value = op.get("value").cloned().unwrap_or(Value::Null);
                        next.insert(field, value);
                    } else {
                        next.remove(&field);
                    }
                    Ok(Some(Value::Object(next)))
                }
                Some(_) => Err(()),
                None => {
                    if ui_pref_op_kind(op) == "set_field" {
                        let mut next = serde_json::Map::new();
                        next.insert(field, op.get("value").cloned().unwrap_or(Value::Null));
                        Ok(Some(Value::Object(next)))
                    } else {
                        Ok(None)
                    }
                }
            }
        }
        _ => Ok(current.cloned()),
    }
}

pub fn ui_pref_apply_locally(values: &mut serde_json::Map<String, Value>, ops: &[Value]) {
    for op in ops {
        let key = ui_pref_op_key(op);
        if key.is_empty() {
            continue;
        }
        if let Ok(next) = ui_pref_apply_op(values.get(&key), op) {
            match next {
                None => {
                    values.remove(&key);
                }
                Some(value) => {
                    values.insert(key, value);
                }
            }
        }
    }
}

pub fn ui_pref_set_diff_ops(key: &str, previous: &[Value], next: &[Value]) -> Vec<Value> {
    let mut ops = Vec::new();
    for item in previous {
        if !next.iter().any(|candidate| ui_pref_same(Some(candidate), Some(item))) {
            ops.push(json!({ "op": "remove", "key": key, "value": item }));
        }
    }
    for item in next {
        if !previous.iter().any(|candidate| ui_pref_same(Some(candidate), Some(item))) {
            ops.push(json!({ "op": "add", "key": key, "value": item }));
        }
    }
    ops
}

pub fn ui_pref_map_diff_ops(
    key: &str,
    previous: &serde_json::Map<String, Value>,
    next: &serde_json::Map<String, Value>,
) -> Vec<Value> {
    let mut ops = Vec::new();
    for field in previous.keys() {
        if !next.contains_key(field) {
            ops.push(json!({ "op": "unset_field", "key": key, "field": field }));
        }
    }
    for (field, value) in next {
        if !ui_pref_same(previous.get(field), Some(value)) {
            ops.push(json!({ "op": "set_field", "key": key, "field": field, "value": value }));
        }
    }
    ops
}

// Port of uiPreferenceWriteOps (uiPreferences.ts:93). next=None is TS
// `undefined` (unset); previous=None is an absent key.
pub fn ui_pref_write_ops(key: &str, previous: Option<&Value>, next: Option<&Value>) -> Vec<Value> {
    if ui_pref_same(previous, next) {
        return Vec::new();
    }
    let Some(next_value) = next else {
        return vec![json!({ "op": "unset", "key": key })];
    };
    let merge = ui_pref_merge_kind(key);
    let owned_base: Option<Value> = match previous {
        Some(value) => Some(value.clone()),
        None => match merge {
            "set" => Some(Value::Array(Vec::new())),
            "map" => Some(Value::Object(serde_json::Map::new())),
            _ => None,
        },
    };
    let base_ref = owned_base.as_ref().or(previous);
    let diff: Option<Vec<Value>> = match (merge, base_ref) {
        ("set", Some(Value::Array(base_items))) => match next_value {
            Value::Array(next_items) => Some(ui_pref_set_diff_ops(key, base_items, next_items)),
            _ => None,
        },
        ("map", Some(Value::Object(base_obj))) => match next_value {
            Value::Object(next_obj) => Some(ui_pref_map_diff_ops(key, base_obj, next_obj)),
            _ => None,
        },
        _ => None,
    };
    let Some(diff) = diff.filter(|ops| ops.len() <= UI_PREF_MAX_DIFF_OPS) else {
        return vec![json!({ "op": "set", "key": key, "value": next_value })];
    };
    if merge != "set" {
        return diff;
    }
    let mut applied = serde_json::Map::new();
    if let Some(base) = base_ref {
        applied.insert(key.to_string(), base.clone());
    }
    ui_pref_apply_locally(&mut applied, &diff);
    if ui_pref_same(applied.get(key), Some(next_value)) {
        diff
    } else {
        vec![json!({ "op": "set", "key": key, "value": next_value })]
    }
}

pub fn ui_pref_new_client_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mixed = nanos ^ ((std::process::id() as u64) << 32) ^ 0x9e37_79b9_7f4a_7c15;
    format!("rust-desktop-{mixed:016x}")
}

pub fn ui_pref_sync_path() -> PathBuf {
    kimi_home().join("desktop-ui-pref-sync.json")
}

pub fn ui_pref_load_file() -> Value {
    match std::fs::read_to_string(ui_pref_sync_path()) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({})),
        Err(_) => json!({}),
    }
}

// TS desktop: embedded backends share one constant key, remote origins use
// the origin string (apps/desktop/src/renderer/api/config.ts:50). The Rust
// backend address is a loopback port that changes per launch, so loopback
// always maps to the embedded key.
pub fn ui_pref_server_key_for(addr: &str) -> String {
    let bare = addr
        .strip_prefix("http://")
        .or_else(|| addr.strip_prefix("https://"))
        .unwrap_or(addr)
        .trim()
        .trim_end_matches('/');
    let host = bare
        .rsplit_once(':')
        .map(|(h, _)| h)
        .unwrap_or(bare);
    let host = host.trim_matches(['[', ']']);
    if host.is_empty() || host == "127.0.0.1" || host == "localhost" || host == "::1" {
        UI_PREF_EMBEDDED_SERVER_KEY.to_string()
    } else {
        bare.to_string()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UiPrefEventOutcome {
    Applied,
    Ignored,
    Behind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UiPrefErrKind {
    NotFound,
    Unreachable,
    Other,
}

pub fn ui_pref_err_kind(code: i64, msg: &str) -> UiPrefErrKind {
    if code == 404 {
        UiPrefErrKind::NotFound
    } else if code == 0
        && (msg.starts_with("connect ") || msg.starts_with("read:") || msg.starts_with("write:"))
    {
        UiPrefErrKind::Unreachable
    } else {
        UiPrefErrKind::Other
    }
}

pub enum UiPrefLoadOutcome {
    Snapshot {
        revision: i64,
        values: serde_json::Map<String, Value>,
        imported_now: bool,
    },
    NotFound,
    Unreachable,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct UiPrefSync {
    pub server_key: String,
    pub client_id: String,
    pub server_mode: bool,
    pub revision: Option<i64>,
    pub values: serde_json::Map<String, Value>,
    pub queued: Vec<Value>,
    pub unconfirmed: Vec<Value>,
    pub inflight: std::collections::HashMap<String, i64>,
    pub skipped: std::collections::HashMap<String, i64>,
    pub imported: bool,
    pub persist: bool,
}

pub fn ui_pref_remove_ops_multiset(list: &mut Vec<Value>, to_remove: &[Value]) {
    for target in to_remove {
        if let Some(pos) = list.iter().position(|op| op == target) {
            list.remove(pos);
        }
    }
}

impl UiPrefSync {
    // Port of UiPreferencesState.bind: revision/inflight reset, mode from
    // cache presence, queue seeded from the persisted outbox.
    pub fn bind(server_key: String) -> Self {
        let file = ui_pref_load_file();
        let mut client_id = file
            .get("client_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(ui_pref_new_client_id);
        let generated = !file
            .get("client_id")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        let slot = file
            .get("servers")
            .and_then(|servers| servers.get(&server_key))
            .cloned()
            .unwrap_or_else(|| json!({}));
        let cache = slot
            .get("values")
            .and_then(Value::as_object)
            .cloned();
        let outbox: Vec<Value> = slot
            .get("outbox")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter(|op| ui_pref_is_operation(op)).cloned().collect())
            .unwrap_or_default();
        let imported = slot.get("imported").and_then(Value::as_bool).unwrap_or(false);
        let server_mode = cache.is_some();
        let unconfirmed = if server_mode { outbox } else { Vec::new() };
        let sync = UiPrefSync {
            server_key,
            client_id: std::mem::take(&mut client_id),
            server_mode,
            revision: None,
            values: cache.unwrap_or_default(),
            queued: unconfirmed.clone(),
            unconfirmed,
            inflight: std::collections::HashMap::new(),
            skipped: std::collections::HashMap::new(),
            imported,
            persist: true,
        };
        if generated {
            sync.save_persisted();
        }
        sync
    }

    pub fn save_persisted(&self) {
        if !self.persist {
            return;
        }
        let mut root = ui_pref_load_file();
        let root_obj = match root.as_object_mut() {
            Some(obj) => obj,
            None => return,
        };
        root_obj.insert("client_id".to_string(), json!(self.client_id));
        let servers = root_obj
            .entry("servers".to_string())
            .or_insert_with(|| json!({}));
        if let Some(servers_obj) = servers.as_object_mut() {
            let cache = if self.server_mode {
                Value::Object(self.values.clone())
            } else {
                Value::Null
            };
            servers_obj.insert(
                self.server_key.clone(),
                json!({
                    "values": cache,
                    "outbox": self.unconfirmed,
                    "imported": self.imported,
                }),
            );
        }
        let _ = write_json_atomic(&ui_pref_sync_path(), &root);
    }

    pub fn mark_imported(&mut self) {
        self.imported = true;
        self.save_persisted();
    }

    pub fn value(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    pub fn has_queued(&self) -> bool {
        !self.queued.is_empty()
    }

    pub fn is_pending(&self, key: &str) -> bool {
        self.inflight.get(key).copied().unwrap_or(0) > 0
            || self.queued.iter().any(|op| ui_pref_op_key(op) == key)
    }

    // Port of UiPreferencesState.write.
    pub fn write(&mut self, key: &str, next: Option<Value>) -> bool {
        if !self.server_mode {
            return false;
        }
        let previous = self.values.get(key).cloned();
        let ops = ui_pref_write_ops(key, previous.as_ref(), next.as_ref());
        if ops.is_empty() {
            return true;
        }
        if ops
            .iter()
            .any(|op| matches!(ui_pref_op_kind(op), "set" | "unset"))
        {
            let superseded: Vec<Value> = self
                .queued
                .iter()
                .filter(|op| ui_pref_op_key(op) == key)
                .cloned()
                .collect();
            ui_pref_remove_ops_multiset(&mut self.queued, &superseded);
            ui_pref_remove_ops_multiset(&mut self.unconfirmed, &superseded);
        }
        self.queued.extend(ops.iter().cloned());
        self.unconfirmed.extend(ops.iter().cloned());
        self.save_persisted();
        let mut values = self.values.clone();
        ui_pref_apply_locally(&mut values, &ops);
        self.replace(values, false);
        true
    }

    pub fn take_queued(&mut self) -> Vec<Value> {
        let ops = std::mem::take(&mut self.queued);
        for op in &ops {
            *self.inflight.entry(ui_pref_op_key(op)).or_insert(0) += 1;
        }
        ops
    }

    pub fn release(&mut self, ops: &[Value]) {
        for op in ops {
            let key = ui_pref_op_key(op);
            match self.inflight.get(&key).copied().unwrap_or(0) - 1 {
                count if count > 0 => {
                    self.inflight.insert(key, count);
                }
                _ => {
                    self.inflight.remove(&key);
                }
            }
        }
    }

    // Port of UiPreferencesState.settle. Returns (need_refresh, changed_keys).
    pub fn settle(
        &mut self,
        ops: &[Value],
        result: Option<(i64, serde_json::Map<String, Value>)>,
    ) -> (bool, Vec<String>) {
        self.release(ops);
        ui_pref_remove_ops_multiset(&mut self.unconfirmed, ops);
        self.save_persisted();
        let Some((result_revision, changed)) = result else {
            return (false, Vec::new());
        };
        let mut values = self.values.clone();
        for (key, value) in &changed {
            if self.is_pending(key) {
                continue;
            }
            if self.skipped.get(key).copied().unwrap_or(-1) > result_revision {
                continue;
            }
            self.skipped.remove(key);
            if value.is_null() {
                values.remove(key);
            } else {
                values.insert(key.clone(), value.clone());
            }
        }
        let changed_keys = self.replace(values, false);
        let stale: Vec<String> = self
            .skipped
            .keys()
            .filter(|key| !self.is_pending(key))
            .cloned()
            .collect();
        for key in &stale {
            self.skipped.remove(key);
        }
        (!stale.is_empty(), changed_keys)
    }

    pub fn requeue(&mut self, ops: &[Value]) {
        self.release(ops);
        let mut queued = ops.to_vec();
        queued.extend(self.queued.iter().cloned());
        self.queued = queued;
    }

    pub fn apply_snapshot(
        &mut self,
        revision: i64,
        snapshot_values: serde_json::Map<String, Value>,
    ) -> Vec<String> {
        self.server_mode = true;
        self.revision = Some(revision);
        self.skipped.clear();
        let mut values = snapshot_values;
        let queued = self.queued.clone();
        ui_pref_apply_locally(&mut values, &queued);
        self.replace(values, true)
    }

    pub fn apply_event(
        &mut self,
        revision: i64,
        changed: &serde_json::Map<String, Value>,
    ) -> (UiPrefEventOutcome, Vec<String>) {
        let Some(known) = self.revision else {
            return (UiPrefEventOutcome::Ignored, Vec::new());
        };
        if !self.server_mode || revision == known {
            return (UiPrefEventOutcome::Ignored, Vec::new());
        }
        if revision < known {
            return (UiPrefEventOutcome::Behind, Vec::new());
        }
        self.revision = Some(revision);
        let mut values = self.values.clone();
        for (key, value) in changed {
            if self.is_pending(key) {
                let entry = self.skipped.entry(key.clone()).or_insert(-1);
                *entry = (*entry).max(revision);
                continue;
            }
            if value.is_null() {
                values.remove(key);
            } else {
                values.insert(key.clone(), value.clone());
            }
        }
        let changed_keys = self.replace(values, false);
        (UiPrefEventOutcome::Applied, changed_keys)
    }

    pub fn fall_back_to_local(&mut self) -> Vec<String> {
        let mut keys: Vec<String> = self.values.keys().cloned().collect();
        for def in ui_pref_definition_keys() {
            if !keys.iter().any(|k| k == def) {
                keys.push(def.to_string());
            }
        }
        self.server_mode = false;
        self.revision = None;
        self.queued.clear();
        self.unconfirmed.clear();
        self.inflight.clear();
        self.values = serde_json::Map::new();
        self.save_persisted();
        keys
    }

    pub fn replace(&mut self, values: serde_json::Map<String, Value>, notify_all: bool) -> Vec<String> {
        let mut changed: Vec<String> = Vec::new();
        for key in self.values.keys().chain(values.keys()) {
            if !changed.iter().any(|k| k == key) {
                changed.push(key.clone());
            }
        }
        if notify_all {
            for def in ui_pref_definition_keys() {
                if !changed.iter().any(|k| k == def) {
                    changed.push(def.to_string());
                }
            }
        } else {
            changed.retain(|key| !ui_pref_same(self.values.get(key), values.get(key)));
        }
        self.values = values;
        if self.server_mode {
            self.save_persisted();
        }
        changed
    }
}

pub fn ui_pref_snapshot_of(data: &Value) -> (i64, serde_json::Map<String, Value>) {
    let revision = data.get("revision").and_then(Value::as_i64).unwrap_or(0);
    let values = data
        .get("values")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    (revision, values)
}

pub fn ui_pref_load_error(code: i64, msg: &str) -> UiPrefLoadOutcome {
    match ui_pref_err_kind(code, msg) {
        UiPrefErrKind::NotFound => UiPrefLoadOutcome::NotFound,
        UiPrefErrKind::Unreachable => UiPrefLoadOutcome::Unreachable,
        UiPrefErrKind::Other => UiPrefLoadOutcome::Failed(detailed_error_string(code, msg)),
    }
}

// Port of fetchSnapshot in packages/app-client/src/stores/uiPreferences.ts:
// GET, then (unless already imported at a positive revision) import the
// legacy local values when non-empty, then GET again.
pub fn ui_pref_fetch_snapshot(
    http: &Http,
    legacy: &Value,
    already_imported: bool,
    client_id: &str,
) -> UiPrefLoadOutcome {
    let data = match http.request_detailed("GET", "/api/v1/ui-preferences", None) {
        Ok(data) => data,
        Err((code, msg, _)) => return ui_pref_load_error(code, &msg),
    };
    let (revision, values) = ui_pref_snapshot_of(&data);
    if already_imported && revision > 0 {
        return UiPrefLoadOutcome::Snapshot {
            revision,
            values,
            imported_now: false,
        };
    }
    let legacy_empty = legacy.as_object().is_none_or(|obj| obj.is_empty());
    if legacy_empty {
        return UiPrefLoadOutcome::Snapshot {
            revision,
            values,
            imported_now: true,
        };
    }
    if let Err((code, msg, _)) = http.request_detailed(
        "POST",
        "/api/v1/ui-preferences:import",
        Some(json!({ "values": legacy, "client_id": client_id })),
    ) {
        return ui_pref_load_error(code, &msg);
    }
    match http.request_detailed("GET", "/api/v1/ui-preferences", None) {
        Ok(data) => {
            let (revision, values) = ui_pref_snapshot_of(&data);
            UiPrefLoadOutcome::Snapshot {
                revision,
                values,
                imported_now: true,
            }
        }
        Err((code, msg, _)) => ui_pref_load_error(code, &msg),
    }
}

pub fn ui_pref_legacy_values_for(
    pinned: &[String], collapsed: &[String], section_collapsed: bool,
    flat: bool, onboarded: bool, recent_models: &[String],
) -> Value {
    json!({
        UI_PREF_KEY_PINNED_SESSIONS: pinned,
        UI_PREF_KEY_COLLAPSED_WORKSPACES: collapsed,
        UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED: section_collapsed,
        UI_PREF_KEY_VIEW_MODE: if flat { "flat" } else { "grouped" },
        UI_PREF_KEY_ONBOARDING_COMPLETED: onboarded,
        UI_PREF_KEY_MODELS_RECENT_IDS: recent_models,
    })
}

#[cfg(test)]
mod ui_pref_tests {
    use super::*;
    use serde_json::json;

    pub fn test_sync() -> UiPrefSync {
        UiPrefSync {
            server_key: "test-server".to_string(),
            client_id: "test-client".to_string(),
            server_mode: true,
            revision: Some(0),
            values: serde_json::Map::new(),
            queued: Vec::new(),
            unconfirmed: Vec::new(),
            inflight: std::collections::HashMap::new(),
            skipped: std::collections::HashMap::new(),
            imported: false,
            persist: false,
        }
    }

    #[core::prelude::v1::test]
    pub fn set_diff_ops_round_trip() {
        let previous = json!(["a", "b"]);
        let next = json!(["b", "c"]);
        let ops = ui_pref_write_ops(
            UI_PREF_KEY_PINNED_SESSIONS,
            Some(&previous),
            Some(&next),
        );
        assert_eq!(ops.len(), 2);
        let mut values = serde_json::Map::new();
        values.insert(
            UI_PREF_KEY_PINNED_SESSIONS.to_string(),
            previous.clone(),
        );
        ui_pref_apply_locally(&mut values, &ops);
        assert_eq!(
            values.get(UI_PREF_KEY_PINNED_SESSIONS),
            Some(&json!(["b", "c"]))
        );
    }

    #[core::prelude::v1::test]
    fn legacy_model_history_is_imported_with_existing_ui_values() {
        let values = ui_pref_legacy_values_for(
            &["s1".into()], &["w1".into()], true, true, false,
            &["model-new".into(), "model-old".into()],
        );
        assert_eq!(values[UI_PREF_KEY_PINNED_SESSIONS], json!(["s1"]));
        assert_eq!(values[UI_PREF_KEY_COLLAPSED_WORKSPACES], json!(["w1"]));
        assert_eq!(values[UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED], true);
        assert_eq!(values[UI_PREF_KEY_VIEW_MODE], "flat");
        assert_eq!(values[UI_PREF_KEY_ONBOARDING_COMPLETED], false);
        assert_eq!(values[UI_PREF_KEY_MODELS_RECENT_IDS], json!(["model-new", "model-old"]));
        let mut sync = test_sync();
        sync.apply_snapshot(1, values.as_object().unwrap().clone());
        assert_eq!(sync.value(UI_PREF_KEY_MODELS_RECENT_IDS), Some(&json!(["model-new", "model-old"])));
        assert!(ui_pref_definition_keys().contains(&UI_PREF_KEY_MODELS_RECENT_IDS));
    }

    #[core::prelude::v1::test]
    fn empty_legacy_model_history_is_an_empty_array() {
        let values = ui_pref_legacy_values_for(&[], &[], false, false, true, &[]);
        assert_eq!(values[UI_PREF_KEY_MODELS_RECENT_IDS], json!([]));
        assert_eq!(values[UI_PREF_KEY_VIEW_MODE], "grouped");
        assert_eq!(values[UI_PREF_KEY_ONBOARDING_COMPLETED], true);
    }

    #[core::prelude::v1::test]
    pub fn scalar_and_unset_ops() {
        let previous = json!("manual");
        assert_eq!(
            ui_pref_write_ops(UI_PREF_KEY_WORKSPACE_SORT, Some(&previous), Some(&json!("recent"))),
            vec![json!({ "op": "set", "key": UI_PREF_KEY_WORKSPACE_SORT, "value": "recent" })]
        );
        assert_eq!(
            ui_pref_write_ops(UI_PREF_KEY_WORKSPACE_SORT, Some(&previous), None),
            vec![json!({ "op": "unset", "key": UI_PREF_KEY_WORKSPACE_SORT })]
        );
        assert!(ui_pref_write_ops(
            UI_PREF_KEY_WORKSPACE_SORT,
            Some(&previous),
            Some(&previous)
        )
        .is_empty());
    }

    #[core::prelude::v1::test]
    pub fn map_diff_ops() {
        let previous = json!({ "a": 1, "b": 2 });
        let next = json!({ "a": 1 });
        let ops = ui_pref_write_ops(
            UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR,
            Some(&previous),
            Some(&next),
        );
        assert_eq!(
            ops,
            vec![json!({ "op": "unset_field", "key": UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR, "field": "b" })]
        );
    }

    #[core::prelude::v1::test]
    pub fn write_settle_round_trip() {
        let mut sync = test_sync();
        assert!(sync.write(UI_PREF_KEY_PINNED_SESSIONS, Some(json!(["s1"]))));
        assert!(sync.has_queued());
        assert_eq!(sync.value(UI_PREF_KEY_PINNED_SESSIONS), Some(&json!(["s1"])));
        let ops = sync.take_queued();
        let mut changed = serde_json::Map::new();
        changed.insert(
            UI_PREF_KEY_PINNED_SESSIONS.to_string(),
            json!(["s1"]),
        );
        let (need_refresh, _) = sync.settle(&ops, Some((1, changed)));
        assert!(!need_refresh);
        assert!(sync.unconfirmed.is_empty());
        assert!(!sync.has_queued());
    }

    #[core::prelude::v1::test]
    pub fn event_outcomes_and_pending_skip() {
        let mut sync = test_sync();
        sync.revision = Some(5);
        let mut changed = serde_json::Map::new();
        changed.insert(UI_PREF_KEY_VIEW_MODE.to_string(), json!("flat"));
        let (outcome, _) = sync.apply_event(3, &changed);
        assert_eq!(outcome, UiPrefEventOutcome::Behind);
        let (outcome, _) = sync.apply_event(5, &changed);
        assert_eq!(outcome, UiPrefEventOutcome::Ignored);
        let (outcome, _) = sync.apply_event(6, &changed);
        assert_eq!(outcome, UiPrefEventOutcome::Applied);
        assert_eq!(sync.value(UI_PREF_KEY_VIEW_MODE), Some(&json!("flat")));
        // A pending key is skipped by events and remembered for settle.
        assert!(sync.write(UI_PREF_KEY_VIEW_MODE, Some(json!("grouped"))));
        let _ops = sync.take_queued();
        let mut remote = serde_json::Map::new();
        remote.insert(UI_PREF_KEY_VIEW_MODE.to_string(), json!("flat"));
        let (outcome, _) = sync.apply_event(7, &remote);
        assert_eq!(outcome, UiPrefEventOutcome::Applied);
        assert_eq!(sync.value(UI_PREF_KEY_VIEW_MODE), Some(&json!("grouped")));
        assert_eq!(sync.skipped.get(UI_PREF_KEY_VIEW_MODE), Some(&7));
    }

    #[core::prelude::v1::test]
    pub fn snapshot_reapplies_queued() {
        let mut sync = test_sync();
        assert!(sync.write(UI_PREF_KEY_VIEW_MODE, Some(json!("flat"))));
        let snap = serde_json::Map::new();
        sync.apply_snapshot(2, snap);
        assert_eq!(sync.revision, Some(2));
        assert_eq!(sync.value(UI_PREF_KEY_VIEW_MODE), Some(&json!("flat")));
    }
}

use crate::prelude::*;
impl Desktop {

    // --- uiPreferences sync wiring -------------------------------------
    // followUiPreferences analogue: server-side changes land in
    // ui_pref_apply_keys; local mutations go through ui_pref_write /
    // ui_pref_note_* into the outbox. Keys without a Rust field are kept
    // in UiPrefSync.values only (see the ownership rule on UiPrefSync).

    pub fn ui_pref_group_key(session: &SessionRow) -> String {
        let key = if session.workspace_root.is_empty() {
            session.cwd.clone()
        } else {
            session.workspace_root.clone()
        };
        crate::prelude::normalize_ws_key(&key)
    }

    pub fn ui_pref_group_key_for_workspace_id(&self, workspace_id: &str) -> Option<String> {
        self.sessions
            .iter()
            .find(|s| s.workspace_id == workspace_id)
            .map(Self::ui_pref_group_key)
    }

    // Server collapsed_workspaces holds workspace ids; the local
    // collapsed_groups set holds normalized group keys. Translate both
    // ways through the loaded sessions (unknown ids stay server-side only).
    pub fn ui_pref_collapsed_ids(&self) -> Vec<String> {
        let mut by_group: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        for s in &self.sessions {
            if !s.workspace_id.is_empty() {
                by_group
                    .entry(Self::ui_pref_group_key(s))
                    .or_insert_with(|| s.workspace_id.clone());
            }
        }
        let mut ids: Vec<String> = self
            .collapsed_groups
            .iter()
            .filter_map(|group| by_group.get(group).cloned())
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }

    // Legacy values eligible for the one-time importUiPreferences call:
    // exactly the PREF-bound keys the Rust UI owns (storage.ts PREF table
    // minus keys with no Rust field).
    pub fn ui_pref_legacy_values(&self) -> Value {
        ui_pref_legacy_values_for(
            &self.pinned, &self.ui_pref_collapsed_ids(), self.sessions_section_collapsed,
            self.list_mode_flat, self.onboarded, &self.model_recent_ids,
        )
    }

    // Export surface: the full synced values map (server keys verbatim).
    pub fn ui_pref_export_values(&self) -> Value {
        Value::Object(self.ui_pref.values.clone())
    }

    pub fn ui_pref_write(&mut self, key: &str, next: Option<Value>) {
        if self.ui_pref.write(key, next) {
            self.ui_pref_flush();
        }
    }

    pub fn ui_pref_flush(&mut self) {
        if self.ui_pref_patch_inflight
            || self.ui_pref_loading
            || !self.ui_pref.server_mode
            || !self.ui_pref.has_queued()
        {
            return;
        }
        let ops = self.ui_pref.take_queued();
        self.ui_pref_patch_inflight = true;
        if self.cmd_tx
            .send(UiCmd::UiPrefFlush {
                ops: ops.clone(),
                client_id: self.ui_pref.client_id.clone(),
            })
            .is_err()
        {
            self.ui_pref_patch_inflight = false;
            self.ui_pref.requeue(&ops);
        }
    }

    pub fn ui_pref_refresh(&mut self, cx: &mut Context<Self>) {
        if self.ui_pref_loading {
            return;
        }
        self.ui_pref_loading = true;
        let sent = self.cmd_tx.send(UiCmd::UiPrefRefresh {
            legacy: self.ui_pref_legacy_values(),
            imported: self.ui_pref.imported,
            client_id: self.ui_pref.client_id.clone(),
        });
        if sent.is_err() {
            self.ui_pref_loading = false;
            return;
        }
        cx.notify();
    }

    pub fn ui_pref_on_loaded(&mut self, outcome: UiPrefLoadOutcome, cx: &mut Context<Self>) {
        self.ui_pref_loading = false;
        let buffered = std::mem::take(&mut self.ui_pref_buffered);
        match outcome {
            UiPrefLoadOutcome::Snapshot {
                revision,
                values,
                imported_now,
            } => {
                if imported_now && !self.ui_pref.imported {
                    self.ui_pref.mark_imported();
                }
                let changed = self.ui_pref.apply_snapshot(revision, values);
                self.ui_pref_apply_keys(&changed);
                for (event_revision, event_changed) in buffered {
                    let changed_map = event_changed;
                    let (event_outcome, event_keys) =
                        self.ui_pref.apply_event(event_revision, &changed_map);
                    if event_outcome == UiPrefEventOutcome::Applied {
                        self.ui_pref_apply_keys(&event_keys);
                    }
                }
            }
            UiPrefLoadOutcome::NotFound => {
                let keys = self.ui_pref.fall_back_to_local();
                self.ui_pref_apply_keys(&keys);
            }
            UiPrefLoadOutcome::Unreachable => {}
            UiPrefLoadOutcome::Failed(message) => {
                self.push_operation_failure(
                    "loadUiPreferences",
                    &message,
                    None,
                    None,
                    None,
                );
            }
        }
        if self.ui_pref.has_queued() {
            self.ui_pref_flush();
        }
        cx.notify();
    }

    pub fn ui_pref_on_patch_done(
        &mut self,
        ops: Vec<Value>,
        result: Result<Value, (i64, String, Value)>,
        cx: &mut Context<Self>,
    ) {
        self.ui_pref_patch_inflight = false;
        match result {
            Ok(data) => {
                let revision = data.get("revision").and_then(Value::as_i64).unwrap_or(0);
                let changed = data
                    .get("changed")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                let (need_refresh, changed_keys) =
                    self.ui_pref.settle(&ops, Some((revision, changed)));
                self.ui_pref_apply_keys(&changed_keys);
                if need_refresh {
                    self.ui_pref_refresh(cx);
                } else {
                    self.ui_pref_flush();
                }
            }
            Err((code, message, _)) => match ui_pref_err_kind(code, &message) {
                UiPrefErrKind::Unreachable => {
                    self.ui_pref.requeue(&ops);
                }
                UiPrefErrKind::NotFound => {
                    self.ui_pref.settle(&ops, None);
                    let keys = self.ui_pref.fall_back_to_local();
                    self.ui_pref_apply_keys(&keys);
                }
                UiPrefErrKind::Other => {
                    self.ui_pref.settle(&ops, None);
                    self.push_operation_failure(
                        "saveUiPreferences",
                        &detailed_error_string(code, &message),
                        None,
                        None,
                        None,
                    );
                    self.ui_pref_refresh(cx);
                }
            },
        }
        cx.notify();
    }

    pub fn ui_pref_apply_server_event(
        &mut self,
        revision: i64,
        changed: serde_json::Map<String, Value>,
        cx: &mut Context<Self>,
    ) {
        if self.ui_pref_loading {
            self.ui_pref_buffered
                .push((revision, changed));
            return;
        }
        let (outcome, keys) = self.ui_pref.apply_event(revision, &changed);
        match outcome {
            UiPrefEventOutcome::Applied => {
                self.ui_pref_apply_keys(&keys);
                cx.notify();
            }
            UiPrefEventOutcome::Behind => self.ui_pref_refresh(cx),
            UiPrefEventOutcome::Ignored => {}
        }
    }

    pub fn ui_pref_recompute_pinned(&mut self) {
        if let Some(order) = self
            .ui_pref
            .value(UI_PREF_KEY_PINNED_ORDER)
            .and_then(Value::as_array)
        {
            self.pinned = order
                .iter()
                .filter_map(|entry| {
                    entry
                        .as_str()
                        .and_then(|s| s.strip_prefix("session:"))
                        .map(|s| s.to_string())
                })
                .collect();
        } else if let Some(list) = self
            .ui_pref
            .value(UI_PREF_KEY_PINNED_SESSIONS)
            .and_then(Value::as_array)
        {
            self.pinned = list
                .iter()
                .filter_map(|entry| entry.as_str().map(|s| s.to_string()))
                .collect();
        }
    }

    pub fn ui_pref_apply_collapsed(&mut self) {
        self.collapsed_groups.clear();
        if let Some(ids) = self
            .ui_pref
            .value(UI_PREF_KEY_COLLAPSED_WORKSPACES)
            .and_then(Value::as_array)
        {
            for id in ids.iter().filter_map(Value::as_str) {
                if let Some(group_key) = self.ui_pref_group_key_for_workspace_id(id) {
                    self.collapsed_groups.insert(group_key);
                }
            }
        }
    }

    // Apply synced values to the local fields that own them. In local
    // mode the fields themselves are the legacy store and stay untouched
    // (storage.ts onChange guard).
    pub fn ui_pref_apply_keys(&mut self, keys: &[String]) {
        if !self.ui_pref.server_mode {
            return;
        }
        let mut dirty = false;
        for key in keys {
            match key.as_str() {
                UI_PREF_KEY_PINNED_SESSIONS
                | UI_PREF_KEY_PINNED_WORKSPACES
                | UI_PREF_KEY_PINNED_ORDER => {
                    self.ui_pref_recompute_pinned();
                    dirty = true;
                }
                UI_PREF_KEY_COLLAPSED_WORKSPACES => {
                    self.ui_pref_apply_collapsed();
                    dirty = true;
                }
                UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED => {
                    self.sessions_section_collapsed = self
                        .ui_pref
                        .value(UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED)
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    dirty = true;
                }
                UI_PREF_KEY_VIEW_MODE => {
                    self.list_mode_flat = self
                        .ui_pref
                        .value(UI_PREF_KEY_VIEW_MODE)
                        .and_then(Value::as_str)
                        == Some("flat");
                    dirty = true;
                }
                UI_PREF_KEY_ONBOARDING_COMPLETED => {
                    let done = self
                        .ui_pref
                        .value(UI_PREF_KEY_ONBOARDING_COMPLETED)
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if done != self.onboarded {
                        self.onboarded = done;
                        let mut state = crate::prelude::read_local_json("ui-state.json");
                        if let Some(obj) = state.as_object_mut() {
                            obj.insert("onboarded".to_string(), Value::Bool(done));
                        } else {
                            state = json!({ "onboarded": done });
                        }
                        let _ = write_json_atomic(
                            &kimi_home().join("ui-state.json"),
                            &state,
                        );
                    }
                    dirty = true;
                }
                _ => {}
            }
        }
        if dirty {
            self.save_ui_state();
        }
    }

    // Pinned writes keep both server keys consistent: pinned_sessions is
    // the exact session list; pinned_order is rewritten from the synced
    // value with this session's `session:<id>` entry toggled, so other
    // clients' `ws:` entries survive.
    pub fn ui_pref_note_pin(&mut self, id: &str) {
        let pinned_now = self.pinned.iter().any(|p| p == id);
        self.ui_pref_write(
            UI_PREF_KEY_PINNED_SESSIONS,
            Some(json!(self.pinned.clone())),
        );
        let entry = format!("session:{id}");
        let mut order: Vec<Value> = self
            .ui_pref
            .value(UI_PREF_KEY_PINNED_ORDER)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        order.retain(|value| value.as_str() != Some(entry.as_str()));
        if pinned_now {
            order.push(json!(entry));
        }
        self.ui_pref_write(UI_PREF_KEY_PINNED_ORDER, Some(Value::Array(order)));
    }

    pub fn ui_pref_note_collapsed(&mut self) {
        self.ui_pref_write(
            UI_PREF_KEY_COLLAPSED_WORKSPACES,
            Some(json!(self.ui_pref_collapsed_ids())),
        );
    }

    pub fn ui_pref_note_view_state(&mut self) {
        self.ui_pref_write(
            UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED,
            Some(json!(self.sessions_section_collapsed)),
        );
        self.ui_pref_write(
            UI_PREF_KEY_VIEW_MODE,
            Some(json!(if self.list_mode_flat {
                "flat"
            } else {
                "grouped"
            })),
        );
    }
}

pub fn read_json(raw: Option<&str>) -> Option<Value> {
    serde_json::from_str(raw?).ok()
}

pub fn read_cache(raw: Option<&str>) -> Option<serde_json::Map<String, Value>> {
    let parsed = read_json(raw)?;
    let obj = parsed.as_object()?;
    obj.get("values")?.as_object().cloned()
}

pub fn is_operation(value: &Value) -> bool {
    ui_pref_is_operation(value)
}

pub fn read_outbox(raw: Option<&str>) -> Vec<Value> {
    match read_json(raw) {
        Some(Value::Array(items)) => items.into_iter().filter(is_operation).collect(),
        _ => Vec::new(),
    }
}

pub fn apply_locally(values: &mut serde_json::Map<String, Value>, ops: &[Value]) {
    ui_pref_apply_locally(values, ops);
}

pub fn set_diff_ops(key: &str, previous: &[Value], next: &[Value]) -> Vec<Value> {
    ui_pref_set_diff_ops(key, previous, next)
}

pub fn map_diff_ops(
    key: &str,
    previous: &serde_json::Map<String, Value>,
    next: &serde_json::Map<String, Value>,
) -> Vec<Value> {
    ui_pref_map_diff_ops(key, previous, next)
}

pub fn ui_preference_write_ops(
    key: &str,
    previous: Option<&Value>,
    next: Option<&Value>,
) -> Vec<Value> {
    ui_pref_write_ops(key, previous, next)
}

pub fn follow_ui_preferences(watched: &[&str], changed: &[String]) -> bool {
    changed.iter().any(|k| watched.iter().any(|w| *w == k.as_str()))
}
