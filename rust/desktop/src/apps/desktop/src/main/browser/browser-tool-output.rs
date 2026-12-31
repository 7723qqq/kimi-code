//! Ported from apps/desktop/src/main/browser/browser-tool-output.ts (38 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserElementSnapshot {
    pub reference: String,
    pub role: String,
    pub name: String,
    pub text: Option<String>,
    pub value: Option<String>,
    pub disabled: bool,
    pub checked: Option<bool>,
    pub selected: bool,
    pub expanded: Option<bool>,
    pub in_viewport: bool,
}

/// browser-tool-output.ts: elementRows — `text` collapses to null when equal to
/// `name`; `state` is the space-joined flag list or null.
pub fn element_rows(elements: &[BrowserElementSnapshot]) -> Vec<Value> {
    elements
        .iter()
        .map(|element| {
            let text = match &element.text {
                Some(text) if *text != element.name => json!(text),
                _ => Value::Null,
            };
            let mut state: Vec<&str> = Vec::new();
            if element.disabled {
                state.push("disabled");
            }
            match element.checked {
                Some(true) => state.push("checked"),
                Some(false) => state.push("unchecked"),
                None => {}
            }
            if element.selected {
                state.push("selected");
            }
            match element.expanded {
                Some(true) => state.push("expanded"),
                Some(false) => state.push("collapsed"),
                None => {}
            }
            if !element.in_viewport {
                state.push("offscreen");
            }
            json!({
                "ref": element.reference,
                "role": element.role,
                "name": element.name,
                "text": text,
                "value": element.value,
                "state": if state.is_empty() { Value::Null } else { json!(state.join(" ")) },
            })
        })
        .collect()
}

/// browser-tool-output.ts: withoutUndefined
pub fn without_undefined(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(without_undefined).collect()),
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (key, entry) in map {
                if entry.is_null() {
                    continue;
                }
                out.insert(key.clone(), without_undefined(entry));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// browser-tool-output.ts: projectBrowserToolResult — strips the base64 `data`
/// from visual/crop and rewrites `elements.elements` to rows.
pub fn project_browser_tool_result(result: &Value) -> Value {
    let mut projected = serde_json::Map::new();
    if let Some(obj) = result.as_object() {
        for (key, value) in obj {
            if key == "visual" || key == "crop" || key == "elements" {
                continue;
            }
            projected.insert(key.clone(), without_undefined(value));
        }
    }
    if let Some(visual) = result.get("visual").and_then(|v| v.as_object()) {
        let mut metadata = serde_json::Map::new();
        for (key, value) in visual {
            if key == "data" {
                continue;
            }
            metadata.insert(key.clone(), without_undefined(value));
        }
        projected.insert("visual".into(), Value::Object(metadata));
    }
    if let Some(crop) = result.get("crop").and_then(|v| v.as_object()) {
        let mut metadata = serde_json::Map::new();
        for (key, value) in crop {
            if key == "data" {
                continue;
            }
            metadata.insert(key.clone(), without_undefined(value));
        }
        projected.insert("crop".into(), Value::Object(metadata));
    }
    if let Some(elements) = result.get("elements").and_then(|v| v.as_object()) {
        let mut out = serde_json::Map::new();
        for (key, value) in elements {
            out.insert(key.clone(), without_undefined(value));
        }
        if let Some(rows) = out.get("elements").and_then(|v| v.as_array()) {
            let snapshots: Vec<BrowserElementSnapshot> = rows
                .iter()
                .map(|row| BrowserElementSnapshot {
                    reference: row.get("ref").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    role: row.get("role").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    name: row.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    text: row.get("text").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    value: row.get("value").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    disabled: row.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false),
                    checked: row.get("checked").and_then(|v| v.as_bool()),
                    selected: row.get("selected").and_then(|v| v.as_bool()).unwrap_or(false),
                    expanded: row.get("expanded").and_then(|v| v.as_bool()),
                    in_viewport: row.get("inViewport").and_then(|v| v.as_bool()).unwrap_or(false),
                })
                .collect();
            out.insert("elements".into(), Value::Array(element_rows(&snapshots)));
        }
        projected.insert("elements".into(), Value::Object(out));
    }
    Value::Object(projected)
}

pub fn tool_output_self_checks() -> Result<(), String> {
    let rows = element_rows(&[
        BrowserElementSnapshot {
            reference: "e1".into(),
            role: "button".into(),
            name: "Save".into(),
            text: Some("Save".into()),
            value: None,
            disabled: true,
            checked: None,
            selected: false,
            expanded: None,
            in_viewport: false,
        },
        BrowserElementSnapshot {
            reference: "e2".into(),
            role: "checkbox".into(),
            name: "Agree".into(),
            text: Some("I agree".into()),
            value: Some("1".into()),
            disabled: false,
            checked: Some(true),
            selected: false,
            expanded: Some(false),
            in_viewport: true,
        },
    ]);
    if rows[0].get("text") != Some(&Value::Null) {
        return Err("text collapses to name".into());
    }
    if rows[0].get("state").and_then(|v| v.as_str()) != Some("disabled offscreen") {
        return Err(format!("state: {:?}", rows[0]));
    }
    if rows[1].get("state").and_then(|v| v.as_str()) != Some("checked collapsed") {
        return Err(format!("state 2: {:?}", rows[1]));
    }
    if rows[1].get("text").and_then(|v| v.as_str()) != Some("I agree") {
        return Err("text kept".into());
    }
    let result = json!({
        "ok": true,
        "visual": {"data": "AAAA", "width": 10, "height": 20},
        "crop": {"data": "BBBB", "width": 5},
        "elements": {"snapshotId": "s1", "elements": [
            {"ref": "e1", "role": "button", "name": "Go", "text": "Go", "disabled": false,
             "checked": null, "selected": false, "expanded": null, "inViewport": true}
        ]},
        "empty": null
    });
    let projected = project_browser_tool_result(&result);
    if projected.get("visual").and_then(|v| v.get("data")).is_some() {
        return Err("visual data kept".into());
    }
    if projected.get("visual").and_then(|v| v.get("width")).and_then(|v| v.as_i64()) != Some(10) {
        return Err("visual metadata".into());
    }
    if projected.get("crop").and_then(|v| v.get("data")).is_some() {
        return Err("crop data kept".into());
    }
    let elements = projected.get("elements").and_then(|v| v.get("elements")).and_then(|v| v.as_array());
    if elements.map(|a| a.len()) != Some(1) || elements.and_then(|a| a[0].get("ref")).and_then(|v| v.as_str()) != Some("e1") {
        return Err("elements rows".into());
    }
    if projected.get("empty").is_some() {
        return Err("undefined removed".into());
    }
    Ok(())
}

pub fn format_browser_tool_result(result: &Value) -> String {
    let projected = project_browser_tool_result(result);
    without_undefined(&projected).to_string()
}
