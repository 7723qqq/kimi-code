//! Port of `apps/desktop/src/main/server/embedded-server.ts` (84 lines).
//!
//! `startDesktopServer` composes the desktop main-process startup: resolve the
//! feedback-proxy resolver, start the browser host bridge, read the host
//! identity, consume the first-launch flag, spawn the Bun backend with the
//! telemetry identity, start system metrics, install the process-exit kill hook
//! and return a handle. A failure anywhere in the startup closes whatever
//! already started (swallowing those close errors) and returns the original
//! error. The handle's `close` stops metrics, closes the backend, closes the
//! bridge and always sweeps the child processes and drops the exit hook.
//!
//! The platform surface (bridge, backend process, metrics timer, exit hook,
//! clock/theme) is injectable through [`DesktopServerHost`], so the startup
//! ordering, the failure rollback, the exit-hook lifecycle and the close
//! ordering are plain logic exercised by the tests below.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::apps::desktop::src::main::server::feedback_proxy::FeedbackProxyResolutionError;
use std::sync::Mutex;

pub const TS_SOURCE: &str = "apps/desktop/src/main/server/embedded-server.ts";
pub const TS_LINES: usize = 84;

pub const TS_FUNCTIONS: &[&str] = &["startDesktopServer"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DesktopServerHandle", "interface"),
    ("StartDesktopServerOptions", "interface"),
    ("startDesktopServer", "function"),
];

// ---------------------------------------------------------------------------
// Shapes.
// ---------------------------------------------------------------------------

/// backend-process.ts `DesktopBackendProcessOptions.telemetry`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopBackendTelemetryIdentity {
    pub deviceId: String,
    pub theme: String,
    pub launchId: String,
    pub releaseChannel: String,
    /// `locale?: string` (`getRuntimeLocale()` is `string | undefined`).
    pub locale: Option<String>,
    pub firstLaunch: bool,
}

/// `DesktopBackendProcessOptions`.
#[derive(Clone, Default)]
pub struct DesktopBackendProcessOptions {
    pub webAssetsDir: Option<String>,
    pub extraCorsOrigins: Option<Vec<String>>,
    pub debugEndpoints: Option<bool>,
    pub browserHost: Option<Arc<dyn BrowserHostBridgeHandle>>,
    pub telemetry: Option<DesktopBackendTelemetryIdentity>,
    /// `...(feedbackProxy === undefined ? {} : { feedbackProxy })`: `None`
    /// omits the key entirely.
    pub feedbackProxy: Option<FeedbackProxyResolver>,
}

/// `BrowserHostBridgeHandle` (browser-host-bridge.ts).
pub trait BrowserHostBridgeHandle: Send + Sync {
    fn url(&self) -> &str;
    fn token(&self) -> &str;
    fn close(&self) -> Result<(), String>;
}

/// `DesktopBackendProcessHandle` (backend-process.ts). The TS `Promise`s are
/// synchronous in this crate's host layer.
pub trait DesktopBackendProcessHandle: Send + Sync {
    fn origin(&self) -> &str;
    fn port(&self) -> u16;
    fn shutdown_telemetry(&self);
    fn recover_hosts(&self);
    fn kill_child_processes_sync(&self);
    fn stop_child_processes(&self);
    fn close(&self) -> Result<(), String>;
}

/// `createDesktopFeedbackProxyResolver()`'s resolver: the PAC proxy chain for
/// a URL. The dispatcher itself is the agent-core proxy utility, so the Rust
/// carrier returns the resolved delegate.
pub type FeedbackProxyResolver =
    Arc<dyn Fn(&str) -> Result<Option<String>, FeedbackProxyResolutionError> + Send + Sync>;

/// `DesktopServerHandle`.
#[derive(Clone)]
pub struct DesktopServerHandle {
    pub origin: String,
    pub port: u16,
    /// `recoverHosts?`.
    pub recoverHosts: Option<Arc<dyn Fn() + Send + Sync>>,
    pub shutdownTelemetry: Arc<dyn Fn() + Send + Sync>,
    pub killChildProcessesSync: Arc<dyn Fn() + Send + Sync>,
    /// `stopChildProcesses?`.
    pub stopChildProcesses: Option<Arc<dyn Fn() + Send + Sync>>,
    pub close: Arc<dyn Fn() -> Result<(), String> + Send + Sync>,
}

/// `StartDesktopServerOptions`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartDesktopServerOptions {
    pub webAssetsDir: Option<String>,
    pub extraCorsOrigins: Option<Vec<String>>,
    pub debugEndpoints: Option<bool>,
}

// ---------------------------------------------------------------------------
// launchId (diagnostics/log.ts:28).
// ---------------------------------------------------------------------------

/// `LAUNCH_ID = randomUUID().replaceAll('-', '').slice(0, 12)`.
pub fn launch_id_from(uuid: &str) -> String {
    uuid.replace('-', "").chars().take(12).collect()
}

/// `launchId()` for this process.
pub fn launch_id() -> String {
    launch_id_from(&uuid_v4_string())
}

// ---------------------------------------------------------------------------
// First launch (app/ui-state.ts:365-371).
// ---------------------------------------------------------------------------

/// The ui-state file the Rust desktop persists (`defaultStateFile()`'s
/// `userData` carrier is `kimi_home` here).
pub fn ui_state_path() -> PathBuf {
    kimi_home().join("desktop-ui-state.json")
}

/// `shouldReportFirstLaunch(file)`: `firstLaunchReported !== true`.
pub fn should_report_first_launch(saved: &Value) -> bool {
    saved.get("firstLaunchReported").and_then(Value::as_bool) != Some(true)
}

/// `loadUiState(file)` reduced to the saved object: unreadable or unparsable
/// files are `{}`.
fn load_ui_state_value(file: &std::path::Path) -> Value {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or(Value::Null)
}

/// `shouldReportFirstLaunch()` on the default state file.
pub fn should_report_first_launch_at(file: &std::path::Path) -> bool {
    should_report_first_launch(&load_ui_state_value(file))
}

/// `markFirstLaunchReported(file)`: `writeUiState({ firstLaunchReported:
/// true })`, i.e. the patch merged over the saved object, written atomically,
/// with write errors swallowed.
pub fn mark_first_launch_reported_at(file: &std::path::Path) {
    let mut object = load_ui_state_value(file).as_object().cloned().unwrap_or_default();
    object.insert("firstLaunchReported".to_string(), Value::Bool(true));
    let _ = write_json_atomic(file, &Value::Object(object));
}

/// `markFirstLaunchReported()` on the default state file.
pub fn mark_first_launch_reported() {
    mark_first_launch_reported_at(&ui_state_path());
}

// ---------------------------------------------------------------------------
// Theme (nativeTheme.shouldUseDarkColors).
// ---------------------------------------------------------------------------

/// The telemetry theme: the saved `colorScheme` wins when it is `dark` or
/// `light`; `system` follows the OS dark-mode flag.
pub fn theme_name(color_scheme: Option<&str>, system_dark: bool) -> &'static str {
    match crate::apps::desktop::src::main::app::lifecycle::get_color_scheme(color_scheme) {
        "dark" => "dark",
        "light" => "light",
        _ => {
            if system_dark {
                "dark"
            } else {
                "light"
            }
        }
    }
}

// ---------------------------------------------------------------------------
// System metrics (diagnostics/system-metrics.ts:134-161).
// ---------------------------------------------------------------------------

/// The TS `intervalTimer !== null` gate shared by the start and stop.
#[derive(Default)]
pub struct SystemMetricsGate {
    running: Mutex<bool>,
}

impl SystemMetricsGate {
    fn lock(&self) -> std::sync::MutexGuard<'_, bool> {
        self.running.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `if (intervalTimer !== null) return;` → whether the caller should start.
    pub fn begin_start(&self) -> bool {
        let mut running = self.lock();
        if *running {
            return false;
        }
        *running = true;
        true
    }

    /// `clearInterval(intervalTimer); intervalTimer = null`.
    pub fn finish_stop(&self) -> bool {
        std::mem::replace(&mut *self.lock(), false)
    }

    pub fn is_running(&self) -> bool {
        *self.lock()
    }
}

pub fn system_metrics_gate() -> &'static SystemMetricsGate {
    static GATE: OnceLock<SystemMetricsGate> = OnceLock::new();
    GATE.get_or_init(SystemMetricsGate::default)
}

/// `startDesktopSystemMetrics()`: the first call starts the sampler, later
/// calls while running are no-ops.
pub fn start_desktop_system_metrics() -> bool {
    if !system_metrics_gate().begin_start() {
        return false;
    }
    start_system_metrics();
    true
}

/// `stopDesktopSystemMetrics()`: clears the gate. The Rust sampler is a
/// detached thread with no timer to clear, so nothing else is stopped.
pub fn stop_desktop_system_metrics() {
    system_metrics_gate().finish_stop();
}

pub fn desktop_system_metrics_running() -> bool {
    system_metrics_gate().is_running()
}

// ---------------------------------------------------------------------------
// Exit hook (process.on/off('exit')).
// ---------------------------------------------------------------------------

/// `process.off('exit', listener)` for one registered listener.
pub trait ExitHookHandle: Send + Sync {
    fn remove(&self);
}

struct NoopExitHook;

impl ExitHookHandle for NoopExitHook {
    fn remove(&self) {}
}

// ---------------------------------------------------------------------------
// Host surface.
// ---------------------------------------------------------------------------

/// The platform surface `startDesktopServer` touches. Every method has a
/// default except [`start_backend_process`](Self::start_backend_process), the
/// desktop-owned piece a host must provide.
pub trait DesktopServerHost {
    /// `startBrowserHostBridge()`.
    fn start_browser_host_bridge(
        &mut self,
    ) -> Result<Option<Arc<dyn BrowserHostBridgeHandle>>, String> {
        Ok(None)
    }
    /// `createDesktopFeedbackProxyResolver()`. The PAC lookup needs the
    /// Electron session, so a host without a proxy source returns `None` and
    /// `feedbackProxy` is omitted.
    fn create_feedback_proxy_resolver(&mut self) -> Option<FeedbackProxyResolver> {
        None
    }
    /// `resolveKimiHome()`.
    fn resolve_kimi_home(&self) -> PathBuf {
        kimi_home()
    }
    /// `app.getVersion()`.
    fn app_version(&self) -> String {
        crate::app::identity::native_desktop_version().to_string()
    }
    /// `resolveDesktopHostIdentity(homeDir)`.
    fn resolve_desktop_host_identity(&self, home: &std::path::Path) -> DesktopHostIdentity {
        resolve_desktop_host_identity(home, &self.app_version())
    }
    /// `shouldReportFirstLaunch()`.
    fn read_first_launch_state(&mut self) -> bool {
        should_report_first_launch_at(&ui_state_path())
    }
    /// `markFirstLaunchReported()`.
    fn mark_first_launch_reported(&mut self) {
        mark_first_launch_reported()
    }
    /// `nativeTheme.shouldUseDarkColors`.
    fn system_prefers_dark(&self) -> bool {
        false
    }
    /// The saved `colorScheme` of the ui-state file.
    fn saved_color_scheme(&self) -> Option<String> {
        read_ui_state_value()
            .get("colorScheme")
            .and_then(Value::as_str)
            .map(|value| value.to_string())
    }
    /// `launchChannel()`.
    fn launch_channel(&self) -> String {
        launch_channel_name().to_string()
    }
    /// `getRuntimeLocale()`.
    fn runtime_locale(&self) -> Option<String> {
        get_runtime_locale()
    }
    /// `startDesktopBackendProcess(options)`.
    fn start_backend_process(
        &mut self,
        options: DesktopBackendProcessOptions,
    ) -> Result<Arc<dyn DesktopBackendProcessHandle>, String>;
    /// `startDesktopSystemMetrics()`; the returned action is the matching
    /// `stopDesktopSystemMetrics` the handle's close runs. The TS pair closes
    /// over module-level timers, so the port carries the stop action along
    /// with the start. A TS throw becomes `Err`.
    fn start_system_metrics(
        &mut self,
    ) -> Result<Arc<dyn Fn() + Send + Sync>, String> {
        start_desktop_system_metrics();
        let stop: Arc<dyn Fn() + Send + Sync> = Arc::new(stop_desktop_system_metrics);
        Ok(stop)
    }
    /// `process.on('exit', listener)`; the handle removes it again.
    fn register_exit_hook(
        &mut self,
        listener: Arc<dyn Fn() + Send + Sync>,
    ) -> Arc<dyn ExitHookHandle> {
        let _ = listener;
        Arc::new(NoopExitHook)
    }
}

#[derive(Default)]
pub struct DefaultDesktopServerHost;

impl DesktopServerHost for DefaultDesktopServerHost {
    fn start_backend_process(
        &mut self,
        _options: DesktopBackendProcessOptions,
    ) -> Result<Arc<dyn DesktopBackendProcessHandle>, String> {
        Err("embedded backend child process launcher is not configured".to_string())
    }
}

/// The telemetry identity `startDesktopServer` passes to the backend process.
pub fn desktop_server_telemetry_identity(
    host: &dyn DesktopServerHost,
    device_id: &str,
    first_launch: bool,
) -> DesktopBackendTelemetryIdentity {
    DesktopBackendTelemetryIdentity {
        deviceId: device_id.to_string(),
        theme: theme_name(host.saved_color_scheme().as_deref(), host.system_prefers_dark())
            .to_string(),
        launchId: launch_id(),
        releaseChannel: host.launch_channel(),
        locale: host.runtime_locale(),
        firstLaunch: first_launch,
    }
}

// ---------------------------------------------------------------------------
// startDesktopServer.
// ---------------------------------------------------------------------------

/// `startDesktopServer(opts)`: start the backend through `host` and return
/// the handle. On any startup failure the already-started pieces are closed
/// (their errors swallowed) and the original error is returned.
pub fn start_desktop_server(
    host: &mut dyn DesktopServerHost,
    opts: StartDesktopServerOptions,
) -> Result<DesktopServerHandle, String> {
    let feedback_proxy = host.create_feedback_proxy_resolver();
    let mut bridge: Option<Arc<dyn BrowserHostBridgeHandle>> = None;
    let mut backend: Option<Arc<dyn DesktopBackendProcessHandle>> = None;
    let started = (|| -> Result<(Arc<dyn DesktopBackendProcessHandle>, Arc<dyn Fn() + Send + Sync>), String> {
        bridge = host.start_browser_host_bridge()?;
        let identity = host.resolve_desktop_host_identity(&host.resolve_kimi_home());
        let first_launch = host.read_first_launch_state();
        if first_launch {
            host.mark_first_launch_reported();
        }
        let telemetry =
            desktop_server_telemetry_identity(&*host, &identity.device_id, first_launch);
        let process = host.start_backend_process(DesktopBackendProcessOptions {
            webAssetsDir: opts.webAssetsDir.clone(),
            extraCorsOrigins: opts.extraCorsOrigins.clone(),
            debugEndpoints: opts.debugEndpoints,
            browserHost: bridge.clone(),
            telemetry: Some(telemetry),
            feedbackProxy: feedback_proxy,
        })?;
        backend = Some(process.clone());
        let stop_metrics = host.start_system_metrics()?;
        Ok((process, stop_metrics))
    })();
    let (started, stop_metrics) = match started {
        Ok(started) => started,
        Err(error) => {
            // `await backend?.close().catch(() => {})`
            if let Some(backend) = backend {
                let _ = backend.close();
            }
            // `await bridge?.close().catch(() => {})`
            if let Some(bridge) = bridge {
                let _ = bridge.close();
            }
            return Err(error);
        }
    };

    let kill_child_processes_sync: Arc<dyn Fn() + Send + Sync> = {
        let started = started.clone();
        Arc::new(move || started.kill_child_processes_sync())
    };
    let stop_child_processes: Arc<dyn Fn() + Send + Sync> = {
        let started = started.clone();
        Arc::new(move || started.stop_child_processes())
    };
    let recover_hosts: Arc<dyn Fn() + Send + Sync> = {
        let started = started.clone();
        Arc::new(move || started.recover_hosts())
    };
    let shutdown_telemetry: Arc<dyn Fn() + Send + Sync> = {
        let started = started.clone();
        Arc::new(move || started.shutdown_telemetry())
    };
    let exit_hook = host.register_exit_hook(kill_child_processes_sync.clone());

    let close: Arc<dyn Fn() -> Result<(), String> + Send + Sync> = {
        let started = started.clone();
        let bridge = bridge.clone();
        let kill = kill_child_processes_sync.clone();
        let exit_hook = exit_hook.clone();
        let stop_metrics = stop_metrics.clone();
        // Not memoized in the TS either: every call repeats the sequence.
        Arc::new(move || {
            stop_metrics();
            let backend_result = started.close();
            let bridge_result = match &bridge {
                Some(bridge) => bridge.close(),
                None => Ok(()),
            };
            kill();
            exit_hook.remove();
            // A bridge close error overrides the backend's, as the nested
            // `finally` does in the TS.
            bridge_result.and(backend_result)
        })
    };

    Ok(DesktopServerHandle {
        origin: started.origin().to_string(),
        port: started.port(),
        recoverHosts: Some(recover_hosts),
        shutdownTelemetry: shutdown_telemetry,
        killChildProcessesSync: kill_child_processes_sync,
        stopChildProcesses: Some(stop_child_processes),
        close,
    })
}

/// The TS name of [`start_desktop_server`].
pub fn startDesktopServer(
    host: &mut dyn DesktopServerHost,
    opts: StartDesktopServerOptions,
) -> Result<DesktopServerHandle, String> {
    start_desktop_server(host, opts)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- Pure helpers ------------------------------------------------------

    #[core::prelude::v1::test]
    fn launch_id_is_the_dashless_uuid_prefix() {
        assert_eq!(launch_id_from("12345678-90ab-cdef-1234-567890abcdef"), "1234567890ab");
        assert_eq!(launch_id_from("short"), "short");
        assert_eq!(launch_id_from(""), "");
        let generated = launch_id();
        assert_eq!(generated.len(), 12);
        assert!(!generated.contains('-'));
    }

    #[core::prelude::v1::test]
    fn first_launch_reports_unless_saved_true() {
        assert!(should_report_first_launch(&Value::Null));
        assert!(should_report_first_launch(&json!({})));
        assert!(should_report_first_launch(&json!({ "firstLaunchReported": false })));
        assert!(should_report_first_launch(&json!({ "firstLaunchReported": "true" })));
        assert!(!should_report_first_launch(&json!({ "firstLaunchReported": true })));
    }

    #[core::prelude::v1::test]
    fn first_launch_flag_round_trips_through_the_state_file() {
        let dir = std::env::temp_dir().join(format!("kimi-embedded-{}", uuid_v4_string()));
        let file = dir.join("desktop-ui-state.json");
        assert!(should_report_first_launch_at(&file));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, "{not json").unwrap();
        assert!(should_report_first_launch_at(&file));
        std::fs::write(&file, json!({ "onboarded": true }).to_string()).unwrap();
        assert!(should_report_first_launch_at(&file));
        mark_first_launch_reported_at(&file);
        assert!(!should_report_first_launch_at(&file));
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved, json!({ "onboarded": true, "firstLaunchReported": true }));
        mark_first_launch_reported_at(&file);
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved, json!({ "onboarded": true, "firstLaunchReported": true }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn theme_follows_saved_scheme_then_system() {
        assert_eq!(theme_name(None, false), "light");
        assert_eq!(theme_name(None, true), "dark");
        assert_eq!(theme_name(Some("system"), true), "dark");
        assert_eq!(theme_name(Some("system"), false), "light");
        assert_eq!(theme_name(Some("dark"), false), "dark");
        assert_eq!(theme_name(Some("light"), true), "light");
        assert_eq!(theme_name(Some("bogus"), true), "dark");
    }

    #[core::prelude::v1::test]
    fn metrics_gate_starts_once_and_clears_on_stop() {
        let gate = SystemMetricsGate::default();
        assert!(gate.begin_start());
        assert!(gate.is_running());
        assert!(!gate.begin_start());
        assert!(gate.finish_stop());
        assert!(!gate.is_running());
        assert!(!gate.finish_stop());
        assert!(gate.begin_start());
    }

    // ---- Fakes -------------------------------------------------------------

    #[derive(Default)]
    struct FakeBridge {
        events: Arc<Mutex<Vec<String>>>,
        close_error: Option<String>,
    }

    impl BrowserHostBridgeHandle for FakeBridge {
        fn url(&self) -> &str {
            "http://127.0.0.1:1"
        }
        fn token(&self) -> &str {
            "host-token"
        }
        fn close(&self) -> Result<(), String> {
            self.events.lock().unwrap().push("bridge.close".to_string());
            match &self.close_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
    }

    #[derive(Default)]
    struct FakeBackend {
        events: Arc<Mutex<Vec<String>>>,
        close_error: Option<String>,
    }

    impl DesktopBackendProcessHandle for FakeBackend {
        fn origin(&self) -> &str {
            "http://127.0.0.1:54321"
        }
        fn port(&self) -> u16 {
            54321
        }
        fn shutdown_telemetry(&self) {
            self.events.lock().unwrap().push("shutdownTelemetry".to_string());
        }
        fn recover_hosts(&self) {
            self.events.lock().unwrap().push("recoverHosts".to_string());
        }
        fn kill_child_processes_sync(&self) {
            self.events.lock().unwrap().push("kill".to_string());
        }
        fn stop_child_processes(&self) {
            self.events.lock().unwrap().push("stopChildProcesses".to_string());
        }
        fn close(&self) -> Result<(), String> {
            self.events.lock().unwrap().push("backend.close".to_string());
            match &self.close_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
    }

    struct FakeExitHook {
        hooks: Arc<Mutex<Vec<Arc<dyn Fn() + Send + Sync>>>>,
        listener: Arc<dyn Fn() + Send + Sync>,
    }

    impl ExitHookHandle for FakeExitHook {
        fn remove(&self) {
            let mut hooks = self.hooks.lock().unwrap();
            if let Some(index) = hooks.iter().position(|hook| Arc::ptr_eq(hook, &self.listener)) {
                hooks.remove(index);
            }
        }
    }

    struct FakeHost {
        events: Arc<Mutex<Vec<String>>>,
        bridge: Option<Arc<dyn BrowserHostBridgeHandle>>,
        bridge_error: Option<String>,
        backend: Option<Arc<dyn DesktopBackendProcessHandle>>,
        backend_error: Option<String>,
        metrics_error: Option<String>,
        metrics_started: usize,
        exit_hooks: Arc<Mutex<Vec<Arc<dyn Fn() + Send + Sync>>>>,
        first_launch: bool,
        marks: usize,
        saved_color_scheme: Option<String>,
        system_dark: bool,
        feedback_proxy: Option<FeedbackProxyResolver>,
        backend_options: Option<DesktopBackendProcessOptions>,
    }

    impl Default for FakeHost {
        fn default() -> Self {
            Self {
                events: Arc::new(Mutex::new(Vec::new())),
                bridge: None,
                bridge_error: None,
                backend: None,
                backend_error: None,
                metrics_error: None,
                metrics_started: 0,
                exit_hooks: Arc::new(Mutex::new(Vec::new())),
                first_launch: false,
                marks: 0,
                saved_color_scheme: None,
                system_dark: false,
                feedback_proxy: None,
                backend_options: None,
            }
        }
    }

    impl DesktopServerHost for FakeHost {
        fn start_browser_host_bridge(
            &mut self,
        ) -> Result<Option<Arc<dyn BrowserHostBridgeHandle>>, String> {
            match &self.bridge_error {
                Some(error) => Err(error.clone()),
                None => Ok(self.bridge.clone()),
            }
        }
        fn create_feedback_proxy_resolver(&mut self) -> Option<FeedbackProxyResolver> {
            self.feedback_proxy.clone()
        }
        fn resolve_kimi_home(&self) -> PathBuf {
            PathBuf::from("/tmp/kimi-test")
        }
        fn resolve_desktop_host_identity(&self, _home: &std::path::Path) -> DesktopHostIdentity {
            DesktopHostIdentity {
                identity: KimiHostIdentity {
                    product_name: DESKTOP_PRODUCT_NAME.to_string(),
                    version: "1.2.3".to_string(),
                    platform: DESKTOP_MSH_PLATFORM.to_string(),
                },
                device_id: "device-1".to_string(),
            }
        }
        fn read_first_launch_state(&mut self) -> bool {
            self.first_launch
        }
        fn mark_first_launch_reported(&mut self) {
            self.marks += 1;
        }
        fn system_prefers_dark(&self) -> bool {
            self.system_dark
        }
        fn saved_color_scheme(&self) -> Option<String> {
            self.saved_color_scheme.clone()
        }
        fn runtime_locale(&self) -> Option<String> {
            None
        }
        fn start_backend_process(
            &mut self,
            options: DesktopBackendProcessOptions,
        ) -> Result<Arc<dyn DesktopBackendProcessHandle>, String> {
            self.backend_options = Some(options);
            match (&self.backend_error, &self.backend) {
                (Some(error), _) => Err(error.clone()),
                (None, Some(backend)) => Ok(backend.clone()),
                (None, None) => Err("no backend".to_string()),
            }
        }
        fn start_system_metrics(&mut self) -> Result<Arc<dyn Fn() + Send + Sync>, String> {
            if let Some(error) = &self.metrics_error {
                return Err(error.clone());
            }
            self.metrics_started += 1;
            let events = self.events.clone();
            Ok(Arc::new(move || {
                events.lock().unwrap().push("metrics.stop".to_string());
            }))
        }
        fn register_exit_hook(
            &mut self,
            listener: Arc<dyn Fn() + Send + Sync>,
        ) -> Arc<dyn ExitHookHandle> {
            self.exit_hooks.lock().unwrap().push(listener.clone());
            Arc::new(FakeExitHook { hooks: self.exit_hooks.clone(), listener })
        }
    }

    fn backend(events: &Arc<Mutex<Vec<String>>>, close_error: Option<String>) -> Arc<FakeBackend> {
        Arc::new(FakeBackend { events: events.clone(), close_error })
    }

    fn bridge(events: &Arc<Mutex<Vec<String>>>, close_error: Option<String>) -> Arc<FakeBridge> {
        Arc::new(FakeBridge { events: events.clone(), close_error })
    }

    fn host_with(backend: Arc<FakeBackend>, bridge: Arc<FakeBridge>) -> FakeHost {
        FakeHost {
            events: backend.events.clone(),
            bridge: Some(bridge),
            backend: Some(backend),
            ..Default::default()
        }
    }

    // ---- startDesktopServer ------------------------------------------------

    #[core::prelude::v1::test]
    fn starts_bridge_backend_metrics_and_exit_hook() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(&events, None);
        let bridge = bridge(&events, None);
        let mut host = host_with(backend, bridge);
        host.first_launch = true;
        let handle = start_desktop_server(&mut host, StartDesktopServerOptions::default()).unwrap();
        assert_eq!(handle.origin, "http://127.0.0.1:54321");
        assert_eq!(handle.port, 54321);
        assert!(handle.recoverHosts.is_some());
        assert!(handle.stopChildProcesses.is_some());
        assert_eq!(host.metrics_started, 1);
        assert_eq!(host.marks, 1);
        assert_eq!(host.exit_hooks.lock().unwrap().len(), 1);
        let options = host.backend_options.as_ref().unwrap();
        assert!(options.browserHost.is_some());
        assert!(options.feedbackProxy.is_none());
        let telemetry = options.telemetry.clone().unwrap();
        assert_eq!(telemetry.deviceId, "device-1");
        assert_eq!(telemetry.theme, "light");
        assert_eq!(telemetry.releaseChannel, launch_channel_name());
        assert_eq!(telemetry.launchId.len(), 12);
        assert_eq!(telemetry.locale, None);
        assert!(telemetry.firstLaunch);

        // The exit hook and the handle kill the backend's child processes.
        let hook = host.exit_hooks.lock().unwrap()[0].clone();
        hook();
        (handle.killChildProcessesSync)();
        assert_eq!(events.lock().unwrap().iter().filter(|e| e.as_str() == "kill").count(), 2);
        (handle.stopChildProcesses.as_ref().unwrap())();
        (handle.recoverHosts.as_ref().unwrap())();
        (handle.shutdownTelemetry)();
        let events = events.lock().unwrap().clone();
        assert!(events.contains(&"stopChildProcesses".to_string()));
        assert!(events.contains(&"recoverHosts".to_string()));
        assert!(events.contains(&"shutdownTelemetry".to_string()));
    }

    #[core::prelude::v1::test]
    fn first_launch_false_skips_marking_and_reports_false() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = host_with(backend(&events, None), bridge(&events, None));
        host.first_launch = false;
        let _handle = start_desktop_server(&mut host, StartDesktopServerOptions::default()).unwrap();
        assert_eq!(host.marks, 0);
        assert!(!host.backend_options.as_ref().unwrap().telemetry.clone().unwrap().firstLaunch);
    }

    #[core::prelude::v1::test]
    fn theme_and_options_flow_into_the_backend_options() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = host_with(backend(&events, None), bridge(&events, None));
        host.saved_color_scheme = Some("system".to_string());
        host.system_dark = true;
        let proxy: FeedbackProxyResolver = Arc::new(|_url| Ok(Some("http://proxy:1".to_string())));
        host.feedback_proxy = Some(proxy);
        let handle = start_desktop_server(
            &mut host,
            StartDesktopServerOptions {
                webAssetsDir: Some("/assets".to_string()),
                extraCorsOrigins: Some(vec!["http://localhost:9".to_string()]),
                debugEndpoints: Some(true),
            },
        )
        .unwrap();
        let options = host.backend_options.as_ref().unwrap();
        assert_eq!(options.telemetry.clone().unwrap().theme, "dark");
        assert_eq!(options.webAssetsDir.as_deref(), Some("/assets"));
        assert_eq!(options.extraCorsOrigins, Some(vec!["http://localhost:9".to_string()]));
        assert_eq!(options.debugEndpoints, Some(true));
        let proxy = options.feedbackProxy.as_ref().unwrap();
        assert_eq!(proxy("http://x").unwrap(), Some("http://proxy:1".to_string()));
        let _ = (handle.close)();
    }

    #[core::prelude::v1::test]
    fn bridge_failure_leaves_no_backend_to_close() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = host_with(backend(&events, None), bridge(&events, None));
        host.bridge_error = Some("bridge failed".to_string());
        let error = start_desktop_server(&mut host, StartDesktopServerOptions::default())
            .err()
            .expect("bridge failure must fail the start");
        assert_eq!(error, "bridge failed");
        assert!(host.backend_options.is_none());
        assert_eq!(host.metrics_started, 0);
        assert!(host.exit_hooks.lock().unwrap().is_empty());
    }

    #[core::prelude::v1::test]
    fn backend_failure_closes_the_bridge_and_swallows_its_error() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let bridge = bridge(&events, Some("bridge close failure".to_string()));
        let mut host = host_with(backend(&events, None), bridge);
        host.backend_error = Some("backend failed".to_string());
        let error = start_desktop_server(&mut host, StartDesktopServerOptions::default())
            .err()
            .expect("backend failure must fail the start");
        assert_eq!(error, "backend failed");
        assert_eq!(events.lock().unwrap().clone(), vec!["bridge.close".to_string()]);
        assert!(host.exit_hooks.lock().unwrap().is_empty());
    }

    #[core::prelude::v1::test]
    fn metrics_failure_closes_the_started_backend_and_bridge() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = host_with(backend(&events, None), bridge(&events, None));
        host.metrics_error = Some("metrics failed".to_string());
        let error = start_desktop_server(&mut host, StartDesktopServerOptions::default())
            .err()
            .expect("metrics failure must fail the start");
        assert_eq!(error, "metrics failed");
        let events = events.lock().unwrap().clone();
        assert_eq!(events, vec!["backend.close".to_string(), "bridge.close".to_string()]);
        assert!(host.exit_hooks.lock().unwrap().is_empty());
    }

    // ---- close -------------------------------------------------------------

    #[core::prelude::v1::test]
    fn close_stops_metrics_closes_backend_and_bridge_then_sweeps() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = host_with(backend(&events, None), bridge(&events, None));
        let handle = start_desktop_server(&mut host, StartDesktopServerOptions::default()).unwrap();
        let _ = (handle.close)();
        assert_eq!(
            events.lock().unwrap().clone(),
            vec![
                "metrics.stop".to_string(),
                "backend.close".to_string(),
                "bridge.close".to_string(),
                "kill".to_string(),
            ]
        );
        assert!(host.exit_hooks.lock().unwrap().is_empty());
    }

    #[core::prelude::v1::test]
    fn close_still_sweeps_and_drops_the_hook_when_the_backend_close_fails() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = host_with(backend(&events, Some("close failure".to_string())), bridge(&events, None));
        let handle = start_desktop_server(&mut host, StartDesktopServerOptions::default()).unwrap();
        let error = (handle.close)().unwrap_err();
        assert_eq!(error, "close failure");
        let events = events.lock().unwrap().clone();
        let kill_at = events.iter().position(|e| e == "kill").unwrap();
        let close_at = events.iter().position(|e| e == "backend.close").unwrap();
        assert!(kill_at > close_at);
        assert!(events.contains(&"bridge.close".to_string()));
        assert!(host.exit_hooks.lock().unwrap().is_empty());
    }

    #[core::prelude::v1::test]
    fn bridge_close_error_overrides_the_backend_error() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = host_with(
            backend(&events, Some("backend close failure".to_string())),
            bridge(&events, Some("bridge close failure".to_string())),
        );
        let handle = start_desktop_server(&mut host, StartDesktopServerOptions::default()).unwrap();
        assert_eq!((handle.close)().unwrap_err(), "bridge close failure");
        // The node-style close is not memoized: a second call repeats it.
        let _ = (handle.close)();
        let events = events.lock().unwrap().clone();
        assert_eq!(events.iter().filter(|e| e.as_str() == "kill").count(), 2);
    }

    #[core::prelude::v1::test]
    fn close_without_a_bridge_skips_the_bridge() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = FakeHost {
            events: events.clone(),
            backend: Some(backend(&events, None)),
            ..Default::default()
        };
        let handle = start_desktop_server(&mut host, StartDesktopServerOptions::default()).unwrap();
        assert!((handle.close)().is_ok());
        assert_eq!(
            events.lock().unwrap().clone(),
            vec!["metrics.stop".to_string(), "backend.close".to_string(), "kill".to_string()]
        );
    }
}
