// Port of packages/app-core/src/lib/uiPreferences.ts.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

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

const UI_PREF_EMBEDDED_SERVER_KEY: &str = "desktop-embedded";

pub const UI_PREF_MAX_DIFF_OPS: usize = 50;

pub fn ui_pref_definition_keys() -> [&'static str; 13] {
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
    ]
}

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
    server_key: String,
    client_id: String,
    server_mode: bool,
    revision: Option<i64>,
    values: serde_json::Map<String, Value>,
    queued: Vec<Value>,
    unconfirmed: Vec<Value>,
    inflight: std::collections::HashMap<String, i64>,
    skipped: std::collections::HashMap<String, i64>,
    imported: bool,
    persist: bool,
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
    fn bind(server_key: String) -> Self {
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
        let mut sync = UiPrefSync {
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

    fn save_persisted(&self) {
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

    fn mark_imported(&mut self) {
        self.imported = true;
        self.save_persisted();
    }

    fn value(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    fn has_queued(&self) -> bool {
        !self.queued.is_empty()
    }

    fn is_pending(&self, key: &str) -> bool {
        self.inflight.get(key).copied().unwrap_or(0) > 0
            || self.queued.iter().any(|op| ui_pref_op_key(op) == key)
    }

    // Port of UiPreferencesState.write.
    fn write(&mut self, key: &str, next: Option<Value>) -> bool {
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

    fn take_queued(&mut self) -> Vec<Value> {
        let ops = std::mem::take(&mut self.queued);
        for op in &ops {
            *self.inflight.entry(ui_pref_op_key(op)).or_insert(0) += 1;
        }
        ops
    }

    fn release(&mut self, ops: &[Value]) {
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
    fn settle(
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

    fn requeue(&mut self, ops: &[Value]) {
        self.release(ops);
        let mut queued = ops.to_vec();
        queued.extend(self.queued.iter().cloned());
        self.queued = queued;
    }

    fn apply_snapshot(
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

    fn apply_event(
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

    fn fall_back_to_local(&mut self) -> Vec<String> {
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

    fn replace(&mut self, values: serde_json::Map<String, Value>, notify_all: bool) -> Vec<String> {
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
