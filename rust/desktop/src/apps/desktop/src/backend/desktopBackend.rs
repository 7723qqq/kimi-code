//! Port of `apps/desktop/src/backend/desktopBackend.ts` (211 lines).
//!
//! The TS module is the Bun backend's lifecycle orchestrator: it resolves the
//! plugin Node fallback runner, starts the embedded KAP server, wires
//! telemetry / the telemetry inbox / the browser test endpoint, and exposes an
//! idempotent `close` plus the engine-stop and child-process helpers.
//!
//! The platform surface (process facts, the server itself, the native browser
//! host) is injectable through [`DesktopBackendHost`], so the option
//! normalization, identity defaults, auth choice, browser-test gating, close
//! idempotency (`Promise.allSettled` + `AggregateError`) and the stop-engine
//! flow are plain logic exercised by the tests below. The concrete host stays
//! in the desktop main process, which owns the real server.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Condvar, Mutex};

use crate::apps::desktop::src::backend::browser::browser_dialog_reminder::{
    register_browser_dialog_cleanup, SessionDeleteSource,
};
use crate::apps::desktop::src::backend::browser::browser_feature::HostBrowserFeature;
use crate::apps::desktop::src::backend::browser::browser_host_contract::HOST_BROWSER_SERVICE_ID;
use crate::apps::desktop::src::backend::browser::browser_test_endpoint::{
    start_browser_test_endpoint, BrowserImageLimits, BrowserTestEndpoint, BrowserTestHost,
};
use crate::apps::desktop::src::backend::browser::host_client::{
    DesktopBrowserHostClient, HostAgentControl,
};
use crate::apps::desktop::src::backend::diagnostics::inbox::{
    base64url, start_telemetry_inbox, TelemetryInbox,
};
use crate::apps::desktop::src::backend::diagnostics::telemetry::{
    wireDesktopTelemetry, DesktopTelemetryHandle, DesktopTelemetryIdentity, TelemetryCore,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/backend/desktopBackend.ts";
pub const TS_LINES: usize = 211;

pub const TS_FUNCTIONS: &[&str] = &["resolveDesktopPluginNodeRunner", "startDesktopBackend"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DesktopBackendAuth", "interface"),
    ("DesktopBackendOptions", "interface"),
    ("DesktopBackend", "interface"),
    ("DesktopPluginNodeRunnerProbe", "interface"),
    ("resolveDesktopPluginNodeRunner", "function"),
    ("startDesktopBackend", "function"),
];

/// `KIMI_NODE_FALLBACK_SUBCOMMAND` (agent-core-v2 `app/plugin/nodeFallback.ts`).
pub const KIMI_NODE_FALLBACK_SUBCOMMAND: &str = "__plugin_run_node";
/// The renderer origin every desktop CORS list starts with.
pub const RENDERER_ORIGIN: &str = "app://renderer";
/// `identity.displayName ?? 'Kimi Code Desktop'`.
pub const DEFAULT_HOST_DISPLAY_NAME: &str = "Kimi Code Desktop";
/// The environment variable gating the browser test endpoint.
pub const BROWSER_TEST_TOKEN_ENV: &str = "KIMI_BROWSER_TEST_TOKEN";

// ---------------------------------------------------------------------------
// Plugin Node fallback runner (resolveDesktopPluginNodeRunner).
// ---------------------------------------------------------------------------

/// `PluginNodeRunner`: the command and arguments that re-enter the backend
/// entry to run a plugin's Node entrypoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginNodeRunner {
    pub command: String,
    pub args: Vec<String>,
}

/// `DesktopPluginNodeRunnerProbe`: test/injectable stand-ins for `process`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopPluginNodeRunnerProbe {
    pub execPath: Option<String>,
    pub argv: Option<Vec<String>>,
    pub execArgv: Option<Vec<String>>,
    pub electronVersion: Option<String>,
}

/// The `process` facts the probe falls back to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcessFacts {
    pub exec_path: String,
    pub argv: Vec<String>,
    pub exec_argv: Vec<String>,
    pub electron_version: Option<String>,
}

impl ProcessFacts {
    /// The current process. `execArgv` has no Rust counterpart (it is Bun's
    /// runtime flags) and Electron never runs this binary, so both stay empty.
    pub fn current() -> Self {
        Self {
            exec_path: std::env::current_exe()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            argv: std::env::args().collect(),
            exec_argv: Vec::new(),
            electron_version: None,
        }
    }
}

/// `isVirtualBunfsEntry`: bun's compiled-binary virtual filesystem.
pub fn is_virtual_bunfs_entry(entry: &str) -> bool {
    if entry.starts_with("/$bunfs/") {
        return true;
    }
    let bytes = entry.as_bytes();
    bytes.len() >= 8
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
        && bytes[3].eq_ignore_ascii_case(&b'~')
        && bytes[4].eq_ignore_ascii_case(&b'B')
        && bytes[5].eq_ignore_ascii_case(&b'U')
        && bytes[6].eq_ignore_ascii_case(&b'N')
        && matches!(bytes[7], b'/' | b'\\')
}

/// `/(^|[\\/])entry\.(ts|mjs|js)$/`: the backend entry file name at a path
/// boundary.
pub fn is_entry_script(entry: &str) -> bool {
    ["entry.ts", "entry.mjs", "entry.js"].iter().any(|suffix| {
        entry
            .strip_suffix(suffix)
            .map(|prefix| prefix.is_empty() || prefix.ends_with('/') || prefix.ends_with('\\'))
            .unwrap_or(false)
    })
}

/// `resolveDesktopPluginNodeRunner`: the runner that re-executes `entry` with
/// the fallback subcommand, `None` under Electron and for a plain `node`
/// process.
pub fn resolve_desktop_plugin_node_runner(
    probe: &DesktopPluginNodeRunnerProbe,
    facts: &ProcessFacts,
) -> Option<PluginNodeRunner> {
    let electron_version = probe.electronVersion.clone().or_else(|| facts.electron_version.clone());
    if electron_version.is_some() {
        return None;
    }
    let exec_path = probe.execPath.clone().unwrap_or_else(|| facts.exec_path.clone());
    let argv = probe.argv.clone().unwrap_or_else(|| facts.argv.clone());
    let exec_argv = probe.execArgv.clone().unwrap_or_else(|| facts.exec_argv.clone());
    if let Some(entry) = argv.get(1) {
        if !is_virtual_bunfs_entry(entry) && is_entry_script(entry) {
            let mut args = exec_argv;
            args.push(entry.clone());
            args.push(KIMI_NODE_FALLBACK_SUBCOMMAND.to_string());
            return Some(PluginNodeRunner { command: exec_path, args });
        }
    }
    let exec_name = path_basename(&exec_path).to_lowercase();
    if !exec_name.starts_with("node") {
        return Some(PluginNodeRunner {
            command: exec_path,
            args: vec![KIMI_NODE_FALLBACK_SUBCOMMAND.to_string()],
        });
    }
    None
}

/// The TS name of [`resolve_desktop_plugin_node_runner`].
pub fn resolveDesktopPluginNodeRunner(
    probe: &DesktopPluginNodeRunnerProbe,
    facts: &ProcessFacts,
) -> Option<PluginNodeRunner> {
    resolve_desktop_plugin_node_runner(probe, facts)
}

// ---------------------------------------------------------------------------
// Auth (DesktopBackendAuth + the private tokenService).
// ---------------------------------------------------------------------------

/// `DesktopBackendAuth`; the TS `Promise<boolean>` is synchronous in this
/// crate's host layer.
pub trait DesktopBackendAuth: Send + Sync {
    /// `getToken()`.
    fn get_token(&self) -> String;
    /// `isValid(candidate)`.
    fn is_valid(&self, candidate: &str) -> bool;
}

/// `tokenService(token)`: the fixed-token auth used when no token option was
/// passed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedTokenAuth {
    token: String,
}

impl FixedTokenAuth {
    pub fn new(token: impl Into<String>) -> Self {
        Self { token: token.into() }
    }
}

impl DesktopBackendAuth for FixedTokenAuth {
    fn get_token(&self) -> String {
        self.token.clone()
    }
    fn is_valid(&self, candidate: &str) -> bool {
        candidate == self.token
    }
}

/// `tokenService(token)`.
pub fn token_service(token: &str) -> Arc<dyn DesktopBackendAuth> {
    Arc::new(FixedTokenAuth::new(token))
}

impl DesktopBackendAuth for crate::apps::desktop::src::backend::auth::DesktopBackendAuth {
    fn get_token(&self) -> String {
        crate::apps::desktop::src::backend::auth::DesktopBackendAuth::get_token(self)
    }
    fn is_valid(&self, candidate: &str) -> bool {
        crate::apps::desktop::src::backend::auth::DesktopBackendAuth::is_valid(self, candidate)
    }
}

/// The three-way auth selection of `startDesktopBackend`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthChoice {
    Provided,
    FixedToken,
    HomeTokenFile,
}

/// `options.authTokenService ?? (options.token === undefined
/// ? tokenService(token)
/// : createDesktopAuthTokenService(options.homeDir ?? resolveKimiHome(), options.token))`.
pub fn auth_choice(options: &DesktopBackendOptions) -> AuthChoice {
    if options.authTokenService.is_some() {
        AuthChoice::Provided
    } else if options.token.is_none() {
        AuthChoice::FixedToken
    } else {
        AuthChoice::HomeTokenFile
    }
}

// ---------------------------------------------------------------------------
// Identity and environment helpers.
// ---------------------------------------------------------------------------

/// `ServerHostIdentity` (kap-server): the base host identity plus the optional
/// display name and reply style guide.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerHostIdentity {
    pub productName: String,
    pub version: String,
    pub platform: String,
    pub displayName: Option<String>,
    pub replyStyleGuide: Option<String>,
}

impl ServerHostIdentity {
    /// `{ ...identity, displayName: identity.displayName ?? 'Kimi Code Desktop' }`.
    pub fn with_default_display_name(mut self) -> Self {
        if self.displayName.is_none() {
            self.displayName = Some(DEFAULT_HOST_DISPLAY_NAME.to_string());
        }
        self
    }

    /// The base `KimiHostIdentity` fields.
    pub fn base_identity(&self) -> KimiHostIdentity {
        KimiHostIdentity {
            product_name: self.productName.clone(),
            version: self.version.clone(),
            platform: self.platform.clone(),
        }
    }
}

/// `process.platform` names from the Rust OS constant.
pub fn process_platform(os: &str) -> String {
    match os {
        "windows" => "win32".to_string(),
        "macos" => "darwin".to_string(),
        other => other.to_string(),
    }
}

/// The default identity: `{ productName: 'kimi-code-desktop',
/// version: options.serverVersion ?? '0.0.0', platform: `desktop-${process.platform}` }`.
pub fn default_host_identity(server_version: Option<&str>, platform: &str) -> ServerHostIdentity {
    ServerHostIdentity {
        productName: crate::apps::desktop::src::shared::identity::DESKTOP_PRODUCT_NAME.to_string(),
        version: server_version.unwrap_or("0.0.0").to_string(),
        platform: format!("desktop-{platform}"),
        displayName: None,
        replyStyleGuide: None,
    }
}

/// `corsOrigins: ['app://renderer', ...(options.corsOrigins ?? [])]`.
pub fn cors_origins(extra: Option<&[String]>) -> Vec<String> {
    let mut origins = vec![RENDERER_ORIGIN.to_string()];
    if let Some(extra) = extra {
        origins.extend(extra.iter().cloned());
    }
    origins
}

/// `Record<string, string | undefined>`: an absent key and a key set to
/// `undefined` are both `None`.
pub type BackendEnv = BTreeMap<String, Option<String>>;

pub fn env_value<'a>(env: &'a BackendEnv, key: &str) -> Option<&'a str> {
    env.get(key).and_then(|value| value.as_deref())
}

/// `options.debugEndpoints === true ? env['KIMI_BROWSER_TEST_TOKEN'] : undefined`
/// with the later `!== undefined && !== ''` guard.
pub fn browser_test_token(debug_endpoints: Option<bool>, env: &BackendEnv) -> Option<String> {
    if debug_endpoints != Some(true) {
        return None;
    }
    env_value(env, BROWSER_TEST_TOKEN_ENV)
        .filter(|token| !token.is_empty())
        .map(str::to_string)
}

/// `logLevel?: 'silent' | 'error' | 'warn' | 'info' | 'debug'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerLogLevel {
    Silent,
    Error,
    Warn,
    Info,
    Debug,
}

impl Default for ServerLogLevel {
    fn default() -> Self {
        Self::Silent
    }
}

impl ServerLogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Silent => "silent",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }
}

// ---------------------------------------------------------------------------
// Agent-core scope surface.
// ---------------------------------------------------------------------------

/// The agent-core `Scope` surface the backend lifecycle reads.
pub trait BackendCore {
    /// `accessor.get(ITelemetryService)`, carried by [`TelemetryCore`].
    fn telemetry_core(&self) -> Option<Arc<dyn TelemetryCore>> {
        None
    }
    /// `accessor.get(IImageLimitsService)`.
    fn image_limits(&self) -> Option<Arc<dyn BrowserImageLimits>> {
        None
    }
    /// `accessor.get(ISessionManager)`.
    fn session_manager(&self) -> Option<Arc<dyn BackendSessionManager>> {
        None
    }
    /// `accessor.get(IEnvironmentService)`.
    fn environment_service(&self) -> Option<Arc<dyn BackendEnvironmentService>> {
        None
    }
    /// `onWillDeleteSession` (used by `registerBrowserDialogCleanup`).
    fn on_will_delete_session(&self, _callback: Box<dyn Fn(&str)>) -> Option<Box<dyn Fn()>> {
        None
    }
    /// `core.dispose()`.
    fn dispose(&self);
}

/// One `ISessionManager` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendSession {
    pub id: String,
}

pub trait BackendSessionManager {
    fn list(&self) -> Vec<BackendSession>;
    fn close(&self, session_id: &str) -> Result<(), String>;
}

pub trait BackendEnvironmentService {
    /// `killTrackedProcessesSync()`.
    fn kill_tracked_processes_sync(&self);
}

/// `hostBridges` (`HostBridgeManager`).
pub trait HostBridges {
    /// `recover()`.
    fn recover(&self);
}

/// The running server handle (`RunningServer`).
pub trait BackendServerHandle {
    fn host(&self) -> &str;
    fn port(&self) -> u16;
    fn core(&self) -> Arc<dyn BackendCore>;
    fn host_bridges(&self) -> Arc<dyn HostBridges>;
    /// `close()`.
    fn close(&self) -> Result<(), String>;
}

/// One `seeds` entry: `[[IHostBrowser, nativeHost]]`.
#[derive(Clone)]
pub struct BackendSeed {
    pub service_id: &'static str,
    pub host: Arc<dyn NativeBrowserHost>,
}

impl BackendSeed {
    pub fn host_browser(host: Arc<dyn NativeBrowserHost>) -> Self {
        Self { service_id: HOST_BROWSER_SERVICE_ID, host }
    }
}

/// The object `createDesktopBrowserHost` returns, reduced to what this
/// orchestrator and the test endpoint need. It must be usable from the
/// endpoint thread, hence `Send + Sync`.
pub trait NativeBrowserHost: Send + Sync {
    /// `dispose()`.
    fn dispose(&self);
    /// `IHostBrowser.run(request)`.
    fn run(
        &self,
        _session_id: &str,
        _args: Value,
        _signal: &AtomicBool,
        _image_max_edge_px: u32,
    ) -> Result<Value, String> {
        Err("browser host run is unavailable".to_string())
    }
}

#[derive(Default)]
pub struct DesktopNativeBrowserHost {
    pub disposed: AtomicBool,
    pub delegate: Option<Arc<dyn NativeBrowserHost>>,
}

impl NativeBrowserHost for DesktopNativeBrowserHost {
    fn dispose(&self) {
        self.disposed.store(true, Ordering::SeqCst);
        if let Some(inner) = &self.delegate {
            inner.dispose();
        }
    }
    fn run(
        &self,
        session_id: &str,
        args: Value,
        signal: &AtomicBool,
        image_max_edge_px: u32,
    ) -> Result<Value, String> {
        if self.disposed.load(Ordering::SeqCst) {
            return Err("browser host has been disposed".to_string());
        }
        if let Some(inner) = &self.delegate {
            inner.run(session_id, args, signal, image_max_edge_px)
        } else {
            Err("browser host run is unavailable".to_string())
        }
    }
}

/// `DesktopBrowserAgentControl` (`browser-tool.ts`).
pub trait BrowserAgentControl: Send + Sync {
    fn enabled(&self) -> bool;
    /// `onDidChange(listener)` returns the unsubscribe.
    fn on_did_change(&self, listener: Arc<dyn Fn(bool) + Send + Sync>) -> Box<dyn Fn() + Send + Sync>;
}

/// Adapts the host client's `HostAgentControl` to [`BrowserAgentControl`].
pub struct HostAgentControlAdapter {
    control: Arc<HostAgentControl>,
}

impl BrowserAgentControl for HostAgentControlAdapter {
    fn enabled(&self) -> bool {
        self.control.enabled()
    }
    fn on_did_change(&self, listener: Arc<dyn Fn(bool) + Send + Sync>) -> Box<dyn Fn() + Send + Sync> {
        let subscription = self.control.on_did_change(listener);
        Box::new(move || {
            subscription.unsubscribe();
        })
    }
}

/// `DesktopBrowserHostClient`: the bridge to the Electron browser host.
pub trait BrowserHostBridge {
    /// `refresh()`.
    fn refresh(&self) -> Result<(), String>;
    /// `forgetSession(sessionId)`.
    fn forget_session(&self, session_id: &str);
    fn agent_control(&self) -> Arc<dyn BrowserAgentControl>;
    fn subagent_control(&self) -> Arc<dyn BrowserAgentControl>;
}

impl BrowserHostBridge for DesktopBrowserHostClient {
    fn refresh(&self) -> Result<(), String> {
        DesktopBrowserHostClient::refresh(self).map_err(|error| error.message)
    }
    fn forget_session(&self, session_id: &str) {
        DesktopBrowserHostClient::forget_session(self, session_id);
    }
    fn agent_control(&self) -> Arc<dyn BrowserAgentControl> {
        Arc::new(HostAgentControlAdapter { control: self.agent_control.clone() })
    }
    fn subagent_control(&self) -> Arc<dyn BrowserAgentControl> {
        Arc::new(HostAgentControlAdapter { control: self.subagent_control.clone() })
    }
}

struct CoreDeleteSource(Arc<dyn BackendCore>);

impl SessionDeleteSource for CoreDeleteSource {
    fn on_will_delete_session(&self, callback: Box<dyn Fn(&str)>) -> Option<Box<dyn Fn()>> {
        self.0.on_will_delete_session(callback)
    }
}

// ---------------------------------------------------------------------------
// Server start options.
// ---------------------------------------------------------------------------

/// The `startServer({...})` argument assembled by `startDesktopBackend`.
#[derive(Clone)]
pub struct ServerStartOptions {
    pub host: String,
    pub port: u16,
    pub home_dir: String,
    pub web_assets_dir: Option<String>,
    pub server_version: Option<String>,
    pub client_kind: String,
    pub env: BackendEnv,
    pub log_level: ServerLogLevel,
    pub host_identity: ServerHostIdentity,
    pub cors_origins: Vec<String>,
    pub auth_token_service: Arc<dyn DesktopBackendAuth>,
    pub disable_auth: Option<bool>,
    pub debug_endpoints: Option<bool>,
    pub plugin_node_runner: Option<PluginNodeRunner>,
    pub seeds: Vec<BackendSeed>,
    pub features: Vec<HostBrowserFeature>,
}

// ---------------------------------------------------------------------------
// Options and handle.
// ---------------------------------------------------------------------------

/// `DesktopBackendOptions`. Every field is optional, like the TS interface.
#[derive(Default)]
pub struct DesktopBackendOptions {
    pub homeDir: Option<String>,
    pub webAssetsDir: Option<String>,
    pub corsOrigins: Option<Vec<String>>,
    pub debugEndpoints: Option<bool>,
    pub serverVersion: Option<String>,
    pub identity: Option<ServerHostIdentity>,
    pub token: Option<String>,
    pub authTokenService: Option<Arc<dyn DesktopBackendAuth>>,
    pub disableAuth: Option<bool>,
    pub logLevel: Option<ServerLogLevel>,
    pub browserHost: Option<Arc<dyn BrowserHostBridge>>,
    pub telemetry: Option<DesktopTelemetryIdentity>,
    pub env: Option<BackendEnv>,
}

/// `{ url: inbox.url, token: inbox.token }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelemetryHandshake {
    pub url: String,
    pub token: String,
}

/// `{ url: browserTestEndpoint.url }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserTestEndpointInfo {
    pub url: String,
}

/// `DesktopBackend`: the started backend handle.
pub struct DesktopBackend {
    pub origin: String,
    pub port: u16,
    pub token: String,
    pub telemetry: Option<TelemetryHandshake>,
    pub browserTestEndpoint: Option<BrowserTestEndpointInfo>,
    /// `handle`: the permanent server reference used by the engine helpers.
    server: Arc<dyn BackendServerHandle>,
    /// `environments`: read once at start, before the scope is disposed.
    environment: Option<Arc<dyn BackendEnvironmentService>>,
    resources: Arc<BackendResources>,
}

impl DesktopBackend {
    /// `close()`: idempotent; the first caller runs the cleanup and every
    /// later caller gets the same outcome.
    pub fn close(&self) -> Result<(), AggregateError> {
        self.resources.close()
    }

    /// `killChildProcessesSync()`: dispose the scope, then kill the tracked
    /// child processes.
    pub fn kill_child_processes_sync(&self) {
        self.server.core().dispose();
        if let Some(environment) = &self.environment {
            environment.kill_tracked_processes_sync();
        }
    }

    /// `stopEngine()`: close every session, always kill the child processes,
    /// and aggregate the close failures.
    pub fn stop_engine(&self) -> Result<(), AggregateError> {
        let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.close_all_sessions()));
        self.kill_child_processes_sync();
        match attempt {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    fn close_all_sessions(&self) -> Result<(), AggregateError> {
        let mut failures: Vec<String> = Vec::new();
        if let Some(manager) = self.server.core().session_manager() {
            for session in manager.list() {
                if let Err(reason) = manager.close(&session.id) {
                    failures.push(reason);
                }
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(AggregateError::new(failures, "Desktop engine stop failed to close sessions"))
        }
    }

    /// `recoverHosts()`.
    pub fn recover_hosts(&self) {
        self.server.host_bridges().recover();
    }

    /// The TS name of [`Self::kill_child_processes_sync`].
    pub fn killChildProcessesSync(&self) {
        self.kill_child_processes_sync()
    }

    /// The TS name of [`Self::stop_engine`].
    pub fn stopEngine(&self) -> Result<(), AggregateError> {
        self.stop_engine()
    }

    /// The TS name of [`Self::recover_hosts`].
    pub fn recoverHosts(&self) {
        self.recover_hosts()
    }
}

// ---------------------------------------------------------------------------
// AggregateError and the idempotent close gate.
// ---------------------------------------------------------------------------

/// The JS `AggregateError`: a message plus every collected reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AggregateError {
    pub errors: Vec<String>,
    pub message: String,
}

impl AggregateError {
    pub fn new(errors: Vec<String>, message: impl Into<String>) -> Self {
        Self { errors, message: message.into() }
    }
}

impl fmt::Display for AggregateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        for error in &self.errors {
            write!(f, ": {error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for AggregateError {}

fn lock<T>(cell: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    cell.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic".to_string()
    }
}

fn settle_action(failures: &mut Vec<String>, action: impl FnOnce()) {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(action)) {
        Ok(()) => {}
        Err(payload) => failures.push(panic_message(payload)),
    }
}

fn settle_result(failures: &mut Vec<String>, action: impl FnOnce() -> Result<(), String>) {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(action)) {
        Ok(Ok(())) => {}
        Ok(Err(error)) => failures.push(error),
        Err(payload) => failures.push(panic_message(payload)),
    }
}

enum CloseGateState {
    Idle,
    Running,
    Finished(Result<(), AggregateError>),
}

impl Default for CloseGateState {
    fn default() -> Self {
        Self::Idle
    }
}

/// `closePromise ??= closeImpl()`: run once, share the outcome.
#[derive(Default)]
struct CloseGate {
    state: Mutex<CloseGateState>,
    finished: Condvar,
}

impl CloseGate {
    fn run(&self, cleanup: impl FnOnce() -> Result<(), AggregateError>) -> Result<(), AggregateError> {
        let mut state = lock(&self.state);
        loop {
            match &*state {
                CloseGateState::Idle => break,
                CloseGateState::Running => {
                    state = self.finished.wait(state).unwrap_or_else(|poisoned| poisoned.into_inner());
                }
                CloseGateState::Finished(result) => return result.clone(),
            }
        }
        *state = CloseGateState::Running;
        drop(state);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(cleanup));
        let result = match outcome {
            Ok(result) => result,
            Err(payload) => {
                let message = panic_message(payload);
                let result = Err(AggregateError::new(vec![message.clone()], "Server cleanup failed"));
                let mut state = lock(&self.state);
                *state = CloseGateState::Finished(result.clone());
                self.finished.notify_all();
                std::panic::resume_unwind(Box::new(message));
            }
        };
        let mut state = lock(&self.state);
        *state = CloseGateState::Finished(result.clone());
        self.finished.notify_all();
        result
    }
}

/// Everything `closeImpl` disposes, in source order.
#[derive(Default)]
struct BackendResources {
    dialog_cleanup: Mutex<Option<Box<dyn Fn()>>>,
    telemetry: Mutex<Option<DesktopTelemetryHandle>>,
    inbox: Mutex<Option<TelemetryInbox>>,
    browser_test_endpoint: Mutex<Option<BrowserTestEndpoint>>,
    server: Mutex<Option<Arc<dyn BackendServerHandle>>>,
    native_host: Mutex<Option<Arc<dyn NativeBrowserHost>>>,
    close_gate: CloseGate,
}

impl BackendResources {
    fn close(&self) -> Result<(), AggregateError> {
        self.close_gate.run(|| self.dispose_all())
    }

    /// `Promise.allSettled([...])`: every disposal runs even when one fails,
    /// and the rejections become one `AggregateError('Server cleanup failed')`.
    fn dispose_all(&self) -> Result<(), AggregateError> {
        let mut failures: Vec<String> = Vec::new();
        let cleanup = lock(&self.dialog_cleanup).take();
        if let Some(cleanup) = cleanup {
            settle_action(&mut failures, cleanup);
        }
        let telemetry = lock(&self.telemetry).take();
        if let Some(telemetry) = telemetry {
            settle_action(&mut failures, || (telemetry.shutdown)());
        }
        let inbox = lock(&self.inbox).take();
        if let Some(inbox) = inbox {
            settle_action(&mut failures, || inbox.close());
        }
        let endpoint = lock(&self.browser_test_endpoint).take();
        if let Some(endpoint) = endpoint {
            settle_action(&mut failures, || endpoint.close());
        }
        let server = lock(&self.server).take();
        if let Some(server) = server {
            settle_result(&mut failures, || server.close());
        }
        let native_host = lock(&self.native_host).take();
        if let Some(native_host) = native_host {
            settle_action(&mut failures, || native_host.dispose());
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(AggregateError::new(failures, "Server cleanup failed"))
        }
    }
}

// ---------------------------------------------------------------------------
// Host surface.
// ---------------------------------------------------------------------------

/// The platform surface `startDesktopBackend` touches: `process` facts, the
/// embedded server, the browser host bridge and the side services. Every
/// method has a default except [`start_server`](Self::start_server), which
/// needs the real server of the desktop main process.
pub trait DesktopBackendHost {
    // Process facts.
    fn process_platform(&self) -> String {
        process_platform(std::env::consts::OS)
    }
    fn process_exec_path(&self) -> String {
        std::env::current_exe()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
    fn process_argv(&self) -> Vec<String> {
        std::env::args().collect()
    }
    fn process_exec_argv(&self) -> Vec<String> {
        Vec::new()
    }
    fn process_electron_version(&self) -> Option<String> {
        None
    }
    fn process_env(&self) -> BackendEnv {
        std::env::vars_os()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    Some(value.to_string_lossy().into_owned()),
                )
            })
            .collect()
    }
    fn process_facts(&self) -> ProcessFacts {
        ProcessFacts {
            exec_path: self.process_exec_path(),
            argv: self.process_argv(),
            exec_argv: self.process_exec_argv(),
            electron_version: self.process_electron_version(),
        }
    }
    /// `resolveKimiHome()`.
    fn resolve_kimi_home(&self) -> String {
        kimi_home().to_string_lossy().into_owned()
    }
    /// `randomBytes(32).toString('base64url')`.
    fn random_token(&self) -> String {
        let mut bytes = [0u8; 32];
        let _ = getrandom::fill(&mut bytes);
        base64url(&bytes)
    }

    // Side effects and services.
    /// `installGlobalProxyDispatcher()`.
    fn install_global_proxy_dispatcher(&mut self) {}
    /// `createDesktopAuthTokenService(homeDir, launchSecret)`.
    fn create_auth_token_service(&self, home_dir: &str, launch_secret: &str) -> Arc<dyn DesktopBackendAuth> {
        Arc::new(crate::apps::desktop::src::backend::auth::DesktopBackendAuth::create(
            home_dir,
            launch_secret,
        ))
    }
    /// `createDesktopBrowserHost(host, host.agentControl, host.subagentControl)`.
    fn create_browser_host(
        &mut self,
        _bridge: Arc<dyn BrowserHostBridge>,
        _control: Arc<dyn BrowserAgentControl>,
        _subagent_control: Arc<dyn BrowserAgentControl>,
    ) -> Option<Arc<dyn NativeBrowserHost>> {
        None
    }
    /// `startServer(options)`.
    fn start_server(&mut self, options: ServerStartOptions) -> Result<Arc<dyn BackendServerHandle>, String>;
    /// `wireDesktopTelemetry(server.core, options.telemetry)`.
    fn wire_telemetry(
        &mut self,
        core: &dyn BackendCore,
        identity: DesktopTelemetryIdentity,
    ) -> Option<DesktopTelemetryHandle> {
        core.telemetry_core()
            .and_then(|telemetry| wireDesktopTelemetry(telemetry, identity))
    }
    /// `startTelemetryInbox()`.
    fn start_telemetry_inbox(&mut self) -> Result<TelemetryInbox, String> {
        crate::apps::desktop::src::backend::diagnostics::inbox::start_telemetry_inbox()
    }
    /// `startBrowserTestEndpoint(nativeHost, testToken, imageLimits)`.
    fn start_browser_test_endpoint(
        &mut self,
        host: Arc<dyn NativeBrowserHost>,
        token: &str,
        image_limits: Option<Arc<dyn BrowserImageLimits>>,
    ) -> Result<Option<BrowserTestEndpoint>, String> {
        let Some(image_limits) = image_limits else {
            return Err("imageLimitsService is not available".to_string());
        };
        struct NativeBrowserTestHost(Arc<dyn NativeBrowserHost>);
        impl BrowserTestHost for NativeBrowserTestHost {
            fn run(
                &self,
                session_id: &str,
                args: Value,
                signal: &AtomicBool,
                image_max_edge_px: u32,
            ) -> Result<Value, String> {
                self.0.run(session_id, args, signal, image_max_edge_px)
            }
        }
        crate::apps::desktop::src::backend::browser::browser_test_endpoint::start_browser_test_endpoint(
            Arc::new(NativeBrowserTestHost(host)),
            token.to_string(),
            image_limits,
        )
        .map(Some)
    }
    /// `resolveDesktopPluginNodeRunner()` with no probe.
    fn plugin_node_runner(&self) -> Option<PluginNodeRunner> {
        resolve_desktop_plugin_node_runner(&DesktopPluginNodeRunnerProbe::default(), &self.process_facts())
    }
}

#[derive(Default)]
pub struct DefaultDesktopBackendHost;

impl DesktopBackendHost for DefaultDesktopBackendHost {
    fn start_server(&mut self, _options: ServerStartOptions) -> Result<Arc<dyn BackendServerHandle>, String> {
        Err("desktop backend HTTP/WS server launcher is not configured".to_string())
    }
}

// ---------------------------------------------------------------------------
// startDesktopBackend.
// ---------------------------------------------------------------------------

/// `startDesktopBackend(options)`: start the server through `host`, wire the
/// optional services and return the handle.
pub fn start_desktop_backend(
    host: &mut dyn DesktopBackendHost,
    options: DesktopBackendOptions,
) -> Result<DesktopBackend, String> {
    host.install_global_proxy_dispatcher();
    let token = options.token.clone().unwrap_or_else(|| host.random_token());
    let home_dir = options.homeDir.clone().unwrap_or_else(|| host.resolve_kimi_home());
    let auth = match auth_choice(&options) {
        AuthChoice::Provided => options
            .authTokenService
            .clone()
            .unwrap_or_else(|| token_service(&token)),
        AuthChoice::FixedToken => token_service(&token),
        AuthChoice::HomeTokenFile => host.create_auth_token_service(&home_dir, &token),
    };
    let identity = options.identity.clone().unwrap_or_else(|| {
        default_host_identity(options.serverVersion.as_deref(), &host.process_platform())
    });
    let env = options.env.clone().unwrap_or_else(|| host.process_env());
    let bridge = options.browserHost.clone();
    let resources = Arc::new(BackendResources::default());

    let started = (|| -> Result<(), String> {
        let mut native_host: Option<Arc<dyn NativeBrowserHost>> = None;
        if let Some(bridge) = &bridge {
            bridge.refresh()?;
            let control = bridge.agent_control();
            let subagent_control = bridge.subagent_control();
            native_host = host.create_browser_host(bridge.clone(), control, subagent_control);
            if let Some(native_host) = &native_host {
                *lock(&resources.native_host) = Some(native_host.clone());
            }
        }
        let mut seeds = Vec::new();
        let mut features = Vec::new();
        if let Some(native_host) = &native_host {
            seeds.push(BackendSeed::host_browser(native_host.clone()));
            features.push(HostBrowserFeature::new());
        }
        let server = host.start_server(ServerStartOptions {
            host: "127.0.0.1".to_string(),
            port: 0,
            home_dir: home_dir.clone(),
            web_assets_dir: options.webAssetsDir.clone(),
            server_version: options.serverVersion.clone(),
            client_kind: crate::apps::desktop::src::shared::identity::DESKTOP_CLIENT_KIND.to_string(),
            env: env.clone(),
            log_level: options.logLevel.unwrap_or_default(),
            host_identity: identity.clone().with_default_display_name(),
            cors_origins: cors_origins(options.corsOrigins.as_deref()),
            auth_token_service: auth.clone(),
            disable_auth: options.disableAuth,
            debug_endpoints: options.debugEndpoints,
            plugin_node_runner: host.plugin_node_runner(),
            seeds,
            features,
        })?;
        *lock(&resources.server) = Some(server.clone());
        let telemetry = match &options.telemetry {
            None => None,
            Some(identity) => host.wire_telemetry(&*server.core(), identity.clone()),
        };
        *lock(&resources.telemetry) = telemetry.clone();
        let inbox = match &telemetry {
            None => None,
            Some(_) => Some(host.start_telemetry_inbox()?),
        };
        *lock(&resources.inbox) = inbox;
        if let (Some(bridge), Some(native_host)) = (&bridge, &native_host) {
            let forget_bridge = bridge.clone();
            let cleanup = register_browser_dialog_cleanup(&CoreDeleteSource(server.core()), move |session_id| {
                forget_bridge.forget_session(session_id)
            });
            *lock(&resources.dialog_cleanup) = Some(cleanup);
            if let Some(test_token) = browser_test_token(options.debugEndpoints, &env) {
                let endpoint = host.start_browser_test_endpoint(
                    native_host.clone(),
                    &test_token,
                    server.core().image_limits(),
                )?;
                *lock(&resources.browser_test_endpoint) = endpoint;
            }
        }
        Ok(())
    })();

    if let Err(error) = started {
        let _ = resources.close();
        return Err(error);
    }

    let server = lock(&resources.server)
        .clone()
        .expect("server is set after a successful start");
    let environment = server.core().environment_service();
    let telemetry = lock(&resources.inbox).as_ref().map(|inbox| TelemetryHandshake {
        url: inbox.url.clone(),
        token: inbox.token.clone(),
    });
    let browser_test_endpoint = lock(&resources.browser_test_endpoint)
        .as_ref()
        .map(|endpoint| BrowserTestEndpointInfo { url: endpoint.url().to_string() });
    Ok(DesktopBackend {
        origin: format!("http://{}:{}", server.host(), server.port()),
        port: server.port(),
        token: auth.get_token(),
        telemetry,
        browserTestEndpoint: browser_test_endpoint,
        server,
        environment,
        resources,
    })
}

/// The TS name of [`start_desktop_backend`].
pub fn startDesktopBackend(
    host: &mut dyn DesktopBackendHost,
    options: DesktopBackendOptions,
) -> Result<DesktopBackend, String> {
    start_desktop_backend(host, options)
}

/// `parseWindowsBashEnv(raw)`: parses a JSON object of string->string env vars
/// requiring a non-empty `KIMI_SHELL_PATH`.
pub fn parse_windows_bash_env(raw: Option<&str>) -> Option<std::collections::HashMap<String, String>> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    let Value::Object(map) = serde_json::from_str::<Value>(raw).ok()? else {
        return None;
    };
    let mut env = std::collections::HashMap::with_capacity(map.len());
    for (key, entry) in map {
        let Value::String(value) = entry else {
            return None;
        };
        env.insert(key, value);
    }
    if env.get("KIMI_SHELL_PATH").map(|s| s.trim()).unwrap_or("").is_empty() {
        return None;
    }
    Some(env)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Mutex;

    fn facts() -> ProcessFacts {
        ProcessFacts {
            exec_path: "/usr/bin/bun".to_string(),
            argv: vec!["bun".to_string()],
            exec_argv: Vec::new(),
            electron_version: None,
        }
    }

    // ---- Plugin node runner ------------------------------------------------

    #[core::prelude::v1::test]
    fn detects_virtual_bunfs_entries() {
        assert!(is_virtual_bunfs_entry("/$bunfs/root/entry.js"));
        assert!(is_virtual_bunfs_entry("B:/~BUN/root/entry.js"));
        assert!(is_virtual_bunfs_entry("c:\\~bun\\root\\entry.js"));
        assert!(!is_virtual_bunfs_entry("/root/entry.js"));
        assert!(!is_virtual_bunfs_entry("B:/~BUNX/root/entry.js"));
        assert!(!is_virtual_bunfs_entry("B:~BUN/root/entry.js"));
        assert!(!is_virtual_bunfs_entry("B:/~BUN"));
        assert!(!is_virtual_bunfs_entry(""));
    }

    #[core::prelude::v1::test]
    fn matches_entry_scripts_only_at_a_path_boundary() {
        assert!(is_entry_script("entry.ts"));
        assert!(is_entry_script("/a/b/entry.mjs"));
        assert!(is_entry_script("C:\\a\\entry.js"));
        assert!(!is_entry_script("myentry.ts"));
        assert!(!is_entry_script("entry.tsx"));
        assert!(!is_entry_script(""));
    }

    #[core::prelude::v1::test]
    fn resolves_plugin_node_runner_for_dev_entry_compiled_binary_and_electron() {
        let runner = resolve_desktop_plugin_node_runner(
            &DesktopPluginNodeRunnerProbe {
                execPath: Some("bun.exe".to_string()),
                argv: Some(vec![
                    "bun.exe".to_string(),
                    "D:/kimi/kimi-code/apps/desktop/src/backend/entry.ts".to_string(),
                ]),
                execArgv: Some(vec!["--smol".to_string()]),
                electronVersion: None,
            },
            &facts(),
        );
        assert_eq!(
            runner,
            Some(PluginNodeRunner {
                command: "bun.exe".to_string(),
                args: vec![
                    "--smol".to_string(),
                    "D:/kimi/kimi-code/apps/desktop/src/backend/entry.ts".to_string(),
                    KIMI_NODE_FALLBACK_SUBCOMMAND.to_string(),
                ],
            })
        );

        let runner = resolve_desktop_plugin_node_runner(
            &DesktopPluginNodeRunnerProbe {
                execPath: Some("C:/Program Files/Kimi/kimi-desktop-backend.exe".to_string()),
                argv: Some(vec![
                    "kimi-desktop-backend.exe".to_string(),
                    "B:/~BUN/root/entry.js".to_string(),
                ]),
                ..Default::default()
            },
            &facts(),
        );
        assert_eq!(
            runner,
            Some(PluginNodeRunner {
                command: "C:/Program Files/Kimi/kimi-desktop-backend.exe".to_string(),
                args: vec![KIMI_NODE_FALLBACK_SUBCOMMAND.to_string()],
            })
        );

        let runner = resolve_desktop_plugin_node_runner(
            &DesktopPluginNodeRunnerProbe {
                execPath: Some("/usr/local/bin/kimi-desktop-backend".to_string()),
                argv: Some(vec![
                    "kimi-desktop-backend".to_string(),
                    "/$bunfs/root/entry.js".to_string(),
                ]),
                ..Default::default()
            },
            &facts(),
        );
        assert_eq!(
            runner.map(|runner| runner.args),
            Some(vec![KIMI_NODE_FALLBACK_SUBCOMMAND.to_string()])
        );

        assert_eq!(
            resolve_desktop_plugin_node_runner(
                &DesktopPluginNodeRunnerProbe {
                    execPath: Some("/Applications/Kimi.app/Contents/MacOS/Kimi".to_string()),
                    argv: Some(vec!["Kimi".to_string(), "main.js".to_string()]),
                    electronVersion: Some("35.0.0".to_string()),
                    ..Default::default()
                },
                &facts(),
            ),
            None
        );
    }

    #[core::prelude::v1::test]
    fn falls_back_to_process_facts_and_skips_node() {
        let runner = resolve_desktop_plugin_node_runner(
            &DesktopPluginNodeRunnerProbe::default(),
            &ProcessFacts {
                exec_path: "bun".to_string(),
                argv: vec!["bun".to_string(), "entry.mjs".to_string()],
                exec_argv: vec!["--hot".to_string()],
                electron_version: None,
            },
        );
        assert_eq!(
            runner,
            Some(PluginNodeRunner {
                command: "bun".to_string(),
                args: vec![
                    "--hot".to_string(),
                    "entry.mjs".to_string(),
                    KIMI_NODE_FALLBACK_SUBCOMMAND.to_string(),
                ],
            })
        );
        // A plain node process has no fallback runner.
        assert_eq!(
            resolve_desktop_plugin_node_runner(
                &DesktopPluginNodeRunnerProbe {
                    execPath: Some("C:/node/node.exe".to_string()),
                    argv: Some(vec!["node.exe".to_string(), "main.js".to_string()]),
                    ..Default::default()
                },
                &facts(),
            ),
            None
        );
        // A non-entry script keeps the exec-name check.
        assert_eq!(
            resolve_desktop_plugin_node_runner(
                &DesktopPluginNodeRunnerProbe {
                    execPath: Some("bun.exe".to_string()),
                    argv: Some(vec!["bun.exe".to_string(), "other.ts".to_string()]),
                    ..Default::default()
                },
                &facts(),
            ),
            Some(PluginNodeRunner {
                command: "bun.exe".to_string(),
                args: vec![KIMI_NODE_FALLBACK_SUBCOMMAND.to_string()],
            })
        );
    }

    // ---- Auth, identity, env ------------------------------------------------

    #[core::prelude::v1::test]
    fn fixed_token_auth_and_auth_choice() {
        let auth = token_service("secret");
        assert_eq!(auth.get_token(), "secret");
        assert!(auth.is_valid("secret"));
        assert!(!auth.is_valid("other"));
        assert!(!auth.is_valid(""));

        let mut options = DesktopBackendOptions::default();
        assert_eq!(auth_choice(&options), AuthChoice::FixedToken);
        options.token = Some("launch".to_string());
        assert_eq!(auth_choice(&options), AuthChoice::HomeTokenFile);
        options.authTokenService = Some(auth);
        assert_eq!(auth_choice(&options), AuthChoice::Provided);
    }

    #[core::prelude::v1::test]
    fn identity_defaults_and_display_name() {
        let identity = default_host_identity(None, "win32");
        assert_eq!(identity.productName, crate::apps::desktop::src::shared::identity::DESKTOP_PRODUCT_NAME);
        assert_eq!(identity.version, "0.0.0");
        assert_eq!(identity.platform, "desktop-win32");
        assert_eq!(identity.displayName, None);
        assert_eq!(
            identity.clone().with_default_display_name().displayName.as_deref(),
            Some("Kimi Code Desktop")
        );
        assert_eq!(default_host_identity(Some("1.2.3"), "darwin").version, "1.2.3");
        let custom = ServerHostIdentity { displayName: Some("Custom".to_string()), ..identity };
        assert_eq!(custom.with_default_display_name().displayName.as_deref(), Some("Custom"));
        assert_eq!(process_platform("windows"), "win32");
        assert_eq!(process_platform("macos"), "darwin");
        assert_eq!(process_platform("linux"), "linux");
    }

    #[core::prelude::v1::test]
    fn cors_origins_and_browser_test_token() {
        assert_eq!(cors_origins(None), vec![RENDERER_ORIGIN.to_string()]);
        assert_eq!(
            cors_origins(Some(&["http://localhost:9".to_string()])),
            vec![RENDERER_ORIGIN.to_string(), "http://localhost:9".to_string()]
        );
        let env = BackendEnv::from([(BROWSER_TEST_TOKEN_ENV.to_string(), Some("tok".to_string()))]);
        assert_eq!(browser_test_token(Some(true), &env).as_deref(), Some("tok"));
        assert_eq!(browser_test_token(Some(false), &env), None);
        assert_eq!(browser_test_token(None, &env), None);
        let empty = BackendEnv::from([(BROWSER_TEST_TOKEN_ENV.to_string(), Some(String::new()))]);
        assert_eq!(browser_test_token(Some(true), &empty), None);
        assert_eq!(browser_test_token(Some(true), &BackendEnv::new()), None);
    }

    // ---- Fakes -------------------------------------------------------------

    struct FakeControl {
        enabled: bool,
    }

    impl BrowserAgentControl for FakeControl {
        fn enabled(&self) -> bool {
            self.enabled
        }
        fn on_did_change(&self, _listener: Arc<dyn Fn(bool) + Send + Sync>) -> Box<dyn Fn() + Send + Sync> {
            Box::new(|| {})
        }
    }

    struct FakeBridge {
        refresh_result: Result<(), String>,
        refreshes: AtomicUsize,
        forgotten: Mutex<Vec<String>>,
    }

    impl FakeBridge {
        fn new(refresh_result: Result<(), String>) -> Arc<Self> {
            Arc::new(Self {
                refresh_result,
                refreshes: AtomicUsize::new(0),
                forgotten: Mutex::new(Vec::new()),
            })
        }
    }

    impl BrowserHostBridge for FakeBridge {
        fn refresh(&self) -> Result<(), String> {
            self.refreshes.fetch_add(1, Ordering::SeqCst);
            self.refresh_result.clone()
        }
        fn forget_session(&self, session_id: &str) {
            self.forgotten.lock().unwrap().push(session_id.to_string());
        }
        fn agent_control(&self) -> Arc<dyn BrowserAgentControl> {
            Arc::new(FakeControl { enabled: true })
        }
        fn subagent_control(&self) -> Arc<dyn BrowserAgentControl> {
            Arc::new(FakeControl { enabled: false })
        }
    }

    struct FakeNativeHost {
        disposed: AtomicUsize,
    }

    impl FakeNativeHost {
        fn new() -> Arc<Self> {
            Arc::new(Self { disposed: AtomicUsize::new(0) })
        }
    }

    impl NativeBrowserHost for FakeNativeHost {
        fn dispose(&self) {
            self.disposed.fetch_add(1, Ordering::SeqCst);
        }
        fn run(
            &self,
            session_id: &str,
            args: Value,
            _signal: &AtomicBool,
            image_max_edge_px: u32,
        ) -> Result<Value, String> {
            Ok(json!({ "sessionId": session_id, "args": args, "imageMaxEdgePx": image_max_edge_px }))
        }
    }

    struct TestImageLimits;

    impl BrowserImageLimits for TestImageLimits {
        fn max_edge_px(&self) -> u32 {
            2048
        }
    }

    #[derive(Default)]
    struct FakeEnvironment {
        kills: AtomicUsize,
    }

    impl BackendEnvironmentService for FakeEnvironment {
        fn kill_tracked_processes_sync(&self) {
            self.kills.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct FakeSessions {
        ids: Vec<String>,
        fail: Vec<String>,
        closed: Mutex<Vec<String>>,
    }

    impl BackendSessionManager for FakeSessions {
        fn list(&self) -> Vec<BackendSession> {
            self.ids.iter().map(|id| BackendSession { id: id.clone() }).collect()
        }
        fn close(&self, session_id: &str) -> Result<(), String> {
            self.closed.lock().unwrap().push(session_id.to_string());
            if self.fail.iter().any(|failed| failed == session_id) {
                Err(format!("{session_id} failed to close"))
            } else {
                Ok(())
            }
        }
    }

    #[derive(Default)]
    struct FakeCore {
        image_limits: Option<Arc<dyn BrowserImageLimits>>,
        sessions: Option<Arc<FakeSessions>>,
        environment: Option<Arc<FakeEnvironment>>,
        delete_callback: Mutex<Option<Box<dyn Fn(&str)>>>,
        disposals: AtomicUsize,
    }

    impl BackendCore for FakeCore {
        fn image_limits(&self) -> Option<Arc<dyn BrowserImageLimits>> {
            self.image_limits.clone()
        }
        fn session_manager(&self) -> Option<Arc<dyn BackendSessionManager>> {
            self.sessions.clone().map(|sessions| sessions as Arc<dyn BackendSessionManager>)
        }
        fn environment_service(&self) -> Option<Arc<dyn BackendEnvironmentService>> {
            self.environment
                .clone()
                .map(|environment| environment as Arc<dyn BackendEnvironmentService>)
        }
        fn on_will_delete_session(&self, callback: Box<dyn Fn(&str)>) -> Option<Box<dyn Fn()>> {
            *self.delete_callback.lock().unwrap() = Some(callback);
            Some(Box::new(|| {}))
        }
        fn dispose(&self) {
            self.disposals.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[derive(Default)]
    struct FakeBridges {
        recovered: AtomicUsize,
    }

    impl HostBridges for FakeBridges {
        fn recover(&self) {
            self.recovered.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct FakeServer {
        host: String,
        port: u16,
        core: Arc<dyn BackendCore>,
        bridges: Arc<FakeBridges>,
        close_result: Result<(), String>,
        closes: AtomicUsize,
    }

    impl FakeServer {
        fn new(core: Arc<dyn BackendCore>, close_result: Result<(), String>) -> Arc<Self> {
            Arc::new(Self {
                host: "127.0.0.1".to_string(),
                port: 4321,
                core,
                bridges: Arc::new(FakeBridges::default()),
                close_result,
                closes: AtomicUsize::new(0),
            })
        }
    }

    impl BackendServerHandle for FakeServer {
        fn host(&self) -> &str {
            &self.host
        }
        fn port(&self) -> u16 {
            self.port
        }
        fn core(&self) -> Arc<dyn BackendCore> {
            self.core.clone()
        }
        fn host_bridges(&self) -> Arc<dyn HostBridges> {
            self.bridges.clone()
        }
        fn close(&self) -> Result<(), String> {
            self.closes.fetch_add(1, Ordering::SeqCst);
            self.close_result.clone()
        }
    }

    #[derive(Default)]
    struct FakeHost {
        proxy_installed: bool,
        platform: String,
        facts: ProcessFacts,
        env: BackendEnv,
        home: String,
        random_token: String,
        auth_service: Option<Arc<dyn DesktopBackendAuth>>,
        auth_requests: Mutex<Vec<(String, String)>>,
        bridge: Option<Arc<dyn BrowserHostBridge>>,
        native_host: Option<Arc<dyn NativeBrowserHost>>,
        server_error: Option<String>,
        server: Option<Arc<dyn BackendServerHandle>>,
        server_options: Option<ServerStartOptions>,
        wire_telemetry_result: Option<DesktopTelemetryHandle>,
        wire_telemetry_calls: AtomicUsize,
        inbox: Option<TelemetryInbox>,
        inbox_calls: AtomicUsize,
    }

    impl DesktopBackendHost for FakeHost {
        fn process_platform(&self) -> String {
            if self.platform.is_empty() {
                "win32".to_string()
            } else {
                self.platform.clone()
            }
        }
        fn process_facts(&self) -> ProcessFacts {
            self.facts.clone()
        }
        fn process_env(&self) -> BackendEnv {
            self.env.clone()
        }
        fn resolve_kimi_home(&self) -> String {
            self.home.clone()
        }
        fn random_token(&self) -> String {
            self.random_token.clone()
        }
        fn install_global_proxy_dispatcher(&mut self) {
            self.proxy_installed = true;
        }
        fn create_auth_token_service(&self, home_dir: &str, launch_secret: &str) -> Arc<dyn DesktopBackendAuth> {
            self.auth_requests
                .lock()
                .unwrap()
                .push((home_dir.to_string(), launch_secret.to_string()));
            self.auth_service
                .clone()
                .unwrap_or_else(|| token_service(launch_secret))
        }
        fn create_browser_host(
            &mut self,
            _bridge: Arc<dyn BrowserHostBridge>,
            _control: Arc<dyn BrowserAgentControl>,
            _subagent_control: Arc<dyn BrowserAgentControl>,
        ) -> Option<Arc<dyn NativeBrowserHost>> {
            self.native_host.clone()
        }
        fn start_server(&mut self, options: ServerStartOptions) -> Result<Arc<dyn BackendServerHandle>, String> {
            self.server_options = Some(options);
            if let Some(error) = &self.server_error {
                return Err(error.clone());
            }
            self.server.clone().ok_or_else(|| "no server".to_string())
        }
        fn wire_telemetry(
            &mut self,
            _core: &dyn BackendCore,
            _identity: DesktopTelemetryIdentity,
        ) -> Option<DesktopTelemetryHandle> {
            self.wire_telemetry_calls.fetch_add(1, Ordering::SeqCst);
            self.wire_telemetry_result.clone()
        }
        fn start_telemetry_inbox(&mut self) -> Result<TelemetryInbox, String> {
            self.inbox_calls.fetch_add(1, Ordering::SeqCst);
            match &self.inbox {
                Some(inbox) => Ok(inbox.clone()),
                None => crate::apps::desktop::src::backend::diagnostics::inbox::start_telemetry_inbox(),
            }
        }
    }

    fn host_with_server(server: Arc<dyn BackendServerHandle>) -> FakeHost {
        FakeHost { server: Some(server), ..Default::default() }
    }

    // ---- startDesktopBackend ----------------------------------------------

    #[core::prelude::v1::test]
    fn starts_backend_and_reports_handle_fields() {
        let server = FakeServer::new(Arc::new(FakeCore::default()), Ok(()));
        let mut host = host_with_server(server.clone());
        host.home = "C:/home".to_string();
        host.random_token = "generated".to_string();
        host.facts = ProcessFacts {
            exec_path: "bun.exe".to_string(),
            argv: vec!["bun.exe".to_string(), "entry.ts".to_string()],
            exec_argv: Vec::new(),
            electron_version: None,
        };
        let backend = start_desktop_backend(&mut host, DesktopBackendOptions::default()).unwrap();
        assert!(host.proxy_installed);
        assert_eq!(backend.origin, "http://127.0.0.1:4321");
        assert_eq!(backend.port, 4321);
        assert_eq!(backend.token, "generated");
        assert!(backend.telemetry.is_none());
        assert!(backend.browserTestEndpoint.is_none());

        let options = host.server_options.as_ref().unwrap();
        assert_eq!(options.host, "127.0.0.1");
        assert_eq!(options.port, 0);
        assert_eq!(options.home_dir, "C:/home");
        assert_eq!(options.client_kind, "desktop");
        assert_eq!(options.log_level, ServerLogLevel::Silent);
        assert_eq!(options.log_level.as_str(), "silent");
        assert_eq!(options.cors_origins, vec![RENDERER_ORIGIN.to_string()]);
        assert_eq!(options.host_identity.productName, crate::apps::desktop::src::shared::identity::DESKTOP_PRODUCT_NAME);
        assert_eq!(options.host_identity.version, "0.0.0");
        assert_eq!(options.host_identity.platform, "desktop-win32");
        assert_eq!(options.host_identity.displayName.as_deref(), Some("Kimi Code Desktop"));
        assert!(options.seeds.is_empty());
        assert!(options.features.is_empty());
        assert!(options.auth_token_service.is_valid("generated"));
        assert_eq!(
            options.plugin_node_runner,
            Some(PluginNodeRunner {
                command: "bun.exe".to_string(),
                args: vec!["entry.ts".to_string(), KIMI_NODE_FALLBACK_SUBCOMMAND.to_string()],
            })
        );

        backend.close().unwrap();
        assert_eq!(server.closes.load(Ordering::SeqCst), 1);
    }

    #[core::prelude::v1::test]
    fn explicit_token_uses_home_token_file_auth() {
        let server = FakeServer::new(Arc::new(FakeCore::default()), Ok(()));
        let mut host = host_with_server(server);
        host.home = "C:/home".to_string();
        let options = DesktopBackendOptions { token: Some("launch".to_string()), ..Default::default() };
        let backend = start_desktop_backend(&mut host, options).unwrap();
        assert_eq!(
            host.auth_requests.lock().unwrap().clone(),
            vec![("C:/home".to_string(), "launch".to_string())]
        );
        assert_eq!(backend.token, "launch");
        backend.close().unwrap();

        let server = FakeServer::new(Arc::new(FakeCore::default()), Ok(()));
        let mut host = host_with_server(server);
        let provided = token_service("provided");
        host.auth_service = Some(provided.clone());
        let options = DesktopBackendOptions {
            token: Some("launch".to_string()),
            authTokenService: Some(provided),
            ..Default::default()
        };
        let backend = start_desktop_backend(&mut host, options).unwrap();
        assert!(host.auth_requests.lock().unwrap().is_empty());
        assert_eq!(backend.token, "provided");
        backend.close().unwrap();
    }

    #[core::prelude::v1::test]
    fn options_override_home_env_cors_and_log_level() {
        let server = FakeServer::new(Arc::new(FakeCore::default()), Ok(()));
        let mut host = host_with_server(server);
        host.home = "C:/home".to_string();
        host.env = BackendEnv::from([("A".to_string(), Some("1".to_string()))]);
        let options = DesktopBackendOptions {
            homeDir: Some("D:/home".to_string()),
            corsOrigins: Some(vec!["http://localhost:9".to_string()]),
            env: Some(BackendEnv::from([("B".to_string(), Some("2".to_string()))])),
            logLevel: Some(ServerLogLevel::Debug),
            serverVersion: Some("9.9.9".to_string()),
            webAssetsDir: Some("web".to_string()),
            disableAuth: Some(true),
            debugEndpoints: Some(false),
            ..Default::default()
        };
        let backend = start_desktop_backend(&mut host, options).unwrap();
        let options = host.server_options.as_ref().unwrap();
        assert_eq!(options.home_dir, "D:/home");
        assert_eq!(
            options.env,
            BackendEnv::from([("B".to_string(), Some("2".to_string()))])
        );
        assert_eq!(
            options.cors_origins,
            vec![RENDERER_ORIGIN.to_string(), "http://localhost:9".to_string()]
        );
        assert_eq!(options.log_level, ServerLogLevel::Debug);
        assert_eq!(options.host_identity.version, "9.9.9");
        assert_eq!(options.web_assets_dir.as_deref(), Some("web"));
        assert_eq!(options.disable_auth, Some(true));
        assert_eq!(options.debug_endpoints, Some(false));
        backend.close().unwrap();
    }

    #[core::prelude::v1::test]
    fn browser_host_refreshes_seeds_feature_registers_cleanup_and_test_endpoint() {
        let core = Arc::new(FakeCore {
            image_limits: Some(Arc::new(TestImageLimits)),
            ..Default::default()
        });
        let server = FakeServer::new(core.clone(), Ok(()));
        let bridge = FakeBridge::new(Ok(()));
        let native_host = FakeNativeHost::new();
        let mut host = host_with_server(server);
        host.bridge = Some(bridge.clone());
        host.native_host = Some(native_host.clone());
        host.env = BackendEnv::from([(BROWSER_TEST_TOKEN_ENV.to_string(), Some("tok".to_string()))]);
        let options = DesktopBackendOptions {
            browserHost: Some(bridge.clone()),
            debugEndpoints: Some(true),
            ..Default::default()
        };
        let backend = start_desktop_backend(&mut host, options).unwrap();
        assert_eq!(bridge.refreshes.load(Ordering::SeqCst), 1);
        let options = host.server_options.as_ref().unwrap();
        assert_eq!(options.seeds.len(), 1);
        assert_eq!(options.seeds[0].service_id, HOST_BROWSER_SERVICE_ID);
        assert_eq!(options.features.len(), 1);
        assert_eq!(options.features[0].services[0].contract, "ISessionHostBrowserService");
        let endpoint = backend
            .browserTestEndpoint
            .as_ref()
            .expect("browser test endpoint");
        assert!(endpoint.url.starts_with("http://127.0.0.1:"));
        assert!(endpoint.url.ends_with("/run"));

        let callback = core.delete_callback.lock().unwrap().take().unwrap();
        callback("s1");
        assert_eq!(bridge.forgotten.lock().unwrap().clone(), vec!["s1".to_string()]);
        drop(callback);

        backend.close().unwrap();
        assert_eq!(native_host.disposed.load(Ordering::SeqCst), 1);

        // Without debug endpoints the test endpoint stays off.
        let server = FakeServer::new(
            Arc::new(FakeCore {
                image_limits: Some(Arc::new(TestImageLimits)),
                ..Default::default()
            }),
            Ok(()),
        );
        let bridge = FakeBridge::new(Ok(()));
        let mut host = host_with_server(server);
        host.bridge = Some(bridge.clone());
        host.native_host = Some(FakeNativeHost::new());
        host.env = BackendEnv::from([(BROWSER_TEST_TOKEN_ENV.to_string(), Some("tok".to_string()))]);
        let backend = start_desktop_backend(
            &mut host,
            DesktopBackendOptions { browserHost: Some(bridge), ..Default::default() },
        )
        .unwrap();
        assert!(backend.browserTestEndpoint.is_none());
        backend.close().unwrap();
    }

    #[core::prelude::v1::test]
    fn close_runs_once_and_aggregates_failures() {
        let server = FakeServer::new(Arc::new(FakeCore::default()), Err("cleanup boom".to_string()));
        let mut host = host_with_server(server.clone());
        let backend = start_desktop_backend(&mut host, DesktopBackendOptions::default()).unwrap();
        let first = backend.close().unwrap_err();
        assert_eq!(first.message, "Server cleanup failed");
        assert_eq!(first.errors, vec!["cleanup boom".to_string()]);
        assert!(first.to_string().contains("cleanup boom"));
        let second = backend.close().unwrap_err();
        assert_eq!(second, first);
        assert_eq!(server.closes.load(Ordering::SeqCst), 1);
    }

    #[core::prelude::v1::test]
    fn start_failure_closes_partial_resources_and_rethrows() {
        let bridge = FakeBridge::new(Ok(()));
        let native_host = FakeNativeHost::new();
        let mut host = FakeHost::default();
        host.bridge = Some(bridge.clone());
        host.native_host = Some(native_host.clone());
        host.server_error = Some("start failed".to_string());
        let error = start_desktop_backend(
            &mut host,
            DesktopBackendOptions { browserHost: Some(bridge), ..Default::default() },
        )
        .err()
        .expect("start fails");
        assert_eq!(error, "start failed");
        assert_eq!(native_host.disposed.load(Ordering::SeqCst), 1);

        // A failing refresh stops before the native host exists.
        let bridge = FakeBridge::new(Err("refresh failed".to_string()));
        let native_host = FakeNativeHost::new();
        let mut host = FakeHost::default();
        host.bridge = Some(bridge.clone());
        host.native_host = Some(native_host.clone());
        let error = start_desktop_backend(
            &mut host,
            DesktopBackendOptions { browserHost: Some(bridge), ..Default::default() },
        )
        .err()
        .expect("refresh fails");
        assert_eq!(error, "refresh failed");
        assert_eq!(native_host.disposed.load(Ordering::SeqCst), 0);
    }

    #[core::prelude::v1::test]
    fn stop_engine_closes_sessions_and_kills_processes() {
        let sessions = Arc::new(FakeSessions {
            ids: vec!["a".to_string(), "b".to_string(), "c".to_string()],
            fail: vec!["b".to_string()],
            closed: Mutex::new(Vec::new()),
        });
        let environment = Arc::new(FakeEnvironment::default());
        let core = Arc::new(FakeCore {
            sessions: Some(sessions.clone()),
            environment: Some(environment.clone()),
            ..Default::default()
        });
        let server = FakeServer::new(core.clone(), Ok(()));
        let mut host = host_with_server(server);
        let backend = start_desktop_backend(&mut host, DesktopBackendOptions::default()).unwrap();
        let error = backend.stop_engine().unwrap_err();
        assert_eq!(error.message, "Desktop engine stop failed to close sessions");
        assert_eq!(error.errors, vec!["b failed to close".to_string()]);
        assert_eq!(sessions.closed.lock().unwrap().clone(), vec!["a".to_string(), "b".to_string(), "c".to_string()]);
        assert_eq!(core.disposals.load(Ordering::SeqCst), 1);
        assert_eq!(environment.kills.load(Ordering::SeqCst), 1);
        backend.close().unwrap();
    }

    #[core::prelude::v1::test]
    fn recover_hosts_delegates_to_host_bridges() {
        let core = Arc::new(FakeCore::default());
        let server = FakeServer::new(core, Ok(()));
        let bridges = server.bridges.clone();
        let mut host = host_with_server(server);
        let backend = start_desktop_backend(&mut host, DesktopBackendOptions::default()).unwrap();
        backend.recover_hosts();
        assert_eq!(bridges.recovered.load(Ordering::SeqCst), 1);
        backend.close().unwrap();
    }

    #[core::prelude::v1::test]
    fn telemetry_identity_wires_handle_and_starts_inbox() {
        let shutdowns = Arc::new(AtomicUsize::new(0));
        let shutdowns_handle = shutdowns.clone();
        let handle = DesktopTelemetryHandle {
            shutdown: Arc::new(move || {
                shutdowns_handle.fetch_add(1, Ordering::SeqCst);
            }),
        };
        let inbox = crate::apps::desktop::src::backend::diagnostics::inbox::start_telemetry_inbox().unwrap();
        let expected_url = inbox.url.clone();
        let expected_token = inbox.token.clone();
        let mut host = host_with_server(FakeServer::new(Arc::new(FakeCore::default()), Ok(())));
        host.wire_telemetry_result = Some(handle);
        host.inbox = Some(inbox);
        let options = DesktopBackendOptions {
            telemetry: Some(DesktopTelemetryIdentity { device_id: "d".to_string(), ..Default::default() }),
            ..Default::default()
        };
        let backend = start_desktop_backend(&mut host, options).unwrap();
        assert_eq!(host.wire_telemetry_calls.load(Ordering::SeqCst), 1);
        assert_eq!(host.inbox_calls.load(Ordering::SeqCst), 1);
        let telemetry = backend.telemetry.as_ref().unwrap();
        assert_eq!(telemetry.url, expected_url);
        assert_eq!(telemetry.token, expected_token);
        backend.close().unwrap();
        assert_eq!(shutdowns.load(Ordering::SeqCst), 1);

        // A null wiring result never starts the inbox.
        let mut host = host_with_server(FakeServer::new(Arc::new(FakeCore::default()), Ok(())));
        host.wire_telemetry_result = None;
        let options = DesktopBackendOptions {
            telemetry: Some(DesktopTelemetryIdentity { device_id: "d".to_string(), ..Default::default() }),
            ..Default::default()
        };
        let backend = start_desktop_backend(&mut host, options).unwrap();
        assert_eq!(host.inbox_calls.load(Ordering::SeqCst), 0);
        assert!(backend.telemetry.is_none());
        backend.close().unwrap();

        // Without a telemetry option nothing is wired.
        let mut host = host_with_server(FakeServer::new(Arc::new(FakeCore::default()), Ok(())));
        let backend = start_desktop_backend(&mut host, DesktopBackendOptions::default()).unwrap();
        assert_eq!(host.wire_telemetry_calls.load(Ordering::SeqCst), 0);
        assert_eq!(host.inbox_calls.load(Ordering::SeqCst), 0);
        backend.close().unwrap();
    }
}
