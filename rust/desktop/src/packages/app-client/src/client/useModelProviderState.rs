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
    pub goalCompletionCriterion: Option<String>,
    pub goalControl: Option<String>,
    pub thinking: Option<String>,
}

impl PersistSessionProfilePatch {
    pub fn to_app_value(&self) -> serde_json::Value {
        let mut output = serde_json::Map::new();
        for (key, value) in [("model", &self.model), ("permissionMode", &self.permissionMode), ("towerBase", &self.towerBase),
            ("goalObjective", &self.goalObjective), ("goalCompletionCriterion", &self.goalCompletionCriterion), ("goalControl", &self.goalControl), ("thinking", &self.thinking)] {
            if let Some(value) = value { output.insert(key.into(), serde_json::Value::String(value.clone())); }
        }
        for (key, value) in [("planMode", self.planMode), ("specMode", self.specMode), ("swarmMode", self.swarmMode), ("towerMode", self.towerMode)] {
            if let Some(value) = value { output.insert(key.into(), serde_json::Value::Bool(value)); }
        }
        if let Some(value) = &self.helloWorldMode { output.insert("helloWorldMode".into(), value.clone()); }
        serde_json::Value::Object(output)
    }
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

/// Result of `loadCatalogProviders`.
#[derive(Clone, Debug, PartialEq)]
pub enum CatalogProvidersResult {
    Ok(Vec<serde_json::Value>),
    Unsupported,
    Error,
}

/// Result of `refreshOAuthProviderModels`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RefreshOAuthModelsResult {
    pub ok: bool,
    pub failed: Vec<(String, String)>,
    pub changed: Vec<String>,
}

/// Result of `pollOAuthLogin`.
#[derive(Clone, Debug, PartialEq)]
pub struct OAuthLoginPollResult {
    pub flow_id: String,
    pub status: String,
    pub resolved_at: Option<String>,
    pub error_message: Option<String>,
}

/// Stateful counterpart of `useModelProviderState(rawState, deps)` capturing
/// model/thinking/provider operations over injectable host callbacks.
#[derive(Clone, Debug, Default)]
pub struct ModelProviderState {
    pub models: Vec<ModelEntry>,
    pub active_session_id: Option<String>,
    pub draft_model: Option<String>,
    pub active_default_model: Option<String>,
    pub thinking: Option<String>,
    pub draft_thinking_explicit: bool,
    pub thinking_by_session: BTreeMap<String, String>,
    pub pending_thinking_by_session: BTreeMap<String, bool>,
    pub unavailable_model_by_session: BTreeMap<String, String>,
    pub config_thinking: Option<serde_json::Value>,
    pub recent_model_ids: Vec<String>,
    pub refresh_failures: RefreshFailureSignatures,
}

impl ModelProviderState {
    pub fn model_by_id(&self, model_id: Option<&str>) -> Option<&ModelEntry> {
        model_by_id(&self.models, model_id)
    }

    pub fn canonical_model_id(&self, model_id: Option<&str>) -> Option<String> {
        canonical_model_id(&self.models, model_id)
    }

    pub fn current_model_id(&self, session_model: Option<&str>) -> Option<String> {
        let unavailable = self
            .active_session_id
            .as_deref()
            .is_some_and(|sid| self.unavailable_model_by_session.contains_key(sid));
        current_model_id(
            &self.models,
            &ActiveSessionModel {
                has_active_session: self.active_session_id.is_some(),
                session_model: session_model.map(str::to_string),
                unavailable,
                draft_model: self.draft_model.clone(),
                active_default: self.active_default_model.clone(),
            },
        )
    }

    pub fn apply_thinking_level(&mut self, level: Option<String>) -> Option<String> {
        self.thinking = level.clone();
        match (level.as_ref(), self.active_session_id.as_deref()) {
            (Some(lvl), Some(sid)) => {
                self.thinking_by_session.insert(sid.to_string(), lvl.clone());
                self.pending_thinking_by_session.insert(sid.to_string(), true);
            }
            (_, None) => {
                self.draft_thinking_explicit = level.is_some();
            }
            _ => {}
        }
        level
    }

    pub fn resolve_active_thinking(&mut self, session_model: Option<&str>) {
        let sid = self.active_session_id.clone();
        let current_id = self.current_model_id(session_model);
        let model = self.model_by_id(current_id.as_deref()).cloned();
        if sid.is_none() {
            if self.draft_thinking_explicit {
                let Some(ref m) = model else { return; };
                let segments = thinking_segments(&m.supportEfforts, "toggle");
                if self.thinking.as_deref().is_some_and(|lvl| level_declared_by(&segments, lvl)) {
                    return;
                }
                self.draft_thinking_explicit = false;
            }
        } else if self.draft_thinking_explicit {
            self.draft_thinking_explicit = false;
        }
        let Some(m) = model else { return; };
        let session_level = sid.as_deref().and_then(|id| self.thinking_by_session.get(id)).map(String::as_str);
        self.thinking = Some(thinking_level_for_session(session_level, self.config_thinking.as_ref(), &m));
    }

    pub fn note_recent_model(&mut self, target_id: &str, previous_id: Option<&str>) {
        self.recent_model_ids.retain(|id| id != target_id);
        self.recent_model_ids.insert(0, target_id.to_string());
        if let Some(prev) = previous_id {
            if prev != target_id && !self.recent_model_ids.iter().any(|id| id == prev) {
                self.recent_model_ids.push(prev.to_string());
            }
        }
    }

    pub fn forget_refresh_failures(&mut self) {
        self.refresh_failures.forget();
    }

    pub fn notify_provider_refresh_failures(
        &mut self,
        failed: &[(String, String)],
        covered_provider_ids: &[String],
        host_id: Option<&str>,
    ) -> Vec<(String, String)> {
        self.refresh_failures.note(failed, covered_provider_ids, host_id)
    }

    pub fn model_label(&self, model_id: &str) -> String {
        model_label(&self.models, model_id)
    }

    pub fn set_model(
        &mut self,
        model_id: &str,
        session_model: Option<&str>,
        persist_session: &mut dyn FnMut(&str, &str, Option<&str>) -> bool,
        on_unavailable: &mut dyn FnMut(&str, Option<&str>),
    ) -> bool {
        let sid = self.active_session_id.clone();
        let Some(target) = self.model_by_id(Some(model_id)).cloned() else {
            on_unavailable(model_id, sid.as_deref());
            return false;
        };
        let previous_id = self.current_model_id(session_model);
        let prev_thinking = self.thinking.clone();
        let is_switch = previous_id.as_deref() != Some(target.id.as_str());
        let next_thinking = declared_thinking_for_switch(
            Some(&target),
            switch_thinking_for(&target, prev_thinking.as_deref(), is_switch).as_deref(),
        );
        if sid.is_none() {
            self.draft_model = Some(model_id.to_string());
            self.thinking = next_thinking;
            if is_switch {
                self.draft_thinking_explicit = true;
            }
            self.note_recent_model(&target.id, previous_id.as_deref());
            return true;
        }
        let sid = sid.unwrap();
        if next_thinking != prev_thinking {
            self.thinking = next_thinking.clone();
        }
        let delta_thinking = if next_thinking == prev_thinking {
            None
        } else {
            next_thinking.as_deref()
        };
        if let Some(lvl) = delta_thinking {
            self.thinking_by_session.insert(sid.clone(), lvl.to_string());
            self.pending_thinking_by_session.insert(sid.clone(), true);
        }
        let ok = persist_session(&sid, model_id, delta_thinking);
        if ok {
            self.unavailable_model_by_session.remove(&sid);
            self.note_recent_model(&target.id, previous_id.as_deref());
        }
        ok
    }

    pub fn set_session_model(
        &mut self,
        session_id: &str,
        session_model: &str,
        model_id: &str,
        explicit_thinking: Option<&str>,
        persist_session: &mut dyn FnMut(&str, &str, Option<&str>) -> bool,
        on_unavailable: &mut dyn FnMut(&str, Option<&str>),
    ) -> bool {
        let Some(target) = self.model_by_id(Some(model_id)).cloned() else {
            on_unavailable(model_id, Some(session_id));
            return false;
        };
        let fallback_model = if session_model.is_empty() {
            self.active_default_model.as_deref()
        } else {
            Some(session_model)
        };
        let previous_id = self.canonical_model_id(fallback_model);
        let prev_thinking = self.thinking_by_session.get(session_id).cloned();
        let is_switch = previous_id.as_deref() != Some(target.id.as_str());
        let next_thinking = declared_thinking_for_switch(
            Some(&target),
            explicit_thinking
                .map(str::to_string)
                .or_else(|| switch_thinking_for(&target, prev_thinking.as_deref(), is_switch))
                .as_deref(),
        );
        let delta_thinking = if next_thinking == prev_thinking {
            None
        } else {
            next_thinking.as_deref()
        };
        if let Some(lvl) = delta_thinking {
            self.thinking_by_session.insert(session_id.to_string(), lvl.to_string());
            self.pending_thinking_by_session.insert(session_id.to_string(), true);
        }
        let ok = persist_session(session_id, model_id, delta_thinking);
        if ok {
            self.unavailable_model_by_session.remove(session_id);
            self.note_recent_model(&target.id, previous_id.as_deref());
        }
        ok
    }

    pub fn normalize_draft_session_model(
        &mut self,
        session_id: &str,
        model_id: &str,
        persist_session: &mut dyn FnMut(&str, &str, Option<&str>, bool) -> bool,
    ) -> bool {
        let existing_thinking = self.thinking_by_session.get(session_id).cloned();
        let ok = persist_session(session_id, model_id, existing_thinking.as_deref(), true);
        if ok {
            self.unavailable_model_by_session.remove(session_id);
        }
        ok
    }

    pub fn write_session_model(
        &mut self,
        sid: &str,
        model_id: &str,
        next_thinking: Option<&str>,
        preserve_draft_thinking: bool,
        persist_session: &mut dyn FnMut(&str, &str, Option<&str>, bool) -> bool,
    ) -> bool {
        if let Some(lvl) = next_thinking {
            self.thinking_by_session.insert(sid.to_string(), lvl.to_string());
            self.pending_thinking_by_session.insert(sid.to_string(), true);
        }
        let ok = persist_session(sid, model_id, next_thinking, preserve_draft_thinking);
        if ok {
            self.unavailable_model_by_session.remove(sid);
        }
        ok
    }

    pub fn target_model_for_switch(
        &self,
        model_id: &str,
        session_id: Option<&str>,
        on_unavailable: &mut dyn FnMut(&str, Option<&str>),
    ) -> Option<ModelEntry> {
        match self.model_by_id(Some(model_id)) {
            Some(m) => Some(m.clone()),
            None => {
                on_unavailable(model_id, session_id);
                None
            }
        }
    }

    pub fn set_thinking(&mut self, level: &str, persist_thinking: &mut dyn FnMut(Option<&str>)) {
        let next = self.apply_thinking_level(Some(level.to_string()));
        persist_thinking(next.as_deref());
    }

    pub fn notify_retired_default(
        &self,
        operation: &str,
        retired_from_display_name: &str,
        retired_to: &str,
        push_failure: &mut dyn FnMut(&str, &str, &str, &str),
    ) {
        let to_name = self.model_label(retired_to);
        push_failure(operation, retired_to, retired_from_display_name, &to_name);
    }

    pub fn load_models(&mut self, api: &dyn ModelProviderApi, deps: &mut dyn ModelProviderHost, session_model: Option<&str>) -> bool {
        match api.list_models() {
            Ok(models) => {
                self.models = models;
                self.resolve_active_thinking(session_model);
                true
            }
            Err(err) => {
                deps.push_operation_failure("loadModels", &err);
                false
            }
        }
    }

    pub fn load_providers(&self, api: &dyn ModelProviderApi, deps: &mut dyn ModelProviderHost) {
        match api.list_providers() {
            Ok(providers) => deps.set_providers(providers),
            Err(err) => deps.push_operation_failure("loadProviders", &err),
        }
    }

    pub fn get_provider(&self, api: &dyn ModelProviderApi, id: &str) -> Result<serde_json::Value, String> {
        api.get_provider(id)
    }

    pub fn reload_after_provider_mutation(&mut self, api: &dyn ModelProviderApi, deps: &mut dyn ModelProviderHost, session_model: Option<&str>) {
        self.forget_refresh_failures();
        self.load_providers(api, deps);
        let _ = self.load_models(api, deps, session_model);
        let _ = deps.load_config();
        let _ = deps.check_auth();
    }

    pub fn add_provider(&mut self, api: &dyn ModelProviderApi, deps: &mut dyn ModelProviderHost, input: &serde_json::Value, session_model: Option<&str>) -> Option<String> {
        match api.add_provider(input) {
            Ok(()) => {
                self.reload_after_provider_mutation(api, deps, session_model);
                None
            }
            Err(err) => Some(err),
        }
    }

    pub fn update_provider(&mut self, api: &dyn ModelProviderApi, deps: &mut dyn ModelProviderHost, id: &str, input: &serde_json::Value, session_model: Option<&str>) -> Option<String> {
        match api.update_provider(id, input) {
            Ok(()) => {
                self.reload_after_provider_mutation(api, deps, session_model);
                None
            }
            Err(err) => Some(err),
        }
    }

    pub fn delete_provider(&mut self, api: &dyn ModelProviderApi, deps: &mut dyn ModelProviderHost, id: &str, session_model: Option<&str>) -> Option<serde_json::Value> {
        match api.delete_provider(id) {
            Ok(res) => {
                self.reload_after_provider_mutation(api, deps, session_model);
                Some(res)
            }
            Err(err) => {
                deps.push_operation_failure("deleteProvider", &err);
                None
            }
        }
    }

    pub fn refresh_provider(&mut self, api: &dyn ModelProviderApi, deps: &mut dyn ModelProviderHost, id: &str, session_model: Option<&str>) -> Option<ProviderRefreshOutcome> {
        match api.refresh_provider(id) {
            Ok(result) => {
                let fresh = self.notify_provider_refresh_failures(&result.failed, &[id.to_string()], None);
                for (provider, reason) in &fresh {
                    deps.push_operation_failure("refreshProvider", &format!("{provider}: {reason}"));
                }
                if let Some((ref from_name, ref to)) = result.retired_default {
                    let to_label = self.model_label(to);
                    deps.push_operation_failure("refreshProvider", &format!("{from_name} -> {to_label}"));
                }
                self.load_providers(api, deps);
                let _ = self.load_models(api, deps, session_model);
                let _ = deps.load_config();
                let _ = deps.check_auth();
                Some(result)
            }
            Err(err) => {
                deps.push_operation_failure("refreshProvider", &err);
                None
            }
        }
    }

    pub fn refresh_all_providers(&mut self, api: &dyn ModelProviderApi, deps: &mut dyn ModelProviderHost, host_id: Option<&str>, session_model: Option<&str>) -> Option<ProviderRefreshOutcome> {
        if let Some(hid) = host_id {
            if !deps.is_host_ready(hid) {
                return None;
            }
        }
        match api.refresh_all_providers(host_id) {
            Ok(result) => {
                let mut covered: Vec<String> = result.changed.clone();
                covered.extend(result.unchanged.iter().cloned());
                covered.extend(result.failed.iter().map(|(p, _)| p.clone()));
                let fresh = self.notify_provider_refresh_failures(&result.failed, &covered, host_id);
                for (provider, reason) in &fresh {
                    deps.push_operation_failure("refreshAllProviders", &format!("{provider}: {reason}"));
                }
                if let Some((ref from_name, ref to)) = result.retired_default {
                    let to_label = self.model_label(to);
                    deps.push_operation_failure("refreshAllProviders", &format!("{from_name} -> {to_label}"));
                }
                if let Some(hid) = host_id {
                    deps.reload_host_catalog_and_account(hid);
                } else {
                    self.load_providers(api, deps);
                    let _ = self.load_models(api, deps, session_model);
                    let _ = deps.load_config();
                    let _ = deps.check_auth();
                }
                Some(result)
            }
            Err(err) => {
                deps.push_operation_failure("refreshAllProviders", &err);
                None
            }
        }
    }

    pub fn refresh_oauth_provider_models(&mut self, api: &dyn ModelProviderApi, deps: &mut dyn ModelProviderHost, session_model: Option<&str>) -> RefreshOAuthModelsResult {
        match api.refresh_oauth_provider_models() {
            Ok(res) => {
                if !res.failed.is_empty() {
                    return RefreshOAuthModelsResult { ok: false, failed: res.failed, changed: res.changed };
                }
                let catalog_ok = self.load_models(api, deps, session_model);
                let config_ok = deps.load_config();
                let auth_ok = deps.check_auth();
                RefreshOAuthModelsResult {
                    ok: catalog_ok && config_ok && auth_ok,
                    failed: res.failed,
                    changed: res.changed,
                }
            }
            Err(_) => RefreshOAuthModelsResult::default(),
        }
    }

    pub fn load_catalog_providers(&self, api: &dyn ModelProviderApi) -> CatalogProvidersResult {
        match api.list_catalog_providers() {
            Ok(items) => CatalogProvidersResult::Ok(items),
            Err(ProviderCatalogError::Unsupported) => CatalogProvidersResult::Unsupported,
            Err(ProviderCatalogError::Message(_)) => CatalogProvidersResult::Error,
        }
    }

    pub fn import_catalog_provider(&mut self, api: &dyn ModelProviderApi, deps: &mut dyn ModelProviderHost, input: &serde_json::Value, session_model: Option<&str>) -> Option<String> {
        match api.import_catalog_provider(input) {
            Ok(()) => {
                self.reload_after_provider_mutation(api, deps, session_model);
                None
            }
            Err(err) => Some(err),
        }
    }

    pub fn fetch_provider_models(&self, api: &dyn ModelProviderApi, input: &serde_json::Value) -> Result<serde_json::Value, String> {
        api.fetch_provider_models(input)
    }

    pub fn import_custom_registry(&mut self, api: &dyn ModelProviderApi, deps: &mut dyn ModelProviderHost, input: &serde_json::Value, session_model: Option<&str>) -> Result<serde_json::Value, String> {
        let res = api.import_custom_registry(input)?;
        self.reload_after_provider_mutation(api, deps, session_model);
        Ok(res)
    }

    pub fn start_oauth_login(&self, api: &dyn ModelProviderApi, region: Option<&str>) -> Result<serde_json::Value, String> {
        api.start_oauth_login(region)
    }

    pub fn get_oauth_region(&self, api: &dyn ModelProviderApi) -> Result<Option<String>, String> {
        api.get_oauth_region()
    }

    pub fn poll_oauth_login(&self, api: &dyn ModelProviderApi) -> Option<OAuthLoginPollResult> {
        api.poll_oauth_login().ok()
    }

    pub fn cancel_oauth_login(&self, api: &dyn ModelProviderApi) {
        let _ = api.cancel_oauth_login();
    }

    pub fn get_usage(&self, api: &dyn ModelProviderApi) -> serde_json::Value {
        api.get_usage().unwrap_or_else(|message| serde_json::json!({ "kind": "error", "message": message }))
    }

    pub fn list_quota_reset_cards(&self, api: &dyn ModelProviderApi, query: Option<&serde_json::Value>) -> serde_json::Value {
        api.list_quota_reset_cards(query)
            .unwrap_or_else(|message| serde_json::json!({ "kind": "error", "message": message }))
    }

    pub fn get_quota_reset_card_eligibility(&self, api: &dyn ModelProviderApi, card_id: &str, options: Option<&serde_json::Value>) -> serde_json::Value {
        api.get_quota_reset_card_eligibility(card_id, options)
            .unwrap_or_else(|message| serde_json::json!({ "kind": "error", "message": message }))
    }

    pub fn use_quota_reset_card(&self, api: &dyn ModelProviderApi, card_id: &str, options: Option<&serde_json::Value>) -> serde_json::Value {
        api.use_quota_reset_card(card_id, options)
            .unwrap_or_else(|message| serde_json::json!({ "kind": "error", "message": message }))
    }

    pub fn activate_skill(
        &self,
        api: &dyn ModelProviderApi,
        deps: &mut dyn ModelProviderHost,
        skill_name: &str,
        args: Option<&str>,
        session_id: Option<&str>,
        skill_path: Option<&str>,
    ) -> bool {
        let sid = session_id.map(str::to_string).or_else(|| self.active_session_id.clone());
        let Some(sid) = sid else {
            return false;
        };
        let guarded = deps.is_session_idle(&sid) && !deps.is_prompt_in_flight(&sid);
        if guarded {
            deps.set_prompt_in_flight(&sid, true);
        }
        let ok = if deps.flush_plan_armed(&sid) && deps.when_session_profile_settled(&sid) {
            match api.activate_skill(&sid, skill_name, args, skill_path) {
                Ok(()) => true,
                Err(err) => {
                    deps.push_operation_failure("activateSkill", &err);
                    false
                }
            }
        } else {
            false
        };
        if guarded {
            deps.set_prompt_in_flight(&sid, false);
        }
        ok
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProviderRefreshOutcome {
    pub changed: Vec<String>,
    pub unchanged: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub retired_default: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderCatalogError {
    Unsupported,
    Message(String),
}

pub trait ModelProviderApi {
    fn list_models(&self) -> Result<Vec<ModelEntry>, String>;
    fn list_providers(&self) -> Result<Vec<serde_json::Value>, String>;
    fn get_provider(&self, id: &str) -> Result<serde_json::Value, String>;
    fn add_provider(&self, input: &serde_json::Value) -> Result<(), String>;
    fn update_provider(&self, id: &str, input: &serde_json::Value) -> Result<(), String>;
    fn delete_provider(&self, id: &str) -> Result<serde_json::Value, String>;
    fn refresh_provider(&self, id: &str) -> Result<ProviderRefreshOutcome, String>;
    fn refresh_all_providers(&self, host_id: Option<&str>) -> Result<ProviderRefreshOutcome, String>;
    fn refresh_oauth_provider_models(&self) -> Result<ProviderRefreshOutcome, String>;
    fn list_catalog_providers(&self) -> Result<Vec<serde_json::Value>, ProviderCatalogError>;
    fn import_catalog_provider(&self, input: &serde_json::Value) -> Result<(), String>;
    fn fetch_provider_models(&self, input: &serde_json::Value) -> Result<serde_json::Value, String>;
    fn import_custom_registry(&self, input: &serde_json::Value) -> Result<serde_json::Value, String>;
    fn start_oauth_login(&self, region: Option<&str>) -> Result<serde_json::Value, String>;
    fn get_oauth_region(&self) -> Result<Option<String>, String>;
    fn poll_oauth_login(&self) -> Result<OAuthLoginPollResult, String>;
    fn cancel_oauth_login(&self) -> Result<(), String>;
    fn get_usage(&self) -> Result<serde_json::Value, String>;
    fn list_quota_reset_cards(&self, query: Option<&serde_json::Value>) -> Result<serde_json::Value, String>;
    fn get_quota_reset_card_eligibility(&self, card_id: &str, options: Option<&serde_json::Value>) -> Result<serde_json::Value, String>;
    fn use_quota_reset_card(&self, card_id: &str, options: Option<&serde_json::Value>) -> Result<serde_json::Value, String>;
    fn activate_skill(&self, session_id: &str, skill_name: &str, args: Option<&str>, skill_path: Option<&str>) -> Result<(), String>;
}

#[derive(Default)]
pub struct DesktopModelProviderApi;

fn model_provider_api_call(method: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
    super::api::get_client_api()?.call(method, &params)
}

fn model_provider_list(method: &str, params: serde_json::Value) -> Result<Vec<serde_json::Value>, String> {
    model_provider_api_call(method, params)?.as_array().cloned().ok_or_else(|| format!("{method}: expected an array response"))
}

fn provider_refresh_outcome(value: serde_json::Value) -> ProviderRefreshOutcome {
    use serde_json::Value;
    let strings = |key: &str| value.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    ProviderRefreshOutcome {
        changed: value.get("changed").and_then(Value::as_array).into_iter().flatten().filter_map(|entry| entry.get("providerId").and_then(Value::as_str)).map(str::to_string).collect(),
        unchanged: strings("unchanged"),
        failed: value.get("failed").and_then(Value::as_array).into_iter().flatten().filter_map(|failure| Some((
            failure.get("provider").and_then(Value::as_str)?.to_string(), failure.get("reason").and_then(Value::as_str)?.to_string(),
        ))).collect(),
        retired_default: value.get("retiredDefault").and_then(|retired| Some((
            retired.get("fromDisplayName").or_else(|| retired.get("from")).and_then(Value::as_str)?.to_string(),
            retired.get("to").and_then(Value::as_str)?.to_string(),
        ))),
    }
}

impl ModelProviderApi for DesktopModelProviderApi {
    fn list_models(&self) -> Result<Vec<ModelEntry>, String> {
        use serde_json::Value;
        model_provider_list("listModels", serde_json::json!([]))?.into_iter().map(|model| {
            let required = |key: &str| model.get(key).and_then(Value::as_str).map(str::to_string).ok_or_else(|| format!("listModels: model is missing {key}"));
            Ok(ModelEntry { id: required("id")?, model: required("model")?, provider: required("provider")?,
                displayName: model.get("displayName").and_then(Value::as_str).map(str::to_string),
                supportEfforts: model.get("supportEfforts").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect(),
                defaultEffort: model.get("defaultEffort").and_then(Value::as_str).map(str::to_string) })
        }).collect()
    }
    fn list_providers(&self) -> Result<Vec<serde_json::Value>, String> { model_provider_list("listProviders", serde_json::json!([])) }
    fn get_provider(&self, id: &str) -> Result<serde_json::Value, String> { model_provider_api_call("getProvider", serde_json::json!([id])) }
    fn add_provider(&self, input: &serde_json::Value) -> Result<(), String> { model_provider_api_call("addProvider", serde_json::json!([input])).map(|_| ()) }
    fn update_provider(&self, id: &str, input: &serde_json::Value) -> Result<(), String> { model_provider_api_call("updateProvider", serde_json::json!([id, input])).map(|_| ()) }
    fn delete_provider(&self, id: &str) -> Result<serde_json::Value, String> { model_provider_api_call("deleteProvider", serde_json::json!([id])) }
    fn refresh_provider(&self, id: &str) -> Result<ProviderRefreshOutcome, String> { model_provider_api_call("refreshProvider", serde_json::json!([id])).map(provider_refresh_outcome) }
    fn refresh_all_providers(&self, host_id: Option<&str>) -> Result<ProviderRefreshOutcome, String> {
        super::api::get_device_api(host_id)?.call("refreshAllProviders", &serde_json::json!([])).map(provider_refresh_outcome)
    }
    fn refresh_oauth_provider_models(&self) -> Result<ProviderRefreshOutcome, String> { model_provider_api_call("refreshOAuthProviderModels", serde_json::json!([])).map(provider_refresh_outcome) }
    fn list_catalog_providers(&self) -> Result<Vec<serde_json::Value>, ProviderCatalogError> {
        model_provider_list("listCatalogProviders", serde_json::json!([])).map_err(|error| {
            if error.starts_with("HTTP 404") || error.starts_with("api code 40401:") { ProviderCatalogError::Unsupported } else { ProviderCatalogError::Message(error) }
        })
    }
    fn import_catalog_provider(&self, input: &serde_json::Value) -> Result<(), String> { model_provider_api_call("importCatalogProvider", serde_json::json!([input])).map(|_| ()) }
    fn fetch_provider_models(&self, input: &serde_json::Value) -> Result<serde_json::Value, String> { model_provider_api_call("fetchProviderModels", serde_json::json!([input])) }
    fn import_custom_registry(&self, input: &serde_json::Value) -> Result<serde_json::Value, String> { model_provider_api_call("importCustomRegistry", serde_json::json!([input])) }
    fn start_oauth_login(&self, region: Option<&str>) -> Result<serde_json::Value, String> { model_provider_api_call("startOAuthLogin", serde_json::json!([region])) }
    fn get_oauth_region(&self) -> Result<Option<String>, String> { model_provider_api_call("getOAuthRegion", serde_json::json!([])).map(|value| value.as_str().map(str::to_string)) }
    fn poll_oauth_login(&self) -> Result<OAuthLoginPollResult, String> {
        use serde_json::Value;
        let value = model_provider_api_call("pollOAuthLogin", serde_json::json!([]))?;
        Ok(OAuthLoginPollResult { flow_id: value.get("flowId").and_then(Value::as_str).unwrap_or("").to_string(),
            status: value.get("status").and_then(Value::as_str).unwrap_or("idle").to_string(),
            resolved_at: value.get("resolvedAt").and_then(Value::as_str).map(str::to_string),
            error_message: value.get("errorMessage").and_then(Value::as_str).map(str::to_string) })
    }
    fn cancel_oauth_login(&self) -> Result<(), String> { model_provider_api_call("cancelOAuthLogin", serde_json::json!([])).map(|_| ()) }
    fn get_usage(&self) -> Result<serde_json::Value, String> { model_provider_api_call("getUsage", serde_json::json!([])) }
    fn list_quota_reset_cards(&self, query: Option<&serde_json::Value>) -> Result<serde_json::Value, String> { model_provider_api_call("listQuotaResetCards", serde_json::json!([query])) }
    fn get_quota_reset_card_eligibility(&self, card_id: &str, options: Option<&serde_json::Value>) -> Result<serde_json::Value, String> { model_provider_api_call("getQuotaResetCardEligibility", serde_json::json!([card_id, options])) }
    fn use_quota_reset_card(&self, card_id: &str, options: Option<&serde_json::Value>) -> Result<serde_json::Value, String> { model_provider_api_call("useQuotaResetCard", serde_json::json!([card_id, options])) }
    fn activate_skill(&self, session_id: &str, skill_name: &str, args: Option<&str>, skill_path: Option<&str>) -> Result<(), String> {
        let mut options = serde_json::json!({});
        if let Some(path) = skill_path { options["skillPath"] = serde_json::json!(path); }
        model_provider_api_call("activateSkill", serde_json::json!([session_id, skill_name, args, null, options])).map(|_| ())
    }
}

pub trait ModelProviderHost {
    fn set_providers(&mut self, providers: Vec<serde_json::Value>);
    fn push_operation_failure(&mut self, operation: &str, message: &str);
    fn load_config(&mut self) -> bool;
    fn check_auth(&mut self) -> bool;
    fn is_host_ready(&self, host_id: &str) -> bool;
    fn reload_host_catalog_and_account(&mut self, host_id: &str);
    fn is_session_idle(&self, session_id: &str) -> bool;
    fn is_prompt_in_flight(&self, session_id: &str) -> bool;
    fn set_prompt_in_flight(&mut self, session_id: &str, value: bool);
    fn flush_plan_armed(&mut self, session_id: &str) -> bool;
    fn when_session_profile_settled(&mut self, session_id: &str) -> bool;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopModelProviderHost {
    pub providers: Vec<serde_json::Value>,
    pub failures: Vec<(String, String)>,
    pub in_flight: std::collections::BTreeSet<String>,
}

impl ModelProviderHost for DesktopModelProviderHost {
    fn set_providers(&mut self, providers: Vec<serde_json::Value>) {
        crate::packages::app_client::src::stores::models::models_store().set_providers(providers.clone());
        self.providers = providers;
    }
    fn push_operation_failure(&mut self, operation: &str, message: &str) {
        crate::packages::app_client::src::stores::warnings::push_shared_operation_failure(operation, message, None);
        self.failures.push((operation.to_string(), message.to_string()));
    }
    fn load_config(&mut self) -> bool {
        match crate::packages::app_client::src::stores::config::config_store().borrow_mut().load_from_client_api() {
            Ok(()) => true,
            Err(error) => { self.push_operation_failure("loadConfig", &error); false }
        }
    }
    fn check_auth(&mut self) -> bool {
        use crate::packages::app_client::src::stores::auth;
        let mut host = auth::DesktopAuthSideEffectHost::default();
        let outcome = auth::auth_store().lock().unwrap_or_else(|error| error.into_inner()).check_auth(&auth::DesktopAuthApi, &mut host);
        self.failures.extend(host.failures);
        outcome == auth::AuthCheckResult::Proceed
    }
    fn is_host_ready(&self, host_id: &str) -> bool {
        crate::packages::app_client::src::stores::hosts::hostsStore().host_for(Some(host_id))
            .and_then(|host| host.get("status").and_then(serde_json::Value::as_str).map(str::to_string)).as_deref() == Some("ready")
    }
    fn reload_host_catalog_and_account(&mut self, host_id: &str) {
        if let Err(error) = crate::packages::app_client::src::stores::models::models_store().load_host_catalog(host_id) {
            self.push_operation_failure("loadHostCatalog", &error);
        }
        crate::packages::app_client::src::stores::hosts::hostsStore().load_account(host_id);
    }
    fn is_session_idle(&self, session_id: &str) -> bool {
        !self.in_flight.contains(session_id) && !crate::packages::app_client::src::stores::sessions::sessions_store_snapshot().sessions.iter()
            .any(|session| session.id == session_id && (session.busy || session.mainTurnActive))
    }
    fn is_prompt_in_flight(&self, session_id: &str) -> bool { self.in_flight.contains(session_id) }
    fn set_prompt_in_flight(&mut self, session_id: &str, value: bool) {
        if value {
            self.in_flight.insert(session_id.to_string());
        } else {
            self.in_flight.remove(session_id);
        }
    }
    fn flush_plan_armed(&mut self, session_id: &str) -> bool {
        crate::packages::app_client::src::stores::mode::modeStore().commit_armed_plan_mode(session_id)
    }
    fn when_session_profile_settled(&mut self, session_id: &str) -> bool {
        crate::packages::app_client::src::composables::useSessionProfile::use_session_profile().when_session_profile_settled(session_id)
    }
}

/// Rust counterpart of `useModelProviderState(rawState, deps)`.
pub fn use_model_provider_state(state: ModelProviderState) -> ModelProviderState {
    state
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
