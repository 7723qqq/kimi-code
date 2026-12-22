//! Port of `apps/desktop/src/backend/browser/browser-tool-schema.ts`.
//!
//! Pure JSON-schema projection: merges the operation branches of
//! `BROWSER_RUN_INPUT_SCHEMA` into one object schema, flattening unions and
//! deriving types from enums. The description enrichment driven by the
//! operation parameter tables lives in the Rust browser-automation module.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Map, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/backend/browser/browser-tool-schema.ts";
pub const TS_LINES: usize = 217;

pub const TS_FUNCTIONS: &[&str] = &["merge", "flatten"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserRunToolSchema", "interface"),
    ("SchemaNode", "type"),
];

pub const MIN_KEYWORDS: &[&str] = &["minimum", "exclusiveMinimum", "minLength", "minItems"];
pub const MAX_KEYWORDS: &[&str] = &["maximum", "exclusiveMaximum", "maxLength", "maxItems"];
pub const SHARED_KEYWORDS: &[&str] = &["pattern", "format"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserRunToolSchema {
    pub r#type: String,
    pub properties: Map<String, Value>,
    pub required: Vec<String>,
    pub additionalProperties: bool,
}

pub type SchemaNode = Value;

fn properties(node: &Value) -> Map<String, Value> {
    node.get("properties").and_then(Value::as_object).cloned().unwrap_or_default()
}

fn required(node: &Value) -> Vec<String> {
    node.get("required")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// `describedBy`: unique non-empty descriptions joined by a space.
fn described_by(nodes: &[Value]) -> Option<String> {
    let mut texts: Vec<&str> = Vec::new();
    for node in nodes {
        if let Some(text) = node.get("description").and_then(Value::as_str).filter(|text| !text.is_empty()) {
            if !texts.contains(&text) {
                texts.push(text);
            }
        }
    }
    if texts.is_empty() {
        None
    } else {
        Some(texts.join(" "))
    }
}

/// `enumType`: homogeneous enums infer their primitive type.
pub fn enum_type(values: &[Value]) -> Option<&'static str> {
    if values.iter().all(Value::is_string) {
        return Some("string");
    }
    if values.iter().all(Value::is_boolean) {
        return Some("boolean");
    }
    if values.iter().all(Value::is_number) {
        let all_int = values.iter().all(|value| value.as_f64().map(|n| n.fract() == 0.0).unwrap_or(false));
        return Some(if all_int { "integer" } else { "number" });
    }
    None
}

fn merge_numeric_keywords(nodes: &[Value], target: &mut Map<String, Value>) {
    for keyword in MIN_KEYWORDS {
        let values: Vec<f64> = nodes.iter().filter_map(|node| node.get(keyword).and_then(Value::as_f64)).collect();
        if values.len() == nodes.len() {
            let min = values.iter().cloned().fold(f64::INFINITY, f64::min);
            target.insert(keyword.to_string(), json!(min));
        }
    }
    for keyword in MAX_KEYWORDS {
        let values: Vec<f64> = nodes.iter().filter_map(|node| node.get(keyword).and_then(Value::as_f64)).collect();
        if values.len() == nodes.len() {
            let max = values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            target.insert(keyword.to_string(), json!(max));
        }
    }
    for keyword in SHARED_KEYWORDS {
        let mut values: Vec<Value> = Vec::new();
        for node in nodes {
            if let Some(value) = node.get(keyword) {
                if !values.contains(value) {
                    values.push(value.clone());
                }
            }
        }
        if values.len() == 1 && nodes.iter().all(|node| node.get(keyword).is_some()) {
            target.insert(keyword.to_string(), values.remove(0));
        }
    }
}

fn merge_objects(nodes: &[Value]) -> Value {
    let mut merged = Map::new();
    let mut keys: Vec<String> = Vec::new();
    for node in nodes {
        for key in properties(node).keys() {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
    }
    for key in &keys {
        let candidates: Vec<Value> = nodes.iter().filter_map(|node| properties(node).get(key).cloned()).collect();
        merged.insert(key.clone(), merge(&candidates));
    }
    let first_required = nodes.first().map(required).unwrap_or_default();
    let shared: Vec<String> = first_required
        .into_iter()
        .filter(|key| merged.contains_key(key) && nodes.iter().all(|node| required(node).contains(key)))
        .collect();
    let mut out = Map::new();
    out.insert("type".into(), json!("object"));
    if let Some(description) = described_by(nodes) {
        out.insert("description".into(), json!(description));
    }
    if !shared.is_empty() {
        out.insert("required".into(), json!(shared));
    }
    out.insert("properties".into(), Value::Object(merged));
    if nodes.iter().all(|node| node.get("additionalProperties") == Some(&json!(false))) {
        out.insert("additionalProperties".into(), json!(false));
    }
    Value::Object(out)
}

fn merge_scalars(nodes: &[Value]) -> Value {
    let mut merged = Map::new();
    if let Some(description) = described_by(nodes) {
        merged.insert("description".into(), json!(description));
    }
    let mut types: Vec<Value> = Vec::new();
    for node in nodes {
        if let Some(value) = node.get("type") {
            if !types.contains(value) {
                types.push(value.clone());
            }
        }
    }
    if types.len() != 1 || !types[0].is_string() {
        return Value::Object(merged);
    }
    let node_type = types.remove(0);
    merged.insert("type".into(), node_type.clone());
    if node_type != json!("boolean") && nodes.iter().all(|node| node.get("enum").map(Value::is_array).unwrap_or(false)) {
        let mut values: Vec<Value> = Vec::new();
        for node in nodes {
            for item in node.get("enum").and_then(Value::as_array).cloned().unwrap_or_default() {
                if !values.contains(&item) {
                    values.push(item);
                }
            }
        }
        merged.insert("enum".into(), Value::Array(values));
        return Value::Object(merged);
    }
    merge_numeric_keywords(nodes, &mut merged);
    let items: Vec<Value> = nodes.iter().filter_map(|node| node.get("items").cloned()).collect();
    if items.len() == nodes.len() {
        merged.insert("items".into(), merge(&items));
    }
    Value::Object(merged)
}

/// `merge`: one node passes through; all-object nodes merge structurally,
/// otherwise scalar keywords merge.
pub fn merge(nodes: &[Value]) -> Value {
    if nodes.len() == 1 {
        return nodes[0].clone();
    }
    if nodes.iter().all(|node| node.get("type") == Some(&json!("object"))) {
        merge_objects(nodes)
    } else {
        merge_scalars(nodes)
    }
}

/// `flatten`: resolves a union (`anyOf`/`oneOf`/`allOf`) into one node,
/// recursing into object properties and array items; `not` nodes vanish.
pub fn flatten(node: &Value) -> Option<Value> {
    if node.get("not").is_some() {
        return None;
    }
    let union = node.get("anyOf").or_else(|| node.get("oneOf")).or_else(|| node.get("allOf"));
    if let Some(union) = union.and_then(Value::as_array) {
        let branches: Vec<Value> = union.iter().filter_map(flatten).collect();
        if branches.is_empty() {
            return None;
        }
        let mut merged = merge(&branches);
        if let Some(description) = node.get("description").and_then(Value::as_str) {
            if let Some(object) = merged.as_object_mut() {
                object.insert("description".into(), json!(description));
            }
        }
        return Some(merged);
    }
    if node.get("type") == Some(&json!("object")) {
        let mut merged = Map::new();
        for (key, value) in properties(node) {
            if let Some(property) = flatten(&value) {
                merged.insert(key, property);
            }
        }
        let kept: Vec<String> = required(node).into_iter().filter(|key| merged.contains_key(key)).collect();
        let mut out = node.clone();
        if let Some(object) = out.as_object_mut() {
            if !kept.is_empty() {
                object.insert("required".into(), json!(kept));
            } else {
                object.remove("required");
            }
            object.insert("properties".into(), Value::Object(merged));
        }
        return Some(out);
    }
    let mut flat = node.clone();
    let object = flat.as_object_mut()?;
    if let Some(constant) = object.remove("const") {
        object.insert("enum".into(), json!([constant]));
    }
    if let Some(items) = object.get("items").cloned() {
        let flattened = flatten(&items)?;
        object.insert("items".into(), flattened);
    }
    if let Some(values) = object.get("enum").and_then(Value::as_array).cloned() {
        if !object.get("type").map(Value::is_string).unwrap_or(false) {
            match enum_type(&values) {
                Some(inferred) => {
                    object.insert("type".into(), json!(inferred));
                }
                None => {
                    object.remove("enum");
                }
            }
        }
    }
    Some(flat)
}

/// `buildBrowserRunToolSchema` minus the operation-table descriptions: flatten
/// the input schema into an object with `additionalProperties: false`.
pub fn build_browser_run_tool_schema(source: &Value) -> Result<BrowserRunToolSchema, String> {
    let flat = flatten(source).ok_or_else(|| "browser run schema flattened to nothing".to_string())?;
    Ok(BrowserRunToolSchema {
        r#type: flat.get("type").and_then(Value::as_str).unwrap_or("object").to_string(),
        properties: properties(&flat),
        required: required(&flat),
        additionalProperties: false,
    })
}

/// `rangeLabel`: `min–max` with either side optional.
pub fn range_label(node: &Value) -> Option<String> {
    let minimum = node.get("minimum").or_else(|| node.get("exclusiveMinimum")).and_then(Value::as_f64);
    let maximum = node.get("maximum").or_else(|| node.get("exclusiveMaximum")).and_then(Value::as_f64);
    if minimum.is_none() && maximum.is_none() {
        return None;
    }
    Some(format!(
        "{}–{}",
        minimum.map(|n| format_number(n)).unwrap_or_default(),
        maximum.map(|n| format_number(n)).unwrap_or_default()
    ))
}

fn format_number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn infers_enum_types() {
        assert_eq!(enum_type(&[json!("a"), json!("b")]), Some("string"));
        assert_eq!(enum_type(&[json!(true), json!(false)]), Some("boolean"));
        assert_eq!(enum_type(&[json!(1), json!(2)]), Some("integer"));
        assert_eq!(enum_type(&[json!(1), json!(2.5)]), Some("number"));
        assert_eq!(enum_type(&[json!(1), json!("a")]), None);
        assert_eq!(enum_type(&[]), Some("string"));
    }

    #[core::prelude::v1::test]
    fn merges_scalar_and_object_nodes() {
        let single = json!({ "type": "string" });
        assert_eq!(merge(std::slice::from_ref(&single)), single);

        let strings = merge(&[json!({ "type": "string", "minLength": 1, "description": "a" }), json!({ "type": "string", "minLength": 3, "maxLength": 10 })]);
        assert_eq!(strings["type"], json!("string"));
        assert_eq!(strings["minLength"].as_f64(), Some(1.0));
        // Only keywords present on every node merge.
        assert!(strings.get("maxLength").is_none());
        assert_eq!(strings["description"], json!("a"));

        let enums = merge(&[json!({ "type": "string", "enum": ["a", "b"] }), json!({ "type": "string", "enum": ["b", "c"] })]);
        assert_eq!(enums["enum"], json!(["a", "b", "c"]));

        let objects = merge(&[
            json!({ "type": "object", "properties": { "a": { "type": "string" } }, "required": ["a", "b"], "description": "first" }),
            json!({ "type": "object", "properties": { "a": { "type": "string", "minLength": 2 }, "c": { "type": "number" } }, "required": ["a"], "description": "second" }),
        ]);
        assert_eq!(objects["type"], json!("object"));
        assert_eq!(objects["required"], json!(["a"]));
        // minLength exists on only one side, so it is not merged.
        assert!(objects["properties"]["a"].get("minLength").is_none());
        assert!(objects["properties"]["c"].is_object());
        assert_eq!(objects["description"], json!("first second"));
        assert!(objects.get("additionalProperties").is_none());

        let closed = merge(&[
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ]);
        assert_eq!(closed["additionalProperties"], json!(false));
    }

    #[core::prelude::v1::test]
    fn flattens_unions_and_nested_nodes() {
        assert_eq!(flatten(&json!({ "not": {} })), None);
        assert_eq!(flatten(&json!({ "anyOf": [] })), None);
        let union = flatten(&json!({ "description": "d", "anyOf": [{ "type": "string" }, { "type": "string", "minLength": 2 }] })).unwrap();
        assert_eq!(union["type"], json!("string"));
        // Only keywords present on every branch survive the merge.
        assert!(union.get("minLength").is_none());
        assert_eq!(union["description"], json!("d"));

        let object = flatten(&json!({
            "type": "object",
            "properties": { "a": { "anyOf": [{ "type": "number" }, { "type": "number", "maximum": 5 }] }, "b": { "not": {} } },
            "required": ["a", "b"],
        }))
        .unwrap();
        assert!(object["properties"]["a"].is_object());
        assert!(object["properties"].get("b").is_none());
        assert_eq!(object["required"], json!(["a"]));

        let constant = flatten(&json!({ "const": "only" })).unwrap();
        assert_eq!(constant["enum"], json!(["only"]));
        assert!(constant.get("const").is_none());

        let enum_typed = flatten(&json!({ "enum": [1, 2] })).unwrap();
        assert_eq!(enum_typed["type"], json!("integer"));
        let enum_mixed = flatten(&json!({ "enum": [1, "a"] })).unwrap();
        assert!(enum_mixed.get("enum").is_none());

        let items = flatten(&json!({ "type": "array", "items": { "anyOf": [{ "type": "string" }] } })).unwrap();
        assert_eq!(items["items"]["type"], json!("string"));
        assert_eq!(flatten(&json!({ "type": "array", "items": { "not": {} } })), None);
    }

    #[core::prelude::v1::test]
    fn builds_the_tool_schema_and_range_labels() {
        let source = json!({
            "anyOf": [
                { "type": "object", "properties": { "operation": { "const": "read" }, "url": { "type": "string" } }, "required": ["operation", "url"] },
                { "type": "object", "properties": { "operation": { "const": "click" }, "url": { "type": "string", "minLength": 2 } }, "required": ["operation"] }
            ]
        });
        let schema = build_browser_run_tool_schema(&source).unwrap();
        assert_eq!(schema.r#type, "object");
        assert_eq!(schema.required, vec!["operation".to_string()]);
        assert!(!schema.additionalProperties);
        assert!(schema.properties.contains_key("url"));
        assert!(build_browser_run_tool_schema(&json!({ "not": {} })).is_err());

        assert_eq!(range_label(&json!({ "type": "number" })), None);
        assert_eq!(range_label(&json!({ "minimum": 1, "maximum": 5 })).as_deref(), Some("1–5"));
        assert_eq!(range_label(&json!({ "exclusiveMinimum": 0 })).as_deref(), Some("0–"));
        assert_eq!(range_label(&json!({ "maximum": 2.5 })).as_deref(), Some("–2.5"));
    }
}
