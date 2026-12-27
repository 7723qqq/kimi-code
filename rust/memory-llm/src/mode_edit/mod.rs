pub mod gbnf;

use crate::types::EngineError;
use serde_json::{json, Value};
use std::collections::HashSet;

const SPARK_BOUNDARY_REPLACEMENTS: &[(&str, &str)] = &[
    ("<｜start▁of▁sentence｜>", ""),
    ("<｜end▁of▁sentence｜>", ""),
    ("<|System|>", "[System]"),
    ("<|User|>", "[User]"),
    ("<|Bot|>", "[Bot]"),
    ("<|Tool|>", "[Tool]"),
    ("<think>", "[think]"),
    ("</think>", "[/think]"),
    ("<tool_call>", "[tool_call]"),
    ("</tool_call>", "[/tool_call]"),
    ("<tool_response>", "[tool_response]"),
    ("</tool_response>", "[/tool_response]"),
];

pub fn sanitize_boundary_tags(input: &str) -> String {
    let mut out = input.to_string();
    for (needle, replacement) in SPARK_BOUNDARY_REPLACEMENTS {
        if out.contains(needle) {
            out = out.replace(needle, replacement);
        }
    }
    out
}

pub fn normalize_source_ref(raw: &str) -> String {
    let s = raw.trim();
    let lower = s.to_ascii_lowercase();
    for prefix in ["files://", "file://", "file:"] {
        if lower.starts_with(prefix) {
            return s[prefix.len()..].trim().to_string();
        }
    }
    s.to_string()
}

pub fn verify_source_refs(
    candidates: &[String],
    allowed: &[String],
) -> (Vec<String>, Vec<String>) {
    let allowed_set: HashSet<String> = allowed.iter().map(|s| normalize_source_ref(s)).collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut verified = Vec::new();
    let mut rejected = Vec::new();
    for raw in candidates {
        let norm = normalize_source_ref(raw);
        if norm.is_empty() {
            rejected.push(raw.clone());
        } else if allowed_set.contains(&norm) {
            if seen.insert(norm.clone()) {
                verified.push(norm);
            }
        } else {
            rejected.push(raw.clone());
        }
    }
    (verified, rejected)
}

pub fn extract_source_refs(value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(arr) = value.get("sourceRefs").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(s) = item.as_str() {
                out.push(s.to_string());
            }
        }
    }
    out
}

pub fn constrain_source_refs_schema(schema: &Value, allowed: Option<&[String]>) -> Value {
    let Some(refs) = allowed else {
        return schema.clone();
    };
    if refs.is_empty() {
        return schema.clone();
    }
    let mut cloned = schema.clone();
    if let Some(props) = cloned.get_mut("properties").and_then(|v| v.as_object_mut()) {
        if props.contains_key("sourceRefs") {
            props.insert(
                "sourceRefs".to_string(),
                json!({
                    "type": "array",
                    "items": { "type": "string", "enum": refs },
                    "minItems": 1
                }),
            );
        }
    }
    cloned
}

pub fn verify_value_grounding(
    value: &Value,
    allowed: Option<&[String]>,
) -> Result<(Vec<String>, Vec<String>), EngineError> {
    let candidates = extract_source_refs(value);
    if let Some(refs) = allowed {
        let (verified, rejected) = verify_source_refs(&candidates, refs);
        if !rejected.is_empty() {
            return Err(EngineError::Ungrounded(rejected.join(", ")));
        }
        Ok((verified, rejected))
    } else {
        Ok((candidates, Vec::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_rejects_ungrounded_refs() {
        assert_eq!(normalize_source_ref("File: src/a.ts:1-2"), "src/a.ts:1-2");
        assert_eq!(normalize_source_ref("files://src/b.ts:3-4"), "src/b.ts:3-4");
        let (ok, bad) = verify_source_refs(
            &["File: src/a.ts:1-2".into(), "src/fake.ts:9".into()],
            &["src/a.ts:1-2".into()],
        );
        assert_eq!(ok, vec!["src/a.ts:1-2"]);
        assert_eq!(bad, vec!["src/fake.ts:9"]);
    }

    #[test]
    fn constrains_schema_with_enum_and_min_items() {
        let schema = json!({
            "type": "object",
            "properties": { "sourceRefs": { "type": "array" } }
        });
        let constrained = constrain_source_refs_schema(&schema, Some(&["a:1".into()]));
        assert_eq!(constrained["properties"]["sourceRefs"]["minItems"], 1);
        assert_eq!(constrained["properties"]["sourceRefs"]["items"]["enum"], json!(["a:1"]));
    }
}
