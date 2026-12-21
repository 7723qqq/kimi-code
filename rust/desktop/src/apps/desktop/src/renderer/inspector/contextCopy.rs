//! Port of `apps/desktop/src/renderer/inspector/contextCopy.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/inspector/contextCopy.ts";
pub const TS_LINES: usize = 25;

fn readable_value(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

pub fn context_part_text(part: &Value) -> String {
    let obj = match part.as_object() {
        Some(obj) => obj,
        None => return String::new(),
    };
    let kind = obj.get("kind").and_then(Value::as_str).unwrap_or("");
    let name = obj.get("name").and_then(Value::as_str).unwrap_or("");
    if (kind == "text" || kind == "think") {
        if let Some(text) = obj.get("text").and_then(Value::as_str) {
            return if name.is_empty() { text.to_string() } else { format!("# {name}\n\n{text}") };
        }
    }
    let body = obj.get("data").map(readable_value).unwrap_or_default();
    if name.is_empty() {
        return body;
    }
    if body.is_empty() {
        return name.to_string();
    }
    format!("{name}\n{body}")
}

pub fn context_item_text(detail: &Value) -> String {
    let Some(obj) = detail.as_object() else { return String::new() };
    if let Some(raw) = obj.get("raw").and_then(Value::as_str) {
        return raw.to_string();
    }
    let parts = obj.get("parts").and_then(Value::as_array).cloned().unwrap_or_default();
    parts
        .iter()
        .map(context_part_text)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn formats_parts_and_items() {
        assert_eq!(context_part_text(&json!({"kind":"text","name":"Ref","text":"body"})), "# Ref\n\nbody");
        assert_eq!(context_part_text(&json!({"kind":"think","text":"t"})), "t");
        assert_eq!(context_part_text(&json!({"kind":"data","name":"D","data":{"a":1}})), "D\n{\n  \"a\": 1\n}");
        assert_eq!(context_part_text(&json!({"kind":"data","data":"raw"})), "raw");
        assert_eq!(context_part_text(&json!({"kind":"data","name":"N","data":""})), "N");
        let detail = json!({"parts":[{"kind":"text","text":"a"},{"kind":"data","data":""},{"kind":"text","text":"b"}]});
        assert_eq!(context_item_text(&detail), "a\n\nb");
        assert_eq!(context_item_text(&json!({"raw":"R","parts":[]})), "R");
    }
}