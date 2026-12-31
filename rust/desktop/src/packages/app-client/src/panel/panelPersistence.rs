//! Port of `packages/app-client/src/panel/panelPersistence.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use super::panelRegistry::PanelTabType;

pub const TS_SOURCE: &str = "packages/app-client/src/panel/panelPersistence.ts";
pub const TS_LINES: usize = 228;

pub const TS_FUNCTIONS: &[&str] = &[
    "onPanelContextDestroyed",
    "onPanelBtwDestroyed",
    "removeStoredBtwTab",
    "destroyPanelBtwTab",
    "destroyPanelContext",
    "onPanelWorkspaceDestroyed",
    "panelContextsOfWorkspace",
    "destroyPanelWorkspace",
    "defaultPanelStorage",
    "readPanelSnapshot",
    "writePanelSnapshot",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("StoredPanelTab", "interface"),
    ("StoredPanelSnapshot", "interface"),
    ("PanelStorage", "type"),
    ("onPanelContextDestroyed", "function"),
    ("onPanelBtwDestroyed", "function"),
    ("removeStoredBtwTab", "function"),
    ("destroyPanelBtwTab", "function"),
    ("destroyPanelContext", "function"),
    ("onPanelWorkspaceDestroyed", "function"),
    ("panelContextsOfWorkspace", "function"),
    ("destroyPanelWorkspace", "function"),
    ("defaultPanelStorage", "function"),
    ("readPanelSnapshot", "function"),
    ("writePanelSnapshot", "function"),
];

pub const PREFIX: &str = "kimi-web.panel-tabs.v1:";
pub const GLOBAL_STORAGE_LIMIT: usize = 1024 * 1024;
pub const SNAPSHOT_COUNT_LIMIT: usize = 100;
pub const INLINE_CONTENT_LIMIT: usize = 64 * 1024;
pub const INLINE_SNAPSHOT_LIMIT: usize = 256 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoredPanelTab {
    pub r#type: PanelTabType,
    pub payload: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoredPanelSnapshot {
    pub workspace_id: Option<String>,
    pub tabs: Vec<StoredPanelTab>,
    pub active_index: Option<usize>,
    pub visible: bool,
    pub expanded: bool,
}

pub trait PanelStorage {
    fn length(&self) -> usize;
    fn key(&self, index: usize) -> Option<String>;
    fn get_item(&self, key: &str) -> Option<String>;
    fn set_item(&mut self, key: &str, value: &str) -> Result<(), String>;
    fn remove_item(&mut self, key: &str);
}

#[derive(Default)]
struct MemoryStorageState {
    entries: Vec<(String, String)>,
}

impl MemoryStorageState {
    fn find(&self, key: &str) -> Option<usize> {
        self.entries.iter().position(|(candidate, _)| candidate == key)
    }
}

/// Process-local stand-in for the browser `window.localStorage` used by the renderer.
#[derive(Clone, Default)]
pub struct MemoryPanelStorage {
    state: Arc<Mutex<MemoryStorageState>>,
}

impl MemoryPanelStorage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&self) {
        self.state.lock().unwrap().entries.clear();
    }
}

impl PanelStorage for MemoryPanelStorage {
    fn length(&self) -> usize {
        self.state.lock().unwrap().entries.len()
    }

    fn key(&self, index: usize) -> Option<String> {
        self.state.lock().unwrap().entries.get(index).map(|(key, _)| key.clone())
    }

    fn get_item(&self, key: &str) -> Option<String> {
        let state = self.state.lock().unwrap();
        state.find(key).map(|index| state.entries[index].1.clone())
    }

    fn set_item(&mut self, key: &str, value: &str) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        if let Some(index) = state.find(key) {
            state.entries[index].1 = value.to_string();
        } else {
            state.entries.push((key.to_string(), value.to_string()));
        }
        Ok(())
    }

    fn remove_item(&mut self, key: &str) {
        let mut state = self.state.lock().unwrap();
        if let Some(index) = state.find(key) {
            state.entries.remove(index);
        }
    }
}

#[cfg(test)]
static DEFAULT_STORAGE: LazyLock<MemoryPanelStorage> = LazyLock::new(MemoryPanelStorage::new);

#[derive(Clone)]
pub struct DesktopPanelStorage(crate::packages::app_core::src::lib::safe_storage::DesktopStringStorage);

impl DesktopPanelStorage {
    pub fn new(storage: crate::packages::app_core::src::lib::safe_storage::DesktopStringStorage) -> Self { Self(storage) }
    fn entries(&self) -> Vec<(String, String)> {
        match self.0.entries() { Ok(entries) => entries, Err(error) => { self.0.record_error(error); Vec::new() } }
    }
}

impl PanelStorage for DesktopPanelStorage {
    fn length(&self) -> usize { self.entries().len() }
    fn key(&self, index: usize) -> Option<String> { self.entries().get(index).map(|(key, _)| key.clone()) }
    fn get_item(&self, key: &str) -> Option<String> {
        match self.0.get_string(key) { Ok(value) => value, Err(error) => { self.0.record_error(error); None } }
    }
    fn set_item(&mut self, key: &str, value: &str) -> Result<(), String> { self.0.set_string(key, Some(value)) }
    fn remove_item(&mut self, key: &str) { if let Err(error) = self.0.set_string(key, None) { self.0.record_error(error); } }
}

pub fn default_panel_storage() -> Option<Box<dyn PanelStorage>> {
    #[cfg(test)]
    { Some(Box::new(DEFAULT_STORAGE.clone())) }
    #[cfg(not(test))]
    { Some(Box::new(DesktopPanelStorage::new(crate::packages::app_core::src::lib::safe_storage::DesktopStringStorage::shared()))) }
}

#[cfg(test)]
pub fn reset_default_panel_storage_for_tests() {
    DEFAULT_STORAGE.clear();
}

static NEXT_LISTENER_ID: AtomicU64 = AtomicU64::new(1);

type ContextListener = Arc<dyn Fn(&str) + Send + Sync>;
type BtwListener = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;
type WorkspaceListener = Arc<dyn Fn(&str) + Send + Sync>;

static DESTROYED_LISTENERS: LazyLock<Mutex<Vec<(u64, ContextListener)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
static BTW_DESTROYED_LISTENERS: LazyLock<Mutex<Vec<(u64, BtwListener)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
static WORKSPACE_DESTROYED_LISTENERS: LazyLock<Mutex<Vec<(u64, WorkspaceListener)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListenerKind {
    Context,
    Btw,
    Workspace,
}

/// Unsubscribe handle; dropping it removes the listener (TS returns `() => void`).
pub struct PanelSubscription {
    id: u64,
    kind: ListenerKind,
}

impl PanelSubscription {
    pub fn unsubscribe(self) {}
}

impl Drop for PanelSubscription {
    fn drop(&mut self) {
        match self.kind {
            ListenerKind::Context => {
                DESTROYED_LISTENERS.lock().unwrap().retain(|(id, _)| *id != self.id);
            }
            ListenerKind::Btw => {
                BTW_DESTROYED_LISTENERS.lock().unwrap().retain(|(id, _)| *id != self.id);
            }
            ListenerKind::Workspace => {
                WORKSPACE_DESTROYED_LISTENERS.lock().unwrap().retain(|(id, _)| *id != self.id);
            }
        }
    }
}

pub fn on_panel_context_destroyed<F>(listener: F) -> PanelSubscription
where
    F: Fn(&str) + Send + Sync + 'static,
{
    let id = NEXT_LISTENER_ID.fetch_add(1, Ordering::Relaxed);
    DESTROYED_LISTENERS.lock().unwrap().push((id, Arc::new(listener)));
    PanelSubscription { id, kind: ListenerKind::Context }
}

pub fn on_panel_btw_destroyed<F>(listener: F) -> PanelSubscription
where
    F: Fn(&str, &str) -> bool + Send + Sync + 'static,
{
    let id = NEXT_LISTENER_ID.fetch_add(1, Ordering::Relaxed);
    BTW_DESTROYED_LISTENERS.lock().unwrap().push((id, Arc::new(listener)));
    PanelSubscription { id, kind: ListenerKind::Btw }
}

pub fn on_panel_workspace_destroyed<F>(listener: F) -> PanelSubscription
where
    F: Fn(&str) + Send + Sync + 'static,
{
    let id = NEXT_LISTENER_ID.fetch_add(1, Ordering::Relaxed);
    WORKSPACE_DESTROYED_LISTENERS.lock().unwrap().push((id, Arc::new(listener)));
    PanelSubscription { id, kind: ListenerKind::Workspace }
}

fn is_plain_object(value: &Value) -> bool {
    value.is_object()
}

fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.as_object().and_then(|record| record.get(key))
}

fn is_string_field(value: &Value, key: &str) -> bool {
    field(value, key).is_some_and(Value::is_string)
}

fn absent_or<'a>(value: &'a Value, key: &str, predicate: impl Fn(&Value) -> bool) -> bool {
    match value.as_object().and_then(|record| record.get(key)) {
        None => true,
        Some(found) => predicate(found),
    }
}

fn is_safe_integer(value: &Value) -> bool {
    value
        .as_f64()
        .is_some_and(|number| number.is_finite() && number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_991.0)
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn payload_of(tab_type: PanelTabType, value: &Value) -> Option<Value> {
    if !is_plain_object(value) {
        return None;
    }
    let string = |key: &str| field(value, key).is_some_and(Value::is_string);
    match tab_type {
        PanelTabType::Diff | PanelTabType::Files | PanelTabType::Inspector | PanelTabType::Context => {
            Some(json!({}))
        }
        PanelTabType::Browser => {
            let Some(browser_id) = field(value, "browserId").and_then(Value::as_str) else {
                return None;
            };
            let len = browser_id.len();
            if !(1..=128).contains(&len)
                || !browser_id
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '-'))
            {
                return None;
            }
            let mut out = Map::new();
            out.insert("browserId".into(), json!(browser_id));
            if let Some(title) = field(value, "title").and_then(Value::as_str) {
                out.insert("title".into(), json!(slice_utf16_prefix(title, 512)));
            }
            if let Some(custom_title) = field(value, "customTitle").and_then(Value::as_str) {
                out.insert("customTitle".into(), json!(slice_utf16_prefix(custom_title, 512)));
            }
            Some(Value::Object(out))
        }
        PanelTabType::File => {
            let ok = string("path")
                && absent_or(value, "content", |v| v.is_string())
                && absent_or(value, "line", is_safe_integer);
            if ok { Some(value.clone()) } else { None }
        }
        PanelTabType::Agent => {
            if string("sessionId") && string("subagentId") {
                Some(value.clone())
            } else {
                None
            }
        }
        PanelTabType::Btw => {
            let seq_ok = field(value, "seq")
                .filter(|seq| is_safe_integer(seq) && seq.as_f64().unwrap_or(0.0) > 0.0)
                .is_some();
            if string("parentId") && string("agentId") && seq_ok {
                Some(value.clone())
            } else {
                None
            }
        }
        PanelTabType::Compaction => {
            if string("turnId") && absent_or(value, "text", |v| v.is_string()) {
                Some(value.clone())
            } else {
                None
            }
        }
        PanelTabType::Term => {
            let mut out = Map::new();
            if let Some(title) = field(value, "title").and_then(Value::as_str) {
                out.insert("title".into(), json!(title));
            }
            if let Some(cwd) = field(value, "cwd").and_then(Value::as_str) {
                out.insert("cwd".into(), json!(cwd));
            }
            Some(Value::Object(out))
        }
        PanelTabType::TurnDiff => {
            let Some(change) = field(value, "change") else { return None; };
            if !is_plain_object(change) {
                return None;
            }
            let path_ok = is_string_field(change, "path");
            let added_ok = field(change, "added").and_then(Value::as_f64).is_some_and(f64::is_finite);
            let removed_ok = field(change, "removed").and_then(Value::as_f64).is_some_and(f64::is_finite);
            let ok = string("turnId")
                && path_ok
                && added_ok
                && removed_ok
                && absent_or(value, "sessionId", Value::is_string)
                && absent_or(value, "cwd", Value::is_string)
                && absent_or(value, "daemonTurnId", is_safe_integer);
            if ok { Some(value.clone()) } else { None }
        }
    }
}

fn slice_utf16_prefix(value: &str, max_units: usize) -> String {
    let mut units = 0usize;
    let mut out = String::new();
    for ch in value.chars() {
        let len = ch.len_utf16();
        if units + len > max_units {
            break;
        }
        units += len;
        out.push(ch);
    }
    out
}

struct StoredEntry {
    key: String,
    size: usize,
    saved_at: f64,
}

fn stored_entries(storage: &dyn PanelStorage, except: &str) -> Vec<StoredEntry> {
    let mut entries = Vec::new();
    for index in 0..storage.length() {
        let Some(key) = storage.key(index) else { continue; };
        if key == except || !key.starts_with(PREFIX) {
            continue;
        }
        let raw = storage.get_item(&key).unwrap_or_default();
        let mut saved_at = 0.0;
        if let Ok(value) = serde_json::from_str::<Value>(&raw) {
            if let Some(record) = value.as_object() {
                if let Some(number) = record.get("savedAt").and_then(Value::as_f64) {
                    saved_at = number;
                }
            }
        }
        entries.push(StoredEntry {
            size: utf16_len(&key) + utf16_len(&raw),
            key,
            saved_at,
        });
    }
    entries.sort_by(|a, b| a.saved_at.partial_cmp(&b.saved_at).unwrap_or(std::cmp::Ordering::Equal));
    entries
}

pub fn panel_contexts_of_workspace(storage: Option<&dyn PanelStorage>, workspace_id: &str) -> Vec<String> {
    let Some(storage) = storage else { return Vec::new(); };
    stored_entries(storage, "")
        .into_iter()
        .filter_map(|entry| {
            let raw = storage.get_item(&entry.key)?;
            let value: Value = serde_json::from_str(&raw).ok()?;
            let matches = value
                .as_object()
                .and_then(|record| record.get("workspaceId"))
                .and_then(Value::as_str)
                .is_some_and(|id| id == workspace_id);
            if matches {
                Some(entry.key[PREFIX.len()..].to_string())
            } else {
                None
            }
        })
        .collect()
}

pub fn remove_stored_btw_tab(
    storage: Option<&mut dyn PanelStorage>,
    session_id: &str,
    agent_id: &str,
) -> bool {
    let Some(storage) = storage else { return false; };
    let Some(current) = read_panel_snapshot(Some(&*storage), session_id) else {
        return false;
    };
    let mut kept: Vec<StoredPanelTab> = Vec::new();
    let mut active_index: Option<usize> = None;
    let mut removed = false;
    for (index, tab) in current.tabs.iter().enumerate() {
        let matches = tab.r#type == PanelTabType::Btw
            && tab
                .payload
                .as_object()
                .and_then(|record| record.get("agentId"))
                .and_then(Value::as_str)
                .is_some_and(|candidate| candidate == agent_id);
        if matches {
            removed = true;
            continue;
        }
        if current.active_index == Some(index) {
            active_index = Some(kept.len());
        }
        kept.push(tab.clone());
    }
    if !removed {
        return false;
    }
    if active_index.is_none() && current.active_index.is_some() && !kept.is_empty() {
        active_index = Some(current.active_index.unwrap().min(kept.len() - 1));
    }
    let visible = !kept.is_empty() && current.visible;
    write_panel_snapshot(
        Some(&mut *storage),
        session_id,
        &StoredPanelSnapshot {
            workspace_id: current.workspace_id,
            tabs: kept,
            active_index,
            visible,
            expanded: visible && current.expanded,
        },
    );
    true
}

pub fn destroy_panel_btw_tab(session_id: &str, agent_id: &str) -> bool {
    let mut default = default_panel_storage();
    let mut removed = match default.as_deref_mut() {
        Some(storage) => remove_stored_btw_tab(Some(storage), session_id, agent_id),
        None => remove_stored_btw_tab(None, session_id, agent_id),
    };
    let listeners: Vec<BtwListener> = BTW_DESTROYED_LISTENERS
        .lock()
        .unwrap()
        .iter()
        .map(|(_, listener)| listener.clone())
        .collect();
    for listener in listeners {
        if listener(session_id, agent_id) {
            removed = true;
        }
    }
    removed
}

pub fn destroy_panel_context(key: &str) {
    if let Some(mut storage) = default_panel_storage() {
        storage.remove_item(&format!("{PREFIX}{key}"));
    }
    let listeners: Vec<ContextListener> = DESTROYED_LISTENERS
        .lock()
        .unwrap()
        .iter()
        .map(|(_, listener)| listener.clone())
        .collect();
    for listener in listeners {
        listener(key);
    }
}

pub fn destroy_panel_workspace(workspace_id: &str) {
    let contexts = match default_panel_storage() {
        Some(storage) => panel_contexts_of_workspace(Some(&*storage), workspace_id),
        None => Vec::new(),
    };
    for key in contexts {
        destroy_panel_context(&key);
    }
    destroy_panel_context(&format!("__draft__:{workspace_id}"));
    let listeners: Vec<WorkspaceListener> = WORKSPACE_DESTROYED_LISTENERS
        .lock()
        .unwrap()
        .iter()
        .map(|(_, listener)| listener.clone())
        .collect();
    for listener in listeners {
        listener(workspace_id);
    }
}

pub fn read_panel_snapshot(storage: Option<&dyn PanelStorage>, key: &str) -> Option<StoredPanelSnapshot> {
    let storage = storage?;
    let raw = storage.get_item(&format!("{PREFIX}{key}"))?;
    if raw.is_empty() {
        return None;
    }
    let data: Value = serde_json::from_str(&raw).ok()?;
    let record = data.as_object()?;
    let raw_tabs = record.get("tabs")?.as_array()?;
    let visible = record.get("visible")?.as_bool()?;
    let original_active = record.get("activeIndex").and_then(|value| {
        value
            .as_u64()
            .map(|v| v as usize)
            .or_else(|| value.as_f64().filter(|v| v.is_finite() && v.fract() == 0.0 && *v >= 0.0).map(|v| v as usize))
    });
    let mut tabs = Vec::new();
    let mut active_index = None;
    for (index, item) in raw_tabs.iter().enumerate() {
        let Some(item_record) = item.as_object() else { continue; };
        let Some(tab_type_str) = item_record.get("type").and_then(Value::as_str) else { continue; };
        let Some(tab_type) = PanelTabType::parse(tab_type_str) else { continue; };
        let Some(payload) = payload_of(tab_type, item_record.get("payload").unwrap_or(&Value::Null)) else {
            continue;
        };
        if original_active == Some(index) {
            active_index = Some(tabs.len());
        }
        tabs.push(StoredPanelTab { r#type: tab_type, payload });
    }
    Some(StoredPanelSnapshot {
        workspace_id: record.get("workspaceId").and_then(Value::as_str).map(str::to_string),
        tabs,
        active_index,
        visible,
        expanded: record.get("expanded") == Some(&Value::Bool(true)),
    })
}

fn without_inline_content(tab: &StoredPanelTab) -> StoredPanelTab {
    let Some(record) = tab.payload.as_object() else { return tab.clone(); };
    let field_name = match tab.r#type {
        PanelTabType::File => Some("content"),
        PanelTabType::Compaction => Some("text"),
        _ => None,
    };
    let Some(field_name) = field_name else { return tab.clone(); };
    let mut payload = record.clone();
    payload.remove(field_name);
    StoredPanelTab { r#type: tab.r#type, payload: Value::Object(payload) }
}

fn encode_snapshot(snapshot: &StoredPanelSnapshot, tabs: &[StoredPanelTab]) -> String {
    let mut out = Map::new();
    if let Some(workspace_id) = &snapshot.workspace_id {
        out.insert("workspaceId".into(), json!(workspace_id));
    }
    out.insert(
        "tabs".into(),
        Value::Array(
            tabs.iter()
                .map(|tab| json!({ "type": tab.r#type.as_str(), "payload": tab.payload }))
                .collect(),
        ),
    );
    out.insert(
        "activeIndex".into(),
        snapshot.active_index.map(|index| json!(index)).unwrap_or(Value::Null),
    );
    out.insert("visible".into(), json!(snapshot.visible));
    out.insert("expanded".into(), json!(snapshot.expanded));
    let saved_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0);
    out.insert("savedAt".into(), json!(saved_at));
    Value::Object(out).to_string()
}

pub fn write_panel_snapshot(
    storage: Option<&mut dyn PanelStorage>,
    key: &str,
    snapshot: &StoredPanelSnapshot,
) {
    let Some(storage) = storage else { return; };
    let storage_key = format!("{PREFIX}{key}");
    if snapshot.tabs.is_empty() && !snapshot.visible {
        storage.remove_item(&storage_key);
        return;
    }
    let mut inline_budget = INLINE_SNAPSHOT_LIMIT;
    let tabs: Vec<StoredPanelTab> = snapshot
        .tabs
        .iter()
        .map(|tab| {
            let empty = json!({});
            let input = if tab.payload.is_null() { &empty } else { &tab.payload };
            let payload = payload_of(tab.r#type, input);
            let stored = StoredPanelTab {
                r#type: tab.r#type,
                payload: payload.clone().unwrap_or(Value::Null),
            };
            let field_name = match tab.r#type {
                PanelTabType::File => Some("content"),
                PanelTabType::Compaction => Some("text"),
                _ => None,
            };
            let Some(field_name) = field_name else { return stored; };
            let Some(content) = payload
                .as_ref()
                .and_then(|value| value.as_object())
                .and_then(|record| record.get(field_name))
                .and_then(Value::as_str)
            else {
                return stored;
            };
            let length = utf16_len(content);
            if length > INLINE_CONTENT_LIMIT || length > inline_budget {
                return without_inline_content(&stored);
            }
            inline_budget -= length;
            stored
        })
        .collect();
    let mut entries = stored_entries(&*storage, &storage_key);
    let mut raw = encode_snapshot(snapshot, &tabs);
    if utf16_len(&raw) + utf16_len(&storage_key) > GLOBAL_STORAGE_LIMIT {
        let stripped: Vec<StoredPanelTab> = tabs.iter().map(without_inline_content).collect();
        raw = encode_snapshot(snapshot, &stripped);
    }
    if utf16_len(&raw) + utf16_len(&storage_key) > GLOBAL_STORAGE_LIMIT {
        storage.remove_item(&storage_key);
        return;
    }
    let mut total: usize = entries.iter().map(|entry| entry.size).sum::<usize>()
        + utf16_len(&raw)
        + utf16_len(&storage_key);
    while !entries.is_empty() && (total > GLOBAL_STORAGE_LIMIT || entries.len() >= SNAPSHOT_COUNT_LIMIT) {
        let oldest = entries.remove(0);
        storage.remove_item(&oldest.key);
        total = total.saturating_sub(oldest.size);
    }
    if storage.set_item(&storage_key, &raw).is_err() {
        let stripped: Vec<StoredPanelTab> = tabs.iter().map(without_inline_content).collect();
        raw = encode_snapshot(snapshot, &stripped);
        loop {
            if storage.set_item(&storage_key, &raw).is_ok() {
                return;
            }
            if entries.is_empty() {
                storage.remove_item(&storage_key);
                return;
            }
            let oldest = entries.remove(0);
            storage.remove_item(&oldest.key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(tab_type: PanelTabType, payload: Value) -> StoredPanelTab {
        StoredPanelTab { r#type: tab_type, payload }
    }

    #[test]
    fn read_sanitizes_payloads_and_adjusts_active_index() {
        let mut storage = MemoryPanelStorage::new();
        let raw = json!({
            "workspaceId": "w1",
            "tabs": [
                {"type": "file", "payload": {"path": "/a/b.ts", "content": "hi", "line": 2}},
                {"type": "unknown", "payload": {}},
                {"type": "browser", "payload": {"browserId": "bad id"}},
                {"type": "browser", "payload": {"browserId": "ok:1", "title": "Title", "extra": 1}},
                {"type": "context", "payload": {"ignored": true}},
            ],
            "activeIndex": 3,
            "visible": true,
            "expanded": true,
        });
        storage.set_item(&format!("{PREFIX}s1"), &raw.to_string()).unwrap();
        let snapshot = read_panel_snapshot(Some(&storage), "s1").unwrap();
        assert_eq!(snapshot.workspace_id.as_deref(), Some("w1"));
        assert_eq!(snapshot.tabs.len(), 3);
        assert_eq!(snapshot.active_index, Some(1));
        assert_eq!(snapshot.tabs[1].payload, json!({"browserId": "ok:1", "title": "Title"}));
        assert_eq!(snapshot.tabs[2].payload, json!({}));
        assert!(snapshot.visible && snapshot.expanded);
    }

    #[test]
    fn write_read_roundtrip_and_remove_btw() {
        let mut storage = MemoryPanelStorage::new();
        let snapshot = StoredPanelSnapshot {
            workspace_id: Some("ws".into()),
            tabs: vec![
                tab(PanelTabType::File, json!({"path": "a.ts", "content": "hello", "line": 1})),
                tab(PanelTabType::Btw, json!({"parentId": "p", "agentId": "a1", "seq": 1})),
            ],
            active_index: Some(1),
            visible: true,
            expanded: true,
        };
        write_panel_snapshot(Some(&mut storage), "s", &snapshot);
        let loaded = read_panel_snapshot(Some(&storage), "s").unwrap();
        assert_eq!(loaded.tabs[0].payload["content"], "hello");
        assert_eq!(loaded.active_index, Some(1));
        assert!(remove_stored_btw_tab(Some(&mut storage), "s", "a1"));
        let after = read_panel_snapshot(Some(&storage), "s").unwrap();
        assert_eq!(after.tabs.len(), 1);
        assert_eq!(after.active_index, Some(0));
        assert!(!remove_stored_btw_tab(Some(&mut storage), "s", "a1"));
    }

    #[test]
    fn workspace_contexts_and_destruction() {
        let mut storage = MemoryPanelStorage::new();
        for (key, workspace) in [("a", "w1"), ("b", "w2"), ("c", "w1")] {
            write_panel_snapshot(
                Some(&mut storage),
                key,
                &StoredPanelSnapshot {
                    workspace_id: Some(workspace.into()),
                    tabs: vec![tab(PanelTabType::Diff, json!({}))],
                    active_index: Some(0),
                    visible: true,
                    expanded: false,
                },
            );
        }
        let mut keys = panel_contexts_of_workspace(Some(&storage), "w1");
        keys.sort();
        assert_eq!(keys, vec!["a", "c"]);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = seen.clone();
        let guard = on_panel_context_destroyed(move |key| seen_clone.lock().unwrap().push(key.to_string()));
        drop(guard);
        let seen2 = Arc::new(Mutex::new(0usize));
        let seen_clone2 = seen2.clone();
        let _guard2 = on_panel_context_destroyed(move |_| *seen_clone2.lock().unwrap() += 1);
        destroy_panel_context("x");
        assert_eq!(*seen2.lock().unwrap(), 1);
        assert!(seen.lock().unwrap().is_empty());
    }
}