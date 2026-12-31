//! Port of `packages/app-client/src/composables/useModelProvider.ts`.
#[allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::lib::chat_gate::{
    compute_gate_verdict, map_daemon_auth_error, resolve_chat_model, ChatGateInput,
    ChatGateVerdict, DaemonApiError, AUTH_MODEL_NOT_RESOLVED_CODE,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useModelProvider.ts";
pub const TS_LINES: usize = 315;

pub const TS_FUNCTIONS: &[&str] = &["useModelProvider", "useChatGate"];

pub const MANAGED_KIMI_CODE_PROVIDER_ID: &str = "managed:kimi-code";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnsureChatReadyResult {
    Verdict(ChatGateVerdict),
    ServerAuthRequired,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SendFailureVerdict {
    pub verdict: ChatGateVerdictChoice,
    pub session_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatGateVerdictChoice {
    Ok,
    Login,
    Upgrade,
    PickModel,
    ConfigureModel,
}

impl Default for ChatGateVerdictChoice {
    fn default() -> Self {
        ChatGateVerdictChoice::Ok
    }
}

impl From<ChatGateVerdict> for ChatGateVerdictChoice {
    fn from(verdict: ChatGateVerdict) -> Self {
        match verdict {
            ChatGateVerdict::Ok => ChatGateVerdictChoice::Ok,
            ChatGateVerdict::Login => ChatGateVerdictChoice::Login,
            ChatGateVerdict::Upgrade => ChatGateVerdictChoice::Upgrade,
            ChatGateVerdict::PickModel => ChatGateVerdictChoice::PickModel,
            ChatGateVerdict::ConfigureModel => ChatGateVerdictChoice::ConfigureModel,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GateVerdictInput {
    pub session_model: Option<String>,
    pub draft_model: Option<String>,
    pub default_model: Option<String>,
    pub models: Vec<(String, String)>,
    pub models_ready: bool,
    pub has_models: bool,
    pub signed_in: bool,
    pub is_free: bool,
    pub unavailable_model_session: bool,
    pub active_session_present: bool,
}

pub fn resolve_gate_chat_model(
    models: &[(String, String)],
    model: Option<&str>,
) -> (Option<String>, bool) {
    let resolved = resolve_chat_model(
        model,
        None,
        None,
        &models.iter().map(|(id, model)| (id.as_str(), model.as_str())).collect::<Vec<_>>(),
    );
    let managed = resolved
        .as_deref()
        .map(|chat_model| {
            models.iter().any(|(id, model)| {
                (id == chat_model || model == chat_model) && *id == MANAGED_KIMI_CODE_PROVIDER_ID
            })
        })
        .unwrap_or(false);
    (resolved, managed)
}

pub fn gate_input(input: &GateVerdictInput) -> ChatGateInput {
    let (chat_model, chat_model_managed) = if input.unavailable_model_session {
        (None, false)
    } else {
        let model_refs: Vec<(&str, &str)> = input
            .models
            .iter()
            .map(|(id, model)| (id.as_str(), model.as_str()))
            .collect();
        let resolved = resolve_chat_model(
            input.session_model.as_deref(),
            if input.active_session_present { None } else { input.draft_model.as_deref() },
            input.default_model.as_deref(),
            &model_refs,
        );
        let managed = resolved.as_deref().is_some_and(|chat_model| {
            input.models.iter().any(|(id, model)| {
                (id == chat_model || model == chat_model) && id == MANAGED_KIMI_CODE_PROVIDER_ID
            })
        });
        (resolved, managed)
    };
    ChatGateInput {
        chat_model,
        chat_model_managed,
        models_ready: input.models_ready,
        has_models: input.has_models,
        signed_in: input.signed_in,
        is_free: input.is_free,
    }
}

pub fn chat_gate_verdict(
    input: &GateVerdictInput,
    chat_host_present: bool,
    active_session_model_unknown: bool,
) -> ChatGateVerdict {
    if chat_host_present {
        return ChatGateVerdict::Ok;
    }
    let verdict = compute_gate_verdict(gate_input(input));
    if verdict == ChatGateVerdict::PickModel && active_session_model_unknown {
        ChatGateVerdict::Ok
    } else {
        verdict
    }
}

pub fn map_send_auth_failure(
    error: &DaemonApiError,
    chat_host_present: bool,
    has_models: bool,
) -> Option<ChatGateVerdict> {
    if chat_host_present {
        return None;
    }
    map_daemon_auth_error(error, has_models)
}

pub fn should_reload_on_model_not_resolved(error: &DaemonApiError) -> bool {
    error.code == AUTH_MODEL_NOT_RESOLVED_CODE
}

pub fn active_session_model_unknown(
    active_session_id: Option<&str>,
    sessions: &[(String, String)],
    settled: bool,
) -> bool {
    let Some(sid) = active_session_id else { return false };
    let Some((_, model)) = sessions.iter().find(|(id, _)| id == sid) else { return false };
    model.is_empty() && !settled
}

/// Facade for `useChatGate()`.
pub fn use_chat_gate(
    input: &GateVerdictInput,
    chat_host_present: bool,
    active_session_model_unknown_flag: bool,
) -> ChatGateVerdict {
    chat_gate_verdict(input, chat_host_present, active_session_model_unknown_flag)
}

/// Facade for `useModelProvider()`.
pub fn use_model_provider(
    models: &[(String, String)],
    model: Option<&str>,
) -> (Option<String>, bool) {
    resolve_gate_chat_model(models, model)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelProviderStateAdapter {
    pub active_session_id: Option<String>,
    pub thinking: Option<String>,
    pub draft_thinking_explicit: bool,
    pub unavailable_model_by_session: std::collections::BTreeMap<String, String>,
    pub plan_armed_by_session: std::collections::BTreeMap<String, bool>,
    pub plan_mode_by_session: std::collections::BTreeMap<String, bool>,
    pub tower_mode_by_session: std::collections::BTreeMap<String, bool>,
}

pub fn create_model_provider_state_adapter() -> ModelProviderStateAdapter {
    ModelProviderStateAdapter::default()
}

pub fn create_model_provider(
    models: &[(String, String)],
    model: Option<&str>,
) -> (Option<String>, bool) {
    resolve_gate_chat_model(models, model)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthCheckOutcome {
    Proceed,
    Retry,
    ServerAuthRequired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigLoadOutcome {
    Loaded,
    Failed,
}

pub trait ChatGateHost {
    fn chat_host_id(&self, session_id: Option<&str>) -> Option<String>;
    fn active_session_id(&self) -> Option<String>;
    fn session_model(&self, session_id: &str) -> Option<String>;
    fn switching_workspace(&self) -> bool;
    fn wait_for_workspace_switch(&mut self) -> bool;
    fn when_session_status_settled(&mut self, session_id: &str);
    fn managed_membership(&self) -> &'static str;
    fn probe_membership(&mut self);
    fn check_auth(&mut self) -> AuthCheckOutcome;
    fn load_models(&mut self) -> bool;
    fn load_config(&mut self) -> ConfigLoadOutcome;
    fn refresh_oauth_provider_models(&mut self) -> bool;
    fn gate_input(&self, session_id: Option<&str>) -> GateVerdictInput;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopChatGateHost {
    pub active_session: Option<String>,
}

impl ChatGateHost for DesktopChatGateHost {
    fn chat_host_id(&self, _session_id: Option<&str>) -> Option<String> { None }
    fn active_session_id(&self) -> Option<String> { self.active_session.clone() }
    fn session_model(&self, _session_id: &str) -> Option<String> { None }
    fn switching_workspace(&self) -> bool { false }
    fn wait_for_workspace_switch(&mut self) -> bool { true }
    fn when_session_status_settled(&mut self, _session_id: &str) {}
    fn managed_membership(&self) -> &'static str { "unknown" }
    fn probe_membership(&mut self) {}
    fn check_auth(&mut self) -> AuthCheckOutcome { AuthCheckOutcome::Proceed }
    fn load_models(&mut self) -> bool { false }
    fn load_config(&mut self) -> ConfigLoadOutcome { ConfigLoadOutcome::Failed }
    fn refresh_oauth_provider_models(&mut self) -> bool { false }
    fn gate_input(&self, _session_id: Option<&str>) -> GateVerdictInput { GateVerdictInput::default() }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatGateState {
    pub send_failure_verdict: Option<SendFailureVerdict>,
    pub send_failure_map_generation: u64,
    pub ensure_chat_ready_in_flight_sid: Option<String>,
}

pub fn create_chat_gate() -> ChatGateState {
    ChatGateState::default()
}

pub fn reload_gate_sources(host: &mut dyn ChatGateHost) -> Option<EnsureChatReadyResult> {
    let auth_result = host.check_auth();
    let catalog_ok = host.load_models();
    let config_outcome = host.load_config();
    if auth_result == AuthCheckOutcome::Retry || !catalog_ok || config_outcome == ConfigLoadOutcome::Failed {
        return Some(EnsureChatReadyResult::Verdict(ChatGateVerdict::Ok));
    }
    if auth_result == AuthCheckOutcome::ServerAuthRequired {
        return Some(EnsureChatReadyResult::ServerAuthRequired);
    }
    None
}

fn gate_verdict_input(input: &GateVerdictInput) -> ChatGateInput {
    gate_input(input)
}

pub fn ensure_chat_ready(host: &mut dyn ChatGateHost) -> EnsureChatReadyResult {
    run_ensure_chat_ready(host)
}

pub fn run_ensure_chat_ready(host: &mut dyn ChatGateHost) -> EnsureChatReadyResult {
    if host.chat_host_id(None).is_some() {
        return EnsureChatReadyResult::Verdict(ChatGateVerdict::Ok);
    }
    let pending_sid = host.active_session_id();
    let waited_for_switch = host.switching_workspace() && host.wait_for_workspace_switch();
    if let Some(ref sid) = pending_sid {
        if host.session_model(sid).as_deref() == Some("") {
            host.when_session_status_settled(sid);
        }
    }
    let early = gate_input(&host.gate_input(pending_sid.as_deref()));
    if !waited_for_switch && early.chat_model.is_some() {
        if early.chat_model_managed && early.signed_in && host.managed_membership() != "member" {
            host.probe_membership();
        }
        let early_verdict = compute_gate_verdict(gate_input(&host.gate_input(pending_sid.as_deref())));
        if early_verdict == ChatGateVerdict::Ok || early_verdict == ChatGateVerdict::Upgrade {
            return EnsureChatReadyResult::Verdict(early_verdict);
        }
    }
    if let Some(unresolved) = reload_gate_sources(host) {
        return unresolved;
    }
    let mut verdict = compute_gate_verdict(gate_input(&host.gate_input(pending_sid.as_deref())));
    if verdict != ChatGateVerdict::Upgrade && verdict != ChatGateVerdict::ConfigureModel {
        return EnsureChatReadyResult::Verdict(verdict);
    }
    host.probe_membership();
    verdict = compute_gate_verdict(gate_input(&host.gate_input(pending_sid.as_deref())));
    if verdict != ChatGateVerdict::ConfigureModel {
        return EnsureChatReadyResult::Verdict(verdict);
    }
    if !host.refresh_oauth_provider_models() {
        return EnsureChatReadyResult::Verdict(ChatGateVerdict::ConfigureModel);
    }
    EnsureChatReadyResult::Verdict(compute_gate_verdict(gate_input(&host.gate_input(pending_sid.as_deref()))))
}

pub fn ensure_side_chat_ready(
    state: &mut ChatGateState,
    host: &mut dyn ChatGateHost,
    sid: &str,
) -> EnsureChatReadyResult {
    if host.chat_host_id(Some(sid)).is_some() {
        return EnsureChatReadyResult::Verdict(ChatGateVerdict::Ok);
    }
    if host.switching_workspace() {
        let _ = host.wait_for_workspace_switch();
    }
    let verdict = if host.active_session_id().as_deref() == Some(sid) {
        run_ensure_chat_ready(host)
    } else if let Some(unresolved) = reload_gate_sources(host) {
        unresolved
    } else {
        EnsureChatReadyResult::Verdict(compute_gate_verdict(gate_input(&host.gate_input(Some(sid)))))
    };
    if let EnsureChatReadyResult::Verdict(v) = verdict {
        if v != ChatGateVerdict::Ok {
            state.send_failure_map_generation += 1;
            state.send_failure_verdict = Some(SendFailureVerdict {
                verdict: ChatGateVerdictChoice::from(v),
                session_id: Some(sid.to_string()),
            });
        }
    }
    verdict
}

pub fn dismiss_send_failure_verdict(state: &mut ChatGateState) {
    state.send_failure_verdict = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> GateVerdictInput {
        GateVerdictInput {
            session_model: None,
            draft_model: None,
            default_model: Some("m1".into()),
            models: vec![("m1".to_string(), "k3".to_string()), ("managed:kimi-code".to_string(), "k4".to_string())],
            models_ready: true,
            has_models: true,
            signed_in: true,
            is_free: false,
            unavailable_model_session: false,
            active_session_present: false,
        }
    }

    #[core::prelude::v1::test]
    fn resolves_gate_models_and_verdicts() {
        assert_eq!(
            resolve_gate_chat_model(&input().models, Some("m1")),
            (Some("m1".to_string()), false)
        );
        assert_eq!(
            resolve_gate_chat_model(&input().models, Some("k4")),
            (Some("k4".to_string()), true)
        );
        assert_eq!(chat_gate_verdict(&input(), true, false), ChatGateVerdict::Ok);
        assert_eq!(chat_gate_verdict(&input(), false, false), ChatGateVerdict::Ok);

        let mut missing = input();
        missing.default_model = Some("unknown".to_string());
        missing.models_ready = false;
        missing.has_models = true;
        assert_eq!(chat_gate_verdict(&missing, false, false), ChatGateVerdict::PickModel);
        assert_eq!(chat_gate_verdict(&missing, false, true), ChatGateVerdict::Ok);

        let mut free_managed = input();
        free_managed.default_model = Some("managed:kimi-code".to_string());
        free_managed.is_free = true;
        assert_eq!(chat_gate_verdict(&free_managed, false, false), ChatGateVerdict::Upgrade);

        let mut unavailable = input();
        unavailable.unavailable_model_session = true;
        unavailable.default_model = None;
        unavailable.models_ready = false;
        unavailable.has_models = false;
        unavailable.signed_in = false;
        assert_eq!(chat_gate_verdict(&unavailable, false, false), ChatGateVerdict::Login);
    }

    #[core::prelude::v1::test]
    fn maps_auth_failure_and_unknown_active_model() {
        let err = DaemonApiError { code: AUTH_MODEL_NOT_RESOLVED_CODE, provider_id: None };
        assert_eq!(map_send_auth_failure(&err, true, true), None);
        assert!(should_reload_on_model_not_resolved(&err));
        assert!(active_session_model_unknown(Some("s1"), &[("s1".into(), "".into())], false));
        assert!(!active_session_model_unknown(Some("s1"), &[("s1".into(), "".into())], true));
        assert!(!active_session_model_unknown(Some("s1"), &[("s1".into(), "m".into())], false));
        assert!(!active_session_model_unknown(None, &[], false));
    }
}
