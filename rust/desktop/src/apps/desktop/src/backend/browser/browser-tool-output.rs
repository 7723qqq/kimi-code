//! Port of `apps/desktop/src/backend/browser/browser-tool-output.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Map, Value};
use std::sync::{Arc, OnceLock, RwLock};

pub const TS_SOURCE: &str = "apps/desktop/src/backend/browser/browser-tool-output.ts";
pub const TS_LINES: usize = 38;

pub trait ToonEncoder: Send + Sync {
    fn encode(&self, value: &Value) -> String;
}

fn encoder_cell() -> &'static RwLock<Option<Arc<dyn ToonEncoder>>> {
    static CELL: OnceLock<RwLock<Option<Arc<dyn ToonEncoder>>>> = OnceLock::new();
    CELL.get_or_init(|| RwLock::new(None))
}

pub fn set_toon_encoder(encoder: Option<Arc<dyn ToonEncoder>>) {
    *encoder_cell().write().unwrap() = encoder;
}

fn state_value(state: &str) -> Value {
    if state.is_empty() { Value::Null } else { Value::String(state.to_string()) }
}

pub fn element_rows(snapshot: &Value) -> Vec<Value> {
    let elements = snapshot.get("elements").and_then(Value::as_array).cloned().unwrap_or_default();
    elements
        .iter()
        .map(|el| {
            let get_str = |key: &str| el.get(key).and_then(Value::as_str).map(str::to_string);
            let name = get_str("name").unwrap_or_default();
            let text = get_str("text").filter(|t| !t.is_empty() && *t != name);
            let value = match el.get("value") {
                None | Some(Value::Null) => Value::Null,
                Some(v) => v.clone(),
            };
            let mut states: Vec<&str> = Vec::new();
            if el.get("disabled").and_then(Value::as_bool).unwrap_or(false) { states.push("disabled"); }
            if let Some(checked) = el.get("checked").and_then(Value::as_bool) {
                states.push(if checked { "checked" } else { "unchecked" });
            }
            if el.get("selected").and_then(Value::as_bool).unwrap_or(false) { states.push("selected"); }
            if let Some(expanded) = el.get("expanded").and_then(Value::as_bool) {
                states.push(if expanded { "expanded" } else { "collapsed" });
            }
            if !el.get("inViewport").and_then(Value::as_bool).unwrap_or(true) { states.push("offscreen"); }
            let mut row = Map::new();
            row.insert("ref".into(), el.get("ref").cloned().unwrap_or(Value::Null));
            row.insert("role".into(), el.get("role").cloned().unwrap_or(Value::Null));
            row.insert("name".into(), Value::String(name));
            row.insert("text".into(), text.map(Value::String).unwrap_or(Value::Null));
            row.insert("value".into(), value);
            row.insert("state".into(), state_value(&states.join(" ")));
            Value::Object(row)
        })
        .collect()
}

pub fn without_undefined(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(without_undefined).collect()),
        Value::Object(obj) => Value::Object(obj.iter().map(|(k, v)| (k.clone(), without_undefined(v))).collect()),
        other => other.clone(),
    }
}

pub fn project_browser_tool_result(result: &Value) -> Value {
    let Some(object) = result.as_object() else { return result.clone(); };
    let mut projected = Map::new();
    for (key, value) in object {
        match key.as_str() {
            "visual" | "crop" => {
                if let Some(meta) = value.as_object() {
                    let mut m = meta.clone();
                    m.remove("data");
                    projected.insert(key.clone(), Value::Object(m));
                }
            }
            "elements" => {
                let mut e = value.as_object().cloned().unwrap_or_default();
                e.insert("elements".into(), Value::Array(element_rows(value)));
                projected.insert(key.clone(), Value::Object(e));
            }
            _ => { projected.insert(key.clone(), value.clone()); }
        }
    }
    Value::Object(projected)
}

pub fn format_browser_tool_result_with(result: &Value, encoder: &dyn ToonEncoder) -> String {
    encoder.encode(&without_undefined(&project_browser_tool_result(result)))
}

pub fn format_browser_tool_result(result: &Value) -> String {
    let projected = without_undefined(&project_browser_tool_result(result));
    if let Some(encoder) = encoder_cell().read().unwrap().clone() {
        return encoder.encode(&projected);
    }
    serde_json::to_string(&projected).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct JsonEncoder;
    impl ToonEncoder for JsonEncoder {
        fn encode(&self, value: &Value) -> String { serde_json::to_string(value).unwrap() }
    }

    #[core::prelude::v1::test]
    fn projects_visual_crop_elements_and_omits_undefined_data() {
        let result = json!({
            "ok": true,
            "visual": {"data": "base64", "mimeType": "image/png", "width": 10},
            "crop": {"data": "base64", "sourceSnapshotId": "s1"},
            "elements": {"elements": [
                {"ref": "e1", "role": "button", "name": "Save", "value": null, "checked": true, "inViewport": true},
                {"ref": "e2", "role": "textbox", "name": "Name", "text": "Name", "text": "other", "value": "x", "disabled": true, "expanded": false, "inViewport": false}
            ], "truncated": false}
        });
        let projected = without_undefined(&project_browser_tool_result(&result));
        assert!(projected["visual"].get("data").is_none());
        assert_eq!(projected["visual"]["mimeType"], "image/png");
        assert!(projected["crop"].get("data").is_none());
        let rows = projected["elements"]["elements"].as_array().unwrap();
        assert_eq!(rows[0]["text"], Value::Null);
        assert_eq!(rows[0]["state"], "checked");
        assert_eq!(rows[1]["state"], "disabled collapsed offscreen");
        assert_eq!(rows[1]["text"], "other");
        let text = format_browser_tool_result_with(&result, &JsonEncoder);
        assert!(!text.contains("base64"));
        assert!(text.contains("sourceSnapshotId"));
        set_toon_encoder(Some(Arc::new(JsonEncoder)));
        assert!(format_browser_tool_result(&result).contains("Save"));
        set_toon_encoder(None);
    }
}