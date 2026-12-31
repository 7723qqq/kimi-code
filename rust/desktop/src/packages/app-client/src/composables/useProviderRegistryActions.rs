//! Port of `packages/app-client/src/composables/useProviderRegistryActions.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useProviderRegistryActions.ts";
pub const TS_LINES: usize = 24;

pub const TS_FUNCTIONS: &[&str] = &["useProviderRegistryActions"];

pub trait ProviderRegistryActionsHost {
    fn delete_provider_registry(&mut self, id: &str) -> Result<(), String>;
    fn load_providers(&mut self);
    fn load_models(&mut self);
    fn load_config(&mut self);
    fn check_auth(&mut self);
    fn push_operation_failure(&mut self, operation: &str, error: String);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopProviderRegistryActionsHost {
    pub failures: Vec<(String, String)>,
}

impl ProviderRegistryActionsHost for DesktopProviderRegistryActionsHost {
    fn delete_provider_registry(&mut self, id: &str) -> Result<(), String> {
        crate::packages::app_client::src::client::deps::get_kimi_web_api()?.call("deleteProviderRegistry", &serde_json::json!([id])).map(|_| ())
    }
    fn load_providers(&mut self) {
        let result = crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| api.call("listProviders", &serde_json::json!([])));
        match result.and_then(|value| value.as_array().cloned().ok_or_else(|| "listProviders: expected array".into())) {
            Ok(providers) => crate::packages::app_client::src::stores::models::models_store().set_providers(providers),
            Err(error) => self.push_operation_failure("loadProviders", error),
        }
    }
    fn load_models(&mut self) {
        let result = crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| api.call("listModels", &serde_json::json!([])));
        match result.and_then(|value| value.as_array().cloned().ok_or_else(|| "listModels: expected array".into())) {
            Ok(models) => crate::packages::app_client::src::stores::models::models_store().set_models(models),
            Err(error) => self.push_operation_failure("loadModels", error),
        }
    }
    fn load_config(&mut self) {
        if let Err(error) = crate::packages::app_client::src::stores::config::config_store().borrow_mut().load_from_client_api() { self.push_operation_failure("loadConfig", error); }
    }
    fn check_auth(&mut self) {
        let mut host = crate::packages::app_client::src::stores::auth::DesktopAuthSideEffectHost::default();
        crate::packages::app_client::src::stores::auth::auth_store().lock().unwrap_or_else(|error| error.into_inner()).check_auth(&crate::packages::app_client::src::stores::auth::DesktopAuthApi, &mut host);
        self.failures.extend(host.failures);
    }
    fn push_operation_failure(&mut self, operation: &str, error: String) {
        crate::packages::app_client::src::stores::warnings::push_shared_operation_failure(operation, &error, None);
        self.failures.push((operation.to_string(), error));
    }
}

pub fn delete_provider_registry(host: &mut dyn ProviderRegistryActionsHost, id: &str) -> bool {
    if let Err(error) = host.delete_provider_registry(id) {
        host.push_operation_failure("deleteProviderRegistry", error);
        return false;
    }
    host.load_providers();
    host.load_models();
    host.load_config();
    host.check_auth();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        fail: Option<String>,
        calls: Vec<String>,
    }
    impl ProviderRegistryActionsHost for Host {
        fn delete_provider_registry(&mut self, id: &str) -> Result<(), String> {
            self.calls.push(format!("delete:{id}"));
            match &self.fail {
                Some(err) => Err(err.clone()),
                None => Ok(()),
            }
        }
        fn load_providers(&mut self) {
            self.calls.push("providers".into());
        }
        fn load_models(&mut self) {
            self.calls.push("models".into());
        }
        fn load_config(&mut self) {
            self.calls.push("config".into());
        }
        fn check_auth(&mut self) {
            self.calls.push("auth".into());
        }
        fn push_operation_failure(&mut self, operation: &str, error: String) {
            self.calls.push(format!("failure:{operation}:{error}"));
        }
    }

    #[core::prelude::v1::test]
    fn reloads_catalog_and_auth_after_deleting_registry() {
        let mut host = Host::default();
        assert!(delete_provider_registry(&mut host, "custom-openai"));
        assert_eq!(host.calls, vec!["delete:custom-openai", "providers", "models", "config", "auth"]);

        let mut failing = Host { fail: Some("forbidden".into()), ..Default::default() };
        assert!(!delete_provider_registry(&mut failing, "custom-openai"));
        assert_eq!(failing.calls, vec!["delete:custom-openai", "failure:deleteProviderRegistry:forbidden"]);
    }
}
