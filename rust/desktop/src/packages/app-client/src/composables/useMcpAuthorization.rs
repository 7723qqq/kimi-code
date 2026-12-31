//! Port of `packages/app-client/src/composables/useMcpAuthorization.ts`.
//!
//! The TS module drives a browser popup and the daemon MCP auth API through a
//! module-level reactive state map. Rust keeps the same state machine over an
//! injectable API and popup, so flow sharing, opened-flow bookkeeping and the
//! refresh generation are testable.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useMcpAuthorization.ts";
pub const TS_LINES: usize = 494;

pub const TS_FUNCTIONS: &[&str] = &["useMcpAuthorization", "__resetMcpAuthorizationForTests"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("McpAuthorizationTarget", "interface"),
    ("McpAuthorizationPhase", "type"),
    ("McpAuthorizationViewState", "interface"),
    ("useMcpAuthorization", "function"),
];

pub const AUTHORIZATION_TIMEOUT_MS: u64 = 900_000;

pub const MCP_AUTH_PHASES: &[&str] = &["idle", "starting", "waiting", "cancelling", "resetting"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpAuthorizationTarget {
    pub pluginId: String,
    pub serverName: String,
    pub runtimeName: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct McpAuthorizationViewState {
    pub status: Option<String>,
    pub phase: String,
    pub flowId: Option<String>,
    pub authorizationUrl: Option<String>,
    pub error: Option<String>,
    pub discoveryError: Option<String>,
    pub openBlocked: Option<bool>,
    pub cancelled: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActiveFlow {
    pub flowId: String,
    pub authorizationUrl: String,
    pub targets: BTreeMap<String, McpAuthorizationTarget>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BeginAuthResult {
    pub status: String,
    pub flowId: String,
    pub authorizationUrl: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct McpServerInfo {
    pub name: String,
    pub runtimeName: String,
    pub enabled: bool,
    pub transport: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct McpAuthStatus {
    pub name: String,
    pub authStatus: String,
}

pub trait McpAuthorizationApi {
    fn begin_mcp_auth(&mut self, plugin_id: &str, server_name: &str) -> Result<BeginAuthResult, String>;
    fn complete_mcp_auth(&mut self, flow_id: &str, timeout_ms: u64) -> Result<(), String>;
    fn cancel_mcp_auth(&mut self, flow_id: &str) -> Result<(), String>;
    fn reset_mcp_auth(&mut self, plugin_id: &str, server_name: &str) -> Result<(), String>;
    fn get_mcp_auth_statuses(&mut self) -> Result<Vec<McpAuthStatus>, String>;
    fn inspect_mcp_auth_statuses(&mut self, plugin_id: &str, servers: &[String]) -> Result<Vec<McpAuthStatus>, String>;
    fn get_plugin_mcp_servers(&mut self, plugin_id: &str) -> Result<Vec<McpServerInfo>, String>;
}

#[derive(Default)]
pub struct DesktopMcpAuthorizationApi;

fn mcp_api_call(method: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
    crate::packages::app_client::src::client::deps::get_kimi_web_api()?.call(method, &params)
}

fn mcp_statuses(value: &serde_json::Value) -> Result<Vec<McpAuthStatus>, String> {
    value.as_array().ok_or("MCP auth statuses must be an array")?.iter().map(|status| Ok(McpAuthStatus {
        name: status.get("name").and_then(serde_json::Value::as_str).ok_or("MCP status requires name")?.into(),
        authStatus: status.get("authStatus").and_then(serde_json::Value::as_str).ok_or("MCP status requires authStatus")?.into(),
    })).collect()
}

impl McpAuthorizationApi for DesktopMcpAuthorizationApi {
    fn begin_mcp_auth(&mut self, plugin_id: &str, server_name: &str) -> Result<BeginAuthResult, String> {
        let data = mcp_api_call("beginMcpAuth", serde_json::json!([{ "source": "plugin", "pluginId": plugin_id, "serverName": server_name }]))?;
        Ok(BeginAuthResult { status: data.get("status").and_then(serde_json::Value::as_str).ok_or("beginMcpAuth: missing status")?.into(),
            flowId: data.get("flowId").and_then(serde_json::Value::as_str).unwrap_or("").into(),
            authorizationUrl: data.get("authorizationUrl").and_then(serde_json::Value::as_str).unwrap_or("").into() })
    }
    fn complete_mcp_auth(&mut self, flow_id: &str, timeout_ms: u64) -> Result<(), String> {
        mcp_api_call("completeMcpAuth", serde_json::json!([{ "flowId": flow_id, "timeoutMs": timeout_ms }])).map(|_| ())
    }
    fn cancel_mcp_auth(&mut self, flow_id: &str) -> Result<(), String> { mcp_api_call("cancelMcpAuth", serde_json::json!([flow_id])).map(|_| ()) }
    fn reset_mcp_auth(&mut self, plugin_id: &str, server_name: &str) -> Result<(), String> {
        mcp_api_call("resetMcpAuth", serde_json::json!([{ "source": "plugin", "pluginId": plugin_id, "serverName": server_name }])).map(|_| ())
    }
    fn get_mcp_auth_statuses(&mut self) -> Result<Vec<McpAuthStatus>, String> { mcp_statuses(&mcp_api_call("getMcpAuthStatuses", serde_json::json!([]))?) }
    fn inspect_mcp_auth_statuses(&mut self, plugin_id: &str, servers: &[String]) -> Result<Vec<McpAuthStatus>, String> {
        let targets: Vec<_> = servers.iter().map(|server| serde_json::json!({ "source": "plugin", "pluginId": plugin_id, "serverName": server })).collect();
        mcp_statuses(&mcp_api_call("inspectMcpAuthStatuses", serde_json::json!([targets]))?)
    }
    fn get_plugin_mcp_servers(&mut self, plugin_id: &str) -> Result<Vec<McpServerInfo>, String> {
        use serde_json::Value;
        let data = mcp_api_call("getPluginInfo", serde_json::json!([plugin_id]))?;
        data.get("mcpServers").and_then(Value::as_array).ok_or("getPluginInfo: missing mcpServers")?.iter().map(|server| Ok(McpServerInfo {
            name: server.get("name").and_then(Value::as_str).ok_or("MCP server requires name")?.into(),
            runtimeName: server.get("runtimeName").and_then(Value::as_str).ok_or("MCP server requires runtimeName")?.into(),
            enabled: server.get("enabled").and_then(Value::as_bool).ok_or("MCP server requires enabled")?,
            transport: server.get("transport").and_then(Value::as_str).ok_or("MCP server requires transport")?.into(),
        })).collect()
    }
}

fn error_message(error: &str) -> String {
    error.to_string()
}

pub fn prepare_authorization_popup(
    has_desktop_open_external: bool,
    open_popup: impl FnOnce() -> Result<bool, ()>,
) -> Option<bool> {
    if has_desktop_open_external {
        return None;
    }
    match open_popup() {
        Ok(opened) => Some(opened),
        Err(()) => Some(false),
    }
}

pub fn use_mcp_authorization() -> McpAuthorization {
    McpAuthorization::new()
}

/// The window surface used to open the authorization URL.
pub trait AuthorizationPopup {
    /// `None` means the desktop bridge is used; `Some(Ok(()))` a popup; `Err` blocked.
    fn open(&mut self, url: &str) -> Result<(), ()>;
    fn close(&mut self);
}

pub struct McpAuthorization {
    states: BTreeMap<String, McpAuthorizationViewState>,
    active_flows: HashMap<String, ActiveFlow>,
    opened_flow_ids: std::collections::HashSet<String>,
    opened_runtime_flow_ids: HashMap<String, String>,
    refresh_generation: u64,
    operations: HashMap<String, String>,
}

impl Default for McpAuthorization {
    fn default() -> Self {
        Self::new()
    }
}

impl McpAuthorization {
    pub fn new() -> Self {
        Self {
            states: BTreeMap::new(),
            active_flows: HashMap::new(),
            opened_flow_ids: std::collections::HashSet::new(),
            opened_runtime_flow_ids: HashMap::new(),
            refresh_generation: 0,
            operations: HashMap::new(),
        }
    }

    pub fn states(&self) -> &BTreeMap<String, McpAuthorizationViewState> {
        &self.states
    }

    pub fn state(&self, key: &str) -> Option<&McpAuthorizationViewState> {
        self.states.get(key)
    }

    fn update_state(&mut self, key: &str, apply: impl FnOnce(&mut McpAuthorizationViewState)) {
        let entry = self.states.entry(key.to_string()).or_default();
        apply(entry);
    }

    pub fn flow_for_runtime(&self, runtime_name: &str) -> Option<&ActiveFlow> {
        self.active_flows.values().find(|flow| flow.targets.contains_key(runtime_name))
    }

    pub fn mark_flow_opened(&mut self, runtime_name: &str, flow_id: &str) {
        self.opened_flow_ids.insert(flow_id.to_string());
        self.opened_runtime_flow_ids.insert(runtime_name.to_string(), flow_id.to_string());
    }

    pub fn clear_opened_flow(&mut self, runtime_name: &str, flow_id: &str) {
        self.opened_flow_ids.remove(flow_id);
        if self.opened_runtime_flow_ids.get(runtime_name).map(String::as_str) == Some(flow_id) {
            self.opened_runtime_flow_ids.remove(runtime_name);
        }
    }

    pub fn clear_opened_runtime(&mut self, runtime_name: &str) {
        if let Some(flow_id) = self.opened_runtime_flow_ids.get(runtime_name).cloned() {
            self.clear_opened_flow(runtime_name, &flow_id);
        }
    }

    /// `inspectPluginAuthorization`: offline statuses are replaced by live
    /// inspections for enabled non-stdio servers, with two special cases:
    /// `not-applicable` keeps an offline `oauth-required`, and a missing or
    /// `unavailable` inspection falls back to the offline status.
    pub fn inspect_plugin_authorization(api: &mut dyn McpAuthorizationApi, plugin_id: &str) -> Result<(Vec<McpServerInfo>, Vec<McpAuthStatus>), String> {
        let capabilities = api.get_plugin_mcp_servers(plugin_id)?;
        let offline_statuses = api.get_mcp_auth_statuses()?;
        let remote: Vec<&McpServerInfo> = capabilities.iter().filter(|item| item.enabled && item.transport != "stdio").collect();
        if remote.is_empty() {
            return Ok((capabilities, offline_statuses));
        }
        let names: Vec<String> = remote.iter().map(|item| item.name.clone()).collect();
        let inspections = api.inspect_mcp_auth_statuses(plugin_id, &names)?;
        let inspected_by_name: HashMap<&str, &str> = inspections.iter().map(|item| (item.name.as_str(), item.authStatus.as_str())).collect();
        let offline_by_name: HashMap<&str, &str> = offline_statuses.iter().map(|item| (item.name.as_str(), item.authStatus.as_str())).collect();
        let statuses: Vec<McpAuthStatus> = capabilities
            .iter()
            .map(|item| {
                let inspected = inspected_by_name.get(item.runtimeName.as_str()).copied();
                let offline = offline_by_name.get(item.runtimeName.as_str()).copied();
                if inspected == Some("not-applicable") && offline == Some("oauth-required") {
                    return McpAuthStatus { name: item.runtimeName.clone(), authStatus: "oauth-required".to_string() };
                }
                let authStatus = match inspected {
                    None | Some("unavailable") => offline.unwrap_or("unavailable").to_string(),
                    Some(value) => value.to_string(),
                };
                McpAuthStatus { name: item.runtimeName.clone(), authStatus }
            })
            .collect();
        Ok((capabilities, statuses))
    }

    /// `refresh`: a later refresh supersedes an earlier in-flight one; the
    /// generation also clears discovery errors before merging statuses.
    pub fn refresh(&mut self, api: &mut dyn McpAuthorizationApi, plugin_id: Option<&str>) -> Result<(), String> {
        self.refresh_generation += 1;
        let generation = self.refresh_generation;
        let statuses = match plugin_id {
            None => api.get_mcp_auth_statuses()?,
            Some(plugin_id) => Self::inspect_plugin_authorization(api, plugin_id)?.1,
        };
        if generation != self.refresh_generation {
            return Ok(());
        }
        let keys: Vec<String> = self.states.keys().cloned().collect();
        for key in keys {
            self.update_state(&key, |state| state.discoveryError = None);
        }
        for item in statuses {
            let previous = self.states.get(&item.name).cloned().unwrap_or_default();
            let mut next = McpAuthorizationViewState {
                status: Some(item.authStatus.clone()),
                phase: if previous.phase.is_empty() { "idle".to_string() } else { previous.phase },
                ..previous
            };
            if item.authStatus == "oauth-authorized" {
                next.cancelled = None;
            }
            self.states.insert(item.name, next);
        }
        Ok(())
    }

    /// `openFlow`: the opened-flow set prevents double opens; a blocked open
    /// leaves the state waiting with `openBlocked`.
    pub fn open_flow(&mut self, target: &McpAuthorizationTarget, flow: &ActiveFlow, popup: &mut dyn AuthorizationPopup) {
        if self.opened_flow_ids.contains(&flow.flowId) {
            return;
        }
        self.mark_flow_opened(&target.runtimeName, &flow.flowId);
        let blocked = popup.open(&flow.authorizationUrl).is_err();
        if blocked && self.active_flows.get(&flow.flowId) == Some(flow) {
            self.update_state(&target.runtimeName, |state| {
                state.phase = "waiting".to_string();
                state.openBlocked = Some(true);
            });
        }
    }

    /// `performAuthorization` for the shared-flow branch: a second runtime
    /// joins an existing flow instead of starting another.
    pub fn join_shared_flow(&mut self, target: &McpAuthorizationTarget, shared: &ActiveFlow, popup: &mut dyn AuthorizationPopup) {
        let mut updated = shared.clone();
        updated.targets.insert(target.runtimeName.clone(), target.clone());
        self.active_flows.insert(updated.flowId.clone(), updated);
        self.update_state(&target.runtimeName, |state| {
            state.status = Some("oauth-required".to_string());
            state.phase = "waiting".to_string();
            state.flowId = Some(shared.flowId.clone());
            state.authorizationUrl = Some(shared.authorizationUrl.clone());
        });
        popup.close();
    }

    /// `authorize`: one operation per runtime; an existing flow or operation
    /// just closes the popup.
    pub fn authorize(
        &mut self,
        api: &mut dyn McpAuthorizationApi,
        target: &McpAuthorizationTarget,
        popup: &mut dyn AuthorizationPopup,
    ) {
        if self.flow_for_runtime(&target.runtimeName).is_some() || self.operations.contains_key(&target.runtimeName) {
            popup.close();
            return;
        }
        self.perform_authorization(api, target, popup);
    }

    fn perform_authorization(&mut self, api: &mut dyn McpAuthorizationApi, target: &McpAuthorizationTarget, popup: &mut dyn AuthorizationPopup) {
        self.update_state(&target.runtimeName, |state| {
            state.phase = "starting".to_string();
            state.error = None;
            state.openBlocked = None;
            state.cancelled = None;
        });
        let result = match api.begin_mcp_auth(&target.pluginId, &target.serverName) {
            Ok(result) => result,
            Err(message) => {
                popup.close();
                self.update_state(&target.runtimeName, |state| {
                    state.phase = "idle".to_string();
                    state.flowId = None;
                    state.authorizationUrl = None;
                    state.error = Some(message);
                    state.openBlocked = None;
                });
                return;
            }
        };
        if result.status == "already-authorized" {
            popup.close();
            self.update_state(&target.runtimeName, |state| {
                state.status = Some("oauth-authorized".to_string());
                state.phase = "idle".to_string();
                state.error = None;
                state.openBlocked = None;
                state.cancelled = None;
            });
            return;
        }
        if let Some(shared) = self.active_flows.get(&result.flowId).cloned() {
            self.join_shared_flow(target, &shared, popup);
            return;
        }
        let flow = ActiveFlow {
            flowId: result.flowId.clone(),
            authorizationUrl: result.authorizationUrl.clone(),
            targets: BTreeMap::from([(target.runtimeName.clone(), target.clone())]),
        };
        self.active_flows.insert(flow.flowId.clone(), flow.clone());
        self.update_state(&target.runtimeName, |state| {
            state.status = Some("oauth-required".to_string());
            state.phase = "waiting".to_string();
            state.flowId = Some(flow.flowId.clone());
            state.authorizationUrl = Some(flow.authorizationUrl.clone());
        });
        // TS starts `completeMcpAuth` (a promise) and opens the flow before it can
        // resolve. Here the call only registers the wait; `settle_completion`
        // applies the answer once the daemon replies.
        self.open_flow(target, &flow, popup);
        if let Err(message) = api.complete_mcp_auth(&flow.flowId, AUTHORIZATION_TIMEOUT_MS) {
            self.watch_completion_failed(&flow, &message, api);
        }
    }

    /// The `completeMcpAuth` promise settling later: success authorizes every
    /// target, failure records the error.
    pub fn settle_completion(&mut self, flow_id: &str, error: Option<&str>, api: &mut dyn McpAuthorizationApi) {
        let Some(flow) = self.active_flows.get(flow_id).cloned() else {
            return;
        };
        match error {
            None => self.watch_completion(&flow, api),
            Some(message) => self.watch_completion_failed(&flow, message, api),
        }
    }

    /// `watchCompletion` success: every target becomes authorized.
    pub fn watch_completion(&mut self, flow: &ActiveFlow, api: &mut dyn McpAuthorizationApi) {
        if self.active_flows.get(&flow.flowId) != Some(flow) {
            return;
        }
        self.active_flows.remove(&flow.flowId);
        for (runtime_name, target) in &flow.targets {
            self.clear_opened_flow(runtime_name, &flow.flowId);
            self.update_state(runtime_name, |state| {
                state.status = Some("oauth-authorized".to_string());
                state.phase = "idle".to_string();
                state.flowId = None;
                state.authorizationUrl = None;
                state.error = None;
                state.openBlocked = None;
                state.cancelled = None;
            });
            if let Some(plugin_state) = self.states.get_mut(&target.pluginId) {
                plugin_state.discoveryError = None;
            }
        }
        let _ = self.refresh(api, None);
    }

    fn watch_completion_failed(&mut self, flow: &ActiveFlow, message: &str, _api: &mut dyn McpAuthorizationApi) {
        if self.active_flows.get(&flow.flowId) != Some(flow) {
            return;
        }
        self.active_flows.remove(&flow.flowId);
        for runtime_name in flow.targets.keys() {
            self.clear_opened_flow(runtime_name, &flow.flowId);
            self.update_state(runtime_name, |state| {
                state.phase = "idle".to_string();
                state.flowId = None;
                state.authorizationUrl = None;
                state.error = Some(message.to_string());
                state.openBlocked = None;
                state.cancelled = None;
            });
        }
    }

    /// `cancel`: a multi-target flow only detaches this runtime; otherwise the
    /// daemon flow is cancelled and the controller aborted.
    pub fn cancel(&mut self, api: &mut dyn McpAuthorizationApi, runtime_name: &str) {
        let Some(flow) = self.flow_for_runtime(runtime_name).cloned() else {
            return;
        };
        self.update_state(runtime_name, |state| {
            state.phase = "cancelling".to_string();
            state.error = None;
            state.cancelled = None;
        });
        if flow.targets.len() > 1 {
            if let Some(active) = self.active_flows.get_mut(&flow.flowId) {
                active.targets.remove(runtime_name);
            }
            self.clear_opened_runtime(runtime_name);
            self.update_state(runtime_name, |state| {
                state.phase = "idle".to_string();
                state.flowId = None;
                state.authorizationUrl = None;
                state.error = None;
                state.openBlocked = None;
                state.cancelled = Some(true);
            });
            return;
        }
        if let Err(message) = api.cancel_mcp_auth(&flow.flowId) {
            if self.active_flows.get(&flow.flowId) == Some(&flow) {
                self.update_state(runtime_name, |state| {
                    state.phase = "waiting".to_string();
                    state.flowId = Some(flow.flowId.clone());
                    state.authorizationUrl = Some(flow.authorizationUrl.clone());
                    state.error = Some(message);
                });
            }
            return;
        }
        if let Some(current) = self.flow_for_runtime(runtime_name) {
            if current.flowId != flow.flowId {
                return;
            }
        }
        self.active_flows.remove(&flow.flowId);
        self.clear_opened_flow(runtime_name, &flow.flowId);
        self.update_state(runtime_name, |state| {
            state.phase = "idle".to_string();
            state.flowId = None;
            state.authorizationUrl = None;
            state.error = None;
            state.openBlocked = None;
            state.cancelled = Some(true);
        });
    }

    /// `reset`: clears the daemon auth record for the runtime and marks it
    /// cancelled; errors leave the message in the state.
    pub fn reset(&mut self, api: &mut dyn McpAuthorizationApi, target: &McpAuthorizationTarget) {
        self.update_state(&target.runtimeName, |state| {
            state.phase = "resetting".to_string();
            state.error = None;
            state.cancelled = None;
        });
        match api.reset_mcp_auth(&target.pluginId, &target.serverName) {
            Ok(()) => {
                self.clear_opened_runtime(&target.runtimeName);
                self.update_state(&target.runtimeName, |state| {
                    state.status = Some("oauth-required".to_string());
                    state.phase = "idle".to_string();
                    state.flowId = None;
                    state.authorizationUrl = None;
                    state.error = None;
                    state.openBlocked = None;
                    state.cancelled = Some(true);
                });
                let _ = self.refresh(api, Some(&target.pluginId));
            }
            Err(message) => {
                self.update_state(&target.runtimeName, |state| {
                    state.phase = "idle".to_string();
                    state.error = Some(message);
                });
            }
        }
    }

    /// `authorizePlugin`: authorize the first server that needs OAuth.
    pub fn authorize_plugin(&mut self, api: &mut dyn McpAuthorizationApi, plugin_id: &str, popup: &mut dyn AuthorizationPopup) {
        self.update_state(plugin_id, |state| {
            state.phase = "idle".to_string();
            state.discoveryError = None;
        });
        match Self::inspect_plugin_authorization(api, plugin_id) {
            Ok((capabilities, statuses)) => {
                let required: std::collections::HashSet<&str> = statuses
                    .iter()
                    .filter(|item| item.authStatus == "oauth-required" || item.authStatus == "oauth-expired")
                    .map(|item| item.name.as_str())
                    .collect();
                let Some(server) = capabilities.iter().find(|item| required.contains(item.runtimeName.as_str())) else {
                    return;
                };
                let target = McpAuthorizationTarget {
                    pluginId: plugin_id.to_string(),
                    serverName: server.name.clone(),
                    runtimeName: server.runtimeName.clone(),
                };
                self.authorize(api, &target, popup);
            }
            Err(message) => {
                self.update_state(plugin_id, |state| {
                    state.phase = "idle".to_string();
                    state.discoveryError = Some(message);
                });
            }
        }
    }

    pub fn reset_for_tests(&mut self) {
        self.refresh_generation += 1;
        self.operations.clear();
        self.active_flows.clear();
        self.opened_flow_ids.clear();
        self.opened_runtime_flow_ids.clear();
        self.states.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeApi {
        statuses: Vec<McpAuthStatus>,
        inspected: Vec<McpAuthStatus>,
        servers: Vec<McpServerInfo>,
        begin: Option<BeginAuthResult>,
        begin_error: Option<String>,
        cancel_error: Option<String>,
        reset_error: Option<String>,
        calls: Vec<String>,
    }

    impl McpAuthorizationApi for FakeApi {
        fn begin_mcp_auth(&mut self, plugin_id: &str, server_name: &str) -> Result<BeginAuthResult, String> {
            self.calls.push(format!("begin:{plugin_id}:{server_name}"));
            if let Some(error) = &self.begin_error {
                return Err(error.clone());
            }
            Ok(self.begin.clone().unwrap_or_default())
        }
        fn complete_mcp_auth(&mut self, flow_id: &str, timeout_ms: u64) -> Result<(), String> {
            self.calls.push(format!("complete:{flow_id}:{timeout_ms}"));
            Ok(())
        }
        fn cancel_mcp_auth(&mut self, flow_id: &str) -> Result<(), String> {
            self.calls.push(format!("cancel:{flow_id}"));
            match &self.cancel_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
        fn reset_mcp_auth(&mut self, plugin_id: &str, server_name: &str) -> Result<(), String> {
            self.calls.push(format!("reset:{plugin_id}:{server_name}"));
            match &self.reset_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
        fn get_mcp_auth_statuses(&mut self) -> Result<Vec<McpAuthStatus>, String> {
            Ok(self.statuses.clone())
        }
        fn inspect_mcp_auth_statuses(&mut self, _: &str, servers: &[String]) -> Result<Vec<McpAuthStatus>, String> {
            self.calls.push(format!("inspect:{}", servers.join(",")));
            Ok(self.inspected.clone())
        }
        fn get_plugin_mcp_servers(&mut self, _: &str) -> Result<Vec<McpServerInfo>, String> {
            Ok(self.servers.clone())
        }
    }

    #[derive(Default)]
    struct FakePopup {
        opened: Vec<String>,
        closed: usize,
        blocked: bool,
    }

    impl AuthorizationPopup for FakePopup {
        fn open(&mut self, url: &str) -> Result<(), ()> {
            if self.blocked {
                return Err(());
            }
            self.opened.push(url.to_string());
            Ok(())
        }
        fn close(&mut self) {
            self.closed += 1;
        }
    }

    fn target(runtime: &str) -> McpAuthorizationTarget {
        McpAuthorizationTarget { pluginId: "p1".into(), serverName: format!("{runtime}-srv"), runtimeName: runtime.into() }
    }

    fn live(server: &str, enabled: bool, transport: &str) -> McpServerInfo {
        McpServerInfo { name: format!("{server}-name"), runtimeName: server.into(), enabled, transport: transport.into() }
    }

    #[core::prelude::v1::test]
    fn inspects_plugin_statuses_with_offline_fallbacks() {
        let mut api = FakeApi {
            // r3 is disabled, so only r1 and r2 are inspected (stdio servers are skipped).
            servers: vec![live("r1", true, "http"), live("r2", true, "sse"), live("r3", false, "sse")],
            statuses: vec![
                McpAuthStatus { name: "r1".into(), authStatus: "oauth-required".into() },
                McpAuthStatus { name: "r2".into(), authStatus: "oauth-authorized".into() },
            ],
            inspected: vec![
                McpAuthStatus { name: "r1".into(), authStatus: "not-applicable".into() },
                McpAuthStatus { name: "r2".into(), authStatus: "unavailable".into() },
            ],
            ..Default::default()
        };
        let (_, statuses) = McpAuthorization::inspect_plugin_authorization(&mut api, "p1").unwrap();
        // r1: not-applicable + offline oauth-required keeps oauth-required.
        assert_eq!(statuses[0], McpAuthStatus { name: "r1".into(), authStatus: "oauth-required".into() });
        // r2: unavailable inspection falls back to the offline status.
        assert_eq!(statuses[1], McpAuthStatus { name: "r2".into(), authStatus: "oauth-authorized".into() });
        // r3: not inspected -> offline or unavailable.
        assert_eq!(statuses[2], McpAuthStatus { name: "r3".into(), authStatus: "unavailable".into() });
        assert!(api.calls.contains(&"inspect:r1-name,r2-name".to_string()));

        // No remote servers: offline statuses pass through untouched.
        let mut api = FakeApi { servers: vec![live("r1", true, "stdio")], ..Default::default() };
        let (_, statuses) = McpAuthorization::inspect_plugin_authorization(&mut api, "p1").unwrap();
        assert!(statuses.is_empty());
    }

    #[core::prelude::v1::test]
    fn refreshes_merging_previous_phase() {
        let mut api = FakeApi {
            statuses: vec![McpAuthStatus { name: "r1".into(), authStatus: "oauth-required".into() }],
            ..Default::default()
        };
        let mut auth = McpAuthorization::new();
        auth.refresh(&mut api, None).unwrap();
        assert_eq!(auth.state("r1").unwrap().phase, "idle");
        auth.update_state("r1", |state| {
            state.phase = "waiting".to_string();
            state.discoveryError = Some("old".to_string());
            state.cancelled = Some(true);
        });
        api.statuses = vec![McpAuthStatus { name: "r1".into(), authStatus: "oauth-authorized".into() }];
        auth.refresh(&mut api, None).unwrap();
        let state = auth.state("r1").unwrap();
        assert_eq!(state.phase, "waiting");
        assert_eq!(state.status.as_deref(), Some("oauth-authorized"));
        assert_eq!(state.cancelled, None, "authorized clears cancelled");
        assert_eq!(state.discoveryError, None);
    }

    #[core::prelude::v1::test]
    fn authorizes_shares_and_watches_completion() {
        let mut api = FakeApi {
            begin: Some(BeginAuthResult { status: "authorization-required".into(), flowId: "f1".into(), authorizationUrl: "https://auth".into() }),
            ..Default::default()
        };
        let mut auth = McpAuthorization::new();
        let mut popup = FakePopup::default();
        auth.authorize(&mut api, &target("r1"), &mut popup);
        assert_eq!(popup.opened, vec!["https://auth".to_string()]);
        assert_eq!(auth.state("r1").unwrap().phase, "waiting");
        assert_eq!(auth.state("r1").unwrap().flowId.as_deref(), Some("f1"));
        assert!(api.calls.iter().any(|call| call == &format!("complete:f1:{AUTHORIZATION_TIMEOUT_MS}")));

        // A second runtime joins the same flow.
        let mut popup2 = FakePopup::default();
        auth.authorize(&mut api, &target("r2"), &mut popup2);
        assert_eq!(popup2.closed, 1);
        assert_eq!(auth.state("r2").unwrap().flowId.as_deref(), Some("f1"));
        assert_eq!(auth.active_flows.get("f1").unwrap().targets.len(), 2);

        // Completion authorizes every target.
        let flow = auth.active_flows.get("f1").unwrap().clone();
        auth.watch_completion(&flow, &mut api);
        assert_eq!(auth.state("r1").unwrap().status.as_deref(), Some("oauth-authorized"));
        assert_eq!(auth.state("r2").unwrap().status.as_deref(), Some("oauth-authorized"));
        assert!(auth.active_flows.get("f1").is_none());
    }

    #[core::prelude::v1::test]
    fn already_authorized_and_begin_errors() {
        let mut api = FakeApi {
            begin: Some(BeginAuthResult { status: "already-authorized".into(), ..Default::default() }),
            ..Default::default()
        };
        let mut auth = McpAuthorization::new();
        let mut popup = FakePopup::default();
        auth.authorize(&mut api, &target("r1"), &mut popup);
        assert_eq!(popup.closed, 1);
        assert_eq!(auth.state("r1").unwrap().status.as_deref(), Some("oauth-authorized"));
        assert!(auth.active_flows.is_empty());

        let mut api = FakeApi { begin_error: Some("denied".into()), ..Default::default() };
        auth.authorize(&mut api, &target("r2"), &mut popup);
        let state = auth.state("r2").unwrap();
        assert_eq!(state.phase, "idle");
        assert_eq!(state.error.as_deref(), Some("denied"));
        assert!(state.flowId.is_none());
    }

    #[core::prelude::v1::test]
    fn blocked_popup_marks_open_blocked() {
        let mut api = FakeApi {
            begin: Some(BeginAuthResult { status: "authorization-required".into(), flowId: "f1".into(), authorizationUrl: "u".into() }),
            ..Default::default()
        };
        let mut auth = McpAuthorization::new();
        let mut popup = FakePopup { blocked: true, ..Default::default() };
        auth.authorize(&mut api, &target("r1"), &mut popup);
        assert_eq!(auth.state("r1").unwrap().openBlocked, Some(true));
    }

    #[core::prelude::v1::test]
    fn cancels_single_and_shared_flows() {
        let mut api = FakeApi {
            begin: Some(BeginAuthResult { status: "authorization-required".into(), flowId: "f1".into(), authorizationUrl: "u".into() }),
            ..Default::default()
        };
        let mut auth = McpAuthorization::new();
        let mut popup = FakePopup::default();
        auth.authorize(&mut api, &target("r1"), &mut popup);
        auth.authorize(&mut api, &target("r2"), &mut popup);
        // Shared flow: cancelling detaches only this runtime.
        auth.cancel(&mut api, "r2");
        assert_eq!(auth.state("r2").unwrap().cancelled, Some(true));
        assert_eq!(auth.state("r2").unwrap().phase, "idle");
        assert_eq!(auth.active_flows.get("f1").unwrap().targets.len(), 1);
        // Single-target flow: the daemon flow is cancelled.
        auth.cancel(&mut api, "r1");
        assert!(auth.active_flows.get("f1").is_none());
        assert!(api.calls.contains(&"cancel:f1".to_string()));

        let mut api = FakeApi { cancel_error: Some("busy".into()), ..Default::default() };
        let mut auth = McpAuthorization::new();
        let flow = ActiveFlow { flowId: "f9".into(), authorizationUrl: "u9".into(), targets: BTreeMap::from([("r1".into(), target("r1"))]) };
        auth.active_flows.insert(flow.flowId.clone(), flow);
        auth.cancel(&mut api, "r1");
        let state = auth.state("r1").unwrap();
        assert_eq!(state.phase, "waiting");
        assert_eq!(state.error.as_deref(), Some("busy"));
        assert_eq!(state.flowId.as_deref(), Some("f9"));
    }

    #[core::prelude::v1::test]
    fn resets_and_authorizes_plugins() {
        let mut api = FakeApi {
            servers: vec![live("r1", true, "http")],
            statuses: vec![],
            inspected: vec![McpAuthStatus { name: "r1".into(), authStatus: "oauth-expired".into() }],
            begin: Some(BeginAuthResult { status: "authorization-required".into(), flowId: "f1".into(), authorizationUrl: "u".into() }),
            ..Default::default()
        };
        let mut auth = McpAuthorization::new();
        let mut popup = FakePopup::default();
        auth.authorize_plugin(&mut api, "p1", &mut popup);
        assert_eq!(auth.state("r1").unwrap().flowId.as_deref(), Some("f1"));

        auth.reset(&mut api, &target("r2"));
        let state = auth.state("r2").unwrap();
        assert_eq!(state.status.as_deref(), Some("oauth-required"));
        assert_eq!(state.cancelled, Some(true));

        let mut api = FakeApi { reset_error: Some("nope".into()), ..Default::default() };
        auth.reset(&mut api, &target("r3"));
        assert_eq!(auth.state("r3").unwrap().error.as_deref(), Some("nope"));
        assert_eq!(auth.state("r3").unwrap().phase, "idle");

        let mut api = FakeApi { servers: vec![live("r1", true, "stdio")], ..Default::default() };
        auth.authorize_plugin(&mut api, "p1", &mut popup);
        auth.reset_for_tests();
        assert!(auth.states().is_empty());
    }
}
