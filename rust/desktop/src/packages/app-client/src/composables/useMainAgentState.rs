//! Port of `packages/app-client/src/composables/useMainAgentState.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::app_core::src::api::types::{AppAgentState, AppAgentUsage, AppSession};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useMainAgentState.ts";
pub const TS_LINES: usize = 137;

pub const TS_FUNCTIONS: &[&str] = &["useMainAgentState"];

pub const MAIN_AGENT_ID: &str = "main";
pub const MAIN_AGENT_STATE_WAIT_MS: u64 = 3000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MainAgentStateEffects {
    pub plan_mode: Option<bool>,
    pub swarm_mode: Option<bool>,
    pub tower_mode: Option<bool>,
    pub spec_mode: Option<bool>,
    pub spec_goal: Option<Value>,
    pub clear_spec_goal: bool,
    pub hello_world_mode: Option<bool>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub permission_mode: Option<String>,
    pub clear_unavailable_model: bool,
}

pub fn main_agent_state_effects(state: &AppAgentState) -> MainAgentStateEffects {
    MainAgentStateEffects {
        plan_mode: Some(state.planMode),
        swarm_mode: Some(state.swarmMode),
        tower_mode: Some(state.towerMode),
        spec_mode: Some(state.specMode),
        spec_goal: state
            .specGoal
            .as_object()
            .filter(|value| !value.is_empty())
            .cloned()
            .map(Value::Object),
        clear_spec_goal: !state.specMode,
        hello_world_mode: Some(state.helloWorldMode),
        model: Some(state.model.clone()),
        thinking: (!state.thinking.is_empty()).then(|| state.thinking.clone()),
        permission_mode: (!state.permissionMode.is_empty()).then(|| state.permissionMode.clone()),
        clear_unavailable_model: !state.model.is_empty(),
    }
}

pub fn apply_main_agent_usage(session: &mut AppSession, usage: &AppAgentUsage) {
    let context_limit = usage.contextLimit;
    if session.usage.contextTokens == usage.contextTokens && session.usage.contextLimit == context_limit {
        return;
    }
    session.usage.contextTokens = usage.contextTokens;
    session.usage.contextLimit = context_limit;
}

pub fn should_apply_agent_usage(has_usage: bool) -> bool {
    has_usage
}

/// Controller mirroring `useMainAgentState()`.
#[derive(Clone, Debug, Default)]
pub struct MainAgentStateController {
    pub status_settled_by_session: std::collections::HashMap<String, bool>,
}

impl MainAgentStateController {
    pub fn mark_session_status_settled(&mut self, session_id: &str) {
        self.status_settled_by_session.insert(session_id.to_string(), true);
    }

    pub fn finish(&mut self, session_id: &str) {
        self.mark_session_status_settled(session_id);
    }

    pub fn when_session_status_settled(&self, session_id: &str) -> bool {
        self.status_settled_by_session.get(session_id).copied() == Some(true)
    }

    pub fn apply_main_agent_state(
        &mut self,
        state: &AppAgentState,
        apply_effects: &mut dyn FnMut(MainAgentStateEffects),
    ) -> MainAgentStateEffects {
        let effects = main_agent_state_effects(state);
        apply_effects(effects.clone());
        effects
    }

    pub fn resync_main_agent_state(
        &mut self,
        session_id: &str,
        fetch_state: &mut dyn FnMut(&str) -> Option<AppAgentState>,
        apply_effects: &mut dyn FnMut(MainAgentStateEffects),
    ) -> bool {
        let result = if let Some(state) = fetch_state(session_id) {
            self.apply_main_agent_state(&state, apply_effects);
            true
        } else {
            false
        };
        self.finish(session_id);
        result
    }

    pub fn observe_new_session_agent_state(&mut self, session_id: &str, settled: bool) {
        if settled {
            self.mark_session_status_settled(session_id);
        } else {
            self.status_settled_by_session.entry(session_id.to_string()).or_insert(false);
        }
    }
}

pub fn use_main_agent_state() -> MainAgentStateController {
    MainAgentStateController::default()
}

pub fn resync_shared_main_agent_state(session_id: &str) {
    use crate::packages::app_client::src::stores::{agent_states, mode, permissions, session_runtime, sessions};
    let state = agent_states::agent_states_store().lock().unwrap_or_else(|error| error.into_inner()).state_of(session_id, MAIN_AGENT_ID).cloned();
    let Some(state) = state else { return; };
    mode::modeStore().fold_agent_settings(session_id, &state);
    let model_pending = {
        let runtime = session_runtime::session_runtime_store();
        let mut runtime = runtime.lock().unwrap_or_else(|error| error.into_inner());
        if state.model.as_ref().is_some_and(|model| !model.is_empty()) { runtime.unavailable_model_by_session.remove(session_id); }
        let pending = runtime.peek_runtime(session_id).and_then(|runtime| runtime.pending_model).is_some();
        runtime.session_status_settled_by_session.insert(session_id.to_string(), true);
        pending
    };
    if !model_pending {
        let model = state.model.clone().unwrap_or_default();
        sessions::update_session(session_id, |session| { let mut session = session.clone(); session.model = model; session });
    }
    if let Some(permission) = state.permission_mode.as_deref() {
        permissions::permissions_store().lock().unwrap_or_else(|error| error.into_inner()).fold_daemon_mode(session_id, permission);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_state_effects_and_spec_goal_cleanup() {
        let state = AppAgentState {
            model: "kimi-code/k3".into(),
            thinking: "high".into(),
            permissionMode: "auto".into(),
            planMode: true,
            swarmMode: true,
            towerMode: true,
            specMode: true,
            specGoal: serde_json::json!({"objective": "ship"}),
            helloWorldMode: true,
            status: "running".into(),
            ..Default::default()
        };
        let effects = main_agent_state_effects(&state);
        assert_eq!(effects.plan_mode, Some(true));
        assert_eq!(effects.swarm_mode, Some(true));
        assert_eq!(effects.tower_mode, Some(true));
        assert_eq!(effects.spec_mode, Some(true));
        assert!(effects.spec_goal.is_some());
        assert!(!effects.clear_spec_goal);
        assert_eq!(effects.model.as_deref(), Some("kimi-code/k3"));
        assert_eq!(effects.thinking.as_deref(), Some("high"));
        assert_eq!(effects.permission_mode.as_deref(), Some("auto"));
        assert!(effects.clear_unavailable_model);

        let off = AppAgentState { specMode: false, specGoal: serde_json::json!({"objective": "stale"}), ..Default::default() };
        let effects = main_agent_state_effects(&off);
        assert!(effects.clear_spec_goal);
        assert!(effects.thinking.is_none());
        assert!(effects.permission_mode.is_none());
        assert!(!effects.clear_unavailable_model);
        assert_eq!(effects.model.as_deref(), Some(""));
    }

    #[core::prelude::v1::test]
    fn updates_only_context_usage_fields() {
        let mut session = AppSession::default();
        apply_main_agent_usage(&mut session, &AppAgentUsage { contextTokens: 120.0, contextLimit: 1000.0 });
        assert_eq!(session.usage.contextTokens, 120.0);
        assert_eq!(session.usage.contextLimit, 1000.0);
        apply_main_agent_usage(&mut session, &AppAgentUsage { contextTokens: 120.0, contextLimit: 1000.0 });
        assert_eq!(session.usage.contextTokens, 120.0);
        assert_eq!(MAIN_AGENT_STATE_WAIT_MS, 3000);
        assert_eq!(MAIN_AGENT_ID, "main");
    }
}
