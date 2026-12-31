//! Port of `packages/app-client/src/lib/trace.ts` (881 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/lib/trace.ts";
pub const TS_LINES: usize = 881;

pub const TS_FUNCTIONS: &[&str] = &[
    "isTraceEnabled",
    "setTraceEnabled",
    "traceEntries",
    "traceRawJson",
    "clearTrace",
    "sanitizeForTrace",
    "traceRestRequest",
    "traceRestResponse",
    "traceRestFailure",
    "traceRestAbort",
    "traceHttpExchange",
    "formatTraceTime",
    "traceWsLifecycle",
    "traceWsOut",
    "traceWsIn",
    "traceClientEvent",
    "traceKeyEvent",
    "configureTrace",
    "reportRendererException",
    "installClientErrorCapture",
    "rejectionText",
    "downloadTraceLog",
    "traceToJsonl",
    "sessionExportTraceToJsonl",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("TraceEntry", "interface"),
    ("ExportTraceMetadata", "interface"),
    ("HttpExchange", "interface"),
    ("TraceOptions", "interface"),
    ("TraceSource", "type"),
    ("ExportTraceEvent", "type"),
    ("ClientLogLevel", "type"),
    ("TraceRendererError", "type"),
    ("isTraceEnabled", "function"),
    ("setTraceEnabled", "function"),
    ("traceEntries", "function"),
    ("traceRawJson", "function"),
    ("clearTrace", "function"),
    ("sanitizeForTrace", "function"),
    ("traceRestRequest", "function"),
    ("traceRestResponse", "function"),
    ("traceRestFailure", "function"),
    ("traceRestAbort", "function"),
    ("traceHttpExchange", "function"),
    ("formatTraceTime", "function"),
    ("traceWsLifecycle", "function"),
    ("traceWsOut", "function"),
    ("traceWsIn", "function"),
    ("traceClientEvent", "function"),
    ("traceKeyEvent", "function"),
    ("configureTrace", "function"),
    ("reportRendererException", "function"),
    ("installClientErrorCapture", "function"),
    ("rejectionText", "function"),
    ("downloadTraceLog", "function"),
    ("traceToJsonl", "function"),
    ("sessionExportTraceToJsonl", "function"),
];

pub type TraceSource = String;
pub const TRACE_SOURCE_VALUES: &[&str] = &["rest", "ws", "client"];
pub type ExportTraceEvent = String;
pub type ClientLogLevel = String;
pub const CLIENT_LOG_LEVEL_VALUES: &[&str] = &["error", "warn", "log", "info", "debug"];

pub const EXPORT_TRACE_EVENTS: &[&str] = &[
    "app:load:start",
    "app:load:complete",
    "export:start",
    "export:accepted",
    "export:failed",
    "prompt:start",
    "prompt:accepted",
    "prompt:failed",
    "session:snapshot:start",
    "session:snapshot:accepted",
    "session:snapshot:failed",
    "operation:failed",
    "window:error",
    "window:unhandled-rejection",
    "vue:error",
    "ws:connection",
    "ws:error",
    "ws:resync",
    "ws:stale-reconnect",
];

pub const MAX_ENTRIES: usize = 500;
pub const MAX_TOTAL_UTF8_BYTES: usize = 256 * 1024;
const MAX_BUFFERED_ENTRIES: usize = 5000;
const MAX_BUFFERED_UTF8_BYTES: usize = 16 * 1024 * 1024;
const MAX_EXPORT_STRING: usize = 200;
const MAX_DETAIL_JSON_CHARS: usize = 16_384;
pub const MAX_STRING: usize = 500;
pub const MAX_ARRAY_ITEMS: usize = 50;
pub const MAX_OBJECT_KEYS: usize = 50;
pub const MAX_DEPTH: usize = 6;
const MAX_RAW_JSON_CHARS: usize = 8 * 1024 * 1024;
const CONSOLE_REPEAT_WINDOW_MS: f64 = 1000.0;

pub const SENSITIVE_KEY_FRAGMENTS: &[&str] = &[
    "apikey", "api_key", "api-key", "authorization", "token", "secret", "password", "cookie",
    "credential", "email", "phone", "nickname", "avatar",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceEntry {
    pub id: f64,
    pub ts: f64,
    pub source: TraceSource,
    pub kind: String,
    pub label: String,
    pub sessionId: Option<String>,
    pub agentId: Option<String>,
    pub method: Option<String>,
    pub path: Option<String>,
    pub eventType: Option<String>,
    pub seq: Option<f64>,
    pub status: Option<f64>,
    pub code: Option<f64>,
    pub requestId: Option<String>,
    pub durationMs: Option<f64>,
    pub detail: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportTraceMetadata {
    pub sessionId: Option<String>,
    pub info: Option<String>,
    pub status: Option<String>,
    pub busy: Option<bool>,
    pub operation: Option<String>,
    pub seq: Option<f64>,
    pub durationMs: Option<f64>,
    pub messageCount: Option<f64>,
    pub contentCount: Option<f64>,
    pub mediaCount: Option<f64>,
    pub sessionCount: Option<f64>,
    pub workspaceCount: Option<f64>,
    pub promptId: Option<String>,
    pub zipBytes: Option<f64>,
    pub errorName: Option<String>,
    pub errorCode: Option<f64>,
    pub requestId: Option<String>,
    pub phase: Option<String>,
    pub httpStatus: Option<f64>,
    pub fatal: Option<bool>,
    pub line: Option<f64>,
    pub col: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HttpExchange {
    pub requestId: String,
    pub method: Option<String>,
    pub path: Option<String>,
    pub url: Option<String>,
    pub queueMs: Option<f64>,
    pub sentAt: Option<f64>,
    pub endedAt: Option<f64>,
    pub durationMs: Option<f64>,
    pub cancelled: bool,
    pub status: Option<f64>,
    pub statusText: Option<String>,
    pub code: Option<f64>,
    pub msg: Option<String>,
    pub requestHeaders: Option<Value>,
    pub requestBody: Option<Value>,
    pub responseHeaders: Option<Value>,
    pub responseBody: Option<Value>,
    pub failure: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceJsError {
    pub name: String,
    pub message: String,
    pub stack: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowErrorEvent {
    pub message: String,
    pub error: Option<TraceJsError>,
    pub filename: String,
    pub lineno: f64,
    pub colno: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TraceRendererError {
    Vue {
        error_class: String,
        error: TraceJsError,
    },
    Window {
        error_class: String,
        event: WindowErrorEvent,
    },
    Rejection {
        reason: Value,
    },
}

#[derive(Clone)]
pub struct TraceOptions {
    pub logPrefix: String,
    pub logFilePrefix: String,
    pub ignoreWindowError: Option<Arc<dyn Fn(&WindowErrorEvent) -> bool + Send + Sync>>,
    pub onRendererError: Option<Arc<dyn Fn(&TraceRendererError) + Send + Sync>>,
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self {
            logPrefix: "[kimi-web]".to_string(),
            logFilePrefix: "kimi-web-log".to_string(),
            ignoreWindowError: None,
            onRendererError: None,
        }
    }
}

impl std::fmt::Debug for TraceOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TraceOptions")
            .field("logPrefix", &self.logPrefix)
            .field("logFilePrefix", &self.logFilePrefix)
            .finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestRequestInfo {
    pub method: String,
    pub path: String,
    pub url: String,
    pub requestId: Option<String>,
    pub headers: Option<Value>,
    pub body: Option<Value>,
    pub queueMs: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestResponseInfo {
    pub method: String,
    pub path: String,
    pub requestId: Option<String>,
    pub status: f64,
    pub statusText: Option<String>,
    pub headers: Option<Value>,
    pub durationMs: f64,
    pub code: f64,
    pub msg: String,
    pub envelopeRequestId: Option<String>,
    pub details: Option<Value>,
    pub data: Option<Value>,
    pub queueMs: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestFailureInfo {
    pub method: String,
    pub path: String,
    pub requestId: Option<String>,
    pub phase: String,
    pub status: Option<f64>,
    pub statusText: Option<String>,
    pub headers: Option<Value>,
    pub durationMs: f64,
    pub error: String,
    pub bodyPreview: Option<String>,
    pub queueMs: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestAbortInfo {
    pub method: String,
    pub path: String,
    pub requestId: Option<String>,
    pub durationMs: f64,
    pub queueMs: Option<f64>,
}

struct TraceState {
    enabled: bool,
    paused: bool,
    version: f64,
    entries: VecDeque<TraceEntry>,
    entry_json: VecDeque<String>,
    entry_bytes: VecDeque<usize>,
    total_utf8_bytes: usize,
    raw_json: Vec<(f64, String)>,
    raw_total_chars: usize,
    export_entry_json: VecDeque<String>,
    export_total_utf8_bytes: usize,
    next_id: f64,
    options: TraceOptions,
    capture_installed: bool,
    capture_token: u64,
    last_console_key: String,
    last_console_at: f64,
    debug_locked: Option<String>,
    user_debug_enabled: bool,
}

impl Default for TraceState {
    fn default() -> Self {
        Self {
            enabled: false,
            paused: false,
            version: 0.0,
            entries: VecDeque::new(),
            entry_json: VecDeque::new(),
            entry_bytes: VecDeque::new(),
            total_utf8_bytes: 0,
            raw_json: Vec::new(),
            raw_total_chars: 0,
            export_entry_json: VecDeque::new(),
            export_total_utf8_bytes: 0,
            next_id: 1.0,
            options: TraceOptions::default(),
            capture_installed: false,
            capture_token: 0,
            last_console_key: String::new(),
            last_console_at: 0.0,
            debug_locked: None,
            user_debug_enabled: false,
        }
    }
}

fn trace_state() -> &'static Mutex<TraceState> {
    static STATE: OnceLock<Mutex<TraceState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(TraceState::default()))
}

fn lock_state() -> std::sync::MutexGuard<'static, TraceState> {
    trace_state().lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

pub fn trace_version() -> f64 {
    lock_state().version
}

pub fn trace_paused() -> bool {
    lock_state().paused
}

pub fn set_trace_paused(paused: bool) {
    lock_state().paused = paused;
}

pub fn debug_mode_lock_source() -> Option<String> {
    lock_state().debug_locked.clone()
}

pub fn is_debug_mode_locked() -> bool {
    lock_state().debug_locked.is_some()
}

pub fn is_debug_mode_enabled() -> bool {
    let state = lock_state();
    state.debug_locked.is_some() || state.user_debug_enabled
}

pub fn set_debug_mode_enabled(enabled: bool) {
    let mut state = lock_state();
    if state.debug_locked.is_some() || state.user_debug_enabled == enabled {
        return;
    }
    state.user_debug_enabled = enabled;
    drop(state);
    if !enabled {
        set_trace_enabled(false);
    }
}

pub fn is_trace_enabled() -> bool {
    lock_state().enabled
}

fn clear_entries_locked(state: &mut TraceState) {
    state.entries.clear();
    state.entry_json.clear();
    state.entry_bytes.clear();
    state.total_utf8_bytes = 0;
    state.raw_json.clear();
    state.raw_total_chars = 0;
}

pub fn set_trace_enabled(enabled: bool) {
    let mut state = lock_state();
    if state.enabled == enabled {
        return;
    }
    state.enabled = enabled;
    if !enabled {
        state.paused = false;
        clear_entries_locked(&mut state);
        state.version += 1.0;
    }
    drop(state);
}

pub fn trace_entries() -> Vec<TraceEntry> {
    lock_state().entries.iter().cloned().collect()
}

pub fn trace_raw_json(id: f64) -> Option<String> {
    lock_state()
        .raw_json
        .iter()
        .find(|(entry_id, _)| *entry_id == id)
        .map(|(_, json)| json.clone())
}

pub fn clear_trace() {
    let mut state = lock_state();
    clear_entries_locked(&mut state);
    state.export_entry_json.clear();
    state.export_total_utf8_bytes = 0;
    state.version += 1.0;
}

pub fn is_sensitive_key(key: &str) -> bool {
    let lowered = key.to_lowercase();
    let compact: String = lowered.chars().filter(|ch| *ch != '_' && *ch != '-').collect();
    if compact.contains("apikey") {
        return true;
    }
    SENSITIVE_KEY_FRAGMENTS
        .iter()
        .filter(|fragment| !fragment.starts_with("api"))
        .any(|fragment| lowered.contains(fragment))
}

pub fn is_base64ish(value: &str) -> bool {
    let units: Vec<u16> = value.encode_utf16().collect();
    units.len() >= 200
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '=' | '_' | '-'))
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn utf16_slice(value: &str, max_units: usize) -> String {
    let mut out = String::new();
    let mut units = 0usize;
    for ch in value.chars() {
        let len = ch.len_utf16();
        if units + len > max_units {
            break;
        }
        out.push(ch);
        units += len;
    }
    out
}

pub fn sanitize_for_trace(value: &Value) -> Value {
    sanitize_at(value, 0)
}

fn sanitize_at(value: &Value, depth: usize) -> Value {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::String(text) => {
            if is_base64ish(text) {
                return Value::String(format!(
                    "[base64-like, {} chars omitted]",
                    utf16_len(text)
                ));
            }
            let len = utf16_len(text);
            if len > MAX_STRING {
                return Value::String(format!(
                    "{}… [+{} chars]",
                    utf16_slice(text, MAX_STRING),
                    len - MAX_STRING
                ));
            }
            value.clone()
        }
        Value::Array(items) => {
            if depth >= MAX_DEPTH {
                return Value::String("[max depth]".to_string());
            }
            let mut out: Vec<Value> = items
                .iter()
                .take(MAX_ARRAY_ITEMS)
                .map(|item| sanitize_at(item, depth + 1))
                .collect();
            if items.len() > MAX_ARRAY_ITEMS {
                out.push(Value::String(format!(
                    "[+{} more items]",
                    items.len() - MAX_ARRAY_ITEMS
                )));
            }
            Value::Array(out)
        }
        Value::Object(entries) => {
            if depth >= MAX_DEPTH {
                return Value::String("[max depth]".to_string());
            }
            let mut out = Map::new();
            for (key, entry) in entries.iter().take(MAX_OBJECT_KEYS) {
                out.insert(
                    key.clone(),
                    if is_sensitive_key(key) {
                        Value::String("[redacted]".to_string())
                    } else {
                        sanitize_at(entry, depth + 1)
                    },
                );
            }
            if entries.len() > MAX_OBJECT_KEYS {
                out.insert(
                    "_truncatedKeys".to_string(),
                    Value::from(entries.len() - MAX_OBJECT_KEYS),
                );
            }
            Value::Object(out)
        }
    }
}

fn detail_of(value: Option<&Value>) -> Option<Value> {
    let value = value?;
    let sanitized = sanitize_for_trace(value);
    let json = sanitized.to_string();
    if utf16_len(&json) > MAX_DETAIL_JSON_CHARS {
        return Some(json!({
            "_truncated": format!(
                "detail JSON was {} chars; first {} kept",
                utf16_len(&json),
                MAX_DETAIL_JSON_CHARS
            ),
            "preview": utf16_slice(&json, MAX_DETAIL_JSON_CHARS),
        }));
    }
    Some(sanitized)
}

fn session_id_of_path(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/sessions/")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if end == 0 {
        None
    } else {
        Some(rest[..end].to_string())
    }
}

fn sanitize_trace_string(value: &str) -> String {
    match sanitize_for_trace(&Value::String(value.to_string())) {
        Value::String(text) => text,
        other => other.to_string(),
    }
}

fn trace_entry_to_value(entry: &TraceEntry) -> Value {
    let mut map = Map::new();
    map.insert("id".to_string(), json_num(entry.id));
    map.insert("ts".to_string(), json_num(entry.ts));
    map.insert("source".to_string(), json!(entry.source));
    map.insert("kind".to_string(), json!(entry.kind));
    map.insert("label".to_string(), json!(entry.label));
    if let Some(value) = &entry.sessionId {
        map.insert("sessionId".to_string(), json!(value));
    }
    if let Some(value) = &entry.agentId {
        map.insert("agentId".to_string(), json!(value));
    }
    if let Some(value) = &entry.method {
        map.insert("method".to_string(), json!(value));
    }
    if let Some(value) = &entry.path {
        map.insert("path".to_string(), json!(value));
    }
    if let Some(value) = &entry.eventType {
        map.insert("eventType".to_string(), json!(value));
    }
    if let Some(value) = entry.seq {
        map.insert("seq".to_string(), json_num(value));
    }
    if let Some(value) = entry.status {
        map.insert("status".to_string(), json_num(value));
    }
    if let Some(value) = entry.code {
        map.insert("code".to_string(), json_num(value));
    }
    if let Some(value) = &entry.requestId {
        map.insert("requestId".to_string(), json!(value));
    }
    if let Some(value) = entry.durationMs {
        map.insert("durationMs".to_string(), json_num(value));
    }
    if let Some(value) = &entry.detail {
        map.insert("detail".to_string(), value.clone());
    }
    Value::Object(map)
}

fn keep_raw_locked(state: &mut TraceState, id: f64, raw: Option<&Value>) {
    let Some(raw) = raw else {
        return;
    };
    if !state.enabled {
        return;
    }
    let Ok(json) = serde_json::to_string(raw) else {
        return;
    };
    if utf16_len(&json) > MAX_RAW_JSON_CHARS {
        return;
    }
    let len = utf16_len(&json);
    state.raw_json.push((id, json));
    state.raw_total_chars += len;
    while state.raw_total_chars > MAX_RAW_JSON_CHARS && !state.raw_json.is_empty() {
        let (removed_id, removed) = state.raw_json.remove(0);
        let shown_len = utf16_len(&removed);
        state.raw_total_chars = state.raw_total_chars.saturating_sub(shown_len);
        let _ = removed_id;
    }
}

fn drop_raw_locked(state: &mut TraceState, id: f64) {
    if let Some(index) = state
        .raw_json
        .iter()
        .position(|(entry_id, _)| *entry_id == id)
    {
        let (_, removed) = state.raw_json.remove(index);
        state.raw_total_chars = state
            .raw_total_chars
            .saturating_sub(utf16_len(&removed));
    }
}

struct PushEntry {
    source: TraceSource,
    kind: String,
    label: String,
    sessionId: Option<String>,
    agentId: Option<String>,
    method: Option<String>,
    path: Option<String>,
    eventType: Option<String>,
    seq: Option<f64>,
    status: Option<f64>,
    code: Option<f64>,
    requestId: Option<String>,
    durationMs: Option<f64>,
    detail: Option<Value>,
}

impl PushEntry {
    fn new(source: &str, kind: &str, label: String) -> Self {
        Self {
            source: source.to_string(),
            kind: kind.to_string(),
            label,
            sessionId: None,
            agentId: None,
            method: None,
            path: None,
            eventType: None,
            seq: None,
            status: None,
            code: None,
            requestId: None,
            durationMs: None,
            detail: None,
        }
    }
}

fn push_entry(entry: PushEntry, raw: Option<&Value>) {
    let mut state = lock_state();
    if state.paused {
        return;
    }
    let id = state.next_id;
    state.next_id += 1.0;
    let ts = now_ms();
    let safe_entry = TraceEntry {
        id,
        ts,
        source: entry.source,
        kind: sanitize_trace_string(&entry.kind),
        label: sanitize_trace_string(&entry.label),
        sessionId: entry.sessionId.map(|value| sanitize_trace_string(&value)),
        agentId: entry.agentId.map(|value| sanitize_trace_string(&value)),
        method: entry.method,
        path: entry.path,
        eventType: entry.eventType,
        seq: entry.seq,
        status: entry.status,
        code: entry.code,
        requestId: entry.requestId,
        durationMs: entry.durationMs,
        detail: detail_of(entry.detail.as_ref()),
    };
    let value = trace_entry_to_value(&safe_entry);
    let json = match serde_json::to_string(&value) {
        Ok(json) => json,
        Err(_) => return,
    };
    let bytes = json.len();
    if bytes > MAX_TOTAL_UTF8_BYTES {
        return;
    }
    state.entries.push_back(safe_entry.clone());
    state.entry_json.push_back(json);
    state.entry_bytes.push_back(bytes);
    state.total_utf8_bytes += bytes;
    while state.entries.len() > MAX_BUFFERED_ENTRIES
        || state.total_utf8_bytes > MAX_BUFFERED_UTF8_BYTES
    {
        state.entry_json.pop_front();
        if let Some(removed) = state.entries.pop_front() {
            drop_raw_locked(&mut state, removed.id);
        }
        if let Some(removed_bytes) = state.entry_bytes.pop_front() {
            state.total_utf8_bytes = state.total_utf8_bytes.saturating_sub(removed_bytes);
        }
    }
    let raw = raw.or(safe_entry.detail.as_ref());
    keep_raw_locked(&mut state, id, raw);
    state.version += 1.0;
}

fn export_string(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    if utf16_len(text) <= MAX_EXPORT_STRING {
        Some(text.to_string())
    } else {
        Some(utf16_slice(text, MAX_EXPORT_STRING))
    }
}

fn export_number(value: Option<&Value>) -> Option<f64> {
    let number = value?.as_f64()?;
    number.is_finite().then_some(number)
}

fn export_event_allowed(event: &str) -> bool {
    EXPORT_TRACE_EVENTS.contains(&event)
}

fn export_insert_string(
    map: &mut Map<String, Value>,
    fields: Option<&Map<String, Value>>,
    key: &str,
    out_key: &str,
) {
    if let Some(value) = fields.and_then(|info| info.get(key)) {
        if let Some(value) = export_string(Some(value)) {
            map.insert(out_key.to_string(), json!(value));
        }
    }
}

fn export_insert_number(
    map: &mut Map<String, Value>,
    fields: Option<&Map<String, Value>>,
    key: &str,
    out_key: &str,
) {
    if let Some(value) = fields.and_then(|info| info.get(key)) {
        if let Some(value) = export_number(Some(value)) {
            map.insert(out_key.to_string(), json_num(value));
        }
    }
}

fn push_export_trace(event: &str, info: Option<&Value>) {
    if !export_event_allowed(event) {
        return;
    }
    let mut map = Map::new();
    map.insert("ts".to_string(), json_num(now_ms()));
    map.insert("event".to_string(), json!(event));
    let fields = info.and_then(Value::as_object);
    for (key, out_key) in [
        ("sessionId", "sessionId"),
        ("status", "status"),
        ("operation", "operation"),
    ] {
        export_insert_string(&mut map, fields, key, out_key);
    }
    for (key, out_key) in [
        ("seq", "seq"),
        ("durationMs", "durationMs"),
        ("messageCount", "messageCount"),
        ("contentCount", "contentCount"),
        ("mediaCount", "mediaCount"),
        ("sessionCount", "sessionCount"),
        ("workspaceCount", "workspaceCount"),
    ] {
        export_insert_number(&mut map, fields, key, out_key);
    }
    export_insert_string(&mut map, fields, "promptId", "promptId");
    export_insert_number(&mut map, fields, "zipBytes", "zipBytes");
    export_insert_string(&mut map, fields, "errorName", "errorName");
    export_insert_number(&mut map, fields, "errorCode", "errorCode");
    export_insert_string(&mut map, fields, "requestId", "requestId");
    export_insert_string(&mut map, fields, "phase", "phase");
    export_insert_number(&mut map, fields, "httpStatus", "httpStatus");
    if let Some(value) = fields
        .and_then(|info| info.get("fatal"))
        .filter(|value| value.is_boolean())
    {
        map.insert("fatal".to_string(), value.clone());
    }
    export_insert_number(&mut map, fields, "line", "line");
    export_insert_number(&mut map, fields, "col", "col");
    let json = match serde_json::to_string(&Value::Object(map)) {
        Ok(json) => json,
        Err(_) => return,
    };
    let bytes = json.len();
    if bytes > MAX_TOTAL_UTF8_BYTES {
        return;
    }
    let mut state = lock_state();
    let extra_newline = usize::from(!state.export_entry_json.is_empty());
    state.export_entry_json.push_back(json);
    state.export_total_utf8_bytes += bytes + extra_newline;
    while state.export_entry_json.len() > MAX_ENTRIES
        || state.export_total_utf8_bytes > MAX_TOTAL_UTF8_BYTES
    {
        if let Some(removed) = state.export_entry_json.pop_front() {
            state.export_total_utf8_bytes = state
                .export_total_utf8_bytes
                .saturating_sub(removed.len());
            if !state.export_entry_json.is_empty() {
                state.export_total_utf8_bytes = state.export_total_utf8_bytes.saturating_sub(1);
            }
        }
    }
}

pub fn configure_trace(options: TraceOptions) {
    lock_state().options = options;
}

pub fn trace_http_exchange(request_id: &str) -> HttpExchange {
    let (entries, raw_map, raw_total) = {
        let state = lock_state();
        (
            state.entries.clone(),
            state.raw_json.clone(),
            state.entries.len(),
        )
    };
    let _ = raw_total;
    let related: Vec<TraceEntry> = entries
        .into_iter()
        .filter(|entry| entry.source == "rest" && entry.requestId.as_deref() == Some(request_id))
        .collect();
    let request = related
        .iter()
        .find(|entry| entry.kind == "rest:request")
        .cloned();
    let result = related
        .iter()
        .find(|entry| entry.kind != "rest:request")
        .cloned();
    let raw_record = |entry: Option<&TraceEntry>| -> Map<String, Value> {
        let Some(entry) = entry else {
            return Map::new();
        };
        let raw = raw_map
            .iter()
            .find(|(id, _)| *id == entry.id)
            .map(|(_, json)| json.clone());
        if let Some(raw) = raw {
            if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) {
                return map;
            }
        }
        entry
            .detail
            .as_ref()
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    };
    let req = raw_record(request.as_ref());
    let res = raw_record(result.as_ref());
    let envelope = res.get("envelope").and_then(Value::as_object);
    let phase = res
        .get("phase")
        .and_then(Value::as_str)
        .map(str::to_string);
    let headers_of = |value: Option<&Value>| -> Option<Value> {
        let object = value?.as_object()?;
        let mut out = Map::new();
        for (key, entry) in object {
            if let Some(text) = entry.as_str() {
                out.insert(key.clone(), json!(text));
            }
        }
        Some(Value::Object(out))
    };
    let response_body = envelope.map(|envelope| {
        let mut map = envelope.clone();
        if let Some(data) = res.get("data") {
            map.insert("data".to_string(), data.clone());
        }
        Value::Object(map)
    });
    let failure = phase.map(|phase| {
        let mut map = Map::new();
        map.insert("phase".to_string(), json!(phase));
        map.insert(
            "error".to_string(),
            json!(res
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("")),
        );
        if let Some(preview) = res.get("bodyPreview").and_then(Value::as_str) {
            map.insert("bodyPreview".to_string(), json!(preview));
        }
        Value::Object(map)
    });
    let queue_ms = export_number(req.get("queueMs"))
        .or_else(|| export_number(res.get("queueMs")));
    HttpExchange {
        requestId: request_id.to_string(),
        method: request
            .as_ref()
            .and_then(|entry| entry.method.clone())
            .or_else(|| result.as_ref().and_then(|entry| entry.method.clone())),
        path: request
            .as_ref()
            .and_then(|entry| entry.path.clone())
            .or_else(|| result.as_ref().and_then(|entry| entry.path.clone())),
        url: req
            .get("url")
            .and_then(Value::as_str)
            .map(str::to_string),
        queueMs: queue_ms,
        sentAt: request.as_ref().map(|entry| entry.ts),
        endedAt: result.as_ref().map(|entry| entry.ts),
        durationMs: result.as_ref().and_then(|entry| entry.durationMs),
        cancelled: result
            .as_ref()
            .is_some_and(|entry| entry.kind == "rest:abort"),
        status: result.as_ref().and_then(|entry| entry.status),
        statusText: res
            .get("statusText")
            .and_then(Value::as_str)
            .map(str::to_string),
        code: result.as_ref().and_then(|entry| entry.code),
        msg: envelope
            .and_then(|envelope| envelope.get("msg"))
            .and_then(Value::as_str)
            .map(str::to_string),
        requestHeaders: headers_of(req.get("headers")),
        requestBody: req.get("body").cloned(),
        responseHeaders: headers_of(res.get("headers")),
        responseBody: response_body,
        failure,
    }
}

pub fn trace_rest_request(info: &RestRequestInfo) {
    if !is_trace_enabled() {
        return;
    }
    let mut entry = PushEntry::new(
        "rest",
        "rest:request",
        format!("→ {} {}", info.method, info.path),
    );
    entry.method = Some(info.method.clone());
    entry.path = Some(info.path.clone());
    entry.requestId = info.requestId.clone();
    entry.sessionId = session_id_of_path(&info.path);
    let mut detail = Map::new();
    detail.insert("url".to_string(), json!(info.url));
    if let Some(body) = &info.body {
        if let Some(value) = detail_of(Some(body)) {
            detail.insert("body".to_string(), value);
        }
    }
    if let Some(queue) = info.queueMs {
        detail.insert("queueMs".to_string(), json_num(queue));
    }
    entry.detail = Some(Value::Object(detail));
    let mut raw = Map::new();
    raw.insert("url".to_string(), json!(info.url));
    if let Some(headers) = &info.headers {
        raw.insert("headers".to_string(), headers.clone());
    }
    if let Some(body) = &info.body {
        raw.insert("body".to_string(), body.clone());
    }
    if let Some(queue) = info.queueMs {
        raw.insert("queueMs".to_string(), json_num(queue));
    }
    let raw = Value::Object(raw);
    push_entry(entry, Some(&raw));
}

pub fn trace_rest_response(info: &RestResponseInfo) {
    if !is_trace_enabled() {
        return;
    }
    let failed = info.code != 0.0;
    let label = format!(
        "← {} {} {} code={}{} {}ms",
        info.method,
        info.path,
        info.status,
        info.code,
        if failed {
            format!(" \"{}\"", info.msg)
        } else {
            String::new()
        },
        info.durationMs.round() as i64
    );
    let mut entry = PushEntry::new(
        "rest",
        if failed { "rest:error" } else { "rest:response" },
        label,
    );
    entry.method = Some(info.method.clone());
    entry.path = Some(info.path.clone());
    entry.requestId = info.requestId.clone();
    entry.sessionId = session_id_of_path(&info.path);
    entry.status = Some(info.status);
    entry.code = Some(info.code);
    entry.durationMs = Some(info.durationMs);
    let mut envelope = Map::new();
    envelope.insert("code".to_string(), json_num(info.code));
    envelope.insert("msg".to_string(), json!(info.msg));
    if let Some(request_id) = &info.envelopeRequestId {
        envelope.insert("request_id".to_string(), json!(request_id));
    }
    let mut detail = Map::new();
    detail.insert("envelope".to_string(), Value::Object(envelope.clone()));
    if let Some(data) = &info.data {
        if let Some(value) = detail_of(Some(data)) {
            detail.insert("data".to_string(), value);
        }
    }
    if let Some(queue) = info.queueMs {
        detail.insert("queueMs".to_string(), json_num(queue));
    }
    entry.detail = Some(Value::Object(detail));
    let mut raw = Map::new();
    if let Some(status_text) = &info.statusText {
        raw.insert("statusText".to_string(), json!(status_text));
    }
    if let Some(headers) = &info.headers {
        raw.insert("headers".to_string(), headers.clone());
    }
    let mut raw_envelope = envelope;
    if let Some(details) = &info.details {
        raw_envelope.insert("details".to_string(), details.clone());
    }
    raw.insert("envelope".to_string(), Value::Object(raw_envelope));
    if let Some(data) = &info.data {
        raw.insert("data".to_string(), data.clone());
    }
    if let Some(queue) = info.queueMs {
        raw.insert("queueMs".to_string(), json_num(queue));
    }
    push_entry(entry, Some(&Value::Object(raw)));
}

pub fn trace_rest_failure(info: &RestFailureInfo) {
    if !is_trace_enabled() {
        return;
    }
    let label = format!(
        "✕ {} {} {} error{} {}ms",
        info.method,
        info.path,
        info.phase,
        info.status
            .map(|status| format!(" (HTTP {status})"))
            .unwrap_or_default(),
        info.durationMs.round() as i64
    );
    let mut entry = PushEntry::new("rest", "rest:error", label);
    entry.method = Some(info.method.clone());
    entry.path = Some(info.path.clone());
    entry.requestId = info.requestId.clone();
    entry.sessionId = session_id_of_path(&info.path);
    entry.status = info.status;
    entry.durationMs = Some(info.durationMs);
    let mut detail = Map::new();
    detail.insert("phase".to_string(), json!(info.phase));
    detail.insert("error".to_string(), json!(info.error));
    if let Some(queue) = info.queueMs {
        detail.insert("queueMs".to_string(), json_num(queue));
    }
    entry.detail = Some(Value::Object(detail));
    let mut raw = Map::new();
    if let Some(status_text) = &info.statusText {
        raw.insert("statusText".to_string(), json!(status_text));
    }
    if let Some(headers) = &info.headers {
        raw.insert("headers".to_string(), headers.clone());
    }
    raw.insert("phase".to_string(), json!(info.phase));
    raw.insert("error".to_string(), json!(info.error));
    if let Some(preview) = &info.bodyPreview {
        raw.insert("bodyPreview".to_string(), json!(preview));
    }
    if let Some(queue) = info.queueMs {
        raw.insert("queueMs".to_string(), json_num(queue));
    }
    push_entry(entry, Some(&Value::Object(raw)));
}

pub fn trace_rest_abort(info: &RestAbortInfo) {
    if !is_trace_enabled() {
        return;
    }
    let mut entry = PushEntry::new(
        "rest",
        "rest:abort",
        format!(
            "⊘ {} {} cancelled {}ms",
            info.method,
            info.path,
            info.durationMs.round() as i64
        ),
    );
    entry.method = Some(info.method.clone());
    entry.path = Some(info.path.clone());
    entry.requestId = info.requestId.clone();
    entry.sessionId = session_id_of_path(&info.path);
    entry.durationMs = Some(info.durationMs);
    if let Some(queue) = info.queueMs {
        entry.detail = Some(json!({ "queueMs": json_num(queue) }));
    } else {
        entry.detail = Some(json!({}));
    }
    push_entry(entry, None);
}

pub fn format_trace_time_parts(hours: u32, minutes: u32, seconds: u32, millis: u32) -> String {
    format!("{hours:02}:{minutes:02}:{seconds:02}.{millis:03}")
}

pub fn format_trace_time(ts: f64) -> String {
    let ms = ts as i64;
    let seconds = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000) as u32;
    let second_of_day = seconds.rem_euclid(86_400);
    let hours = (second_of_day / 3600) as u32;
    let minutes = ((second_of_day % 3600) / 60) as u32;
    let seconds = (second_of_day % 60) as u32;
    format_trace_time_parts(hours, minutes, seconds, millis)
}

pub fn trace_ws_lifecycle(event: &str, detail: Option<&Value>) {
    if !is_trace_enabled() {
        return;
    }
    let mut entry = PushEntry::new("ws", "ws:lifecycle", format!("ws {event}"));
    entry.eventType = Some(event.to_string());
    entry.detail = detail.cloned();
    let raw = detail.cloned();
    push_entry(entry, raw.as_ref());
}

fn frame_agent_id(frame: &Map<String, Value>) -> Option<String> {
    if let Some(agent) = frame.get("agent_id").and_then(Value::as_str) {
        return Some(agent.to_string());
    }
    frame
        .get("payload")
        .and_then(Value::as_object)
        .and_then(|payload| payload.get("agent_id"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn trace_ws_frame_out(frame: Option<&Value>) {
    if !is_trace_enabled() {
        return;
    }
    let empty = Map::new();
    let f = frame.and_then(Value::as_object).unwrap_or(&empty);
    let kind = f
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("(unknown)")
        .to_string();
    let session_id = f
        .get("payload")
        .and_then(Value::as_object)
        .and_then(|payload| payload.get("session_id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut entry = PushEntry::new("ws", "ws:out", format!("→ {kind}"));
    entry.eventType = Some(kind);
    entry.sessionId = session_id;
    entry.agentId = frame_agent_id(f);
    entry.detail = frame.cloned();
    push_entry(entry, frame);
}

pub fn trace_ws_out(frame: Option<&Value>) {
    trace_ws_frame_out(frame);
}

pub fn trace_ws_in(frame: Option<&Value>) {
    if !is_trace_enabled() {
        return;
    }
    let empty = Map::new();
    let f = frame.and_then(Value::as_object).unwrap_or(&empty);
    let kind = f
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("(unknown)")
        .to_string();
    let payload = f.get("payload").and_then(Value::as_object);
    let session_id = f
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            payload
                .and_then(|payload| payload.get("session_id"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    let seq = payload
        .and_then(|payload| payload.get("seq"))
        .and_then(Value::as_f64);
    let bits = [session_id.clone(), seq.map(|seq| format!("seq={}", format_js_num(seq)))]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let summary = flat_frame_summary(&kind, f).unwrap_or(bits);
    let label = if summary.is_empty() {
        format!("← {kind}")
    } else {
        format!("← {kind} ({summary})")
    };
    let mut entry = PushEntry::new("ws", "ws:in", label);
    entry.eventType = Some(kind);
    entry.sessionId = session_id;
    entry.agentId = frame_agent_id(f);
    entry.seq = seq;
    entry.detail = f.get("payload").cloned();
    push_entry(entry, frame);
}

fn json_num(value: f64) -> Value {
    if value.is_finite()
        && value.fract() == 0.0
        && value >= i64::MIN as f64
        && value <= i64::MAX as f64
    {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn format_js_num(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e21 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

fn clip_utf16(value: &str, max: usize) -> String {
    if utf16_len(value) > max {
        if max == 0 {
            return "…".to_string();
        }
        format!("{}…", utf16_slice(value, max.saturating_sub(1)))
    } else {
        value.to_string()
    }
}

fn flat_frame_summary(kind: &str, frame: &Map<String, Value>) -> Option<String> {
    let text = |name: &str| frame.get(name).and_then(Value::as_str).map(str::to_string);
    let state = || -> Option<String> {
        let status = text("status");
        let outcome = text("outcome");
        match (status, outcome) {
            (Some(status), Some(outcome)) => Some(format!("{status}/{outcome}")),
            (Some(status), None) => Some(status),
            _ => None,
        }
    };
    let join = |parts: Vec<Option<String>>| -> String {
        parts
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let value_string = |value: Option<&Value>| -> String {
        match value {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Null) | None => "undefined".to_string(),
            Some(other) => other.to_string(),
        }
    };
    match kind {
        "task" => {
            let description = text("description");
            Some(join(vec![
                text("agent_id"),
                text("task_id"),
                text("kind"),
                state(),
                description.map(|description| format!("\"{}\"", clip_utf16(&description, 60))),
            ]))
        }
        "task.list" => {
            let count = frame
                .get("tasks")
                .and_then(Value::as_array)
                .map(|tasks| tasks.len())
                .unwrap_or(0);
            Some(join(vec![
                text("agent_id"),
                Some(format!("{count} running")),
            ]))
        }
        "task.output" => {
            let offset = value_string(frame.get("offset"));
            let bytes = text("text").map(|text| text.len()).unwrap_or(0);
            Some(join(vec![
                text("agent_id"),
                text("task_id"),
                Some(format!("@{offset}")),
                Some(format!("+{bytes}B")),
            ]))
        }
        "interaction" => Some(join(vec![
            text("agent_id"),
            text("kind"),
            state(),
            text("interaction_id"),
        ])),
        "response" => {
            let msg = text("msg");
            let task = frame.get("task").and_then(Value::as_object);
            Some(join(vec![
                text("request_id"),
                Some(format!("code={}", value_string(frame.get("code")))),
                msg.map(|msg| format!("\"{msg}\"")),
                task.and_then(|task| {
                    let task_id = task.get("task_id").and_then(Value::as_str)?;
                    Some(format!("{task_id} {}", value_string(task.get("status"))))
                }),
            ]))
        }
        _ => None,
    }
}

fn trace_client_log(level: &str, label: &str, detail: Option<&Value>) {
    if !is_trace_enabled() {
        return;
    }
    let glyph = match level {
        "error" => "✕",
        "warn" => "⚠",
        "info" => "ℹ",
        _ => "·",
    };
    let mut entry = PushEntry::new(
        "client",
        &format!("client:{level}"),
        format!("{glyph} {label}"),
    );
    entry.detail = detail.cloned();
    push_entry(entry, detail);
}

pub fn trace_client_event(label: &str, detail: Option<&Value>) {
    if !is_trace_enabled() {
        return;
    }
    let mut entry = PushEntry::new("client", "client:event", format!("· {label}"));
    entry.detail = detail.cloned();
    push_entry(entry, detail);
}

pub fn trace_key_event(event: &str, info: Option<&Value>) {
    push_export_trace(event, info);
    let fields = info.and_then(Value::as_object);
    let session_id = fields
        .and_then(|fields| fields.get("sessionId"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let seq = fields
        .and_then(|fields| fields.get("seq"))
        .and_then(Value::as_f64);
    let duration = fields
        .and_then(|fields| fields.get("durationMs"))
        .and_then(Value::as_f64);
    let mut entry = PushEntry::new("client", "client:key", event.to_string());
    entry.sessionId = session_id;
    entry.seq = seq;
    entry.durationMs = duration;
    entry.detail = info.cloned();
    push_entry(entry, info);
}

pub fn report_renderer_exception(error: &TraceJsError, info: &str) {
    let error_class = if error.name.is_empty() {
        "Error".to_string()
    } else {
        error.name.clone()
    };
    trace_key_event(
        "vue:error",
        Some(&json!({
            "status": "failed",
            "errorName": error_class,
            "info": info,
        })),
    );
    let options = lock_state().options.clone();
    if let Some(callback) = &options.onRendererError {
        callback(&TraceRendererError::Vue {
            error_class: error_class.clone(),
            error: error.clone(),
        });
    }
    eprintln!(
        "{} vue error ({}): {}",
        options.logPrefix,
        info,
        error.message
    );
}

pub fn install_client_error_capture() -> Box<dyn Fn()> {
    let (already, token) = {
        let mut state = lock_state();
        if state.capture_installed {
            (true, state.capture_token)
        } else {
            state.capture_installed = true;
            state.capture_token += 1;
            (false, state.capture_token)
        }
    };
    if already {
        return Box::new(uninstall_client_error_capture);
    }
    Box::new(move || {
        let should = {
            let state = lock_state();
            state.capture_installed && state.capture_token == token
        };
        if should {
            uninstall_client_error_capture();
        }
    })
}

pub fn uninstall_client_error_capture() {
    let mut state = lock_state();
    state.capture_installed = false;
}

pub fn handle_window_error(event: &WindowErrorEvent) {
    let options = lock_state().options.clone();
    if let Some(ignore) = &options.ignoreWindowError {
        if ignore(event) {
            return;
        }
    }
    let error_class = event
        .error
        .as_ref()
        .map(|error| error.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Error".to_string());
    trace_key_event(
        "window:error",
        Some(&json!({
            "status": "failed",
            "errorName": error_class,
            "line": json_num(event.lineno),
            "col": json_num(event.colno),
        })),
    );
    if let Some(callback) = &options.onRendererError {
        callback(&TraceRendererError::Window {
            error_class: error_class.clone(),
            event: event.clone(),
        });
    }
    eprintln!(
        "{} window error: {}",
        options.logPrefix,
        event.message
    );
}

pub fn handle_unhandled_rejection(reason_value: &Value, error: Option<&TraceJsError>) {
    let error_class = error
        .filter(|error| !error.name.is_empty())
        .map(|error| error.name.clone())
        .unwrap_or_else(|| {
            if reason_value.is_string() {
                "string".to_string()
            } else {
                "Error".to_string()
            }
        });
    trace_key_event(
        "window:unhandled-rejection",
        Some(&json!({
            "status": "failed",
            "errorName": error_class,
        })),
    );
    let options = lock_state().options.clone();
    if let Some(callback) = &options.onRendererError {
        callback(&TraceRendererError::Rejection {
            reason: reason_value.clone(),
        });
    }
    eprintln!(
        "{} unhandled rejection: {}",
        options.logPrefix,
        rejection_text(reason_value)
    );
}

pub fn capture_console_message(level: &str, args: &[Value]) {
    let (capture_installed, enabled, last_key, last_at) = {
        let state = lock_state();
        (
            state.capture_installed,
            state.enabled,
            state.last_console_key.clone(),
            state.last_console_at,
        )
    };
    if !capture_installed || !enabled {
        return;
    }
    let message = args
        .iter()
        .map(stringify_arg)
        .collect::<Vec<_>>()
        .join(" ");
    let key = format!("{level}:{message}");
    let now = now_ms();
    if key != last_key || now - last_at > CONSOLE_REPEAT_WINDOW_MS {
        let detail = if args.len() > 1 {
            Some(Value::Array(args.to_vec()))
        } else {
            args.first().cloned()
        };
        trace_client_log(level, &message, detail.as_ref());
    }
    let mut state = lock_state();
    state.last_console_key = key;
    state.last_console_at = now;
}

fn stringify_arg(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null | Value::Bool(_) | Value::Number(_) => value.to_string(),
        Value::Array(_) | Value::Object(_) => value.to_string(),
    }
}

pub fn rejection_text(reason: &Value) -> String {
    match reason {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => {
            if let Some(value) = number.as_f64() {
                format_js_num(value)
            } else {
                number.to_string()
            }
        }
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => text.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

pub fn trace_to_jsonl_list(list: &[Value]) -> String {
    list.iter()
        .map(|entry| entry.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn trace_tail_start(
    entry_json: &[String],
    entry_bytes: &[usize],
    max_entries: usize,
    max_total_utf8_bytes: usize,
) -> usize {
    let mut start = entry_json.len();
    let mut bytes = 0usize;
    while start > 0 && entry_json.len() - start < max_entries {
        let next = bytes
            + entry_bytes[start - 1]
            + usize::from(start < entry_json.len());
        if next > max_total_utf8_bytes {
            break;
        }
        bytes = next;
        start -= 1;
    }
    start
}

pub fn trace_to_jsonl() -> String {
    let state = lock_state();
    let entry_json: Vec<String> = state.entry_json.iter().cloned().collect();
    let entry_bytes: Vec<usize> = state.entry_bytes.iter().cloned().collect();
    let start = trace_tail_start(
        &entry_json,
        &entry_bytes,
        MAX_ENTRIES,
        MAX_TOTAL_UTF8_BYTES,
    );
    entry_json[start..].join("\n")
}

pub fn trace_to_jsonl_entries(entries: &[TraceEntry]) -> String {
    entries
        .iter()
        .map(|entry| trace_entry_to_value(entry).to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn session_export_trace_to_jsonl() -> String {
    let state = lock_state();
    state
        .export_entry_json
        .iter()
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn download_trace_log(entries: Option<&[TraceEntry]>) -> String {
    match entries {
        Some(entries) => trace_to_jsonl_entries(entries),
        None => trace_to_jsonl(),
    }
}

pub fn trace_file_name_from(ts_ms: f64) -> String {
    let options = lock_state().options.clone();
    let ms = ts_ms as i64;
    let seconds = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = seconds.div_euclid(86_400);
    let second_of_day = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    let hours = second_of_day / 3600;
    let minutes = (second_of_day % 3600) / 60;
    let seconds = second_of_day % 60;
    let stamp = format!(
        "{year:04}-{month:02}-{day:02}T{hours:02}-{minutes:02}-{seconds:02}-{millis:03}Z"
    );
    format!("{}-{stamp}.jsonl", options.logFilePrefix)
}

pub fn traceEntries() -> Vec<TraceEntry> {
    trace_entries()
}
pub fn traceRawJson(id: f64) -> Option<String> {
    trace_raw_json(id)
}
pub fn clearTrace() {
    clear_trace()
}
pub fn isTraceEnabled() -> bool {
    is_trace_enabled()
}
pub fn setTraceEnabled(enabled: bool) {
    set_trace_enabled(enabled)
}
pub fn sanitizeForTrace(value: &Value) -> Value {
    sanitize_for_trace(value)
}
pub fn traceRestRequest(info: &RestRequestInfo) {
    trace_rest_request(info)
}
pub fn traceRestResponse(info: &RestResponseInfo) {
    trace_rest_response(info)
}
pub fn traceRestFailure(info: &RestFailureInfo) {
    trace_rest_failure(info)
}
pub fn traceRestAbort(info: &RestAbortInfo) {
    trace_rest_abort(info)
}
pub fn traceHttpExchange(requestId: &str) -> HttpExchange {
    trace_http_exchange(requestId)
}
pub fn formatTraceTime(ts: f64) -> String {
    format_trace_time(ts)
}
pub fn traceWsLifecycle(event: &str, detail: Option<&Value>) {
    trace_ws_lifecycle(event, detail)
}
pub fn traceWsOut(frame: Option<&Value>) {
    trace_ws_out(frame)
}
pub fn traceWsIn(frame: Option<&Value>) {
    trace_ws_in(frame)
}
pub fn traceClientEvent(label: &str, detail: Option<&Value>) {
    trace_client_event(label, detail)
}
pub fn traceKeyEvent(event: &str, info: Option<&Value>) {
    trace_key_event(event, info)
}
pub fn configureTrace(options: TraceOptions) {
    configure_trace(options)
}
pub fn reportRendererException(error: &TraceJsError, info: &str) {
    report_renderer_exception(error, info)
}
pub fn installClientErrorCapture() -> Box<dyn Fn()> {
    install_client_error_capture()
}
pub fn rejectionText(reason: &Value) -> String {
    rejection_text(reason)
}
pub fn downloadTraceLog(entries: Option<&[TraceEntry]>) -> String {
    download_trace_log(entries)
}
pub fn traceToJsonl() -> String {
    trace_to_jsonl()
}
pub fn sessionExportTraceToJsonl() -> String {
    session_export_trace_to_jsonl()
}

#[cfg(test)]
mod trace_tests {
    use super::*;
    use serde_json::json;

    fn trace_test_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|p| p.into_inner())
    }

    #[core::prelude::v1::test]
    fn redacts_sensitive_keys() {
        let _guard = trace_test_lock();
        for key in [
            "apiKey",
            "api_key",
            "X-Api-Key",
            "Authorization",
            "access_token",
            "password",
            "Cookie",
            "userEmail",
            "phone",
            "avatarUrl",
            "nickname",
            "secretValue",
            "credential",
        ] {
            assert!(is_sensitive_key(key), "{key}");
        }
        for key in ["name", "title", "count", "workspace_id"] {
            assert!(!is_sensitive_key(key), "{key}");
        }
    }

    #[core::prelude::v1::test]
    fn sanitizes_strings_arrays_and_objects() {
        let _guard = trace_test_lock();
        assert_eq!(sanitize_for_trace(&json!("short")), json!("short"));
        let long = "a ".repeat(300);
        assert_eq!(
            sanitize_for_trace(&json!(long)),
            json!(format!("{}… [+100 chars]", "a ".repeat(250)))
        );
        let base64ish = "A".repeat(200);
        assert_eq!(
            sanitize_for_trace(&json!(base64ish)),
            json!("[base64-like, 200 chars omitted]")
        );
        assert_eq!(
            sanitize_for_trace(&json!(199_usize.to_string()))
                .as_str()
                .unwrap()
                .len(),
            3
        );

        let array: Vec<usize> = (0..55).collect();
        let sanitized = sanitize_for_trace(&json!(array));
        let items = sanitized.as_array().unwrap();
        assert_eq!(items.len(), 51);
        assert_eq!(items[50], json!("[+5 more items]"));

        let mut object = Map::new();
        object.insert("apiKey".to_string(), json!("secret"));
        for index in 0..55 {
            object.insert(format!("k{index}"), json!(index));
        }
        let sanitized = sanitize_for_trace(&Value::Object(object));
        let record = sanitized.as_object().unwrap();
        assert_eq!(record.len(), 51);
        assert_eq!(record["apiKey"], json!("[redacted]"));
        assert_eq!(record["_truncatedKeys"], json!(6));

        let mut deep = json!(1);
        for _ in 0..8 {
            deep = json!({ "next": deep });
        }
        let sanitized = sanitize_for_trace(&deep);
        let rendered = sanitized.to_string();
        assert!(rendered.contains("[max depth]"));
    }

    #[core::prelude::v1::test]
    fn formats_times_and_jsonl() {
        let _guard = trace_test_lock();
        assert_eq!(format_trace_time_parts(9, 5, 3, 7), "09:05:03.007");
        assert_eq!(trace_to_jsonl_list(&[]), "");
        assert_eq!(
            trace_to_jsonl_list(&[json!({"a": 1}), json!({"b": 2})]),
            "{\"a\":1}\n{\"b\":2}"
        );
        let entries: Vec<String> = (0..5).map(|i| format!("{{\"i\":{i}}}")).collect();
        let bytes: Vec<usize> = entries.iter().map(String::len).collect();
        assert_eq!(trace_tail_start(&entries, &bytes, 500, 1024), 0);
        assert_eq!(trace_tail_start(&entries, &bytes, 2, 1024), 3);
        let capped = trace_tail_start(&entries, &bytes, 500, 15);
        assert!(capped > 0);
    }

    #[core::prelude::v1::test]
    fn traces_rest_ws_export_rings_and_exchange() {
        let _guard = trace_test_lock();
        set_trace_enabled(false);
        clear_trace();
        set_trace_enabled(true);
        set_trace_paused(false);

        trace_rest_request(&RestRequestInfo {
            method: "POST".into(),
            path: "/sessions".into(),
            url: "http://test/api/v1/sessions?limit=5".into(),
            requestId: Some("req_1".into()),
            headers: Some(json!({"X-Request-Id":"req_1"})),
            body: Some(json!({"title":"hello"})),
            queueMs: Some(40.0),
        });
        let pending = trace_http_exchange("req_1");
        assert_eq!(pending.method.as_deref(), Some("POST"));
        assert_eq!(pending.queueMs, Some(40.0));
        assert!(pending.endedAt.is_none());

        trace_rest_response(&RestResponseInfo {
            method: "POST".into(),
            path: "/sessions".into(),
            requestId: Some("req_1".into()),
            status: 404.0,
            statusText: Some("Not Found".into()),
            headers: Some(json!({"content-type":"application/json"})),
            durationMs: 12.0,
            code: 40401.0,
            msg: "session not found".into(),
            envelopeRequestId: Some("req_1".into()),
            details: Some(json!({"field":"id"})),
            data: Some(Value::Null),
            queueMs: None,
        });
        let exchange = trace_http_exchange("req_1");
        assert_eq!(exchange.status, Some(404.0));
        assert_eq!(exchange.statusText.as_deref(), Some("Not Found"));
        assert_eq!(exchange.code, Some(40401.0));
        assert_eq!(exchange.durationMs, Some(12.0));
        assert_eq!(exchange.queueMs, Some(40.0));
        assert_eq!(
            exchange.responseBody,
            Some(json!({
                "code": 40401,
                "msg": "session not found",
                "request_id": "req_1",
                "details": {"field": "id"},
                "data": null
            }))
        );

        trace_rest_request(&RestRequestInfo {
            method: "GET".into(),
            path: "/sessions/s1/status".into(),
            url: "http://test/api/v1/sessions/s1/status".into(),
            requestId: Some("req_3".into()),
            ..Default::default()
        });
        assert_eq!(trace_entries()[2].sessionId.as_deref(), Some("s1"));

        trace_rest_abort(&RestAbortInfo {
            method: "GET".into(),
            path: "/tasks".into(),
            requestId: Some("req_5".into()),
            durationMs: 5.0,
            queueMs: Some(30.0),
        });
        let abort = trace_http_exchange("req_5");
        assert!(abort.cancelled);
        assert_eq!(abort.durationMs, Some(5.0));

        trace_rest_failure(&RestFailureInfo {
            method: "GET".into(),
            path: "/tasks".into(),
            requestId: Some("req_2".into()),
            phase: "parse".into(),
            status: Some(502.0),
            statusText: Some("Bad Gateway".into()),
            headers: None,
            durationMs: 8.0,
            error: "Unexpected token <".into(),
            bodyPreview: Some("<html>bad gateway</html>".into()),
            queueMs: None,
        });
        let failure = trace_http_exchange("req_2");
        assert_eq!(failure.failure, Some(json!({
            "phase": "parse",
            "error": "Unexpected token <",
            "bodyPreview": "<html>bad gateway</html>"
        })));

        trace_ws_in(Some(&json!({
            "type": "task",
            "session_id": "sess_1",
            "agent_id": "main",
            "task_id": "bash-k3f9x2ab",
            "kind": "shell",
            "status": "ended",
            "outcome": "failed",
            "description": "npm run dev"
        })));
        let last = trace_entries().last().cloned().unwrap();
        assert_eq!(
            last.label,
            "← task (main bash-k3f9x2ab shell ended/failed \"npm run dev\")"
        );
        assert_eq!(last.sessionId.as_deref(), Some("sess_1"));

        trace_client_event("during", None);
        trace_key_event("ws:connection", Some(&json!({"status":"connected"})));
        assert_eq!(
            trace_entries()
                .iter()
                .rev()
                .take(2)
                .map(|entry| entry.kind.as_str())
                .collect::<Vec<_>>(),
            vec!["client:key", "client:event"]
        );
        assert!(session_export_trace_to_jsonl().contains("\"event\":\"ws:connection\""));

        set_trace_enabled(false);
        assert_eq!(trace_entries().len(), 0);
        assert!(session_export_trace_to_jsonl().contains("ws:connection"));
        clear_trace();
        assert_eq!(session_export_trace_to_jsonl(), "");
    }

    #[core::prelude::v1::test]
    fn keeps_unsanitized_raw_and_bounds_export_ring() {
        let _guard = trace_test_lock();
        set_trace_enabled(true);
        set_trace_paused(false);
        clear_trace();
        let output = "x".repeat(2000);
        trace_ws_in(Some(&json!({
            "type": "transcript.ops",
            "session_id": "sess_1",
            "payload": {"seq": 7, "agent_id": "main", "token": "secret-value", "output": output}
        })));
        let entry = trace_entries()[0].clone();
        assert_eq!(entry.sessionId.as_deref(), Some("sess_1"));
        assert_eq!(entry.agentId.as_deref(), Some("main"));
        assert_eq!(entry.seq, Some(7.0));
        let raw = trace_raw_json(entry.id).unwrap();
        assert!(raw.contains("secret-value"));
        assert!(raw.contains(&output));
        let jsonl = trace_to_jsonl();
        assert!(!jsonl.contains("secret-value"));
        assert!(!jsonl.contains(&output));

        clear_trace();
        for index in 0..501 {
            trace_key_event(
                "ws:connection",
                Some(&json!({"status": index.to_string()})),
            );
        }
        let lines: Vec<Value> = session_export_trace_to_jsonl()
            .split('\n')
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 500);
        assert_eq!(lines[0]["status"], "1");
        assert_eq!(lines[499]["status"], "500");

        clear_trace();
        set_trace_paused(true);
        trace_key_event("ws:connection", Some(&json!({"status":"paused"})));
        assert_eq!(trace_entries().len(), 0);
        assert!(session_export_trace_to_jsonl().contains("paused"));
        set_trace_paused(false);

        clear_trace();
        for index in 0..600 {
            trace_client_event(
                &format!("event-{index}"),
                Some(&json!({"pad": "x.".repeat(240)})),
            );
        }
        assert_eq!(trace_entries().len(), 600);
        let jsonl = trace_to_jsonl();
        let lines: Vec<&str> = jsonl.split('\n').collect();
        assert!(lines.len() < 500);
        assert!(jsonl.len() <= MAX_TOTAL_UTF8_BYTES);
        assert!(lines.last().unwrap().contains("event-599"));
    }

    #[core::prelude::v1::test]
    fn handles_console_capture_and_rejection_text() {
        let _guard = trace_test_lock();
        set_trace_enabled(true);
        clear_trace();
        let dispose = install_client_error_capture();
        capture_console_message("warn", &[json!("render warning")]);
        capture_console_message("warn", &[json!("render warning")]);
        capture_console_message("warn", &[json!("another warning")]);
        let labels: Vec<String> = trace_entries().iter().map(|entry| entry.label.clone()).collect();
        assert_eq!(labels, vec!["⚠ render warning", "⚠ another warning"]);
        dispose();
        assert_eq!(rejection_text(&json!("nope")), "nope");
        assert_eq!(rejection_text(&json!(42)), "42");
        assert_eq!(rejection_text(&json!({})), "[object Object]");
        clear_trace();
        set_trace_enabled(false);
    }
}

pub fn read_debug_mode_lock_source(search: &str) -> Option<&'static str> {
    let trimmed = search.trim_start_matches('?');
    for pair in trimmed.split('&') {
        let mut kv = pair.splitn(2, '=');
        let k = kv.next()?;
        let v = kv.next().unwrap_or("");
        if k == "kimi_debug" && v == "1" {
            return Some("KIMI_CODE_DEBUG");
        }
        if k == "debug" && v == "1" {
            return Some("?debug=1");
        }
    }
    None
}

pub fn clear_entries() {
    let mut state = lock_state();
    clear_entries_locked(&mut state);
}

pub fn drop_raw(id: f64) {
    let mut state = lock_state();
    if let Some(pos) = state.raw_json.iter().position(|(k, _)| *k == id) {
        let (_, json) = state.raw_json.remove(pos);
        state.raw_total_chars = state.raw_total_chars.saturating_sub(json.len());
    }
}

pub fn keep_raw(id: f64, raw: &Value) {
    let mut state = lock_state();
    if !state.enabled {
        return;
    }
    let Ok(json) = serde_json::to_string(raw) else {
        return;
    };
    if json.len() > MAX_RAW_JSON_CHARS {
        return;
    }
    state.raw_total_chars += json.len();
    state.raw_json.push((id, json));
    while state.raw_total_chars > MAX_RAW_JSON_CHARS && !state.raw_json.is_empty() {
        let (_, removed) = state.raw_json.remove(0);
        state.raw_total_chars = state.raw_total_chars.saturating_sub(removed.len());
    }
}

pub fn push(mut entry: TraceEntry, raw: Option<&Value>) {
    let mut state = lock_state();
    if state.paused {
        return;
    }
    entry.id = state.next_id;
    state.next_id += 1.0;
    entry.ts = now_ms();
    entry.kind = sanitize_trace_string(&entry.kind);
    entry.label = sanitize_trace_string(&entry.label);
    entry.sessionId = entry.sessionId.map(|s| sanitize_trace_string(&s));
    entry.agentId = entry.agentId.map(|s| sanitize_trace_string(&s));
    entry.detail = entry.detail.as_ref().and_then(|d| detail_of(Some(d)));
    let json = trace_entry_to_value(&entry).to_string();
    let bytes = json.len();
    if bytes > MAX_TOTAL_UTF8_BYTES {
        return;
    }
    let id = entry.id;
    state.entries.push_back(entry);
    state.entry_json.push_back(json);
    state.entry_bytes.push_back(bytes);
    state.total_utf8_bytes += bytes;
    while state.entries.len() > MAX_BUFFERED_ENTRIES || state.total_utf8_bytes > MAX_BUFFERED_UTF8_BYTES {
        let _ = state.entry_json.pop_front();
        if let Some(removed) = state.entries.pop_front() {
            if let Some(pos) = state.raw_json.iter().position(|(k, _)| *k == removed.id) {
                let (_, rjson) = state.raw_json.remove(pos);
                state.raw_total_chars = state.raw_total_chars.saturating_sub(rjson.len());
            }
        }
        state.total_utf8_bytes = state
            .total_utf8_bytes
            .saturating_sub(state.entry_bytes.pop_front().unwrap_or(0));
    }
    if let Some(raw_val) = raw {
        if state.enabled {
            if let Ok(rjson) = serde_json::to_string(raw_val) {
                if rjson.len() <= MAX_RAW_JSON_CHARS {
                    state.raw_total_chars += rjson.len();
                    state.raw_json.push((id, rjson));
                    while state.raw_total_chars > MAX_RAW_JSON_CHARS && !state.raw_json.is_empty() {
                        let (_, removed) = state.raw_json.remove(0);
                        state.raw_total_chars = state.raw_total_chars.saturating_sub(removed.len());
                    }
                }
            }
        }
    }
    state.version += 1.0;
}

pub fn schedule_version_bump() {
    let mut state = lock_state();
    state.version += 1.0;
}

pub fn record_of(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

pub fn raw_record_of(entry: &TraceEntry) -> Map<String, Value> {
    let raw = trace_raw_json(entry.id);
    if let Some(text) = raw {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text) {
            return map;
        }
    }
    entry
        .detail
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

pub fn string_of(value: &Value) -> Option<&str> {
    value.as_str()
}

pub fn headers_of(value: &Value) -> Option<Map<String, Value>> {
    let obj = value.as_object()?;
    let mut out = Map::new();
    for (k, v) in obj {
        if v.is_string() {
            out.insert(k.clone(), v.clone());
        }
    }
    Some(out)
}

pub fn clip(value: &str, max: usize) -> String {
    let count = value.chars().count();
    if count <= max {
        return value.to_string();
    }
    let keep = max.saturating_sub(1);
    let mut out: String = value.chars().take(keep).collect();
    out.push('…');
    out
}

pub fn sync_console_capture() -> bool {
    let state = lock_state();
    state.capture_installed && state.enabled
}
