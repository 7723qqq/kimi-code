//! Port of `packages/app-core/src/composables/useContextInspector.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::sync::atomic::{AtomicBool, Ordering};
use crate::packages::app_core::src::lib::safe_storage::safe_get_json;
use crate::packages::app_core::src::lib::storage::storage_key;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-core/src/composables/useContextInspector.ts";
pub const TS_LINES: usize = 17;

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("setContextInspectorEnabled", "function"),
    ("useContextInspector", "function"),
];

static CONTEXT_INSPECTOR_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn init_context_inspector_from_storage(storage: &dyn crate::packages::app_core::src::lib::safe_storage::StringStorage) -> bool {
    let enabled = safe_get_json(storage, storage_key("contextInspector").unwrap_or("kimi-web.context-inspector"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    CONTEXT_INSPECTOR_ENABLED.store(enabled, Ordering::Relaxed);
    enabled
}

pub fn context_inspector_enabled() -> bool {
    CONTEXT_INSPECTOR_ENABLED.load(Ordering::Relaxed)
}

pub fn set_context_inspector_enabled(enabled: bool) {
    CONTEXT_INSPECTOR_ENABLED.store(enabled, Ordering::Relaxed);
}

pub struct ContextInspectorState {
    pub contextInspectorEnabled: bool,
}

pub fn use_context_inspector() -> ContextInspectorState {
    ContextInspectorState {
        contextInspectorEnabled: context_inspector_enabled(),
    }
}


pub fn inspector_role_label(locale: Locale, role: &str) -> String {
    match role {
        "system" => t(locale, "inspector.role.system"),
        "definition" => t(locale, "inspector.role.definition"),
        "user" => t(locale, "inspector.role.user"),
        "reminder" => t(locale, "inspector.role.reminder"),
        "skill" => t(locale, "inspector.role.skill"),
        "assistant" => t(locale, "inspector.role.assistant"),
        "tool" => t(locale, "inspector.role.tool"),
        "compaction" => t(locale, "inspector.role.compaction"),
        _ => t(locale, "inspector.role.unknown"),
    }
    .to_string()
}

pub fn context_item_label(locale: Locale, item: &ContextItemRow) -> String {
    match item.segment.as_str() {
        "thinking" => return t(locale, "inspector.segment.thinking").to_string(),
        "reply" => return t(locale, "inspector.segment.reply").to_string(),
        "tool_call" => return t(locale, "inspector.segment.tool_call").to_string(),
        _ => {}
    }
    inspector_role_label(locale, &item.role)
}

pub fn context_time_label(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (_, _, _, hh, mm) = local_civil_from_unix_secs(secs);
    format!("{:02}:{:02}:{:02}", hh, mm, secs.rem_euclid(60))
}

pub fn context_source_text(detail: &Value) -> String {
    match detail.get("raw") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => serde_json::to_string_pretty(other).unwrap_or_default(),
        None => String::new(),
    }
}

pub fn context_param_kind(prop: &Value) -> String {
    match prop.get("type") {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" | "),
        Some(Value::String(s)) => s.clone(),
        _ => {
            if prop.get("enum").map(Value::is_array).unwrap_or(false) {
                "enum".to_string()
            } else {
                "unknown".to_string()
            }
        }
    }
}

pub fn context_path_hash(path: &str) -> usize {
    let mut hash: usize = 0xcbf29ce484222325;
    for b in path.bytes() {
        hash ^= b as usize;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub fn context_group_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn context_part_text(part: &Value) -> String {
    let kind = part.get("kind").and_then(Value::as_str).unwrap_or("");
    let name = part.get("name").and_then(Value::as_str).unwrap_or("");
    if kind == "text" || kind == "think" {
        if let Some(text) = part.get("text").and_then(Value::as_str) {
            return if name.is_empty() {
                text.to_string()
            } else {
                format!("# {name}\n\n{text}")
            };
        }
    }
    let body = match part.get("data") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => serde_json::to_string_pretty(other).unwrap_or_default(),
        None => String::new(),
    };
    if name.is_empty() {
        body
    } else if body.is_empty() {
        name.to_string()
    } else {
        format!("{name}\n{body}")
    }
}

pub fn context_item_text(detail: &Value) -> String {
    if let Some(raw) = detail.get("raw").and_then(Value::as_str) {
        return raw.to_string();
    }
    detail
        .get("parts")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .map(context_part_text)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n")
        })
        .unwrap_or_default()
}

pub fn parse_context_rows(data: &Value, key: &str) -> Vec<ContextItemRow> {
    data.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|it| ContextItemRow {
                    id: it.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    role: it.get("role").and_then(Value::as_str).unwrap_or("").to_string(),
                    segment: it.get("segment").and_then(Value::as_str).unwrap_or("").to_string(),
                    sequence: it.get("sequence").and_then(Value::as_i64),
                    name: it.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                    preview: it
                        .get("preview")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    tokens: it.get("tokens").and_then(Value::as_i64).unwrap_or(0),
                    has_media: it.get("has_media").and_then(Value::as_bool).unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn fetch_context_data(
    http: &Http,
    session_id: &str,
    agent_id: &str,
    roles: &[String],
    offset: i64,
    count: i64,
) -> Result<(Value, Vec<ContextItemRow>, Vec<ContextItemRow>, i64, bool), String> {
    let mut query = format!("/api/v1/sessions/{session_id}/context/items?agent_id={agent_id}");
    for role in roles {
        query.push_str(&format!("&role={}", url_escape_segment(role)));
    }
    let count = count.max(1);
    let mut items: Vec<ContextItemRow> = Vec::new();
    let mut last = Value::Null;
    let mut start = offset;
    while start < offset + count {
        let limit = (offset + count - start).min(500).max(1);
        let data = http.request("GET", &format!("{query}&offset={start}&limit={limit}"), None)?;
        items.extend(parse_context_rows(&data, "items"));
        last = data;
        start += limit;
    }
    let tools = parse_context_rows(&last, "tools");
    let summary = last.get("summary").cloned().unwrap_or(Value::Null);
    let total = last
        .get("total")
        .and_then(Value::as_i64)
        .unwrap_or(items.len() as i64);
    let has_more = last.get("has_more").and_then(Value::as_bool).unwrap_or(false);
    Ok((summary, tools, items, total, has_more))
}
