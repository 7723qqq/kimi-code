//! Port of `packages/app-client/src/composables/useModelSwitching.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useModelSwitching.ts";
pub const TS_LINES: usize = 344;

pub const TS_FUNCTIONS: &[&str] = &["useModelSwitching"];

pub const MODEL_SWITCH_COMPACT_TIMEOUT_MS: u64 = 10 * 60 * 1000;
pub const MANAGED_KIMI_CODE_PROVIDER_ID: &str = "managed:kimi-code";

pub fn begin_model_select(sequence: &mut u64, generations: &mut std::collections::HashMap<Option<String>, u64>, session_id: Option<&str>) -> u64 {
    *sequence += 1;
    generations.insert(session_id.map(str::to_string), *sequence);
    *sequence
}

pub fn is_superseded(
    generations: &std::collections::HashMap<Option<String>, u64>,
    trigger_sid: Option<&str>,
    generation: u64,
    active_session_id: Option<&str>,
) -> bool {
    generations.get(&trigger_sid.map(str::to_string)).copied() != Some(generation)
        || active_session_id != trigger_sid
}

pub fn selection_thinking_for_save(model: Option<&(String, String)>, level: Option<&str>) -> Option<Value> {
    let model = model?;
    let level = level?;
    let is_managed = model.1 == MANAGED_KIMI_CODE_PROVIDER_ID;
    let persisted = crate::packages::app_core::src::lib::model_thinking::thinking_level_to_persist(
        is_managed,
        &[],
        None,
        level,
    );
    Some(crate::packages::app_core::src::lib::model_thinking::thinking_level_to_config(&persisted))
}

pub fn selection_thinking_for_save_with_efforts(
    is_managed_provider: bool,
    efforts: &[String],
    default_effort: Option<&str>,
    level: Option<&str>,
) -> Option<Value> {
    let level = level?;
    let persisted = crate::packages::app_core::src::lib::model_thinking::thinking_level_to_persist(
        is_managed_provider,
        efforts,
        default_effort,
        level,
    );
    Some(crate::packages::app_core::src::lib::model_thinking::thinking_level_to_config(&persisted))
}

pub fn save_selection_is_unchanged(
    current: Option<&Value>,
    model_id: &str,
    thinking: Option<&Value>,
) -> bool {
    let Some(current) = current else { return false };
    let model_matches = current.get("defaultModel").and_then(Value::as_str) == Some(model_id);
    if !model_matches {
        return false;
    }
    match thinking {
        None => true,
        Some(thinking) => {
            let current_thinking = current.get("thinking");
            let enabled = current_thinking.and_then(|t| t.get("enabled")).and_then(Value::as_bool);
            let effort = current_thinking.and_then(|t| t.get("effort")).and_then(Value::as_str);
            enabled == thinking.get("enabled").and_then(Value::as_bool)
                && effort == thinking.get("effort").and_then(Value::as_str)
        }
    }
}

pub fn session_type(has_history: bool) -> &'static str {
    if has_history {
        "old"
    } else {
        "new"
    }
}

pub fn has_conversation_history(last_prompt_present: bool, message_count: f64, turn_count: f64) -> bool {
    last_prompt_present || message_count > 0.0 || turn_count > 0.0
}

pub fn effort_model_id_for_session(
    session_model: Option<&str>,
    draft_model: Option<&str>,
    active_default_model: Option<&str>,
    models: &[(String, String)],
) -> Option<String> {
    let raw = match session_model {
        Some(model) if !model.is_empty() => model,
        _ => match draft_model.filter(|model| !model.is_empty()) {
            Some(model) => model,
            None => active_default_model?,
        },
    };
    if raw.is_empty() {
        return None;
    }
    models
        .iter()
        .find(|(id, _)| id == raw)
        .map(|(id, _)| id.clone())
        .or_else(|| models.iter().find(|(_, model)| model == raw).map(|(id, _)| id.clone()))
        .or_else(|| Some(raw.to_string()))
}

pub fn effort_choice_is_noop(provider: Option<&str>, from_effort: &str, level: &str) -> bool {
    provider != Some(MANAGED_KIMI_CODE_PROVIDER_ID) || from_effort == level
}

pub fn effort_select_is_stale(
    generation: u64,
    latest_generation: u64,
    trigger_sid: Option<&str>,
    active_sid: Option<&str>,
    trigger_model_id: Option<&str>,
    current_model_id: Option<&str>,
    from_thinking: Option<&str>,
    current_thinking: Option<&str>,
) -> bool {
    generation != latest_generation
        || trigger_sid != active_sid
        || trigger_model_id != current_model_id
        || from_thinking != current_thinking
}

pub fn compact_action_requires_busy_rejection(
    has_compaction_wait: bool,
    compact_flush_held: bool,
    has_unsettled_compaction: bool,
    main_turn_running: bool,
    in_flight: bool,
    unechoed_count: usize,
    queue_len: usize,
    pending_compaction: bool,
    queued_count: usize,
) -> bool {
    if has_compaction_wait || compact_flush_held || has_unsettled_compaction {
        return false;
    }
    main_turn_running || in_flight || unechoed_count > 0 || queue_len > 0 || pending_compaction || queued_count > 0
}

/// Stateful controller mirroring `createModelSwitching()` in
/// `packages/app-client/src/composables/useModelSwitching.ts`.
#[derive(Clone, Debug, Default)]
pub struct ModelSwitchingState {
    pub model_select_sequence: u64,
    pub model_select_generations: std::collections::HashMap<Option<String>, u64>,
    pub effort_select_generation: u64,
}

impl ModelSwitchingState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin(&mut self, session_id: Option<&str>) -> u64 {
        begin_model_select(&mut self.model_select_sequence, &mut self.model_select_generations, session_id)
    }

    /// `saveModelSelection(modelId)`.
    pub fn save_model_selection(
        &self,
        has_chat_host: bool,
        current_config: Option<&Value>,
        model: Option<&(String, String)>,
        model_id: &str,
        thinking_level: Option<&str>,
        update_config: &mut dyn FnMut(&Value) -> bool,
    ) -> bool {
        if has_chat_host {
            return false;
        }
        let thinking = selection_thinking_for_save(model, thinking_level);
        if save_selection_is_unchanged(current_config, model_id, thinking.as_ref()) {
            return false;
        }
        let patch = match thinking {
            Some(t) => serde_json::json!({ "defaultModel": model_id, "thinking": t }),
            None => serde_json::json!({ "defaultModel": model_id }),
        };
        update_config(&patch)
    }

    /// `applySelectModel(modelId)`.
    pub fn apply_select_model(
        &self,
        has_chat_host: bool,
        default_model: Option<&str>,
        model_id: &str,
        set_model: &mut dyn FnMut(&str) -> bool,
        update_default_model: &mut dyn FnMut(&str),
    ) -> bool {
        let switched = set_model(model_id);
        if switched && !has_chat_host && default_model != Some(model_id) {
            update_default_model(model_id);
        }
        switched
    }

    /// `matchedModelSwitchRuleForActiveSession(modelId)`.
    pub fn matched_model_switch_rule_for_active_session<'a>(
        &self,
        from_model: Option<&str>,
        model_id: &str,
        has_history: bool,
        find_rule: &dyn Fn(&str, &str, &'static str) -> Option<&'a Value>,
    ) -> Option<(&'a Value, &'static str)> {
        let from = from_model?;
        if from == model_id {
            return None;
        }
        let kind = session_type(has_history);
        let rule = find_rule(from, model_id, kind)?;
        Some((rule, kind))
    }

    /// `runModelSwitchAction(action, modelId, triggerSid, generation)`.
    pub fn run_model_switch_action(
        &self,
        action: &str,
        model_id: &str,
        trigger_sid: Option<&str>,
        generation: u64,
        active_sid: Option<&str>,
        apply_select: &mut dyn FnMut(&str) -> bool,
        run_compact_and_switch: &mut dyn FnMut(&str, &str) -> bool,
    ) -> bool {
        let superseded = is_superseded(&self.model_select_generations, trigger_sid, generation, active_sid);
        match action {
            "cancel" => false,
            "continue" => !superseded && apply_select(model_id),
            "compact" => {
                if superseded {
                    return false;
                }
                match trigger_sid {
                    None => apply_select(model_id),
                    Some(sid) => run_compact_and_switch(sid, model_id),
                }
            }
            _ => false,
        }
    }

    /// `selectModel(modelId)`.
    pub fn select_model(
        &mut self,
        active_sid: Option<&str>,
        model_id: &str,
        confirm_action: &mut dyn FnMut(&str) -> Option<&'static str>,
        apply_select: &mut dyn FnMut(&str) -> bool,
        run_compact_and_switch: &mut dyn FnMut(&str, &str) -> bool,
    ) -> bool {
        let generation = self.begin(active_sid);
        match confirm_action(model_id) {
            None => apply_select(model_id),
            Some(action) => self.run_model_switch_action(
                action,
                model_id,
                active_sid,
                generation,
                active_sid,
                apply_select,
                run_compact_and_switch,
            ),
        }
    }

    /// `setThinking(level)`.
    pub fn set_thinking(
        &mut self,
        active_sid: Option<&str>,
        trigger_model_id: Option<&str>,
        provider: Option<&str>,
        from_effort: &str,
        level: &str,
        from_thinking: Option<&str>,
        confirm_continue: &mut dyn FnMut() -> bool,
        apply_thinking: &mut dyn FnMut(&str),
    ) -> bool {
        self.effort_select_generation += 1;
        let generation = self.effort_select_generation;
        if effort_choice_is_noop(provider, from_effort, level) {
            apply_thinking(level);
            return true;
        }
        let ok = confirm_continue();
        let stale = effort_select_is_stale(
            generation,
            self.effort_select_generation,
            active_sid,
            active_sid,
            trigger_model_id,
            trigger_model_id,
            from_thinking,
            from_thinking,
        );
        if ok && !stale {
            apply_thinking(level);
            return true;
        }
        false
    }

    /// `setSessionModel(sessionId, modelId, thinking)`.
    pub fn set_session_model(
        &mut self,
        session_id: &str,
        model_id: &str,
        thinking: Option<&str>,
        apply: &mut dyn FnMut(&str, &str, Option<&str>) -> bool,
    ) -> bool {
        self.begin(Some(session_id));
        apply(session_id, model_id, thinking)
    }
}

pub fn create_model_switching() -> ModelSwitchingState {
    ModelSwitchingState::new()
}

pub fn use_model_switching() -> ModelSwitchingState {
    create_model_switching()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn tracks_model_select_generations() {
        let mut seq = 0;
        let mut generations = std::collections::HashMap::new();
        let gen = begin_model_select(&mut seq, &mut generations, Some("s1"));
        assert_eq!(gen, 1);
        assert!(!is_superseded(&generations, Some("s1"), gen, Some("s1")));
        assert!(is_superseded(&generations, Some("s1"), gen, Some("s2")));
        let next = begin_model_select(&mut seq, &mut generations, Some("s1"));
        assert!(is_superseded(&generations, Some("s1"), gen, Some("s1")));
        assert!(!is_superseded(&generations, Some("s1"), next, Some("s1")));
    }

    #[core::prelude::v1::test]
    fn checks_selection_and_effort_helpers() {
        let current = json!({"defaultModel": "m1", "thinking": {"enabled": true, "effort": "high"}});
        assert!(save_selection_is_unchanged(Some(&current), "m1", None));
        assert!(save_selection_is_unchanged(Some(&current), "m1", Some(&json!({"enabled": true, "effort": "high"}))));
        assert!(!save_selection_is_unchanged(Some(&current), "m1", Some(&json!({"enabled": true, "effort": "low"}))));
        assert!(!save_selection_is_unchanged(Some(&current), "m2", None));
        assert!(!save_selection_is_unchanged(None, "m1", None));
        assert_eq!(selection_thinking_for_save(Some(&("m".into(), "m".into())), Some("high")), Some(json!({"enabled": true, "effort": "high"})));
        assert_eq!(selection_thinking_for_save(None, Some("high")), None);
        assert_eq!(session_type(true), "old");
        assert_eq!(session_type(false), "new");
        assert!(has_conversation_history(true, 0.0, 0.0));
        assert!(!has_conversation_history(false, 0.0, 0.0));
        let models = vec![("id1".to_string(), "k3".to_string())];
        assert_eq!(effort_model_id_for_session(None, None, Some("id1"), &models).as_deref(), Some("id1"));
        assert_eq!(effort_model_id_for_session(Some("k3"), None, None, &models).as_deref(), Some("id1"));
        assert_eq!(effort_model_id_for_session(Some("unknown"), None, None, &models).as_deref(), Some("unknown"));
        assert_eq!(effort_model_id_for_session(None, Some(""), None, &models), None);
        assert_eq!(effort_model_id_for_session(None, None, Some(""), &models), None);
        assert!(effort_choice_is_noop(Some("other"), "low", "high"));
        assert!(effort_choice_is_noop(Some(MANAGED_KIMI_CODE_PROVIDER_ID), "low", "low"));
        assert!(!effort_choice_is_noop(Some(MANAGED_KIMI_CODE_PROVIDER_ID), "low", "high"));
        assert!(!effort_select_is_stale(1, 1, Some("s1"), Some("s1"), Some("m"), Some("m"), Some("low"), Some("low")));
        assert!(effort_select_is_stale(1, 2, Some("s1"), Some("s1"), Some("m"), Some("m"), Some("low"), Some("low")));
        assert!(!compact_action_requires_busy_rejection(true, false, false, true, true, 1, 1, true, 1));
        assert!(compact_action_requires_busy_rejection(false, false, false, false, false, 1, 0, false, 0));
        assert!(!compact_action_requires_busy_rejection(false, false, false, false, false, 0, 0, false, 0));
    }
}
