//! Port of `packages/app-client/src/client/deps.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;
use std::sync::{Arc, Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-client/src/client/deps.ts";
pub const TS_LINES: usize = 57;

pub trait KimiWebApi: Send + Sync {
    fn call(&self, method: &str, params: &Value) -> Result<Value, String>;
}

pub trait HostRoutingControls {
    fn device_api(&self, host_id: Option<&str>) -> Option<Arc<dyn KimiWebApi>>;
}

pub struct KimiClientDeps {
    pub api: Box<dyn Fn() -> Result<Arc<dyn KimiWebApi>, String> + Send + Sync>,
    pub t: Box<dyn Fn(&str, Option<&Value>) -> String + Send + Sync>,
    pub host_routing: Option<Box<dyn HostRoutingControls + Send + Sync>>,
}

fn deps_cell() -> &'static Mutex<Option<KimiClientDeps>> {
    static CELL: OnceLock<Mutex<Option<KimiClientDeps>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

type ResetHook = Box<dyn Fn() + Send + Sync>;

fn reset_hooks() -> &'static Mutex<Vec<ResetHook>> {
    static HOOKS: OnceLock<Mutex<Vec<ResetHook>>> = OnceLock::new();
    HOOKS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn register_observation_scope_reset_hook(hook: impl Fn() + Send + Sync + 'static) {
    reset_hooks().lock().unwrap().push(Box::new(hook));
}

pub fn reset_observation_scopes() {
    for hook in reset_hooks().lock().unwrap().iter() {
        hook();
    }
}

pub fn set_kimi_client_deps(deps: KimiClientDeps) {
    reset_observation_scopes();
    *deps_cell().lock().unwrap() = Some(deps);
}

pub fn reset_kimi_client_deps() {
    reset_observation_scopes();
    *deps_cell().lock().unwrap() = None;
}

pub fn get_kimi_web_api() -> Result<Arc<dyn KimiWebApi>, String> {
    let cell = deps_cell().lock().unwrap();
    match cell.as_ref() {
        Some(deps) => (deps.api)(),
        None => Err("[@moonshot-ai/app-client] client deps not installed — call setKimiClientDeps() at app bootstrap".to_string()),
    }
}

pub fn get_device_api(host_id: Option<&str>) -> Result<Arc<dyn KimiWebApi>, String> {
    let routed = {
        let cell = deps_cell().lock().unwrap();
        cell.as_ref().and_then(|deps| deps.host_routing.as_ref().and_then(|routing| routing.device_api(host_id)))
    };
    if let Some(api) = routed {
        return Ok(api);
    }
    if host_id.is_none() {
        return get_kimi_web_api();
    }
    Err(format!("SSH host \"{}\" is unavailable without host routing", host_id.unwrap_or("")))
}

pub fn t(key: &str, params: Option<&Value>) -> String {
    let cell = deps_cell().lock().unwrap();
    match cell.as_ref() {
        Some(deps) => (deps.t)(key, params),
        None => key.to_string(),
    }
}

pub fn setKimiClientDeps(deps: KimiClientDeps) { set_kimi_client_deps(deps); }
pub fn resetKimiClientDeps() { reset_kimi_client_deps(); }
pub fn getKimiWebApi() -> Result<Arc<dyn KimiWebApi>, String> { get_kimi_web_api() }
pub fn getDeviceApi(host_id: Option<&str>) -> Result<Arc<dyn KimiWebApi>, String> { get_device_api(host_id) }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Api;
    impl KimiWebApi for Api {
        fn call(&self, _: &str, _: &Value) -> Result<Value, String> { Ok(json!({"ok": true})) }
    }

    #[core::prelude::v1::test]
    fn installs_resets_and_routes_device_api() {
        reset_kimi_client_deps();
        assert!(get_kimi_web_api().is_err());
        assert_eq!(t("some.key", None), "some.key");
        let reset_calls = Arc::new(Mutex::new(0usize));
        let rc = reset_calls.clone();
        register_observation_scope_reset_hook(move || *rc.lock().unwrap() += 1);
        struct Routing(Arc<dyn KimiWebApi>);
        impl HostRoutingControls for Routing {
            fn device_api(&self, host_id: Option<&str>) -> Option<Arc<dyn KimiWebApi>> {
                if host_id == Some("h1") { Some(self.0.clone()) } else { None }
            }
        }
        let shared: Arc<dyn KimiWebApi> = Arc::new(Api);
        let shared2 = shared.clone();
        set_kimi_client_deps(KimiClientDeps {
            api: Box::new(move || Ok(shared2.clone())),
            t: Box::new(|key, params| format!("{key}:{}", params.and_then(|p| p.get("n")).map(Value::to_string).unwrap_or_default())),
            host_routing: Some(Box::new(Routing(shared))),
        });
        assert!(get_kimi_web_api().is_ok());
        assert!(get_device_api(Some("h1")).is_ok());
        assert!(get_device_api(Some("h2")).is_err());
        assert!(get_device_api(None).is_ok());
        assert_eq!(t("k", Some(&json!({"n": 2}))), "k:2");
        reset_kimi_client_deps();
        assert!(*reset_calls.lock().unwrap() >= 2);
    }
}