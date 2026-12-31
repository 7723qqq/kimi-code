//! Port of `packages/app-client/src/testing/fakeKimiWebApi.ts` (209 lines).
//!
//! The TS fake is one `KimiWebApi` object literal behind a `Proxy`: a scripted
//! partial wins per key, every other key falls back to the empty daemon. The
//! Rust `KimiWebApi` is a single `call(method, params)` trait, so the scripted
//! object becomes a method -> response override map and the daemon object
//! becomes [`daemon_response`], the method -> default response table. `get` /
//! `has` map to `call` / `has_method`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::collections::HashMap;

use crate::packages::app_client::src::client::deps::{
    HostRoutingControls, KimiWebApi,
};
use crate::packages::app_client::src::stores::connection::EventConnection;
use crate::packages::app_core::src::api::types::TaskCommandResult;

pub const TS_SOURCE: &str = "packages/app-client/src/testing/fakeKimiWebApi.ts";
pub const TS_LINES: usize = 209;

pub const TS_FUNCTIONS: &[&str] = &["createFakeKimiWebApi"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("createFakeKimiWebApi", "function"),
];

pub const FAKE_HOME: &str = "/home/user";

/// Error code carried by an unscripted task command. The TS connection throws;
/// `EventConnection` answers with a result, so the thrown message rides along.
pub const UNSCRIPTED_CODE: f64 = -1.0;

/// `{ connected: true, open: true, stale: false }` from the idle connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionHealth {
    pub connected: bool,
    pub open: bool,
    pub stale: bool,
}

impl Default for ConnectionHealth {
    fn default() -> Self {
        Self { connected: true, open: true, stale: false }
    }
}

impl ConnectionHealth {
    pub fn to_json(self) -> Value {
        json!({ "connected": self.connected, "open": self.open, "stale": self.stale })
    }
}

fn not_scripted(method: &str) -> String {
    format!("fake KimiWebApi: {method} is not scripted")
}

/// `importSessions(ids)`: every id succeeds, in input order.
pub fn import_sessions_result(params: &Value) -> Value {
    let ids = params
        .as_array()
        .and_then(|args| args.first())
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    json!({
        "results": ids.iter().map(|id| json!({ "id": id, "ok": true })).collect::<Vec<_>>(),
        "succeeded": ids.len(),
        "failed": 0,
    })
}

/// The `emptyDaemon()` defaults, keyed by the method names the app calls.
/// Methods absent from this table are unscripted and reject in `call`.
pub fn daemon_response(method: &str, params: &Value) -> Option<Value> {
    Some(match method {
        "dispose" => Value::Null,
        "getHealth" => json!({ "status": "ok", "uptimeSec": 0 }),
        "getMeta" => json!({
            "protocolVersion": "",
            "serverVersion": "",
            "serverId": "fake-daemon",
            "startedAt": "",
            "homeDir": FAKE_HOME,
            "capabilities": {},
            "openInApps": [],
            "dangerousBypassAuth": false,
            "experimentalFlags": {},
            "backend": "v2",
            "webTitle": "",
        }),
        "getRemoteControlStatus" => json!({ "enabled": false, "state": "off" }),
        "listRemoteControlDevices" => json!({ "devices": [] }),
        "listSessions" | "listSessionIds" => json!({
            "items": [],
            "hasMore": false,
            "nextPageToken": Value::Null,
            "total": 0,
        }),
        "listSessionGroups" => json!({
            "groups": [],
            "hasMore": false,
            "nextPageToken": Value::Null,
            "total": 0,
        }),
        "getSessionWarnings" => json!([]),
        "listSkills" | "listSkillsForWorkspace" => json!([]),
        "listCapabilities" => json!([]),
        "listPlugins" => json!([]),
        "listPluginMarketplace" => json!([]),
        "getMcpAuthStatuses" | "inspectMcpAuthStatuses" => json!([]),
        "connectEvents" => json!({ "health": ConnectionHealth::default().to_json() }),
        "listWorkspaces" => json!([]),
        "listImportableSessions" => json!({ "total": 0, "groups": [] }),
        "getSessionImportHint" => json!({ "clientKinds": [] }),
        "importSessions" => import_sessions_result(params),
        "getWorkspaceTrust" => json!({ "trusted": true }),
        "listWorktrees" => json!({ "items": [] }),
        "listHosts" => json!([]),
        "listHostSshConfig" => json!({
            "configPath": format!("{FAKE_HOME}/.ssh/config"),
            "exists": false,
            "hosts": [],
        }),
        "getFsHome" => json!({ "home": FAKE_HOME, "recentRoots": [] }),
        "listModels" | "listProviders" | "listCatalogProviders" => json!([]),
        "getConfig" => json!({ "providers": {} }),
        "getAuth" => json!({
            "modelsReady": false,
            "providersCount": 0,
            "managedProvider": Value::Null,
        }),
        "getOAuthRegion" | "getClientConfig" => Value::Null,
        "getUiPreferences" => json!({ "revision": 0, "values": {} }),
        _ => return None,
    })
}

/// `connectEvents()`'s `KimiEventConnection`: every subscription is a no-op,
/// task commands are unscripted, and health reports a live connection.
#[derive(Clone, Debug, Default)]
pub struct IdleEventConnection;

/// `idleEventConnection()`.
pub fn idle_event_connection() -> IdleEventConnection {
    IdleEventConnection
}

impl IdleEventConnection {
    pub fn new() -> Self {
        Self
    }

    pub fn subscribe_conversation(&self, _session_id: &str, _agent_id: &str) {}

    pub fn unsubscribe_conversation(&self, _session_id: &str, _agent_ids: &[String]) {}

    pub fn watch_task_output(&self, _session_id: &str, _agent_id: &str, _task_id: &str) {}

    pub fn unwatch_task_output(&self, _session_id: &str, _agent_id: &str, _task_id: &str) {}

    pub fn health(&self) -> ConnectionHealth {
        ConnectionHealth::default()
    }

    pub fn reconnect(&self) {}

    pub fn close(&self) {}
}

impl EventConnection for IdleEventConnection {
    fn stop_task(&self, _session_id: &str, _agent_id: &str, _task_id: &str) -> TaskCommandResult {
        TaskCommandResult { code: UNSCRIPTED_CODE, msg: not_scripted("connectEvents().stopTask") }
    }

    fn background_task(&self, _session_id: &str, _agent_id: &str, _task_id: &str) -> TaskCommandResult {
        TaskCommandResult { code: UNSCRIPTED_CODE, msg: not_scripted("connectEvents().backgroundTask") }
    }
}

/// A scripted override: a fixed response, or a handler evaluated with the call
/// params (the TS scripted object may hold plain values or functions).
#[derive(Clone)]
pub enum ScriptedResponse {
    Value(Value),
    Handler(Arc<dyn Fn(&Value) -> Result<Value, String> + Send + Sync>),
}

impl ScriptedResponse {
    pub fn resolve(&self, params: &Value) -> Result<Value, String> {
        match self {
            ScriptedResponse::Value(value) => Ok(value.clone()),
            ScriptedResponse::Handler(handler) => handler(params),
        }
    }
}

/// `createFakeKimiWebApi(scripted = {})`: scripted entries answer first, the
/// daemon defaults answer everything else.
pub struct FakeKimiWebApi {
    scripted: HashMap<String, ScriptedResponse>,
    device_api: Option<Arc<dyn KimiWebApi>>,
}

fn scripted_map(scripted: Value) -> HashMap<String, ScriptedResponse> {
    match scripted {
        Value::Object(map) => map
            .into_iter()
            .map(|(method, value)| (method, ScriptedResponse::Value(value)))
            .collect(),
        _ => HashMap::new(),
    }
}

impl FakeKimiWebApi {
    pub fn new(scripted: HashMap<String, ScriptedResponse>) -> Self {
        Self { scripted, device_api: None }
    }

    /// Scripts the `deviceApi` half of `Partial<KimiWebApi & HostRoutingControls>`.
    pub fn with_device_api(mut self, api: Arc<dyn KimiWebApi>) -> Self {
        self.device_api = Some(api);
        self
    }

    pub fn script_value(&mut self, method: &str, value: Value) {
        self.scripted.insert(method.to_string(), ScriptedResponse::Value(value));
    }

    pub fn script_handler(
        &mut self,
        method: &str,
        handler: impl Fn(&Value) -> Result<Value, String> + Send + Sync + 'static,
    ) {
        self.scripted.insert(method.to_string(), ScriptedResponse::Handler(Arc::new(handler)));
    }

    /// `has: key in target || key in daemon`.
    pub fn has_method(&self, method: &str) -> bool {
        self.scripted.contains_key(method) || daemon_response(method, &Value::Null).is_some()
    }

    pub fn event_connection(&self) -> IdleEventConnection {
        idle_event_connection()
    }
}

impl KimiWebApi for FakeKimiWebApi {
    fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
        if let Some(scripted) = self.scripted.get(method) {
            return scripted.resolve(params);
        }
        daemon_response(method, params).ok_or_else(|| not_scripted(method))
    }
}

impl HostRoutingControls for FakeKimiWebApi {
    fn device_api(&self, _host_id: Option<&str>) -> Option<Arc<dyn KimiWebApi>> {
        self.device_api.clone()
    }
}

/// `createFakeKimiWebApi(scripted = {})` from an object of method -> response.
pub fn create_fake_kimi_web_api(scripted: Value) -> FakeKimiWebApi {
    FakeKimiWebApi::new(scripted_map(scripted))
}

fn empty_daemon() -> FakeKimiWebApi {
    FakeKimiWebApi::new(HashMap::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::client::deps::{HostRoutingControls, KimiWebApi};
    use crate::packages::app_client::src::stores::connection::EventConnection;

    #[core::prelude::v1::test]
    fn scripted_methods_win_over_daemon_defaults() {
        let api = create_fake_kimi_web_api(json!({ "getHealth": { "status": "degraded", "uptimeSec": 5 } }));
        assert_eq!(api.call("getHealth", &json!([])).unwrap(), json!({ "status": "degraded", "uptimeSec": 5 }));
        let meta = api.call("getMeta", &json!([])).unwrap();
        assert_eq!(meta["serverId"], json!("fake-daemon"));
        assert_eq!(meta["homeDir"], json!(FAKE_HOME));
        assert_eq!(meta["backend"], json!("v2"));
    }

    #[core::prelude::v1::test]
    fn unscripted_methods_reject_with_the_method_path() {
        let api = create_fake_kimi_web_api(Value::Null);
        assert_eq!(api.call("submitPrompt", &json!([])).unwrap_err(), "fake KimiWebApi: submitPrompt is not scripted");
        assert_eq!(api.call("createSession", &json!([])).unwrap_err(), "fake KimiWebApi: createSession is not scripted");
        assert_eq!(api.call("beginMcpAuth", &json!([])).unwrap_err(), "fake KimiWebApi: beginMcpAuth is not scripted");
        assert!(api.call("listSessions", &json!([])).is_ok());
    }

    #[core::prelude::v1::test]
    fn has_method_mirrors_the_proxy_has_trap() {
        let api = create_fake_kimi_web_api(json!({ "customMethod": 1 }));
        assert!(api.has_method("customMethod"));
        assert!(api.has_method("getHealth"));
        assert!(!api.has_method("submitPrompt"));
        assert_eq!(api.call("customMethod", &json!([])).unwrap(), json!(1));
    }

    #[core::prelude::v1::test]
    fn handlers_resolve_with_the_call_params() {
        let mut api = create_fake_kimi_web_api(Value::Null);
        api.script_handler("echo", |params| Ok(params.clone()));
        assert_eq!(api.call("echo", &json!(["x", 2])).unwrap(), json!(["x", 2]));
    }

    #[core::prelude::v1::test]
    fn daemon_lists_and_metadata_are_empty() {
        let api = create_fake_kimi_web_api(Value::Null);
        assert_eq!(
            api.call("listSessions", &json!([])).unwrap(),
            json!({ "items": [], "hasMore": false, "nextPageToken": null, "total": 0 })
        );
        assert_eq!(api.call("listSessionIds", &json!([])).unwrap()["items"], json!([]));
        assert_eq!(api.call("listSessionGroups", &json!([])).unwrap()["groups"], json!([]));
        assert_eq!(api.call("getRemoteControlStatus", &json!([])).unwrap(), json!({ "enabled": false, "state": "off" }));
        assert_eq!(api.call("listRemoteControlDevices", &json!([])).unwrap(), json!({ "devices": [] }));
        assert_eq!(api.call("getSessionWarnings", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("listSkills", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("listSkillsForWorkspace", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("listCapabilities", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("listPlugins", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("listPluginMarketplace", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("getMcpAuthStatuses", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("inspectMcpAuthStatuses", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("listWorkspaces", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("listImportableSessions", &json!([])).unwrap(), json!({ "total": 0, "groups": [] }));
        assert_eq!(api.call("getSessionImportHint", &json!([])).unwrap(), json!({ "clientKinds": [] }));
        assert_eq!(api.call("getWorkspaceTrust", &json!([])).unwrap(), json!({ "trusted": true }));
        assert_eq!(api.call("listWorktrees", &json!([])).unwrap(), json!({ "items": [] }));
        assert_eq!(api.call("listHosts", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("listModels", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("listProviders", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("listCatalogProviders", &json!([])).unwrap(), json!([]));
        assert_eq!(api.call("dispose", &json!([])).unwrap(), Value::Null);
    }

    #[core::prelude::v1::test]
    fn host_files_and_config_defaults_use_the_fake_home() {
        let api = create_fake_kimi_web_api(Value::Null);
        assert_eq!(
            api.call("listHostSshConfig", &json!([])).unwrap(),
            json!({ "configPath": "/home/user/.ssh/config", "exists": false, "hosts": [] })
        );
        assert_eq!(api.call("getFsHome", &json!([])).unwrap(), json!({ "home": "/home/user", "recentRoots": [] }));
        assert_eq!(api.call("getConfig", &json!([])).unwrap(), json!({ "providers": {} }));
        assert_eq!(
            api.call("getAuth", &json!([])).unwrap(),
            json!({ "modelsReady": false, "providersCount": 0, "managedProvider": null })
        );
        assert_eq!(api.call("getUiPreferences", &json!([])).unwrap(), json!({ "revision": 0, "values": {} }));
        assert_eq!(api.call("getOAuthRegion", &json!([])).unwrap(), Value::Null);
        assert_eq!(api.call("getClientConfig", &json!([])).unwrap(), Value::Null);
    }

    #[core::prelude::v1::test]
    fn import_sessions_succeeds_every_id() {
        let api = create_fake_kimi_web_api(Value::Null);
        let result = api.call("importSessions", &json!([["a", "b"]])).unwrap();
        assert_eq!(result["succeeded"], json!(2));
        assert_eq!(result["failed"], json!(0));
        assert_eq!(result["results"], json!([{ "id": "a", "ok": true }, { "id": "b", "ok": true }]));
        assert_eq!(
            api.call("importSessions", &json!([[]])).unwrap(),
            json!({ "results": [], "succeeded": 0, "failed": 0 })
        );
    }

    #[core::prelude::v1::test]
    fn idle_event_connection_reports_live_and_unscripted_tasks() {
        let connection = idle_event_connection();
        assert_eq!(connection.health().to_json(), json!({ "connected": true, "open": true, "stale": false }));
        assert_eq!(
            EventConnection::stop_task(&connection, "s", "main", "t"),
            TaskCommandResult { code: UNSCRIPTED_CODE, msg: "fake KimiWebApi: connectEvents().stopTask is not scripted".into() }
        );
        assert_eq!(
            EventConnection::background_task(&connection, "s", "main", "t"),
            TaskCommandResult { code: UNSCRIPTED_CODE, msg: "fake KimiWebApi: connectEvents().backgroundTask is not scripted".into() }
        );
        connection.subscribe_conversation("s", "main");
        connection.unsubscribe_conversation("s", &["main".to_string()]);
        connection.watch_task_output("s", "main", "t");
        connection.unwatch_task_output("s", "main", "t");
        connection.reconnect();
        connection.close();
        assert_eq!(
            api_event_connection_health(),
            json!({ "health": { "connected": true, "open": true, "stale": false } })
        );
    }

    fn api_event_connection_health() -> Value {
        create_fake_kimi_web_api(Value::Null).call("connectEvents", &json!([])).unwrap()
    }

    #[core::prelude::v1::test]
    fn routing_controls_hand_back_the_scripted_device_api() {
        let api: Arc<dyn KimiWebApi> = Arc::new(create_fake_kimi_web_api(Value::Null));
        let routing = create_fake_kimi_web_api(Value::Null).with_device_api(api);
        assert!(routing.device_api(Some("h1")).is_some());
        assert!(routing.device_api(None).is_some());
        let plain = create_fake_kimi_web_api(Value::Null);
        assert!(plain.device_api(Some("h1")).is_none());
    }
}
