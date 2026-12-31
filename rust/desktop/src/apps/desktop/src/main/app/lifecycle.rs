//! Port of `apps/desktop/src/main/app/lifecycle.ts` (346 lines).
//!
//! The TS module is the Electron main-process orchestrator. In the Rust port
//! the Electron surface (windows, tray, menu, server handle, telemetry,
//! terminals) is expressed by the [`LifecycleHost`] trait, and the
//! asynchronous quit steps are injected as futures, so the wiring, the
//! deep-link argv routing, the quit-confirmation state machine and the
//! shutdown step orchestration are plain logic exercisable without Electron.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

fn log_warn(message: &str) {
    crate::apps::desktop::src::main::diagnostics::log::warn(message);
}

fn redact_url_for_log(raw: &str) -> String {
    crate::apps::desktop::src::main::window::window_diagnostics::redact_url_for_log(raw)
}

use std::future::Future;
use std::pin::Pin;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::{Duration, Instant};

pub const TS_SOURCE: &str = "apps/desktop/src/main/app/lifecycle.ts";
pub const TS_LINES: usize = 346;

pub const TS_FUNCTIONS: &[&str] = &["runScreenAction", "main"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("runScreenAction", "function"),
    ("main", "function"),
];

pub const TERMINAL_EXIT_WAIT_MS: u64 = 5_000;
pub const SERVER_CLOSE_WAIT_MS: u64 = 5_000;

/// IPC.deepLinkAuth (`kimi:deep-link-auth`).
pub const IPC_DEEP_LINK_AUTH: &str = "kimi:deep-link-auth";

// ------------------------------------------------------------------------
// Launch actions (windowBridge.ts LaunchActionPayload).
// ------------------------------------------------------------------------

/// windowBridge.ts: `LaunchActionPayload`. (Named `LaunchActionRequest`
/// because `LaunchAction` is the jump-list argv struct.)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchActionRequest {
    NewChat,
    OpenWorkspace { root: String, newChat: Option<bool> },
    OpenSession { sessionId: String },
    PrPreview { pr: u64 },
    OpenSettings { tab: String },
}

impl LaunchActionRequest {
    /// The `action` discriminant of the payload.
    pub fn action_name(&self) -> &'static str {
        match self {
            Self::NewChat => "new-chat",
            Self::OpenWorkspace { .. } => "open-workspace",
            Self::OpenSession { .. } => "open-session",
            Self::PrPreview { .. } => "pr-preview",
            Self::OpenSettings { .. } => "open-settings",
        }
    }

    /// The JSON payload sent over the launch-action channel.
    pub fn to_value(&self) -> Value {
        match self {
            Self::NewChat => json!({ "action": "new-chat" }),
            Self::OpenWorkspace { root, newChat } => match newChat {
                Some(new_chat) => json!({ "action": "open-workspace", "root": root, "newChat": new_chat }),
                None => json!({ "action": "open-workspace", "root": root }),
            },
            Self::OpenSession { sessionId } => json!({ "action": "open-session", "sessionId": sessionId }),
            Self::PrPreview { pr } => json!({ "action": "pr-preview", "pr": pr }),
            Self::OpenSettings { tab } => json!({ "action": "open-settings", "tab": tab }),
        }
    }
}

// ------------------------------------------------------------------------
// Deep-link routing.
// ------------------------------------------------------------------------

/// lifecycle.ts: forwardLaunchArgs
pub fn forward_launch_args(argv: &[String], send: &mut dyn FnMut(LaunchActionRequest)) {
    let (new_chat, workspace) = parse_launch_args(argv);
    if new_chat {
        send(LaunchActionRequest::NewChat);
    }
    if let Some(root) = workspace {
        send(LaunchActionRequest::OpenWorkspace { root, newChat: None });
    }
}

/// lifecycle.ts: notifyDeepLinkAuth
pub fn notify_deep_link_auth(send: &mut dyn FnMut(&str, Option<Value>)) {
    send(IPC_DEEP_LINK_AUTH, None);
}

/// lifecycle.ts: openDeepLinkWorkspace
pub fn open_deep_link_workspace(root: &str, send: &mut dyn FnMut(LaunchActionRequest)) {
    send(LaunchActionRequest::OpenWorkspace { root: root.to_string(), newChat: Some(true) });
}

/// lifecycle.ts: openDeepLinkSession
pub fn open_deep_link_session(session_id: &str, send: &mut dyn FnMut(LaunchActionRequest)) {
    send(LaunchActionRequest::OpenSession { sessionId: session_id.to_string() });
}

/// lifecycle.ts: openDeepLinkPrPreview
pub fn open_deep_link_pr_preview(pr: u64, send: &mut dyn FnMut(LaunchActionRequest)) {
    send(LaunchActionRequest::PrPreview { pr });
}

/// lifecycle.ts: openDeepLinkSettings
pub fn open_deep_link_settings(tab: &str, send: &mut dyn FnMut(LaunchActionRequest)) {
    send(LaunchActionRequest::OpenSettings { tab: tab.to_string() });
}

/// The injectable callbacks `handleDeepLink` receives in the TS.
#[derive(Default)]
pub struct DeepLinkHandlers<'a> {
    pub show_main_window: Option<&'a mut dyn FnMut()>,
    pub notify_auth: Option<&'a mut dyn FnMut()>,
    pub open_workspace: Option<&'a mut dyn FnMut(&str)>,
    pub open_session: Option<&'a mut dyn FnMut(&str)>,
    pub open_pr_preview: Option<&'a mut dyn FnMut(u64)>,
    pub open_settings: Option<&'a mut dyn FnMut(&str)>,
}

/// deep-link.ts: handleDeepLink. Unknown links are ignored and reported as
/// `false`; a known link always shows the main window first and then dispatches
/// to the first matching handler (session ids and workspace roots are already
/// validated by `isKnownDeepLink`, so the TS non-null assertions are safe).
pub fn handle_deep_link(
    url: &str,
    version: &str,
    is_packaged: bool,
    e2e_mode: bool,
    handlers: DeepLinkHandlers<'_>,
) -> bool {
    let Some(route) = deep_link_action(url, version, is_packaged, e2e_mode) else {
        log_warn(&format!(
            "[kimi-desktop] ignoring unknown deep link: {}",
            redact_url_for_log(url)
        ));
        return false;
    };
    let DeepLinkHandlers {
        show_main_window,
        notify_auth,
        open_workspace,
        open_session,
        open_pr_preview,
        open_settings,
    } = handlers;
    if let Some(show) = show_main_window {
        show();
    }
    match route {
        DeepLinkRoute::PrPreview(pr) => {
            if let Some(open) = open_pr_preview {
                open(pr);
            }
        }
        DeepLinkRoute::Settings(tab) => {
            if let Some(open) = open_settings {
                open(&tab);
            }
        }
        DeepLinkRoute::Session(id) => {
            if let Some(open) = open_session {
                open(&id);
            }
        }
        DeepLinkRoute::Workspace(root) => {
            if let Some(open) = open_workspace {
                open(&root);
            }
        }
        DeepLinkRoute::Auth => {
            if let Some(notify) = notify_auth {
                notify();
            }
        }
    }
    true
}

/// lifecycle.ts: routeDeepLink, wired to the renderer launch channel.
pub fn route_deep_link(
    url: &str,
    version: &str,
    is_packaged: bool,
    e2e_mode: bool,
    show_main_window: &mut dyn FnMut(),
    send: &mut dyn FnMut(LaunchActionRequest),
    send_channel: &mut dyn FnMut(&str, Option<Value>),
) {
    // Each handler reborrows the channel, like the TS closures over `send`.
    let send_ptr: *mut dyn FnMut(LaunchActionRequest) = send;
    let send_channel_ptr: *mut dyn FnMut(&str, Option<Value>) = send_channel;
    let mut notify = || {
        // SAFETY: handlers run sequentially inside `handle_deep_link`, never at once.
        unsafe { notify_deep_link_auth(&mut *send_channel_ptr) }
    };
    let mut open_workspace = |root: &str| unsafe { open_deep_link_workspace(root, &mut *send_ptr) };
    let mut open_session = |id: &str| unsafe { open_deep_link_session(id, &mut *send_ptr) };
    let mut open_pr_preview = |pr: u64| unsafe { open_deep_link_pr_preview(pr, &mut *send_ptr) };
    let mut open_settings = |tab: &str| unsafe { open_deep_link_settings(tab, &mut *send_ptr) };
    handle_deep_link(
        url,
        version,
        is_packaged,
        e2e_mode,
        DeepLinkHandlers {
            show_main_window: Some(show_main_window),
            notify_auth: Some(&mut notify),
            open_workspace: Some(&mut open_workspace),
            open_session: Some(&mut open_session),
            open_pr_preview: Some(&mut open_pr_preview),
            open_settings: Some(&mut open_settings),
        },
    );
    let _ = (send_channel_ptr, send_ptr);
}

/// lifecycle.ts: handleSecondInstanceArgv
pub fn handle_second_instance_argv(
    argv: &[String],
    version: &str,
    is_packaged: bool,
    e2e_mode: bool,
    show_main_window: &mut dyn FnMut(),
    send: &mut dyn FnMut(LaunchActionRequest),
    send_channel: &mut dyn FnMut(&str, Option<Value>),
) {
    if let Some(deep_link) = extract_deep_link(argv) {
        route_deep_link(&deep_link, version, is_packaged, e2e_mode, show_main_window, send, send_channel);
        return;
    }
    show_main_window();
    forward_launch_args(argv, send);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeLaunchEffect {
    Action(LaunchActionRequest),
    Auth,
}

pub fn native_launch_environment_for(version: &str, is_packaged: bool) -> AppEnvironment {
    AppEnvironment {
        version: version.to_string(),
        is_packaged,
        e2e_mode: e2e_window_mode(is_packaged, std::env::var("KIMI_DESKTOP_E2E").ok().as_deref()),
        ..AppEnvironment::default()
    }
}

pub fn native_launch_environment() -> AppEnvironment {
    let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
    native_launch_environment_for(&version, packaged)
}

pub fn collect_native_launch(request: &super::single_instance::InstanceLaunch, env: &AppEnvironment) -> RoutedLaunch {
    let argv = request.argv.iter().map(|arg| {
        let Some(value) = arg.strip_prefix("--workspace=") else { return arg.clone(); };
        let value = value.strip_prefix('"').and_then(|value| value.strip_suffix('"')).unwrap_or(value);
        if value.is_empty() || Path::new(value).is_absolute() { return arg.clone(); }
        format!("--workspace={}", request.cwd.join(value).to_string_lossy())
    }).collect::<Vec<_>>();
    handle_second_instance_collecting(&argv, env)
}

pub fn enqueue_native_open_urls(urls: Vec<String>) -> Result<(), String> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let mut inbox = super::single_instance::instance_inbox().lock().map_err(|_| "Native URL-open queue poisoned")?;
    for url in urls {
        let mut request = super::single_instance::InstanceLaunch::new(vec![url], cwd.clone()).map_err(|error| error.to_string())?;
        request.focus = true;
        inbox.push(request).map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub fn enqueue_native_reopen() -> Result<(), String> {
    let mut request = super::single_instance::InstanceLaunch::new(Vec::new(), std::env::current_dir().map_err(|error| error.to_string())?).map_err(|error| error.to_string())?;
    request.focus = true;
    super::single_instance::instance_inbox().lock().map_err(|_| "Native reopen queue poisoned")?.push(request).map_err(|error| error.to_string())
}

fn native_launch_effects() -> &'static Mutex<std::collections::VecDeque<NativeLaunchEffect>> {
    static EFFECTS: OnceLock<Mutex<std::collections::VecDeque<NativeLaunchEffect>>> = OnceLock::new();
    EFFECTS.get_or_init(|| Mutex::new(std::collections::VecDeque::new()))
}

pub fn next_native_launch_effect() -> Result<Option<NativeLaunchEffect>, String> {
    let mut effects = native_launch_effects().lock().map_err(|_| "desktop launch routing queue poisoned".to_string())?;
    if let Some(effect) = effects.pop_front() { return Ok(Some(effect)); }
    let env = native_launch_environment();
    loop {
        let request = super::single_instance::instance_inbox().lock()
            .map_err(|_| "desktop launch inbox poisoned".to_string())?.pop();
        let Some(request) = request else { return Ok(None); };
        let routed = collect_native_launch(&request, &env);
        effects.extend(routed.actions.into_iter().map(NativeLaunchEffect::Action));
        effects.extend(routed.channels.into_iter().filter(|channel| channel == IPC_DEEP_LINK_AUTH).map(|_| NativeLaunchEffect::Auth));
        if let Some(effect) = effects.pop_front() { return Ok(Some(effect)); }
    }
}

pub fn take_native_instance_focus() -> Result<bool, String> {
    super::single_instance::instance_inbox().lock()
        .map(|mut inbox| inbox.take_focus()).map_err(|_| "desktop launch focus queue poisoned".to_string())
}

// ------------------------------------------------------------------------
// Retry-connection guard (module-level `retryingConnection`).
// ------------------------------------------------------------------------

fn retrying_connection() -> &'static AtomicBool {
    static FLAG: OnceLock<AtomicBool> = OnceLock::new();
    FLAG.get_or_init(|| AtomicBool::new(false))
}

/// lifecycle.ts: the `retryingConnection` flag.
pub fn is_retrying_connection() -> bool {
    retrying_connection().load(Ordering::SeqCst)
}

pub fn set_retrying_connection(value: bool) {
    retrying_connection().store(value, Ordering::SeqCst);
}

/// lifecycle.ts: runScreenAction, with the Electron calls injectable.
pub fn run_screen_action(action: ScreenAction, win: &mut dyn ScreenActionWindow) {
    match action {
        ScreenAction::RetryConnection => {
            if is_retrying_connection() {
                return;
            }
            set_retrying_connection(true);
            win.show_startup_screen();
            win.connect_with(Box::new(|| set_retrying_connection(false)));
        }
        ScreenAction::ExportDiagnostics => {
            let locale = win.screen_locale();
            win.export_diagnostics(locale);
        }
        ScreenAction::OpenLogsFolder => win.open_logs_folder(),
        ScreenAction::RestartApp => {
            win.mark_quitting();
            win.relaunch_desktop();
            win.quit();
        }
    }
}

/// The main-window effects `runScreenAction` dispatches to.
pub trait ScreenActionWindow {
    fn show_startup_screen(&mut self);
    /// connect(win); `settled` runs when the connection attempt finishes.
    fn connect_with(&mut self, settled: Box<dyn FnOnce() + '_>);
    /// screenLocale().
    fn screen_locale(&mut self) -> ScreenLocale;
    fn export_diagnostics(&mut self, locale: ScreenLocale);
    fn open_logs_folder(&mut self);
    fn mark_quitting(&mut self);
    fn relaunch_desktop(&mut self);
    fn quit(&mut self);
}

/// A default `ScreenActionWindow` backed by the host.
pub struct HostScreenWindow<'a> {
    pub host: &'a mut dyn LifecycleHost,
}

impl ScreenActionWindow for HostScreenWindow<'_> {
    fn show_startup_screen(&mut self) {
        self.host.show_startup_screen();
    }
    fn connect_with(&mut self, settled: Box<dyn FnOnce() + '_>) {
        self.host.connect(settled);
    }
    fn screen_locale(&mut self) -> ScreenLocale {
        screen_locale(self.host.app_locale().as_deref())
    }
    fn export_diagnostics(&mut self, locale: ScreenLocale) {
        self.host.export_diagnostics(locale);
    }
    fn open_logs_folder(&mut self) {
        self.host.open_logs_folder();
    }
    fn mark_quitting(&mut self) {
        self.host.mark_quitting();
    }
    fn relaunch_desktop(&mut self) {
        self.host.relaunch_desktop();
    }
    fn quit(&mut self) {
        self.host.quit();
    }
}

// ------------------------------------------------------------------------
// closeServerBeforeQuit
// ------------------------------------------------------------------------

/// The shared outcome of the raced server close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerCloseRace {
    /// `closeServerHandle` resolved or rejected: the TS logs the rejection
    /// and resolves `true`, so either way no kill fallback runs.
    Closed,
    /// The 5 s timer won: kill the child processes.
    TimedOut,
}

/// The warning emitted when the server close outlasts the wait.
pub fn server_close_timeout_message() -> String {
    format!("[kimi-desktop] embedded server still closing after {SERVER_CLOSE_WAIT_MS} ms; killing its child processes")
}

/// lifecycle.ts: closeServerBeforeQuit. `close_handle` is the server close
/// future; `stop_child_processes` runs only when it does not settle within
/// [`SERVER_CLOSE_WAIT_MS`]. A failed close resolves like a completed one.
pub fn close_server_before_quit<C, CF, S, SF>(close_handle: C, stop_child_processes: S)
where
    C: FnOnce() -> CF,
    CF: Future<Output = Result<(), String>> + Send + 'static,
    S: FnOnce() -> SF,
    SF: Future<Output = ()>,
{
    let handle = close_handle();
    let race = match wait_with_timeout(handle, Duration::from_millis(SERVER_CLOSE_WAIT_MS)) {
        Some(_) => ServerCloseRace::Closed,
        None => ServerCloseRace::TimedOut,
    };
    if race == ServerCloseRace::Closed {
        return;
    }
    log_warn(&server_close_timeout_message());
    block_on(stop_child_processes());
}

// ------------------------------------------------------------------------
// Minimal future executor (the crate has no async runtime).
// ------------------------------------------------------------------------

struct ThreadWake {
    thread: thread::Thread,
}

impl Wake for ThreadWake {
    fn wake(self: Arc<Self>) {
        self.thread.unpark();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.thread.unpark();
    }
}

/// Drive `future` on the current thread until it resolves.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = Box::pin(future);
    let waker = Waker::from(Arc::new(ThreadWake { thread: thread::current() }));
    let mut cx = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

/// Run `future` on a helper thread and wait at most `timeout` for its value;
/// `None` on timeout (the helper keeps running detached, like the TS promise).
pub fn wait_with_timeout<F: Future + Send + 'static>(future: F, timeout: Duration) -> Option<F::Output>
where
    F::Output: Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    let waiter = thread::current();
    let spawn = thread::Builder::new().spawn(move || {
        let output = block_on(future);
        let _ = tx.send(output);
        waiter.unpark();
    });
    if spawn.is_err() {
        return None;
    }
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(output) = rx.try_recv() {
            return Some(output);
        }
        let now = Instant::now();
        if now >= deadline {
            return None;
        }
        thread::park_timeout(deadline - now);
    }
}

// ------------------------------------------------------------------------
// main() wiring.
// ------------------------------------------------------------------------

/// The facts `main` reads from Electron (`app`, `process`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEnvironment {
    pub version: String,
    pub is_packaged: bool,
    pub platform: String,
    /// `process.argv`.
    pub argv: Vec<String>,
    /// `e2eWindowMode()`.
    pub e2e_mode: Option<E2eWindowMode>,
    /// `app.requestSingleInstanceLock()`.
    pub single_instance_lock: bool,
    /// `app.getLocale()`, for `screenLocale()`.
    pub locale: Option<String>,
}

impl Default for AppEnvironment {
    fn default() -> Self {
        Self {
            version: crate::release::pr_preview_launcher::host_identity().0,
            is_packaged: crate::release::pr_preview_launcher::host_identity().1,
            platform: std::env::consts::OS.to_string(),
            argv: std::env::args().collect(),
            e2e_mode: None,
            single_instance_lock: true,
            locale: None,
        }
    }
}

impl AppEnvironment {
    pub fn e2e_mode_active(&self) -> bool {
        self.e2e_mode.is_some()
    }
}

/// tray.ts: TrayActions.
pub struct TrayActions {
    pub new_chat: Box<dyn FnMut()>,
    pub open_session: Box<dyn FnMut(&str)>,
    pub export_diagnostics: Box<dyn FnMut(ScreenLocale)>,
    pub open_logs_folder: Box<dyn FnMut()>,
    pub quit: Box<dyn FnMut()>,
}

/// updater.ts: UpdateRestartDeps.
pub struct UpdateRestartDeps {
    /// confirmUpdateRestart(getMainWindow()) -> proceed.
    pub confirm_restart: Box<dyn FnMut() -> bool>,
    /// prepareSessionContinue.
    pub prepare_session_continue: fn(&[String]),
    /// closeServerHandle.
    pub before_restart: fn(),
}

/// The `powerMonitor` events lifecycle.ts subscribes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerEvent {
    Resume,
    UnlockScreen,
}

impl PowerEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Resume => "resume",
            Self::UnlockScreen => "unlock-screen",
        }
    }
}

/// The shared `launchRoutingReady` gate plus its queues.
pub type SharedRouting = Arc<Mutex<LaunchRouting>>;

/// The shared `quitConfirmState` plus its armed waits.
pub type SharedQuit = Arc<Mutex<QuitController>>;

/// electron `app` / `nativeTheme` / `powerMonitor` / the main-process helpers
/// lifecycle.ts calls. Every method has a no-op default.
pub trait LifecycleHost {
    /// app.setAppUserModelId.
    fn set_app_user_model_id(&mut self, _id: &str) {}
    /// app.requestSingleInstanceLock.
    fn request_single_instance_lock(&mut self) -> bool {
        true
    }
    /// app.quit.
    fn quit(&mut self) {}
    /// app.whenReady(): the returned future completes when the app is ready.
    fn when_ready(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async {})
    }
    /// app.on('second-instance').
    fn on_second_instance(&mut self, _handler: &mut dyn FnMut(Vec<String>)) {}
    /// app.on('open-url') (the handler runs after `event.preventDefault()`).
    fn on_open_url(&mut self, _handler: &mut dyn FnMut(String)) {}
    /// app.on('activate').
    fn on_activate(&mut self, _handler: &mut dyn FnMut()) {}

    // window/main-window.ts
    fn show_main_window(&mut self) {}
    fn send_launch_action(&mut self, _action: &LaunchActionRequest) {}
    fn send_to_renderer(&mut self, _channel: &str, _args: Option<Value>) {}
    fn show_startup_screen(&mut self) {}
    fn mark_quitting(&mut self) {}
    fn cancel_quitting(&mut self) {}
    fn is_quit_confirm_skipped(&mut self) -> bool {
        false
    }
    fn create_window(&mut self) {}
    fn select_session_in_renderer(&mut self, _session_id: &str) {}
    fn send_menu_action_when_ready(&mut self, _action: &str) {}
    /// reportIfStillRunning: run `report` after the grace period unless the
    /// app is quitting.
    fn report_if_still_running(&mut self, report: Box<dyn FnOnce()>) {
        report();
    }
    /// shouldBlockQuit(getMainWindow()).
    fn should_block_quit(&mut self) -> Pin<Box<dyn Future<Output = Result<bool, String>> + Send>> {
        Box::pin(async { Ok(false) })
    }

    // Start-up / shutdown helpers.
    fn app_locale(&mut self) -> Option<String> {
        None
    }
    fn set_theme_source(&mut self, _scheme: &str) {}
    fn install_app_diagnostics(&mut self) {}
    fn on_power_event(&mut self, _event: PowerEvent) {}
    fn off_power_event(&mut self, _event: PowerEvent) {}
    fn recover_server_hosts(&mut self) {}
    fn install_uncaught_error_notice(&mut self) {}
    fn register_deep_link_scheme(&mut self) {}
    fn register_ipc_handlers(&mut self) {}
    fn init_dock_icon(&mut self) {}
    fn apply_prevent_sleep_on_launch(&mut self) {}
    fn register_renderer_protocol(&mut self, _dist_root: &str) {}
    fn init_screenshot(&mut self) {}
    fn shutdown_screenshot(&mut self) {}
    fn schedule_browser_receipt_pruning(&mut self) {}
    fn build_menu(&mut self) {}
    fn create_tray(&mut self, _actions: TrayActions) {}
    fn destroy_tray(&mut self) {}
    fn unregister_global_shortcuts(&mut self) {}
    fn destroy_browser_view(&mut self) {}
    fn flush_browser_records(&mut self) {}
    fn finalize_window_lifecycle(&mut self) {}
    fn stop_shell_env_probe(&mut self) {}
    fn kill_all_terminals(&mut self) {}
    fn wait_for_terminal_exits(&mut self, _timeout_ms: u64) -> Option<Pin<Box<dyn Future<Output = bool> + Send>>> {
        None
    }
    fn close_server_handle(&mut self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send>> {
        Box::pin(async { Ok(()) })
    }
    fn stop_server_child_processes(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async {})
    }
    fn shutdown_server_telemetry(&mut self) -> Option<Pin<Box<dyn Future<Output = ()> + Send>>> {
        None
    }
    fn init_auto_updater(&mut self, _restart: UpdateRestartDeps) {}
    fn renderer_dist_root(&mut self) -> String {
        String::new()
    }
    /// connect(win): the startup connection attempt; `done` runs when it
    /// settles.
    fn connect(&mut self, _done: Box<dyn FnOnce() + '_>) {}
    /// relaunchDesktop.
    fn relaunch_desktop(&mut self) {}
    /// exportDiagnostics(locale).
    fn export_diagnostics(&mut self, _locale: ScreenLocale) {}
    /// openLogsFolder.
    fn open_logs_folder(&mut self) {}
}

#[derive(Clone, Debug, Default)]
pub struct DesktopLifecycleHost {
    pub app_user_model_id: Option<String>,
    pub quitting: bool,
    pub theme_source: Option<String>,
}

impl LifecycleHost for DesktopLifecycleHost {
    fn set_app_user_model_id(&mut self, id: &str) {
        self.app_user_model_id = Some(id.to_string());
    }
    fn mark_quitting(&mut self) {
        self.quitting = true;
    }
    fn cancel_quitting(&mut self) {
        self.quitting = false;
    }
    fn app_locale(&mut self) -> Option<String> {
        Some(crate::apps::desktop::src::main::app::ui_state::initial_locale().as_str().to_string())
    }
    fn set_theme_source(&mut self, scheme: &str) {
        self.theme_source = Some(scheme.to_string());
    }
    fn open_logs_folder(&mut self) {
        let dir = crate::apps::desktop::src::main::diagnostics::log::logs_dir();
        let _ = std::fs::create_dir_all(&dir);
    }
}

/// `process.uptime() * 1000`, rounded (`Math.round`).
pub fn uptime_ms_rounded(start: Instant) -> i64 {
    (start.elapsed().as_millis() as f64).round() as i64
}

/// Screen locale (`screenLocale()`): the app locale, `zh` only for a `zh*`
/// tag, `en` otherwise (and on any failure).
pub fn screen_locale(app_locale: Option<&str>) -> ScreenLocale {
    match app_locale {
        Some(tag) => ScreenLocale::from_locale_tag(tag),
        None => ScreenLocale::En,
    }
}

/// ui-state.ts: getColorScheme over the saved `color_scheme` value.
pub fn get_color_scheme(saved: Option<&str>) -> &'static str {
    match saved {
        Some("light") => "light",
        Some("dark") => "dark",
        _ => "system",
    }
}

/// lifecycle.ts: `app_launched` / `startup_timing` telemetry once ready.
pub fn track_app_ready(launch: &LaunchAction, uptime_ms: i64) {
    let jump_list = launch.new_chat || launch.workspace.is_some();
    track_desktop_event(
        "app_launched",
        json!({ "launch_intent": if jump_list { "jump_list" } else { "normal" } }),
    );
    track_desktop_event(
        "startup_timing",
        json!({ "phase": "main_ready", "duration_ms": uptime_ms }),
    );
}

/// lifecycle.ts: the `child-process-gone` GPU branch. Only a GPU process that
/// did not exit cleanly is reported, and only while the app is not quitting.
pub fn child_process_gone_report(process_type: &str, reason: &str, app_uptime_ms: i64, is_quitting: bool) -> Option<Value> {
    if process_type != "GPU" || reason == "clean-exit" || is_quitting {
        return None;
    }
    Some(json!({ "process": "gpu", "kind": reason, "app_uptime_ms": app_uptime_ms }))
}

/// lifecycle.ts: `window-all-closed` quits on every platform but darwin.
pub fn quit_on_window_all_closed(platform: &str) -> bool {
    platform != "darwin"
}

/// lifecycle.ts: the platform gate around the Windows app user model id.
pub fn should_set_app_user_model_id(platform: &str) -> bool {
    platform == "win32"
}

/// lifecycle.ts: `main`'s single-instance gate. Packaged builds must win the
/// lock; unpackaged runs (and a won lock) continue.
pub fn should_continue_startup(is_packaged: bool, lock_acquired: bool) -> bool {
    !is_packaged || lock_acquired
}

/// lifecycle.ts: `registerDeepLinkScheme()` runs on every platform; the
/// deep-link module filters darwin / packaged non-win32 itself.
pub fn should_register_deep_link_scheme(_platform: &str) -> bool {
    true
}

/// lifecycle.ts: the tray is created unless the e2e window mode is `quiet`.
pub fn should_create_tray(e2e_mode: Option<E2eWindowMode>) -> bool {
    e2e_mode != Some(E2eWindowMode::Quiet)
}

/// lifecycle.ts: the auto updater is skipped for preview builds.
pub fn should_init_auto_updater(version: &str) -> bool {
    !is_preview_version(version)
}

/// lifecycle.ts: the startup deep-link only applies off darwin.
pub fn startup_deep_link(argv: &[String], platform: &str) -> Option<String> {
    if platform == "darwin" {
        return None;
    }
    extract_deep_link(argv)
}

// ------------------------------------------------------------------------
// Quit confirmation state machine (`quitConfirmState`).
// ------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuitConfirmState {
    #[default]
    Idle,
    Checking,
    Confirmed,
}

impl QuitConfirmState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Checking => "checking",
            Self::Confirmed => "confirmed",
        }
    }
}

/// What a `before-quit` event does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitGateOutcome {
    /// `event.preventDefault()` and run no check (already checking).
    Block,
    /// `event.preventDefault()`, then run the busy-session check.
    StartCheck,
    /// Fall through to the shutdown block.
    Proceed,
}

/// lifecycle.ts: the guards at the top of the `before-quit` listener.
pub fn quit_gate(state: QuitConfirmState, quit_confirm_skipped: bool) -> QuitGateOutcome {
    if state != QuitConfirmState::Confirmed && !quit_confirm_skipped {
        return if state == QuitConfirmState::Checking {
            QuitGateOutcome::Block
        } else {
            QuitGateOutcome::StartCheck
        };
    }
    QuitGateOutcome::Proceed
}

/// What the busy-session check result does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitCheckOutcome {
    /// The state changed while checking: drop the result.
    Ignore,
    /// Blocked: back to idle, cancel the quit marker, show the window.
    Cancelled,
    /// Clear: confirmed, mark quitting, quit.
    Confirmed,
}

/// lifecycle.ts: the `shouldBlockQuit(...).then(...)` branch.
pub fn quit_check_outcome(state: QuitConfirmState, blocked: bool) -> QuitCheckOutcome {
    if state != QuitConfirmState::Checking {
        return QuitCheckOutcome::Ignore;
    }
    if blocked {
        QuitCheckOutcome::Cancelled
    } else {
        QuitCheckOutcome::Confirmed
    }
}

/// lifecycle.ts: the rejection branch of the busy-session check. It fails
/// open: a warning is logged and the quit proceeds.
pub fn quit_check_rejected(state: QuitConfirmState, message: &str) -> Option<QuitCheckOutcome> {
    log_warn(&format!(
        "[kimi-desktop] quit confirmation skipped: busy session check failed ({message})"
    ));
    if state != QuitConfirmState::Checking {
        return None;
    }
    Some(QuitCheckOutcome::Confirmed)
}

/// The one-shot shutdown waits (`telemetryFlushArmed`, `terminalExitWaitArmed`,
/// `serverCloseWaitArmed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShutdownArmed {
    pub telemetry_flush: bool,
    pub terminal_exit_wait: bool,
    pub server_close_wait: bool,
}

impl Default for ShutdownArmed {
    fn default() -> Self {
        Self { telemetry_flush: true, terminal_exit_wait: true, server_close_wait: true }
    }
}

/// What the shutdown block requests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShutdownPlan {
    pub close_server: bool,
    pub flush_telemetry: bool,
    /// Present when the terminal manager exists; the value is the wait limit.
    pub wait_terminal_exits: Option<u64>,
}

/// lifecycle.ts: the `pendingShutdown` collection in the `before-quit` block.
/// Each wait is armed once; a telemetry flush that returns null or a missing
/// terminal manager leaves that flag armed for a later attempt.
pub fn plan_shutdown(armed: &mut ShutdownArmed, telemetry_available: bool, terminal_manager_available: bool) -> ShutdownPlan {
    let mut plan = ShutdownPlan::default();
    if armed.server_close_wait {
        armed.server_close_wait = false;
        plan.close_server = true;
    }
    if armed.telemetry_flush && telemetry_available {
        armed.telemetry_flush = false;
        plan.flush_telemetry = true;
    } else if !telemetry_available {
        armed.telemetry_flush = true;
    }
    if armed.terminal_exit_wait && terminal_manager_available {
        armed.terminal_exit_wait = false;
        plan.wait_terminal_exits = Some(TERMINAL_EXIT_WAIT_MS);
    } else if !terminal_manager_available {
        armed.terminal_exit_wait = true;
    }
    plan
}

impl ShutdownPlan {
    pub fn is_empty(&self) -> bool {
        !self.close_server && !self.flush_telemetry && self.wait_terminal_exits.is_none()
    }
}

/// lifecycle.ts: the warning after the terminal wait drains `false`.
pub fn terminal_exit_warning(drained: bool) -> Option<String> {
    if drained {
        return None;
    }
    Some(format!(
        "[kimi-desktop] quitting with terminals still running after {TERMINAL_EXIT_WAIT_MS} ms"
    ))
}

/// lifecycle.ts: the quit listener's per-event bookkeeping.
pub struct QuitController {
    pub state: QuitConfirmState,
    pub armed: ShutdownArmed,
}

impl Default for QuitController {
    fn default() -> Self {
        Self { state: QuitConfirmState::Idle, armed: ShutdownArmed::default() }
    }
}

/// Phase returned by [`QuitController::begin`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitPhase {
    /// preventDefault, no check (already checking).
    Blocked,
    /// preventDefault, run the busy-session check.
    Checking,
    /// Run the shutdown block; preventDefault only if the plan is non-empty.
    Shutdown,
}

impl QuitController {
    /// The top of the `before-quit` listener.
    pub fn begin(&mut self, quit_confirm_skipped: bool) -> QuitPhase {
        match quit_gate(self.state, quit_confirm_skipped) {
            QuitGateOutcome::Block => QuitPhase::Blocked,
            QuitGateOutcome::StartCheck => {
                self.state = QuitConfirmState::Checking;
                QuitPhase::Checking
            }
            QuitGateOutcome::Proceed => {
                self.state = QuitConfirmState::Confirmed;
                QuitPhase::Shutdown
            }
        }
    }

    /// Apply a resolved busy-session check.
    pub fn settle_check(&mut self, blocked: bool) -> QuitCheckOutcome {
        let outcome = quit_check_outcome(self.state, blocked);
        match outcome {
            QuitCheckOutcome::Ignore => {}
            QuitCheckOutcome::Cancelled => self.state = QuitConfirmState::Idle,
            QuitCheckOutcome::Confirmed => self.state = QuitConfirmState::Confirmed,
        }
        outcome
    }

    /// Apply a rejected busy-session check (fails open).
    pub fn reject_check(&mut self, message: &str) -> Option<QuitCheckOutcome> {
        let outcome = quit_check_rejected(self.state, message)?;
        self.state = QuitConfirmState::Confirmed;
        Some(outcome)
    }

    /// The shutdown block's plan for this event.
    pub fn plan(&mut self, telemetry_available: bool, terminal_manager_available: bool) -> ShutdownPlan {
        plan_shutdown(&mut self.armed, telemetry_available, terminal_manager_available)
    }
}

// ------------------------------------------------------------------------
// Launch routing readiness (pending argv / deep links).
// ------------------------------------------------------------------------

/// The `launchRoutingReady` gate: events that arrive before the renderer
/// routing is ready are queued, and everything queued is replayed once.
#[derive(Default)]
pub struct LaunchRouting {
    pub ready: bool,
    pub pending_second_instance_argv: Vec<Vec<String>>,
    pub pending_deep_links: Vec<String>,
}

impl LaunchRouting {
    /// app.on('second-instance'): returns the argv to handle now, if any.
    pub fn push_second_instance(&mut self, argv: Vec<String>) -> Option<Vec<String>> {
        if !self.ready {
            self.pending_second_instance_argv.push(argv);
            return None;
        }
        Some(argv)
    }

    /// app.on('open-url'): returns the url to route now, if any.
    pub fn push_open_url(&mut self, url: String) -> Option<String> {
        if !self.ready {
            self.pending_deep_links.push(url);
            return None;
        }
        Some(url)
    }

    /// lifecycle.ts: `launchRoutingReady = true` then replay the queues in
    /// order (pending argv first, then pending deep links).
    pub fn mark_ready(&mut self) -> (Vec<Vec<String>>, Vec<String>) {
        let argv = std::mem::take(&mut self.pending_second_instance_argv);
        let links = std::mem::take(&mut self.pending_deep_links);
        self.ready = true;
        (argv, links)
    }
}

// ------------------------------------------------------------------------
// before-quit orchestration.
// ------------------------------------------------------------------------

/// One `before-quit` event.
pub struct QuitEvent<'a> {
    pub controller: &'a mut QuitController,
    pub host: &'a mut dyn LifecycleHost,
}

/// Result of one `before-quit` event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BeforeQuitResult {
    /// `event.preventDefault()`.
    pub prevent_default: bool,
    /// Whether the shutdown block ran (the quit is committed).
    pub shutdown: bool,
}

/// lifecycle.ts: the synchronous cleanup steps in order. Each step is
/// isolated, so a failing step does not stop the remaining ones.
pub fn run_shutdown_cleanups(host: &mut dyn LifecycleHost) {
    host.destroy_browser_view();
    host.flush_browser_records();
    host.finalize_window_lifecycle();
    host.shutdown_screenshot();
    host.stop_shell_env_probe();
    host.kill_all_terminals();
    host.destroy_tray();
    host.unregister_global_shortcuts();
    restore_prevent_sleep_before_quit();
    host.off_power_event(PowerEvent::Resume);
    host.off_power_event(PowerEvent::UnlockScreen);
}

/// lifecycle.ts: the `pendingShutdown` block after the cleanups. Returns
/// whether any wait was armed (which forces `preventDefault`).
pub fn run_pending_shutdown(host: &mut dyn LifecycleHost, controller: &mut QuitController) -> bool {
    let telemetry = host.shutdown_server_telemetry();
    let terminal_exits = host.wait_for_terminal_exits(TERMINAL_EXIT_WAIT_MS);
    let plan = controller.plan(telemetry.is_some(), terminal_exits.is_some());
    if plan.is_empty() {
        return false;
    }
    if plan.close_server {
        let (handle, stopped) = (host.close_server_handle(), host.stop_server_child_processes());
        close_server_before_quit(|| handle, || stopped);
    }
    if plan.flush_telemetry {
        if let Some(flush) = telemetry {
            block_on(flush);
        }
    }
    if plan.wait_terminal_exits.is_some() {
        if let Some(exits) = terminal_exits {
            let drained = block_on(exits);
            if let Some(message) = terminal_exit_warning(drained) {
                log_warn(&message);
            }
        }
    }
    true
}

/// lifecycle.ts: the `before-quit` listener body.
pub fn before_quit(event: QuitEvent<'_>) -> BeforeQuitResult {
    let QuitEvent { controller, host } = event;
    let skipped = host.is_quit_confirm_skipped();
    match controller.begin(skipped) {
        QuitPhase::Blocked => BeforeQuitResult { prevent_default: true, shutdown: false },
        QuitPhase::Checking => {
            let result = block_on(host.should_block_quit());
            match result {
                Ok(blocked) => match controller.settle_check(blocked) {
                    QuitCheckOutcome::Cancelled => {
                        host.cancel_quitting();
                        host.show_main_window();
                    }
                    QuitCheckOutcome::Confirmed => {
                        host.mark_quitting();
                        host.quit();
                    }
                    QuitCheckOutcome::Ignore => {}
                },
                Err(message) => {
                    if controller.reject_check(&message).is_some() {
                        host.mark_quitting();
                        host.quit();
                    }
                }
            }
            BeforeQuitResult { prevent_default: true, shutdown: false }
        }
        QuitPhase::Shutdown => {
            mark_quit_started();
            run_shutdown_cleanups(host);
            let prevent_default = run_pending_shutdown(host, controller);
            BeforeQuitResult { prevent_default, shutdown: true }
        }
    }
}

// ------------------------------------------------------------------------
// main()
// ------------------------------------------------------------------------

/// main's mutable state, shared with the event handlers.
pub struct LifecycleShared {
    pub env: AppEnvironment,
    pub routing: LaunchRouting,
    pub controller: QuitController,
}

fn shared_slot() -> &'static Mutex<Option<Arc<Mutex<LifecycleShared>>>> {
    static SLOT: OnceLock<Mutex<Option<Arc<Mutex<LifecycleShared>>>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// The shared state installed by [`main`], for hosts whose trait-object
/// listeners need to reach it.
pub fn lifecycle_shared() -> Option<Arc<Mutex<LifecycleShared>>> {
    shared_slot().lock().unwrap().clone()
}

fn lock_shared(shared: &Arc<Mutex<LifecycleShared>>) -> std::sync::MutexGuard<'_, LifecycleShared> {
    shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// lifecycle.ts: main
pub fn main(env: AppEnvironment, host: &mut dyn LifecycleHost) {
    if should_set_app_user_model_id(&env.platform) {
        host.set_app_user_model_id(&windows_app_id(env.is_packaged, &env.version));
    }

    if !should_continue_startup(env.is_packaged, host.request_single_instance_lock()) {
        host.quit();
        return;
    }

    start_launch_tracking();
    host.install_uncaught_error_notice();

    host.register_deep_link_scheme();

    let shared = Arc::new(Mutex::new(LifecycleShared {
        env: env.clone(),
        routing: LaunchRouting::default(),
        controller: QuitController::default(),
    }));
    *shared_slot().lock().unwrap() = Some(Arc::clone(&shared));

    // second-instance: queue until the launch routing is ready.
    {
        let shared = Arc::clone(&shared);
        host.on_second_instance(&mut |argv| {
            let pending = {
                let mut state = lock_shared(&shared);
                state.routing.push_second_instance(argv)
            };
            if let Some(argv) = pending {
                let state = lock_shared(&shared);
                let env = state.env.clone();
                let mut show = || {};
                let mut send = |_: LaunchActionRequest| {};
                let mut channel = |_: &str, _: Option<Value>| {};
                handle_second_instance_argv(
                    &argv,
                    &env.version,
                    env.is_packaged,
                    env.e2e_mode.is_some(),
                    &mut show,
                    &mut send,
                    &mut channel,
                );
            }
        });
    }

    // open-url: queue until the launch routing is ready.
    {
        let shared = Arc::clone(&shared);
        host.on_open_url(&mut |url| {
            let ready = {
                let mut state = lock_shared(&shared);
                state.routing.push_open_url(url)
            };
            if let Some(url) = ready {
                let state = lock_shared(&shared);
                let env = state.env.clone();
                let mut show = || {};
                let mut send = |_: LaunchActionRequest| {};
                let mut channel = |_: &str, _: Option<Value>| {};
                route_deep_link(
                    &url,
                    &env.version,
                    env.is_packaged,
                    env.e2e_mode.is_some(),
                    &mut show,
                    &mut send,
                    &mut channel,
                );
            }
        });
    }

    host.register_ipc_handlers();

    let ready_shared = Arc::clone(&shared);
    let started = Instant::now();
    let ready_platform = env.platform.clone();
    let ready_argv = env.argv.clone();
    block_on(host.when_ready());

    let shared = ready_shared;
    let uptime = uptime_ms_rounded(started);
    host.set_theme_source(get_color_scheme(None));
    host.install_app_diagnostics();
    host.on_power_event(PowerEvent::Resume);
    host.on_power_event(PowerEvent::UnlockScreen);
    let launch = parse_launch_args(&ready_argv);
    let launch = LaunchAction { new_chat: launch.0, workspace: launch.1 };
    track_app_ready(&launch, uptime);
    host.init_dock_icon();
    host.apply_prevent_sleep_on_launch();
    let dist_root = host.renderer_dist_root();
    host.register_renderer_protocol(&dist_root);
    host.init_screenshot();
    host.schedule_browser_receipt_pruning();
    host.build_menu();
    host.create_window();
    if should_create_tray(env.e2e_mode) {
        host.create_tray(TrayActions {
            new_chat: Box::new(|| {}),
            open_session: Box::new(|_| {}),
            export_diagnostics: Box::new(|_| {}),
            open_logs_folder: Box::new(|| {}),
            quit: Box::new(|| {}),
        });
    }
    if should_init_auto_updater(&env.version) {
        host.init_auto_updater(UpdateRestartDeps {
            confirm_restart: Box::new(|| true),
            prepare_session_continue: |_| {},
            before_restart: || {},
        });
    }
    if let Some(deep_link) = startup_deep_link(&ready_argv, &ready_platform) {
        route_deep_link_collecting(&deep_link, &env);
    } else {
        forward_launch_args(&ready_argv, &mut |_: LaunchActionRequest| {});
    }
    let (pending_argv, pending_links) = lock_shared(&shared).routing.mark_ready();
    let _ = replay_after_ready(&env, &pending_argv, &pending_links);
    let mut show = || {};
    host.on_activate(&mut show);
}

/// The collected launch-channel traffic of one routing call.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RoutedLaunch {
    pub shown: usize,
    pub actions: Vec<LaunchActionRequest>,
    pub channels: Vec<String>,
}

/// Route one deep link into a [`RoutedLaunch`] record.
pub fn route_deep_link_collecting(url: &str, env: &AppEnvironment) -> RoutedLaunch {
    let mut record = RoutedLaunch::default();
    route_deep_link(
        url,
        &env.version,
        env.is_packaged,
        env.e2e_mode.is_some(),
        &mut || record.shown += 1,
        &mut |action| record.actions.push(action),
        &mut |channel, _| record.channels.push(channel.to_string()),
    );
    record
}

/// Handle one second-instance argv into a [`RoutedLaunch`] record.
pub fn handle_second_instance_collecting(argv: &[String], env: &AppEnvironment) -> RoutedLaunch {
    let mut record = RoutedLaunch::default();
    handle_second_instance_argv(
        argv,
        &env.version,
        env.is_packaged,
        env.e2e_mode.is_some(),
        &mut || record.shown += 1,
        &mut |action| record.actions.push(action),
        &mut |channel, _| record.channels.push(channel.to_string()),
    );
    record
}

/// lifecycle.ts: after `launchRoutingReady = true`, replay the queued argv
/// (in arrival order) and then the queued deep links.
pub fn replay_after_ready(
    env: &AppEnvironment,
    pending_argv: &[Vec<String>],
    pending_links: &[String],
) -> Vec<RoutedLaunch> {
    let mut replayed = Vec::new();
    for argv in pending_argv {
        replayed.push(handle_second_instance_collecting(argv, env));
    }
    for url in pending_links {
        replayed.push(route_deep_link_collecting(url, env));
    }
    replayed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ready future with a value.
    fn ready<T>(value: T) -> impl Future<Output = T> {
        std::future::ready(value)
    }

    /// A future that never resolves.
    fn pending<T>() -> impl Future<Output = T> {
        std::future::pending()
    }

    struct RecordingHost {
        calls: Vec<String>,
        quit_skipped: bool,
        block_result: Result<bool, String>,
        terminal_exits: Option<bool>,
        telemetry: bool,
        close_server: Option<Pin<Box<dyn Future<Output = Result<(), String>> + Send>>>,
        stop_child: Option<Pin<Box<dyn Future<Output = ()> + Send>>>,
    }

    impl Default for RecordingHost {
        fn default() -> Self {
            Self {
                calls: Vec::new(),
                quit_skipped: true,
                block_result: Ok(false),
                terminal_exits: None,
                telemetry: false,
                close_server: None,
                stop_child: None,
            }
        }
    }

    impl LifecycleHost for RecordingHost {
        fn quit(&mut self) {
            self.calls.push("quit".into());
        }
        fn show_main_window(&mut self) {
            self.calls.push("showMainWindow".into());
        }
        fn mark_quitting(&mut self) {
            self.calls.push("markQuitting".into());
        }
        fn cancel_quitting(&mut self) {
            self.calls.push("cancelQuitting".into());
        }
        fn is_quit_confirm_skipped(&mut self) -> bool {
            self.quit_skipped
        }
        fn should_block_quit(&mut self) -> Pin<Box<dyn Future<Output = Result<bool, String>> + Send>> {
            let result = self.block_result.clone();
            Box::pin(async move { result })
        }
        fn wait_for_terminal_exits(&mut self, _timeout_ms: u64) -> Option<Pin<Box<dyn Future<Output = bool> + Send>>> {
            self.terminal_exits.map(|drained| {
                let fut: Pin<Box<dyn Future<Output = bool> + Send>> = Box::pin(async move { drained });
                fut
            })
        }
        fn shutdown_server_telemetry(&mut self) -> Option<Pin<Box<dyn Future<Output = ()> + Send>>> {
            if !self.telemetry {
                return None;
            }
            self.telemetry = false;
            Some(Box::pin(async {}))
        }
        fn close_server_handle(&mut self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send>> {
            self.close_server.take().unwrap_or_else(|| Box::pin(async { Ok(()) }))
        }
        fn stop_server_child_processes(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send>> {
            self.calls.push("stopServerChildProcesses".into());
            self.stop_child.take().unwrap_or_else(|| Box::pin(async {}))
        }
        fn destroy_tray(&mut self) {
            self.calls.push("destroyTray".into());
        }
        fn unregister_global_shortcuts(&mut self) {
            self.calls.push("unregisterGlobalShortcuts".into());
        }
        fn kill_all_terminals(&mut self) {
            self.calls.push("killAllTerminals".into());
        }
        fn finalize_window_lifecycle(&mut self) {
            self.calls.push("finalizeWindowLifecycle".into());
        }
    }

    #[core::prelude::v1::test]
    fn launch_action_payloads_match_the_ts_shapes() {
        assert_eq!(
            LaunchActionRequest::NewChat.to_value(),
            json!({ "action": "new-chat" })
        );
        assert_eq!(
            LaunchActionRequest::OpenWorkspace { root: "/w".into(), newChat: None }.to_value(),
            json!({ "action": "open-workspace", "root": "/w" })
        );
        assert_eq!(
            LaunchActionRequest::OpenWorkspace { root: "/w".into(), newChat: Some(true) }.to_value(),
            json!({ "action": "open-workspace", "root": "/w", "newChat": true })
        );
        assert_eq!(
            LaunchActionRequest::OpenSession { sessionId: "s1".into() }.to_value(),
            json!({ "action": "open-session", "sessionId": "s1" })
        );
        assert_eq!(LaunchActionRequest::PrPreview { pr: 7 }.to_value(), json!({ "action": "pr-preview", "pr": 7 }));
        assert_eq!(
            LaunchActionRequest::OpenSettings { tab: "agent".into() }.to_value(),
            json!({ "action": "open-settings", "tab": "agent" })
        );
        assert_eq!(LaunchActionRequest::PrPreview { pr: 7 }.action_name(), "pr-preview");
        assert_eq!(LaunchActionRequest::NewChat.action_name(), "new-chat");
    }

    #[core::prelude::v1::test]
    fn forwards_jump_list_arguments() {
        let mut sent = Vec::new();
        forward_launch_args(
            &["app".into(), "--new-chat".into(), "--workspace=C:\\work".into()],
            &mut |action| sent.push(action),
        );
        assert_eq!(
            sent,
            vec![
                LaunchActionRequest::NewChat,
                LaunchActionRequest::OpenWorkspace { root: "C:\\work".into(), newChat: None },
            ]
        );

        let mut sent = Vec::new();
        forward_launch_args(&["app".into(), "--workspace".into()], &mut |action| sent.push(action));
        assert!(sent.is_empty());
    }

    #[core::prelude::v1::test]
    fn routes_second_instance_deep_links_before_plain_arguments() {
        let mut shown = 0;
        let mut actions = Vec::new();
        let mut channels: Vec<String> = Vec::new();
        handle_second_instance_argv(
            &["app".into(), "kimi-code://sessions/abc".into(), "--new-chat".into()],
            "1.0.0",
            true,
            false,
            &mut || shown += 1,
            &mut |action| actions.push(action),
            &mut |channel, _| channels.push(channel.to_string()),
        );
        assert_eq!(shown, 1);
        assert_eq!(actions, vec![LaunchActionRequest::OpenSession { sessionId: "abc".into() }]);
        assert!(channels.is_empty());

        // Without a deep link the main window is shown and the launch args forwarded.
        shown = 0;
        handle_second_instance_argv(
            &["app".into(), "--new-chat".into()],
            "1.0.0",
            true,
            false,
            &mut || shown += 1,
            &mut |action| actions.push(action),
            &mut |channel, _| channels.push(channel.to_string()),
        );
        assert_eq!(shown, 1);
        assert_eq!(actions.last(), Some(&LaunchActionRequest::NewChat));
    }

    #[core::prelude::v1::test]
    fn deep_link_handlers_dispatch_by_route() {
        let mut shown = 0;
        let mut auth = 0;
        let mut auth_channel = Vec::new();
        assert!(handle_deep_link(
            "kimi-code://auth/success",
            "1.0.0",
            true,
            false,
            DeepLinkHandlers {
                show_main_window: Some(&mut || shown += 1),
                notify_auth: Some(&mut || {
                    auth += 1;
                    notify_deep_link_auth(&mut |channel, args| {
                        assert!(args.is_none());
                        auth_channel.push(channel.to_string());
                    });
                }),
                ..Default::default()
            },
        ));
        assert_eq!((shown, auth), (1, 1));
        assert_eq!(auth_channel, vec!["kimi:deep-link-auth".to_string()]);

        // Unknown links are ignored without showing the window.
        shown = 0;
        assert!(!handle_deep_link(
            "kimi-code://nope",
            "1.0.0",
            true,
            false,
            DeepLinkHandlers { show_main_window: Some(&mut || shown += 1), ..Default::default() },
        ));
        assert_eq!(shown, 0);

        // Workspace routes open with newChat: true.
        let mut workspace = Vec::new();
        assert!(handle_deep_link(
            "kimi-code://open?root=C%3A%5Cw",
            "1.0.0",
            true,
            false,
            DeepLinkHandlers {
                open_workspace: Some(&mut |root| open_deep_link_workspace(root, &mut |action| workspace.push(action))),
                ..Default::default()
            },
        ));
        assert_eq!(
            workspace,
            vec![LaunchActionRequest::OpenWorkspace { root: "C:\\w".into(), newChat: Some(true) }]
        );
    }

    #[core::prelude::v1::test]
    fn retry_connection_runs_once_until_settled() {
        set_retrying_connection(false);
        let mut effects = Vec::new();
        struct Win<'a>(&'a mut Vec<String>);
        impl ScreenActionWindow for Win<'_> {
            fn show_startup_screen(&mut self) {
                self.0.push("showStartupScreen".into());
            }
            fn connect_with(&mut self, settled: Box<dyn FnOnce() + '_>) {
                self.0.push("connect".into());
                settled();
            }
            fn screen_locale(&mut self) -> ScreenLocale {
                ScreenLocale::En
            }
            fn export_diagnostics(&mut self, locale: ScreenLocale) {
                self.0.push(format!("exportDiagnostics:{locale:?}"));
            }
            fn open_logs_folder(&mut self) {
                self.0.push("openLogsFolder".into());
            }
            fn mark_quitting(&mut self) {
                self.0.push("markQuitting".into());
            }
            fn relaunch_desktop(&mut self) {
                self.0.push("relaunchDesktop".into());
            }
            fn quit(&mut self) {
                self.0.push("quit".into());
            }
        }
        run_screen_action(ScreenAction::RetryConnection, &mut Win(&mut effects));
        assert_eq!(effects, vec!["showStartupScreen".to_string(), "connect".to_string()]);
        assert!(!is_retrying_connection());

        run_screen_action(ScreenAction::ExportDiagnostics, &mut Win(&mut effects));
        run_screen_action(ScreenAction::OpenLogsFolder, &mut Win(&mut effects));
        run_screen_action(ScreenAction::RestartApp, &mut Win(&mut effects));
        assert_eq!(
            effects[2..],
            [
                "exportDiagnostics:En",
                "openLogsFolder",
                "markQuitting",
                "relaunchDesktop",
                "quit"
            ]
        );
    }

    #[core::prelude::v1::test]
    fn close_server_times_out_into_the_kill_fallback() {
        // A close that never settles must kill the child processes after the wait.
        let mut killed = false;
        close_server_before_quit(|| pending::<Result<(), String>>(), || {
            killed = true;
            ready(())
        });
        assert!(killed);

        // A settled close (even a failed one) skips the fallback.
        let mut killed = false;
        close_server_before_quit(|| ready(Err("close failed".to_string())), || {
            killed = true;
            ready(())
        });
        assert!(!killed);
    }

    #[core::prelude::v1::test]
    fn quit_gate_tracks_the_confirmation_state() {
        assert_eq!(quit_gate(QuitConfirmState::Idle, false), QuitGateOutcome::StartCheck);
        assert_eq!(quit_gate(QuitConfirmState::Checking, false), QuitGateOutcome::Block);
        assert_eq!(quit_gate(QuitConfirmState::Confirmed, false), QuitGateOutcome::Proceed);
        assert_eq!(quit_gate(QuitConfirmState::Idle, true), QuitGateOutcome::Proceed);
        assert_eq!(quit_gate(QuitConfirmState::Checking, true), QuitGateOutcome::Proceed);

        assert_eq!(quit_check_outcome(QuitConfirmState::Checking, true), QuitCheckOutcome::Cancelled);
        assert_eq!(quit_check_outcome(QuitConfirmState::Checking, false), QuitCheckOutcome::Confirmed);
        assert_eq!(quit_check_outcome(QuitConfirmState::Confirmed, false), QuitCheckOutcome::Ignore);
        assert_eq!(quit_check_rejected(QuitConfirmState::Idle, "boom"), None);
        assert_eq!(quit_check_rejected(QuitConfirmState::Checking, "boom"), Some(QuitCheckOutcome::Confirmed));
    }

    #[core::prelude::v1::test]
    fn quit_controller_retries_after_a_cancelled_confirmation() {
        let mut controller = QuitController::default();
        assert_eq!(controller.begin(false), QuitPhase::Checking);
        assert_eq!(controller.begin(false), QuitPhase::Blocked);
        assert_eq!(controller.settle_check(true), QuitCheckOutcome::Cancelled);
        assert_eq!(controller.state, QuitConfirmState::Idle);
        // A stale result from the cancelled check is ignored.
        assert_eq!(controller.settle_check(false), QuitCheckOutcome::Ignore);
        assert_eq!(controller.begin(false), QuitPhase::Checking);
        assert_eq!(controller.settle_check(false), QuitCheckOutcome::Confirmed);
        assert_eq!(controller.begin(false), QuitPhase::Shutdown);
    }

    #[core::prelude::v1::test]
    fn shutdown_waits_arm_once() {
        let mut armed = ShutdownArmed::default();
        let plan = plan_shutdown(&mut armed, true, true);
        assert_eq!(plan, ShutdownPlan { close_server: true, flush_telemetry: true, wait_terminal_exits: Some(TERMINAL_EXIT_WAIT_MS) });
        assert!(!plan.is_empty());
        // Everything re-armed only when the underlying step is unavailable.
        assert!(plan_shutdown(&mut armed, true, true).is_empty());
        let plan = plan_shutdown(&mut armed, false, false);
        assert!(plan.is_empty());
        assert!(armed.telemetry_flush && armed.terminal_exit_wait);
        assert!(!armed.server_close_wait);
        assert!(terminal_exit_warning(true).is_none());
        assert_eq!(
            terminal_exit_warning(false).as_deref(),
            Some("[kimi-desktop] quitting with terminals still running after 5000 ms")
        );
    }

    #[core::prelude::v1::test]
    fn before_quit_confirms_then_shuts_down_once() {
        let mut host = RecordingHost { quit_skipped: false, block_result: Ok(true), ..Default::default() };
        let mut controller = QuitController::default();
        let first = before_quit(QuitEvent { controller: &mut controller, host: &mut host });
        assert!(first.prevent_default);
        assert!(!first.shutdown);
        assert_eq!(host.calls, vec!["cancelQuitting".to_string(), "showMainWindow".to_string()]);

        host.block_result = Ok(false);
        let second = before_quit(QuitEvent { controller: &mut controller, host: &mut host });
        assert!(second.prevent_default);
        assert!(!second.shutdown);
        assert_eq!(host.calls.last(), Some(&"quit".to_string()));
        assert_eq!(controller.state, QuitConfirmState::Confirmed);

        // The confirmed state now falls through to the shutdown block; the
        // first pass still arms the pending server-close wait.
        let third = before_quit(QuitEvent { controller: &mut controller, host: &mut host });
        assert!(third.prevent_default);
        assert!(third.shutdown);
        for step in ["finalizeWindowLifecycle", "killAllTerminals", "destroyTray", "unregisterGlobalShortcuts"] {
            assert!(host.calls.contains(&step.to_string()), "missing {step}");
        }
        // Once the armed work is unavailable, the next pass no longer prevents.
        let fourth = before_quit(QuitEvent { controller: &mut controller, host: &mut host });
        assert!(!fourth.prevent_default);
        assert!(fourth.shutdown);
    }

    #[core::prelude::v1::test]
    fn before_quit_fails_open_when_the_check_rejects() {
        let mut host = RecordingHost {
            quit_skipped: false,
            block_result: Err("telemetry exploded".into()),
            ..Default::default()
        };
        let mut controller = QuitController::default();
        let result = before_quit(QuitEvent { controller: &mut controller, host: &mut host });
        assert!(result.prevent_default);
        assert_eq!(host.calls, vec!["markQuitting".to_string(), "quit".to_string()]);
        assert_eq!(controller.state, QuitConfirmState::Confirmed);
    }

    #[core::prelude::v1::test]
    fn launch_routing_queues_until_ready_then_replays_in_order() {
        let mut routing = LaunchRouting::default();
        assert_eq!(routing.push_second_instance(vec!["a".into()]), None);
        assert_eq!(routing.push_open_url("kimi-code://auth/success".into()), None);
        assert_eq!(routing.push_second_instance(vec!["b".into()]), None);
        let (argv, links) = routing.mark_ready();
        assert_eq!(argv, vec![vec!["a".to_string()], vec!["b".to_string()]]);
        assert_eq!(links, vec!["kimi-code://auth/success".to_string()]);
        // After ready the events are handled immediately.
        assert_eq!(routing.push_second_instance(vec!["c".into()]), Some(vec!["c".to_string()]));
        assert_eq!(routing.push_open_url("u".into()), Some("u".to_string()));
    }

    #[core::prelude::v1::test]
    fn startup_gates_match_the_ts() {
        assert_eq!(screen_locale(Some("zh-CN")), ScreenLocale::Zh);
        assert_eq!(screen_locale(Some("en-US")), ScreenLocale::En);
        assert_eq!(screen_locale(None), ScreenLocale::En);
        assert_eq!(get_color_scheme(Some("dark")), "dark");
        assert_eq!(get_color_scheme(Some("light")), "light");
        assert_eq!(get_color_scheme(Some("system")), "system");
        assert_eq!(get_color_scheme(None), "system");
        assert!(quit_on_window_all_closed("win32"));
        assert!(!quit_on_window_all_closed("darwin"));
        assert!(should_set_app_user_model_id("win32"));
        assert!(!should_set_app_user_model_id("linux"));
        assert!(should_continue_startup(false, false));
        assert!(should_continue_startup(true, true));
        assert!(!should_continue_startup(true, false));
        assert!(!should_create_tray(Some(E2eWindowMode::Quiet)));
        assert!(should_create_tray(Some(E2eWindowMode::Visible)));
        assert!(should_create_tray(None));
        assert!(!should_init_auto_updater("1.2.3-preview.1"));
        assert!(should_init_auto_updater("1.2.3"));
        assert_eq!(startup_deep_link(&["kimi-code://auth/success".into()], "darwin"), None);
        assert_eq!(
            startup_deep_link(&["kimi-code://auth/success".into()], "win32").as_deref(),
            Some("kimi-code://auth/success")
        );
        assert_eq!(
            child_process_gone_report("GPU", "crashed", 1234, false),
            Some(json!({ "process": "gpu", "kind": "crashed", "app_uptime_ms": 1234 }))
        );
        assert_eq!(child_process_gone_report("GPU", "clean-exit", 1, false), None);
        assert_eq!(child_process_gone_report("GPU", "crashed", 1, true), None);
        assert_eq!(child_process_gone_report("Utility", "crashed", 1, false), None);
    }

    #[core::prelude::v1::test]
    fn tracks_app_ready_with_the_jump_list_intent() {
        let index = telemetry_lock().pending.len();
        track_app_ready(&LaunchAction { new_chat: false, workspace: None }, 42);
        track_app_ready(&LaunchAction { new_chat: true, workspace: None }, 43);
        let state = telemetry_lock();
        let added: Vec<(String, Value)> = state
            .pending
            .iter()
            .skip(index)
            .map(|event| (event.event.clone(), event.properties.clone()))
            .collect();
        drop(state);
        assert_eq!(added.len(), 4);
        assert_eq!(added[0].0, "app_launched");
        assert_eq!(added[0].1, json!({ "launch_intent": "normal" }));
        assert_eq!(added[1], ("startup_timing".to_string(), json!({ "phase": "main_ready", "duration_ms": 42 })));
        assert_eq!(added[2].0, "app_launched");
        assert_eq!(added[2].1, json!({ "launch_intent": "jump_list" }));
        assert_eq!(added[3], ("startup_timing".to_string(), json!({ "phase": "main_ready", "duration_ms": 43 })));
    }

    fn native_request(argv: &[&str]) -> super::super::single_instance::InstanceLaunch {
        super::super::single_instance::InstanceLaunch::new(
            argv.iter().map(|arg| arg.to_string()).collect(), std::env::current_dir().unwrap(),
        ).unwrap()
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_handoff_uses_original_host_version_and_packaging() {
        for (version, packaged, scheme) in [("0.1.0", false, "kimi-code-canary"), ("2.11.0-canary.42", true, "kimi-code-canary")] {
            let env = native_launch_environment_for(version, packaged);
            assert_eq!(env.version, version);
            assert_eq!(env.is_packaged, packaged);
            let request = native_request(&["preview-release-executable", &format!("{scheme}://pr-preview/42")]);
            assert_eq!(collect_native_launch(&request, &env).actions, vec![LaunchActionRequest::PrPreview { pr: 42 }]);
        }
    }

    #[core::prelude::v1::test]
    fn native_handoff_resolves_workspace_against_sender_cwd_and_preserves_order() {
        let env = AppEnvironment { version: "1.0.0".into(), is_packaged: true, ..Default::default() };
        let request = native_request(&["fixture", "--new-chat", "--workspace=\"项目 workspace\""]);
        let routed = collect_native_launch(&request, &env);
        assert_eq!(routed.shown, 1);
        assert_eq!(routed.actions, vec![
            LaunchActionRequest::NewChat,
            LaunchActionRequest::OpenWorkspace { root: request.cwd.join("项目 workspace").to_string_lossy().into_owned(), newChat: None },
        ]);
        let absolute = std::env::current_dir().unwrap().join("absolute project").to_string_lossy().into_owned();
        let request = native_request(&["fixture", &format!("--workspace={absolute}")]);
        assert_eq!(collect_native_launch(&request, &env).actions,
            vec![LaunchActionRequest::OpenWorkspace { root: absolute, newChat: None }]);
    }

    #[core::prelude::v1::test]
    fn native_handoff_keeps_deep_link_precedence_auth_and_channel_guards() {
        let env = AppEnvironment { version: "1.0.0".into(), is_packaged: true, ..Default::default() };
        let no_args = collect_native_launch(&native_request(&["fixture"]), &env);
        assert_eq!(no_args.shown, 1);
        assert!(no_args.actions.is_empty());
        let request = native_request(&["fixture", "--new-chat", "--workspace=ignored", "kimi-code://sessions/abc"]);
        assert_eq!(collect_native_launch(&request, &env).actions,
            vec![LaunchActionRequest::OpenSession { sessionId: "abc".into() }]);
        let settings = native_request(&["fixture", "kimi-code://settings/agent"]);
        assert_eq!(collect_native_launch(&settings, &env).actions,
            vec![LaunchActionRequest::OpenSettings { tab: "agent".into() }]);
        let auth = native_request(&["fixture", "kimi-code://auth/success"]);
        assert_eq!(collect_native_launch(&auth, &env).channels, vec![IPC_DEEP_LINK_AUTH.to_string()]);
        let preview = native_request(&["fixture", "kimi-code-canary://pr-preview/42", "--new-chat"]);
        assert!(collect_native_launch(&preview, &env).actions.is_empty());
        let canary = AppEnvironment { version: "1.0.0-canary.1".into(), ..env.clone() };
        assert_eq!(collect_native_launch(&preview, &canary).actions, vec![LaunchActionRequest::PrPreview { pr: 42 }]);
        assert!(collect_native_launch(&request, &canary).actions.is_empty());
        let workspace = native_request(&["fixture", "kimi-code://open?root=C%3A%5Cwork"]);
        assert_eq!(collect_native_launch(&workspace, &env).actions,
            vec![LaunchActionRequest::OpenWorkspace { root: "C:\\work".into(), newChat: Some(true) }]);
    }

    #[core::prelude::v1::test]
    fn replays_pending_argv_then_deep_links_after_ready() {
        let env = AppEnvironment {
            version: "1.0.0".into(),
            is_packaged: true,
            platform: "win32".into(),
            argv: Vec::new(),
            e2e_mode: None,
            single_instance_lock: true,
            locale: None,
        };
        let replayed = replay_after_ready(
            &env,
            &[vec!["app".into(), "--new-chat".into()], vec!["app".into(), "kimi-code://sessions/s1".into()]],
            &["kimi-code://settings/agent".into(), "kimi-code://auth/success".into()],
        );
        assert_eq!(replayed.len(), 4);
        // Queued second-instance argv: plain args show the window and forward
        // the launch action; a deep link routes instead.
        assert_eq!(replayed[0].shown, 1);
        assert_eq!(replayed[0].actions, vec![LaunchActionRequest::NewChat]);
        assert_eq!(replayed[1].shown, 1);
        assert_eq!(replayed[1].actions, vec![LaunchActionRequest::OpenSession { sessionId: "s1".into() }]);
        // Queued deep links, in arrival order.
        assert_eq!(replayed[2].shown, 1);
        assert_eq!(replayed[2].actions, vec![LaunchActionRequest::OpenSettings { tab: "agent".into() }]);
        assert_eq!(replayed[3].shown, 1);
        assert_eq!(replayed[3].actions, Vec::<LaunchActionRequest>::new());
        assert_eq!(replayed[3].channels, vec![IPC_DEEP_LINK_AUTH.to_string()]);
    }
}
