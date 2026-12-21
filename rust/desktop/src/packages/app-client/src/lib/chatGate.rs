//! Port of packages/app-client/src/lib/chatGate.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const MANAGED_KIMI_CODE_PROVIDER_ID: &str = "managed:kimi-code";
pub const AUTH_PROVISIONING_REQUIRED_CODE: i64 = 40110;
pub const AUTH_TOKEN_MISSING_CODE: i64 = 40111;
pub const AUTH_TOKEN_UNAUTHORIZED_CODE: i64 = 40112;
pub const AUTH_MODEL_NOT_RESOLVED_CODE: i64 = 40113;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatGateVerdict {
    Ok,
    Login,
    Upgrade,
    PickModel,
    ConfigureModel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatGateInput {
    pub chat_model: Option<&'static str>,
    pub chat_model_managed: bool,
    pub models_ready: bool,
    pub has_models: bool,
    pub signed_in: bool,
    pub is_free: bool,
}

pub fn resolve_chat_model(
    session_model: Option<&str>,
    draft_model: Option<&str>,
    default_model: Option<&str>,
    models: &[(&str, &str)],
) -> Option<String> {
    let valid = |v: Option<&str>| -> Option<String> {
        let value = v?;
        if value.is_empty() {
            return None;
        }
        models
            .iter()
            .any(|(id, model)| *id == value || *model == value)
            .then(|| value.to_string())
    };
    valid(session_model).or_else(|| valid(draft_model)).or_else(|| valid(default_model))
}

pub fn compute_gate_verdict(input: ChatGateInput) -> ChatGateVerdict {
    if input.chat_model.is_some() {
        return if input.is_free && input.chat_model_managed {
            ChatGateVerdict::Upgrade
        } else {
            ChatGateVerdict::Ok
        };
    }
    if input.models_ready {
        return ChatGateVerdict::Ok;
    }
    if input.has_models {
        return ChatGateVerdict::PickModel;
    }
    if !input.signed_in {
        return ChatGateVerdict::Login;
    }
    if input.is_free {
        ChatGateVerdict::Upgrade
    } else {
        ChatGateVerdict::ConfigureModel
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DaemonApiError {
    pub code: i64,
    pub provider_id: Option<String>,
}

pub fn map_daemon_auth_error(err: &DaemonApiError, has_models: bool) -> Option<ChatGateVerdict> {
    match err.code {
        AUTH_PROVISIONING_REQUIRED_CODE => Some(ChatGateVerdict::ConfigureModel),
        AUTH_TOKEN_MISSING_CODE => Some(if err.provider_id.as_deref() == Some(MANAGED_KIMI_CODE_PROVIDER_ID) {
            ChatGateVerdict::Login
        } else {
            ChatGateVerdict::ConfigureModel
        }),
        AUTH_TOKEN_UNAUTHORIZED_CODE => Some(ChatGateVerdict::Login),
        AUTH_MODEL_NOT_RESOLVED_CODE => Some(if has_models {
            ChatGateVerdict::PickModel
        } else {
            ChatGateVerdict::ConfigureModel
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_valid_model_precedence() {
        let models = [("id-a", "model-a"), ("id-b", "model-b")];
        assert_eq!(resolve_chat_model(Some("bad"), Some("model-b"), Some("id-a"), &models), Some("model-b".to_string()));
        assert_eq!(resolve_chat_model(None, None, Some("id-a"), &models), Some("id-a".to_string()));
        assert_eq!(resolve_chat_model(Some(""), Some("bad"), None, &models), None);
    }

    #[core::prelude::v1::test]
    fn computes_gate_and_auth_error_verdicts() {
        let free_managed = ChatGateInput {
            chat_model: Some("m"),
            chat_model_managed: true,
            is_free: true,
            ..Default::default()
        };
        assert_eq!(compute_gate_verdict(free_managed), ChatGateVerdict::Upgrade);
        let no_models = ChatGateInput { has_models: true, ..Default::default() };
        assert_eq!(compute_gate_verdict(no_models), ChatGateVerdict::PickModel);
        assert_eq!(compute_gate_verdict(ChatGateInput::default()), ChatGateVerdict::Login);
        assert_eq!(
            map_daemon_auth_error(
                &DaemonApiError { code: 40111, provider_id: Some(MANAGED_KIMI_CODE_PROVIDER_ID.to_string()) },
                true
            ),
            Some(ChatGateVerdict::Login)
        );
        assert_eq!(
            map_daemon_auth_error(&DaemonApiError { code: 40113, provider_id: None }, false),
            Some(ChatGateVerdict::ConfigureModel)
        );
        assert_eq!(map_daemon_auth_error(&DaemonApiError { code: 1, provider_id: None }, true), None);
    }
}