//! Port of `packages/app-client/src/stores/auth.ts`.
//!
//! The TS store binds Vue refs to the managed-provider API. Rust keeps the
//! pure logic: workspace nickname normalization, the recent-workspace LRU,
//! workspace-result classification, and the checkAuth retry/epoch rules.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/auth.ts";
pub const TS_LINES: usize = 594;

pub const TS_FUNCTIONS: &[&str] = &["setAuthHooks", "useAuthStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("AuthCheckResult", "type"),
    ("SwitchManagedWorkspaceOutcome", "type"),
    ("AuthHooks", "interface"),
    ("useAuthStore", "function"),
    ("authStore", "function"),
];

pub const MAX_RECENT_WORKSPACE_KEYS: usize = 10;

/// `SwitchManagedWorkspaceOutcome`: the result of switching managed workspaces.
#[derive(Clone, Debug, PartialEq)]
pub enum SwitchManagedWorkspaceOutcome {
    Ok { warning: Option<String> },
    Failed { revoked: Option<bool>, errorCode: Option<String>, message: Option<String> },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ManagedWorkspace {
    pub key: String,
    pub name: String,
    pub kind: String,
    pub current: bool,
}

/// `normalizeWorkspacesWithNickname`: the personal workspace named "Personal"
/// takes the trimmed nickname when one is set.
pub fn normalize_workspaces_with_nickname(workspaces: &[ManagedWorkspace], nickname: Option<&str>) -> Vec<ManagedWorkspace> {
    let trimmed = nickname.unwrap_or("").trim();
    if trimmed.is_empty() {
        return workspaces.to_vec();
    }
    workspaces
        .iter()
        .map(|entry| {
            if entry.kind == "personal" && entry.name == "Personal" {
                ManagedWorkspace { name: trimmed.to_string(), ..entry.clone() }
            } else {
                entry.clone()
            }
        })
        .collect()
}

/// `recordRecentWorkspaceKey`: move-to-front with a 10-entry cap; empty keys
/// are ignored.
pub fn record_recent_workspace_key(recent: &[String], key: Option<&str>) -> Vec<String> {
    let Some(key) = key.filter(|key| !key.is_empty()) else {
        return recent.to_vec();
    };
    let mut next: Vec<String> = vec![key.to_string()];
    next.extend(recent.iter().filter(|existing| existing.as_str() != key).cloned());
    next.truncate(MAX_RECENT_WORKSPACE_KEYS);
    next
}

/// Managed workspace listing outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum ManagedWorkspacesResult {
    Ok { workspaces: Vec<ManagedWorkspace> },
    Err { error_code: Option<String>, message: String },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspacesApplied {
    /// True when the error is a revoked business membership.
    pub revoked: bool,
    pub workspaces: Vec<ManagedWorkspace>,
    pub loaded: bool,
    pub error: Option<String>,
    /// The recent-workspace list after the update.
    pub recent: Vec<String>,
}

/// `applyWorkspacesResult`: success normalizes and records the current key;
/// failure keeps the message and reports whether membership was revoked.
pub fn apply_workspaces_result(result: &ManagedWorkspacesResult, nickname: Option<&str>, recent: &[String]) -> WorkspacesApplied {
    match result {
        ManagedWorkspacesResult::Ok { workspaces } => {
            let normalized = normalize_workspaces_with_nickname(workspaces, nickname);
            let current = normalized.iter().find(|entry| entry.current).map(|entry| entry.key.clone());
            WorkspacesApplied {
                revoked: false,
                recent: record_recent_workspace_key(recent, current.as_deref()),
                workspaces: normalized,
                loaded: true,
                error: None,
            }
        }
        ManagedWorkspacesResult::Err { error_code, message } => WorkspacesApplied {
            revoked: is_business_membership_revoked_code(error_code.as_deref()),
            error: Some(message.clone()),
            ..Default::default()
        },
    }
}

/// `isBusinessMembershipRevokedCode` over the string code the API returns.
pub fn is_business_membership_revoked_code(code: Option<&str>) -> bool {
    matches!(code, Some("40310"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthCheckResult {
    Proceed,
    Retry,
    ServerAuthRequired,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthError {
    pub api_code: Option<i64>,
    pub message: String,
}

pub const SERVER_AUTH_UNAUTHORIZED_CODE: i64 = 40101;

/// `runCheckAuth` outcome classification for a settled request.
pub fn classify_auth_result(flight_epoch: u64, epoch: u64, error: Result<(), &AuthError>) -> AuthCheckResult {
    if flight_epoch != epoch {
        return AuthCheckResult::Retry;
    }
    match error {
        Ok(()) => AuthCheckResult::Proceed,
        Err(error) if matches!(error.api_code, Some(401) | Some(SERVER_AUTH_UNAUTHORIZED_CODE)) => AuthCheckResult::ServerAuthRequired,
        Err(_) => AuthCheckResult::Retry,
    }
}

/// The post-check side effects when signed in or out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AuthSideEffects {
    pub probe_membership: bool,
    pub reload_workspaces: bool,
    pub clear_managed_state: bool,
}

pub fn auth_side_effects(authenticated: bool, skip_membership_probe: bool, switching_workspace: bool) -> AuthSideEffects {
    if !authenticated {
        return AuthSideEffects { clear_managed_state: true, ..Default::default() };
    }
    AuthSideEffects {
        probe_membership: !skip_membership_probe && !switching_workspace,
        reload_workspaces: !skip_membership_probe && !switching_workspace,
        clear_managed_state: false,
    }
}

/// Single-flight `checkAuth` bookkeeping: a call during a flight marks it
/// dirty, and the trailing call re-runs after the first settles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckAuthFlight {
    pub flight: Option<u64>,
    pub dirty: bool,
    next: u64,
}

impl CheckAuthFlight {
    pub fn call(&mut self) -> FlightDecision {
        if self.flight.is_some() {
            self.dirty = true;
            return FlightDecision::JoinExisting;
        }
        self.next += 1;
        self.flight = Some(self.next);
        FlightDecision::Launch { flight: self.next }
    }

    /// The finally block: clears the slot and re-runs if dirty.
    pub fn settle(&mut self, launched: u64) -> Option<u64> {
        if self.flight != Some(launched) {
            return None;
        }
        self.flight = None;
        if self.dirty {
            self.dirty = false;
            return Some(self.next + 1);
        }
        None
    }

    pub fn mark_dirty(&mut self) {
        if self.flight.is_some() {
            self.dirty = true;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlightDecision {
    JoinExisting,
    Launch { flight: u64 },
}

/// `resetAuth` keep-revoked-modal rule.
pub fn revoked_modal_after_reset(keep_revoked_modal: bool) -> bool {
    keep_revoked_modal
}

/// `signedIn` / `isFree` / `hasBusinessWorkspace` derivations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuthView {
    pub managed_provider_status: Option<String>,
    pub membership: Option<String>,
    pub workspaces: Vec<ManagedWorkspace>,
    pub workspace_name: Option<String>,
}

impl AuthView {
    pub fn signed_in(&self) -> bool {
        self.managed_provider_status.as_deref() == Some("authenticated")
    }

    pub fn is_free(&self) -> bool {
        self.membership.as_deref() == Some("free")
    }

    pub fn has_business_workspace(&self) -> bool {
        self.workspaces.iter().any(|entry| entry.kind == "business")
            || self.workspace_name.as_deref().map(|name| !name.is_empty()).unwrap_or(false)
    }

    pub fn current_managed_workspace(&self) -> Option<&ManagedWorkspace> {
        self.workspaces.iter().find(|entry| entry.current)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BusinessRevocationState {
    pub modal_open: bool,
    pub logout_pending: bool,
}

impl BusinessRevocationState {
    pub fn handle_business_membership_revoked(&mut self) -> bool {
        if self.logout_pending {
            return false;
        }
        self.modal_open = true;
        self.logout_pending = true;
        true
    }

    pub fn acknowledge_business_membership_revoked(&mut self, logout_succeeded: bool) -> bool {
        if !logout_succeeded {
            return false;
        }
        self.logout_pending = false;
        self.modal_open = false;
        true
    }
}

#[derive(Default)]
pub struct AuthHooks {
    pub on_auth_changed: Option<Box<dyn FnMut(bool)>>,
}

thread_local! {
    static AUTH_HOOKS: std::cell::RefCell<Option<AuthHooks>> =
        const { std::cell::RefCell::new(None) };
}

pub fn set_auth_hooks(hooks: Option<AuthHooks>) {
    AUTH_HOOKS.with(|slot| *slot.borrow_mut() = hooks);
}

#[derive(Clone, Debug, PartialEq)]
pub enum UserInfoFetchResult {
    Ok {
        user_info: Value,
        nickname: Option<String>,
        user_level: Option<String>,
        goods_version: Option<String>,
        workspace_name: Option<String>,
        is_free: bool,
    },
    Error {
        status: Option<u16>,
        error_code: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct GetAuthResponse {
    pub managed_provider_status: Option<String>,
    pub models_ready: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SwitchWorkspaceApiResult {
    Ok { warning: Option<String> },
    Error { error_code: Option<String>, message: String },
}

pub trait AuthApi {
    fn get_auth(&self) -> Result<GetAuthResponse, AuthError>;
    fn get_user_info(&self) -> Result<UserInfoFetchResult, AuthError>;
    fn list_managed_workspaces(&self) -> Result<ManagedWorkspacesResult, AuthError>;
    fn switch_managed_workspace(&self, target_kind: &str, business_id: Option<&str>) -> Result<SwitchWorkspaceApiResult, AuthError>;
    fn logout(&self) -> Result<(), AuthError>;
}

#[derive(Default)]
pub struct DesktopAuthApi;

fn auth_api_call(method: &str, args: Value) -> Result<Value, AuthError> {
    crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| api.call(method, &args)).map_err(|message| {
        let api_code = message.strip_prefix("api code ").and_then(|rest| rest.split_once(':')).and_then(|(code, _)| code.parse().ok())
            .or_else(|| message.strip_prefix("HTTP ").and_then(|rest| rest.split_once(':')).and_then(|(code, _)| code.parse().ok()));
        AuthError { api_code, message }
    })
}

impl AuthApi for DesktopAuthApi {
    fn get_auth(&self) -> Result<GetAuthResponse, AuthError> {
        let data = auth_api_call("getAuth", serde_json::json!([]))?;
        Ok(GetAuthResponse { models_ready: data.get("modelsReady").and_then(Value::as_bool) == Some(true),
            managed_provider_status: data.get("managedProvider").and_then(|provider| provider.get("status")).and_then(Value::as_str).map(str::to_string) })
    }
    fn get_user_info(&self) -> Result<UserInfoFetchResult, AuthError> {
        let data = auth_api_call("getUserInfo", serde_json::json!([]))?;
        if data.get("kind").and_then(Value::as_str) == Some("error") {
            return Ok(UserInfoFetchResult::Error { status: data.get("status").and_then(Value::as_u64).and_then(|status| u16::try_from(status).ok()),
                error_code: data.get("errorCode").and_then(Value::as_str).map(str::to_string) });
        }
        let user_info = data.get("userInfo").cloned().ok_or_else(|| AuthError { api_code: None, message: "userinfo response is missing userInfo".into() })?;
        let nickname = user_info.get("nickname").and_then(Value::as_str).map(str::to_string);
        let user_level = user_info.get("userLevel").map(|level| level.as_str().map(str::to_string).unwrap_or_else(|| level.to_string()));
        let goods_version = user_info.get("goodsVersion").map(|version| version.as_str().map(str::to_string).unwrap_or_else(|| version.to_string()));
        let workspace_name = user_info.get("workspaceName").and_then(Value::as_str).map(str::to_string);
        let numeric = |key: &str| user_info.get(key).and_then(|value| value.as_i64().or_else(|| value.as_str().and_then(|value| value.parse().ok())));
        let is_free = numeric("userLevel").is_some_and(|level| crate::packages::app_core::src::lib::plan_usage::isFreePlan(level, numeric("goodsVersion")));
        Ok(UserInfoFetchResult::Ok { user_info, nickname, user_level, goods_version, workspace_name, is_free })
    }
    fn list_managed_workspaces(&self) -> Result<ManagedWorkspacesResult, AuthError> {
        let data = auth_api_call("listManagedWorkspaces", serde_json::json!([]))?;
        if data.get("kind").and_then(Value::as_str) == Some("error") {
            return Ok(ManagedWorkspacesResult::Err { error_code: data.get("errorCode").and_then(Value::as_str).map(str::to_string), message: data.get("message").and_then(Value::as_str).unwrap_or("").to_string() });
        }
        let workspaces = data.get("workspaces").and_then(Value::as_array).ok_or_else(|| AuthError { api_code: None, message: "managed workspaces response is missing workspaces".into() })?;
        Ok(ManagedWorkspacesResult::Ok { workspaces: workspaces.iter().map(|workspace| ManagedWorkspace {
            key: workspace.get("key").and_then(Value::as_str).unwrap_or("").into(), name: workspace.get("name").and_then(Value::as_str).unwrap_or("").into(),
            kind: workspace.get("kind").and_then(Value::as_str).unwrap_or("").into(), current: workspace.get("current").and_then(Value::as_bool) == Some(true),
        }).collect() })
    }
    fn switch_managed_workspace(&self, target_kind: &str, business_id: Option<&str>) -> Result<SwitchWorkspaceApiResult, AuthError> {
        let mut target = serde_json::json!({ "kind": target_kind });
        if let Some(id) = business_id { target["businessId"] = serde_json::json!(id); }
        let data = auth_api_call("switchManagedWorkspace", serde_json::json!([target]))?;
        Ok(if data.get("kind").and_then(Value::as_str) == Some("error") {
            SwitchWorkspaceApiResult::Error { error_code: data.get("errorCode").and_then(Value::as_str).map(str::to_string), message: data.get("message").and_then(Value::as_str).unwrap_or("").into() }
        } else { SwitchWorkspaceApiResult::Ok { warning: data.get("warning").and_then(Value::as_str).map(str::to_string) } })
    }
    fn logout(&self) -> Result<(), AuthError> { auth_api_call("logout", serde_json::json!([])).map(|_| ()) }
}

pub trait AuthSideEffectHost {
    fn set_models_ready(&mut self, ready: bool);
    fn track(&mut self, event: &str, payload: Value);
    fn reload(&mut self) -> Result<(), String>;
    fn push_operation_failure(&mut self, operation: &str, message: &str);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopAuthSideEffectHost {
    pub models_ready: bool,
    pub reload_calls: u64,
    pub failures: Vec<(String, String)>,
}

fn desktop_auth_reload_flag() -> &'static std::sync::atomic::AtomicBool {
    static FLAG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    &FLAG
}

pub fn take_desktop_auth_reload_request() -> bool {
    desktop_auth_reload_flag().swap(false, std::sync::atomic::Ordering::AcqRel)
}

impl AuthSideEffectHost for DesktopAuthSideEffectHost {
    fn set_models_ready(&mut self, ready: bool) {
        self.models_ready = ready;
        super::models::models_store().set_models_ready(ready);
    }
    fn track(&mut self, event: &str, payload: Value) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, payload);
    }
    fn reload(&mut self) -> Result<(), String> {
        crate::packages::app_client::src::client::api::get_client_api()?;
        desktop_auth_reload_flag().store(true, std::sync::atomic::Ordering::Release);
        self.reload_calls += 1;
        Ok(())
    }
    fn push_operation_failure(&mut self, operation: &str, message: &str) {
        super::warnings::push_shared_operation_failure(operation, message, None);
        self.failures.push((operation.to_string(), message.to_string()));
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuthStoreState {
    pub managed_provider_status: Option<String>,
    pub managed_user_info: Option<Value>,
    pub user_info_state: String,
    pub managed_membership: Option<String>,
    pub managed_workspaces: Vec<ManagedWorkspace>,
    pub managed_workspaces_loaded: bool,
    pub managed_workspaces_loading: bool,
    pub managed_workspaces_error: Option<String>,
    pub switching_workspace_key: Option<String>,
    pub recent_workspace_keys: Vec<String>,
    pub revocation: BusinessRevocationState,
    pub auth_checked: bool,
    pub connect_issue: Option<String>,
    pub check_auth_flight: CheckAuthFlight,
    pub epoch: u64,
    pub user_info_fetch_generation: u64,
    pub workspaces_fetch_generation: u64,
    pub membership_flight_active: bool,
    pub silent_workspaces_refresh_active: bool,
}

impl AuthStoreState {
    pub fn clear_workspace_state(&mut self) {
        self.silent_workspaces_refresh_active = false;
        self.managed_workspaces.clear();
        self.managed_workspaces_loaded = false;
        self.managed_workspaces_loading = false;
        self.managed_workspaces_error = None;
        self.switching_workspace_key = None;
        workspace_switch_condition().notify_all();
        self.recent_workspace_keys.clear();
    }

    pub fn apply_committed_workspace_target(&mut self, target_key: &str, target_name: Option<&str>) {
        if !self.managed_workspaces.is_empty() {
            let has_target = self.managed_workspaces.iter().any(|e| e.key == target_key);
            if has_target {
                for entry in &mut self.managed_workspaces {
                    entry.current = entry.key == target_key;
                }
            } else {
                self.managed_workspaces.clear();
            }
        }
        if let Some(Value::Object(ref mut obj)) = self.managed_user_info {
            if target_key == "personal" {
                obj.remove("workspaceName");
            } else if let Some(name) = target_name {
                obj.insert("workspaceName".into(), Value::String(name.to_string()));
            }
        }
    }

    pub fn mark_auth_dirty(&mut self) {
        self.check_auth_flight.mark_dirty();
    }

    pub fn reset_auth(&mut self, keep_revoked_modal: bool) {
        self.epoch += 1;
        self.user_info_fetch_generation += 1;
        self.workspaces_fetch_generation += 1;
        self.check_auth_flight = CheckAuthFlight::default();
        self.membership_flight_active = false;
        self.silent_workspaces_refresh_active = false;
        self.managed_provider_status = None;
        self.managed_user_info = None;
        self.user_info_state = "idle".to_string();
        self.managed_membership = None;
        self.clear_workspace_state();
        if !keep_revoked_modal {
            self.revocation.modal_open = false;
            self.revocation.logout_pending = false;
        }
        self.auth_checked = false;
    }

    pub fn fetch_user_info(&mut self, api: &dyn AuthApi, host: &mut dyn AuthSideEffectHost, generation: u64) {
        let mut revoked = false;
        match api.get_user_info() {
            Ok(result) => {
                if generation != self.user_info_fetch_generation
                    || self.managed_provider_status.as_deref() != Some("authenticated")
                {
                    return;
                }
                match result {
                    UserInfoFetchResult::Ok { user_info, nickname, is_free, .. } => {
                        self.managed_user_info = Some(user_info);
                        self.user_info_state = "ready".to_string();
                        self.managed_membership = Some(if is_free { "free" } else { "member" }.to_string());
                        if !self.managed_workspaces.is_empty() {
                            self.managed_workspaces =
                                normalize_workspaces_with_nickname(&self.managed_workspaces, nickname.as_deref());
                        }
                    }
                    UserInfoFetchResult::Error { status, error_code } => {
                        self.managed_user_info = None;
                        self.user_info_state = "error".to_string();
                        self.managed_membership = if status == Some(402) { Some("free".to_string()) } else { None };
                        if is_business_membership_revoked_code(error_code.as_deref()) {
                            revoked = true;
                        }
                    }
                }
            }
            Err(_) => {
                if generation != self.user_info_fetch_generation
                    || self.managed_provider_status.as_deref() != Some("authenticated")
                {
                    return;
                }
                self.managed_user_info = None;
                self.user_info_state = "error".to_string();
                self.managed_membership = None;
            }
        }
        if revoked {
            self.revocation.handle_business_membership_revoked();
            self.reset_auth(true);
            self.start_revocation_cleanup(api, host);
        }
    }

    pub fn track_membership_flight(&mut self, api: &dyn AuthApi, host: &mut dyn AuthSideEffectHost, generation: u64) {
        self.user_info_state = "loading".to_string();
        self.membership_flight_active = true;
        self.fetch_user_info(api, host, generation);
        self.membership_flight_active = false;
    }

    pub fn probe_membership(&mut self, api: &dyn AuthApi, host: &mut dyn AuthSideEffectHost) {
        if self.managed_provider_status.as_deref() != Some("authenticated") {
            return;
        }
        if self.switching_workspace_key.is_none() {
            if !self.managed_workspaces_loaded {
                if !self.managed_workspaces_loading {
                    self.reload_managed_workspaces(api, host, false);
                }
            } else {
                self.reload_managed_workspaces(api, host, true);
            }
        }
        if self.membership_flight_active {
            return;
        }
        self.user_info_fetch_generation += 1;
        let gen = self.user_info_fetch_generation;
        self.track_membership_flight(api, host, gen);
    }

    pub fn run_silent_workspaces_refresh(&mut self, api: &dyn AuthApi, host: &mut dyn AuthSideEffectHost) {
        if self.switching_workspace_key.is_some()
            || self.managed_workspaces_loading
            || self.silent_workspaces_refresh_active
        {
            return;
        }
        self.workspaces_fetch_generation += 1;
        let generation = self.workspaces_fetch_generation;
        self.silent_workspaces_refresh_active = true;
        if let Ok(ws_result) = api.list_managed_workspaces() {
            if generation == self.workspaces_fetch_generation
                && self.managed_provider_status.as_deref() == Some("authenticated")
                && self.switching_workspace_key.is_none()
            {
                let nickname = self
                    .managed_user_info
                    .as_ref()
                    .and_then(|v| v.get("nickname"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let applied = apply_workspaces_result(&ws_result, nickname.as_deref(), &self.recent_workspace_keys);
                if matches!(ws_result, ManagedWorkspacesResult::Ok { .. }) {
                    self.managed_workspaces = applied.workspaces;
                    self.managed_workspaces_loaded = applied.loaded;
                    self.managed_workspaces_error = applied.error;
                    self.recent_workspace_keys = applied.recent;
                } else if applied.revoked {
                    self.revocation.handle_business_membership_revoked();
                    self.reset_auth(true);
                    self.start_revocation_cleanup(api, host);
                }
            }
        }
        self.silent_workspaces_refresh_active = false;
    }

    pub fn reload_managed_workspaces(&mut self, api: &dyn AuthApi, host: &mut dyn AuthSideEffectHost, silent: bool) {
        if self.managed_provider_status.as_deref() != Some("authenticated") {
            return;
        }
        if silent && self.managed_workspaces_loaded {
            self.run_silent_workspaces_refresh(api, host);
            return;
        }
        self.silent_workspaces_refresh_active = false;
        self.workspaces_fetch_generation += 1;
        let generation = self.workspaces_fetch_generation;
        self.managed_workspaces_loading = true;
        let nickname = self
            .managed_user_info
            .as_ref()
            .and_then(|v| v.get("nickname"))
            .and_then(Value::as_str)
            .map(str::to_string);
        match api.list_managed_workspaces() {
            Ok(ws_result) => {
                if generation == self.workspaces_fetch_generation
                    && self.managed_provider_status.as_deref() == Some("authenticated")
                {
                    let applied = apply_workspaces_result(&ws_result, nickname.as_deref(), &self.recent_workspace_keys);
                    self.managed_workspaces_error = applied.error;
                    if applied.loaded {
                        self.managed_workspaces = applied.workspaces;
                        self.managed_workspaces_loaded = true;
                        self.recent_workspace_keys = applied.recent;
                    }
                    if applied.revoked {
                        self.revocation.handle_business_membership_revoked();
                        self.reset_auth(true);
                        self.start_revocation_cleanup(api, host);
                    }
                }
            }
            Err(err) => {
                if generation == self.workspaces_fetch_generation
                    && self.managed_provider_status.as_deref() == Some("authenticated")
                {
                    self.managed_workspaces_error = Some(err.message);
                }
            }
        }
        if generation == self.workspaces_fetch_generation {
            self.managed_workspaces_loading = false;
        }
    }

    pub fn wait_for_workspace_switch(&self) -> bool {
        self.switching_workspace_key.is_some()
    }

    pub fn run_switch_managed_workspace(
        &mut self,
        api: &dyn AuthApi,
        host: &mut dyn AuthSideEffectHost,
        target_kind: &str,
        business_id: Option<&str>,
        display_name: Option<&str>,
    ) -> SwitchManagedWorkspaceOutcome {
        let switch_epoch = self.epoch;
        let target_key = if target_kind == "personal" {
            "personal".to_string()
        } else {
            format!("business:{}", business_id.unwrap_or(""))
        };
        let prev_key = self.managed_workspaces.iter().find(|w| w.current).map(|w| w.key.clone());
        let from_type = if self.managed_workspaces.iter().any(|w| w.current && w.kind == "business") {
            "enterprise"
        } else {
            "personal"
        };
        let to_type = if target_kind == "business" { "enterprise" } else { "personal" };

        self.switching_workspace_key = Some(target_key.clone());
        self.workspaces_fetch_generation += 1;
        self.silent_workspaces_refresh_active = false;
        self.managed_workspaces_loading = false;

        let outcome = match api.switch_managed_workspace(target_kind, business_id) {
            Ok(SwitchWorkspaceApiResult::Error { error_code, message }) => {
                if is_business_membership_revoked_code(error_code.as_deref()) {
                    self.revocation.handle_business_membership_revoked();
                    self.reset_auth(true);
                    self.start_revocation_cleanup(api, host);
                    SwitchManagedWorkspaceOutcome::Failed { revoked: Some(true), errorCode: None, message: None }
                } else {
                    SwitchManagedWorkspaceOutcome::Failed { revoked: None, errorCode: error_code, message: Some(message) }
                }
            }
            Err(err) => {
                SwitchManagedWorkspaceOutcome::Failed { revoked: None, errorCode: None, message: Some(err.message) }
            }
            Ok(SwitchWorkspaceApiResult::Ok { warning }) => {
                if switch_epoch != self.epoch || self.managed_provider_status.as_deref() != Some("authenticated") {
                    SwitchManagedWorkspaceOutcome::Failed {
                        revoked: Some(self.revocation.modal_open),
                        errorCode: None,
                        message: None,
                    }
                } else {
                    host.track(
                        "identity_switch",
                        serde_json::json!({
                            "from_type": from_type,
                            "to_type": to_type,
                            "enterprise_id": if target_kind == "business" { business_id.unwrap_or("") } else { "" },
                        }),
                    );
                    self.recent_workspace_keys = record_recent_workspace_key(&self.recent_workspace_keys, prev_key.as_deref());
                    self.recent_workspace_keys = record_recent_workspace_key(&self.recent_workspace_keys, Some(&target_key));
                    self.apply_committed_workspace_target(&target_key, display_name);
                    self.managed_workspaces_error = None;
                    self.user_info_fetch_generation += 1;
                    let gen = self.user_info_fetch_generation;
                    self.track_membership_flight(api, host, gen);
                    self.reload_managed_workspaces(api, host, false);
                    let _ = self.run_check_auth(api, host, switch_epoch, true);
                    let mut warnings = Vec::new();
                    if let Some(w) = warning {
                        warnings.push(w);
                    }
                    if let Some(ref e) = self.managed_workspaces_error {
                        warnings.push(e.clone());
                    }
                    if let Err(err) = host.reload() {
                        warnings.push(err);
                    }
                    let joined = if warnings.is_empty() { None } else { Some(warnings.join(" ")) };
                    SwitchManagedWorkspaceOutcome::Ok { warning: joined }
                }
            }
        };

        if self.switching_workspace_key.as_deref() == Some(target_key.as_str()) {
            self.switching_workspace_key = None;
            workspace_switch_condition().notify_all();
        }
        outcome
    }

    pub fn switch_managed_workspace(
        &mut self,
        api: &dyn AuthApi,
        host: &mut dyn AuthSideEffectHost,
        target_kind: &str,
        business_id: Option<&str>,
        display_name: Option<&str>,
    ) -> SwitchManagedWorkspaceOutcome {
        if self.switching_workspace_key.is_some()
            || self.managed_provider_status.as_deref() != Some("authenticated")
        {
            return SwitchManagedWorkspaceOutcome::Failed { revoked: None, errorCode: None, message: None };
        }
        self.run_switch_managed_workspace(api, host, target_kind, business_id, display_name)
    }

    pub fn start_revocation_cleanup(&mut self, api: &dyn AuthApi, host: &mut dyn AuthSideEffectHost) {
        if let Err(err) = api.logout() {
            host.push_operation_failure("logout", &err.message);
            return;
        }
        self.revocation.logout_pending = false;
        self.reset_auth(true);
        let _ = self.check_auth(api, host);
        let _ = host.reload();
    }

    pub fn run_check_auth(
        &mut self,
        api: &dyn AuthApi,
        host: &mut dyn AuthSideEffectHost,
        flight_epoch: u64,
        skip_membership_probe: bool,
    ) -> AuthCheckResult {
        match api.get_auth() {
            Ok(result) => {
                if flight_epoch != self.epoch {
                    return AuthCheckResult::Retry;
                }
                self.managed_provider_status = result.managed_provider_status;
                self.auth_checked = true;
                host.set_models_ready(result.models_ready);
                let effects = auth_side_effects(
                    self.managed_provider_status.as_deref() == Some("authenticated"),
                    skip_membership_probe,
                    self.switching_workspace_key.is_some(),
                );
                if effects.probe_membership {
                    self.user_info_fetch_generation += 1;
                    let gen = self.user_info_fetch_generation;
                    self.track_membership_flight(api, host, gen);
                }
                if effects.reload_workspaces {
                    self.reload_managed_workspaces(api, host, false);
                }
                if effects.clear_managed_state {
                    self.user_info_fetch_generation += 1;
                    self.workspaces_fetch_generation += 1;
                    self.managed_user_info = None;
                    self.user_info_state = "idle".to_string();
                    self.managed_membership = None;
                    self.clear_workspace_state();
                }
                self.connect_issue = None;
                AuthCheckResult::Proceed
            }
            Err(err) => {
                let classified = classify_auth_result(flight_epoch, self.epoch, Err(&err));
                if classified == AuthCheckResult::ServerAuthRequired {
                    self.connect_issue = None;
                } else if flight_epoch == self.epoch {
                    self.connect_issue = Some(err.message);
                }
                classified
            }
        }
    }

    pub fn join_trailing_auth(&mut self, api: &dyn AuthApi, host: &mut dyn AuthSideEffectHost) -> AuthCheckResult {
        if self.check_auth_flight.flight.is_none() {
            return self.check_auth(api, host);
        }
        AuthCheckResult::Proceed
    }

    pub fn check_auth(&mut self, api: &dyn AuthApi, host: &mut dyn AuthSideEffectHost) -> AuthCheckResult {
        match self.check_auth_flight.call() {
            FlightDecision::JoinExisting => self.join_trailing_auth(api, host),
            FlightDecision::Launch { flight } => {
                let mut result = self.run_check_auth(api, host, self.epoch, false);
                if self.check_auth_flight.settle(flight).is_some() {
                    result = self.check_auth(api, host);
                }
                result
            }
        }
    }

    pub fn logout(&mut self, api: &dyn AuthApi, host: &mut dyn AuthSideEffectHost) {
        if let Err(err) = api.logout() {
            host.push_operation_failure("logout", &err.message);
            return;
        }
        host.track("logout", serde_json::json!({}));
        self.reset_auth(false);
        let _ = self.check_auth(api, host);
        let _ = host.reload();
    }
}

pub fn auth_store() -> std::sync::Arc<std::sync::Mutex<AuthStoreState>> {
    static STORE: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<AuthStoreState>>> = std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(AuthStoreState::default()))).clone()
}

fn workspace_switch_condition() -> &'static std::sync::Condvar {
    static CONDITION: std::sync::Condvar = std::sync::Condvar::new();
    &CONDITION
}

pub fn wait_for_managed_workspace_switch() -> bool {
    wait_for_managed_workspace_switch_while(&|| true)
}

pub fn wait_for_managed_workspace_switch_while(live: &dyn Fn() -> bool) -> bool {
    let store = auth_store();
    let mut state = store.lock().unwrap_or_else(|error| error.into_inner());
    let switched = state.switching_workspace_key.is_some();
    while state.switching_workspace_key.is_some() {
        if !live() { return false; }
        state = workspace_switch_condition().wait_timeout(state, std::time::Duration::from_millis(50)).unwrap_or_else(|error| error.into_inner()).0;
    }
    live() && (!switched || !state.revocation.modal_open)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(key: &str, name: &str, kind: &str, current: bool) -> ManagedWorkspace {
        ManagedWorkspace { key: key.into(), name: name.into(), kind: kind.into(), current }
    }

    #[core::prelude::v1::test]
    fn normalizes_nicknames_and_recents() {
        let list = vec![workspace("p", "Personal", "personal", true), workspace("b", "Biz", "business", false)];
        assert_eq!(normalize_workspaces_with_nickname(&list, Some("  Alice "))[0].name, "Alice");
        assert_eq!(normalize_workspaces_with_nickname(&list, Some("Biz"))[1].name, "Biz");
        assert_eq!(normalize_workspaces_with_nickname(&list, Some("Biz"))[0].name, "Biz");
        assert_eq!(normalize_workspaces_with_nickname(&list, Some("  ")), list);
        assert_eq!(normalize_workspaces_with_nickname(&list, None), list);

        let recent = vec!["a".to_string(), "b".to_string()];
        assert_eq!(record_recent_workspace_key(&recent, Some("b")), vec!["b".to_string(), "a".to_string()]);
        assert_eq!(record_recent_workspace_key(&recent, None), recent);
        assert_eq!(record_recent_workspace_key(&recent, Some("")), recent);
        let many: Vec<String> = (0..12).map(|i| format!("k{i}")).collect();
        let capped = record_recent_workspace_key(&many, Some("new"));
        assert_eq!(capped.len(), MAX_RECENT_WORKSPACE_KEYS);
        assert_eq!(capped[0], "new");
    }

    #[core::prelude::v1::test]
    fn applies_workspace_results() {
        let nickname = Some("Nick");
        let ok = ManagedWorkspacesResult::Ok { workspaces: vec![workspace("p", "Personal", "personal", true)] };
        let applied = apply_workspaces_result(&ok, nickname, &[]);
        assert!(applied.loaded);
        assert!(!applied.revoked);
        assert_eq!(applied.workspaces[0].name, "Nick");
        let err = ManagedWorkspacesResult::Err { error_code: Some("40310".into()), message: "gone".into() };
        let applied = apply_workspaces_result(&err, nickname, &[]);
        assert!(applied.revoked);
        assert_eq!(applied.error.as_deref(), Some("gone"));
        assert!(!applied.loaded);
        let other = ManagedWorkspacesResult::Err { error_code: Some("500".into()), message: "x".into() };
        assert!(!apply_workspaces_result(&other, nickname, &[]).revoked);
        assert!(is_business_membership_revoked_code(Some("40310")));
        assert!(!is_business_membership_revoked_code(None));
    }

    #[core::prelude::v1::test]
    fn classifies_auth_results_and_side_effects() {
        assert_eq!(classify_auth_result(2, 1, Ok(())), AuthCheckResult::Retry);
        assert_eq!(classify_auth_result(1, 1, Ok(())), AuthCheckResult::Proceed);
        let unauthorized = AuthError { api_code: Some(401), message: "u".into() };
        assert_eq!(classify_auth_result(1, 1, Err(&unauthorized)), AuthCheckResult::ServerAuthRequired);
        let server = AuthError { api_code: Some(SERVER_AUTH_UNAUTHORIZED_CODE), message: "u".into() };
        assert_eq!(classify_auth_result(1, 1, Err(&server)), AuthCheckResult::ServerAuthRequired);
        let offline = AuthError { api_code: None, message: "offline".into() };
        assert_eq!(classify_auth_result(1, 1, Err(&offline)), AuthCheckResult::Retry);

        let signed_out = auth_side_effects(false, false, false);
        assert!(signed_out.clear_managed_state && !signed_out.probe_membership);
        let signed_in = auth_side_effects(true, false, false);
        assert!(signed_in.probe_membership && signed_in.reload_workspaces);
        let switching = auth_side_effects(true, false, true);
        assert!(!switching.probe_membership && !switching.reload_workspaces);
        let skipped = auth_side_effects(true, true, false);
        assert!(!skipped.probe_membership);
    }

    #[core::prelude::v1::test]
    fn tracks_single_flight_check_auth() {
        let mut flights = CheckAuthFlight::default();
        let FlightDecision::Launch { flight: first } = flights.call() else {
            panic!("expected launch");
        };
        assert_eq!(flights.call(), FlightDecision::JoinExisting);
        assert!(flights.dirty);
        // A newer launch supersedes; the older finally is ignored.
        assert_eq!(flights.settle(first), Some(2));
        assert_eq!(flights.settle(first), None);
        flights.mark_dirty();
        assert!(!flights.dirty, "no flight is running");
        let FlightDecision::Launch { flight: second } = flights.call() else {
            panic!("expected launch");
        };
        flights.mark_dirty();
        assert_eq!(flights.settle(second), Some(3));
        assert_eq!(flights.settle(second), None);
        assert!(!revoked_modal_after_reset(false));
        assert!(revoked_modal_after_reset(true));
    }

    #[core::prelude::v1::test]
    fn derives_auth_view() {
        let mut view = AuthView { managed_provider_status: Some("authenticated".into()), ..Default::default() };
        assert!(view.signed_in());
        assert!(!view.is_free());
        view.membership = Some("free".into());
        assert!(view.is_free());
        assert!(!view.has_business_workspace());
        view.workspaces = vec![workspace("b", "Biz", "business", true)];
        assert!(view.has_business_workspace());
        assert_eq!(view.current_managed_workspace().map(|w| w.key.as_str()), Some("b"));
        view.workspaces.clear();
        view.workspace_name = Some("Named".into());
        assert!(view.has_business_workspace());
        view.workspace_name = Some(String::new());
        assert!(!view.has_business_workspace());
        view.managed_provider_status = Some("anonymous".into());
        assert!(!view.signed_in());
    }

    #[core::prelude::v1::test]
    fn manages_business_membership_revocation_state_machine() {
        let mut rev = BusinessRevocationState::default();
        assert!(!rev.modal_open);
        assert!(rev.handle_business_membership_revoked());
        assert!(rev.modal_open && rev.logout_pending);
        assert!(!rev.acknowledge_business_membership_revoked(false));
        assert!(rev.modal_open);
        assert!(rev.acknowledge_business_membership_revoked(true));
        assert!(!rev.modal_open && !rev.logout_pending);
    }
}
