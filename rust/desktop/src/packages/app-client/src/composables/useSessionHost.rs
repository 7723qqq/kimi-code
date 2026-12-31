//! Port of `packages/app-client/src/composables/useSessionHost.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::{
    AppModel, AppSession, MANAGED_KIMI_CODE_PROVIDER_ID,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionHost.ts";
pub const TS_LINES: usize = 32;

pub const TS_FUNCTIONS: &[&str] = &["useSessionHost"];

pub fn chat_host_id(session: Option<&AppSession>, workspace_host_id: Option<&str>) -> Option<String> {
    if let Some(session_host) = session.map(|session| session.hostId.as_str()).filter(|host| !host.is_empty()) {
        return Some(session_host.to_string());
    }
    workspace_host_id
        .filter(|host| !host.is_empty())
        .map(str::to_string)
}

pub fn is_local_managed_session(
    signed_in: bool,
    host_id: Option<&str>,
    session: Option<&AppSession>,
    models: &[AppModel],
    default_model: Option<&str>,
) -> bool {
    if !signed_in || host_id.is_some() {
        return false;
    }
    let model_id = session
        .map(|session| session.model.as_str())
        .filter(|model| !model.is_empty())
        .or_else(|| default_model.filter(|model| !model.is_empty()));
    let Some(model_id) = model_id else { return false };
    models
        .iter()
        .find(|model| model.id == model_id || model.model == model_id)
        .is_some_and(|model| model.provider == MANAGED_KIMI_CODE_PROVIDER_ID)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(model: &str, host: &str) -> AppSession {
        AppSession { id: "s1".into(), model: model.into(), hostId: host.into(), ..Default::default() }
    }

    fn model(id: &str, provider: &str) -> AppModel {
        AppModel { id: id.into(), provider: provider.into(), model: id.into(), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn resolves_chat_host_from_session_or_workspace() {
        assert_eq!(chat_host_id(None, None), None);
        assert_eq!(chat_host_id(None, Some("h1")).as_deref(), Some("h1"));
        assert_eq!(chat_host_id(Some(&session("m", "h2")), Some("h1")).as_deref(), Some("h2"));
        assert_eq!(chat_host_id(Some(&session("m", "")), Some("h1")).as_deref(), Some("h1"));
        assert_eq!(chat_host_id(Some(&session("m", "")), None), None);
    }

    #[core::prelude::v1::test]
    fn detects_local_managed_sessions() {
        let models = vec![model("kimi-code/k3", "managed:kimi-code"), model("other", "openai")];
        assert!(!is_local_managed_session(false, None, Some(&session("kimi-code/k3", "")), &models, None));
        assert!(!is_local_managed_session(true, Some("h1"), Some(&session("kimi-code/k3", "")), &models, None));
        assert!(is_local_managed_session(true, None, Some(&session("kimi-code/k3", "")), &models, None));
        assert!(!is_local_managed_session(true, None, Some(&session("other", "")), &models, None));
        assert!(is_local_managed_session(true, None, None, &models, Some("kimi-code/k3")));
        assert!(!is_local_managed_session(true, None, Some(&session("", "")), &models, None));
    }
}
