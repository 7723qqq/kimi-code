//! Port of `apps/desktop/src/main/release/pr-preview-boot.ts` (327 lines).
//!
//! Boots an active PR preview bundle and owns its rollback paths: the
//! persisted-state decisions, runtime-context installation and the
//! escape-menu / watchdog hooks, checking the bundle through
//! `check_bundle_compatibility` (`pr-preview.rs`). Electron-bound wiring
//! (menus, IPC, `process` globals, `createRequire`) stays behind
//! `PrPreviewBootHost`; the menu patch state machine, the boot watchdog and
//! the boot flow are plain Rust.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::main::release::pr_preview::check_bundle_compatibility;
use crate::apps::desktop::src::main::release::pr_preview_runtime::PrPreviewRuntimeContext;
use crate::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

pub const TS_SOURCE: &str = "apps/desktop/src/main/release/pr-preview-boot.ts";
pub const TS_LINES: usize = 327;

pub const TS_FUNCTIONS: &[&str] = &["bootActivePrPreview"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BootPrPreviewDeps", "interface"),
    ("bootActivePrPreview", "function"),
];

/// `id` of the host-menu exit entry.
pub const HOST_EXIT_PR_PREVIEW_MENU_ID: &str = "host-exit-pr-preview";
/// `--no-pr-preview`
pub const NO_PR_PREVIEW_FLAG: &str = "--no-pr-preview";
/// `KIMI_DISABLE_PR_PREVIEW=1` disables the preview like the flag does.
pub const DISABLE_PR_PREVIEW_ENV: &str = "KIMI_DISABLE_PR_PREVIEW";
pub const RENDERER_DEV_URL_ENV: &str = "KIMI_RENDERER_DEV_URL";
pub const DESKTOP_RENDERER_URL_ENV: &str = "KIMI_DESKTOP_RENDERER_URL";
pub const NODE_PATH_ENV: &str = "NODE_PATH";

/// `Module` seen through its private `_initPaths` field. The TS type is
/// `() => void`; a Rust host reports failure through `Result`.
#[derive(Default)]
pub struct ModuleInternal {
    pub _initPaths: Option<Box<dyn FnMut() -> Result<(), String>>>,
}

/// `delimiter` from `node:path`: `;` on Windows, `:` elsewhere.
pub fn path_delimiter(platform: &str) -> char {
    if platform == "win32" {
        ';'
    } else {
        ':'
    }
}

/// `join(hostAppPath, 'node_modules')`.
pub fn host_node_modules_dir(host_app_path: &str) -> String {
    Path::new(host_app_path)
        .join("node_modules")
        .to_string_lossy()
        .to_string()
}

/// The `NODE_PATH` value that puts the host's `node_modules` first.
pub fn host_node_modules_path(host_app_path: &str, previous_node_path: Option<&str>, delimiter: char) -> String {
    let host_node_modules = host_node_modules_dir(host_app_path);
    match previous_node_path {
        Some(previous) => format!("{host_node_modules}{delimiter}{previous}"),
        None => host_node_modules,
    }
}

/// Restores `NODE_PATH` when dropped, the `finally` of the TS function.
struct NodePathRestore<'a> {
    env: &'a mut BTreeMap<String, String>,
    previous: Option<String>,
}

impl Drop for NodePathRestore<'_> {
    fn drop(&mut self) {
        match self.previous.take() {
            Some(previous) => {
                self.env.insert(NODE_PATH_ENV.to_string(), previous);
            }
            None => {
                self.env.remove(NODE_PATH_ENV);
            }
        }
    }
}

/// `injectHostNodeModulesPath(hostAppPath)`: prepend the host's
/// `node_modules` to `NODE_PATH`, run `Module._initPaths`, then restore the
/// previous `NODE_PATH` even on failure. A module without `_initPaths` leaves
/// the environment untouched.
pub fn inject_host_node_modules_path(
    host_app_path: &str,
    env: &mut BTreeMap<String, String>,
    delimiter: char,
    module: &mut ModuleInternal,
) -> Result<(), String> {
    let Some(init_paths) = module._initPaths.as_mut() else {
        return Ok(());
    };
    let previous_node_path = env.get(NODE_PATH_ENV).cloned();
    env.insert(
        NODE_PATH_ENV.to_string(),
        host_node_modules_path(host_app_path, previous_node_path.as_deref(), delimiter),
    );
    let _restore = NodePathRestore { env, previous: previous_node_path };
    init_paths()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostMenuItemKind {
    Normal,
    Separator,
}

/// The slice of an Electron `MenuItem` the escape-menu hook touches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostMenuItem {
    pub id: Option<String>,
    pub label: Option<String>,
    pub kind: HostMenuItemKind,
    pub submenu: Option<Vec<HostMenuItem>>,
}

impl HostMenuItem {
    /// `new MenuItem({ type: 'separator' })`
    pub fn separator() -> Self {
        Self { id: None, label: None, kind: HostMenuItemKind::Separator, submenu: None }
    }

    /// `new MenuItem({ id, label, click })` for the exit entry; the click
    /// handler is `exitPrPreviewFromHostMenu` on the host side.
    pub fn exit_pr_preview(label: String) -> Self {
        Self {
            id: Some(HOST_EXIT_PR_PREVIEW_MENU_ID.to_string()),
            label: Some(label),
            kind: HostMenuItemKind::Normal,
            submenu: None,
        }
    }
}

/// `app.getLocale().toLowerCase().startsWith('zh')` picks the Chinese label.
pub fn escape_menu_label(active: &PrPreviewActiveInfo, locale: &str) -> String {
    if locale.to_lowercase().starts_with("zh") {
        format!("PR #{} ({}) — 退出 PR 预览并重启", active.pr, active.short_sha)
    } else {
        format!("PR #{} ({}) — Exit PR Preview & Restart", active.pr, active.short_sha)
    }
}

/// Hook bookkeeping shared by the application-menu and dock-menu wrappers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostEscapeMenuState {
    pub menu_hook_installed: bool,
    pub dock_menu_hook_installed: bool,
    pub patched_menus: BTreeSet<usize>,
}

impl HostEscapeMenuState {
    pub fn is_menu_patched(&self, menu: usize) -> bool {
        self.patched_menus.contains(&menu)
    }

    /// Adds the menu to the patched set; true when it was not there before.
    pub fn mark_menu_patched(&mut self, menu: usize) -> bool {
        self.patched_menus.insert(menu)
    }
}

/// The body of the wrapped `Menu.setApplicationMenu`: appends a separator and
/// the exit entry to the last (or first) top-level item's submenu. The menu is
/// marked patched before the submenu is inspected, exactly like the TS.
pub fn patch_application_menu(
    state: &mut HostEscapeMenuState,
    menu: usize,
    items: &mut Vec<HostMenuItem>,
    runtime_active: bool,
    active: &PrPreviewActiveInfo,
    locale: &str,
) -> bool {
    if !runtime_active || state.is_menu_patched(menu) {
        return false;
    }
    state.mark_menu_patched(menu);
    let Some(target) = items.len().checked_sub(1) else {
        return false;
    };
    let Some(submenu) = items[target].submenu.as_mut() else {
        return false;
    };
    submenu.push(HostMenuItem::separator());
    submenu.push(HostMenuItem::exit_pr_preview(escape_menu_label(active, locale)));
    true
}

/// The body of the wrapped `app.dock.setMenu`: appends a separator (only when
/// the menu already has items) and the exit entry. The menu is marked patched
/// before anything is appended.
pub fn patch_dock_menu(
    state: &mut HostEscapeMenuState,
    menu: usize,
    items: &mut Vec<HostMenuItem>,
    runtime_active: bool,
    active: &PrPreviewActiveInfo,
    locale: &str,
) -> bool {
    if !runtime_active || state.is_menu_patched(menu) {
        return false;
    }
    state.mark_menu_patched(menu);
    if !items.is_empty() {
        items.push(HostMenuItem::separator());
    }
    items.push(HostMenuItem::exit_pr_preview(escape_menu_label(active, locale)));
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostEscapeMenuInstallPlan {
    pub install_application_menu_hook: bool,
    pub schedule_darwin_dock_hook: bool,
}

/// `installHostEscapeMenu`: install the application-menu hook once and, on
/// darwin, schedule the dock hook after `app.whenReady()`.
pub fn plan_host_escape_menu_install(state: &mut HostEscapeMenuState, platform: &str) -> HostEscapeMenuInstallPlan {
    let install_application_menu_hook = !state.menu_hook_installed;
    if install_application_menu_hook {
        state.menu_hook_installed = true;
    }
    HostEscapeMenuInstallPlan {
        install_application_menu_hook,
        schedule_darwin_dock_hook: platform == "darwin",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DarwinDockMenuPlan {
    /// No runtime context or no `app.dock`: the `whenReady` callback returns false.
    Skip,
    /// Reset the dock menu without installing the hook.
    ResetMenu,
    /// Install the dock hook, then reset the dock menu.
    InstallHookAndResetMenu,
}

/// The `app.whenReady().then(...)` body on darwin. Whenever a plan other than
/// `Skip` is returned the host calls `app.dock.setMenu(Menu.buildFromTemplate([]))`.
pub fn plan_darwin_dock_menu(state: &mut HostEscapeMenuState, runtime_active: bool, dock_available: bool) -> DarwinDockMenuPlan {
    if !runtime_active || !dock_available {
        return DarwinDockMenuPlan::Skip;
    }
    if state.dock_menu_hook_installed {
        DarwinDockMenuPlan::ResetMenu
    } else {
        state.dock_menu_hook_installed = true;
        DarwinDockMenuPlan::InstallHookAndResetMenu
    }
}

/// Host actions of the exit entry's click handler.
pub trait HostExitMenuActions {
    /// `getPrPreviewRuntimeContext()?.requestExit`: calls it and returns true
    /// when it was defined. The returned promise is ignored, as in the TS.
    fn request_exit(&mut self) -> bool;
    /// `scheduleDesktopRelaunch()`
    fn schedule_relaunch(&mut self);
}

/// `exitPrPreviewFromHostMenu(userDataDir)`: ask the running preview to exit,
/// or clear the persisted active state and relaunch the host.
pub fn exit_pr_preview_from_host_menu(user_data_dir: &str, host: &mut dyn HostExitMenuActions) -> Result<(), String> {
    if host.request_exit() {
        return Ok(());
    }
    let current = read_persisted_pr_preview_state(user_data_dir);
    let mut next = current.as_object().cloned().unwrap_or_default();
    next.insert("active".into(), Value::Null);
    next.insert("bootFailures".into(), json!(0));
    next.remove("lastBootError");
    write_persisted_pr_preview_state(user_data_dir, &Value::Object(next))?;
    host.schedule_relaunch();
    Ok(())
}

/// The boot watchdog: once the main frame reports a startup milestone the boot
/// is healthy and later exceptions no longer count as boot failures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BootWatchdog {
    pub healthy: bool,
}

impl BootWatchdog {
    pub fn new() -> Self {
        Self { healthy: false }
    }

    /// The `startupMilestone` IPC handler. `sender_frame_is_main` models
    /// `event.senderFrame !== null && event.senderFrame === event.sender.mainFrame`.
    pub fn on_startup_milestone(
        &mut self,
        sender_frame_is_main: bool,
        user_data_dir: &str,
        log_warning: &mut dyn FnMut(&str, &str),
    ) {
        if self.healthy || !sender_frame_is_main {
            return;
        }
        self.healthy = true;
        let current = read_persisted_pr_preview_state(user_data_dir);
        let boot_failures = current.get("bootFailures").and_then(Value::as_i64).unwrap_or(0);
        if boot_failures == 0 && current.get("lastBootError").is_none() {
            return;
        }
        let mut next = current.as_object().cloned().unwrap_or_default();
        next.insert("bootFailures".into(), json!(0));
        next.remove("lastBootError");
        if let Err(error) = write_persisted_pr_preview_state(user_data_dir, &Value::Object(next)) {
            log_warning("[pr-preview] failed to reset boot failure count", &error);
        }
    }

    /// The `uncaughtException` handler before the boot is healthy: persist the
    /// error message so the next start can report it.
    pub fn on_uncaught_exception(
        &mut self,
        message: &str,
        user_data_dir: &str,
        log_warning: &mut dyn FnMut(&str, &str),
    ) {
        if self.healthy {
            return;
        }
        let current = read_persisted_pr_preview_state(user_data_dir);
        let mut next = current.as_object().cloned().unwrap_or_default();
        next.insert("lastBootError".into(), json!(message));
        if let Err(error) = write_persisted_pr_preview_state(user_data_dir, &Value::Object(next)) {
            log_warning("[pr-preview] failed to persist uncaught boot error", &error);
        }
    }
}

/// The persisted `PrPreviewActiveInfo` as `readPersistedPrPreviewState`
/// returns it (validated, commit SHA lowercased, optional fields only when
/// defined), in the order `startPrPreview` writes it.
pub fn pr_preview_active_info_to_value(active: &PrPreviewActiveInfo) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("pr".into(), json!(active.pr));
    out.insert("commitSha".into(), json!(active.commit_sha));
    out.insert("shortSha".into(), json!(active.short_sha));
    out.insert("branch".into(), json!(active.branch));
    if let Some(title) = &active.title {
        out.insert("title".into(), json!(title));
    }
    if let Some(author) = &active.author {
        out.insert("author".into(), json!(author));
    }
    out.insert("builtAt".into(), json!(active.built_at));
    out.insert("activatedAt".into(), json!(active.activated_at));
    out.insert("nativeIncluded".into(), json!(active.native_included));
    out.insert("nativeFallback".into(), json!(active.native_fallback));
    Value::Object(out)
}

/// The rollback reason strings shared with `pr-preview.ts`.
pub fn rollback_reason_text(reason: PrPreviewRollbackReason) -> &'static str {
    match reason {
        PrPreviewRollbackReason::CrashLoop => "crash-loop",
        PrPreviewRollbackReason::BootError => "boot-error",
        PrPreviewRollbackReason::IncompatibleHost => "incompatible-host",
        PrPreviewRollbackReason::MissingBundle => "missing-bundle",
        PrPreviewRollbackReason::DisabledByFlag => "disabled-by-flag",
    }
}

/// The persisted `PrPreviewRollbackNotice` as `readPersistedPrPreviewState`
/// returns it, in `buildRollbackNotice`'s key order.
pub fn pr_preview_rollback_notice_to_value(notice: &PrPreviewRollbackNotice) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("pr".into(), json!(notice.pr));
    out.insert("commitSha".into(), json!(notice.commit_sha));
    out.insert("shortSha".into(), json!(notice.short_sha));
    out.insert("branch".into(), json!(notice.branch));
    if let Some(title) = &notice.title {
        out.insert("title".into(), json!(title));
    }
    out.insert("reason".into(), json!(rollback_reason_text(notice.reason)));
    if let Some(detail) = &notice.detail {
        out.insert("detail".into(), json!(detail));
    }
    out.insert("rolledBackAt".into(), json!(notice.rolled_back_at));
    Value::Object(out)
}

/// The persisted `PrPreviewState.lastRollback` value carried over unchanged
/// into the next persisted state.
pub fn persisted_last_rollback(persisted: &Value) -> Value {
    persisted.get("lastRollback").cloned().unwrap_or(Value::Null)
}

/// The Electron surface of the boot flow: app/process accessors and the side
/// effects. Every decision stays in `boot_active_pr_preview`.
pub trait PrPreviewBootHost {
    /// `app.getVersion()`
    fn get_version(&self) -> String;
    /// `app.isPackaged`
    fn is_packaged(&self) -> bool;
    /// `app.getPath('userData')`
    fn get_user_data_dir(&self) -> String;
    /// `process.argv`
    fn get_argv(&self) -> Vec<String>;
    /// `process.env[key]`
    fn get_env(&self, key: &str) -> Option<String>;
    /// `process.env[key] = value`, or `delete process.env[key]` for `None`.
    fn set_env(&mut self, key: &str, value: Option<&str>);
    /// `app.getAppPath()`
    fn get_app_path(&self) -> String;
    /// `process.resourcesPath`
    fn get_resources_path(&self) -> String;
    /// `__KIMI_HOST_COMPAT__`
    fn host_compat(&self) -> HostCompatFingerprint;
    /// `process.platform`
    fn platform(&self) -> String;
    /// `process.arch`
    fn arch(&self) -> String;
    /// `getPrPreviewRuntimeContext() !== null` (`is_pr_preview_active`).
    fn has_runtime_context(&self) -> bool;
    /// `setPrPreviewRuntimeContext(context)`; `None` deletes the global.
    fn set_runtime_context(&mut self, context: Option<PrPreviewRuntimeContext>);
    /// `injectHostNodeModulesPath(hostAppPath)` against the process env.
    fn inject_host_node_modules_path(&mut self, host_app_path: &str) -> Result<(), String>;
    /// `installHostEscapeMenu(userDataDir, active)`.
    fn install_host_escape_menu(&mut self, user_data_dir: &str, active: &PrPreviewActiveInfo);
    /// `installBootWatchdog(userDataDir)`.
    fn install_boot_watchdog(&mut self, user_data_dir: &str);
    /// `createRequire(entryPath)(entryPath)`; the thrown message on failure.
    fn require_bundle_main(&mut self, bundle_main_path: &str) -> Result<(), String>;
    /// `new Date().toISOString()`
    fn now_iso8601(&self) -> String;
}

pub fn prepare_native_pr_preview_boot(
    deps: &crate::release::pr_preview::PrPreviewServiceDeps,
    argv: &[String],
    disabled_by_env: bool,
    now: &str,
) -> Result<Option<PrPreviewRollbackNotice>, String> {
    let user_data_dir = deps.user_data_dir();
    let persisted = read_persisted_pr_preview_state(&user_data_dir);
    let active_value = persisted.get("active").cloned().unwrap_or(Value::Null);
    let Some(active) = as_pr_preview_active_info(&active_value) else {
        return Ok(None);
    };
    let failures = persisted.get("bootFailures").and_then(Value::as_i64).unwrap_or(0);
    let issue = deps.host_issue();
    let (reason, detail) = if disabled_by_env || argv.iter().any(|arg| arg == NO_PR_PREVIEW_FLAG) {
        ("disabled-by-flag", None)
    } else if failures >= i64::from(MAX_BOOT_FAILURES_BEFORE_ROLLBACK) {
        ("crash-loop", persisted.get("lastBootError").and_then(Value::as_str).map(str::to_string))
    } else if let Some(issue) = issue {
        ("incompatible-host", Some(issue.detail))
    } else {
        match crate::release::pr_preview_native::selected_native_bundle(&user_data_dir) {
            Ok(Some(_)) => return Ok(None),
            Ok(None) => ("incompatible-host", Some("The native preview selection is incomplete".into())),
            Err(error) => ("incompatible-host", Some(error)),
        }
    };
    let notice = build_rollback_notice(&active_value, reason, detail.as_deref(), now);
    write_persisted_pr_preview_state(&user_data_dir, &json!({
        "schemaVersion": 1,
        "active": null,
        "bootFailures": 0,
        "lastRollback": notice,
    }))?;
    let parsed = as_pr_preview_rollback_notice(&notice)
        .ok_or_else(|| format!("Invalid rollback notice for PR #{}", active.pr))?;
    *pending_rollback_log_slot().lock().unwrap_or_else(|poison| poison.into_inner()) = Some(PendingRollbackLog {
        notice: parsed.clone(),
        boot_failures: failures,
    });
    Ok(Some(parsed))
}

fn native_boot_error_slot() -> &'static std::sync::Mutex<Option<String>> {
    static SLOT: OnceLock<std::sync::Mutex<Option<String>>> = OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn native_pr_preview_boot_error() -> Option<String> {
    native_boot_error_slot().lock().unwrap_or_else(|poison| poison.into_inner()).clone()
}

pub fn initialize_native_pr_preview() -> Result<(), String> {
    let deps = crate::release::pr_preview::native_pr_preview_service_deps();
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64).unwrap_or(0);
    let result = prepare_native_pr_preview_boot(
        &deps,
        &std::env::args().collect::<Vec<_>>(),
        std::env::var(DISABLE_PR_PREVIEW_ENV).as_deref() == Ok("1"),
        &crate::packages::app_client::src::client::useSessionAdmin::iso_of_ms(now_ms),
    ).map(|_| ());
    *native_boot_error_slot().lock().unwrap_or_else(|poison| poison.into_inner()) = result.as_ref().err().cloned();
    result
}

/// `PendingRollbackLog`: recorded by `persist_rollback` for `log_pr_preview_boot_outcome`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRollbackLog {
    pub notice: PrPreviewRollbackNotice,
    pub boot_failures: i64,
}

pub trait BootOutcomeLogger {
    fn info(&mut self, message: &str);
    fn warn(&mut self, message: &str);
}

fn pending_rollback_log_slot() -> &'static std::sync::Mutex<Option<PendingRollbackLog>> {
    static SLOT: OnceLock<std::sync::Mutex<Option<PendingRollbackLog>>> = OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(None))
}

/// `logPrPreviewBootOutcome`: logs info for an active preview runtime or a
/// `disabled-by-flag` rollback, and warn for all other rollback reasons.
pub fn log_pr_preview_boot_outcome(
    runtime_context: Option<&PrPreviewRuntimeContext>,
    logger: &mut dyn BootOutcomeLogger,
) {
    if let Some(context) = runtime_context {
        logger.info(&format!(
            "[pr-preview] running PR #{} ({}) on host {}",
            context.active.pr, context.active.short_sha, context.host_version
        ));
        return;
    }
    let pending = pending_rollback_log_slot()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .take();
    let Some(pending) = pending else {
        return;
    };
    let mut parts = vec![
        format!(
            "[pr-preview] rolled back PR #{} ({}) to the host build",
            pending.notice.pr, pending.notice.short_sha
        ),
        format!("reason={}", rollback_reason_text(pending.notice.reason)),
        format!("boot_failures={}", pending.boot_failures),
    ];
    if let Some(detail) = pending.notice.detail.as_deref() {
        parts.push(format!("detail={}", serde_json::to_string(detail).unwrap_or_default()));
    }
    let message = parts.join(" ");
    if pending.notice.reason == PrPreviewRollbackReason::DisabledByFlag {
        logger.info(&message);
    } else {
        logger.warn(&message);
    }
}

/// `BootPrPreviewDeps`: overrides for the host accessors and injectable
/// `loadBundleMain` / `installHooks` / `acquireSingleInstanceLock`.
#[derive(Default)]
pub struct BootPrPreviewDeps<'a> {
    pub userDataDir: Option<String>,
    pub argv: Option<Vec<String>>,
    pub env: Option<&'a mut BTreeMap<String, String>>,
    pub hostVersion: Option<String>,
    pub isPackaged: Option<bool>,
    pub hostAppPath: Option<String>,
    pub hostResourcesPath: Option<String>,
    pub hostCompat: Option<HostCompatFingerprint>,
    pub platform: Option<String>,
    pub arch: Option<String>,
    pub loadBundleMain: Option<Box<dyn FnMut(&str) -> Result<(), String>>>,
    pub installHooks: Option<Box<dyn FnMut(&str, &PrPreviewActiveInfo)>>,
    pub acquireSingleInstanceLock: Option<Box<dyn FnMut() -> bool>>,
}

fn env_get(env: Option<&BTreeMap<String, String>>, host: &dyn PrPreviewBootHost, key: &str) -> Option<String> {
    match env {
        Some(env) => env.get(key).cloned(),
        None => host.get_env(key),
    }
}

fn env_set(env: Option<&mut BTreeMap<String, String>>, host: &mut dyn PrPreviewBootHost, key: &str, value: Option<&str>) {
    match env {
        Some(env) => match value {
            Some(value) => {
                env.insert(key.to_string(), value.to_string());
            }
            None => {
                env.remove(key);
            }
        },
        None => host.set_env(key, value),
    }
}

/// Writes `{ schemaVersion: 1, active: null, bootFailures: 0, lastRollback }`
/// and records the pending rollback log for `log_pr_preview_boot_outcome`.
fn persist_rollback(
    host: &mut dyn PrPreviewBootHost,
    user_data_dir: &str,
    active: &Value,
    reason: &str,
    detail: Option<&str>,
    boot_failures: i64,
) -> Result<(), String> {
    let notice = build_rollback_notice(active, reason, detail, &host.now_iso8601());
    write_persisted_pr_preview_state(
        user_data_dir,
        &json!({
            "schemaVersion": 1,
            "active": null,
            "bootFailures": 0,
            "lastRollback": notice,
        }),
    )?;
    if let Some(parsed) = as_pr_preview_rollback_notice(&notice) {
        *pending_rollback_log_slot()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(PendingRollbackLog {
            notice: parsed,
            boot_failures,
        });
    }
    Ok(())
}

/// `bootActivePrPreview(deps)`: installs the runtime context and loads the
/// bundle's main entry when a persisted preview is active and compatible,
/// rolling it back otherwise. `Err` is a TS throw (persisted-state writes and
/// `_initPaths` failures are not caught).
pub fn boot_active_pr_preview(deps: BootPrPreviewDeps<'_>, host: &mut dyn PrPreviewBootHost) -> Result<bool, String> {
    if host.has_runtime_context() {
        return Ok(false);
    }

    let BootPrPreviewDeps {
        userDataDir,
        argv,
        env,
        hostVersion,
        isPackaged,
        hostAppPath,
        hostResourcesPath,
        hostCompat,
        platform,
        arch,
        loadBundleMain,
        installHooks,
        acquireSingleInstanceLock,
    } = deps;
    let mut env = env;
    let mut load_bundle_main = loadBundleMain;
    let mut install_hooks = installHooks;
    let mut acquire_lock = acquireSingleInstanceLock;

    let host_version = hostVersion.unwrap_or_else(|| host.get_version());
    let is_packaged = isPackaged.unwrap_or_else(|| host.is_packaged());
    if !is_canary_channel_enabled(&host_version, is_packaged) {
        return Ok(false);
    }

    let user_data_dir = userDataDir.unwrap_or_else(|| host.get_user_data_dir());
    let argv = argv.unwrap_or_else(|| host.get_argv());
    let persisted = read_persisted_pr_preview_state(&user_data_dir);

    let persisted_active = persisted.get("active").cloned().unwrap_or(Value::Null);
    if persisted_active.is_null() {
        return Ok(false);
    }
    let Some(active) = as_pr_preview_active_info(&persisted_active) else {
        // readPersistedPrPreviewState validates `active` and yields null when malformed.
        return Ok(false);
    };
    let active_value = pr_preview_active_info_to_value(&active);
    let boot_failures = persisted.get("bootFailures").and_then(Value::as_i64).unwrap_or(0);
    let last_boot_error = persisted.get("lastBootError").and_then(Value::as_str).map(str::to_string);

    if argv.iter().any(|arg| arg.as_str() == NO_PR_PREVIEW_FLAG)
        || env_get(env.as_deref(), host, DISABLE_PR_PREVIEW_ENV).as_deref() == Some("1")
    {
        persist_rollback(host, &user_data_dir, &active_value, "disabled-by-flag", None, boot_failures)?;
        return Ok(false);
    }

    if is_packaged && !argv.iter().any(|arg| arg.as_str() == "--screenshot-diagnostics") {
        if let Some(lock_fn) = acquire_lock.as_mut() {
            if !lock_fn() {
                return Ok(false);
            }
        }
    }

    if boot_failures >= i64::from(MAX_BOOT_FAILURES_BEFORE_ROLLBACK) {
        persist_rollback(
            host,
            &user_data_dir,
            &active_value,
            "crash-loop",
            last_boot_error.as_deref(),
            boot_failures,
        )?;
        return Ok(false);
    }

    let bundle_dir_path = match pr_preview_bundle_dir(&user_data_dir, &active.commit_sha) {
        Ok(path) => path,
        Err(_) => {
            persist_rollback(host, &user_data_dir, &active_value, "missing-bundle", None, boot_failures)?;
            return Ok(false);
        }
    };

    let manifest = read_bundle_manifest_sync(&bundle_dir_path).and_then(|value| as_pr_preview_manifest(&value));
    let Some(manifest) = manifest else {
        persist_rollback(host, &user_data_dir, &active_value, "missing-bundle", None, boot_failures)?;
        return Ok(false);
    };

    let host_compat = hostCompat.unwrap_or_else(|| host.host_compat());
    let platform = platform.unwrap_or_else(|| host.platform());
    let arch = arch.unwrap_or_else(|| host.arch());
    let compatibility = check_bundle_compatibility(&bundle_dir_path, &manifest, &host_compat, &platform, &arch);
    if !compatibility.ok {
        let detail = compatibility.detail.as_deref().unwrap_or(&compatibility.message);
        persist_rollback(host, &user_data_dir, &active_value, "incompatible-host", Some(detail), boot_failures)?;
        return Ok(false);
    }
    let native_dir = compatibility.nativeDir.clone();
    let backend_executable = compatibility.backendExecutable.clone().unwrap_or_default();

    let active_info = PrPreviewActiveInfo {
        native_included: compatibility.nativeIncluded,
        native_fallback: compatibility.nativeFallback,
        ..active
    };

    let mut next_state = serde_json::Map::new();
    next_state.insert("schemaVersion".into(), json!(1));
    next_state.insert("active".into(), pr_preview_active_info_to_value(&active_info));
    next_state.insert("bootFailures".into(), json!(boot_failures + 1));
    if let Some(last_boot_error) = &last_boot_error {
        next_state.insert("lastBootError".into(), json!(last_boot_error));
    }
    next_state.insert("lastRollback".into(), persisted_last_rollback(&persisted));
    if let Some(update) = persisted.get("update").filter(|v| !v.is_null()) {
        next_state.insert("update".into(), update.clone());
    }
    write_persisted_pr_preview_state(&user_data_dir, &Value::Object(next_state))?;

    let host_app_path = hostAppPath.unwrap_or_else(|| host.get_app_path());
    let host_resources_path = hostResourcesPath.unwrap_or_else(|| host.get_resources_path());
    let runtime_context = PrPreviewRuntimeContext {
        bootstrapped: true,
        host_version,
        host_app_path: host_app_path.clone(),
        host_resources_path,
        host_compat,
        bundle_dir: bundle_dir_path.to_string_lossy().to_string(),
        native_dir,
        backend_executable,
        active: active_info.clone(),
        request_exit: None,
    };

    let previous_dev_renderer_url = env_get(env.as_deref(), host, RENDERER_DEV_URL_ENV);
    host.set_runtime_context(Some(runtime_context));
    env_set(env.as_deref_mut(), host, RENDERER_DEV_URL_ENV, None);
    env_set(env.as_deref_mut(), host, DESKTOP_RENDERER_URL_ENV, None);
    host.inject_host_node_modules_path(&host_app_path)?;

    match install_hooks.as_mut() {
        Some(install_hooks) => install_hooks(&user_data_dir, &active_info),
        None => {
            host.install_host_escape_menu(&user_data_dir, &active_info);
            host.install_boot_watchdog(&user_data_dir);
        }
    }

    let bundle_main_path = bundle_dir_path.join("out").join("main.cjs").to_string_lossy().to_string();
    let load_result = match load_bundle_main.as_mut() {
        Some(load_bundle_main) => load_bundle_main(&bundle_main_path),
        None => host.require_bundle_main(&bundle_main_path),
    };
    match load_result {
        Ok(()) => Ok(true),
        Err(detail) => {
            host.set_runtime_context(None);
            if let Some(previous_dev_renderer_url) = previous_dev_renderer_url.as_deref() {
                env_set(env.as_deref_mut(), host, RENDERER_DEV_URL_ENV, Some(previous_dev_renderer_url));
            }
            persist_rollback(
                host,
                &user_data_dir,
                &pr_preview_active_info_to_value(&active_info),
                "boot-error",
                Some(&detail),
                boot_failures + 1,
            )?;
            Ok(false)
        }
    }
}

fn roll_back_pr_preview(user_data_dir: &str, boot_failures: u32) -> (String, u32) {
    (user_data_dir.to_string(), boot_failures)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;
    use std::rc::Rc;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn active() -> PrPreviewActiveInfo {
        PrPreviewActiveInfo {
            pr: 7,
            commit_sha: SHA.to_string(),
            short_sha: "0123456".to_string(),
            branch: "feat".to_string(),
            title: Some("Title".to_string()),
            author: Some("me".to_string()),
            built_at: "2026-01-01T00:00:00.000Z".to_string(),
            activated_at: "2026-01-02T00:00:00.000Z".to_string(),
            native_included: false,
            native_fallback: false,
        }
    }

    fn compat() -> HostCompatFingerprint {
        HostCompatFingerprint {
            desktop_version: "1.0.0".to_string(),
            electron_version: "30.0.0".to_string(),
            electron_major: 30,
            node_pty_version: "1.0.0".to_string(),
            native_source_hash: "native".to_string(),
            windows_bash_lock_hash: "bash".to_string(),
            backend_source_hash: "backend".to_string(),
        }
    }

    struct NativeBootFixture(PathBuf);

    impl NativeBootFixture {
        fn new() -> Self {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp")
                .join(format!("native-preview-boot-{}", uuid_v4_string()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn deps(&self) -> crate::release::pr_preview::PrPreviewServiceDeps {
            crate::release::pr_preview::PrPreviewServiceDeps {
                userDataDir: Some(self.0.to_string_lossy().into_owned()),
                hostVersion: Some("1.0.0-canary.1".into()),
                isPackaged: Some(true),
                hostRuntime: Some(crate::release::pr_preview_runtime::PrPreviewHostRuntime::Gpui),
                runtimeContext: Some(Arc::new(|| None)),
                ..Default::default()
            }
        }
    }

    impl Drop for NativeBootFixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_boot_persists_host_incompatibility_flag_and_crash_rollbacks() {
        let _guard = crate::release::pr_preview_runtime::pr_preview_test_guard();
        crate::release::pr_preview_runtime::set_pr_preview_runtime_context(None);
        for (argv, disabled, failures, reason) in [
            (Vec::new(), false, 0, PrPreviewRollbackReason::IncompatibleHost),
            (vec![NO_PR_PREVIEW_FLAG.to_string()], false, 0, PrPreviewRollbackReason::DisabledByFlag),
            (Vec::new(), true, 5, PrPreviewRollbackReason::DisabledByFlag),
            (Vec::new(), false, i64::from(MAX_BOOT_FAILURES_BEFORE_ROLLBACK), PrPreviewRollbackReason::CrashLoop),
        ] {
            let fixture = NativeBootFixture::new();
            let user_data = fixture.0.to_string_lossy();
            write_persisted_pr_preview_state(&user_data, &json!({
                "active": pr_preview_active_info_to_value(&active()), "bootFailures": failures, "lastBootError": "fixture startup failure",
            })).unwrap();
            let notice = prepare_native_pr_preview_boot(&fixture.deps(), &argv, disabled, "now").unwrap().unwrap();
            assert_eq!(notice.reason, reason);
            assert_eq!(notice.pr, 7);
            assert_eq!(notice.rolled_back_at, "now");
            if reason == PrPreviewRollbackReason::IncompatibleHost {
                assert!(notice.detail.as_ref().unwrap().contains("native"));
            }
            let persisted = read_persisted_pr_preview_state(&user_data);
            assert!(persisted["active"].is_null());
            assert_eq!(persisted["bootFailures"], 0);
            assert_eq!(as_pr_preview_rollback_notice(&persisted["lastRollback"]), Some(notice));
            assert!(crate::release::pr_preview_runtime::get_pr_preview_runtime_context().is_none());
        }
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_boot_keeps_verified_native_selection_and_rolls_back_tampering() {
        let _guard = crate::release::pr_preview_runtime::pr_preview_test_guard();
        let fixture = NativeBootFixture::new();
        let user_data = fixture.0.to_string_lossy();
        let target = crate::release::pr_preview_native::native_target();
        let root = crate::release::pr_preview_native::native_bundle_dir(&user_data,SHA).unwrap();
        let (_,hash) = crate::release::pr_preview_native::fixtures::write_bundle(&root,&target,SHA,None);
        write_persisted_pr_preview_state(&user_data,&crate::release::pr_preview_native::fixtures::selected_state(&target,SHA,&hash)).unwrap();
        let previous = read_persisted_pr_preview_state(&user_data);
        assert_eq!(prepare_native_pr_preview_boot(&fixture.deps(),&[],false,"now").unwrap(),None);
        assert_eq!(read_persisted_pr_preview_state(&user_data),previous);
        std::fs::write(root.join("assets/index.html"),b"modified").unwrap();
        let notice = prepare_native_pr_preview_boot(&fixture.deps(),&[],false,"now").unwrap().unwrap();
        assert_eq!(notice.reason,PrPreviewRollbackReason::IncompatibleHost);
        assert_eq!(notice.pr,42);
        let state = read_persisted_pr_preview_state(&user_data);
        assert!(state["active"].is_null());
        assert!(state.get("native").is_none());
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_boot_without_a_selection_keeps_storage_empty() {
        let fixture = NativeBootFixture::new();
        assert_eq!(prepare_native_pr_preview_boot(&fixture.deps(), &[], false, "now").unwrap(), None);
        assert_eq!(std::fs::read_dir(&fixture.0).unwrap().count(), 0);
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_boot_returns_persistence_errors_without_installing_a_runtime() {
        let _guard = crate::release::pr_preview_runtime::pr_preview_test_guard();
        crate::release::pr_preview_runtime::set_pr_preview_runtime_context(None);
        let fixture = NativeBootFixture::new();
        let user_data = fixture.0.to_string_lossy();
        write_persisted_pr_preview_state(&user_data, &json!({"active": pr_preview_active_info_to_value(&active())})).unwrap();
        let state_path = pr_preview_state_path(&user_data);
        let saved_path = fixture.0.join("saved-state.json");
        let mut deps = fixture.deps();
        deps.runtimeContext = Some(Arc::new(move || {
            std::fs::rename(&state_path, &saved_path).unwrap();
            std::fs::create_dir(&state_path).unwrap();
            None
        }));
        assert!(prepare_native_pr_preview_boot(&deps, &[], false, "now").is_err());
        assert!(crate::release::pr_preview_runtime::get_pr_preview_runtime_context().is_none());
        assert_eq!(std::fs::read_dir(pr_preview_root_dir(&user_data)).unwrap().count(), 1);
    }

    fn manifest_json() -> Value {
        json!({
            "schemaVersion": 1,
            "repo": "MoonshotAI/kimi-code",
            "headRepo": "MoonshotAI/kimi-code",
            "pr": 7,
            "commitSha": SHA,
            "branch": "feat",
            "title": "Title",
            "builtAt": "2026-01-01T00:00:00.000Z",
            "desktopVersion": "1.0.0",
            "electronVersion": "30.0.0",
            "electronMajor": 30,
            "nodePtyVersion": "1.0.0",
            "nativeSourceHash": "native",
            "nativePlatforms": ["linux-x64", "win32-x64"],
            "windowsBashLockHash": "bash",
            "backendSourceHash": "backend",
            "backendPlatforms": ["linux-x64", "win32-x64"]
        })
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kimi-pr-preview-boot-{}", uuid_v4_string()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn cleanup(dir: PathBuf) {
        let _ = std::fs::remove_dir_all(dir);
    }

    fn write_state(dir: &Path, state: &Value) {
        let root = dir.join("pr-preview");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("state.json"), serde_json::to_string(state).unwrap()).unwrap();
    }

    fn write_bundle(dir: &Path, sha: &str, manifest: &Value, platform: &str, arch: &str) {
        let bundle = dir.join("pr-preview").join("bundles").join(sha);
        std::fs::create_dir_all(bundle.join("out")).unwrap();
        std::fs::create_dir_all(bundle.join("desktop-dist")).unwrap();
        std::fs::write(bundle.join("manifest.json"), serde_json::to_string(manifest).unwrap()).unwrap();
        for relative in ["out/main.cjs", "out/preload.cjs", "desktop-dist/index.html"] {
            std::fs::write(bundle.join(relative), "x").unwrap();
        }
        let backend = bundle.join("backend").join(format!("{platform}-{arch}"));
        std::fs::create_dir_all(&backend).unwrap();
        std::fs::write(backend.join(pr_preview_backend_executable_name(platform)), "x").unwrap();
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct RecordedContext {
        bootstrapped: bool,
        host_version: String,
        bundle_dir: String,
        native_dir: Option<String>,
        backend_executable: String,
        native_included: bool,
        native_fallback: bool,
    }

    struct MockHost {
        runtime_context_active: bool,
        version: String,
        packaged: bool,
        user_data_dir: String,
        argv: Vec<String>,
        env: BTreeMap<String, String>,
        app_path: String,
        resources_path: String,
        compat: HostCompatFingerprint,
        platform: String,
        arch: String,
        now: String,
        contexts: Vec<Option<RecordedContext>>,
        installed_escape_menus: Vec<PrPreviewActiveInfo>,
        installed_watchdogs: Vec<String>,
        injected_node_module_paths: Vec<String>,
        loaded_bundle_mains: Vec<String>,
        load_bundle_main_result: Result<(), String>,
    }

    impl MockHost {
        fn new() -> Self {
            Self {
                runtime_context_active: false,
                version: "1.0.0-canary.1".to_string(),
                packaged: true,
                user_data_dir: String::new(),
                argv: Vec::new(),
                env: BTreeMap::new(),
                app_path: "/app".to_string(),
                resources_path: "/app/resources".to_string(),
                compat: compat(),
                platform: "linux".to_string(),
                arch: "x64".to_string(),
                now: "2026-01-01T00:00:00.000Z".to_string(),
                contexts: Vec::new(),
                installed_escape_menus: Vec::new(),
                installed_watchdogs: Vec::new(),
                injected_node_module_paths: Vec::new(),
                loaded_bundle_mains: Vec::new(),
                load_bundle_main_result: Ok(()),
            }
        }
    }

    impl PrPreviewBootHost for MockHost {
        fn get_version(&self) -> String {
            self.version.clone()
        }
        fn is_packaged(&self) -> bool {
            self.packaged
        }
        fn get_user_data_dir(&self) -> String {
            self.user_data_dir.clone()
        }
        fn get_argv(&self) -> Vec<String> {
            self.argv.clone()
        }
        fn get_env(&self, key: &str) -> Option<String> {
            self.env.get(key).cloned()
        }
        fn set_env(&mut self, key: &str, value: Option<&str>) {
            match value {
                Some(value) => {
                    self.env.insert(key.to_string(), value.to_string());
                }
                None => {
                    self.env.remove(key);
                }
            }
        }
        fn get_app_path(&self) -> String {
            self.app_path.clone()
        }
        fn get_resources_path(&self) -> String {
            self.resources_path.clone()
        }
        fn host_compat(&self) -> HostCompatFingerprint {
            self.compat.clone()
        }
        fn platform(&self) -> String {
            self.platform.clone()
        }
        fn arch(&self) -> String {
            self.arch.clone()
        }
        fn has_runtime_context(&self) -> bool {
            self.runtime_context_active
        }
        fn set_runtime_context(&mut self, context: Option<PrPreviewRuntimeContext>) {
            self.runtime_context_active = context.is_some();
            self.contexts.push(context.map(|context| RecordedContext {
                bootstrapped: context.bootstrapped,
                host_version: context.host_version,
                bundle_dir: context.bundle_dir,
                native_dir: context.native_dir,
                backend_executable: context.backend_executable,
                native_included: context.active.native_included,
                native_fallback: context.active.native_fallback,
            }));
        }
        fn inject_host_node_modules_path(&mut self, host_app_path: &str) -> Result<(), String> {
            self.injected_node_module_paths.push(host_app_path.to_string());
            Ok(())
        }
        fn install_host_escape_menu(&mut self, _user_data_dir: &str, active: &PrPreviewActiveInfo) {
            self.installed_escape_menus.push(active.clone());
        }
        fn install_boot_watchdog(&mut self, user_data_dir: &str) {
            self.installed_watchdogs.push(user_data_dir.to_string());
        }
        fn require_bundle_main(&mut self, bundle_main_path: &str) -> Result<(), String> {
            self.loaded_bundle_mains.push(bundle_main_path.to_string());
            self.load_bundle_main_result.clone()
        }
        fn now_iso8601(&self) -> String {
            self.now.clone()
        }
    }

    #[core::prelude::v1::test]
    fn builds_the_host_node_modules_path() {
        let host_node_modules = host_node_modules_dir("/host");
        assert_eq!(host_node_modules_path("/host", None, ':'), host_node_modules);
        assert_eq!(
            host_node_modules_path("/host", Some("/old"), ':'),
            format!("{host_node_modules}:/old")
        );
        assert_eq!(path_delimiter("win32"), ';');
        assert_eq!(path_delimiter("linux"), ':');
        assert_eq!(path_delimiter("darwin"), ':');
    }

    #[core::prelude::v1::test]
    fn injects_and_restores_node_path() {
        let mut env = BTreeMap::new();
        let mut module = ModuleInternal { _initPaths: Some(Box::new(|| Ok(()))) };
        inject_host_node_modules_path("/host", &mut env, ':', &mut module).unwrap();
        assert_eq!(env.get(NODE_PATH_ENV), None);

        let mut env = BTreeMap::from([(NODE_PATH_ENV.to_string(), "/old".to_string())]);
        let mut module = ModuleInternal { _initPaths: Some(Box::new(|| Err("boom".to_string()))) };
        assert_eq!(
            inject_host_node_modules_path("/host", &mut env, ':', &mut module),
            Err("boom".to_string())
        );
        assert_eq!(env.get(NODE_PATH_ENV).map(String::as_str), Some("/old"));

        let mut env = BTreeMap::new();
        let mut module = ModuleInternal::default();
        inject_host_node_modules_path("/host", &mut env, ':', &mut module).unwrap();
        assert!(env.is_empty());
    }

    #[core::prelude::v1::test]
    fn labels_the_escape_menu_in_both_locales() {
        let active = active();
        assert_eq!(escape_menu_label(&active, "en-US"), "PR #7 (0123456) — Exit PR Preview & Restart");
        assert_eq!(escape_menu_label(&active, "zh-CN"), "PR #7 (0123456) — 退出 PR 预览并重启");
        assert_eq!(escape_menu_label(&active, "ZH"), "PR #7 (0123456) — 退出 PR 预览并重启");
    }

    #[core::prelude::v1::test]
    fn patches_the_last_application_menu_item_once() {
        let active = active();
        let mut state = HostEscapeMenuState::default();
        let mut items = vec![
            HostMenuItem::exit_pr_preview("first".to_string()),
            HostMenuItem {
                id: None,
                label: Some("help".to_string()),
                kind: HostMenuItemKind::Normal,
                submenu: Some(Vec::new()),
            },
        ];
        assert!(patch_application_menu(&mut state, 1, &mut items, true, &active, "en"));
        let submenu = items[1].submenu.as_ref().unwrap();
        assert_eq!(submenu.len(), 2);
        assert_eq!(submenu[0].kind, HostMenuItemKind::Separator);
        assert_eq!(submenu[1].id.as_deref(), Some(HOST_EXIT_PR_PREVIEW_MENU_ID));
        assert_eq!(submenu[1].label.as_deref(), Some("PR #7 (0123456) — Exit PR Preview & Restart"));

        assert!(!patch_application_menu(&mut state, 1, &mut items, true, &active, "en"));
        assert_eq!(items[1].submenu.as_ref().unwrap().len(), 2);

        let mut no_submenu = vec![HostMenuItem {
            id: None,
            label: None,
            kind: HostMenuItemKind::Normal,
            submenu: None,
        }];
        assert!(!patch_application_menu(&mut state, 2, &mut no_submenu, true, &active, "en"));
        assert!(state.is_menu_patched(2));

        let mut inactive = vec![HostMenuItem {
            id: None,
            label: None,
            kind: HostMenuItemKind::Normal,
            submenu: Some(Vec::new()),
        }];
        assert!(!patch_application_menu(&mut state, 3, &mut inactive, false, &active, "en"));
        assert!(!state.is_menu_patched(3));
    }

    #[core::prelude::v1::test]
    fn patches_the_dock_menu_with_a_conditional_separator() {
        let active = active();
        let mut state = HostEscapeMenuState::default();
        let mut empty: Vec<HostMenuItem> = Vec::new();
        assert!(patch_dock_menu(&mut state, 1, &mut empty, true, &active, "zh-CN"));
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].label.as_deref(), Some("PR #7 (0123456) — 退出 PR 预览并重启"));

        let mut items = vec![HostMenuItem::exit_pr_preview("existing".to_string())];
        assert!(patch_dock_menu(&mut state, 2, &mut items, true, &active, "en"));
        assert_eq!(items.len(), 3);
        assert_eq!(items[1].kind, HostMenuItemKind::Separator);
        assert_eq!(items[2].id.as_deref(), Some(HOST_EXIT_PR_PREVIEW_MENU_ID));

        assert!(!patch_dock_menu(&mut state, 2, &mut items, true, &active, "en"));
        assert_eq!(items.len(), 3);
    }

    #[core::prelude::v1::test]
    fn plans_the_menu_hooks() {
        let mut state = HostEscapeMenuState::default();
        let plan = plan_host_escape_menu_install(&mut state, "darwin");
        assert!(plan.install_application_menu_hook);
        assert!(plan.schedule_darwin_dock_hook);
        assert!(state.menu_hook_installed);
        let plan = plan_host_escape_menu_install(&mut state, "linux");
        assert!(!plan.install_application_menu_hook);
        assert!(!plan.schedule_darwin_dock_hook);

        assert_eq!(plan_darwin_dock_menu(&mut state, false, true), DarwinDockMenuPlan::Skip);
        assert_eq!(plan_darwin_dock_menu(&mut state, true, false), DarwinDockMenuPlan::Skip);
        assert_eq!(
            plan_darwin_dock_menu(&mut state, true, true),
            DarwinDockMenuPlan::InstallHookAndResetMenu
        );
        assert_eq!(plan_darwin_dock_menu(&mut state, true, true), DarwinDockMenuPlan::ResetMenu);
    }

    #[derive(Default)]
    struct ExitHost {
        request_exit_defined: bool,
        exit_requests: u32,
        relaunches: u32,
    }

    impl HostExitMenuActions for ExitHost {
        fn request_exit(&mut self) -> bool {
            if !self.request_exit_defined {
                return false;
            }
            self.exit_requests += 1;
            true
        }
        fn schedule_relaunch(&mut self) {
            self.relaunches += 1;
        }
    }

    #[core::prelude::v1::test]
    fn exits_through_the_runtime_or_relaunches_the_host() {
        let dir = temp_dir();
        let dir_text = dir.to_string_lossy().to_string();
        write_state(
            &dir,
            &json!({
                "schemaVersion": 1,
                "active": pr_preview_active_info_to_value(&active()),
                "bootFailures": 2,
                "lastBootError": "boom",
                "lastRollback": null
            }),
        );

        let mut host = ExitHost { request_exit_defined: true, ..Default::default() };
        exit_pr_preview_from_host_menu(&dir_text, &mut host).unwrap();
        assert_eq!(host.exit_requests, 1);
        assert_eq!(host.relaunches, 0);
        assert!(read_persisted_pr_preview_state(&dir_text).get("active").is_some_and(|value| !value.is_null()));

        let mut host = ExitHost::default();
        exit_pr_preview_from_host_menu(&dir_text, &mut host).unwrap();
        assert_eq!(host.relaunches, 1);
        let state = read_persisted_pr_preview_state(&dir_text);
        assert_eq!(state.get("active"), Some(&Value::Null));
        assert_eq!(state.get("bootFailures").and_then(Value::as_i64), Some(0));
        assert!(state.get("lastBootError").is_none());
        cleanup(dir);
    }

    #[core::prelude::v1::test]
    fn watchdog_resets_failures_only_for_the_main_frame() {
        let dir = temp_dir();
        let dir_text = dir.to_string_lossy().to_string();
        write_state(
            &dir,
            &json!({
                "schemaVersion": 1,
                "active": null,
                "bootFailures": 2,
                "lastBootError": "boom",
                "lastRollback": null
            }),
        );
        let mut watchdog = BootWatchdog::new();
        let mut warnings: Vec<String> = Vec::new();
        watchdog.on_startup_milestone(false, &dir_text, &mut |message, detail| {
            warnings.push(format!("{message}: {detail}"));
        });
        assert!(!watchdog.healthy);
        assert_eq!(
            read_persisted_pr_preview_state(&dir_text).get("bootFailures").and_then(Value::as_i64),
            Some(2)
        );

        watchdog.on_startup_milestone(true, &dir_text, &mut |message, detail| {
            warnings.push(format!("{message}: {detail}"));
        });
        assert!(watchdog.healthy);
        let state = read_persisted_pr_preview_state(&dir_text);
        assert_eq!(state.get("bootFailures").and_then(Value::as_i64), Some(0));
        assert!(state.get("lastBootError").is_none());
        assert_eq!(state.get("schemaVersion").and_then(Value::as_i64), Some(1));
        assert!(warnings.is_empty());

        watchdog.on_uncaught_exception("late", &dir_text, &mut |message, detail| {
            warnings.push(format!("{message}: {detail}"));
        });
        assert!(read_persisted_pr_preview_state(&dir_text).get("lastBootError").is_none());
        cleanup(dir);
    }

    #[core::prelude::v1::test]
    fn watchdog_persists_uncaught_boot_errors_until_healthy() {
        let dir = temp_dir();
        let dir_text = dir.to_string_lossy().to_string();
        let mut watchdog = BootWatchdog::new();
        watchdog.on_uncaught_exception("boom", &dir_text, &mut |_, _| {});
        let state = read_persisted_pr_preview_state(&dir_text);
        assert_eq!(state.get("lastBootError").and_then(Value::as_str), Some("boom"));
        assert_eq!(state.get("bootFailures").and_then(Value::as_i64), Some(0));

        watchdog.on_startup_milestone(true, &dir_text, &mut |_, _| {});
        watchdog.on_uncaught_exception("late", &dir_text, &mut |_, _| {});
        assert!(read_persisted_pr_preview_state(&dir_text).get("lastBootError").is_none());
        cleanup(dir);
    }

    #[core::prelude::v1::test]
    fn serializes_active_info_and_rollback_notices() {
        let value = pr_preview_active_info_to_value(&active());
        assert_eq!(value.get("pr").and_then(Value::as_u64), Some(7));
        assert_eq!(value.get("author").and_then(Value::as_str), Some("me"));
        let minimal = PrPreviewActiveInfo { title: None, author: None, ..active() };
        let value = pr_preview_active_info_to_value(&minimal);
        assert!(value.get("title").is_none());
        assert!(value.get("author").is_none());

        let notice = build_rollback_notice(
            &pr_preview_active_info_to_value(&active()),
            "boot-error",
            Some("boom"),
            "2026-01-03T00:00:00.000Z",
        );
        let parsed = as_pr_preview_rollback_notice(&notice).unwrap();
        assert_eq!(parsed.reason, PrPreviewRollbackReason::BootError);
        assert_eq!(rollback_reason_text(parsed.reason), "boot-error");
        let value = pr_preview_rollback_notice_to_value(&parsed);
        assert_eq!(value.get("reason").and_then(Value::as_str), Some("boot-error"));
        assert_eq!(value.get("detail").and_then(Value::as_str), Some("boom"));

        assert_eq!(
            persisted_last_rollback(&json!({ "lastRollback": null })),
            Value::Null
        );
        assert_eq!(persisted_last_rollback(&json!({})), Value::Null);
        let malformed = json!({ "lastRollback": { "reason": "nope" } });
        assert_eq!(
            persisted_last_rollback(&malformed),
            json!({ "reason": "nope" })
        );
        assert_eq!(
            persisted_last_rollback(&json!({ "lastRollback": notice })),
            notice
        );
    }

    #[core::prelude::v1::test]
    fn boot_skips_when_a_context_already_exists() {
        let mut host = MockHost::new();
        host.runtime_context_active = true;
        assert_eq!(boot_active_pr_preview(BootPrPreviewDeps::default(), &mut host), Ok(false));
        assert!(host.contexts.is_empty());
    }

    #[core::prelude::v1::test]
    fn boot_skips_off_the_canary_channel() {
        let mut host = MockHost::new();
        host.version = "1.0.0".to_string();
        host.packaged = true;
        assert_eq!(boot_active_pr_preview(BootPrPreviewDeps::default(), &mut host), Ok(false));

        let mut host = MockHost::new();
        host.version = "1.0.0".to_string();
        host.packaged = false;
        assert_eq!(boot_active_pr_preview(BootPrPreviewDeps::default(), &mut host), Ok(false));
    }

    #[core::prelude::v1::test]
    fn boot_skips_without_a_persisted_active_preview() {
        let dir = temp_dir();
        let mut host = MockHost::new();
        host.user_data_dir = dir.to_string_lossy().to_string();
        assert_eq!(boot_active_pr_preview(BootPrPreviewDeps::default(), &mut host), Ok(false));
        assert!(host.contexts.is_empty());
        cleanup(dir);
    }

    #[core::prelude::v1::test]
    fn boot_rolls_back_when_disabled_by_flag_or_env() {
        let dir = temp_dir();
        let dir_text = dir.to_string_lossy().to_string();
        write_state(
            &dir,
            &json!({
                "schemaVersion": 1,
                "active": pr_preview_active_info_to_value(&active()),
                "bootFailures": 0,
                "lastRollback": null
            }),
        );
        let mut host = MockHost::new();
        host.user_data_dir = dir_text.clone();
        host.argv = vec!["kimi-desktop".to_string(), NO_PR_PREVIEW_FLAG.to_string()];
        assert_eq!(boot_active_pr_preview(BootPrPreviewDeps::default(), &mut host), Ok(false));
        let state = read_persisted_pr_preview_state(&dir_text);
        assert_eq!(state.get("active"), Some(&Value::Null));
        assert_eq!(state.get("bootFailures").and_then(Value::as_i64), Some(0));
        let rollback = state.get("lastRollback").unwrap();
        assert_eq!(rollback.get("reason").and_then(Value::as_str), Some("disabled-by-flag"));
        assert_eq!(
            rollback.get("rolledBackAt").and_then(Value::as_str),
            Some("2026-01-01T00:00:00.000Z")
        );
        assert_eq!(rollback.get("commitSha").and_then(Value::as_str), Some(SHA));

        write_state(
            &dir,
            &json!({
                "schemaVersion": 1,
                "active": pr_preview_active_info_to_value(&active()),
                "bootFailures": 0,
                "lastRollback": null
            }),
        );
        let mut host = MockHost::new();
        host.user_data_dir = dir_text.clone();
        host.env.insert(DISABLE_PR_PREVIEW_ENV.to_string(), "1".to_string());
        assert_eq!(boot_active_pr_preview(BootPrPreviewDeps::default(), &mut host), Ok(false));
        assert_eq!(
            read_persisted_pr_preview_state(&dir_text)
                .get("lastRollback")
                .and_then(|value| value.get("reason"))
                .and_then(Value::as_str),
            Some("disabled-by-flag")
        );
        cleanup(dir);
    }

    #[core::prelude::v1::test]
    fn boot_rolls_back_after_repeated_failures() {
        let dir = temp_dir();
        let dir_text = dir.to_string_lossy().to_string();
        write_state(
            &dir,
            &json!({
                "schemaVersion": 1,
                "active": pr_preview_active_info_to_value(&active()),
                "bootFailures": MAX_BOOT_FAILURES_BEFORE_ROLLBACK,
                "lastBootError": "previous boom",
                "lastRollback": null
            }),
        );
        let mut host = MockHost::new();
        host.user_data_dir = dir_text.clone();
        assert_eq!(boot_active_pr_preview(BootPrPreviewDeps::default(), &mut host), Ok(false));
        let state = read_persisted_pr_preview_state(&dir_text);
        assert_eq!(state.get("active"), Some(&Value::Null));
        let rollback = state.get("lastRollback").unwrap();
        assert_eq!(rollback.get("reason").and_then(Value::as_str), Some("crash-loop"));
        assert_eq!(rollback.get("detail").and_then(Value::as_str), Some("previous boom"));
        cleanup(dir);
    }

    #[core::prelude::v1::test]
    fn boot_rolls_back_when_the_bundle_is_missing() {
        let dir = temp_dir();
        let dir_text = dir.to_string_lossy().to_string();
        write_state(
            &dir,
            &json!({
                "schemaVersion": 1,
                "active": pr_preview_active_info_to_value(&active()),
                "bootFailures": 0,
                "lastRollback": null
            }),
        );
        let mut host = MockHost::new();
        host.user_data_dir = dir_text.clone();
        assert_eq!(boot_active_pr_preview(BootPrPreviewDeps::default(), &mut host), Ok(false));
        let state = read_persisted_pr_preview_state(&dir_text);
        assert_eq!(state.get("active"), Some(&Value::Null));
        assert_eq!(
            state.get("lastRollback").and_then(|value| value.get("reason")).and_then(Value::as_str),
            Some("missing-bundle")
        );
        assert_eq!(host.contexts.len(), 0);
        cleanup(dir);
    }

    #[core::prelude::v1::test]
    fn boot_rolls_back_on_an_incompatible_host() {
        let dir = temp_dir();
        let dir_text = dir.to_string_lossy().to_string();
        write_state(
            &dir,
            &json!({
                "schemaVersion": 1,
                "active": pr_preview_active_info_to_value(&active()),
                "bootFailures": 0,
                "lastRollback": null
            }),
        );
        let mut manifest = manifest_json();
        manifest["electronMajor"] = json!(29);
        manifest["electronVersion"] = json!("29.0.0");
        write_bundle(&dir, SHA, &manifest, "linux", "x64");
        let mut host = MockHost::new();
        host.user_data_dir = dir_text.clone();
        let deps = BootPrPreviewDeps { platform: Some("linux".to_string()), arch: Some("x64".to_string()), ..Default::default() };
        assert_eq!(boot_active_pr_preview(deps, &mut host), Ok(false));
        let state = read_persisted_pr_preview_state(&dir_text);
        assert_eq!(state.get("active"), Some(&Value::Null));
        let rollback = state.get("lastRollback").unwrap();
        assert_eq!(rollback.get("reason").and_then(Value::as_str), Some("incompatible-host"));
        assert_eq!(
            rollback.get("detail").and_then(Value::as_str),
            Some("Canary Electron 30.0.0 vs PR Electron 29.0.0")
        );
        cleanup(dir);
    }

    #[core::prelude::v1::test]
    fn boot_installs_the_runtime_context_and_loads_the_bundle() {
        let dir = temp_dir();
        let dir_text = dir.to_string_lossy().to_string();
        write_state(
            &dir,
            &json!({
                "schemaVersion": 1,
                "active": pr_preview_active_info_to_value(&active()),
                "bootFailures": 0,
                "lastRollback": null
            }),
        );
        write_bundle(&dir, SHA, &manifest_json(), "linux", "x64");
        let mut host = MockHost::new();
        host.user_data_dir = dir_text.clone();
        let mut env = BTreeMap::from([
            (RENDERER_DEV_URL_ENV.to_string(), "http://dev".to_string()),
            (DESKTOP_RENDERER_URL_ENV.to_string(), "http://desktop".to_string()),
        ]);
        let deps = BootPrPreviewDeps {
            env: Some(&mut env),
            platform: Some("linux".to_string()),
            arch: Some("x64".to_string()),
            ..Default::default()
        };
        assert_eq!(boot_active_pr_preview(deps, &mut host), Ok(true));

        assert_eq!(host.contexts.len(), 1);
        let context = host.contexts[0].as_ref().unwrap();
        assert!(context.bootstrapped);
        assert_eq!(context.host_version, "1.0.0-canary.1");
        assert!(context.bundle_dir.ends_with(SHA));
        assert_eq!(context.native_dir, None);
        assert!(context.backend_executable.ends_with(pr_preview_backend_executable_name("linux")));
        assert!(!context.native_included);
        assert!(!context.native_fallback);
        assert_eq!(host.installed_escape_menus.len(), 1);
        assert_eq!(host.installed_watchdogs, vec![dir_text.clone()]);
        assert_eq!(host.injected_node_module_paths, vec!["/app".to_string()]);
        assert_eq!(host.loaded_bundle_mains.len(), 1);
        assert!(host.loaded_bundle_mains[0].replace('\\', "/").ends_with("out/main.cjs"));
        assert!(!env.contains_key(RENDERER_DEV_URL_ENV));
        assert!(!env.contains_key(DESKTOP_RENDERER_URL_ENV));
        let state = read_persisted_pr_preview_state(&dir_text);
        assert_eq!(state.get("bootFailures").and_then(Value::as_i64), Some(1));
        assert_eq!(
            state.get("active").and_then(|value| value.get("nativeIncluded")),
            Some(&json!(false))
        );
        cleanup(dir);
    }

    #[core::prelude::v1::test]
    fn boot_restores_the_dev_url_and_rolls_back_when_loading_fails() {
        let dir = temp_dir();
        let dir_text = dir.to_string_lossy().to_string();
        write_state(
            &dir,
            &json!({
                "schemaVersion": 1,
                "active": pr_preview_active_info_to_value(&active()),
                "bootFailures": 0,
                "lastRollback": null
            }),
        );
        write_bundle(&dir, SHA, &manifest_json(), "linux", "x64");
        let mut host = MockHost::new();
        host.user_data_dir = dir_text.clone();
        host.load_bundle_main_result = Err("bundle exploded".to_string());
        let mut env = BTreeMap::from([(RENDERER_DEV_URL_ENV.to_string(), "http://dev".to_string())]);
        let deps = BootPrPreviewDeps {
            env: Some(&mut env),
            platform: Some("linux".to_string()),
            arch: Some("x64".to_string()),
            ..Default::default()
        };
        assert_eq!(boot_active_pr_preview(deps, &mut host), Ok(false));

        assert_eq!(host.contexts.len(), 2);
        assert!(host.contexts[0].is_some());
        assert!(host.contexts[1].is_none());
        assert_eq!(env.get(RENDERER_DEV_URL_ENV).map(String::as_str), Some("http://dev"));
        let state = read_persisted_pr_preview_state(&dir_text);
        assert_eq!(state.get("active"), Some(&Value::Null));
        assert_eq!(state.get("bootFailures").and_then(Value::as_i64), Some(0));
        let rollback = state.get("lastRollback").unwrap();
        assert_eq!(rollback.get("reason").and_then(Value::as_str), Some("boot-error"));
        assert_eq!(rollback.get("detail").and_then(Value::as_str), Some("bundle exploded"));
        cleanup(dir);
    }

    #[core::prelude::v1::test]
    fn boot_prefers_the_injected_dependencies() {
        let dir = temp_dir();
        let dir_text = dir.to_string_lossy().to_string();
        write_state(
            &dir,
            &json!({
                "schemaVersion": 1,
                "active": pr_preview_active_info_to_value(&active()),
                "bootFailures": 0,
                "lastRollback": null
            }),
        );
        write_bundle(&dir, SHA, &manifest_json(), "linux", "x64");
        let mut host = MockHost::new();
        host.user_data_dir = dir_text.clone();
        let loaded: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let hooks: Rc<RefCell<Vec<u64>>> = Rc::new(RefCell::new(Vec::new()));
        let deps = BootPrPreviewDeps {
            userDataDir: Some(dir_text.clone()),
            hostVersion: Some("9.9.9-canary.1".to_string()),
            isPackaged: Some(true),
            platform: Some("linux".to_string()),
            arch: Some("x64".to_string()),
            loadBundleMain: {
                let loaded = Rc::clone(&loaded);
                Some(Box::new(move |path: &str| {
                    loaded.borrow_mut().push(path.to_string());
                    Ok(())
                }))
            },
            installHooks: {
                let hooks = Rc::clone(&hooks);
                Some(Box::new(move |_, active: &PrPreviewActiveInfo| hooks.borrow_mut().push(active.pr)))
            },
            ..Default::default()
        };
        assert_eq!(boot_active_pr_preview(deps, &mut host), Ok(true));
        let loaded = loaded.borrow();
        assert_eq!(loaded.len(), 1);
        assert!(loaded[0].replace('\\', "/").ends_with("out/main.cjs"));
        assert_eq!(*hooks.borrow(), vec![7]);
        assert!(host.installed_escape_menus.is_empty());
        assert!(host.installed_watchdogs.is_empty());
        assert!(host.loaded_bundle_mains.is_empty());
        assert_eq!(host.contexts[0].as_ref().unwrap().host_version, "9.9.9-canary.1");
        cleanup(dir);
    }

    struct RecordingLogger {
        info: Vec<String>,
        warn: Vec<String>,
    }

    impl BootOutcomeLogger for RecordingLogger {
        fn info(&mut self, message: &str) {
            self.info.push(message.to_string());
        }
        fn warn(&mut self, message: &str) {
            self.warn.push(message.to_string());
        }
    }

    #[core::prelude::v1::test]
    fn boot_preserves_update_respects_single_instance_lock_and_logs_outcome() {
        let dir = temp_dir();
        let dir_text = dir.to_string_lossy().to_string();
        let next_sha = "b".repeat(40);
        write_state(
            &dir,
            &json!({
                "schemaVersion": 1,
                "active": pr_preview_active_info_to_value(&active()),
                "bootFailures": 0,
                "lastRollback": null,
                "update": {
                    "latestCommitSha": next_sha,
                    "latestShortSha": "bbbbbbb",
                    "phase": "pending"
                }
            }),
        );
        write_bundle(&dir, SHA, &manifest_json(), "linux", "x64");
        let mut host = MockHost::new();
        host.user_data_dir = dir_text.clone();
        let deps = BootPrPreviewDeps {
            platform: Some("linux".to_string()),
            arch: Some("x64".to_string()),
            acquireSingleInstanceLock: Some(Box::new(|| false)),
            ..Default::default()
        };
        assert_eq!(boot_active_pr_preview(deps, &mut host), Ok(false));

        let mut host = MockHost::new();
        host.user_data_dir = dir_text.clone();
        let deps = BootPrPreviewDeps {
            platform: Some("linux".to_string()),
            arch: Some("x64".to_string()),
            acquireSingleInstanceLock: Some(Box::new(|| true)),
            ..Default::default()
        };
        assert_eq!(boot_active_pr_preview(deps, &mut host), Ok(true));
        let persisted = read_persisted_pr_preview_state(&dir_text);
        assert_eq!(
            persisted.get("update").and_then(|u| u.get("latestShortSha")).and_then(Value::as_str),
            Some("bbbbbbb")
        );

        let mut logger = RecordingLogger { info: Vec::new(), warn: Vec::new() };
        let ctx = PrPreviewRuntimeContext {
            bootstrapped: true,
            host_version: "1.0.0-canary.1".to_string(),
            host_app_path: "/app".to_string(),
            host_resources_path: "/res".to_string(),
            host_compat: compat(),
            bundle_dir: "/bundle".to_string(),
            native_dir: None,
            backend_executable: "/bin".to_string(),
            active: active(),
            request_exit: None,
        };
        log_pr_preview_boot_outcome(Some(&ctx), &mut logger);
        assert_eq!(logger.info.len(), 1);
        assert!(logger.info[0].contains("running PR #7"));
        cleanup(dir);
    }
}
