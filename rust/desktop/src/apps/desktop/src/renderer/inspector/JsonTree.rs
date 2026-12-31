//! Port of `apps/desktop/src/renderer/inspector/JsonTree.vue` (69 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/inspector/JsonTree.vue";
pub const TS_LINES: usize = 69;

pub const TS_FUNCTIONS: &[&str] = &[
    "valueKind",
    "jsonEntries",
    "defaultOpen",
    "isBranch",
    "isLongString",
    "stringDisplayText",
    "nodeSummary",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub value: Value,
    pub name: Option<String>,
    pub depth: usize,
    pub root: bool,
}

pub fn value_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

pub fn json_entries(value: &Value) -> Vec<(String, &Value)> {
    match value {
        Value::Array(arr) => arr
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), v)).collect(),
        _ => Vec::new(),
    }
}

pub fn default_open(root: bool, depth: usize, entry_count: usize) -> bool {
    root || (depth < 1 && entry_count <= 8) || (depth < 2 && entry_count <= 4)
}

pub fn is_branch(value: &Value) -> bool {
    match value {
        Value::Array(arr) => !arr.is_empty(),
        Value::Object(map) => !map.is_empty(),
        _ => false,
    }
}

pub fn is_long_string(value: &Value) -> bool {
    match value.as_str() {
        Some(s) => s.encode_utf16().count() > 280 || s.contains('\n'),
        None => false,
    }
}

pub fn string_display_text(value: &Value, expanded: bool) -> String {
    let Some(s) = value.as_str() else {
        return String::new();
    };
    if expanded || !is_long_string(value) {
        return s.to_string();
    }
    let prefix: String = s.chars().take(240).collect();
    let collapsed = prefix.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{collapsed}…")
}

pub fn node_summary(value: &Value, expanded: bool) -> String {
    match value {
        Value::Array(arr) => format!("[{}]", arr.len()),
        Value::Object(map) => {
            let head = map.keys().take(3).cloned().collect::<Vec<_>>().join(", ");
            let tail = if map.len() > 3 { ", …" } else { "" };
            format!("{{{head}{tail}}}")
        }
        Value::String(_) => serde_json::to_string(&string_display_text(value, expanded)).unwrap_or_default(),
        other => other.to_string(),
    }
}

pub fn json_tree_el(props: &Props, expanded: bool) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let kind = value_kind(&props.value);
    let summary = node_summary(&props.value, expanded);
    let prefix = props.name.as_deref().map(|n| format!("{n}: ")).unwrap_or_default();
    div()
        .pl(px((props.depth.min(8) as f32) * 12.0))
        .flex()
        .gap(px(4.0))
        .text_xs()
        .child(div().text_color(th.accent).child(prefix))
        .child(div().text_color(match kind {
            "string" => th.success,
            "number" => th.warning,
            "boolean" => th.text_strong,
            "null" => th.faint,
            _ => th.text,
        }).child(summary))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn summarizes_json_values_and_collapses_long_strings() {
        assert_eq!(value_kind(&json!(null)), "null");
        assert_eq!(value_kind(&json!([1])), "array");
        assert!(is_branch(&json!({ "a": 1 })));
        assert!(!is_branch(&json!({})));
        assert!(default_open(true, 5, 100));
        assert!(default_open(false, 0, 8));
        assert!(default_open(false, 1, 4));
        assert!(!default_open(false, 1, 5));
        assert_eq!(node_summary(&json!([1, 2, 3]), false), "[3]");
        assert_eq!(node_summary(&json!({ "a": 1, "b": 2, "c": 3, "d": 4 }), false), "{a, b, c, …}");
        let long = json!("line1\n   line2");
        assert!(is_long_string(&long));
        assert_eq!(string_display_text(&long, false), "line1 line2…");
        assert_eq!(string_display_text(&long, true), "line1\n   line2");
    }
}
