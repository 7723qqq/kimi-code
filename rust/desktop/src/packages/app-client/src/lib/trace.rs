//! Port of `packages/app-client/src/lib/trace.ts` (849 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/lib/trace.ts";
pub const TS_LINES: usize = 849;

pub const TS_FUNCTIONS: &[&str] = &["isTraceEnabled", "setTraceEnabled", "traceEntries", "traceRawJson", "clearTrace", "sanitizeForTrace", "traceRestRequest", "traceRestResponse", "traceRestFailure", "traceRestAbort", "traceHttpExchange", "formatTraceTime", "traceWsLifecycle", "traceWsOut", "traceWsIn", "traceClientEvent", "traceKeyEvent", "configureTrace", "reportRendererException", "installClientErrorCapture", "rejectionText", "downloadTraceLog", "traceToJsonl", "sessionExportTraceToJsonl"];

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceEntry {
    pub id: f64,
    pub ts: f64,
    pub source: TraceSource,
    pub kind: String,
    pub label: String,
    pub sessionId: String,
    pub agentId: String,
    pub method: String,
    pub path: String,
    pub eventType: String,
    pub seq: f64,
    pub status: f64,
    pub code: f64,
    pub requestId: String,
    pub durationMs: f64,
    pub detail: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportTraceMetadata {
    pub sessionId: String,
    pub info: String,
    pub status: String,
    pub busy: bool,
    pub operation: String,
    pub seq: f64,
    pub durationMs: f64,
    pub messageCount: f64,
    pub contentCount: f64,
    pub mediaCount: f64,
    pub sessionCount: f64,
    pub workspaceCount: f64,
    pub promptId: String,
    pub zipBytes: f64,
    pub errorName: String,
    pub errorCode: f64,
    pub requestId: String,
    pub phase: String,
    pub httpStatus: f64,
    pub fatal: bool,
    pub line: f64,
    pub col: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportTraceEntry {
    pub ts: f64,
    pub event: ExportTraceEvent,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HttpExchange {
    pub requestId: String,
    pub method: String,
    pub path: String,
    pub url: String,
    pub queueMs: f64,
    pub sentAt: f64,
    pub endedAt: f64,
    pub durationMs: f64,
    pub cancelled: bool,
    pub status: f64,
    pub statusText: String,
    pub code: f64,
    pub msg: String,
    pub requestHeaders: Value,
    pub requestBody: Value,
    pub responseHeaders: Value,
    pub responseBody: Value,
    pub failure: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceOptions {
    pub logPrefix: String,
    pub logFilePrefix: String,
    pub ignoreWindowError: Value,
    pub onRendererError: Value,
}
pub type TraceSource = String;
pub const TRACE_SOURCE_VALUES: &[&str] = &["rest", "ws", "client"];
pub type ExportTraceEvent = Value;
pub type ClientLogLevel = String;
pub const CLIENT_LOG_LEVEL_VALUES: &[&str] = &["error", "warn", "log", "info", "debug"];
pub type TraceRendererError = Value;

pub const MAX_ENTRIES: usize = 500;
pub const MAX_TOTAL_UTF8_BYTES: usize = 256 * 1024;
pub const MAX_STRING: usize = 500;
pub const MAX_ARRAY_ITEMS: usize = 50;
pub const MAX_OBJECT_KEYS: usize = 50;
pub const MAX_DEPTH: usize = 6;

/// `SENSITIVE_KEY_RE` as a case-insensitive keyword list: a key containing any
/// of these fragments is redacted.
pub const SENSITIVE_KEY_FRAGMENTS: &[&str] = &[
    "apikey", "api_key", "api-key", "authorization", "token", "secret", "password", "cookie",
    "credential", "email", "phone", "nickname", "avatar",
];

pub fn is_sensitive_key(key: &str) -> bool {
    let lowered = key.to_lowercase();
    // `api[_-]?key` matches apiKey, api_key and api-key.
    let compact: String = lowered.chars().filter(|ch| *ch != '_' && *ch != '-').collect();
    if compact.contains("apikey") {
        return true;
    }
    SENSITIVE_KEY_FRAGMENTS
        .iter()
        .filter(|fragment| !fragment.starts_with("api"))
        .any(|fragment| lowered.contains(fragment))
}

/// `BASE64ISH_RE`: 200+ characters drawn from the base64 alphabet.
pub fn is_base64ish(value: &str) -> bool {
    value.chars().count() >= 200
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '=' | '_' | '-'))
}

/// `sanitizeForTrace`: recursively bounds and redacts a value for logging.
pub fn sanitize_for_trace(value: &Value) -> Value {
    sanitize_at(value, 0)
}

fn sanitize_at(value: &Value, depth: usize) -> Value {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::String(text) => {
            if is_base64ish(text) {
                return Value::String(format!("[base64-like, {} chars omitted]", text.chars().count()));
            }
            let len = text.chars().count();
            if len > MAX_STRING {
                let head: String = text.chars().take(MAX_STRING).collect();
                return Value::String(format!("{head}… [+{} chars]", len - MAX_STRING));
            }
            value.clone()
        }
        Value::Array(items) => {
            if depth >= MAX_DEPTH {
                return Value::String("[max depth]".to_string());
            }
            let mut out: Vec<Value> = items.iter().take(MAX_ARRAY_ITEMS).map(|item| sanitize_at(item, depth + 1)).collect();
            if items.len() > MAX_ARRAY_ITEMS {
                out.push(Value::String(format!("[+{} more items]", items.len() - MAX_ARRAY_ITEMS)));
            }
            Value::Array(out)
        }
        Value::Object(entries) => {
            if depth >= MAX_DEPTH {
                return Value::String("[max depth]".to_string());
            }
            let mut out = serde_json::Map::new();
            for (key, entry) in entries.iter().take(MAX_OBJECT_KEYS) {
                out.insert(
                    key.clone(),
                    if is_sensitive_key(key) { Value::String("[redacted]".to_string()) } else { sanitize_at(entry, depth + 1) },
                );
            }
            if entries.len() > MAX_OBJECT_KEYS {
                out.insert("_truncatedKeys".to_string(), Value::from(entries.len() - MAX_OBJECT_KEYS));
            }
            Value::Object(out)
        }
    }
}

/// `formatTraceTime`: local `HH:MM:SS.mmm` from a millisecond timestamp, given
/// the local hour/minute/second/millisecond parts.
pub fn format_trace_time_parts(hours: u32, minutes: u32, seconds: u32, millis: u32) -> String {
    format!("{hours:02}:{minutes:02}:{seconds:02}.{millis:03}")
}

/// `traceToJsonl` for an explicit list: one JSON object per line.
pub fn trace_to_jsonl(list: &[Value]) -> String {
    list.iter().map(|entry| entry.to_string()).collect::<Vec<_>>().join("\n")
}

/// The byte-capped tail selection used for the live buffer: walk entries from
/// the newest backwards while the joined JSONL stays under the byte cap.
pub fn trace_tail_start(entry_json: &[String], entry_bytes: &[usize], max_entries: usize, max_total_utf8_bytes: usize) -> usize {
    let mut start = entry_json.len();
    let mut bytes = 0usize;
    while start > 0 && entry_json.len() - start < max_entries {
        let next = bytes + entry_bytes[start - 1] + if start < entry_json.len() { 1 } else { 0 };
        if next > max_total_utf8_bytes {
            break;
        }
        bytes = next;
        start -= 1;
    }
    start
}

#[cfg(test)]
mod trace_tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn redacts_sensitive_keys() {
        for key in ["apiKey", "api_key", "X-Api-Key", "Authorization", "access_token", "password", "Cookie", "userEmail", "phone", "avatarUrl", "nickname", "secretValue", "credential"] {
            assert!(is_sensitive_key(key), "{key}");
        }
        for key in ["name", "title", "count", "workspace_id"] {
            assert!(!is_sensitive_key(key), "{key}");
        }
    }

    #[core::prelude::v1::test]
    fn sanitizes_strings_arrays_and_objects() {
        assert_eq!(sanitize_for_trace(&json!("short")), json!("short"));
        let long = "a ".repeat(300);
        assert_eq!(sanitize_for_trace(&json!(long)), json!(format!("{}… [+100 chars]", "a ".repeat(250))));
        let base64ish = "A".repeat(200);
        assert_eq!(sanitize_for_trace(&json!(base64ish)), json!("[base64-like, 200 chars omitted]"));
        assert_eq!(sanitize_for_trace(&json!(199_usize.to_string())).as_str().unwrap().len(), 3);

        let array: Vec<usize> = (0..55).collect();
        let sanitized = sanitize_for_trace(&json!(array));
        let items = sanitized.as_array().unwrap();
        assert_eq!(items.len(), 51);
        assert_eq!(items[50], json!("[+5 more items]"));

        let mut object = serde_json::Map::new();
        for index in 0..55 {
            object.insert(format!("k{index}"), json!(index));
        }
        object.insert("apiKey".to_string(), json!("secret"));
        let sanitized = sanitize_for_trace(&Value::Object(object));
        let record = sanitized.as_object().unwrap();
        assert_eq!(record.len(), 51);
        assert_eq!(record["apiKey"], json!("[redacted]"));
        assert_eq!(record["_truncatedKeys"], json!(6));

        // Depth cap.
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
        assert_eq!(format_trace_time_parts(9, 5, 3, 7), "09:05:03.007");
        assert_eq!(trace_to_jsonl(&[]), "");
        assert_eq!(trace_to_jsonl(&[json!({"a": 1}), json!({"b": 2})]), "{\"a\":1}\n{\"b\":2}");
        let entries: Vec<String> = (0..5).map(|i| format!("{{\"i\":{i}}}")).collect();
        let bytes: Vec<usize> = entries.iter().map(String::len).collect();
        assert_eq!(trace_tail_start(&entries, &bytes, 500, 1024), 0);
        assert_eq!(trace_tail_start(&entries, &bytes, 2, 1024), 3);
        let capped = trace_tail_start(&entries, &bytes, 500, 15);
        assert!(capped > 0);
    }
}
