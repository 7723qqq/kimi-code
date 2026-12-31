//! Port of `apps/desktop/src/renderer/inspector/ContextItemDialog.vue` (242 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/inspector/ContextItemDialog.vue";
pub const TS_LINES: usize = 242;
pub const KEY_NAV_DEBOUNCE_MS: u64 = 160;

pub const TS_FUNCTIONS: &[&str] = &[
    "itemDialogTitle",
    "sourceJsonText",
    "copyLabelKey",
    "extractToolDefinition",
    "navigateDirectionForKey",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sessionId: String,
    pub item: Value,
    pub label: String,
    pub index: isize,
    pub total: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolParamSpec {
    pub name: String,
    pub kind: String,
    pub required: bool,
    pub description: String,
    pub extra: serde_json::Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolDefinitionView {
    pub description: String,
    pub parameters: Vec<ToolParamSpec>,
    pub extra_schema: serde_json::Map<String, Value>,
}

pub fn item_dialog_title(sequence: Option<i64>, label: &str, name: Option<&str>) -> String {
    let mut parts = Vec::new();
    if let Some(seq) = sequence {
        parts.push(format!("#{seq}"));
    }
    if !label.is_empty() {
        parts.push(label.to_string());
    }
    if let Some(n) = name.filter(|s| !s.is_empty()) {
        parts.push(n.to_string());
    }
    parts.join(" · ")
}

pub fn source_json_text(raw: &Value) -> String {
    if let Some(s) = raw.as_str() {
        s.to_string()
    } else {
        serde_json::to_string_pretty(raw).unwrap_or_default()
    }
}

pub fn detail_view_text(detail: &Value, source: bool) -> String {
    if source {
        detail.get("raw").map(source_json_text).unwrap_or_default()
    } else {
        crate::apps::desktop::src::renderer::inspector::contextCopy::context_item_text(detail)
    }
}

pub fn copy_label_key(copy_state: &str, mode: &str, raw_is_string: bool) -> &'static str {
    match copy_state {
        "copied" => "inspector.copied",
        "failed" => "inspector.copyFailed",
        _ if mode == "source" && !raw_is_string => "inspector.copyJson",
        _ => "inspector.copyText",
    }
}

pub fn extract_tool_definition(role: &str, raw: &Value) -> Option<ToolDefinitionView> {
    if role != "definition" {
        return None;
    }
    let root = raw.as_object()?;
    let fn_obj = root
        .get("function")
        .and_then(Value::as_object)
        .filter(|m| !m.is_empty())
        .unwrap_or(root);
    let schema = fn_obj
        .get("parameters")
        .or_else(|| fn_obj.get("input_schema"))
        .or_else(|| fn_obj.get("inputSchema"))
        .and_then(Value::as_object);
    let mut parameters = Vec::new();
    let mut extra_schema = serde_json::Map::new();
    if let Some(schema) = schema {
        let required: HashSet<String> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(props) = schema.get("properties").and_then(Value::as_object) {
            for (name, val) in props {
                let prop = val.as_object();
                let kind = match prop.and_then(|p| p.get("type")) {
                    Some(Value::Array(arr)) => arr
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" | "),
                    Some(Value::String(s)) => s.clone(),
                    _ if prop.and_then(|p| p.get("enum")).map(Value::is_array).unwrap_or(false) => {
                        "enum".to_string()
                    }
                    _ => "unknown".to_string(),
                };
                let description = prop
                    .and_then(|p| p.get("description"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let extra = prop
                    .map(|p| {
                        p.iter()
                            .filter(|(k, _)| k.as_str() != "type" && k.as_str() != "description")
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                parameters.push(ToolParamSpec {
                    name: name.clone(),
                    kind,
                    required: required.contains(name),
                    description,
                    extra,
                });
            }
        }
        for (k, v) in schema {
            if !matches!(k.as_str(), "type" | "properties" | "required") {
                extra_schema.insert(k.clone(), v.clone());
            }
        }
    }
    let description = fn_obj
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Some(ToolDefinitionView {
        description,
        parameters,
        extra_schema,
    })
}

pub fn navigate_direction_for_key(
    key: &str,
    index: isize,
    total: usize,
    has_modifier: bool,
    is_composing: bool,
    in_editable: bool,
    elapsed_since_last_ms: u64,
) -> Option<isize> {
    if is_composing || has_modifier || in_editable || elapsed_since_last_ms < KEY_NAV_DEBOUNCE_MS {
        return None;
    }
    if key == "ArrowLeft" && index > 0 {
        Some(-1)
    } else if key == "ArrowRight" && index >= 0 && (index as usize) + 1 < total {
        Some(1)
    } else {
        None
    }
}

pub fn as_obj(val: &Value) -> serde_json::Map<String, Value> {
    val.as_object().cloned().unwrap_or_default()
}

pub fn reset_copy_state(copy_state: &mut String, timer: &mut Option<u64>) {
    *copy_state = "idle".to_string();
    *timer = None;
}

pub fn load_detail(session_id: &str, item_id: &str, fetch_seq: &mut u64) -> Option<u64> {
    if session_id.is_empty() || item_id.is_empty() {
        return None;
    }
    *fetch_seq += 1;
    Some(*fetch_seq)
}

pub fn copy_current_view(
    has_detail: bool,
    copied: bool,
    copy_state: &mut String,
    timer: &mut Option<u64>,
) -> bool {
    if !has_detail {
        return false;
    }
    *copy_state = if copied { "copied" } else { "failed" }.to_string();
    *timer = Some(1500);
    copied
}

pub fn on_keydown(
    key: &str,
    index: isize,
    total: usize,
    is_composing: bool,
    has_modifier: bool,
    in_editable: bool,
    now_ms: u64,
    last_nav_ms: &mut u64,
) -> Option<isize> {
    let elapsed = now_ms.saturating_sub(*last_nav_ms);
    let dir = navigate_direction_for_key(
        key,
        index,
        total,
        has_modifier,
        is_composing,
        in_editable,
        elapsed,
    )?;
    *last_nav_ms = now_ms;
    Some(dir)
}

pub fn context_item_dialog_el(props: &Props, copy_state: &str, mode: &str) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let seq = props.item.get("sequence").and_then(Value::as_i64);
    let name = props.item.get("name").and_then(Value::as_str);
    let title = item_dialog_title(seq, &props.label, name);
    let body = source_json_text(&props.item);
    div()
        .w(px(560.0))
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_sm().text_color(th.text_strong).child(title))
                .child(
                    div()
                        .text_xs()
                        .text_color(th.link)
                        .child(copy_label_key(copy_state, mode, props.item.is_string())),
                ),
        )
        .child(
            div()
                .p(px(8.0))
                .rounded(px(8.0))
                .bg(th.sidebar_bg)
                .text_xs()
                .text_color(th.text)
                .child(body),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn copy_text_tracks_the_selected_detail_and_current_mode() {
        let first = json!({"raw": {"id": "first", "value": 7}, "parts": [{"kind": "text", "text": "Readable first"}]});
        let second = json!({"raw": "Second raw", "parts": [{"kind": "text", "text": "Readable second"}]});
        assert_eq!(detail_view_text(&first, false), "Readable first");
        assert_eq!(detail_view_text(&first, true), serde_json::to_string_pretty(&first["raw"]).unwrap());
        assert_eq!(detail_view_text(&second, true), "Second raw");
        assert_eq!(detail_view_text(&second, false), "Second raw");
        assert_eq!(detail_view_text(&json!({"raw": "", "parts": []}), true), "");
        assert_eq!(copy_label_key("idle", "source", first["raw"].is_string()), "inspector.copyJson");
    }

    #[core::prelude::v1::test]
    fn formats_titles_extracts_tool_defs_and_navigates() {
        assert_eq!(item_dialog_title(Some(3), "Tool", Some("read")), "#3 · Tool · read");
        assert_eq!(copy_label_key("idle", "source", false), "inspector.copyJson");
        assert_eq!(copy_label_key("idle", "source", true), "inspector.copyText");
        assert_eq!(copy_label_key("copied", "parsed", false), "inspector.copied");

        let raw = json!({
            "function": {
                "description": "Reads a file",
                "parameters": {
                    "type": "object",
                    "required": ["path"],
                    "properties": {
                        "path": { "type": "string", "description": "file path" },
                        "mode": { "enum": ["a", "b"], "default": "a" }
                    },
                    "additionalProperties": false
                }
            }
        });
        let def = extract_tool_definition("definition", &raw).unwrap();
        assert_eq!(def.description, "Reads a file");
        assert_eq!(def.parameters.len(), 2);
        assert!(def.parameters[0].required);
        assert_eq!(def.parameters[1].kind, "enum");
        assert!(def.parameters[1].extra.contains_key("default"));
        assert!(def.extra_schema.contains_key("additionalProperties"));
        assert!(extract_tool_definition("user", &raw).is_none());

        assert_eq!(navigate_direction_for_key("ArrowLeft", 1, 3, false, false, false, 200), Some(-1));
        assert_eq!(navigate_direction_for_key("ArrowLeft", 0, 3, false, false, false, 200), None);
        assert_eq!(navigate_direction_for_key("ArrowRight", 1, 3, false, false, false, 100), None);
        assert_eq!(navigate_direction_for_key("ArrowRight", 1, 3, false, false, true, 200), None);
    }
}
