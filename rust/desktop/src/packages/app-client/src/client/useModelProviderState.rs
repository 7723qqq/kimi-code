//! Port of `packages/app-client/src/client/useModelProviderState.ts`.
//!
//! The TS composable binds Vue refs to the models store and the daemon API.
//! Rust keeps the pure resolution helpers: model lookup/canonical ids, the
//! current model, thinking levels per model/session/prompt, the declared
//! fallback, model labels and refresh-failure deduplication.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

use crate::packages::app_core::src::lib::model_thinking::{
    level_declared_by, thinking_default_level, thinking_level_for_model_switch, thinking_level_from_config,
    thinking_segments,
};

pub const TS_SOURCE: &str = "packages/app-client/src/client/useModelProviderState.ts";
pub const TS_LINES: usize = 718;

pub const TS_FUNCTIONS: &[&str] = &["useModelProviderState"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PersistSessionProfilePatch", "interface"),
    ("UseModelProviderStateDeps", "interface"),
    ("useModelProviderState", "function"),
    ("UseModelProviderState", "type"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PersistSessionProfilePatch {
    pub model: Option<String>,
    pub permissionMode: Option<String>,
    pub planMode: Option<bool>,
    pub specMode: Option<bool>,
    pub swarmMode: Option<bool>,
    pub helloWorldMode: Option<serde_json::Value>,
    pub towerMode: Option<bool>,
    pub towerBase: Option<String>,
    pub goalObjective: Option<String>,
    pub goalControl: Option<String>,
    pub thinking: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelEntry {
    pub id: String,
    pub model: String,
    pub provider: String,
    pub displayName: Option<String>,
    pub supportEfforts: Vec<String>,
    pub defaultEffort: Option<String>,
}

/// `modelById`: exact id first, then the bare model name; empty ids miss.
pub fn model_by_id<'a>(models: &'a [ModelEntry], model_id: Option<&str>) -> Option<&'a ModelEntry> {
    let model_id = model_id.filter(|id| !id.is_empty())?;
    models
        .iter()
        .find(|model| model.id == model_id)
        .or_else(|| models.iter().find(|model| model.model == model_id))
}

/// `canonicalModelId`: the resolved id, else the raw value.
pub fn canonical_model_id(models: &[ModelEntry], model_id: Option<&str>) -> Option<String> {
    match model_by_id(models, model_id) {
        Some(model) => Some(model.id.clone()),
        None => model_id.map(str::to_string),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActiveSessionModel {
    pub has_active_session: bool,
    pub session_model: Option<String>,
    pub unavailable: bool,
    pub draft_model: Option<String>,
    pub active_default: Option<String>,
}

/// `currentModelId`: the session's model (or null when unavailable), else the
/// draft or default; the result is canonicalized.
pub fn current_model_id(models: &[ModelEntry], state: &ActiveSessionModel) -> Option<String> {
    let raw = if !state.has_active_session {
        state.draft_model.clone().or_else(|| state.active_default.clone())
    } else if state.unavailable {
        None
    } else {
        state
            .session_model
            .clone()
            .filter(|model| !model.is_empty())
            .or_else(|| state.active_default.clone())
    };
    canonical_model_id(models, raw.as_deref())
}

/// `thinkingLevelForModelId`: the model default, or undefined without a model.
pub fn thinking_level_for_model_id(models: &[ModelEntry], model_id: Option<&str>) -> Option<String> {
    let model = model_by_id(models, model_id)?;
    Some(thinking_default_level(&model.supportEfforts, model.defaultEffort.as_deref(), "toggle"))
}

/// `thinkingLevelForSession`: the session level when declared, else the config
/// level, else the model default.
pub fn thinking_level_for_session(
    session_level: Option<&str>,
    config_thinking: Option<&serde_json::Value>,
    model: &ModelEntry,
) -> String {
    let segments = thinking_segments(&model.supportEfforts, "toggle");
    if let Some(session_level) = session_level {
        return if level_declared_by(&segments, session_level) {
            session_level.to_string()
        } else {
            thinking_default_level(&model.supportEfforts, model.defaultEffort.as_deref(), "toggle")
        };
    }
    thinking_level_from_config(config_thinking, &segments)
        .unwrap_or_else(|| thinking_default_level(&model.supportEfforts, model.defaultEffort.as_deref(), "toggle"))
}

/// `thinkingLevelForSessionId`: undefined when either the model id or the model
/// is unknown.
pub fn thinking_level_for_session_id(
    models: &[ModelEntry],
    session_id: Option<&str>,
    session_level: Option<&str>,
    config_thinking: Option<&serde_json::Value>,
    model_id: Option<&str>,
) -> Option<String> {
    let _ = session_id;
    let model = model_by_id(models, model_id)?;
    Some(thinking_level_for_session(session_level, config_thinking, model))
}

/// `resolveThinkingForPrompt`: an explicit session level is required before it
/// can return a per-model level; otherwise the global level applies.
pub fn resolve_thinking_for_prompt(
    models: &[ModelEntry],
    session_explicit: Option<&str>,
    session_level: Option<&str>,
    config_thinking: Option<&serde_json::Value>,
    model_id: Option<&str>,
    global_thinking: Option<&str>,
) -> Option<String> {
    if session_explicit.is_none() {
        return global_thinking.map(str::to_string);
    }
    thinking_level_for_session_id(models, None, session_level, config_thinking, model_id)
        .or_else(|| global_thinking.map(str::to_string))
}

/// `declaredThinkingForSwitch`: keep a declared level; otherwise fall back to
/// the default when declared, else `off`.
pub fn declared_thinking_for_switch(model: Option<&ModelEntry>, level: Option<&str>) -> Option<String> {
    let Some(model) = model else {
        return level.map(str::to_string);
    };
    let Some(level) = level else {
        return None;
    };
    let segments = thinking_segments(&model.supportEfforts, "toggle");
    if level_declared_by(&segments, level) {
        return Some(level.to_string());
    }
    let fallback = thinking_default_level(&model.supportEfforts, model.defaultEffort.as_deref(), "toggle");
    if level_declared_by(&segments, &fallback) {
        Some(fallback)
    } else {
        Some("off".to_string())
    }
}

/// `thinkingLevelForModelSwitch` through a model entry.
pub fn switch_thinking_for(model: &ModelEntry, current: Option<&str>, is_switch: bool) -> Option<String> {
    let segments = thinking_segments(&model.supportEfforts, "toggle");
    let default = thinking_default_level(&model.supportEfforts, model.defaultEffort.as_deref(), "toggle");
    thinking_level_for_model_switch(current, is_switch, true, &default, &segments)
}

/// `modelLabel`: matching by id, model name or `provider/model`, then the
/// display name, else the id, else the raw value.
pub fn model_label(models: &[ModelEntry], model_id: &str) -> String {
    let found = models.iter().find(|model| {
        model.id == model_id
            || model.model == model_id
            || format!("{}/{}", model.provider, model.model) == model_id
    });
    match found {
        Some(model) => model.displayName.clone().unwrap_or_else(|| model.id.clone()),
        None => model_id.to_string(),
    }
}

/// Signature map for refresh failures, keyed by `host:provider`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RefreshFailureSignatures {
    entries: BTreeMap<String, String>,
}

fn failure_key(host_id: Option<&str>, provider: &str) -> String {
    format!("{}:{provider}", host_id.unwrap_or(""))
}

impl RefreshFailureSignatures {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn forget(&mut self) {
        self.entries.clear();
    }

    /// `notifyProviderRefreshFailures` bookkeeping: clear signatures for
    /// providers that no longer failed and return the newly-seen failures.
    pub fn note(
        &mut self,
        failed: &[(String, String)],
        covered_provider_ids: &[String],
        host_id: Option<&str>,
    ) -> Vec<(String, String)> {
        let failed_by_provider: BTreeMap<&str, &str> = failed.iter().map(|(provider, reason)| (provider.as_str(), reason.as_str())).collect();
        for id in covered_provider_ids {
            if !failed_by_provider.contains_key(id.as_str()) {
                self.entries.remove(&failure_key(host_id, id));
            }
        }
        let mut fresh = Vec::new();
        for (provider, reason) in &failed_by_provider {
            let key = failure_key(host_id, provider);
            if self.entries.get(&key).map(String::as_str) == Some(*reason) {
                continue;
            }
            self.entries.insert(key, (*reason).to_string());
            fresh.push(((*provider).to_string(), (*reason).to_string()));
        }
        fresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn model(id: &str, name: &str, efforts: &[&str], default: Option<&str>) -> ModelEntry {
        ModelEntry {
            id: id.to_string(),
            model: name.to_string(),
            provider: "p".to_string(),
            displayName: None,
            supportEfforts: efforts.iter().map(|effort| effort.to_string()).collect(),
            defaultEffort: default.map(str::to_string),
        }
    }

    #[core::prelude::v1::test]
    fn resolves_models_and_labels() {
        let models = vec![model("m1", "k1", &[], None), ModelEntry { displayName: Some("Nice".into()), ..model("m2", "k2", &[], None) }];
        assert_eq!(model_by_id(&models, Some("m1")).unwrap().model, "k1");
        assert_eq!(model_by_id(&models, Some("k2")).unwrap().id, "m2");
        assert_eq!(model_by_id(&models, Some("")).map(|model| model.id.clone()), None);
        assert_eq!(model_by_id(&models, None).map(|model| model.id.clone()), None);
        assert_eq!(canonical_model_id(&models, Some("k2")), Some("m2".to_string()));
        assert_eq!(canonical_model_id(&models, Some("unknown")), Some("unknown".to_string()));
        assert_eq!(model_label(&models, "m2"), "Nice");
        assert_eq!(model_label(&models, "m1"), "m1");
        assert_eq!(model_label(&models, "p/k1"), "m1");
        assert_eq!(model_label(&models, "none"), "none");
    }

    #[core::prelude::v1::test]
    fn resolves_current_model(){
        let models = vec![model("m1", "k1", &[], None), model("m2", "k2", &[], None)];
        let draft = ActiveSessionModel { draft_model: Some("k2".into()), active_default: Some("m1".into()), ..Default::default() };
        assert_eq!(current_model_id(&models, &draft), Some("m2".to_string()));
        let session = ActiveSessionModel { has_active_session: true, session_model: Some("m1".into()), active_default: Some("m2".into()), ..Default::default() };
        assert_eq!(current_model_id(&models, &session), Some("m1".to_string()));
        let unavailable = ActiveSessionModel { unavailable: true, ..session.clone() };
        assert_eq!(current_model_id(&models, &unavailable), None);
        let no_session_model = ActiveSessionModel { session_model: Some(String::new()), ..session };
        assert_eq!(current_model_id(&models, &no_session_model), Some("m2".to_string()));
        assert_eq!(current_model_id(&models, &ActiveSessionModel::default()), None);
    }

    #[core::prelude::v1::test]
    fn resolves_thinking_levels() {
        let models = vec![model("m1", "k1", &["low", "mid", "high"], Some("high")), model("m2", "k2", &["low", "mid", "high"], None)];
        assert_eq!(thinking_level_for_model_id(&models, Some("m1")), Some("high".to_string()));
        assert_eq!(thinking_level_for_model_id(&models, Some("m2")), Some("mid".to_string()));
        assert_eq!(thinking_level_for_model_id(&models, None), None);

        let m1 = &models[0];
        assert_eq!(thinking_level_for_session(Some("low"), None, m1), "low");
        assert_eq!(thinking_level_for_session(Some("bogus"), None, m1), "high");
        assert_eq!(thinking_level_for_session(None, Some(&json!({ "enabled": false })), m1), "off");
        assert_eq!(thinking_level_for_session(None, Some(&json!({ "enabled": true, "effort": "mid" })), m1), "mid");
        assert_eq!(thinking_level_for_session(None, None, m1), "high");

        assert_eq!(thinking_level_for_session_id(&models, None, None, None, Some("m1")), Some("high".to_string()));
        assert_eq!(thinking_level_for_session_id(&models, None, None, None, None), None);

        assert_eq!(resolve_thinking_for_prompt(&models, None, None, None, Some("m1"), Some("global")), Some("global".to_string()));
        assert_eq!(resolve_thinking_for_prompt(&models, None, None, None, Some("m1"), None), None);
        assert_eq!(resolve_thinking_for_prompt(&models, Some("low"), Some("low"), None, Some("m1"), Some("global")), Some("low".to_string()));

        assert_eq!(declared_thinking_for_switch(Some(m1), Some("high")), Some("high".to_string()));
        assert_eq!(declared_thinking_for_switch(Some(m1), Some("weird")), Some("high".to_string()));
        assert_eq!(declared_thinking_for_switch(None, Some("x")), Some("x".to_string()));
        assert_eq!(declared_thinking_for_switch(Some(m1), None), None);
        assert_eq!(switch_thinking_for(m1, Some("low"), false), Some("low".to_string()));
        assert_eq!(switch_thinking_for(m1, Some("low"), true), Some("high".to_string()));
    }

    #[core::prelude::v1::test]
    fn dedupes_refresh_failures() {
        let mut signatures = RefreshFailureSignatures::new();
        let failed = vec![("p1".to_string(), "down".to_string())];
        assert_eq!(signatures.note(&failed, &["p1".to_string()], None), vec![("p1".to_string(), "down".to_string())]);
        // The same failure is not reported twice.
        assert!(signatures.note(&failed, &[], None).is_empty());
        // A recovered provider clears its signature.
        assert!(signatures.note(&[], &["p1".to_string()], None).is_empty());
        assert_eq!(signatures.note(&failed, &[], None).len(), 1);
        // Hosts key separately.
        assert_eq!(signatures.note(&failed, &[], Some("h1")).len(), 1);
        signatures.forget();
        assert_eq!(signatures.note(&failed, &[], None).len(), 1);
    }
}
