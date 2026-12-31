//! Port of `packages/app-core/src/lib/effortSwitch.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use serde_json::Map;

pub const EFFORT_SWITCH_CONFIG_NAME: &str = "effort_switch_confirm";

pub type EffortSwitchRule = ModelSwitchRule;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffortSwitchDescriptions {
    pub enable: bool,
    pub items: std::collections::BTreeMap<String, ModelSwitchLocalizedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffortSwitchConfig {
    pub descriptions: EffortSwitchDescriptions,
    pub confirm: ModelSwitchConfirmConfig,
}

fn parse_descriptions(raw: Option<&Value>) -> EffortSwitchDescriptions {
    let Some(record) = raw.and_then(Value::as_object) else {
        return EffortSwitchDescriptions::default();
    };
    let mut items = std::collections::BTreeMap::new();
    if let Some(raw_items) = record.get("items").and_then(Value::as_object) {
        for (effort, value) in raw_items {
            if let Ok(Some(parsed)) = parse_model_switch_localized_string(Some(value)) {
                items.insert(effort.clone(), parsed);
            }
        }
    }
    EffortSwitchDescriptions {
        enable: record.get("enable").and_then(Value::as_bool) == Some(true),
        items,
    }
}

pub fn parse_effort_switch_config(raw: Option<&Value>) -> EffortSwitchConfig {
    let Some(record) = raw.and_then(Value::as_object) else {
        return EffortSwitchConfig::default();
    };
    EffortSwitchConfig {
        descriptions: parse_descriptions(record.get("descriptions")),
        confirm: parse_model_switch_confirm_config(record.get("confirm")),
    }
}

pub fn match_effort_switch_rule(
    config: Option<&EffortSwitchConfig>,
    from_effort: &str,
    to_effort: &str,
    session_type: &str,
    model_id: Option<&str>,
) -> Option<EffortSwitchRule> {
    match_model_switch_rule(
        config.map(|config| &config.confirm),
        from_effort,
        to_effort,
        session_type,
        model_id,
    )
}

pub fn resolve_effort_description(
    config: Option<&EffortSwitchConfig>,
    effort: &str,
    locale: &str,
) -> Option<String> {
    let config = config?;
    if !config.descriptions.enable {
        return None;
    }
    let description = config.descriptions.items.get(effort)?;
    if locale == "zh" {
        if let Some(zh) = &description.zh {
            return Some(zh.clone());
        }
    }
    description.en.clone()
}

fn descriptions_to_value(descriptions: &EffortSwitchDescriptions) -> Value {
    let mut items = Map::new();
    for (effort, localized) in &descriptions.items {
        let mut value = Map::new();
        if let Some(en) = &localized.en {
            value.insert("en".to_string(), Value::String(en.clone()));
        }
        if let Some(zh) = &localized.zh {
            value.insert("zh".to_string(), Value::String(zh.clone()));
        }
        items.insert(effort.clone(), Value::Object(value));
    }
    json!({
        "enable": descriptions.enable,
        "items": Value::Object(items),
    })
}

pub fn normalize_effort_descs(raw: &Value) -> Value {
    let record = raw.as_object();
    let descriptions = parse_descriptions(record.and_then(|record| record.get("descriptions")));
    descriptions_to_value(&descriptions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_value() -> Value {
        json!({
            "descriptions": {
                "enable": true,
                "items": {
                    "low": { "en": "Light reasoning.", "zh": "轻量思考。" },
                    "high": { "en": "Deeper reasoning.", "zh": "深入思考。" },
                    "max": { "en": "Maximum reasoning.", "zh": "最大思考强度。" }
                }
            },
            "confirm": {
                "enable": true,
                "rules": [
                    {
                        "from": "low",
                        "to": "high",
                        "session_type": "old",
                        "hint": { "en": "Switch effort?", "zh": "切换思考强度？" },
                        "warning": { "en": "Cache may be lost.", "zh": "缓存可能失效。" }
                    }
                ]
            }
        })
    }

    #[core::prelude::v1::test]
    fn parses_descriptions_and_confirm_independently() {
        let config = parse_effort_switch_config(Some(&config_value()));
        assert!(config.descriptions.enable);
        assert_eq!(config.descriptions.items.len(), 3);
        assert!(config.confirm.enable);
        assert_eq!(config.confirm.rules.len(), 1);

        let raw = json!({
            "descriptions": {
                "enable": false,
                "items": { "low": { "en": "Light reasoning." }, "high": { "en": 42 } }
            },
            "confirm": config_value()["confirm"].clone()
        });
        let parsed = parse_effort_switch_config(Some(&raw));
        assert!(!parsed.descriptions.enable);
        assert_eq!(parsed.descriptions.items.len(), 1);
        assert!(parsed.descriptions.items["low"].en.is_some());
    }

    #[core::prelude::v1::test]
    fn resolves_localized_descriptions_and_honors_enable_flag() {
        let config = parse_effort_switch_config(Some(&config_value()));
        assert_eq!(
            resolve_effort_description(Some(&config), "low", "zh").as_deref(),
            Some("轻量思考。")
        );
        assert_eq!(
            resolve_effort_description(Some(&config), "high", "en").as_deref(),
            Some("Deeper reasoning.")
        );
        assert!(resolve_effort_description(Some(&config), "off", "en").is_none());

        let disabled = parse_effort_switch_config(Some(&json!({
            "descriptions": {
                "enable": false,
                "items": { "low": { "en": "Light reasoning.", "zh": "轻量思考。" } }
            }
        })));
        assert!(resolve_effort_description(Some(&disabled), "low", "zh").is_none());
    }

    #[core::prelude::v1::test]
    fn matches_effort_rules_and_model_id() {
        let config = parse_effort_switch_config(Some(&config_value()));
        assert_eq!(
            match_effort_switch_rule(Some(&config), "low", "high", "old", None),
            Some(config.confirm.rules[0].clone())
        );
        assert!(match_effort_switch_rule(Some(&config), "low", "high", "new", None).is_none());

        let wildcard = parse_effort_switch_config(Some(&json!({
            "descriptions": { "enable": false, "items": {} },
            "confirm": { "enable": true, "rules": [{ "from": "*", "to": "*", "session_type": "all" }] }
        })));
        assert!(match_effort_switch_rule(Some(&wildcard), "high", "max", "new", None).is_some());

        let model_config = parse_effort_switch_config(Some(&json!({
            "descriptions": { "enable": false, "items": {} },
            "confirm": {
                "enable": true,
                "rules": [
                    { "from": "low", "to": "high", "session_type": "all", "model_id": "k2", "hint": { "en": "k2 only" } },
                    { "from": "low", "to": "high", "session_type": "all", "hint": { "en": "any model" } }
                ]
            }
        })));
        assert_eq!(
            match_effort_switch_rule(Some(&model_config), "low", "high", "old", Some("k2"))
                .and_then(|rule| rule.hint)
                .and_then(|hint| hint.en)
                .as_deref(),
            Some("k2 only")
        );
        assert_eq!(
            match_effort_switch_rule(Some(&model_config), "low", "high", "old", Some("k3"))
                .and_then(|rule| rule.hint)
                .and_then(|hint| hint.en)
                .as_deref(),
            Some("any model")
        );
    }

    #[core::prelude::v1::test]
    fn normalize_effort_descs_keeps_legacy_shape() {
        let normalized = normalize_effort_descs(&config_value());
        assert_eq!(normalized["enable"], true);
        assert_eq!(normalized["items"]["low"]["zh"], "轻量思考。");
        let invalid = normalize_effort_descs(&json!({
            "descriptions": { "enable": true, "items": { "low": 42, "high": { "en": "ok" } } }
        }));
        assert!(invalid["items"].get("low").is_none());
        assert_eq!(invalid["items"]["high"]["en"], "ok");
    }
}
