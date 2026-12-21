//! Port of `packages/product/src/session-rating/common/survey-popup-config.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::LazyLock;

pub const TS_SOURCE: &str = "packages/product/src/session-rating/common/survey-popup-config.ts";
pub const TS_LINES: usize = 92;

#[derive(Clone, Debug, PartialEq)]
pub struct SurveyPopupConfig {
    pub probability: f64,
    pub on_for_models: Vec<String>,
    pub min_time_before_feedback_ms: f64,
    pub min_user_turns_before_feedback: i64,
    pub min_time_between_feedback_ms: f64,
    pub min_user_turns_between_feedback: i64,
    pub min_time_between_global_feedback_ms: f64,
    pub long_context_survey_threshold: f64,
    pub long_context_probability: f64,
    pub long_context_trigger_mode: String,
}

static DEFAULT_CONFIG: LazyLock<SurveyPopupConfig> = LazyLock::new(|| SurveyPopupConfig {
    probability: 0.005,
    on_for_models: vec!["*".to_string()],
    min_time_before_feedback_ms: 600_000.0,
    min_user_turns_before_feedback: 5,
    min_time_between_feedback_ms: 3_600_000.0,
    min_user_turns_between_feedback: 10,
    min_time_between_global_feedback_ms: 100_000_000.0,
    long_context_survey_threshold: 200_000.0,
    long_context_probability: 0.2,
    long_context_trigger_mode: "virtual_context".to_string(),
});

pub fn default_survey_popup_config() -> SurveyPopupConfig {
    DEFAULT_CONFIG.clone()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurveyPopupOverride {
    pub probability: Option<f64>,
    pub min_time_before_feedback_ms: Option<f64>,
    pub min_user_turns_before_feedback: Option<i64>,
    pub min_time_between_feedback_ms: Option<f64>,
    pub min_user_turns_between_feedback: Option<i64>,
    pub min_time_between_global_feedback_ms: Option<f64>,
    pub long_context_survey_threshold: Option<f64>,
    pub long_context_probability: Option<f64>,
    pub long_context_trigger_mode: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurveyPopupPayload {
    pub config: SurveyPopupConfig,
    pub model_overrides: HashMap<String, SurveyPopupOverride>,
}

pub fn default_survey_popup_payload() -> SurveyPopupPayload {
    SurveyPopupPayload { config: default_survey_popup_config(), model_overrides: HashMap::new() }
}

fn parse_probability(v: &Value) -> Option<f64> {
    let n = v.as_f64()?;
    if (0.0..=1.0).contains(&n) { Some(n) } else { None }
}

fn parse_non_negative(v: &Value) -> Option<f64> {
    let n = v.as_f64()?;
    if n >= 0.0 { Some(n) } else { None }
}

fn parse_non_negative_int(v: &Value) -> Option<i64> {
    let n = v.as_f64()?;
    if n >= 0.0 && n.fract() == 0.0 { Some(n as i64) } else { None }
}

fn parse_trigger_mode(v: &Value) -> Option<String> {
    match v.as_str()? {
        "cumulative" => Some("cumulative".to_string()),
        "virtual_context" => Some("virtual_context".to_string()),
        _ => None,
    }
}

fn parse_override(entry: &Value) -> Option<SurveyPopupOverride> {
    let obj = entry.as_object()?;
    Some(SurveyPopupOverride {
        probability: obj.get("probability").and_then(parse_probability),
        min_time_before_feedback_ms: obj.get("min_time_before_feedback_ms").and_then(parse_non_negative),
        min_user_turns_before_feedback: obj.get("min_user_turns_before_feedback").and_then(parse_non_negative_int),
        min_time_between_feedback_ms: obj.get("min_time_between_feedback_ms").and_then(parse_non_negative),
        min_user_turns_between_feedback: obj.get("min_user_turns_between_feedback").and_then(parse_non_negative_int),
        min_time_between_global_feedback_ms: obj.get("min_time_between_global_feedback_ms").and_then(parse_non_negative),
        long_context_survey_threshold: obj.get("long_context_survey_threshold").and_then(Value::as_f64),
        long_context_probability: obj.get("long_context_probability").and_then(parse_probability),
        long_context_trigger_mode: obj.get("long_context_trigger_mode").and_then(parse_trigger_mode),
    })
}

fn parse_model_overrides(raw: Option<&Value>) -> HashMap<String, SurveyPopupOverride> {
    let mut overrides = HashMap::new();
    let Some(obj) = raw.and_then(Value::as_object) else { return overrides };
    for (model, entry) in obj {
        if let Some(parsed) = parse_override(entry) {
            overrides.insert(model.clone(), parsed);
        }
    }
    overrides
}

/// Mirrors `surveyPopupConfigSchema` (zod transform): returns the subset of valid fields.
pub fn parse_survey_popup_partial(raw: &Value) -> Map<String, Value> {
    let mut partial = Map::new();
    let Some(record) = raw.as_object() else { return partial };
    if let Some(v) = record.get("probability").and_then(parse_probability) { partial.insert("probability".into(), v.into()); }
    if let Some(v) = record.get("on_for_models").and_then(Value::as_array) {
        if v.iter().all(Value::is_string) {
            partial.insert("on_for_models".into(), Value::Array(v.clone()));
        }
    }
    if let Some(v) = record.get("min_time_before_feedback_ms").and_then(parse_non_negative) { partial.insert("min_time_before_feedback_ms".into(), v.into()); }
    if let Some(v) = record.get("min_user_turns_before_feedback").and_then(parse_non_negative_int) { partial.insert("min_user_turns_before_feedback".into(), v.into()); }
    if let Some(v) = record.get("min_time_between_feedback_ms").and_then(parse_non_negative) { partial.insert("min_time_between_feedback_ms".into(), v.into()); }
    if let Some(v) = record.get("min_user_turns_between_feedback").and_then(parse_non_negative_int) { partial.insert("min_user_turns_between_feedback".into(), v.into()); }
    if let Some(v) = record.get("min_time_between_global_feedback_ms").and_then(parse_non_negative) { partial.insert("min_time_between_global_feedback_ms".into(), v.into()); }
    if let Some(v) = record.get("long_context_survey_threshold").and_then(Value::as_f64) { partial.insert("long_context_survey_threshold".into(), v.into()); }
    if let Some(v) = record.get("long_context_probability").and_then(parse_probability) { partial.insert("long_context_probability".into(), v.into()); }
    if let Some(v) = record.get("long_context_trigger_mode").and_then(parse_trigger_mode) { partial.insert("long_context_trigger_mode".into(), Value::String(v)); }
    if let Some(raw_overrides) = record.get("model_overrides") {
        let mut out = Map::new();
        if let Some(obj) = raw_overrides.as_object() {
            for (model, entry) in obj {
                if let Some(parsed) = parse_override(entry) {
                    let mut m = Map::new();
                    if let Some(v) = parsed.probability { m.insert("probability".into(), Value::from(v)); }
                    if let Some(v) = parsed.min_time_before_feedback_ms { m.insert("min_time_before_feedback_ms".into(), Value::from(v)); }
                    if let Some(v) = parsed.min_user_turns_before_feedback { m.insert("min_user_turns_before_feedback".into(), Value::from(v)); }
                    if let Some(v) = parsed.min_time_between_feedback_ms { m.insert("min_time_between_feedback_ms".into(), Value::from(v)); }
                    if let Some(v) = parsed.min_user_turns_between_feedback { m.insert("min_user_turns_between_feedback".into(), Value::from(v)); }
                    if let Some(v) = parsed.min_time_between_global_feedback_ms { m.insert("min_time_between_global_feedback_ms".into(), Value::from(v)); }
                    if let Some(v) = parsed.long_context_survey_threshold { m.insert("long_context_survey_threshold".into(), Value::from(v)); }
                    if let Some(v) = parsed.long_context_probability { m.insert("long_context_probability".into(), Value::from(v)); }
                    if let Some(v) = parsed.long_context_trigger_mode { m.insert("long_context_trigger_mode".into(), Value::String(v)); }
                    out.insert(model.clone(), Value::Object(m));
                }
            }
        }
        partial.insert("model_overrides".into(), Value::Object(out));
    }
    partial
}

pub fn with_defaults(partial: Option<&Map<String, Value>>) -> SurveyPopupPayload {
    let mut payload = default_survey_popup_payload();
    let Some(partial) = partial else { return payload };
    applies_fields(&mut payload, partial);
    if let Some(mo) = partial.get("model_overrides").and_then(Value::as_object) {
        payload.model_overrides = parse_model_overrides(Some(&Value::Object(mo.clone())));
    }
    payload
}

fn applies_fields(payload: &mut SurveyPopupPayload, fields: &Map<String, Value>) {
    let c = &mut payload.config;
    if let Some(v) = fields.get("probability").and_then(parse_probability) { c.probability = v; }
    if let Some(v) = fields.get("on_for_models").and_then(Value::as_array) {
        if v.iter().all(Value::is_string) {
            c.on_for_models = v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
        }
    }
    if let Some(v) = fields.get("min_time_before_feedback_ms").and_then(parse_non_negative) { c.min_time_before_feedback_ms = v; }
    if let Some(v) = fields.get("min_user_turns_before_feedback").and_then(parse_non_negative_int) { c.min_user_turns_before_feedback = v; }
    if let Some(v) = fields.get("min_time_between_feedback_ms").and_then(parse_non_negative) { c.min_time_between_feedback_ms = v; }
    if let Some(v) = fields.get("min_user_turns_between_feedback").and_then(parse_non_negative_int) { c.min_user_turns_between_feedback = v; }
    if let Some(v) = fields.get("min_time_between_global_feedback_ms").and_then(parse_non_negative) { c.min_time_between_global_feedback_ms = v; }
    if let Some(v) = fields.get("long_context_survey_threshold").and_then(Value::as_f64) { c.long_context_survey_threshold = v; }
    if let Some(v) = fields.get("long_context_probability").and_then(parse_probability) { c.long_context_probability = v; }
    if let Some(v) = fields.get("long_context_trigger_mode").and_then(parse_trigger_mode) { c.long_context_trigger_mode = v; }
}

pub fn resolve_survey_popup_config(payload: &SurveyPopupPayload, kfc_model_id: Option<&str>) -> SurveyPopupConfig {
    let base = payload.config.clone();
    let Some(id) = kfc_model_id else { return base };
    let Some(over) = payload.model_overrides.get(id) else { return base };
    let mut merged = base;
    if let Some(v) = over.probability { merged.probability = v; }
    if let Some(v) = over.min_time_before_feedback_ms { merged.min_time_before_feedback_ms = v; }
    if let Some(v) = over.min_user_turns_before_feedback { merged.min_user_turns_before_feedback = v; }
    if let Some(v) = over.min_time_between_feedback_ms { merged.min_time_between_feedback_ms = v; }
    if let Some(v) = over.min_user_turns_between_feedback { merged.min_user_turns_between_feedback = v; }
    if let Some(v) = over.min_time_between_global_feedback_ms { merged.min_time_between_global_feedback_ms = v; }
    if let Some(v) = over.long_context_survey_threshold { merged.long_context_survey_threshold = v; }
    if let Some(v) = over.long_context_probability { merged.long_context_probability = v; }
    if let Some(v) = &over.long_context_trigger_mode { merged.long_context_trigger_mode = v.clone(); }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn parses_and_merges() {
        let partial = parse_survey_popup_partial(&json!({"probability": 1.5, "long_context_trigger_mode": "cumulative"}));
        assert!(!partial.contains_key("probability"));
        assert_eq!(partial.get("long_context_trigger_mode").unwrap(), "cumulative");
        let payload = with_defaults(Some(&partial));
        assert_eq!(payload.config.long_context_trigger_mode, "cumulative");
        assert_eq!(payload.config.probability, 0.005);
    }

    #[core::prelude::v1::test]
    fn resolves_model_override() {
        let partial = parse_survey_popup_partial(&json!({"model_overrides": {"k2": {"probability": 0.5, "min_user_turns_before_feedback": 2}}}));
        let payload = with_defaults(Some(&partial));
        let cfg = resolve_survey_popup_config(&payload, Some("k2"));
        assert_eq!(cfg.probability, 0.5);
        assert_eq!(cfg.min_user_turns_before_feedback, 2);
        assert_eq!(resolve_survey_popup_config(&payload, None).probability, 0.005);
    }
}