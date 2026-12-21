//! Port of packages/app-core/src/lib/secondaryModel.ts.

use serde_json::{json, Map, Value};

pub fn build_secondary_model_patch(
    current: Option<&Value>,
    model: &str,
    effort: Option<&str>,
) -> Value {
    let mut patch = Map::new();
    patch.insert("defaultModel".to_string(), Value::String(model.to_string()));
    if let Some(models) = current
        .and_then(|c| c.get("models"))
        .and_then(Value::as_object)
    {
        if !models.contains_key(model) {
            let mut next = models.clone();
            next.insert(model.to_string(), Value::String(String::new()));
            patch.insert("models".to_string(), Value::Object(next));
        }
    }
    if let Some(effort) = effort.filter(|value| !value.is_empty()) {
        patch.insert("defaultEffort".to_string(), Value::String(effort.to_string()));
    }
    Value::Object(patch)
}

#[allow(dead_code)]
fn _json_marker() -> Value {
    json!({})
}

#[cfg(test)]
mod tests {
    use super::build_secondary_model_patch;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn adds_missing_model_and_optional_effort() {
        let current = json!({"defaultModel": "a", "models": {"a": "A"}});
        let patch = build_secondary_model_patch(Some(&current), "b", Some("high"));
        assert_eq!(patch["defaultModel"], "b");
        assert_eq!(patch["models"]["a"], "A");
        assert_eq!(patch["models"]["b"], "");
        assert_eq!(patch["defaultEffort"], "high");

        let existing = build_secondary_model_patch(Some(&current), "a", None);
        assert!(existing.get("models").is_none());
        assert!(existing.get("defaultEffort").is_none());

        let no_models = build_secondary_model_patch(Some(&json!({})), "a", Some(""));
        assert!(no_models.get("models").is_none());
        assert!(no_models.get("defaultEffort").is_none());
    }
}