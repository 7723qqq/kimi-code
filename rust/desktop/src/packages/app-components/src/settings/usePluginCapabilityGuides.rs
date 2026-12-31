//! Port of `packages/app-components/src/settings/usePluginCapabilityGuides.ts` (286 lines).
//!
//! The TS composable wires Vue reactivity, window focus listeners and
//! `setInterval` timers to the plugin capability store. Rust keeps the whole
//! decision logic here: rows are plain data, browser/store/toast/telemetry
//! effects go through `PluginGuidesHost`, and interval callbacks arrive as
//! explicit tick methods (`guide_poll_tick`, `cu_poll_tick`). The three
//! `watch` sources are re-evaluated by `sync_watchers`, which replays a
//! callback only when its watched value changed, like Vue's non-immediate
//! watchers.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::usePlugins::busy_key;
use crate::packages::app_core::src::api::types::{AppCapabilityStatus, AppPluginSummary};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/usePluginCapabilityGuides.ts";
pub const TS_LINES: usize = 286;

pub const TS_FUNCTIONS: &[&str] = &["usePluginCapabilityGuides"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PluginGuideEntry", "type"),
    ("usePluginCapabilityGuides", "function"),
];

pub const GUIDE_POLL_INTERVAL_MS: u64 = 2_000;
pub const WEBBRIDGE_FOCUS_THROTTLE_MS: f64 = 3_000.0;
pub const CU_FOCUS_THROTTLE_MS: f64 = 500.0;
pub const CU_PERMISSION_TIMEOUT_MS: f64 = 240_000.0;

pub const WEBBRIDGE_PLUGIN_ID: &str = "kimi-webbridge";
pub const KIMI_CU_PLUGIN_ID: &str = "kimi-cu";
pub const KIMI_CU_WINDOWS_PLUGIN_ID: &str = "kimi-cu-win";
pub const WEBBRIDGE_EXTENSION_STEP_ID: &str = "extension";

pub const WEBBRIDGE_GUIDE_SHOW_EVENT: &str = "webbridge_guide_show";
pub const WEBBRIDGE_GUIDE_CLICK_EVENT: &str = "webbridge_guide_click";
pub const WEBBRIDGE_CONNECT_RESULT_EVENT: &str = "webbridge_connect_result";
pub const CU_PERMISSION_CLICK_EVENT: &str = "cu_permission_click";
pub const CU_PERMISSION_RESULT_EVENT: &str = "cu_permission_result";

pub const CU_PERMISSION_FAILED_TITLE_KEY: &str = "settings.plugins.cuPermissionRequestFailedTitle";
pub const CU_PERMISSION_FAILED_MESSAGE_KEY: &str = "settings.plugins.cuPermissionRequestFailedMessage";

pub type PluginGuideEntry = String;
pub const PLUGIN_GUIDE_ENTRY_VALUES: &[&str] = &["install", "detail"];

/// `KimiCuPermissionSnapshot` from `usePlugins.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KimiCuPermissionSnapshot {
    pub accessibility: bool,
    pub screenRecording: bool,
    pub granted: bool,
}

/// The subset of `PluginViewModel` this composable reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginGuideRow {
    pub id: String,
    pub installId: String,
    pub installedPlugin: Option<AppPluginSummary>,
    pub capability: Option<AppCapabilityStatus>,
}

/// `CapabilityPermissionRequestResult` from `usePlugins.ts`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapabilityPermissionRequestResult {
    pub status: Option<AppCapabilityStatus>,
    pub failed: bool,
}

/// The `ToastOptions` passed when the permission request fails.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginGuideToast {
    pub mode: Option<String>,
    pub variant: Option<String>,
    pub title: String,
    pub message: String,
    pub duration: Option<f64>,
}

/// `document.visibilityState`, including the SSR case where `document` is
/// undefined.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocumentVisibility {
    #[default]
    Visible,
    Hidden,
    Unavailable,
}

/// The two `setInterval` timers the composable owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GuideTimer {
    GuidePoll,
    CuPoll,
}

/// Host boundary: everything the composable would touch in the browser or in
/// the plugin store. Capability reads may update the rows in place, mirroring
/// `applyCapabilityStatus` in the reactive store.
pub trait PluginGuidesHost {
    fn now_ms(&self) -> f64;
    fn window_available(&self) -> bool;
    fn document_visibility(&self) -> DocumentVisibility;
    fn set_focus_listeners(&mut self, listening: bool);
    fn refresh_capability(&mut self, id: &str, rows: &mut Vec<PluginGuideRow>) -> Option<AppCapabilityStatus>;
    fn request_capability_permissions(
        &mut self,
        id: &str,
        rows: &mut Vec<PluginGuideRow>,
    ) -> CapabilityPermissionRequestResult;
    fn busy(&self, key: &str) -> bool;
    fn is_macos_desktop(&self) -> bool;
    fn set_interval(&mut self, timer: GuideTimer, interval_ms: u64);
    fn clear_interval(&mut self, timer: GuideTimer);
    fn track(&mut self, event: &str, properties: &Value);
    fn toast(&mut self, options: PluginGuideToast);
    fn translate(&self, key: &str) -> String;
    /// `window.open(url, target, features)`.
    fn open_window(&mut self, url: &str, target: &str, features: &str);
}

pub struct DesktopPluginGuidesHost<'a> {
    pub shelf: &'a mut crate::packages::app_client::src::composables::usePlugins::PluginsShelfState,
    pub visibility: DocumentVisibility,
    pub focus_listeners: &'a mut dyn FnMut(bool),
    pub interval: &'a mut dyn FnMut(GuideTimer, Option<u64>),
    pub show_toast: &'a mut dyn FnMut(PluginGuideToast),
    pub locale: crate::packages::app_i18n::src::i18n::Locale,
}

fn guide_capability(status: crate::packages::app_client::src::composables::usePlugins::CapabilityStatus) -> AppCapabilityStatus {
    use crate::packages::app_core::src::api::types::{AppCapabilityInstallProgress, AppCapabilityStep};
    AppCapabilityStatus { id: status.id, pluginId: status.pluginId.unwrap_or_default(), displayName: status.displayName,
        description: status.description, supported: status.supported, state: status.state, version: status.version.unwrap_or_default(),
        steps: status.steps.into_iter().map(|step| AppCapabilityStep { id: step.id, state: step.state, detail: step.detail.unwrap_or_default(), optional: step.optional.unwrap_or(false) }).collect(),
        install: AppCapabilityInstallProgress { running: status.install.running, step: status.install.step.unwrap_or_default(), percent: status.install.percent.unwrap_or_default(),
            error: status.install.error.unwrap_or_default(), note: status.install.note.unwrap_or_default(), confirmationRequired: json!(status.install.confirmationRequired) } }
}

fn apply_guide_capability(rows: &mut [PluginGuideRow], status: &AppCapabilityStatus) {
    for row in rows {
        if row.capability.as_ref().is_some_and(|capability| capability.id == status.id) { row.capability = Some(status.clone()); }
    }
}

impl PluginGuidesHost for DesktopPluginGuidesHost<'_> {
    fn now_ms(&self) -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_secs_f64() * 1000.).unwrap_or_default() }
    fn window_available(&self) -> bool { self.visibility != DocumentVisibility::Unavailable }
    fn document_visibility(&self) -> DocumentVisibility { self.visibility }
    fn set_focus_listeners(&mut self, listening: bool) { (self.focus_listeners)(listening); }
    fn refresh_capability(&mut self, id: &str, rows: &mut Vec<PluginGuideRow>) -> Option<AppCapabilityStatus> {
        let status = guide_capability(self.shelf.refresh_capability(&crate::packages::app_client::src::composables::usePlugins::DesktopPluginsApi, id)?);
        apply_guide_capability(rows, &status); Some(status)
    }
    fn request_capability_permissions(&mut self, id: &str, rows: &mut Vec<PluginGuideRow>) -> CapabilityPermissionRequestResult {
        let (status, failed) = self.shelf.request_capability_permissions(&crate::packages::app_client::src::composables::usePlugins::DesktopPluginsApi, id);
        let status = status.map(guide_capability); if let Some(status) = &status { apply_guide_capability(rows, status); }
        CapabilityPermissionRequestResult { status, failed }
    }
    fn busy(&self, key: &str) -> bool { self.shelf.busy.get(key) == Some(&true) }
    fn is_macos_desktop(&self) -> bool { cfg!(target_os = "macos") }
    fn set_interval(&mut self, timer: GuideTimer, interval_ms: u64) { (self.interval)(timer, Some(interval_ms)); }
    fn clear_interval(&mut self, timer: GuideTimer) { (self.interval)(timer, None); }
    fn track(&mut self, event: &str, properties: &Value) { crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, properties.clone()); }
    fn toast(&mut self, options: PluginGuideToast) { (self.show_toast)(options); }
    fn translate(&self, key: &str) -> String { crate::packages::app_i18n::src::i18n::t(self.locale, key).to_string() }
    fn open_window(&mut self, url: &str, _target: &str, _features: &str) { open_url(url); }
}

/// `capabilityStepOk`: a step with this id is present and `ok`.
pub fn capability_step_ok(row: &PluginGuideRow, step_id: &str) -> bool {
    row.capability
        .as_ref()
        .map(|capability| {
            capability
                .steps
                .iter()
                .any(|step| step.id == step_id && step.state == "ok")
        })
        .unwrap_or(false)
}

/// `rowInstallInProgress`: the install is running or its `id:install` busy
/// key is set.
pub fn row_install_in_progress(row: &PluginGuideRow, busy: &dyn Fn(&str) -> bool) -> bool {
    row.capability
        .as_ref()
        .map(|capability| capability.install.running)
        .unwrap_or(false)
        || busy(&busy_key(&row.installId, "install"))
}

/// `isWebBridgeExtensionDisconnected` from `usePlugins.ts`.
pub fn is_web_bridge_extension_disconnected(row: &PluginGuideRow, busy: &dyn Fn(&str) -> bool) -> bool {
    let Some(capability) = row.capability.as_ref() else {
        return false;
    };
    if capability.id != WEBBRIDGE_PLUGIN_ID || !capability.supported {
        return false;
    }
    if row.installedPlugin.as_ref().map(|plugin| !plugin.enabled).unwrap_or(true) {
        return false;
    }
    if row_install_in_progress(row, busy) {
        return false;
    }
    if !capability_step_ok(row, "daemon") || !capability_step_ok(row, "skill") {
        return false;
    }
    row.capability
        .as_ref()
        .and_then(|capability| capability.steps.iter().find(|step| step.id == WEBBRIDGE_EXTENSION_STEP_ID))
        .map(|step| step.state.as_str())
        != Some("ok")
}

/// `isKimiCuMacCapability` from `usePlugins.ts`.
pub fn is_kimi_cu_mac_capability(row: &PluginGuideRow, is_macos_desktop: bool) -> bool {
    let Some(capability) = row.capability.as_ref() else {
        return false;
    };
    is_macos_desktop
        && capability.id == KIMI_CU_PLUGIN_ID
        && capability.pluginId != KIMI_CU_WINDOWS_PLUGIN_ID
        && capability.supported
}

/// `readKimiCuPermissions` from `usePlugins.ts`.
pub fn read_kimi_cu_permissions(row: &PluginGuideRow) -> KimiCuPermissionSnapshot {
    let steps = row
        .capability
        .as_ref()
        .map(|capability| capability.steps.as_slice())
        .unwrap_or(&[]);
    let accessibility = steps
        .iter()
        .any(|step| step.id == "permissions.accessibility" && step.state == "ok");
    let screenRecording = steps
        .iter()
        .any(|step| step.id == "permissions.screenRecording" && step.state == "ok");
    KimiCuPermissionSnapshot {
        accessibility,
        screenRecording,
        granted: accessibility && screenRecording,
    }
}

/// `isKimiCuPermissionMissing` from `usePlugins.ts`.
pub fn is_kimi_cu_permission_missing(
    row: &PluginGuideRow,
    is_macos_desktop: bool,
    busy: &dyn Fn(&str) -> bool,
) -> bool {
    if !is_kimi_cu_mac_capability(row, is_macos_desktop) {
        return false;
    }
    if row.installedPlugin.as_ref().map(|plugin| !plugin.enabled).unwrap_or(true) {
        return false;
    }
    if row_install_in_progress(row, busy) {
        return false;
    }
    if !capability_step_ok(row, "app") || !capability_step_ok(row, "service") {
        return false;
    }
    !read_kimi_cu_permissions(row).granted
}

/// The `WebBridgeBrowser` union member as the telemetry `action` string
/// (`WEBBRIDGE_EXTENSION_LINKS` keys).
pub fn web_bridge_browser_key(browser: WebBridgeBrowser) -> &'static str {
    match browser {
        WebBridgeBrowser::Chrome => "chrome",
        WebBridgeBrowser::Edge => "edge",
    }
}

pub struct PluginCapabilityGuides<'a> {
    host: &'a mut dyn PluginGuidesHost,
    rows: Vec<PluginGuideRow>,
    web_bridge_guide_open: bool,
    web_bridge_checking: bool,
    cu_permission_waiting: bool,
    guide_first_shown_at: Option<f64>,
    guide_poll_active: bool,
    cu_poll_active: bool,
    cu_deadline_at: f64,
    cu_watch_active: bool,
    focus_listening: bool,
    last_web_bridge_focus_refresh_at: f64,
    last_cu_focus_refresh_at: f64,
    last_web_bridge_connected: Option<bool>,
    last_cu_granted: Option<bool>,
    last_web_bridge_guide_open: bool,
    last_web_bridge_disconnected: bool,
}

impl<'a> PluginCapabilityGuides<'a> {
    pub fn new(host: &'a mut dyn PluginGuidesHost, rows: Vec<PluginGuideRow>) -> Self {
        let mut guides = Self {
            host,
            rows,
            web_bridge_guide_open: false,
            web_bridge_checking: false,
            cu_permission_waiting: false,
            guide_first_shown_at: None,
            guide_poll_active: false,
            cu_poll_active: false,
            cu_deadline_at: 0.0,
            cu_watch_active: false,
            focus_listening: false,
            last_web_bridge_focus_refresh_at: 0.0,
            last_cu_focus_refresh_at: 0.0,
            last_web_bridge_connected: None,
            last_cu_granted: None,
            last_web_bridge_guide_open: false,
            last_web_bridge_disconnected: false,
        };
        let connected = guides.web_bridge_connected();
        let granted = guides.cu_granted();
        let disconnected = guides.web_bridge_disconnected();
        guides.last_web_bridge_connected = connected;
        guides.last_cu_granted = granted;
        guides.last_web_bridge_disconnected = disconnected;
        guides
    }

    pub fn rows(&self) -> &[PluginGuideRow] {
        &self.rows
    }

    pub fn web_bridge_guide_open(&self) -> bool {
        self.web_bridge_guide_open
    }

    pub fn web_bridge_checking(&self) -> bool {
        self.web_bridge_checking
    }

    pub fn cu_permission_waiting(&self) -> bool {
        self.cu_permission_waiting
    }

    pub fn set_rows(&mut self, rows: Vec<PluginGuideRow>) {
        self.rows = rows;
        self.sync_watchers();
    }

    fn web_bridge_row(&self) -> Option<PluginGuideRow> {
        self.rows
            .iter()
            .find(|row| {
                row.capability
                    .as_ref()
                    .map(|capability| capability.id == WEBBRIDGE_PLUGIN_ID)
                    .unwrap_or(false)
            })
            .cloned()
    }

    fn web_bridge_disconnected(&self) -> bool {
        match self.web_bridge_row() {
            Some(row) => is_web_bridge_extension_disconnected(&row, &|key: &str| self.host.busy(key)),
            None => false,
        }
    }

    fn web_bridge_connected(&self) -> Option<bool> {
        let row = self.web_bridge_row()?;
        if row.installedPlugin.is_none() {
            return None;
        }
        let capability = row.capability.as_ref()?;
        if !capability.supported {
            return None;
        }
        if capability.install.running {
            return None;
        }
        Some(
            capability
                .steps
                .iter()
                .find(|step| step.id == WEBBRIDGE_EXTENSION_STEP_ID)
                .map(|step| step.state == "ok")
                .unwrap_or(false),
        )
    }

    fn cu_row(&self) -> Option<PluginGuideRow> {
        let is_macos_desktop = self.host.is_macos_desktop();
        self.rows
            .iter()
            .find(|row| is_kimi_cu_mac_capability(row, is_macos_desktop))
            .cloned()
    }

    fn cu_granted(&self) -> Option<bool> {
        self.cu_row().map(|row| read_kimi_cu_permissions(&row).granted)
    }

    fn clear_guide_poll(&mut self) {
        if self.guide_poll_active {
            self.host.clear_interval(GuideTimer::GuidePoll);
            self.guide_poll_active = false;
        }
    }

    fn clear_cu_poll(&mut self) {
        if self.cu_poll_active {
            self.host.clear_interval(GuideTimer::CuPoll);
            self.cu_poll_active = false;
        }
    }

    /// `onWindowFocus`.
    pub fn on_window_focus(&mut self) {
        if self.host.document_visibility() == DocumentVisibility::Hidden {
            return;
        }
        let now = self.host.now_ms();
        if self.web_bridge_disconnected()
            && now - self.last_web_bridge_focus_refresh_at >= WEBBRIDGE_FOCUS_THROTTLE_MS
        {
            self.last_web_bridge_focus_refresh_at = now;
            self.host.refresh_capability(WEBBRIDGE_PLUGIN_ID, &mut self.rows);
            self.sync_watchers();
        }
        if self.cu_watch_active && now - self.last_cu_focus_refresh_at >= CU_FOCUS_THROTTLE_MS {
            self.last_cu_focus_refresh_at = now;
            self.poll_cu_permissions();
        }
    }

    /// `onVisibilityChange`.
    pub fn on_visibility_change(&mut self) {
        if self.host.document_visibility() == DocumentVisibility::Visible {
            self.on_window_focus();
        }
    }

    fn sync_focus_listeners(&mut self) {
        if !self.host.window_available() {
            return;
        }
        let should_listen = self.web_bridge_disconnected() || self.cu_watch_active;
        if should_listen && !self.focus_listening {
            self.host.set_focus_listeners(true);
            self.focus_listening = true;
        } else if !should_listen && self.focus_listening {
            self.host.set_focus_listeners(false);
            self.focus_listening = false;
        }
    }

    /// `finishCuPermissionWatch`.
    pub fn finish_cu_permission_watch(&mut self) {
        if !self.cu_watch_active {
            return;
        }
        self.cu_watch_active = false;
        self.clear_cu_poll();
        self.cu_permission_waiting = false;
        let snapshot = match self.cu_row() {
            Some(row) => read_kimi_cu_permissions(&row),
            None => KimiCuPermissionSnapshot::default(),
        };
        let result = if snapshot.granted {
            "granted"
        } else if snapshot.accessibility || snapshot.screenRecording {
            "partial"
        } else {
            "cancelled"
        };
        self.host.track(
            CU_PERMISSION_RESULT_EVENT,
            &json!({
                "plugin_id": KIMI_CU_PLUGIN_ID,
                "accessibility_granted": snapshot.accessibility,
                "screen_granted": snapshot.screenRecording,
                "result": result,
            }),
        );
        self.sync_focus_listeners();
    }

    /// `pollCuPermissions`.
    pub fn poll_cu_permissions(&mut self) {
        if !self.cu_watch_active {
            return;
        }
        self.host.refresh_capability(KIMI_CU_PLUGIN_ID, &mut self.rows);
        self.sync_watchers();
        if !self.cu_watch_active {
            return;
        }
        let row = self.cu_row();
        let granted = row
            .as_ref()
            .map(|row| read_kimi_cu_permissions(row).granted)
            .unwrap_or(false);
        if row.is_none() || granted || self.host.now_ms() >= self.cu_deadline_at {
            self.finish_cu_permission_watch();
        }
    }

    /// `startCuPermissionWatch`.
    pub fn start_cu_permission_watch(&mut self, entry: PluginGuideEntry) {
        let Some(row) = self.cu_row() else {
            return;
        };
        if self.cu_watch_active || !is_kimi_cu_mac_capability(&row, self.host.is_macos_desktop()) {
            return;
        }
        self.cu_watch_active = true;
        self.cu_deadline_at = self.host.now_ms() + CU_PERMISSION_TIMEOUT_MS;
        self.cu_permission_waiting = true;
        self.host.track(
            CU_PERMISSION_CLICK_EVENT,
            &json!({ "plugin_id": KIMI_CU_PLUGIN_ID, "entry": entry }),
        );
        self.clear_cu_poll();
        self.host.set_interval(GuideTimer::CuPoll, GUIDE_POLL_INTERVAL_MS);
        self.cu_poll_active = true;
        self.sync_focus_listeners();
    }

    /// `stopCuPermissionWatch`.
    pub fn stop_cu_permission_watch(&mut self) {
        if !self.cu_watch_active {
            return;
        }
        self.cu_watch_active = false;
        self.clear_cu_poll();
        self.cu_permission_waiting = false;
        self.sync_focus_listeners();
    }

    /// `requestCuPermissionsFromDetail`.
    pub fn request_cu_permissions_from_detail(&mut self) {
        let Some(row) = self.cu_row() else {
            return;
        };
        if !is_kimi_cu_mac_capability(&row, self.host.is_macos_desktop()) || self.cu_watch_active {
            return;
        }
        self.start_cu_permission_watch("detail".to_string());
        let result = self
            .host
            .request_capability_permissions(KIMI_CU_PLUGIN_ID, &mut self.rows);
        self.sync_watchers();
        if !self.cu_watch_active {
            return;
        }
        if result.failed {
            self.stop_cu_permission_watch();
            let title = self.host.translate(CU_PERMISSION_FAILED_TITLE_KEY);
            let message = self.host.translate(CU_PERMISSION_FAILED_MESSAGE_KEY);
            self.host.toast(PluginGuideToast {
                mode: Some("replace".to_string()),
                variant: Some("danger".to_string()),
                title,
                message,
                duration: Some(5_000.0),
            });
            return;
        }
        let latest = self.cu_row();
        let granted = latest
            .as_ref()
            .map(|row| read_kimi_cu_permissions(row).granted)
            .unwrap_or(false);
        if latest.is_none() || granted || self.host.now_ms() >= self.cu_deadline_at {
            self.finish_cu_permission_watch();
        }
    }

    /// `openWebBridgeGuide`.
    pub fn open_web_bridge_guide(&mut self, entry: PluginGuideEntry) {
        if !self.web_bridge_disconnected() || self.web_bridge_guide_open {
            return;
        }
        if self.guide_first_shown_at.is_none() {
            self.guide_first_shown_at = Some(self.host.now_ms());
        }
        self.web_bridge_guide_open = true;
        self.host.track(
            WEBBRIDGE_GUIDE_SHOW_EVENT,
            &json!({ "plugin_id": WEBBRIDGE_PLUGIN_ID, "entry": entry }),
        );
        self.host.refresh_capability(WEBBRIDGE_PLUGIN_ID, &mut self.rows);
        self.sync_watchers();
    }

    /// `closeWebBridgeGuideLater`.
    pub fn close_web_bridge_guide_later(&mut self) {
        if !self.web_bridge_guide_open {
            return;
        }
        let connected = self.web_bridge_connected() == Some(true);
        self.host.track(
            WEBBRIDGE_GUIDE_CLICK_EVENT,
            &json!({
                "plugin_id": WEBBRIDGE_PLUGIN_ID,
                "action": "later",
                "connected": connected,
            }),
        );
        self.web_bridge_guide_open = false;
        self.sync_watchers();
    }

    /// `confirmWebBridgeGuideDone`.
    pub fn confirm_web_bridge_guide_done(&mut self) {
        if !self.web_bridge_guide_open || self.web_bridge_checking {
            return;
        }
        self.web_bridge_checking = true;
        let status = self.host.refresh_capability(WEBBRIDGE_PLUGIN_ID, &mut self.rows);
        self.sync_watchers();
        let connected = match &status {
            Some(status) => status
                .steps
                .iter()
                .any(|step| step.id == WEBBRIDGE_EXTENSION_STEP_ID && step.state == "ok"),
            None => self.web_bridge_connected() == Some(true),
        };
        self.host.track(
            WEBBRIDGE_GUIDE_CLICK_EVENT,
            &json!({
                "plugin_id": WEBBRIDGE_PLUGIN_ID,
                "action": "done",
                "connected": connected,
            }),
        );
        self.web_bridge_guide_open = false;
        self.web_bridge_checking = false;
        self.sync_watchers();
    }

    /// `selectWebBridgeBrowser`.
    pub fn select_web_bridge_browser(&mut self, browser: WebBridgeBrowser) {
        let connected = self.web_bridge_connected() == Some(true);
        self.host.track(
            WEBBRIDGE_GUIDE_CLICK_EVENT,
            &json!({
                "plugin_id": WEBBRIDGE_PLUGIN_ID,
                "action": web_bridge_browser_key(browser),
                "connected": connected,
            }),
        );
        let link = webbridge_extension_link(browser);
        self.host.open_window(link.url, "_blank", "noopener");
    }

    /// `onPluginInstalled`.
    pub fn on_plugin_installed(&mut self, installed_row: &PluginGuideRow) {
        let installed_capability_id = installed_row
            .capability
            .as_ref()
            .map(|capability| capability.id.clone());
        let current = self
            .rows
            .iter()
            .find(|row| row.id == installed_row.id)
            .or_else(|| {
                let capability_id = installed_capability_id.as_ref()?;
                self.rows.iter().find(|row| {
                    row.capability
                        .as_ref()
                        .map(|capability| &capability.id)
                        == Some(capability_id)
                })
            })
            .cloned();
        let target = current.unwrap_or_else(|| installed_row.clone());
        let disconnected =
            is_web_bridge_extension_disconnected(&target, &|key: &str| self.host.busy(key));
        if disconnected {
            self.open_web_bridge_guide("install".to_string());
            return;
        }
        let missing = is_kimi_cu_permission_missing(
            &target,
            self.host.is_macos_desktop(),
            &|key: &str| self.host.busy(key),
        );
        if missing {
            self.start_cu_permission_watch("install".to_string());
        }
    }

    /// One `setInterval` tick of the guide poll.
    pub fn guide_poll_tick(&mut self) {
        if !self.guide_poll_active {
            return;
        }
        self.host.refresh_capability(WEBBRIDGE_PLUGIN_ID, &mut self.rows);
        self.sync_watchers();
    }

    /// One `setInterval` tick of the KimiCU permission poll.
    pub fn cu_poll_tick(&mut self) {
        if !self.cu_poll_active {
            return;
        }
        self.poll_cu_permissions();
    }

    /// `onBeforeUnmount`.
    pub fn unmount(&mut self) {
        self.clear_guide_poll();
        self.clear_cu_poll();
        self.cu_watch_active = false;
        if self.focus_listening && self.host.window_available() {
            self.host.set_focus_listeners(false);
            self.focus_listening = false;
        }
    }

    fn notify_web_bridge_connected(&mut self, next: Option<bool>, previous: Option<bool>) {
        if next.is_none() || previous.is_none() || next == previous {
            return;
        }
        if next == Some(true) {
            let duration = self
                .guide_first_shown_at
                .map(|shown_at| (self.host.now_ms() - shown_at).max(0.0));
            let mut properties = json!({ "plugin_id": WEBBRIDGE_PLUGIN_ID, "connected": true });
            if let Some(duration) = duration {
                if let Some(object) = properties.as_object_mut() {
                    object.insert("duration_ms".to_string(), json!(duration.round()));
                }
            }
            self.host.track(WEBBRIDGE_CONNECT_RESULT_EVENT, &properties);
            self.guide_first_shown_at = None;
        } else {
            self.host.track(
                WEBBRIDGE_CONNECT_RESULT_EVENT,
                &json!({ "plugin_id": WEBBRIDGE_PLUGIN_ID, "connected": false }),
            );
        }
    }

    /// Replays the three `watch` callbacks for values that changed since the
    /// previous sync.
    fn sync_watchers(&mut self) {
        for _ in 0..8 {
            let mut changed = false;

            let connected = self.web_bridge_connected();
            if connected != self.last_web_bridge_connected {
                let previous = self.last_web_bridge_connected;
                self.last_web_bridge_connected = connected;
                changed = true;
                self.notify_web_bridge_connected(connected, previous);
            }

            let granted = self.cu_granted();
            if granted != self.last_cu_granted {
                self.last_cu_granted = granted;
                changed = true;
                if self.cu_watch_active && granted == Some(true) {
                    self.finish_cu_permission_watch();
                }
            }

            let open = self.web_bridge_guide_open;
            let disconnected = self.web_bridge_disconnected();
            if open != self.last_web_bridge_guide_open
                || disconnected != self.last_web_bridge_disconnected
            {
                self.last_web_bridge_guide_open = open;
                self.last_web_bridge_disconnected = disconnected;
                changed = true;
                if open && disconnected {
                    if !self.guide_poll_active {
                        self.host.set_interval(GuideTimer::GuidePoll, GUIDE_POLL_INTERVAL_MS);
                        self.guide_poll_active = true;
                    }
                } else {
                    self.clear_guide_poll();
                }
                self.sync_focus_listeners();
            }

            if !changed {
                break;
            }
        }
    }
}

pub fn use_plugin_capability_guides<'a>(
    host: &'a mut dyn PluginGuidesHost,
    rows: Vec<PluginGuideRow>,
) -> PluginCapabilityGuides<'a> {
    PluginCapabilityGuides::new(host, rows)
}

pub fn usePluginCapabilityGuides<'a>(
    host: &'a mut dyn PluginGuidesHost,
    rows: Vec<PluginGuideRow>,
) -> PluginCapabilityGuides<'a> {
    use_plugin_capability_guides(host, rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::types::AppCapabilityStep;
    use serde_json::json;
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    use std::rc::Rc;

    #[core::prelude::v1::test]
    fn projects_capability_install_state_and_updates_only_its_row() {
        use crate::packages::app_client::src::composables::usePlugins::{CapabilityStatus, CapabilityInstall, CapabilityStep};
        let status = guide_capability(CapabilityStatus { id: KIMI_CU_PLUGIN_ID.into(), pluginId: Some(KIMI_CU_PLUGIN_ID.into()), supported: true,
            steps: vec![CapabilityStep { id: "permissions.accessibility".into(), state: "ok".into(), detail: Some("allowed".into()), optional: Some(false) }],
            install: CapabilityInstall { running: true, percent: Some(50.), confirmationRequired: Some("stop-processes".into()), ..Default::default() }, ..Default::default() });
        let mut rows = vec![PluginGuideRow { capability: Some(AppCapabilityStatus { id: KIMI_CU_PLUGIN_ID.into(), ..Default::default() }), ..Default::default() },
            PluginGuideRow { capability: Some(AppCapabilityStatus { id: WEBBRIDGE_PLUGIN_ID.into(), ..Default::default() }), ..Default::default() }];
        apply_guide_capability(&mut rows, &status);
        assert_eq!(rows[0].capability, Some(status.clone()));
        assert_eq!(rows[1].capability.as_ref().unwrap().id, WEBBRIDGE_PLUGIN_ID);
        assert_eq!(status.install.percent, 50.); assert_eq!(status.install.confirmationRequired, json!("stop-processes"));
        assert!(read_kimi_cu_permissions(&rows[0]).accessibility);
    }

    #[derive(Default)]
    struct FakeState {
        now: f64,
        macos: bool,
        window_available: bool,
        visibility: DocumentVisibility,
        busy: HashSet<String>,
        refreshed: Vec<String>,
        refresh_status: Option<AppCapabilityStatus>,
        permission_result: CapabilityPermissionRequestResult,
        events: Vec<(String, Value)>,
        toasts: Vec<PluginGuideToast>,
        translations: HashMap<String, String>,
        opened: Vec<(String, String, String)>,
        focus_listeners: bool,
        focus_listener_changes: Vec<bool>,
        timers: HashSet<GuideTimer>,
    }

    #[derive(Clone)]
    struct FakeHost {
        state: Rc<RefCell<FakeState>>,
    }

    impl FakeHost {
        fn new() -> Self {
            Self {
                state: Rc::new(RefCell::new(FakeState {
                    window_available: true,
                    ..Default::default()
                })),
            }
        }
    }

    fn apply_capability(rows: &mut [PluginGuideRow], status: &AppCapabilityStatus) {
        for row in rows.iter_mut() {
            if row
                .capability
                .as_ref()
                .map(|capability| capability.id == status.id)
                .unwrap_or(false)
            {
                row.capability = Some(status.clone());
            }
        }
    }

    impl PluginGuidesHost for FakeHost {
        fn now_ms(&self) -> f64 {
            self.state.borrow().now
        }
        fn window_available(&self) -> bool {
            self.state.borrow().window_available
        }
        fn document_visibility(&self) -> DocumentVisibility {
            self.state.borrow().visibility
        }
        fn set_focus_listeners(&mut self, listening: bool) {
            let mut state = self.state.borrow_mut();
            state.focus_listeners = listening;
            state.focus_listener_changes.push(listening);
        }
        fn refresh_capability(
            &mut self,
            id: &str,
            rows: &mut Vec<PluginGuideRow>,
        ) -> Option<AppCapabilityStatus> {
            let status = {
                let mut state = self.state.borrow_mut();
                state.refreshed.push(id.to_string());
                state.refresh_status.take()
            };
            if let Some(status) = &status {
                apply_capability(rows, status);
            }
            status
        }
        fn request_capability_permissions(
            &mut self,
            id: &str,
            rows: &mut Vec<PluginGuideRow>,
        ) -> CapabilityPermissionRequestResult {
            let result = {
                let mut state = self.state.borrow_mut();
                state.refreshed.push(format!("request:{id}"));
                state.permission_result.clone()
            };
            if let Some(status) = &result.status {
                apply_capability(rows, status);
            }
            result
        }
        fn busy(&self, key: &str) -> bool {
            self.state.borrow().busy.contains(key)
        }
        fn is_macos_desktop(&self) -> bool {
            self.state.borrow().macos
        }
        fn set_interval(&mut self, timer: GuideTimer, _interval_ms: u64) {
            self.state.borrow_mut().timers.insert(timer);
        }
        fn clear_interval(&mut self, timer: GuideTimer) {
            self.state.borrow_mut().timers.remove(&timer);
        }
        fn track(&mut self, event: &str, properties: &Value) {
            self.state
                .borrow_mut()
                .events
                .push((event.to_string(), properties.clone()));
        }
        fn toast(&mut self, options: PluginGuideToast) {
            self.state.borrow_mut().toasts.push(options);
        }
        fn translate(&self, key: &str) -> String {
            self.state
                .borrow()
                .translations
                .get(key)
                .cloned()
                .unwrap_or_else(|| key.to_string())
        }
        fn open_window(&mut self, url: &str, target: &str, features: &str) {
            self.state.borrow_mut().opened.push((
                url.to_string(),
                target.to_string(),
                features.to_string(),
            ));
        }
    }

    fn capability(id: &str, plugin_id: &str, supported: bool) -> AppCapabilityStatus {
        AppCapabilityStatus {
            id: id.into(),
            pluginId: plugin_id.into(),
            supported,
            ..Default::default()
        }
    }

    fn capability_step(id: &str, state: &str) -> AppCapabilityStep {
        AppCapabilityStep {
            id: id.into(),
            state: state.into(),
            ..Default::default()
        }
    }

    fn installed(enabled: bool) -> AppPluginSummary {
        AppPluginSummary {
            enabled,
            ..Default::default()
        }
    }

    fn plugin_row(
        id: &str,
        install_id: &str,
        installed_plugin: Option<AppPluginSummary>,
        capability: Option<AppCapabilityStatus>,
    ) -> PluginGuideRow {
        PluginGuideRow {
            id: id.into(),
            installId: install_id.into(),
            installedPlugin: installed_plugin,
            capability,
        }
    }

    fn webbridge_capability(extension_state: &str) -> AppCapabilityStatus {
        let mut capability = capability(WEBBRIDGE_PLUGIN_ID, WEBBRIDGE_PLUGIN_ID, true);
        capability.steps = vec![
            capability_step("daemon", "ok"),
            capability_step("skill", "ok"),
            capability_step(WEBBRIDGE_EXTENSION_STEP_ID, extension_state),
        ];
        capability
    }

    fn webbridge_row(extension_state: &str) -> PluginGuideRow {
        plugin_row(
            "webbridge",
            WEBBRIDGE_PLUGIN_ID,
            Some(installed(true)),
            Some(webbridge_capability(extension_state)),
        )
    }

    fn cu_capability(accessibility: &str, screen_recording: &str) -> AppCapabilityStatus {
        let mut capability = capability(KIMI_CU_PLUGIN_ID, KIMI_CU_PLUGIN_ID, true);
        capability.steps = vec![
            capability_step("app", "ok"),
            capability_step("service", "ok"),
            capability_step("permissions.accessibility", accessibility),
            capability_step("permissions.screenRecording", screen_recording),
        ];
        capability
    }

    fn cu_row(accessibility: &str, screen_recording: &str) -> PluginGuideRow {
        plugin_row(
            "cu",
            KIMI_CU_PLUGIN_ID,
            Some(installed(true)),
            Some(cu_capability(accessibility, screen_recording)),
        )
    }

    fn last_event(state: &FakeState, name: &str) -> (String, Value) {
        state
            .events
            .iter()
            .rev()
            .find(|(event, _)| event == name)
            .cloned()
            .expect("event was tracked")
    }

    #[core::prelude::v1::test]
    fn reads_kimi_cu_permission_snapshot_from_steps() {
        let row = cu_row("ok", "missing");
        let snapshot = read_kimi_cu_permissions(&row);
        assert!(snapshot.accessibility);
        assert!(!snapshot.screenRecording);
        assert!(!snapshot.granted);
        assert!(read_kimi_cu_permissions(&cu_row("ok", "ok")).granted);
        assert_eq!(
            read_kimi_cu_permissions(&plugin_row("cu", "cu", None, None)),
            KimiCuPermissionSnapshot::default()
        );
    }

    #[core::prelude::v1::test]
    fn install_in_progress_reads_running_flag_or_busy_key() {
        let mut row = plugin_row(
            "p",
            "install-1",
            None,
            Some(capability(WEBBRIDGE_PLUGIN_ID, WEBBRIDGE_PLUGIN_ID, true)),
        );
        assert!(!row_install_in_progress(&row, &|_: &str| false));
        assert!(row_install_in_progress(&row, &|key: &str| key
            == "install-1:install"));
        assert!(!row_install_in_progress(&row, &|key: &str| key == "other:install"));
        row.capability.as_mut().unwrap().install.running = true;
        assert!(row_install_in_progress(&row, &|_: &str| false));
    }

    #[core::prelude::v1::test]
    fn kimi_cu_requires_macos_supported_and_non_windows_plugin() {
        let row = plugin_row(
            "cu",
            "cu",
            None,
            Some(capability(KIMI_CU_PLUGIN_ID, KIMI_CU_PLUGIN_ID, true)),
        );
        assert!(is_kimi_cu_mac_capability(&row, true));
        assert!(!is_kimi_cu_mac_capability(&row, false));
        let windows = plugin_row(
            "cu",
            "cu",
            None,
            Some(capability(KIMI_CU_PLUGIN_ID, KIMI_CU_WINDOWS_PLUGIN_ID, true)),
        );
        assert!(!is_kimi_cu_mac_capability(&windows, true));
        let unsupported = plugin_row(
            "cu",
            "cu",
            None,
            Some(capability(KIMI_CU_PLUGIN_ID, KIMI_CU_PLUGIN_ID, false)),
        );
        assert!(!is_kimi_cu_mac_capability(&unsupported, true));
        assert!(!is_kimi_cu_mac_capability(
            &plugin_row("cu", "cu", None, None),
            true
        ));
    }

    #[core::prelude::v1::test]
    fn classifies_web_bridge_disconnection_guards() {
        let busy = |_: &str| false;
        assert!(!is_web_bridge_extension_disconnected(
            &plugin_row("p", "p", None, None),
            &busy
        ));
        let unsupported = plugin_row(
            "p",
            "p",
            Some(installed(true)),
            Some(capability(WEBBRIDGE_PLUGIN_ID, WEBBRIDGE_PLUGIN_ID, false)),
        );
        assert!(!is_web_bridge_extension_disconnected(&unsupported, &busy));
        let not_installed = plugin_row(
            "p",
            "p",
            None,
            Some(webbridge_capability("missing")),
        );
        assert!(!is_web_bridge_extension_disconnected(&not_installed, &busy));
        let disabled = plugin_row(
            "p",
            "p",
            Some(installed(false)),
            Some(webbridge_capability("missing")),
        );
        assert!(!is_web_bridge_extension_disconnected(&disabled, &busy));

        let mut row = webbridge_row("missing");
        assert!(is_web_bridge_extension_disconnected(&row, &busy));
        row.capability.as_mut().unwrap().install.running = true;
        assert!(!is_web_bridge_extension_disconnected(&row, &busy));
        row.capability.as_mut().unwrap().install.running = false;
        assert!(!is_web_bridge_extension_disconnected(
            &row,
            &|key: &str| key == "kimi-webbridge:install"
        ));
        row.capability.as_mut().unwrap().steps[0].state = "missing".into();
        assert!(!is_web_bridge_extension_disconnected(&row, &busy));
        row.capability.as_mut().unwrap().steps[0].state = "ok".into();
        row.capability.as_mut().unwrap().steps[1].state = "missing".into();
        assert!(!is_web_bridge_extension_disconnected(&row, &busy));
        row.capability.as_mut().unwrap().steps[1].state = "ok".into();
        row.capability.as_mut().unwrap().steps[2].state = "ok".into();
        assert!(!is_web_bridge_extension_disconnected(&row, &busy));
    }

    #[core::prelude::v1::test]
    fn connected_is_unknown_until_installed_supported_and_idle() {
        let host = FakeHost::new();
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![]);
        assert_eq!(guides.web_bridge_connected(), None);
        guides.set_rows(vec![plugin_row(
            "p",
            "p",
            None,
            Some(webbridge_capability("ok")),
        )]);
        assert_eq!(guides.web_bridge_connected(), None);
        guides.set_rows(vec![plugin_row(
            "p",
            "p",
            Some(installed(true)),
            Some(capability(WEBBRIDGE_PLUGIN_ID, WEBBRIDGE_PLUGIN_ID, false)),
        )]);
        assert_eq!(guides.web_bridge_connected(), None);
        let mut running = webbridge_row("ok");
        running.capability.as_mut().unwrap().install.running = true;
        guides.set_rows(vec![running]);
        assert_eq!(guides.web_bridge_connected(), None);
        guides.set_rows(vec![webbridge_row("ok")]);
        assert_eq!(guides.web_bridge_connected(), Some(true));
        guides.set_rows(vec![webbridge_row("missing")]);
        assert_eq!(guides.web_bridge_connected(), Some(false));
    }

    #[core::prelude::v1::test]
    fn opening_the_guide_tracks_once_and_drives_the_poll_timer() {
        let host = FakeHost::new();
        let state = host.state.clone();
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![webbridge_row("missing")]);
        guides.open_web_bridge_guide("install".into());
        assert!(guides.web_bridge_guide_open());
        assert_eq!(guides.guide_first_shown_at, Some(0.0));
        assert!(state.borrow().timers.contains(&GuideTimer::GuidePoll));
        let show = last_event(&state.borrow(), WEBBRIDGE_GUIDE_SHOW_EVENT);
        assert_eq!(show.1["entry"], "install");
        guides.open_web_bridge_guide("detail".into());
        assert_eq!(
            state
                .borrow()
                .events
                .iter()
                .filter(|(event, _)| event == WEBBRIDGE_GUIDE_SHOW_EVENT)
                .count(),
            1
        );
        guides.close_web_bridge_guide_later();
        assert!(!guides.web_bridge_guide_open());
        assert!(!state.borrow().timers.contains(&GuideTimer::GuidePoll));
        let click = last_event(&state.borrow(), WEBBRIDGE_GUIDE_CLICK_EVENT);
        assert_eq!(click.1["action"], "later");
        assert_eq!(click.1["connected"], false);
        guides.close_web_bridge_guide_later();
        assert_eq!(
            state
                .borrow()
                .events
                .iter()
                .filter(|(event, _)| event == WEBBRIDGE_GUIDE_CLICK_EVENT)
                .count(),
            1
        );
    }

    #[core::prelude::v1::test]
    fn guide_poll_ticks_refresh_only_while_the_timer_is_active() {
        let host = FakeHost::new();
        let state = host.state.clone();
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![webbridge_row("missing")]);
        guides.guide_poll_tick();
        assert!(state.borrow().refreshed.is_empty());
        guides.open_web_bridge_guide("install".into());
        state.borrow_mut().refreshed.clear();
        guides.guide_poll_tick();
        assert_eq!(state.borrow().refreshed, vec![WEBBRIDGE_PLUGIN_ID.to_string()]);
        guides.close_web_bridge_guide_later();
        guides.guide_poll_tick();
        assert_eq!(state.borrow().refreshed.len(), 1);
    }

    #[core::prelude::v1::test]
    fn connect_result_tracks_duration_only_after_the_guide_was_shown() {
        let host = FakeHost::new();
        let state = host.state.clone();
        state.borrow_mut().now = 1_000.0;
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(
            &mut host,
            vec![plugin_row(
                "webbridge",
                WEBBRIDGE_PLUGIN_ID,
                None,
                Some(webbridge_capability("ok")),
            )],
        );
        // undefined -> true: the previous value is undefined, so nothing is tracked.
        guides.set_rows(vec![webbridge_row("ok")]);
        assert!(state.borrow().events.is_empty());
        // true -> false is tracked without a duration.
        guides.set_rows(vec![webbridge_row("missing")]);
        let disconnected = last_event(&state.borrow(), WEBBRIDGE_CONNECT_RESULT_EVENT);
        assert_eq!(disconnected.1["connected"], false);
        assert!(disconnected.1.get("duration_ms").is_none());
        // false -> true after the guide opened carries the rounded duration.
        state.borrow_mut().now = 5_000.0;
        guides.open_web_bridge_guide("install".into());
        state.borrow_mut().now = 5_200.4;
        guides.set_rows(vec![webbridge_row("ok")]);
        let connected = last_event(&state.borrow(), WEBBRIDGE_CONNECT_RESULT_EVENT);
        assert_eq!(connected.1["connected"], true);
        assert_eq!(connected.1["duration_ms"].as_f64(), Some(200.0));
        assert_eq!(guides.guide_first_shown_at, None);
    }

    #[core::prelude::v1::test]
    fn selecting_a_browser_tracks_the_key_and_opens_the_store_link() {
        let host = FakeHost::new();
        let state = host.state.clone();
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![webbridge_row("missing")]);
        guides.select_web_bridge_browser(WebBridgeBrowser::Edge);
        let click = last_event(&state.borrow(), WEBBRIDGE_GUIDE_CLICK_EVENT);
        assert_eq!(click.1["action"], "edge");
        assert_eq!(click.1["connected"], false);
        let opened = state.borrow().opened.clone();
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0].0, webbridge_extension_link(WebBridgeBrowser::Edge).url);
        assert_eq!(opened[0].1, "_blank");
        assert_eq!(opened[0].2, "noopener");
    }

    #[core::prelude::v1::test]
    fn confirming_done_uses_the_refreshed_status_then_falls_back_to_current_state() {
        let host = FakeHost::new();
        let state = host.state.clone();
        state.borrow_mut().now = 1_000.0;
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![webbridge_row("missing")]);
        guides.open_web_bridge_guide("install".into());
        state.borrow_mut().refresh_status = Some(webbridge_capability("ok"));
        guides.confirm_web_bridge_guide_done();
        assert!(!guides.web_bridge_guide_open());
        assert!(!guides.web_bridge_checking());
        let click = last_event(&state.borrow(), WEBBRIDGE_GUIDE_CLICK_EVENT);
        assert_eq!(click.1["action"], "done");
        assert_eq!(click.1["connected"], true);
    }

    #[core::prelude::v1::test]
    fn confirming_done_without_a_status_reports_the_computed_connection() {
        let host = FakeHost::new();
        let state = host.state.clone();
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![webbridge_row("missing")]);
        guides.open_web_bridge_guide("detail".into());
        guides.confirm_web_bridge_guide_done();
        let click = last_event(&state.borrow(), WEBBRIDGE_GUIDE_CLICK_EVENT);
        assert_eq!(click.1["action"], "done");
        assert_eq!(click.1["connected"], false);
    }

    #[core::prelude::v1::test]
    fn cu_watch_finishes_when_both_permissions_granted() {
        let host = FakeHost::new();
        let state = host.state.clone();
        state.borrow_mut().macos = true;
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![cu_row("missing", "missing")]);
        guides.start_cu_permission_watch("install".into());
        assert!(guides.cu_permission_waiting());
        assert!(state.borrow().timers.contains(&GuideTimer::CuPoll));
        let click = last_event(&state.borrow(), CU_PERMISSION_CLICK_EVENT);
        assert_eq!(click.1["plugin_id"], KIMI_CU_PLUGIN_ID);
        assert_eq!(click.1["entry"], "install");
        // Partial grant keeps waiting.
        guides.set_rows(vec![cu_row("ok", "missing")]);
        assert!(guides.cu_permission_waiting());
        // The cuGranted watcher finishes the watch on the full grant.
        guides.set_rows(vec![cu_row("ok", "ok")]);
        assert!(!guides.cu_permission_waiting());
        assert!(!state.borrow().timers.contains(&GuideTimer::CuPoll));
        let result = last_event(&state.borrow(), CU_PERMISSION_RESULT_EVENT);
        assert_eq!(result.1["result"], "granted");
        assert_eq!(result.1["accessibility_granted"], true);
        assert_eq!(result.1["screen_granted"], true);
    }

    #[core::prelude::v1::test]
    fn cu_watch_times_out_at_the_deadline_with_partial_or_cancelled_results() {
        let host = FakeHost::new();
        let state = host.state.clone();
        state.borrow_mut().macos = true;
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![cu_row("ok", "missing")]);
        guides.start_cu_permission_watch("detail".into());
        state.borrow_mut().now = CU_PERMISSION_TIMEOUT_MS - 1.0;
        guides.cu_poll_tick();
        assert!(guides.cu_permission_waiting());
        state.borrow_mut().now = CU_PERMISSION_TIMEOUT_MS;
        guides.cu_poll_tick();
        assert!(!guides.cu_permission_waiting());
        assert_eq!(
            last_event(&state.borrow(), CU_PERMISSION_RESULT_EVENT).1["result"],
            "partial"
        );

        let host = FakeHost::new();
        let state = host.state.clone();
        state.borrow_mut().macos = true;
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![cu_row("missing", "missing")]);
        guides.start_cu_permission_watch("install".into());
        state.borrow_mut().now = CU_PERMISSION_TIMEOUT_MS;
        guides.cu_poll_tick();
        assert_eq!(
            last_event(&state.borrow(), CU_PERMISSION_RESULT_EVENT).1["result"],
            "cancelled"
        );
    }

    #[core::prelude::v1::test]
    fn detail_permission_failure_stops_the_watch_and_shows_a_danger_toast() {
        let host = FakeHost::new();
        let state = host.state.clone();
        {
            let mut fake = state.borrow_mut();
            fake.macos = true;
            fake.permission_result = CapabilityPermissionRequestResult {
                status: None,
                failed: true,
            };
            fake.translations.insert(
                CU_PERMISSION_FAILED_TITLE_KEY.to_string(),
                "Couldn't open permission settings".to_string(),
            );
            fake.translations.insert(
                CU_PERMISSION_FAILED_MESSAGE_KEY.to_string(),
                "Make sure KimiCU is installed, then try again".to_string(),
            );
        }
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![cu_row("missing", "missing")]);
        guides.request_cu_permissions_from_detail();
        assert!(!guides.cu_permission_waiting());
        assert!(!state.borrow().timers.contains(&GuideTimer::CuPoll));
        let toasts = state.borrow().toasts.clone();
        assert_eq!(toasts.len(), 1);
        assert_eq!(toasts[0].mode.as_deref(), Some("replace"));
        assert_eq!(toasts[0].variant.as_deref(), Some("danger"));
        assert_eq!(toasts[0].title, "Couldn't open permission settings");
        assert_eq!(toasts[0].message, "Make sure KimiCU is installed, then try again");
        assert_eq!(toasts[0].duration, Some(5_000.0));
    }

    #[core::prelude::v1::test]
    fn detail_permission_success_finishes_when_permissions_are_granted() {
        let host = FakeHost::new();
        let state = host.state.clone();
        {
            let mut fake = state.borrow_mut();
            fake.macos = true;
            fake.permission_result = CapabilityPermissionRequestResult {
                status: Some(cu_capability("ok", "ok")),
                failed: false,
            };
        }
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![cu_row("missing", "missing")]);
        guides.request_cu_permissions_from_detail();
        assert!(!guides.cu_permission_waiting());
        assert_eq!(
            last_event(&state.borrow(), CU_PERMISSION_RESULT_EVENT).1["result"],
            "granted"
        );
        assert_eq!(
            state
                .borrow()
                .refreshed
                .iter()
                .filter(|id| id.as_str() == KIMI_CU_PLUGIN_ID)
                .count(),
            0,
            "the grant is observed through the watcher, without an extra poll"
        );
        assert!(state
            .borrow()
            .refreshed
            .contains(&format!("request:{KIMI_CU_PLUGIN_ID}")));
    }

    #[core::prelude::v1::test]
    fn focus_refresh_is_throttled_and_skipped_while_the_document_is_hidden() {
        let host = FakeHost::new();
        let state = host.state.clone();
        state.borrow_mut().now = 2_999.0;
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![webbridge_row("missing")]);
        guides.on_window_focus();
        assert!(state.borrow().refreshed.is_empty());
        state.borrow_mut().now = 3_000.0;
        guides.on_window_focus();
        assert_eq!(state.borrow().refreshed, vec![WEBBRIDGE_PLUGIN_ID.to_string()]);
        state.borrow_mut().now = 5_999.0;
        guides.on_window_focus();
        assert_eq!(state.borrow().refreshed.len(), 1);
        state.borrow_mut().now = 6_000.0;
        guides.on_window_focus();
        assert_eq!(state.borrow().refreshed.len(), 2);
        state.borrow_mut().visibility = DocumentVisibility::Hidden;
        state.borrow_mut().now = 100_000.0;
        guides.on_window_focus();
        assert_eq!(state.borrow().refreshed.len(), 2);
        guides.on_visibility_change();
        assert_eq!(state.borrow().refreshed.len(), 2);
        state.borrow_mut().visibility = DocumentVisibility::Visible;
        guides.on_visibility_change();
        assert_eq!(state.borrow().refreshed.len(), 3);
    }

    #[core::prelude::v1::test]
    fn cu_focus_refresh_uses_the_shorter_throttle() {
        let host = FakeHost::new();
        let state = host.state.clone();
        state.borrow_mut().macos = true;
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![cu_row("missing", "missing")]);
        guides.start_cu_permission_watch("detail".into());
        state.borrow_mut().refreshed.clear();
        state.borrow_mut().now = 499.0;
        guides.on_window_focus();
        assert!(state.borrow().refreshed.is_empty());
        state.borrow_mut().now = 500.0;
        guides.on_window_focus();
        assert_eq!(state.borrow().refreshed, vec![KIMI_CU_PLUGIN_ID.to_string()]);
        state.borrow_mut().now = 999.0;
        guides.on_window_focus();
        assert_eq!(state.borrow().refreshed.len(), 1);
    }

    #[core::prelude::v1::test]
    fn focus_listeners_follow_the_watched_state_and_unmount() {
        let host = FakeHost::new();
        let state = host.state.clone();
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![webbridge_row("missing")]);
        assert!(state.borrow().focus_listener_changes.is_empty());
        guides.open_web_bridge_guide("install".into());
        assert_eq!(state.borrow().focus_listener_changes, vec![true]);
        guides.set_rows(vec![webbridge_row("ok")]);
        assert_eq!(state.borrow().focus_listener_changes, vec![true, false]);
        guides.unmount();
        assert_eq!(state.borrow().focus_listener_changes, vec![true, false]);
    }

    #[core::prelude::v1::test]
    fn installed_webbridge_row_opens_the_guide_by_capability_match() {
        let host = FakeHost::new();
        let state = host.state.clone();
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(
            &mut host,
            vec![plugin_row(
                "catalog-row",
                WEBBRIDGE_PLUGIN_ID,
                Some(installed(true)),
                Some(webbridge_capability("missing")),
            )],
        );
        let installed_row = plugin_row(
            "installed-row",
            WEBBRIDGE_PLUGIN_ID,
            Some(installed(true)),
            Some(webbridge_capability("missing")),
        );
        guides.on_plugin_installed(&installed_row);
        assert!(guides.web_bridge_guide_open());
        assert_eq!(
            last_event(&state.borrow(), WEBBRIDGE_GUIDE_SHOW_EVENT).1["entry"],
            "install"
        );
    }

    #[core::prelude::v1::test]
    fn installed_cu_row_starts_the_permission_watch() {
        let host = FakeHost::new();
        let state = host.state.clone();
        state.borrow_mut().macos = true;
        let mut host = host;
        let mut guides = PluginCapabilityGuides::new(&mut host, vec![cu_row("missing", "missing")]);
        let installed_row = cu_row("missing", "missing");
        guides.on_plugin_installed(&installed_row);
        assert!(guides.cu_permission_waiting());
        assert_eq!(
            last_event(&state.borrow(), CU_PERMISSION_CLICK_EVENT).1["entry"],
            "install"
        );
    }
}
