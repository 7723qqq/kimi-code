//! Port of `packages/app-client/src/stores/hosts.ts` (282 lines).
//!
//! Host registry store: snapshot diffs, SSH connect flights, provider copy,
//! account loading, OAuth login state and display helpers.
#![allow(
    dead_code,
    unused_imports,
    unused_variables,
    non_snake_case,
    non_upper_case_globals
)]

use crate::prelude::*;

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use crate::packages::app_client::src::stores::models::AbortSignal;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/hosts.ts";
pub const TS_LINES: usize = 282;

pub const TS_FUNCTIONS: &[&str] = &["setHostsHooks", "hostDefinition", "hostsStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("HostSnapshotDiff", "interface"),
    ("HostsHooks", "interface"),
    ("HostProviderCopy", "type"),
    ("HostAccount", "type"),
    ("setHostsHooks", "function"),
    ("hostDefinition", "function"),
    ("hostsStore", "function"),
];

pub type AppHost = Value;
pub type AppHostDefinition = Value;
pub type AppHostTestResult = Value;
pub type AppProviderCopyResult = Value;
pub type AppSshConfigHosts = Value;
pub type OAuthLoginStartResult = Value;
pub type OAuthRegion = String;
pub type HostDisplayState = crate::packages::app_core::src::lib::host_display::HostDisplayState;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostSnapshotDiff {
    pub becameReady: Vec<String>,
    pub becameDisabled: Vec<String>,
    pub removed: Vec<String>,
}

pub type HostsChangedCallback = Arc<dyn Fn(&HostSnapshotDiff) + Send + Sync>;

#[derive(Clone, Default)]
pub struct HostsHooks {
    pub onHostsChanged: Option<HostsChangedCallback>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HostProviderCopy {
    Copying,
    Failed,
    Done { result: AppProviderCopyResult },
}

#[derive(Clone, Debug, PartialEq)]
pub enum HostAccount {
    SignedOut { models_ready: bool },
    SignedIn { models_ready: bool },
}

fn global_hosts_hooks() -> &'static Mutex<Option<HostsHooks>> {
    static HOOKS: OnceLock<Mutex<Option<HostsHooks>>> = OnceLock::new();
    HOOKS.get_or_init(|| Mutex::new(None))
}

pub fn setHostsHooks(next: Option<HostsHooks>) {
    *global_hosts_hooks().lock().unwrap() = next;
}

pub fn set_hosts_hooks(next: Option<HostsHooks>) {
    setHostsHooks(next);
}

pub fn hostDefinition(host: &AppHost) -> AppHostDefinition {
    let mut definition = serde_json::Map::new();
    for key in ["host", "identityFile", "remoteBin", "name", "enabled"] {
        if let Some(value) = host.get(key) {
            definition.insert(key.to_string(), value.clone());
        }
    }
    Value::Object(definition)
}

pub fn host_definition(host: &AppHost) -> AppHostDefinition {
    hostDefinition(host)
}

#[derive(Default)]
struct HostsState {
    by_id: Vec<(String, AppHost)>,
    loaded: bool,
    connecting: HashMap<String, bool>,
    provider_copies: HashMap<String, HostProviderCopy>,
    accounts: HashMap<String, HostAccount>,
    login_host_id: Option<String>,
    focus_host_id: Option<String>,
    add_if_empty: bool,
    account_loads: HashMap<String, u64>,
    connect_inflight: HashSet<String>,
}

#[derive(Clone)]
pub struct HostsStore {
    state: Arc<Mutex<HostsState>>,
}

fn host_id_of(host: &AppHost) -> Option<String> {
    host.get("id").and_then(Value::as_str).map(str::to_string)
}

fn host_status(host: &Value) -> Option<&str> {
    host.get("status").and_then(Value::as_str)
}

fn host_enabled_is_false(host: &Value) -> bool {
    host.get("enabled").and_then(Value::as_bool) == Some(false)
}

fn log_warn(message: &str, context: &str, error: &str) {
    eprintln!("{message} {context} {error}");
}

impl HostsStore {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(HostsState::default())),
        }
    }

    pub fn by_id(&self) -> HashMap<String, AppHost> {
        self.state.lock().unwrap().by_id.iter().cloned().collect()
    }

    pub fn hosts(&self) -> Vec<AppHost> {
        self.state
            .lock()
            .unwrap()
            .by_id
            .iter()
            .map(|(_, host)| host.clone())
            .collect()
    }

    pub fn loaded(&self) -> bool {
        self.state.lock().unwrap().loaded
    }

    pub fn connecting(&self) -> HashMap<String, bool> {
        self.state.lock().unwrap().connecting.clone()
    }

    pub fn provider_copies(&self) -> HashMap<String, HostProviderCopy> {
        self.state.lock().unwrap().provider_copies.clone()
    }

    pub fn accounts(&self) -> HashMap<String, HostAccount> {
        self.state.lock().unwrap().accounts.clone()
    }

    pub fn login_host_id(&self) -> Option<String> {
        self.state.lock().unwrap().login_host_id.clone()
    }

    pub fn focus_host_id(&self) -> Option<String> {
        self.state.lock().unwrap().focus_host_id.clone()
    }

    pub fn add_if_empty(&self) -> bool {
        self.state.lock().unwrap().add_if_empty
    }

    fn host_for_inner(state: &HostsState, host_id: &str) -> Option<AppHost> {
        state
            .by_id
            .iter()
            .find(|(id, _)| id == host_id)
            .map(|(_, host)| host.clone())
    }

    fn set_account_inner(state: &mut HostsState, host_id: &str, account: Option<HostAccount>) {
        match account {
            None => {
                state.accounts.remove(host_id);
            }
            Some(account) => {
                state.accounts.insert(host_id.to_string(), account);
            }
        }
    }

    fn set_provider_copy_inner(
        state: &mut HostsState,
        host_id: &str,
        copy: Option<HostProviderCopy>,
    ) {
        match copy {
            None => {
                state.provider_copies.remove(host_id);
            }
            Some(copy) => {
                state.provider_copies.insert(host_id.to_string(), copy);
            }
        }
    }

    pub fn apply_snapshot(&self, list: &[AppHost]) -> HostSnapshotDiff {
        let mut became_ready = Vec::new();
        let mut became_disabled = Vec::new();
        let mut removed = Vec::new();
        let mut became_ready_accounts = Vec::new();
        let removed_for_models;
        {
            let mut state = self.state.lock().unwrap();
            let previous = state.by_id.clone();
            let mut next_by_id: Vec<(String, AppHost)> = Vec::new();
            for host in list {
                if let Some(id) = host_id_of(host) {
                    if let Some(existing) = next_by_id.iter_mut().find(|(key, _)| key == &id) {
                        existing.1 = host.clone();
                    } else {
                        next_by_id.push((id, host.clone()));
                    }
                }
            }
            for host in list {
                let Some(id) = host_id_of(host) else {
                    continue;
                };
                let previous_host = previous.iter().find(|(key, _)| key == &id).map(|(_, h)| h);
                if host_status(host) == Some("ready")
                    && previous_host.and_then(host_status) != Some("ready")
                {
                    became_ready.push(id.clone());
                }
                if host_enabled_is_false(host) && !previous_host.is_some_and(host_enabled_is_false)
                {
                    became_disabled.push(id.clone());
                }
            }
            for (id, _) in &previous {
                if !next_by_id.iter().any(|(key, _)| key == id) {
                    removed.push(id.clone());
                }
            }
            for (id, host) in &next_by_id {
                if host_status(host) == Some("ready")
                    && !previous
                        .iter()
                        .any(|(key, prev)| key == id && host_status(prev) == Some("ready"))
                {
                    if !became_ready_accounts.contains(id) {
                        became_ready_accounts.push(id.clone());
                    }
                }
            }
            state.by_id = next_by_id;
            state.loaded = true;
            let stale_accounts: Vec<String> = state
                .accounts
                .keys()
                .filter(|host_id| {
                    Self::host_for_inner(&state, host_id)
                        .as_ref()
                        .and_then(host_status)
                        != Some("ready")
                })
                .cloned()
                .collect();
            for host_id in stale_accounts {
                Self::set_account_inner(&mut state, &host_id, None);
            }
            if state.login_host_id.as_deref().is_some_and(|host_id| {
                Self::host_for_inner(&state, host_id)
                    .as_ref()
                    .and_then(host_status)
                    != Some("ready")
            }) {
                state.login_host_id = None;
            }
            let stale_copies: Vec<String> = state
                .provider_copies
                .keys()
                .filter(|host_id| Self::host_for_inner(&state, host_id).is_none())
                .cloned()
                .collect();
            for host_id in stale_copies {
                Self::set_provider_copy_inner(&mut state, &host_id, None);
            }
            removed_for_models = removed.clone();
        }
        for host_id in &became_ready_accounts {
            self.load_account(host_id);
        }
        if !removed_for_models.is_empty() {
            crate::packages::app_client::src::stores::models::models_store()
                .remove_hosts(&removed_for_models);
        }
        let diff = HostSnapshotDiff {
            becameReady: became_ready,
            becameDisabled: became_disabled,
            removed,
        };
        let hooks = global_hosts_hooks().lock().unwrap().clone();
        if let Some(hooks) = hooks {
            if let Some(callback) = hooks.onHostsChanged {
                callback(&diff);
            }
        }
        diff
    }

    pub fn load(&self) -> Result<Vec<AppHost>, String> {
        let api = crate::packages::app_client::src::client::deps::get_kimi_web_api()?;
        let value = api.call("listHosts", &serde_json::json!([]))?;
        let list = match value {
            Value::Array(items) => items,
            _ => return Err("expected array response".into()),
        };
        self.apply_snapshot(&list);
        Ok(list)
    }

    pub fn connect(&self, host_id: &str) -> Result<AppHost, String> {
        {
            let mut state = self.state.lock().unwrap();
            if state.connect_inflight.contains(host_id) {
                return Ok(Self::host_for_inner(&state, host_id).unwrap_or(Value::Null));
            }
            state.connect_inflight.insert(host_id.to_string());
            state.connecting.insert(host_id.to_string(), true);
        }
        let result = crate::packages::app_client::src::client::deps::get_kimi_web_api()
            .and_then(|api| api.call("connectHost", &serde_json::json!([host_id])));
        {
            let mut state = self.state.lock().unwrap();
            state.connect_inflight.remove(host_id);
            state.connecting.remove(host_id);
        }
        result
    }

    pub fn save(&self, host_id: &str, definition: &AppHostDefinition) -> Result<(), String> {
        let api = crate::packages::app_client::src::client::deps::get_kimi_web_api()?;
        api.call("putHost", &serde_json::json!([host_id, definition]))?;
        self.load()?;
        Ok(())
    }

    pub fn remove(&self, host_id: &str) -> Result<(), String> {
        let api = crate::packages::app_client::src::client::deps::get_kimi_web_api()?;
        api.call("deleteHost", &serde_json::json!([host_id]))?;
        self.load()?;
        Ok(())
    }

    pub fn test(
        &self,
        definition: &AppHostDefinition,
        _signal: Option<&AbortSignal>,
    ) -> Result<AppHostTestResult, String> {
        let api = crate::packages::app_client::src::client::deps::get_kimi_web_api()?;
        api.call("testHost", &serde_json::json!([definition]))
    }

    pub fn load_ssh_config(&self) -> Result<AppSshConfigHosts, String> {
        let api = crate::packages::app_client::src::client::deps::get_kimi_web_api()?;
        api.call("listHostSshConfig", &serde_json::json!([]))
    }

    pub fn set_provider_copy(&self, host_id: &str, copy: Option<HostProviderCopy>) {
        let mut state = self.state.lock().unwrap();
        Self::set_provider_copy_inner(&mut state, host_id, copy);
    }

    pub fn copy_providers(&self, host_id: &str) {
        {
            let state = self.state.lock().unwrap();
            if matches!(
                state.provider_copies.get(host_id),
                Some(HostProviderCopy::Copying)
            ) {
                return;
            }
            let ready = Self::host_for_inner(&state, host_id)
                .as_ref()
                .and_then(host_status)
                == Some("ready");
            if !ready {
                return;
            }
        }
        self.set_provider_copy(host_id, Some(HostProviderCopy::Copying));
        let still_copying = || {
            matches!(
                self.state.lock().unwrap().provider_copies.get(host_id),
                Some(HostProviderCopy::Copying)
            )
        };
        let result = crate::packages::app_client::src::client::deps::get_kimi_web_api()
            .and_then(|api| api.call("copyProvidersToHost", &serde_json::json!([host_id])));
        match result {
            Ok(result) => {
                if still_copying() {
                    self.set_provider_copy(
                        host_id,
                        Some(HostProviderCopy::Done {
                            result: result.clone(),
                        }),
                    );
                }
                let provider_count = result
                    .get("providers")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                if provider_count > 0 {
                    if let Err(err) =
                        crate::packages::app_client::src::stores::models::models_store()
                            .load_host_catalog(host_id)
                    {
                        log_warn(
                            "[kimi-code] loading models from SSH host failed",
                            host_id,
                            &err,
                        );
                    }
                    self.load_account(host_id);
                }
            }
            Err(err) => {
                log_warn(
                    "[kimi-code] copying model providers to SSH host failed",
                    host_id,
                    &err,
                );
                if still_copying() {
                    self.set_provider_copy(host_id, Some(HostProviderCopy::Failed));
                }
            }
        }
    }

    pub fn set_account(&self, host_id: &str, account: Option<HostAccount>) {
        let mut state = self.state.lock().unwrap();
        Self::set_account_inner(&mut state, host_id, account);
    }

    fn account_load_current(&self, host_id: &str, load: u64) -> bool {
        let state = self.state.lock().unwrap();
        state.account_loads.get(host_id).copied() == Some(load)
            && Self::host_for_inner(&state, host_id)
                .as_ref()
                .and_then(host_status)
                == Some("ready")
    }

    pub fn load_account(&self, host_id: &str) {
        let load = {
            let mut state = self.state.lock().unwrap();
            let next = state.account_loads.get(host_id).copied().unwrap_or(0) + 1;
            state.account_loads.insert(host_id.to_string(), next);
            next
        };
        let result = crate::packages::app_client::src::client::deps::get_device_api(Some(host_id))
            .and_then(|api| api.call("getAuth", &serde_json::json!([])));
        let result = match result {
            Ok(auth) => auth,
            Err(err) => {
                log_warn(
                    "[kimi-code] loading the Kimi account of SSH host failed",
                    host_id,
                    &err,
                );
                return;
            }
        };
        if !self.account_load_current(host_id, load) {
            return;
        }
        let authenticated = result
            .get("managedProvider")
            .and_then(|provider| provider.get("status"))
            .and_then(Value::as_str)
            == Some("authenticated");
        let models_ready = result
            .get("modelsReady")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if authenticated {
            self.set_account(host_id, Some(HostAccount::SignedIn { models_ready }));
        } else {
            self.set_account(host_id, Some(HostAccount::SignedOut { models_ready }));
        }
    }

    pub fn sign_out(&self, host_id: &str) -> Result<(), String> {
        let api = crate::packages::app_client::src::client::deps::get_device_api(Some(host_id))?;
        api.call("logout", &serde_json::json!([]))?;
        self.load_account(host_id);
        if let Err(err) = crate::packages::app_client::src::stores::models::models_store()
            .load_host_catalog(host_id)
        {
            log_warn(
                "[kimi-code] loading models from SSH host failed",
                host_id,
                &err,
            );
        }
        Ok(())
    }

    pub fn open_login(&self, host_id: &str) {
        let mut state = self.state.lock().unwrap();
        let ready = Self::host_for_inner(&state, host_id)
            .as_ref()
            .and_then(host_status)
            == Some("ready");
        if ready {
            state.login_host_id = Some(host_id.to_string());
        }
    }

    pub fn close_login(&self) {
        self.state.lock().unwrap().login_host_id = None;
    }

    fn require_login_api(
        &self,
    ) -> Result<Arc<dyn crate::packages::app_client::src::client::deps::KimiWebApi>, String> {
        let host_id = self.state.lock().unwrap().login_host_id.clone();
        let Some(host_id) = host_id else {
            return Err("No SSH host is signing in".into());
        };
        crate::packages::app_client::src::client::deps::get_device_api(Some(&host_id))
    }

    pub fn start_login(&self, region: Option<&str>) -> Result<OAuthLoginStartResult, String> {
        let api = self.require_login_api()?;
        let params = match region {
            Some(region) => serde_json::json!([region]),
            None => serde_json::json!([]),
        };
        api.call("startOAuthLogin", &params)
    }

    pub fn poll_login(&self) -> Result<Value, String> {
        let api = self.require_login_api()?;
        api.call("pollOAuthLogin", &serde_json::json!([]))
    }

    pub fn cancel_login(&self) -> Result<(), String> {
        let api = self.require_login_api()?;
        api.call("cancelOAuthLogin", &serde_json::json!([]))?;
        Ok(())
    }

    pub fn login_region(&self) -> Result<Option<OAuthRegion>, String> {
        let api = self.require_login_api()?;
        let value = api.call("getOAuthRegion", &serde_json::json!([]))?;
        Ok(value.as_str().map(str::to_string).filter(|v| !v.is_empty()))
    }

    pub fn finish_login(&self) {
        let host_id = {
            let mut state = self.state.lock().unwrap();
            let host_id = state.login_host_id.take();
            host_id
        };
        let Some(host_id) = host_id else {
            return;
        };
        self.load_account(&host_id);
        if let Err(err) = crate::packages::app_client::src::stores::models::models_store()
            .load_host_catalog(&host_id)
        {
            log_warn(
                "[kimi-code] loading models from SSH host failed",
                &host_id,
                &err,
            );
        }
    }

    pub fn needs_login(&self, host_id: Option<&str>) -> bool {
        let Some(host_id) = host_id else {
            return false;
        };
        let state = self.state.lock().unwrap();
        matches!(
            state.accounts.get(host_id),
            Some(HostAccount::SignedOut {
                models_ready: false
            })
        )
    }

    pub fn host_for(&self, host_id: Option<&str>) -> Option<AppHost> {
        let host_id = host_id?;
        let state = self.state.lock().unwrap();
        Self::host_for_inner(&state, host_id)
    }

    fn host_like(host: &AppHost) -> crate::packages::app_core::src::lib::host_display::HostLike {
        let enabled = host.get("enabled").and_then(Value::as_bool);
        let status = host
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let connect_error = host.get("connectError").map(|value| {
            value
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| value.to_string())
        });
        crate::packages::app_core::src::lib::host_display::HostLike {
            enabled,
            status,
            connect_error,
        }
    }

    pub fn display_state(&self, host_id: Option<&str>) -> HostDisplayState {
        let (host, loaded, connecting) = {
            let state = self.state.lock().unwrap();
            (
                host_id.and_then(|id| Self::host_for_inner(&state, id)),
                state.loaded,
                host_id
                    .map(|id| state.connecting.get(id).copied() == Some(true))
                    .unwrap_or(false),
            )
        };
        let host_like = host.as_ref().map(Self::host_like);
        crate::packages::app_core::src::lib::host_display::host_display_state(
            host_id,
            host_like.as_ref(),
            loaded,
            connecting,
        )
    }

    pub fn display_name(&self, host_id: &str) -> Option<String> {
        let state = self.state.lock().unwrap();
        if !state.loaded {
            return Some(String::new());
        }
        let host = Self::host_for_inner(&state, host_id)?;
        let name = host
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty());
        Some(
            crate::packages::app_core::src::lib::host_display::host_display_name(host_id, name)
                .to_string(),
        )
    }

    pub fn search_terms(&self, host_id: &str) -> Vec<String> {
        let host = self.host_for(Some(host_id));
        let name = self.display_name(host_id).unwrap_or_default();
        let host_field = host
            .as_ref()
            .and_then(|h| h.get("host"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        [name, host_field]
            .into_iter()
            .filter(|term| !term.is_empty())
            .collect()
    }

    pub fn host_label(&self, host_id: &str, tr: &dyn Fn(&str) -> String) -> String {
        self.display_name(host_id)
            .unwrap_or_else(|| tr("workspace.deletedHost"))
    }

    pub fn workspace_path_label(
        &self,
        workspace: &WorkspacePathInfo,
        tr: &dyn Fn(&str) -> String,
    ) -> String {
        let Some(host_id) = workspace.host_id.as_deref() else {
            return workspace.short_path.clone();
        };
        let name = self.host_label(host_id, tr);
        let label = if name.is_empty() {
            workspace.short_path.clone()
        } else {
            format!("{name} · {}", workspace.short_path)
        };
        if !self.blocked(Some(host_id)) {
            return label;
        }
        let key = format!(
            "workspace.hostState.{}",
            self.display_state(Some(host_id)).as_str()
        );
        format!("{} · {label}", tr(&key))
    }

    pub fn unavailable(&self, host_id: Option<&str>) -> bool {
        matches!(
            self.display_state(host_id),
            HostDisplayState::Disabled | HostDisplayState::Missing
        )
    }

    pub fn blocked(&self, host_id: Option<&str>) -> bool {
        crate::packages::app_core::src::lib::host_display::is_host_blocked(
            self.display_state(host_id),
        )
    }

    pub fn request_focus(&self, host_id: Option<String>, add_if_empty: bool) {
        let mut state = self.state.lock().unwrap();
        state.focus_host_id = host_id;
        state.add_if_empty = add_if_empty;
    }

    pub fn take_add_if_empty(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        let pending = state.add_if_empty;
        state.add_if_empty = false;
        pending
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspacePathInfo {
    pub short_path: String,
    pub host_id: Option<String>,
}

impl Default for HostsStore {
    fn default() -> Self {
        Self::new()
    }
}

fn global_hosts_store() -> &'static Mutex<Option<HostsStore>> {
    static STORE: OnceLock<Mutex<Option<HostsStore>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(None))
}

pub fn useHostsStore() -> HostsStore {
    let mut guard = global_hosts_store().lock().unwrap();
    if guard.is_none() {
        *guard = Some(HostsStore::new());
    }
    guard.as_ref().unwrap().clone()
}

pub fn use_hosts_store() -> HostsStore {
    useHostsStore()
}

pub fn hostsStore() -> HostsStore {
    useHostsStore()
}

pub fn hosts_store() -> HostsStore {
    useHostsStore()
}

pub fn reset_hosts_store_for_tests() {
    *global_hosts_store().lock().unwrap() = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::client::deps::{
        set_kimi_client_deps, HostRoutingControls, KimiClientDeps, KimiWebApi,
    };
    use crate::packages::app_client::src::stores::models::{
        reset_models_store_for_tests, use_models_store,
    };
    use serde_json::json;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    struct MockApi {
        calls: Mutex<Vec<(String, Value)>>,
        handler: Box<dyn Fn(&str, &Value) -> Result<Value, String> + Send + Sync>,
    }

    impl KimiWebApi for MockApi {
        fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
            self.calls
                .lock()
                .unwrap()
                .push((method.to_string(), params.clone()));
            (self.handler)(method, params)
        }
    }

    struct Routing(Arc<dyn KimiWebApi>);

    impl HostRoutingControls for Routing {
        fn device_api(&self, _host_id: Option<&str>) -> Option<Arc<dyn KimiWebApi>> {
            Some(self.0.clone())
        }
    }

    fn install_api<F>(handler: F) -> Arc<MockApi>
    where
        F: Fn(&str, &Value) -> Result<Value, String> + Send + Sync + 'static,
    {
        let api = Arc::new(MockApi {
            calls: Mutex::new(Vec::new()),
            handler: Box::new(handler),
        });
        let shared: Arc<dyn KimiWebApi> = api.clone();
        let for_api = shared.clone();
        set_kimi_client_deps(KimiClientDeps {
            api: Box::new(move || Ok(for_api.clone())),
            t: Box::new(|key, _| key.to_string()),
            host_routing: Some(Box::new(Routing(shared))),
            locale: None,
        });
        api
    }

    #[core::prelude::v1::test]
    fn snapshot_diff_accounts_login_copies_and_display() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _models_guard = crate::packages::app_client::src::stores::models::models_store_test_lock();
        reset_hosts_store_for_tests();
        reset_models_store_for_tests();
        let host_list = Arc::new(Mutex::new(json!([
            { "id": "h1", "host": "10.0.0.1", "name": "One", "status": "ready", "enabled": true },
            { "id": "h2", "host": "10.0.0.2", "name": "Two", "status": "idle", "enabled": false }
        ])));
        let host_list_handler = host_list.clone();
        let authenticated = Arc::new(Mutex::new(true));
        let auth_handler = authenticated.clone();
        let copy_fails = Arc::new(Mutex::new(false));
        let copy_fails_handler = copy_fails.clone();
        let api = install_api(move |method, params| match method {
            "listHosts" => Ok(host_list_handler.lock().unwrap().clone()),
            "listModels" => Ok(json!([{ "id": "m1", "model": "kimi-k1" }])),
            "getConfig" => Ok(json!({ "defaultModel": "m1" })),
            "listProviders" => Ok(json!([])),
            "connectHost" => Ok(json!({ "id": params[0], "status": "ready" })),
            "putHost" => Ok(Value::Null),
            "deleteHost" => Ok(Value::Null),
            "testHost" => Ok(json!({ "ok": true })),
            "listHostSshConfig" => Ok(json!({ "hosts": [] })),
            "getAuth" => {
                if *auth_handler.lock().unwrap() {
                    Ok(json!({
                        "managedProvider": { "status": "authenticated" },
                        "modelsReady": true
                    }))
                } else {
                    Ok(json!({
                        "managedProvider": { "status": "signedOut" },
                        "modelsReady": false
                    }))
                }
            }
            "logout" => {
                *auth_handler.lock().unwrap() = false;
                Ok(Value::Null)
            }
            "copyProvidersToHost" => {
                if *copy_fails_handler.lock().unwrap() {
                    Err("copy failed".into())
                } else {
                    Ok(json!({ "providers": [{ "id": "p1" }] }))
                }
            }
            "startOAuthLogin" => Ok(json!({ "url": "https://login" })),
            "pollOAuthLogin" => Ok(json!({ "status": "pending" })),
            "cancelOAuthLogin" => Ok(Value::Null),
            "getOAuthRegion" => Ok(json!("cn")),
            _ => Err(format!("unexpected {method}")),
        });

        let diffs = Arc::new(Mutex::new(Vec::<HostSnapshotDiff>::new()));
        let captured = diffs.clone();
        setHostsHooks(Some(HostsHooks {
            onHostsChanged: Some(Arc::new(move |diff| {
                captured.lock().unwrap().push(diff.clone());
            })),
        }));

        // Seed the models store for h1 so snapshot removal propagates there too.
        let models = use_models_store();
        assert!(models.load_host_catalog("h1").is_ok());
        assert!(models.models_by_host().contains_key("h1"));

        let store = use_hosts_store();
        let list = store.load().unwrap();
        assert_eq!(list.len(), 2);
        assert!(store.loaded());
        let first_diff = diffs.lock().unwrap()[0].clone();
        assert_eq!(first_diff.becameReady, vec!["h1"]);
        assert_eq!(first_diff.becameDisabled, vec!["h2"]);
        assert!(first_diff.removed.is_empty());
        assert_eq!(
            store.accounts().get("h1").cloned(),
            Some(HostAccount::SignedIn { models_ready: true })
        );
        assert_eq!(store.display_state(Some("h1")), HostDisplayState::Ready);
        assert_eq!(store.display_state(None), HostDisplayState::Local);
        assert_eq!(store.display_state(Some("nope")), HostDisplayState::Missing);
        assert!(store.blocked(Some("h2")));
        assert!(store.unavailable(Some("h2")));
        assert!(!store.blocked(None));
        assert_eq!(store.display_name("h1").as_deref(), Some("One"));
        assert_eq!(store.display_name("missing").as_deref(), None);
        assert_eq!(store.search_terms("h1"), vec!["One", "10.0.0.1"]);
        let tr = |key: &str| format!("[{key}]");
        assert_eq!(store.host_label("h1", &tr), "One");
        assert_eq!(store.host_label("missing", &tr), "[workspace.deletedHost]");
        let ws = WorkspacePathInfo {
            short_path: "src".into(),
            host_id: Some("h2".into()),
        };
        assert_eq!(
            store.workspace_path_label(&ws, &tr),
            "[workspace.hostState.disabled] · Two · src"
        );

        // Login flow on a ready host.
        store.open_login("h1");
        assert_eq!(store.login_host_id().as_deref(), Some("h1"));
        assert_eq!(
            store.start_login(Some("cn")).unwrap(),
            json!({ "url": "https://login" })
        );
        assert_eq!(store.poll_login().unwrap(), json!({ "status": "pending" }));
        store.cancel_login().unwrap();
        assert_eq!(store.login_region().unwrap().as_deref(), Some("cn"));
        store.finish_login();
        assert_eq!(store.login_host_id(), None);
        store.close_login();
        assert!(store.start_login(None).is_err());
        store.open_login("missing");
        assert_eq!(store.login_host_id(), None);

        // Provider copy success refreshes host catalog and account.
        store.copy_providers("h1");
        assert!(matches!(
            store.provider_copies().get("h1"),
            Some(HostProviderCopy::Done { .. })
        ));
        assert!(models.models_by_host().contains_key("h1"));
        // Copy failure maps to Failed.
        *copy_fails.lock().unwrap() = true;
        store.set_provider_copy("h1", None);
        store.copy_providers("h1");
        assert_eq!(
            store.provider_copies().get("h1"),
            Some(&HostProviderCopy::Failed)
        );

        // Sign out reloads account and models.
        store.sign_out("h1").unwrap();
        assert_eq!(
            store.accounts().get("h1").cloned(),
            Some(HostAccount::SignedOut {
                models_ready: false
            })
        );
        assert!(store.needs_login(Some("h1")));
        assert!(!store.needs_login(None));

        // Connect clears the connecting flag on success and failure.
        let connected = store.connect("h1").unwrap();
        assert_eq!(
            connected.get("status").and_then(Value::as_str),
            Some("ready")
        );
        assert!(!store.connecting().contains_key("h1"));
        assert!(store.test(&json!({ "host": "x" }), None).is_ok());
        assert!(store.load_ssh_config().is_ok());
        assert!(store.save("h1", &json!({ "host": "10.0.0.1" })).is_ok());
        assert!(store.remove("h1").is_ok());

        // Snapshot removal clears accounts, login, copies and models.
        store.open_login("h1");
        store.set_provider_copy("h1", Some(HostProviderCopy::Failed));
        *host_list.lock().unwrap() = json!([
            { "id": "h2", "host": "10.0.0.2", "name": "Two", "status": "idle", "enabled": false }
        ]);
        store.load().unwrap();
        let second_diff = diffs
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|diff| diff.removed.contains(&"h1".to_string()))
            .cloned()
            .unwrap();
        assert!(second_diff.removed.contains(&"h1".to_string()));
        assert!(!store.accounts().contains_key("h1"));
        assert_eq!(store.login_host_id(), None);
        assert!(!store.provider_copies().contains_key("h1"));
        assert!(!models.models_by_host().contains_key("h1"));

        store.request_focus(Some("h2".into()), true);
        assert_eq!(store.focus_host_id().as_deref(), Some("h2"));
        assert!(store.add_if_empty());
        assert!(store.take_add_if_empty());
        assert!(!store.add_if_empty());
        assert_eq!(
            hostDefinition(
                &json!({ "id": "z", "host": "h", "name": "n", "enabled": false, "extra": 1 })
            ),
            json!({ "host": "h", "name": "n", "enabled": false })
        );
        assert_eq!(
            api.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|(m, _)| m == "connectHost")
                .count(),
            1
        );
        setHostsHooks(None);
        reset_hosts_store_for_tests();
        reset_models_store_for_tests();
    }

    #[core::prelude::v1::test]
    fn account_load_generation_and_host_missing_paths() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _models_guard = crate::packages::app_client::src::stores::models::models_store_test_lock();
        reset_hosts_store_for_tests();
        static STORE_FOR_API: Mutex<Option<HostsStore>> = Mutex::new(None);
        *STORE_FOR_API.lock().unwrap() = None;
        let api = install_api(|method, _params| match method {
            "listHosts" => Ok(json!([{ "id": "h1", "host": "h", "status": "ready" }])),
            "getAuth" => {
                if let Some(store) = STORE_FOR_API.lock().unwrap().as_ref() {
                    store.apply_snapshot(&[json!({
                        "id": "h1", "host": "h", "status": "disconnected"
                    })]);
                }
                Ok(json!({
                    "managedProvider": { "status": "authenticated" },
                    "modelsReady": true
                }))
            }
            _ => Err(format!("unexpected {method}")),
        });
        let store = HostsStore::new();
        *STORE_FOR_API.lock().unwrap() = Some(store.clone());
        store.apply_snapshot(&[json!({ "id": "h1", "host": "h", "status": "ready" })]);
        // The stale getAuth response is discarded because the host is no longer ready.
        assert!(!store.accounts().contains_key("h1"));
        assert_eq!(store.display_state(Some("h1")), HostDisplayState::Idle);
        assert_eq!(store.hosts().len(), 1);
        assert!(store.by_id().contains_key("h1"));
        *STORE_FOR_API.lock().unwrap() = None;
        let _ = api;
        reset_hosts_store_for_tests();
    }
}
