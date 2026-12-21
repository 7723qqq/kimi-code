//! Port of `packages/product/src/session-rating/node/event-properties.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

use crate::packages::product::src::session_rating::common::survey_popup_config::SurveyPopupConfig;
use crate::packages::product::src::session_rating::common::types::{SurveyEventType, SurveyKind, SurveyResponse};

pub const TS_SOURCE: &str = "packages/product/src/session-rating/node/event-properties.ts";
pub const TS_LINES: usize = 139;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurveyEventName { FeedbackSurvey, LongContextSurvey }
impl SurveyEventName {
    pub fn as_str(&self) -> &'static str {
        match self { Self::FeedbackSurvey => "feedback_survey", Self::LongContextSurvey => "long_context_survey" }
    }
}

pub fn survey_event_name_for(kind: SurveyKind) -> SurveyEventName {
    match kind {
        SurveyKind::Session => SurveyEventName::FeedbackSurvey,
        SurveyKind::LongContext => SurveyEventName::LongContextSurvey,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurveyEventProperties {
    pub event_type: String,
    pub appearance_id: String,
    pub appearance_index: f64,
    pub response: Option<String>,
    pub current_model: String,
    pub kfc_model_id: Option<String>,
    pub kfc_trace_id: Option<String>,
    pub user_turn_count: Option<f64>,
    pub cumulative_tokens: Option<f64>,
    pub virtual_context_tokens: f64,
    pub tool_call_count: f64,
    pub compaction_count: f64,
    pub permission_mode: String,
    pub thinking_effort: String,
    pub subagent_count: f64,
    pub subagent_models: Option<String>,
    pub swarm_run_count: f64,
    pub swarm_models: Option<String>,
    pub config_probability: f64,
    pub config_on_for_models: String,
    pub config_min_time_before_feedback_ms: f64,
    pub config_min_user_turns_before_feedback: i64,
    pub config_min_time_between_feedback_ms: f64,
    pub config_min_user_turns_between_feedback: i64,
    pub config_min_time_between_global_feedback_ms: f64,
    pub config_long_context_survey_threshold: f64,
    pub config_long_context_probability: f64,
    pub config_long_context_trigger_mode: String,
}

impl SurveyEventProperties {
    pub fn to_json_map(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("event_type".into(), Value::String(self.event_type.clone()));
        map.insert("appearance_id".into(), Value::String(self.appearance_id.clone()));
        map.insert("appearance_index".into(), Value::from(self.appearance_index));
        if let Some(value) = &self.response { map.insert("response".into(), Value::String(value.clone())); }
        map.insert("current_model".into(), Value::String(self.current_model.clone()));
        if let Some(value) = &self.kfc_model_id { map.insert("kfc_model_id".into(), Value::String(value.clone())); }
        if let Some(value) = &self.kfc_trace_id { map.insert("kfc_trace_id".into(), Value::String(value.clone())); }
        if let Some(value) = self.user_turn_count { map.insert("user_turn_count".into(), Value::from(value)); }
        if let Some(value) = self.cumulative_tokens { map.insert("cumulative_tokens".into(), Value::from(value)); }
        map.insert("virtual_context_tokens".into(), Value::from(self.virtual_context_tokens));
        map.insert("tool_call_count".into(), Value::from(self.tool_call_count));
        map.insert("compaction_count".into(), Value::from(self.compaction_count));
        map.insert("permission_mode".into(), Value::String(self.permission_mode.clone()));
        map.insert("thinking_effort".into(), Value::String(self.thinking_effort.clone()));
        map.insert("subagent_count".into(), Value::from(self.subagent_count));
        if let Some(value) = &self.subagent_models { map.insert("subagent_models".into(), Value::String(value.clone())); }
        map.insert("swarm_run_count".into(), Value::from(self.swarm_run_count));
        if let Some(value) = &self.swarm_models { map.insert("swarm_models".into(), Value::String(value.clone())); }
        map.insert("config_probability".into(), Value::from(self.config_probability));
        map.insert("config_on_for_models".into(), Value::String(self.config_on_for_models.clone()));
        map.insert("config_min_time_before_feedback_ms".into(), Value::from(self.config_min_time_before_feedback_ms));
        map.insert("config_min_user_turns_before_feedback".into(), Value::from(self.config_min_user_turns_before_feedback));
        map.insert("config_min_time_between_feedback_ms".into(), Value::from(self.config_min_time_between_feedback_ms));
        map.insert("config_min_user_turns_between_feedback".into(), Value::from(self.config_min_user_turns_between_feedback));
        map.insert("config_min_time_between_global_feedback_ms".into(), Value::from(self.config_min_time_between_global_feedback_ms));
        map.insert("config_long_context_survey_threshold".into(), Value::from(self.config_long_context_survey_threshold));
        map.insert("config_long_context_probability".into(), Value::from(self.config_long_context_probability));
        map.insert("config_long_context_trigger_mode".into(), Value::String(self.config_long_context_trigger_mode.clone()));
        map
    }
}

#[derive(Clone, Debug)]
pub struct SurveyEventCoreFields {
    pub event_type: SurveyEventType,
    pub appearance_id: String,
    pub appearance_index: f64,
    pub response: Option<SurveyResponse>,
}

#[derive(Clone, Debug)]
pub struct SurveyEventEnvironmentFields {
    pub current_model: String,
    pub kfc_model_id: Option<String>,
    pub kfc_trace_id: Option<String>,
    pub user_turn_count: Option<f64>,
    pub cumulative_tokens: Option<f64>,
    pub virtual_context_tokens: f64,
    pub tool_call_count: f64,
    pub compaction_count: f64,
    pub permission_mode: String,
    pub thinking_effort: String,
    pub subagent_count: f64,
    pub subagent_models: Option<String>,
    pub swarm_run_count: f64,
    pub swarm_models: Option<String>,
}

pub const SURVEY_EVENT_PROPERTY_DESCRIPTIONS: &[(&str, &str)] = &[
    ("event_type", "Lifecycle stage of one prompt appearance: appeared, responded, or abandoned"),
    ("appearance_id", "Id shared by the lifecycle events of one prompt appearance"),
    ("appearance_index", "Ordinal of the appearance within the current session mount, starting at 1"),
    ("response", "Answer carried by responded events: bad, fine, good, or dismissed"),
    ("current_model", "Session model alias when the prompt appeared"),
    ("kfc_model_id", "Managed Kimi Code model id, present when the session model uses the managed endpoint"),
    ("kfc_trace_id", "Trace id of the turn that triggered the prompt, present only with kfc_model_id"),
    ("user_turn_count", "User turns in the session when the prompt appeared, absent when the history count is unknown"),
    ("cumulative_tokens", "Cumulative session token usage when the prompt appeared, absent when cache usage is unreported"),
    ("virtual_context_tokens", "Tokens in the context window when the prompt appeared"),
    ("tool_call_count", "Main-agent tool calls observed since the session mount began"),
    ("compaction_count", "Compactions observed since the session mount began"),
    ("permission_mode", "Permission mode when the prompt appeared"),
    ("thinking_effort", "Thinking effort when the prompt appeared"),
    ("subagent_count", "Subagents in the session, excluding swarm members and session-init agents"),
    ("subagent_models", "Sorted comma-separated models used by subagents"),
    ("swarm_run_count", "AgentSwarm runs observed since the session mount began"),
    ("swarm_models", "Sorted comma-separated models used by swarm members"),
    ("config_probability", "Effective survey_popup probability when the prompt appeared"),
    ("config_on_for_models", "Effective survey_popup on_for_models, comma-separated"),
    ("config_min_time_before_feedback_ms", "Effective survey_popup min_time_before_feedback_ms"),
    ("config_min_user_turns_before_feedback", "Effective survey_popup min_user_turns_before_feedback"),
    ("config_min_time_between_feedback_ms", "Effective survey_popup min_time_between_feedback_ms"),
    ("config_min_user_turns_between_feedback", "Effective survey_popup min_user_turns_between_feedback"),
    ("config_min_time_between_global_feedback_ms", "Effective survey_popup min_time_between_global_feedback_ms"),
    ("config_long_context_survey_threshold", "Effective survey_popup long_context_survey_threshold"),
    ("config_long_context_probability", "Effective survey_popup long_context_probability"),
    ("config_long_context_trigger_mode", "Effective survey_popup long_context_trigger_mode"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelemetryEventDefinition {
    pub owner: &'static str,
    pub comment: &'static str,
    pub properties: &'static [(&'static str, &'static str)],
}

pub fn define_telemetry_event(owner: &'static str, comment: &'static str, properties: &'static [(&'static str, &'static str)]) -> TelemetryEventDefinition {
    TelemetryEventDefinition { owner, comment, properties }
}

pub fn survey_event_definition(name: SurveyEventName) -> TelemetryEventDefinition {
    let comment = match name {
        SurveyEventName::FeedbackSurvey => "A session rating prompt appears, is answered, or is abandoned.",
        SurveyEventName::LongContextSurvey => "A long-context session rating prompt appears, is answered, or is abandoned.",
    };
    define_telemetry_event("kimi-code", comment, SURVEY_EVENT_PROPERTY_DESCRIPTIONS)
}

pub fn survey_event_definitions() -> Vec<(SurveyEventName, TelemetryEventDefinition)> {
    vec![
        (SurveyEventName::FeedbackSurvey, survey_event_definition(SurveyEventName::FeedbackSurvey)),
        (SurveyEventName::LongContextSurvey, survey_event_definition(SurveyEventName::LongContextSurvey)),
    ]
}

fn survey_event_type_str(value: SurveyEventType) -> &'static str {
    match value { SurveyEventType::Appeared => "appeared", SurveyEventType::Responded => "responded", SurveyEventType::Abandoned => "abandoned" }
}

fn survey_response_str(value: SurveyResponse) -> &'static str {
    match value { SurveyResponse::Rating(r) => r.as_str(), SurveyResponse::Dismissed => "dismissed" }
}

pub fn build_survey_event_properties(
    core: &SurveyEventCoreFields,
    environment: &SurveyEventEnvironmentFields,
    config: &SurveyPopupConfig,
) -> SurveyEventProperties {
    SurveyEventProperties {
        event_type: survey_event_type_str(core.event_type).to_string(),
        appearance_id: core.appearance_id.clone(),
        appearance_index: core.appearance_index,
        response: core.response.map(|r| survey_response_str(r).to_string()),
        current_model: environment.current_model.clone(),
        kfc_model_id: environment.kfc_model_id.clone(),
        kfc_trace_id: environment.kfc_trace_id.clone(),
        user_turn_count: environment.user_turn_count,
        cumulative_tokens: environment.cumulative_tokens,
        virtual_context_tokens: environment.virtual_context_tokens,
        tool_call_count: environment.tool_call_count,
        compaction_count: environment.compaction_count,
        permission_mode: environment.permission_mode.clone(),
        thinking_effort: environment.thinking_effort.clone(),
        subagent_count: environment.subagent_count,
        subagent_models: environment.subagent_models.clone(),
        swarm_run_count: environment.swarm_run_count,
        swarm_models: environment.swarm_models.clone(),
        config_probability: config.probability,
        config_on_for_models: config.on_for_models.join(","),
        config_min_time_before_feedback_ms: config.min_time_before_feedback_ms,
        config_min_user_turns_before_feedback: config.min_user_turns_before_feedback,
        config_min_time_between_feedback_ms: config.min_time_between_feedback_ms,
        config_min_user_turns_between_feedback: config.min_user_turns_between_feedback,
        config_min_time_between_global_feedback_ms: config.min_time_between_global_feedback_ms,
        config_long_context_survey_threshold: config.long_context_survey_threshold,
        config_long_context_probability: config.long_context_probability,
        config_long_context_trigger_mode: config.long_context_trigger_mode.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::product::src::session_rating::common::survey_popup_config::default_survey_popup_config;

    #[core::prelude::v1::test]
    fn maps_names_descriptions_and_optional_fields() {
        assert_eq!(survey_event_definitions().len(), 2);
        assert_eq!(survey_event_definition(SurveyEventName::LongContextSurvey).comment, "A long-context session rating prompt appears, is answered, or is abandoned.");
        assert_eq!(SURVEY_EVENT_PROPERTY_DESCRIPTIONS.len(), 28);
        let core = SurveyEventCoreFields { event_type: SurveyEventType::Responded, appearance_id: "a1".into(), appearance_index: 2.0, response: Some(SurveyResponse::Rating(crate::packages::product::src::session_rating::common::types::RatingResponse::Good)) };
        let env = SurveyEventEnvironmentFields { current_model: "k2".into(), kfc_model_id: None, kfc_trace_id: None, user_turn_count: None, cumulative_tokens: Some(42.0), virtual_context_tokens: 100.0, tool_call_count: 3.0, compaction_count: 0.0, permission_mode: "auto".into(), thinking_effort: "high".into(), subagent_count: 1.0, subagent_models: Some("m1,m2".into()), swarm_run_count: 0.0, swarm_models: None };
        let mut config = default_survey_popup_config();
        config.on_for_models = vec!["*".into(), "k2".into()];
        let props = build_survey_event_properties(&core, &env, &config);
        assert_eq!(props.event_type, "responded");
        assert_eq!(props.response.as_deref(), Some("good"));
        assert_eq!(props.config_on_for_models, "*,k2");
        assert_eq!(props.config_long_context_trigger_mode, "virtual_context");
        let map = props.to_json_map();
        assert!(map.contains_key("cumulative_tokens"));
        assert!(!map.contains_key("kfc_model_id"));
        assert!(!map.contains_key("swarm_models"));
        assert_eq!(map["appearance_index"], Value::from(2.0));
        assert_eq!(survey_event_name_for(SurveyKind::LongContext), SurveyEventName::LongContextSurvey);
    }
}