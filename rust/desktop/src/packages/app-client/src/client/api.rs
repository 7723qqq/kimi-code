//! Port of `packages/app-client/src/client/api.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::sync::Arc;

use super::deps::{
    get_device_api as deps_get_device_api, get_kimi_web_api, reset_kimi_client_deps,
    set_kimi_client_deps, KimiClientDeps, KimiWebApi,
};

pub const TS_SOURCE: &str = "packages/app-client/src/client/api.ts";
pub const TS_LINES: usize = 31;

pub const TS_FUNCTIONS: &[&str] = &["initClientApi", "resetClientApi", "getClientApi", "getDeviceApi"];

pub const API_NOT_INITIALIZED_ERROR: &str = "[@moonshot-ai/app-client] client api not initialized — call initClientApi() at app bootstrap";

pub fn init_client_api(deps: KimiClientDeps) {
    set_kimi_client_deps(deps);
}

pub fn reset_client_api() {
    reset_kimi_client_deps();
}

fn desktop_api_owner() -> &'static std::sync::Mutex<std::sync::Weak<crate::packages::app_core::src::api::daemon::client::DaemonKimiWebApi>> {
    static OWNER: std::sync::OnceLock<std::sync::Mutex<std::sync::Weak<crate::packages::app_core::src::api::daemon::client::DaemonKimiWebApi>>> = std::sync::OnceLock::new();
    OWNER.get_or_init(|| std::sync::Mutex::new(std::sync::Weak::new()))
}

pub fn release_desktop_client_api(api: &Arc<crate::packages::app_core::src::api::daemon::client::DaemonKimiWebApi>) {
    api.dispose();
    let owns = {
        let mut owner = desktop_api_owner().lock().unwrap_or_else(|error| error.into_inner());
        let owns = owner.upgrade().is_some_and(|current| Arc::ptr_eq(&current, api));
        if owns { *owner = std::sync::Weak::new(); }
        owns
    };
    if owns {
        crate::packages::app_client::src::stores::mode::setModeHooks(None);
        reset_client_api();
    }
}

pub fn install_desktop_client_api(
    http: crate::packages::app_core::src::api::daemon::http::Http,
    locale: Arc<std::sync::RwLock<String>>,
) -> Arc<crate::packages::app_core::src::api::daemon::client::DaemonKimiWebApi> {
    let api = crate::packages::app_core::src::api::createKimiWebApi::create_desktop_kimi_web_api(http);
    let client = api.clone();
    let translation_locale = locale.clone();
    let translations = std::sync::Mutex::new(crate::packages::app_i18n::src::createKimiI18n::create_default_kimi_i18n(None));
    *desktop_api_owner().lock().unwrap_or_else(|error| error.into_inner()) = Arc::downgrade(&api);
    let profile = crate::packages::app_client::src::composables::useSessionProfile::use_session_profile();
    crate::packages::app_client::src::stores::mode::setModeHooks(Some(crate::packages::app_client::src::stores::mode::ModeHooks {
        persistSessionProfile: Arc::new(move |patch, session_id| profile.persist_session_profile(patch, session_id, false)),
        notifySwarmEnabled: None,
    }));
    init_client_api(KimiClientDeps {
        api: Box::new(move || Ok(client.clone())),
        t: Box::new(move |key, params| {
            let locale = translation_locale.read().unwrap_or_else(|error| error.into_inner());
            let mut i18n = translations.lock().unwrap_or_else(|error| error.into_inner());
            i18n.set_locale(&locale);
            let params = params.and_then(serde_json::Value::as_object).map(|params| params.iter().map(|(key, value)| {
                (key.clone(), value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string()))
            }).collect());
            i18n.t(key, params.as_ref())
        }),
        host_routing: Some(Box::new((*api).clone())),
        locale: Some(Box::new(move || locale.read().unwrap_or_else(|error| error.into_inner()).clone())),
    });
    api
}

pub fn get_client_api() -> Result<Arc<dyn KimiWebApi>, String> {
    get_kimi_web_api()
}

pub fn get_device_api(host_id: Option<&str>) -> Result<Arc<dyn KimiWebApi>, String> {
    deps_get_device_api(host_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::client::deps::HostRoutingControls;
    use serde_json::Value;

    struct Api;
    impl KimiWebApi for Api {
        fn call(&self, _: &str, _: &Value) -> Result<Value, String> {
            Ok(Value::Null)
        }
    }

    #[core::prelude::v1::test]
    fn initializes_gets_and_resets_client_api() {
        reset_client_api();
        assert!(get_client_api().is_err());
        let api: Arc<dyn KimiWebApi> = Arc::new(Api);
        let api_for_routing = api.clone();
        struct Routing(Arc<dyn KimiWebApi>);
        impl HostRoutingControls for Routing {
            fn device_api(&self, host_id: Option<&str>) -> Option<Arc<dyn KimiWebApi>> {
                (host_id == Some("h1")).then(|| self.0.clone())
            }
        }
        let api_for_deps = api.clone();
        init_client_api(KimiClientDeps {
            api: Box::new(move || Ok(api_for_deps.clone())),
            t: Box::new(|key, _| key.to_string()),
            host_routing: Some(Box::new(Routing(api_for_routing))),
            locale: None,
        });
        assert!(get_client_api().is_ok());
        assert!(get_device_api(None).is_ok());
        assert!(get_device_api(Some("h1")).is_ok());
        assert!(get_device_api(Some("h2")).is_err());
        reset_client_api();
        assert!(get_client_api().is_err());
    }
}
