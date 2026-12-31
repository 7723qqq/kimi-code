//! Port of `apps/desktop/src/main/browser/browser-tool-schema.ts` (217 lines).
//!
//! The TS module advertises one flat, model-facing JSON schema for the browser
//! run tool: it flattens `BROWSER_RUN_INPUT_SCHEMA` (one TypeBox union branch per
//! operation) into one object node and enriches every field description with
//! per-operation ranges and usage sentences derived from
//! `BROWSER_OPERATIONS` / `BROWSER_OPERATION_PARAMETERS`.
//!
//! `merge` / `flatten` / `rangeLabel` / `enumType` are the same helpers the
//! backend twin `apps/desktop/src/backend/browser/browser-tool-schema.ts` uses,
//! and that file is already ported at `backend::browser::browser_tool_schema`;
//! this module reuses it instead of keeping a second copy. Everything specific
//! to this file (`describeRanges`, `operationsUsing`, `describeUsage`,
//! `buildBrowserRunToolSchema`) is implemented here.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use serde_json::Map;

use crate::apps::desktop::src::backend::browser::browser_tool_schema::{
    flatten, range_label, BrowserRunToolSchema, SchemaNode,
};
use crate::apps::desktop::src::shared::browser_automation::{
    browser_operation_parameters_entry, browser_operations, browser_run_input_schema, BrowserOperationParameters,
};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-tool-schema.ts";
pub const TS_LINES: usize = 217;

pub const TS_FUNCTIONS: &[&str] = &[
    "operationsUsing",
    "describeUsage",
    "describeRanges",
    "buildBrowserRunToolSchema",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserRunToolSchema", "interface"),
    ("SchemaNode", "type"),
];

// ---------------------------------------------------------------------------
// Helpers mirroring the TS accessors
// ---------------------------------------------------------------------------

/// `properties(node)`: `node['properties'] ?? {}`.
fn properties(node: &SchemaNode) -> Map<String, Value> {
    node.get("properties").and_then(Value::as_object).cloned().unwrap_or_default()
}

/// `required(node)`: `node['required'] ?? []`.
fn required(node: &SchemaNode) -> Vec<String> {
    node.get("required")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

/// Push `value` only if no equal item is present yet (`new Set`/`includes`).
fn push_unique<T: PartialEq>(items: &mut Vec<T>, value: T) {
    if !items.contains(&value) {
        items.push(value);
    }
}

fn parameters_of(operation: &str) -> BrowserOperationParameters {
    browser_operation_parameters_entry(operation).cloned().unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Usage sentences
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OperationUsage {
    pub requiredIn: Vec<String>,
    pub choiceIn: Vec<String>,
    pub optionalIn: Vec<String>,
}

/// `operationsUsing(field)`: which operations require the field, take it as
/// one of several exclusive alternatives, or merely accept it.
pub fn operations_using(field: &str) -> OperationUsage {
    let mut usage = OperationUsage::default();
    for operation in browser_operations() {
        let parameters = parameters_of(operation);
        let exclusive = parameters.alternatives.len() > 1 && parameters.alternatives.iter().all(|fields| !fields.is_empty());
        if parameters.required.iter().any(|key| key.as_str() == field) {
            push_unique(&mut usage.requiredIn, operation.clone());
        } else if exclusive && parameters.alternatives.iter().any(|fields| fields.iter().any(|key| key.as_str() == field)) {
            push_unique(&mut usage.choiceIn, operation.clone());
        } else if parameters.optional.iter().any(|key| key.as_str() == field) {
            push_unique(&mut usage.optionalIn, operation.clone());
        }
    }
    usage
}

/// `describeUsage(field)`: "Required for …", one "Supply exactly one of …" per
/// exclusive-choice operation, and "Optional for …".
pub fn describe_usage(field: &str) -> String {
    let OperationUsage { requiredIn, choiceIn, optionalIn } = operations_using(field);
    let operations = browser_operations();
    let mut sentences: Vec<String> = Vec::new();
    if requiredIn.len() * 2 > operations.len() {
        let except: Vec<&str> = operations
            .iter()
            .map(String::as_str)
            .filter(|operation| !requiredIn.iter().any(|required| required.as_str() == *operation))
            .collect();
        sentences.push(format!("Required for every operation except {}.", except.join(", ")));
    } else if !requiredIn.is_empty() {
        sentences.push(format!("Required for {}.", requiredIn.join(", ")));
    }
    for operation in &choiceIn {
        let mut fields: Vec<String> = Vec::new();
        for name in parameters_of(operation).alternatives.into_iter().flatten() {
            push_unique(&mut fields, name);
        }
        sentences.push(format!("Supply exactly one of {} for {}.", fields.join(", "), operation));
    }
    if !optionalIn.is_empty() {
        sentences.push(format!("Optional for {}.", optionalIn.join(", ")));
    }
    sentences.join(" ")
}

// ---------------------------------------------------------------------------
// Range sentences
// ---------------------------------------------------------------------------

/// `describeRanges(branches, field)`: one `label for op, op` entry per distinct
/// merged range, only when the range actually differs between operations.
pub fn describe_ranges(branches: &[SchemaNode], field: &str) -> Option<String> {
    let mut ranges: Vec<(String, Vec<String>)> = Vec::new();
    for branch in branches {
        let property = properties(branch).get(field).cloned();
        let flat = property.as_ref().and_then(flatten);
        let operation = properties(branch)
            .get("operation")
            .and_then(|node| node.get("const"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let label = flat.as_ref().and_then(range_label);
        let (Some(label), Some(operation)) = (label, operation) else {
            continue;
        };
        let position = ranges.iter().position(|(existing, _)| existing.as_str() == label.as_str());
        match position {
            Some(index) => push_unique(&mut ranges[index].1, operation),
            None => ranges.push((label, vec![operation])),
        }
    }
    if ranges.len() < 2 {
        return None;
    }
    let parts: Vec<String> = ranges.iter().map(|(label, operations)| format!("{label} for {}", operations.join(", "))).collect();
    Some(format!("Range depends on the operation: {}.", parts.join("; ")))
}

// ---------------------------------------------------------------------------
// Schema
// ---------------------------------------------------------------------------

/// `buildBrowserRunToolSchema()`: flatten the protocol union and append the
/// range/usage notes to every field description except `protocol`/`operation`.
pub fn build_browser_run_tool_schema(source: &SchemaNode) -> Result<BrowserRunToolSchema, String> {
    let branches: Vec<SchemaNode> = source.get("anyOf").and_then(Value::as_array).cloned().unwrap_or_default();
    let flat = flatten(source).ok_or_else(|| "browser run schema flattened to nothing".to_string())?;
    let mut fields = properties(&flat);
    let keys: Vec<String> = fields.keys().cloned().collect();
    for field in keys {
        if field == "protocol" || field == "operation" {
            continue;
        }
        let Some(node) = fields.get_mut(&field) else { continue };
        let mut notes: Vec<String> = Vec::new();
        if let Some(Value::String(description)) = node.get("description") {
            if !description.is_empty() {
                notes.push(description.clone());
            }
        }
        if let Some(ranges) = describe_ranges(&branches, &field) {
            notes.push(ranges);
        }
        let usage = describe_usage(&field);
        if !usage.is_empty() {
            notes.push(usage);
        }
        node["description"] = Value::String(notes.join(" "));
    }
    Ok(BrowserRunToolSchema {
        r#type: "object".to_string(),
        properties: fields,
        required: required(&flat),
        additionalProperties: false,
    })
}

/// `BROWSER_RUN_TOOL_SCHEMA`: the module-level built schema.
pub fn browser_run_tool_schema() -> &'static BrowserRunToolSchema {
    static SCHEMA: OnceLock<BrowserRunToolSchema> = OnceLock::new();
    SCHEMA.get_or_init(|| {
        build_browser_run_tool_schema(browser_run_input_schema()).unwrap_or_else(|message| panic!("{message}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch_of(operation: &str) -> SchemaNode {
        browser_run_input_schema()["anyOf"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|branch| branch["properties"]["operation"]["const"] == json!(operation))
            .unwrap_or(Value::Null)
    }

    #[core::prelude::v1::test]
    fn advertises_a_flat_object_keyed_by_every_accepted_field() {
        let schema = browser_run_tool_schema();
        assert_eq!(schema.r#type, "object");
        assert_eq!(schema.required, vec!["protocol".to_string(), "operation".to_string()]);
        assert!(!schema.additionalProperties);
        assert_eq!(
            schema.properties.get("protocol"),
            Some(&json!({ "type": "string", "enum": ["kimi.browser/1.0.0"] }))
        );
        let operations: Vec<Value> = browser_operations().iter().cloned().map(Value::String).collect();
        assert_eq!(schema.properties.get("operation"), Some(&json!({ "type": "string", "enum": operations })));

        let mut expected: Vec<String> = vec!["protocol".to_string(), "operation".to_string()];
        for operation in browser_operations() {
            let parameters = parameters_of(operation);
            for field in parameters.required.iter().chain(parameters.optional.iter()) {
                push_unique(&mut expected, field.clone());
            }
        }
        expected.sort();
        let mut advertised: Vec<String> = schema.properties.keys().cloned().collect();
        advertised.sort();
        assert_eq!(advertised, expected);
    }

    #[core::prelude::v1::test]
    fn advertises_scope_as_one_object_shared_by_both_snapshot_operations() {
        let schema = browser_run_tool_schema();
        let scope = schema.properties.get("scope").unwrap();
        assert_eq!(scope["type"], json!("object"));
        assert_eq!(scope["required"], json!(["kind"]));
        assert_eq!(scope["additionalProperties"], json!(false));
        assert_eq!(scope["properties"]["kind"]["enum"], json!(["viewport", "document", "element"]));
        assert_eq!(scope["properties"]["snapshotId"]["type"], json!("string"));
        assert_eq!(scope["properties"]["ref"]["type"], json!("string"));
        assert_eq!(
            branch_of("page.elements.snapshot")["properties"]["scope"]["properties"]["kind"]["enum"],
            json!(["viewport", "document"])
        );
    }

    #[core::prelude::v1::test]
    fn states_per_operation_ranges_that_the_merged_bounds_widen() {
        let schema = browser_run_tool_schema();
        let timeout = schema.properties.get("timeoutMs").unwrap();
        assert_eq!(timeout["type"], json!("integer"));
        assert_eq!(timeout["minimum"].as_f64(), Some(1.0));
        assert_eq!(timeout["maximum"].as_f64(), Some(120000.0));
        let description = timeout["description"].as_str().unwrap_or_default();
        assert!(
            description.contains("Range depends on the operation: 1–120000 for tab.wait_for_load; 1–30000 for page.wait_for."),
            "{description}"
        );
    }

    #[core::prelude::v1::test]
    fn range_sentences_need_two_distinct_labels() {
        let branch = |operation: &str, maximum: i64| {
            json!({ "properties": {
                "operation": { "const": operation },
                "n": { "type": "integer", "minimum": 1, "maximum": maximum }
            } })
        };
        assert_eq!(describe_ranges(&[branch("a", 5), branch("b", 5)], "n"), None);
        assert_eq!(
            describe_ranges(&[branch("a", 5), branch("b", 9), branch("c", 5)], "n").as_deref(),
            Some("Range depends on the operation: 1–5 for a, c; 1–9 for b.")
        );
        assert_eq!(describe_ranges(&[branch("a", 5), branch("b", 9)], "missing"), None);
    }

    #[core::prelude::v1::test]
    fn classifies_fields_as_required_choice_or_optional() {
        let tab = operations_using("tabId");
        assert!(tab.requiredIn.iter().any(|operation| operation == "tab.reload"));
        assert!(tab.choiceIn.is_empty());
        assert!(tab.optionalIn.is_empty());

        let cursor = operations_using("cursor");
        assert!(cursor.requiredIn.is_empty());
        assert!(cursor.choiceIn.is_empty());
        assert_eq!(
            cursor.optionalIn,
            vec!["page.text.snapshot".to_string(), "page.elements.snapshot".to_string()]
        );

        let option = operations_using("index");
        assert_eq!(option.choiceIn, vec!["page.element.select_option".to_string()]);

        let url = operations_using("url");
        assert!(url.requiredIn.iter().any(|operation| operation == "tab.navigate"));
        assert!(url.choiceIn.iter().any(|operation| operation == "browser.create_tab"));
        assert!(url.optionalIn.is_empty());
    }

    #[core::prelude::v1::test]
    fn writes_usage_sentences() {
        let every_except: Vec<&str> = browser_operations()
            .iter()
            .map(String::as_str)
            .filter(|operation| !parameters_of(operation).required.iter().any(|key| key.as_str() == "tabId"))
            .collect();
        assert_eq!(describe_usage("tabId"), format!("Required for every operation except {}.", every_except.join(", ")));
        assert_eq!(
            describe_usage("index"),
            "Supply exactly one of value, label, index for page.element.select_option."
        );
        // `url` is required for tab.navigate and an exclusive choice for create_tab.
        assert_eq!(describe_usage("url"), "Required for tab.navigate. Supply exactly one of url, query for browser.create_tab.");
        assert_eq!(describe_usage("no-such-field"), "");
    }

    #[core::prelude::v1::test]
    fn keeps_existing_descriptions_and_skips_protocol_and_operation() {
        let source = json!({
            "anyOf": [
                { "type": "object", "properties": {
                    "protocol": { "type": "string", "description": "keep me" },
                    "operation": { "const": "tab.reload", "description": "keep me too" },
                    "tabId": { "type": "string", "description": "The tab." }
                }, "required": ["protocol", "operation", "tabId"] }
            ]
        });
        let schema = build_browser_run_tool_schema(&source).unwrap();
        assert_eq!(schema.properties.get("protocol").unwrap()["description"], json!("keep me"));
        assert_eq!(schema.properties.get("operation").unwrap()["description"], json!("keep me too"));
        let tab = schema.properties.get("tabId").unwrap()["description"].as_str().unwrap_or_default();
        assert!(tab.starts_with("The tab. Required for every operation except "), "{tab}");
        assert_eq!(schema.required, vec!["protocol".to_string(), "operation".to_string(), "tabId".to_string()]);
        assert!(build_browser_run_tool_schema(&json!({ "not": {} })).is_err());
    }
}

pub use crate::apps::desktop::src::backend::browser::browser_tool_schema::{enum_type, merge};

pub fn as_node(value: &Value) -> &SchemaNode {
    value
}

pub fn described_by(nodes: &[SchemaNode]) -> Option<String> {
    let mut texts: Vec<&str> = Vec::new();
    for node in nodes {
        if let Some(text) = node.get("description").and_then(Value::as_str).filter(|t| !t.is_empty()) {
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

pub fn merge_numeric_keywords(nodes: &[SchemaNode], target: &mut Map<String, Value>) {
    for keyword in ["minimum", "exclusiveMinimum", "minLength", "minItems"] {
        let values: Vec<f64> = nodes.iter().filter_map(|n| n.get(keyword).and_then(Value::as_f64)).collect();
        if values.len() == nodes.len() {
            target.insert(keyword.to_string(), json!(values.into_iter().fold(f64::INFINITY, f64::min)));
        }
    }
    for keyword in ["maximum", "exclusiveMaximum", "maxLength", "maxItems"] {
        let values: Vec<f64> = nodes.iter().filter_map(|n| n.get(keyword).and_then(Value::as_f64)).collect();
        if values.len() == nodes.len() {
            target.insert(keyword.to_string(), json!(values.into_iter().fold(f64::NEG_INFINITY, f64::max)));
        }
    }
    for keyword in ["pattern", "format"] {
        let mut unique: Vec<Value> = Vec::new();
        for node in nodes {
            if let Some(v) = node.get(keyword) {
                if !unique.contains(v) {
                    unique.push(v.clone());
                }
            }
        }
        if unique.len() == 1 && nodes.iter().all(|n| n.get(keyword).is_some()) {
            target.insert(keyword.to_string(), unique.remove(0));
        }
    }
}

pub fn merge_objects(nodes: &[SchemaNode]) -> SchemaNode {
    let mut merged = Map::new();
    let mut keys: Vec<String> = Vec::new();
    for node in nodes {
        for key in properties(node).keys() {
            push_unique(&mut keys, key.clone());
        }
    }
    for key in &keys {
        let candidates: Vec<SchemaNode> = nodes.iter().filter_map(|n| properties(n).get(key).cloned()).collect();
        merged.insert(key.clone(), merge(&candidates));
    }
    let shared: Vec<String> = nodes
        .first()
        .map(required)
        .unwrap_or_default()
        .into_iter()
        .filter(|k| merged.contains_key(k) && nodes.iter().all(|n| required(n).contains(k)))
        .collect();
    let mut out = Map::new();
    out.insert("type".into(), json!("object"));
    if let Some(desc) = described_by(nodes) {
        out.insert("description".into(), json!(desc));
    }
    if !shared.is_empty() {
        out.insert("required".into(), json!(shared));
    }
    out.insert("properties".into(), Value::Object(merged));
    if nodes.iter().all(|n| n.get("additionalProperties") == Some(&json!(false))) {
        out.insert("additionalProperties".into(), json!(false));
    }
    Value::Object(out)
}

pub fn merge_scalars(nodes: &[SchemaNode]) -> SchemaNode {
    let mut merged = Map::new();
    if let Some(desc) = described_by(nodes) {
        merged.insert("description".into(), json!(desc));
    }
    let mut types: Vec<Value> = Vec::new();
    for node in nodes {
        if let Some(v) = node.get("type") {
            push_unique(&mut types, v.clone());
        }
    }
    if types.len() != 1 || !types[0].is_string() {
        return Value::Object(merged);
    }
    let node_type = types.remove(0);
    merged.insert("type".into(), node_type.clone());
    if node_type != json!("boolean") && nodes.iter().all(|n| n.get("enum").is_some_and(Value::is_array)) {
        let mut values: Vec<Value> = Vec::new();
        for node in nodes {
            for item in node.get("enum").and_then(Value::as_array).cloned().unwrap_or_default() {
                push_unique(&mut values, item);
            }
        }
        merged.insert("enum".into(), Value::Array(values));
        return Value::Object(merged);
    }
    merge_numeric_keywords(nodes, &mut merged);
    let items: Vec<SchemaNode> = nodes.iter().filter_map(|n| n.get("items").cloned()).collect();
    if items.len() == nodes.len() {
        merged.insert("items".into(), merge(&items));
    }
    Value::Object(merged)
}
