//! Port of `packages/app-core/src/lib/modelSwitchConfirm.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use serde_json::Map;

pub const MODEL_SWITCH_CONFIRM_CONFIG_NAME: &str = "model_switch_confirm";
pub const MODEL_SWITCH_SESSION_OLD: &str = "old";
pub const MODEL_SWITCH_SESSION_NEW: &str = "new";
pub const MODEL_SWITCH_SESSION_ALL: &str = "all";

pub type ModelSwitchSessionType = String;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelSwitchIdList {
    One(String),
    Many(Vec<String>),
}

impl ModelSwitchIdList {
    pub fn includes(&self, model_id: &str) -> bool {
        match self {
            Self::One(candidate) if candidate == "*" => true,
            Self::One(candidate) => candidate == model_id,
            Self::Many(candidates) => candidates.iter().any(|candidate| candidate == model_id),
        }
    }

    fn to_value(&self) -> Value {
        match self {
            Self::One(value) => Value::String(value.clone()),
            Self::Many(values) => Value::Array(
                values.iter().cloned().map(Value::String).collect(),
            ),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelSwitchLocalizedString {
    pub en: Option<String>,
    pub zh: Option<String>,
}

impl ModelSwitchLocalizedString {
    fn to_value(&self) -> Value {
        let mut out = Map::new();
        if let Some(en) = &self.en {
            out.insert("en".to_string(), Value::String(en.clone()));
        }
        if let Some(zh) = &self.zh {
            out.insert("zh".to_string(), Value::String(zh.clone()));
        }
        Value::Object(out)
    }

    fn resolve(&self, locale: &str) -> Option<String> {
        if locale == "zh" {
            if let Some(zh) = &self.zh {
                return Some(zh.clone());
            }
        }
        self.en.clone()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSwitchRule {
    pub from: ModelSwitchIdList,
    pub to: ModelSwitchIdList,
    pub session_type: ModelSwitchSessionType,
    pub model_id: Option<ModelSwitchIdList>,
    pub hint: Option<ModelSwitchLocalizedString>,
    pub warning: Option<ModelSwitchLocalizedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelSwitchConfirmConfig {
    pub enable: bool,
    pub rules: Vec<ModelSwitchRule>,
}

pub fn parse_model_switch_localized_string(
    raw: Option<&Value>,
) -> Result<Option<ModelSwitchLocalizedString>, ()> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let Some(record) = raw.as_object() else {
        return Err(());
    };
    if let Some(en) = record.get("en") {
        if !en.is_string() {
            return Err(());
        }
    }
    if let Some(zh) = record.get("zh") {
        if !zh.is_string() {
            return Err(());
        }
    }
    Ok(Some(ModelSwitchLocalizedString {
        en: record.get("en").and_then(Value::as_str).map(str::to_string),
        zh: record.get("zh").and_then(Value::as_str).map(str::to_string),
    }))
}

fn parse_id_list(raw: Option<&Value>) -> Option<ModelSwitchIdList> {
    match raw? {
        Value::String(text) => Some(ModelSwitchIdList::One(text.clone())),
        Value::Array(entries) => {
            if entries.is_empty() || !entries.iter().all(Value::is_string) {
                return None;
            }
            Some(ModelSwitchIdList::Many(
                entries
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
            ))
        }
        _ => None,
    }
}

fn parse_rule(raw: &Value) -> Option<ModelSwitchRule> {
    let record = raw.as_object()?;
    let from = parse_id_list(record.get("from"))?;
    let to = parse_id_list(record.get("to"))?;
    let session_type = record.get("session_type")?.as_str()?;
    if session_type != MODEL_SWITCH_SESSION_OLD
        && session_type != MODEL_SWITCH_SESSION_NEW
        && session_type != MODEL_SWITCH_SESSION_ALL
    {
        return None;
    }
    let model_id = if let Some(raw_model_id) = record.get("model_id") {
        Some(parse_id_list(Some(raw_model_id))?)
    } else {
        None
    };
    let hint = parse_model_switch_localized_string(record.get("hint")).ok()?;
    let warning = parse_model_switch_localized_string(record.get("warning")).ok()?;
    Some(ModelSwitchRule {
        from,
        to,
        session_type: session_type.to_string(),
        model_id,
        hint,
        warning,
    })
}

pub fn parse_model_switch_confirm_config(raw: Option<&Value>) -> ModelSwitchConfirmConfig {
    let Some(record) = raw.and_then(Value::as_object) else {
        return ModelSwitchConfirmConfig::default();
    };
    let enable = record.get("enable").and_then(Value::as_bool).unwrap_or(false);
    let rules = record
        .get("rules")
        .and_then(Value::as_array)
        .map(|entries| entries.iter().filter_map(parse_rule).collect())
        .unwrap_or_default();
    ModelSwitchConfirmConfig { enable, rules }
}

pub fn match_model_switch_rule(
    config: Option<&ModelSwitchConfirmConfig>,
    from_model_id: &str,
    to_model_id: &str,
    session_type: &str,
    model_id: Option<&str>,
) -> Option<ModelSwitchRule> {
    let config = config?;
    if !config.enable {
        return None;
    }
    config
        .rules
        .iter()
        .find(|rule| {
            (rule.session_type == MODEL_SWITCH_SESSION_ALL || rule.session_type == session_type)
                && rule
                    .model_id
                    .as_ref()
                    .map(|selector| {
                        model_id
                            .map(|model_id| selector.includes(model_id))
                            .unwrap_or(false)
                    })
                    .unwrap_or(true)
                && rule.from.includes(from_model_id)
                && rule.to.includes(to_model_id)
        })
        .cloned()
}

pub fn upstream_model_id_from_config_models(
    models: Option<&Value>,
    alias_id: &str,
) -> Option<String> {
    let entry = models?.as_object()?.get(alias_id)?;
    let model = entry.as_object()?.get("model")?;
    model.as_str().map(str::to_string)
}

pub fn resolve_model_switch_hint(
    rule: Option<&ModelSwitchRule>,
    locale: &str,
) -> Option<String> {
    rule?.hint.as_ref()?.resolve(locale)
}

pub fn resolve_model_switch_warning(
    rule: Option<&ModelSwitchRule>,
    locale: &str,
) -> Option<String> {
    rule?.warning.as_ref()?.resolve(locale)
}

fn rule_to_value(rule: &ModelSwitchRule) -> Value {
    let mut out = Map::new();
    out.insert("from".to_string(), rule.from.to_value());
    out.insert("to".to_string(), rule.to.to_value());
    out.insert(
        "session_type".to_string(),
        Value::String(rule.session_type.clone()),
    );
    if let Some(model_id) = &rule.model_id {
        out.insert("model_id".to_string(), model_id.to_value());
    }
    if let Some(hint) = &rule.hint {
        out.insert("hint".to_string(), hint.to_value());
    }
    if let Some(warning) = &rule.warning {
        out.insert("warning".to_string(), warning.to_value());
    }
    Value::Object(out)
}

pub fn normalize_model_switch(raw: &Value) -> Value {
    let config = parse_model_switch_confirm_config(Some(raw));
    json!({
        "enable": config.enable,
        "rules": config.rules.iter().map(rule_to_value).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(rules: Vec<ModelSwitchRule>) -> ModelSwitchConfirmConfig {
        ModelSwitchConfirmConfig { enable: true, rules }
    }

    fn rule(from: ModelSwitchIdList, to: ModelSwitchIdList, session_type: &str) -> ModelSwitchRule {
        ModelSwitchRule {
            from,
            to,
            session_type: session_type.to_string(),
            model_id: None,
            hint: None,
            warning: None,
        }
    }

    #[core::prelude::v1::test]
    fn parses_session_types_hints_and_warnings() {
        let raw = json!({
            "enable": true,
            "rules": [
                {
                    "from": "a",
                    "to": "b",
                    "session_type": "old",
                    "hint": { "en": "Cache lost.", "zh": "缓存失效。" },
                    "warning": { "en": "Highspeed warning", "zh": "高速警告" }
                },
                { "from": "c", "to": "d", "session_type": "new" },
                { "from": "e", "to": "f", "session_type": "all" }
            ]
        });
        let config = parse_model_switch_confirm_config(Some(&raw));
        assert!(config.enable);
        assert_eq!(config.rules.len(), 3);
        assert_eq!(config.rules[0].session_type, "old");
        assert_eq!(
            config.rules[0].hint.as_ref().and_then(|h| h.en.as_deref()),
            Some("Cache lost.")
        );
        assert_eq!(
            config.rules[0].warning.as_ref().and_then(|w| w.zh.as_deref()),
            Some("高速警告")
        );
        assert!(config.rules[1].hint.is_none());
    }

    #[core::prelude::v1::test]
    fn drops_invalid_rules_and_keeps_valid_ones() {
        let raw = json!({
            "enable": true,
            "rules": [
                { "from": "a", "to": "b" },
                { "from": "a", "to": "b", "session_type": "invalid" },
                { "from": "a", "session_type": "old" },
                { "to": "b", "session_type": "old" },
                { "from": 1, "to": "b", "session_type": "old" },
                "not-an-object",
                { "from": "c", "to": "d", "session_type": "old", "hint": 42 },
                { "from": "e", "to": "f", "session_type": "old", "warning": { "en": 7 } },
                { "from": "g", "to": "h", "session_type": "old", "hint": { "zh": "仅中文" } }
            ]
        });
        let config = parse_model_switch_confirm_config(Some(&raw));
        assert_eq!(config.rules.len(), 1);
        assert_eq!(config.rules[0].from, ModelSwitchIdList::One("g".to_string()));
        let hint = config.rules[0].hint.as_ref().unwrap();
        assert!(hint.en.is_none());
        assert_eq!(hint.zh.as_deref(), Some("仅中文"));
    }

    #[core::prelude::v1::test]
    fn keeps_valid_id_lists_and_drops_empty_or_mixed_lists() {
        let raw = json!({
            "enable": true,
            "rules": [
                { "from": ["a", "b"], "to": "c", "session_type": "old" },
                { "from": "d", "to": ["e", "f"], "session_type": "old" },
                { "from": [], "to": "g", "session_type": "old" },
                { "from": ["a", 1], "to": "c", "session_type": "old" },
                { "from": "h", "to": [1], "session_type": "old" }
            ]
        });
        let config = parse_model_switch_confirm_config(Some(&raw));
        assert_eq!(config.rules.len(), 2);
        assert_eq!(
            config.rules[0].from,
            ModelSwitchIdList::Many(vec!["a".to_string(), "b".to_string()])
        );
        assert_eq!(
            config.rules[1].to,
            ModelSwitchIdList::Many(vec!["e".to_string(), "f".to_string()])
        );
    }

    #[core::prelude::v1::test]
    fn falls_back_to_disabled_for_bad_payload_or_enable() {
        assert!(!parse_model_switch_confirm_config(None).enable);
        assert!(!parse_model_switch_confirm_config(Some(&json!("nope"))).enable);
        assert!(!parse_model_switch_confirm_config(Some(&json!(null))).enable);
        let raw = json!({
            "enable": "yes",
            "rules": [{ "from": "a", "to": "b", "session_type": "old" }]
        });
        let config = parse_model_switch_confirm_config(Some(&raw));
        assert!(!config.enable);
        assert_eq!(config.rules.len(), 1);
    }

    #[core::prelude::v1::test]
    fn matches_exact_list_wildcard_and_session_types() {
        let listed = enabled(vec![rule(
            ModelSwitchIdList::Many(vec!["a".to_string(), "b".to_string()]),
            ModelSwitchIdList::Many(vec!["c".to_string(), "d".to_string()]),
            "old",
        )]);
        assert!(match_model_switch_rule(Some(&listed), "a", "c", "old", None).is_some());
        assert!(match_model_switch_rule(Some(&listed), "b", "d", "old", None).is_some());
        assert!(match_model_switch_rule(Some(&listed), "x", "c", "old", None).is_none());
        assert!(match_model_switch_rule(Some(&listed), "a", "x", "old", None).is_none());

        let old_rule = rule(
            ModelSwitchIdList::One("a".to_string()),
            ModelSwitchIdList::One("b".to_string()),
            "old",
        );
        let old = enabled(vec![old_rule.clone()]);
        assert_eq!(match_model_switch_rule(Some(&old), "a", "b", "old", None), Some(old_rule));
        assert!(match_model_switch_rule(Some(&old), "a", "b", "new", None).is_none());

        let all_rule = rule(
            ModelSwitchIdList::One("*".to_string()),
            ModelSwitchIdList::One("*".to_string()),
            "all",
        );
        let both = enabled(vec![all_rule.clone()]);
        assert_eq!(match_model_switch_rule(Some(&both), "a", "b", "new", None), Some(all_rule));
    }

    #[core::prelude::v1::test]
    fn star_in_array_is_literal_and_disabled_config_never_matches() {
        let config = enabled(vec![
            rule(
                ModelSwitchIdList::Many(vec!["*".to_string()]),
                ModelSwitchIdList::One("b".to_string()),
                "old",
            ),
            rule(
                ModelSwitchIdList::One("a".to_string()),
                ModelSwitchIdList::Many(vec!["*".to_string()]),
                "old",
            ),
        ]);
        assert!(match_model_switch_rule(Some(&config), "a", "b", "old", None).is_none());
        let disabled = ModelSwitchConfirmConfig { enable: false, rules: config.rules };
        assert!(match_model_switch_rule(Some(&disabled), "a", "b", "old", None).is_none());
        assert!(match_model_switch_rule(None, "a", "b", "old", None).is_none());
    }

    #[core::prelude::v1::test]
    fn filters_by_model_id_and_uses_first_match() {
        let mut k2 = rule(
            ModelSwitchIdList::One("*".to_string()),
            ModelSwitchIdList::One("*".to_string()),
            "all",
        );
        k2.model_id = Some(ModelSwitchIdList::One("k2".to_string()));
        k2.hint = Some(ModelSwitchLocalizedString { en: Some("k2".to_string()), zh: None });
        let fallback = rule(
            ModelSwitchIdList::One("*".to_string()),
            ModelSwitchIdList::One("*".to_string()),
            "all",
        );
        let config = enabled(vec![k2, fallback]);
        assert_eq!(
            match_model_switch_rule(Some(&config), "low", "high", "old", Some("k2"))
                .and_then(|rule| rule.hint)
                .and_then(|hint| hint.en)
                .as_deref(),
            Some("k2")
        );
        assert!(match_model_switch_rule(Some(&config), "low", "high", "old", Some("k3"))
            .and_then(|rule| rule.hint)
            .is_none());
        assert!(match_model_switch_rule(Some(&config), "low", "high", "old", None)
            .and_then(|rule| rule.hint)
            .is_none());
    }

    #[core::prelude::v1::test]
    fn resolves_localized_text_with_en_fallback() {
        let rule = ModelSwitchRule {
            from: ModelSwitchIdList::One("a".to_string()),
            to: ModelSwitchIdList::One("b".to_string()),
            session_type: "old".to_string(),
            model_id: None,
            hint: Some(ModelSwitchLocalizedString {
                en: Some("Cache lost.".to_string()),
                zh: Some("缓存失效。".to_string()),
            }),
            warning: Some(ModelSwitchLocalizedString {
                en: Some("Highspeed warning".to_string()),
                zh: Some("高速警告".to_string()),
            }),
        };
        assert_eq!(resolve_model_switch_hint(Some(&rule), "zh").as_deref(), Some("缓存失效。"));
        assert_eq!(resolve_model_switch_hint(Some(&rule), "en").as_deref(), Some("Cache lost."));
        let en_only = ModelSwitchRule {
            hint: Some(ModelSwitchLocalizedString { en: Some("Cache lost.".to_string()), zh: None }),
            ..rule.clone()
        };
        assert_eq!(resolve_model_switch_hint(Some(&en_only), "zh").as_deref(), Some("Cache lost."));
        let zh_only = ModelSwitchRule {
            hint: Some(ModelSwitchLocalizedString { en: None, zh: Some("仅中文".to_string()) }),
            ..rule
        };
        assert!(resolve_model_switch_hint(Some(&zh_only), "en").is_none());
        assert!(resolve_model_switch_hint(None, "en").is_none());
    }

    #[core::prelude::v1::test]
    fn reads_upstream_model_from_config_models() {
        let models = json!({
            "kimi-code/k3": { "provider": "kimi-code", "model": "k3" },
            "kimi-code/k3-256k": { "provider": "kimi-code", "model": "k3-256k" }
        });
        assert_eq!(
            upstream_model_id_from_config_models(Some(&models), "kimi-code/k3").as_deref(),
            Some("k3")
        );
        assert_eq!(upstream_model_id_from_config_models(Some(&models), "kimi-code/k2"), None);
        assert_eq!(upstream_model_id_from_config_models(None, "kimi-code/k3"), None);
        let malformed = json!({ "a": "junk", "b": {}, "c": { "model": 1 } });
        assert_eq!(upstream_model_id_from_config_models(Some(&malformed), "a"), None);
        assert_eq!(upstream_model_id_from_config_models(Some(&malformed), "b"), None);
        assert_eq!(upstream_model_id_from_config_models(Some(&malformed), "c"), None);
    }

    #[core::prelude::v1::test]
    fn normalize_model_switch_serializes_parsed_config() {
        let raw = json!({
            "enable": true,
            "rules": [
                { "from": "a", "to": ["b"], "session_type": "old", "hint": { "zh": "提示" } },
                { "from": "bad" }
            ]
        });
        let normalized = normalize_model_switch(&raw);
        assert_eq!(normalized["enable"], true);
        assert_eq!(normalized["rules"].as_array().unwrap().len(), 1);
        assert_eq!(normalized["rules"][0]["hint"]["zh"], "提示");
    }
}
