//! Port of packages/app-core/src/lib/secondaryModel.ts.

use serde_json::{json, Map, Value};

pub type SecondaryModelConfig = Value;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecondaryModelOptionRef {
    pub id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecondaryModelProviderGroup {
    pub provider: String,
    pub options: Vec<SecondaryModelOptionRef>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecondaryModelSelectionItem {
    pub alias: String,
    pub description: String,
    pub effort: String,
    pub provider_locked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecondaryModelSelection {
    pub follow_main: bool,
    pub all_providers: Vec<String>,
    pub items: Vec<SecondaryModelSelectionItem>,
    pub rule: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecondaryModelEntryInput {
    pub description: Option<String>,
    pub effort: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecondaryModelChoice {
    pub model: String,
    pub effort: Option<String>,
}

pub fn normalize_secondary_model_description(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\n' {
            while out.chars().last().map(char::is_whitespace).unwrap_or(false) {
                out.pop();
            }
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            out.push(' ');
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out.trim().to_string()
}

fn read_secondary_model_entry(entry: Option<&Value>) -> (String, String) {
    match entry {
        Some(Value::String(description)) => (description.clone(), String::new()),
        Some(Value::Object(object)) => (
            object
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            object
                .get("effort")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
        _ => (String::new(), String::new()),
    }
}

fn dedupe_strings(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        if !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

fn map_insert_preserve(
    map: &mut Vec<(String, SecondaryModelSelectionItem)>,
    key: String,
    value: SecondaryModelSelectionItem,
) {
    if let Some((_, existing)) = map.iter_mut().find(|(existing_key, _)| *existing_key == key) {
        *existing = value;
    } else {
        map.push((key, value));
    }
}

pub fn arrange_provider_models(
    items: &[SecondaryModelSelectionItem],
    groups: &[SecondaryModelProviderGroup],
    all_providers: &[String],
) -> Vec<SecondaryModelSelectionItem> {
    let mut by_alias: Vec<(String, SecondaryModelSelectionItem)> = Vec::new();
    for item in items {
        map_insert_preserve(&mut by_alias, item.alias.clone(), item.clone());
    }
    let mut grouped: Vec<(String, SecondaryModelSelectionItem)> = Vec::new();
    for group in groups {
        let locked = all_providers.contains(&group.provider);
        for option in &group.options {
            let existing = by_alias
                .iter()
                .find(|(alias, _)| *alias == option.id)
                .map(|(_, item)| item.clone());
            if locked {
                let mut item = existing.unwrap_or_else(|| SecondaryModelSelectionItem {
                    alias: option.id.clone(),
                    description: String::new(),
                    effort: String::new(),
                    provider_locked: false,
                });
                item.provider_locked = true;
                map_insert_preserve(&mut grouped, option.id.clone(), item);
            } else if let Some(item) = existing {
                if !item.provider_locked {
                    map_insert_preserve(&mut grouped, option.id.clone(), item);
                }
            }
        }
    }
    let mut out: Vec<SecondaryModelSelectionItem> =
        grouped.into_iter().map(|(_, item)| item).collect();
    for item in items {
        if item.provider_locked || out.iter().any(|existing| existing.alias == item.alias) {
            continue;
        }
        out.push(item.clone());
    }
    out
}

pub fn read_secondary_model_selection(
    config: Option<&Value>,
    groups: &[SecondaryModelProviderGroup],
) -> SecondaryModelSelection {
    let Some(config_object) = config.and_then(Value::as_object) else {
        return SecondaryModelSelection {
            follow_main: true,
            all_providers: Vec::new(),
            items: Vec::new(),
            rule: String::new(),
        };
    };
    let all_providers = dedupe_strings(
        config_object
            .get("providers")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default(),
    );
    let listed: Vec<SecondaryModelSelectionItem> = config_object
        .get("models")
        .and_then(Value::as_object)
        .map(|models| {
            models
                .iter()
                .map(|(alias, raw)| {
                    let (description, effort) = read_secondary_model_entry(Some(raw));
                    SecondaryModelSelectionItem {
                        alias: alias.clone(),
                        description,
                        effort,
                        provider_locked: false,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let items = arrange_provider_models(&listed, groups, &all_providers);
    SecondaryModelSelection {
        follow_main: (items.is_empty() && all_providers.is_empty())
            || config_object.get("followMain").and_then(Value::as_bool) == Some(true),
        all_providers,
        items,
        rule: config_object
            .get("rule")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    }
}

pub fn serialize_secondary_model_entry(entry: &SecondaryModelEntryInput) -> Value {
    let description = entry.description.as_deref().unwrap_or("");
    let effort = entry.effort.as_deref().unwrap_or("");
    if effort.is_empty() {
        return Value::String(description.to_string());
    }
    if description.is_empty() {
        json!({ "effort": effort })
    } else {
        json!({ "description": description, "effort": effort })
    }
}

pub fn serialize_secondary_model_entry_parts(description: &str, effort: &str) -> Value {
    serialize_secondary_model_entry(&SecondaryModelEntryInput {
        description: Some(description.to_string()),
        effort: Some(effort.to_string()),
    })
}

pub fn build_secondary_model_config(selection: &SecondaryModelSelection) -> Option<Value> {
    let all_providers = dedupe_strings(selection.all_providers.iter().cloned());
    let rule = selection.rule.trim();
    if selection.items.is_empty() && all_providers.is_empty() && rule.is_empty() {
        return None;
    }
    let mut config = Map::new();
    let mut models = Map::new();
    for item in &selection.items {
        let entry = serialize_secondary_model_entry_parts(&item.description, &item.effort);
        if item.provider_locked && entry == Value::String(String::new()) {
            continue;
        }
        models.insert(item.alias.clone(), entry);
    }
    if selection.follow_main {
        config.insert("followMain".to_string(), Value::Bool(true));
    }
    if !all_providers.is_empty() {
        config.insert(
            "providers".to_string(),
            Value::Array(all_providers.into_iter().map(Value::String).collect()),
        );
    }
    if !models.is_empty() {
        config.insert("models".to_string(), Value::Object(models));
    }
    if !rule.is_empty() {
        config.insert("rule".to_string(), Value::String(rule.to_string()));
    }
    Some(Value::Object(config))
}

pub fn build_secondary_model_patch(
    current: Option<&Value>,
    choice: &SecondaryModelChoice,
) -> Value {
    let existing = current
        .and_then(Value::as_object)
        .and_then(|current| current.get("models"))
        .and_then(Value::as_object);
    let current_entry = existing.and_then(|models| models.get(&choice.model)).cloned();
    let mut models = Map::new();
    if let Some(existing) = existing {
        for alias in existing.keys() {
            if alias != &choice.model {
                models.insert(alias.clone(), Value::Null);
            }
        }
    }
    let effort = choice.effort.as_deref().filter(|effort| !effort.is_empty());
    let entry = if let Some(effort) = effort {
        let description = match current_entry.as_ref() {
            Some(Value::String(description)) => description.clone(),
            Some(Value::Object(object)) => object
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            _ => String::new(),
        };
        serialize_secondary_model_entry_parts(&description, effort)
    } else {
        current_entry.unwrap_or_else(|| Value::String(String::new()))
    };
    models.insert(choice.model.clone(), entry);
    json!({
        "followMain": Value::Null,
        "providers": Value::Null,
        "models": Value::Object(models),
    })
}

fn scalar_patch(next: Option<&Map<String, Value>>, current: Option<&Map<String, Value>>, key: &str) -> Option<Value> {
    if let Some(value) = next.and_then(|object| object.get(key)) {
        return Some(value.clone());
    }
    current
        .and_then(|object| object.get(key))
        .map(|_| Value::Null)
}

pub fn to_secondary_model_config_patch(
    current: Option<&Value>,
    next: Option<&Value>,
) -> Value {
    let Some(next) = next.filter(|value| !value.is_null()) else {
        return Value::Null;
    };
    let current_object = current.and_then(Value::as_object);
    let next_object = next.as_object();
    let mut patch = Map::new();
    for key in ["followMain", "providers", "rule"] {
        if let Some(value) = scalar_patch(next_object, current_object, key) {
            patch.insert(key.to_string(), value);
        }
    }
    if let Some(next_models) = next_object.and_then(|object| object.get("models")) {
        let mut models = next_models.as_object().cloned().unwrap_or_default();
        if let Some(current_models) = current_object
            .and_then(|object| object.get("models"))
            .and_then(Value::as_object)
        {
            for alias in current_models.keys() {
                if !models.contains_key(alias) {
                    models.insert(alias.clone(), Value::Null);
                }
            }
        }
        patch.insert("models".to_string(), Value::Object(models));
    } else if current_object.and_then(|object| object.get("models")).is_some() {
        patch.insert("models".to_string(), Value::Null);
    }
    Value::Object(patch)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(alias: &str, description: &str, effort: &str) -> SecondaryModelSelectionItem {
        SecondaryModelSelectionItem {
            alias: alias.to_string(),
            description: description.to_string(),
            effort: effort.to_string(),
            provider_locked: false,
        }
    }

    #[core::prelude::v1::test]
    fn reads_unconfigured_null_and_empty_sections() {
        for config in [None, Some(&json!(null)), Some(&json!({}))] {
            let selection = read_secondary_model_selection(config, &[]);
            assert!(selection.follow_main);
            assert!(selection.all_providers.is_empty());
            assert!(selection.items.is_empty());
            assert_eq!(selection.rule, "");
        }
        let config = json!({
            "followMain": true,
            "rule": "Cost first",
            "models": { "a": "fast", "b": { "description": "smart", "effort": "high" } }
        });
        let selection = read_secondary_model_selection(Some(&config), &[]);
        assert!(selection.follow_main);
        assert_eq!(
            selection.items,
            vec![item("a", "fast", ""), item("b", "smart", "high")]
        );
        assert_eq!(selection.rule, "Cost first");
    }

    #[core::prelude::v1::test]
    fn arranges_group_order_locks_covered_items_and_puts_ungrouped_last() {
        let config = json!({
            "providers": ["acme", "missing-provider"],
            "models": {
                "solo": "standalone",
                "acme/smart": { "description": "hard", "effort": "high" },
                "other/extra": "spare",
                "other/plain": ""
            }
        });
        let groups = vec![
            SecondaryModelProviderGroup {
                provider: "other".to_string(),
                options: vec![
                    SecondaryModelOptionRef { id: "other/plain".to_string() },
                    SecondaryModelOptionRef { id: "other/unpicked".to_string() },
                    SecondaryModelOptionRef { id: "other/extra".to_string() },
                ],
            },
            SecondaryModelProviderGroup {
                provider: "acme".to_string(),
                options: vec![
                    SecondaryModelOptionRef { id: "acme/fast".to_string() },
                    SecondaryModelOptionRef { id: "acme/smart".to_string() },
                ],
            },
        ];
        let selection = read_secondary_model_selection(Some(&config), &groups);
        assert!(!selection.follow_main);
        assert_eq!(selection.all_providers, vec!["acme", "missing-provider"]);
        assert_eq!(selection.items.len(), 5);
        assert_eq!(selection.items[0].alias, "other/plain");
        assert!(!selection.items[0].provider_locked);
        assert_eq!(selection.items[1].alias, "other/extra");
        assert!(!selection.items[1].provider_locked);
        assert_eq!(selection.items[2].alias, "acme/fast");
        assert!(selection.items[2].provider_locked);
        assert_eq!(selection.items[3].alias, "acme/smart");
        assert_eq!(selection.items[3].description, "hard");
        assert_eq!(selection.items[3].effort, "high");
        assert!(selection.items[3].provider_locked);
        assert_eq!(selection.items[4].alias, "solo");
    }

    #[core::prelude::v1::test]
    fn builds_config_with_follow_providers_rule_and_locked_items() {
        let follow_only = SecondaryModelSelection {
            follow_main: true,
            ..Default::default()
        };
        assert_eq!(build_secondary_model_config(&follow_only), None);
        let rule_only = SecondaryModelSelection {
            follow_main: true,
            rule: "  Cost first  ".to_string(),
            ..Default::default()
        };
        assert_eq!(
            build_secondary_model_config(&rule_only),
            Some(json!({ "followMain": true, "rule": "Cost first" }))
        );
        let annotated = SecondaryModelSelection {
            follow_main: true,
            items: vec![item("a", "fast", "low")],
            rule: "  Use a  ".to_string(),
            ..Default::default()
        };
        assert_eq!(
            build_secondary_model_config(&annotated),
            Some(json!({
                "followMain": true,
                "models": { "a": { "description": "fast", "effort": "low" } },
                "rule": "Use a"
            }))
        );
        let concrete = SecondaryModelSelection {
            follow_main: false,
            items: vec![item("b", "smart", ""), item("a", "", "high")],
            ..Default::default()
        };
        assert_eq!(
            build_secondary_model_config(&concrete),
            Some(json!({ "models": { "b": "smart", "a": { "effort": "high" } } }))
        );
        let locked = SecondaryModelSelection {
            follow_main: true,
            all_providers: vec!["acme".to_string(), "acme".to_string()],
            items: vec![
                SecondaryModelSelectionItem {
                    provider_locked: true,
                    ..item("acme/fast", "", "")
                },
                SecondaryModelSelectionItem {
                    provider_locked: true,
                    ..item("acme/smart", "hard", "")
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            build_secondary_model_config(&locked),
            Some(json!({
                "followMain": true,
                "providers": ["acme"],
                "models": { "acme/smart": "hard" }
            }))
        );
        let providers_only = SecondaryModelSelection {
            all_providers: vec!["acme".to_string()],
            items: vec![SecondaryModelSelectionItem {
                provider_locked: true,
                ..item("acme/fast", "", "")
            }],
            ..Default::default()
        };
        assert_eq!(
            build_secondary_model_config(&providers_only),
            Some(json!({ "providers": ["acme"] }))
        );
    }

    #[core::prelude::v1::test]
    fn serializes_description_effort_entries() {
        assert_eq!(
            serialize_secondary_model_entry_parts("fast", ""),
            json!("fast")
        );
        assert_eq!(
            serialize_secondary_model_entry_parts("", "high"),
            json!({ "effort": "high" })
        );
        assert_eq!(
            serialize_secondary_model_entry_parts("fast", "low"),
            json!({ "description": "fast", "effort": "low" })
        );
    }

    #[core::prelude::v1::test]
    fn builds_secondary_model_patch_for_choice() {
        let current = json!({
            "models": { "a": "fast", "b": { "description": "smart", "effort": "high" } }
        });
        let patch = build_secondary_model_patch(
            Some(&current),
            &SecondaryModelChoice {
                model: "b".to_string(),
                effort: Some("low".to_string()),
            },
        );
        assert_eq!(patch["followMain"], Value::Null);
        assert_eq!(patch["providers"], Value::Null);
        assert_eq!(patch["models"]["a"], Value::Null);
        assert_eq!(
            patch["models"]["b"],
            json!({ "description": "smart", "effort": "low" })
        );
        let plain = build_secondary_model_patch(
            None,
            &SecondaryModelChoice {
                model: "x".to_string(),
                effort: None,
            },
        );
        assert_eq!(plain["models"]["x"], json!(""));
    }

    #[core::prelude::v1::test]
    fn converts_next_config_to_patch() {
        let current = json!({ "models": { "a": "" } });
        assert_eq!(
            to_secondary_model_config_patch(Some(&current), None),
            Value::Null
        );
        let current = json!({
            "rule": "Cost first",
            "followMain": true,
            "models": { "a": "fast", "b": "smart" }
        });
        let next = json!({
            "followMain": true,
            "models": { "a": "fast", "b": { "description": "smart", "effort": "high" } }
        });
        assert_eq!(
            to_secondary_model_config_patch(Some(&current), Some(&next)),
            json!({
                "followMain": true,
                "rule": Value::Null,
                "models": { "a": "fast", "b": { "description": "smart", "effort": "high" } }
            })
        );
        let current = json!({
            "followMain": true,
            "providers": ["acme"],
            "models": { "a": "" }
        });
        let next = json!({ "followMain": true });
        assert_eq!(
            to_secondary_model_config_patch(Some(&current), Some(&next)),
            json!({ "followMain": true, "providers": Value::Null, "models": Value::Null })
        );
    }

    #[core::prelude::v1::test]
    fn normalizes_embedded_line_breaks_in_descriptions() {
        assert_eq!(
            normalize_secondary_model_description("  快速检索\n适合小改动\r\n  成本低  "),
            "快速检索 适合小改动 成本低"
        );
    }
}
