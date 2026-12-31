//! Port of `packages/app-components/src/settings/ManagedProviderView.vue` (198 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppProvider;
use crate::packages::app_core::src::lib::provider_form::{providerModelRows, ModelRow};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/ManagedProviderView.vue";
pub const TS_LINES: usize = 198;

pub const TS_FUNCTIONS: &[&str] = &["accountName", "refreshModels", "formatContext"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn account_name(nickname: Option<&str>, email: Option<&str>) -> String {
    nickname
        .filter(|s| !s.is_empty())
        .or_else(|| email.filter(|s| !s.is_empty()))
        .unwrap_or("")
        .to_string()
}

pub fn managed_provider_view_el(account: &str, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(12.))
        .text_size(px(12.))
        .text_color(th.text)
        .child(account.to_string())
}

pub fn format_context(size: &str) -> String {
    let Ok(n) = size.trim().parse::<f64>() else {
        return size.to_string();
    };
    if !n.is_finite() || n <= 0.0 {
        return size.to_string();
    }
    if n >= 1_048_576.0 {
        format!("{}M", (n / 1_048_576.0).round() as i64)
    } else if n >= 1024.0 {
        format!("{}K", (n / 1024.0).round() as i64)
    } else {
        size.to_string()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManagedUserInfo {
    pub nickname: Option<String>,
    pub email: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ManagedProviderViewEvent {
    Cancel,
    Login,
    Notify { severity: String, title: String },
}

pub trait ManagedProviderViewHost {
    fn managed_provider_status(&self) -> String;
    fn managed_user_info(&self) -> Option<ManagedUserInfo>;
    fn config_models(&self) -> Option<Value>;
    fn refresh_oauth_provider_models(&mut self) -> bool;
}

#[derive(Default)]
pub struct DesktopManagedProviderViewHost;

impl ManagedProviderViewHost for DesktopManagedProviderViewHost {
    fn managed_provider_status(&self) -> String {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::call("getAuth", serde_json::json!([])).map(|value| host::string(&value["managedProvider"], "status")).unwrap_or_else(|error| { host::warn(&error); "unknown".into() })
    }
    fn managed_user_info(&self) -> Option<ManagedUserInfo> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        let value = host::call("getUserInfo", serde_json::json!([])).map_err(|error| host::warn(&error)).ok()?;
        Some(ManagedUserInfo { nickname: value.get("nickname").and_then(Value::as_str).map(str::to_string), email: value.get("email").and_then(Value::as_str).map(str::to_string) })
    }
    fn config_models(&self) -> Option<Value> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::call("getConfig", serde_json::json!([])).map_err(|error| host::warn(&error)).ok()?.get("models").cloned()
    }
    fn refresh_oauth_provider_models(&mut self) -> bool {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::call("refreshOAuthProviderModels", serde_json::json!([])).map_err(|error| host::warn(&error)).is_ok()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ManagedProviderViewState {
    pub provider: Option<AppProvider>,
    pub signed_in: bool,
    pub account_name: String,
    pub models: Vec<ModelRow>,
    pub refreshing: bool,
    pub events: Vec<ManagedProviderViewEvent>,
}

impl Default for ManagedProviderViewState {
    fn default() -> Self {
        Self {
            provider: None,
            signed_in: false,
            account_name: String::new(),
            models: Vec::new(),
            refreshing: false,
            events: Vec::new(),
        }
    }
}

impl ManagedProviderViewState {
    pub fn new(provider: Option<AppProvider>) -> Self {
        Self { provider, ..Self::default() }
    }

    pub fn sync(&mut self, host: &dyn ManagedProviderViewHost) {
        self.signed_in = host.managed_provider_status() == "authenticated";
        self.account_name = host
            .managed_user_info()
            .map(|info| account_name(info.nickname.as_deref(), info.email.as_deref()))
            .unwrap_or_default();
        self.models = match self.provider.as_ref() {
            Some(provider) => providerModelRows(&provider.id, host.config_models().as_ref()),
            None => Vec::new(),
        };
    }

    pub fn on_mounted(&mut self, host: &dyn ManagedProviderViewHost) {
        self.sync(host);
    }

    pub fn on_provider_changed(
        &mut self,
        host: &dyn ManagedProviderViewHost,
        provider: Option<AppProvider>,
    ) {
        self.provider = provider;
        self.sync(host);
    }

    pub fn refresh_models(
        &mut self,
        host: &mut dyn ManagedProviderViewHost,
        locale: Locale,
    ) -> bool {
        if self.refreshing {
            return false;
        }
        self.refreshing = true;
        let ok = host.refresh_oauth_provider_models();
        if ok {
            self.events.push(ManagedProviderViewEvent::Notify {
                severity: "success".to_string(),
                title: t(locale, "providers.refreshModelsDone").to_string(),
            });
        } else {
            self.events.push(ManagedProviderViewEvent::Notify {
                severity: "error".to_string(),
                title: t(locale, "providers.refreshModelsFailed").to_string(),
            });
        }
        self.refreshing = false;
        self.sync(host);
        ok
    }

    pub fn emit_cancel(&mut self) {
        self.events.push(ManagedProviderViewEvent::Cancel);
    }

    pub fn emit_login(&mut self) {
        self.events.push(ManagedProviderViewEvent::Login);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Host {
        status: String,
        user: Option<ManagedUserInfo>,
        models: Option<Value>,
        refresh_ok: bool,
        refresh_calls: usize,
    }

    impl ManagedProviderViewHost for Host {
        fn managed_provider_status(&self) -> String {
            self.status.clone()
        }
        fn managed_user_info(&self) -> Option<ManagedUserInfo> {
            self.user.clone()
        }
        fn config_models(&self) -> Option<Value> {
            self.models.clone()
        }
        fn refresh_oauth_provider_models(&mut self) -> bool {
            self.refresh_calls += 1;
            self.refresh_ok
        }
    }

    fn provider() -> AppProvider {
        AppProvider {
            id: "managed:kimi-code".into(),
            displayName: "Kimi".into(),
            r#type: "kimi".into(),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn formats_account_name_and_context_window_sizes() {
        assert_eq!(account_name(Some("Alice"), Some("a@b.c")), "Alice");
        assert_eq!(account_name(Some(""), Some("a@b.c")), "a@b.c");
        assert_eq!(format_context("1048576"), "1M");
        assert_eq!(format_context("131072"), "128K");
        assert_eq!(format_context("512"), "512");
    }

    #[core::prelude::v1::test]
    fn syncs_account_and_models_and_refreshes_oauth_models() {
        let mut host = Host {
            status: "authenticated".into(),
            user: Some(ManagedUserInfo {
                nickname: Some("Alice".into()),
                email: Some("a@b.c".into()),
            }),
            models: Some(json!({
                "managed:kimi-code/k2": {
                    "provider": "managed:kimi-code",
                    "model": "k2",
                    "maxContextSize": 128000
                }
            })),
            refresh_ok: true,
            refresh_calls: 0,
        };
        let mut state = ManagedProviderViewState::new(Some(provider()));
        assert!(!state.signed_in);
        state.on_mounted(&host);
        assert!(state.signed_in);
        assert_eq!(state.account_name, "Alice");
        assert_eq!(state.models.len(), 1);
        assert_eq!(state.models[0].model, "k2");

        assert!(state.refresh_models(&mut host, Locale::En));
        assert_eq!(host.refresh_calls, 1);
        assert!(!state.refreshing);
        assert!(matches!(
            state.events.last(),
            Some(ManagedProviderViewEvent::Notify { severity, title })
                if severity == "success" && title == t(Locale::En, "providers.refreshModelsDone")
        ));
        host.status = "anonymous".into();
        host.refresh_ok = false;
        assert!(!state.refresh_models(&mut host, Locale::En));
        assert!(matches!(
            state.events.last(),
            Some(ManagedProviderViewEvent::Notify { severity, .. }) if severity == "error"
        ));

        state.on_provider_changed(&host, None);
        assert!(state.models.is_empty());
        assert!(!state.signed_in);
        state.emit_cancel();
        state.emit_login();
        assert_eq!(state.events.last(), Some(&ManagedProviderViewEvent::Login));
    }
}
