//! Port of `apps/desktop/src/main/ipc/handlers/browserIpc.ts` (613 lines).
//!
//! `registerBrowserIpc` wires every browser `ipcMain.handle` / `ipcMain.on`
//! channel to the browser view, overlay, sites, dialogs, data, annotation and
//! receipt services. Rust keeps the logic each listener applies before it
//! calls a service: the sender gates, payload validators, exact error
//! messages, the local-pages policy, the preference fan-out and the download
//! watch state machine. Electron's `ipcMain`, `app`, `dialog`, `shell` and
//! `WebContents` surfaces become [`BrowserIpcRegistry`] and
//! [`BrowserIpcHost`], and [`register_browser_ipc`] reproduces every
//! registration in source order.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::rc::Rc;

use crate::prelude::*;

use crate::apps::desktop::src::main::browser::browser_local_file::resolve_local_html_file_url;
use crate::apps::desktop::src::main::browser::browser_overlay_preload::as_model_select_menu_payload;
use crate::apps::desktop::src::main::browser::browser_session_store::{sessions_to_value, BrowserSessionStore};
use crate::apps::desktop::src::shared::browser::{as_browser_favicon, BROWSER_STATE_URL_MAX};
use crate::apps::desktop::src::shared::browser_annotation::browser_validators as annotation_validators;
use crate::apps::desktop::src::shared::browser_control::is_browser_control_config;
use crate::apps::desktop::src::shared::browser_overlay::is_browser_request_id;
use crate::apps::desktop::src::shared::browser_receipt::is_receipt_session_id_text;
use crate::apps::desktop::src::shared::browser_schema::is_browser_schema_id;
use crate::packages::app_i18n::src::browser::{browserEn, browserZh};

pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/handlers/browserIpc.ts";
pub const TS_LINES: usize = 613;

pub const TS_FUNCTIONS: &[&str] = &["registerBrowserIpc"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("registerBrowserIpc", "function"),
];

// ---------------------------------------------------------------------------
// Constants mirrored from the TS modules this file drives.
// ---------------------------------------------------------------------------

/// `BROWSER_TAB_ACTIONS` (renderer/lib/browserTabMenu.ts) for the command enum.
pub const BROWSER_TAB_COMMAND_ACTIONS: &[&str] = &["copy-url", "open-external", "mute", "unmute"];
pub const BROWSER_ZOOM_ACTIONS: &[&str] = &["in", "out", "reset"];
pub const BROWSER_DOWNLOAD_ACTIONS: &[&str] = &["open", "show", "pause", "resume", "cancel", "retry"];
pub const BROWSER_OVERLAY_CLOSE_REASONS: &[&str] = &[
    "action", "dismiss", "escape", "replaced", "window-blur", "window-move", "window-resize",
    "host-closed", "programmatic",
];
pub const BROWSER_DOWNLOAD_ID_MAX: usize = 128;
pub const BROWSER_PREFERENCE_PATCH_KEYS: &[&str] = &[
    "agentControl", "subagentControl", "agentLocalFiles", "searchEngine", "autoplay", "sound",
    "askWhereToSave", "defaultZoomFactor", "customUserAgent", "userAgentPresets",
    "agentDownloadDirectory", "agentDownloadLimitBytes",
];
pub const BROWSER_DEFAULT_ZOOM_MIN: f64 = 0.5;
pub const BROWSER_DEFAULT_ZOOM_MAX: f64 = 2.0;
pub const BROWSER_AGENT_DOWNLOAD_DIRECTORY_MAX: usize = 4096;
pub const BROWSER_CHOOSE_DIRECTORY_PATH_MAX: usize = 4096;
pub const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// `Id` in shared/browser-overlay.ts: 1..=128 of `[A-Za-z0-9:_.-]`.
pub const BROWSER_OVERLAY_ID_MAX: usize = 128;
/// `items` in the menu request schema.
pub const BROWSER_OVERLAY_ITEMS_MAX: usize = 2048;
/// `FormAction.value` / dialog input value.
pub const BROWSER_OVERLAY_TEXT_MAX: usize = 10_000;

/// Channels this handler registers that `main/ipc/ipc-channels.rs` has not
/// ported yet; each value is the exact TS string.
pub const BROWSEROVERLAYDIALOGDISMISS: &str = "kimi:browser-overlay-dialog-dismiss";
pub const BROWSEROVERLAYFOCUS: &str = "kimi:browser-overlay-focus";
pub const BROWSEROVERLAYHOSTCONFIRMREQUEST: &str = "kimi:browser-overlay-host-confirm-request";
pub const BROWSEROVERLAYHOSTCONFIRMRESULT: &str = "kimi:browser-overlay-host-confirm-result";

// ---------------------------------------------------------------------------
// Electron surface traits.
// ---------------------------------------------------------------------------

/// One `ipcMain` listener argument list: `event` first, then the payload.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserIpcEvent {
    pub sender_id: String,
    pub args: Vec<Value>,
}

impl BrowserIpcEvent {
    pub fn new(sender_id: &str, args: Vec<Value>) -> Self {
        Self { sender_id: sender_id.to_string(), args }
    }

    pub fn payload(&self) -> &Value {
        self.args.first().unwrap_or(&Value::Null)
    }
}

/// The `ipcMain` surface: `handle` receivers may answer or throw, `on`
/// receivers only run.
pub trait BrowserIpcRegistry {
    fn handle(&mut self, channel: &str, handler: Box<dyn Fn(&BrowserIpcEvent) -> Result<Value, String>>);
    fn on(&mut self, channel: &str, handler: Box<dyn Fn(&BrowserIpcEvent)>);
}

/// A `WebContents` as far as the download watcher touches it.
pub trait BrowserContents {
    fn contents_id(&self) -> &str;
    fn on_did_start_loading(&mut self, listener: Box<dyn Fn()>);
    fn on_destroyed(&mut self, listener: Box<dyn Fn()>);
    fn remove_listener(&mut self, event: &str, listener: &dyn Fn());
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserWindowInfo {
    pub focused: bool,
    pub destroyed: bool,
}

/// The Electron `app` / `dialog` / `shell` / `WebContents` / window surface.
pub trait BrowserIpcHost {
    /// `isMainRendererSender(sender)`.
    fn is_main_renderer_sender(&self, sender_id: &str) -> bool;
    /// `app.isPackaged`, `process.env`, `process.execPath`, `process.platform`.
    fn is_packaged(&self) -> bool;
    fn env(&self, key: &str) -> Option<String>;
    fn exec_path(&self) -> String;
    fn platform(&self) -> String;
    /// `app.getPath('userData')`.
    fn user_data_path(&self) -> String;
    /// `getTerminalManager().generation()`.
    fn terminal_generation(&self) -> u64;
    /// `getBrowserGeneration(browserId)`.
    fn browser_generation(&self, browser_id: &str) -> Option<u64>;
    /// `getMainWindow()`.
    fn main_window(&self) -> Option<BrowserWindowInfo>;
    /// `host.webContents.focus()`.
    fn focus_main_window_contents(&mut self);
    /// `effectiveContextMenuLocale() === 'zh'`.
    fn is_zh_locale(&self) -> bool;
    /// `dialog.showOpenDialog(...)`; `parent` selects the windowed overload.
    fn show_open_dialog(&mut self, options: &Value, parent: bool) -> BrowserOpenDialogResult;
    /// `dialog.showMessageBox(host, options)`.
    fn show_message_box(&mut self, options: &Value) -> i64;
    /// `shell.openExternal` / `shell.openPath` / `shell.showItemInFolder`.
    fn shell(&mut self, request: &ShellRequest);

    /// `setLocalPagesExtraPrivileges(read)`: the host keeps the getter.
    fn set_local_pages_extra_privileges(&mut self, read: Rc<RefCell<LocalPagesPolicy>>);
    /// `setLocalPagesPolicy(policy)`.
    fn set_local_pages_policy(&mut self, policy: Rc<RefCell<LocalPagesPolicy>>);
    /// `setBrowserPagePersistence(browserSessions)`.
    fn set_browser_page_persistence(&mut self, store: Rc<RefCell<BrowserSessionStore>>);

    fn suspend_browser(&mut self, browser_id: &str);
    fn restore_browser(&mut self, browser_id: &str) -> Result<Value, String>;
    fn browser_tab_command(&mut self, request: &BrowserTabCommand) -> Result<Value, String>;
    fn clone_browser(&mut self, source_id: &str, target_id: &str) -> Result<Value, String>;
    fn take_local_link_grant(&mut self, address: &str) -> bool;
    fn open_browser_local_file(&mut self, browser_id: &str, url: &str) -> Result<Value, String>;
    fn get_browser_state(&mut self, browser_id: &str) -> Result<Value, String>;
    fn navigate_browser(&mut self, browser_id: &str, address: &str, local_file: bool) -> Result<Value, String>;
    fn browser_go_back(&mut self, browser_id: &str) -> Result<Value, String>;
    fn browser_go_forward(&mut self, browser_id: &str) -> Result<Value, String>;
    fn browser_reload(&mut self, browser_id: &str) -> Result<Value, String>;
    fn browser_find(&mut self, browser_id: &str, text: &str, forward: bool, find_next: bool);
    fn browser_stop_find(&mut self, browser_id: &str);
    fn browser_print(&mut self, browser_id: &str) -> Result<Value, String>;
    fn update_browser_focus_emulation(&mut self, browser_id: &str, enabled: bool) -> Result<Value, String>;
    fn browser_zoom(&mut self, browser_id: &str, action: &str) -> Result<Value, String>;
    fn toggle_browser_device_mode(&mut self, browser_id: &str) -> Result<Value, String>;
    fn update_browser_device_mode(&mut self, browser_id: &str, request: &Value) -> Result<Value, String>;
    fn set_browser_occluded(&mut self, browser_id: &str, occluded: bool);
    fn set_browser_visible(&mut self, browser_id: &str, visible: bool);
    fn set_browser_bounds(&mut self, browser_id: &str, bounds: &BrowserBounds);
    fn capture_browser_screenshot(&mut self, browser_id: &str) -> Result<Value, String>;
    fn close_browser(&mut self, browser_id: &str);
    fn clear_browser_data(&mut self, browser_id: &str) -> Result<Value, String>;
    fn clear_browser_site_data(&mut self, origin: &str) -> Result<Value, String>;
    fn browser_ids_for_site(&self, origin: &str) -> Vec<String>;

    fn take_over_browser(&mut self, browser_id: &str);
    fn take_over_all_browsers(&mut self);
    fn take_over_closed_browser(&mut self, browser_id: &str);
    fn set_browser_controls(&mut self, config: &Value);
    fn mark_browser_control_ready(&mut self, sender_id: &str);
    fn handle_browser_control_takeover(&mut self, sender_id: &str, payload: &Value);
    fn handle_browser_control_download(&mut self, sender_id: &str, payload: &Value);

    fn get_browser_permission_requests(&mut self) -> Value;
    fn resolve_browser_permission_request(&mut self, decision: &Value) -> bool;
    fn list_browser_dialogs(&mut self) -> Value;
    fn respond_browser_dialog(&mut self, dialog_id: &str, response: Value, by: &str) -> String;
    fn get_browser_sites(&mut self) -> Value;
    fn get_browser_site(&mut self, origin: &str) -> Value;
    fn update_browser_site_permission(&mut self, origin: &str, permission: &str, setting: &str) -> Value;
    fn update_browser_site_autoplay(&mut self, origin: &str, setting: &str) -> Value;
    fn update_browser_site_sound(&mut self, origin: &str, setting: &str) -> Value;
    fn get_browser_system_permission_denials(&mut self) -> Value;
    fn open_browser_system_permission_settings(&mut self, permission: &str);
    fn update_browser_preferences(&mut self, patch: &Value) -> Value;
    fn get_browser_data(&mut self) -> Value;
    fn set_browser_agent_download_directory(&mut self, directory: &str) -> Value;
    fn check_browser_downloads_access(&mut self) -> Value;
    fn forget_browser_site_visits(&mut self);
    fn clear_browser_history(&mut self) -> Value;
    fn clear_browser_downloads(&mut self) -> Value;
    fn read_browser_downloads(&mut self) -> Value;
    fn get_browser_download_items(&mut self) -> Value;
    fn remove_browser_download(&mut self, download_id: &str) -> Value;
    fn control_browser_download(&mut self, id: &str, action: &str) -> Value;
    fn open_browser_download(&mut self, id: &str, action: &str, strings: DownloadDialogStrings) -> Value;
    fn retry_browser_view_download(&mut self, download_id: &str) -> Value;
    fn on_browser_downloads_changed(&mut self, listener: Box<dyn Fn()>);
    fn send_to_renderer(&mut self, channel: &str, payload: Value);
    /// `contents.on('did-start-loading' | 'destroyed', reset)` for the sender.
    fn downloads_watcher_contents(&mut self, sender_id: &str) -> Option<&mut dyn BrowserContents>;

    fn set_browser_agent_control(&mut self, enabled: bool);
    fn set_browser_subagent_control(&mut self, enabled: bool);
    fn apply_default_browser_zoom(&mut self, factor: f64);
    fn apply_browser_user_agent_preference(&mut self);
    fn apply_browser_autoplay_policy(&mut self);
    fn apply_browser_sound(&mut self);
    fn track_desktop_event(&mut self, event: &str, properties: Value);

    fn pick_browser_annotation(&mut self, browser_id: &str, options: &BrowserAnnotationPickOptions) -> Value;
    fn cancel_browser_annotation_pick(&mut self, browser_id: &str);
    fn complete_browser_annotation_capture(&mut self, id: &str, action: &str) -> Value;
    fn collect_browser_annotation_assets(&mut self, retained: &[String]);
    fn read_browser_annotation_asset(&mut self, reference_id: &str) -> Value;
    fn show_browser_annotation(&mut self, id: &str, ordinal: i64, locate: bool) -> Value;
    fn hide_browser_annotation(&mut self, reference_id: &str);
    fn read_browser_receipt(&mut self, session_id: &str, receipt_id: &str) -> Value;
    fn delete_browser_receipts(&mut self, session_id: &str) -> Value;
    fn copy_browser_receipts(&mut self, source_id: &str, target_id: &str) -> Value;

    fn handle_browser_ui_response(&mut self, sender_id: &str, payload: &Value);

    fn is_browser_overlay_sender(&self, sender_id: &str) -> bool;
    fn open_browser_overlay_menu(&mut self, request: &Value);
    fn open_browser_overlay_dialog(&mut self, request: &Value);
    fn close_browser_overlay_menu(&mut self, menu_id: &str);
    fn close_browser_overlay_dialog(&mut self, dialog_id: &str, reason: &str);
    fn request_browser_overlay_dialog_dismiss(&mut self, dialog_id: &str);
    fn request_browser_overlay_host_confirm(&mut self, sender_id: &str, request_id: f64);
    fn resolve_browser_overlay_host_confirm(&mut self, result: &Value);
    fn mark_browser_overlay_ready(&mut self, sender_id: &str);
    fn show_browser_overlay_rendered(&mut self, sender_id: &str, rendered: &Value);
    fn mark_browser_overlay_hidden(&mut self, sender_id: &str, hidden: &Value);
    fn activate_browser_overlay_item(&mut self, sender_id: &str, request: &Value);
    fn submit_browser_overlay_form(&mut self, sender_id: &str, action: &Value);
    fn dismiss_browser_overlay(&mut self, sender_id: &str, request: &Value);
    fn focus_browser_overlay(&mut self, sender_id: &str);
}

#[derive(Default)]
pub struct DesktopBrowserIpcHost {
    pub local_pages_extra: Option<Rc<RefCell<LocalPagesPolicy>>>,
    pub local_pages_policy: Option<Rc<RefCell<LocalPagesPolicy>>>,
    pub session_store: Option<Rc<RefCell<BrowserSessionStore>>>,
    pub renderer_messages: Vec<(String, Value)>,
}

impl BrowserIpcHost for DesktopBrowserIpcHost {
    fn is_main_renderer_sender(&self, _sender_id: &str) -> bool { true }
    fn is_packaged(&self) -> bool { !cfg!(debug_assertions) }
    fn env(&self, key: &str) -> Option<String> { std::env::var(key).ok() }
    fn exec_path(&self) -> String {
        std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
    }
    fn platform(&self) -> String { std::env::consts::OS.to_string() }
    fn user_data_path(&self) -> String {
        crate::apps::desktop::src::main::app::ui_state::default_ui_state_file()
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default()
    }
    fn terminal_generation(&self) -> u64 { 0 }
    fn browser_generation(&self, _browser_id: &str) -> Option<u64> { None }
    fn main_window(&self) -> Option<BrowserWindowInfo> { None }
    fn focus_main_window_contents(&mut self) {}
    fn is_zh_locale(&self) -> bool {
        crate::apps::desktop::src::main::app::ui_state::initial_locale().as_str().starts_with("zh")
    }
    fn show_open_dialog(&mut self, _options: &Value, _parent: bool) -> BrowserOpenDialogResult {
        BrowserOpenDialogResult::default()
    }
    fn show_message_box(&mut self, _options: &Value) -> i64 { 0 }
    fn shell(&mut self, _request: &ShellRequest) {}
    fn set_local_pages_extra_privileges(&mut self, read: Rc<RefCell<LocalPagesPolicy>>) {
        self.local_pages_extra = Some(read);
    }
    fn set_local_pages_policy(&mut self, policy: Rc<RefCell<LocalPagesPolicy>>) {
        self.local_pages_policy = Some(policy);
    }
    fn set_browser_page_persistence(&mut self, store: Rc<RefCell<BrowserSessionStore>>) {
        self.session_store = Some(store);
    }
    fn suspend_browser(&mut self, _browser_id: &str) {}
    fn restore_browser(&mut self, _browser_id: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn browser_tab_command(&mut self, _request: &BrowserTabCommand) -> Result<Value, String> { Ok(Value::Null) }
    fn clone_browser(&mut self, _source_id: &str, _target_id: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn take_local_link_grant(&mut self, _address: &str) -> bool { false }
    fn open_browser_local_file(&mut self, _browser_id: &str, _url: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn get_browser_state(&mut self, _browser_id: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn navigate_browser(&mut self, _browser_id: &str, _address: &str, _local_file: bool) -> Result<Value, String> { Ok(Value::Null) }
    fn browser_go_back(&mut self, _browser_id: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn browser_go_forward(&mut self, _browser_id: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn browser_reload(&mut self, _browser_id: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn browser_find(&mut self, _browser_id: &str, _text: &str, _forward: bool, _find_next: bool) {}
    fn browser_stop_find(&mut self, _browser_id: &str) {}
    fn browser_print(&mut self, _browser_id: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn update_browser_focus_emulation(&mut self, _browser_id: &str, _enabled: bool) -> Result<Value, String> { Ok(Value::Null) }
    fn browser_zoom(&mut self, _browser_id: &str, _action: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn toggle_browser_device_mode(&mut self, _browser_id: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn update_browser_device_mode(&mut self, _browser_id: &str, _request: &Value) -> Result<Value, String> { Ok(Value::Null) }
    fn set_browser_occluded(&mut self, _browser_id: &str, _occluded: bool) {}
    fn set_browser_visible(&mut self, _browser_id: &str, _visible: bool) {}
    fn set_browser_bounds(&mut self, _browser_id: &str, _bounds: &BrowserBounds) {}
    fn capture_browser_screenshot(&mut self, _browser_id: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn close_browser(&mut self, _browser_id: &str) {}
    fn clear_browser_data(&mut self, _browser_id: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn clear_browser_site_data(&mut self, _origin: &str) -> Result<Value, String> { Ok(Value::Null) }
    fn browser_ids_for_site(&self, _origin: &str) -> Vec<String> { Vec::new() }
    fn take_over_browser(&mut self, _browser_id: &str) {}
    fn take_over_all_browsers(&mut self) {}
    fn take_over_closed_browser(&mut self, _browser_id: &str) {}
    fn set_browser_controls(&mut self, _config: &Value) {}
    fn mark_browser_control_ready(&mut self, _sender_id: &str) {}
    fn handle_browser_control_takeover(&mut self, _sender_id: &str, _payload: &Value) {}
    fn handle_browser_control_download(&mut self, _sender_id: &str, _payload: &Value) {}
    fn get_browser_permission_requests(&mut self) -> Value { json!([]) }
    fn resolve_browser_permission_request(&mut self, _decision: &Value) -> bool { false }
    fn list_browser_dialogs(&mut self) -> Value { json!([]) }
    fn respond_browser_dialog(&mut self, _dialog_id: &str, _response: Value, _by: &str) -> String { "not_found".to_string() }
    fn get_browser_sites(&mut self) -> Value { json!([]) }
    fn get_browser_site(&mut self, _origin: &str) -> Value { Value::Null }
    fn update_browser_site_permission(&mut self, _origin: &str, _permission: &str, _setting: &str) -> Value { Value::Null }
    fn update_browser_site_autoplay(&mut self, _origin: &str, _setting: &str) -> Value { Value::Null }
    fn update_browser_site_sound(&mut self, _origin: &str, _setting: &str) -> Value { Value::Null }
    fn get_browser_system_permission_denials(&mut self) -> Value { json!([]) }
    fn open_browser_system_permission_settings(&mut self, _permission: &str) {}
    fn update_browser_preferences(&mut self, _patch: &Value) -> Value { Value::Null }
    fn get_browser_data(&mut self) -> Value { Value::Null }
    fn set_browser_agent_download_directory(&mut self, _directory: &str) -> Value { Value::Null }
    fn check_browser_downloads_access(&mut self) -> Value { Value::Null }
    fn forget_browser_site_visits(&mut self) {}
    fn clear_browser_history(&mut self) -> Value { Value::Null }
    fn clear_browser_downloads(&mut self) -> Value { Value::Null }
    fn read_browser_downloads(&mut self) -> Value { json!([]) }
    fn get_browser_download_items(&mut self) -> Value { json!([]) }
    fn remove_browser_download(&mut self, _download_id: &str) -> Value { Value::Null }
    fn control_browser_download(&mut self, _id: &str, _action: &str) -> Value { Value::Null }
    fn open_browser_download(&mut self, _id: &str, _action: &str, _strings: DownloadDialogStrings) -> Value { Value::Null }
    fn retry_browser_view_download(&mut self, _download_id: &str) -> Value { Value::Null }
    fn on_browser_downloads_changed(&mut self, _listener: Box<dyn Fn()>) {}
    fn send_to_renderer(&mut self, channel: &str, payload: Value) {
        self.renderer_messages.push((channel.to_string(), payload));
    }
    fn downloads_watcher_contents(&mut self, _sender_id: &str) -> Option<&mut dyn BrowserContents> { None }
    fn set_browser_agent_control(&mut self, _enabled: bool) {}
    fn set_browser_subagent_control(&mut self, _enabled: bool) {}
    fn apply_default_browser_zoom(&mut self, _factor: f64) {}
    fn apply_browser_user_agent_preference(&mut self) {}
    fn apply_browser_autoplay_policy(&mut self) {}
    fn apply_browser_sound(&mut self) {}
    fn track_desktop_event(&mut self, event: &str, properties: Value) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, properties);
    }
    fn pick_browser_annotation(&mut self, _browser_id: &str, _options: &BrowserAnnotationPickOptions) -> Value { Value::Null }
    fn cancel_browser_annotation_pick(&mut self, _browser_id: &str) {}
    fn complete_browser_annotation_capture(&mut self, _id: &str, _action: &str) -> Value { Value::Null }
    fn collect_browser_annotation_assets(&mut self, _retained: &[String]) {}
    fn read_browser_annotation_asset(&mut self, _reference_id: &str) -> Value { Value::Null }
    fn show_browser_annotation(&mut self, _id: &str, _ordinal: i64, _locate: bool) -> Value { Value::Null }
    fn hide_browser_annotation(&mut self, _reference_id: &str) {}
    fn read_browser_receipt(&mut self, _session_id: &str, _receipt_id: &str) -> Value { Value::Null }
    fn delete_browser_receipts(&mut self, _session_id: &str) -> Value { Value::Null }
    fn copy_browser_receipts(&mut self, _source_id: &str, _target_id: &str) -> Value { Value::Null }
    fn handle_browser_ui_response(&mut self, _sender_id: &str, _payload: &Value) {}
    fn is_browser_overlay_sender(&self, _sender_id: &str) -> bool { false }
    fn open_browser_overlay_menu(&mut self, _request: &Value) {}
    fn open_browser_overlay_dialog(&mut self, _request: &Value) {}
    fn close_browser_overlay_menu(&mut self, _menu_id: &str) {}
    fn close_browser_overlay_dialog(&mut self, _dialog_id: &str, _reason: &str) {}
    fn request_browser_overlay_dialog_dismiss(&mut self, _dialog_id: &str) {}
    fn request_browser_overlay_host_confirm(&mut self, _sender_id: &str, _request_id: f64) {}
    fn resolve_browser_overlay_host_confirm(&mut self, _result: &Value) {}
    fn mark_browser_overlay_ready(&mut self, _sender_id: &str) {}
    fn show_browser_overlay_rendered(&mut self, _sender_id: &str, _rendered: &Value) {}
    fn mark_browser_overlay_hidden(&mut self, _sender_id: &str, _hidden: &Value) {}
    fn activate_browser_overlay_item(&mut self, _sender_id: &str, _request: &Value) {}
    fn submit_browser_overlay_form(&mut self, _sender_id: &str, _action: &Value) {}
    fn dismiss_browser_overlay(&mut self, _sender_id: &str, _request: &Value) {}
    fn focus_browser_overlay(&mut self, _sender_id: &str) {}
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOpenDialogResult {
    pub canceled: bool,
    pub file_paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShellRequest {
    OpenExternal { url: String },
    OpenPath { path: String },
    ShowItemInFolder { path: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserTabCommand {
    pub browser_id: String,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DownloadDialogStrings {
    pub open_dialog: Value,
    pub blocked_dialog: Value,
    pub open_failed_dialog: Value,
}

// ---------------------------------------------------------------------------
// Local pages policy (main/browser/local-pages-policy.ts).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct LocalPagesPolicy {
    pub is_packaged: bool,
    pub unsafe_env: Option<String>,
    pub exec_path: String,
    pub platform: String,
    /// The fuse decision; `None` until the binary is first read.
    pub fuse_disabled: Option<bool>,
    pub decision: Option<LocalPagesDecision>,
    pub privileges: bool,
    pub warnings: Vec<String>,
}

/// `readFuseWithin`: read the fuse binary, giving up after
/// `FUSE_READ_TIMEOUT_MS`. Returns the decision and the timeout warning.
pub fn read_fuse_within(exec_path: &str, platform: &str) -> (bool, Option<String>) {
    let binary = electron_fuse_binary(exec_path, platform);
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let disabled = std::fs::read(binary)
            .map(|bytes| file_protocol_privileges_disabled(&bytes))
            .unwrap_or(false);
        let _ = sender.send(disabled);
    });
    match receiver.recv_timeout(Duration::from_millis(FUSE_READ_TIMEOUT_MS)) {
        Ok(disabled) => (disabled, None),
        Err(_) => (
            false,
            Some(format!(
                "[kimi-desktop] reading the grantFileProtocolExtraPrivileges fuse timed out after {FUSE_READ_TIMEOUT_MS}ms: local HTML pages stay off for this run"
            )),
        ),
    }
}

/// The `KIMI_DESKTOP_UNSAFE_LOCAL_PAGES=1` warning, verbatim from the TS.
pub fn unsafe_local_pages_warning() -> String {
    format!(
        "[kimi-desktop] {UNSAFE_LOCAL_PAGES_ENV}=1: local HTML pages run with Electron's extra file:// privileges and can read other local files. This flag cannot reproduce shipped file:// behaviour, because grantFileProtocolExtraPrivileges is a build-time property of the binary: module scripts, workers, cross-frame DOM access, canvas tainting, service workers and storage all behave differently here than in a packaged build."
    )
}

impl LocalPagesPolicy {
    pub fn new(is_packaged: bool, unsafe_env: Option<String>, exec_path: &str, platform: &str) -> Self {
        Self {
            is_packaged,
            unsafe_env,
            exec_path: exec_path.to_string(),
            platform: platform.to_string(),
            fuse_disabled: None,
            decision: None,
            privileges: true,
            warnings: Vec::new(),
        }
    }

    fn decide(&mut self) -> LocalPagesDecision {
        let fuse_disabled = if self.is_packaged {
            match self.fuse_disabled {
                Some(value) => value,
                None => {
                    let (value, timeout_warning) = read_fuse_within(&self.exec_path, &self.platform);
                    if let Some(warning) = timeout_warning {
                        self.warnings.push(warning);
                    }
                    self.fuse_disabled = Some(value);
                    value
                }
            }
        } else {
            false
        };
        decide_local_pages(self.is_packaged, fuse_disabled, self.unsafe_env.as_deref())
    }

    /// `createLocalPagesPolicy(...)()`: the decision is computed once and
    /// cached; a disabled fuse clears the extra file:// privileges.
    pub fn allowed(&mut self) -> bool {
        if self.decision.is_none() {
            let decision = self.decide();
            if decision == LocalPagesDecision::FuseDisabled {
                self.privileges = false;
            }
            if decision == LocalPagesDecision::UnsafeEnv {
                self.warnings.push(unsafe_local_pages_warning());
            }
            self.decision = Some(decision);
        }
        self.decision != Some(LocalPagesDecision::Denied)
    }

    /// `extraPrivileges`.
    pub fn extra_privileges(&self) -> bool {
        self.privileges
    }

    /// `readFuseWithin`: the fuse binary path for the platform.
    pub fn fuse_binary(&self) -> String {
        electron_fuse_binary(&self.exec_path, &self.platform)
    }
}

pub fn local_pages_error() -> String {
    "local pages need a build with file:// privileges turned off".to_string()
}

// ---------------------------------------------------------------------------
// Download watcher state machine.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DownloadsWatcher {
    pub watched: bool,
    pub watcher_id: Option<String>,
}

impl DownloadsWatcher {
    /// `IPC.browserWatchDownloads`: the sender may flip `watched`; a sender
    /// that already owns the watcher is left alone. Returns true when the
    /// caller must register the reset listeners on the sender's contents.
    pub fn watch(&mut self, watch: bool, sender_id: &str) -> bool {
        self.watched = watch;
        if !watch || self.watcher_id.as_deref() == Some(sender_id) {
            return false;
        }
        self.watcher_id = Some(sender_id.to_string());
        true
    }

    /// `reset` as the listeners apply it: only the owning contents resets.
    pub fn reset(&mut self, contents_id: &str) {
        if self.watcher_id.as_deref() != Some(contents_id) {
            return;
        }
        self.watcher_id = None;
        self.watched = false;
    }

    /// `onBrowserDownloadsChanged`: forward items only while watched.
    pub fn on_changed(&self) -> bool {
        self.watched
    }
}

// ---------------------------------------------------------------------------
// Preferences patch.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserPreferencesPatch {
    pub raw: Value,
}

/// `isBrowserPreferencesPatch`: an object with only known keys and every
/// present field in range; `userAgentPresets` must be valid saved presets.
pub fn is_browser_preferences_patch(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    if !record.keys().all(|key| BROWSER_PREFERENCE_PATCH_KEYS.contains(&key.as_str())) {
        return false;
    }
    for (key, field) in record {
        let ok = match key.as_str() {
            "agentControl" | "subagentControl" | "agentLocalFiles" | "askWhereToSave" => field.is_boolean(),
            "searchEngine" => field.as_str().map(is_browser_search_engine).unwrap_or(false),
            "autoplay" => is_browser_autoplay(field),
            "sound" => is_browser_sound(field),
            "defaultZoomFactor" => field
                .as_f64()
                .map(|number| number.is_finite() && (BROWSER_DEFAULT_ZOOM_MIN..=BROWSER_DEFAULT_ZOOM_MAX).contains(&number))
                .unwrap_or(false),
            "customUserAgent" => field.is_null() || field.as_str().map(is_browser_custom_user_agent).unwrap_or(false),
            "userAgentPresets" => is_browser_user_agent_saved_presets(field),
            "agentDownloadDirectory" => field.is_null(),
            "agentDownloadLimitBytes" => match field {
                Value::Null => true,
                other => other
                    .as_f64()
                    .map(|number| number.is_finite() && number.fract() == 0.0 && number >= 1.0 && number <= MAX_SAFE_INTEGER)
                    .unwrap_or(false),
            },
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

pub fn as_browser_preferences_patch(value: &Value) -> Option<BrowserPreferencesPatch> {
    is_browser_preferences_patch(value).then(|| BrowserPreferencesPatch { raw: value.clone() })
}

/// One side effect `IPC.browserUpdatePreferences` runs after the update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreferencesEffect {
    SetAgentControl,
    SetSubagentControl,
    TakeOverAllAndApplyDefaultZoom,
    ApplyUserAgent,
    ApplyAutoplay,
    TrackAutoplayChanged,
    ApplySound,
    TrackSoundChanged,
}

/// Effects in TS declaration order for the keys present in the raw patch.
pub fn preferences_effects(patch: &Value) -> Vec<PreferencesEffect> {
    let Some(record) = patch.as_object() else {
        return Vec::new();
    };
    let mut effects = Vec::new();
    if record.contains_key("agentControl") {
        effects.push(PreferencesEffect::SetAgentControl);
    }
    if record.contains_key("subagentControl") {
        effects.push(PreferencesEffect::SetSubagentControl);
    }
    if record.contains_key("defaultZoomFactor") {
        effects.push(PreferencesEffect::TakeOverAllAndApplyDefaultZoom);
    }
    if record.contains_key("customUserAgent") {
        effects.push(PreferencesEffect::ApplyUserAgent);
    }
    if record.contains_key("autoplay") {
        effects.push(PreferencesEffect::ApplyAutoplay);
        effects.push(PreferencesEffect::TrackAutoplayChanged);
    }
    if record.contains_key("sound") {
        effects.push(PreferencesEffect::ApplySound);
        effects.push(PreferencesEffect::TrackSoundChanged);
    }
    effects
}

// ---------------------------------------------------------------------------
// Shared payload shapes.
// ---------------------------------------------------------------------------

/// `isLocalFileUrl`: a parseable URL whose protocol is `file:`.
pub fn is_local_file_url(value: &str) -> bool {
    match reqwest::Url::parse(value) {
        Ok(url) => url.scheme() == "file",
        Err(_) => false,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserFindRequest {
    pub browser_id: String,
    pub text: String,
    pub forward: bool,
    pub find_next: bool,
}

/// `pageValidators.find`: browser id, string text <= 4096, two booleans.
pub fn parse_browser_find_request(value: &Value) -> Option<BrowserFindRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let text = record.get("text")?.as_str()?;
    if text.encode_utf16().count() > 4096 {
        return None;
    }
    Some(BrowserFindRequest {
        browser_id: browser_id.as_str()?.to_string(),
        text: text.to_string(),
        forward: record.get("forward")?.as_bool()?,
        find_next: record.get("findNext")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserNavigateRequest {
    pub browser_id: String,
    pub address: String,
    pub url_suffix: Option<String>,
}

/// `asBrowserNavigateRequest`: browser id, 1..=4096 address (non-blank after
/// trim), optional 4096 url suffix.
pub fn parse_browser_navigate_request(value: &Value) -> Option<BrowserNavigateRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let address = record.get("address")?.as_str()?;
    let units = address.encode_utf16().count();
    if units < 1 || units > BROWSER_STATE_URL_MAX || address.trim().is_empty() {
        return None;
    }
    let url_suffix = match record.get("urlSuffix") {
        None => None,
        Some(suffix) => {
            let suffix = suffix.as_str()?;
            if suffix.encode_utf16().count() > BROWSER_STATE_URL_MAX {
                return None;
            }
            Some(suffix.to_string())
        }
    };
    Some(BrowserNavigateRequest { browser_id: browser_id.as_str()?.to_string(), address: address.to_string(), url_suffix })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserCloneRequest {
    pub source_id: String,
    pub target_id: String,
}

/// `asBrowserCloneRequest`: two browser ids that differ.
pub fn parse_browser_clone_request(value: &Value) -> Option<BrowserCloneRequest> {
    let record = value.as_object()?;
    let source_id = record.get("sourceId")?;
    let target_id = record.get("targetId")?;
    if !is_browser_schema_id(source_id) || !is_browser_schema_id(target_id) {
        return None;
    }
    let (source_id, target_id) = (source_id.as_str()?, target_id.as_str()?);
    if source_id == target_id {
        return None;
    }
    Some(BrowserCloneRequest { source_id: source_id.to_string(), target_id: target_id.to_string() })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserFocusEmulationRequest {
    pub browser_id: String,
    pub enabled: bool,
}

pub fn parse_browser_focus_emulation_request(value: &Value) -> Option<BrowserFocusEmulationRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    Some(BrowserFocusEmulationRequest {
        browser_id: browser_id.as_str()?.to_string(),
        enabled: record.get("enabled")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserZoomRequest {
    pub browser_id: String,
    pub action: String,
}

pub fn parse_browser_zoom_request(value: &Value) -> Option<BrowserZoomRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !BROWSER_ZOOM_ACTIONS.contains(&action) {
        return None;
    }
    Some(BrowserZoomRequest { browser_id: browser_id.as_str()?.to_string(), action: action.to_string() })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserVisibilityRequest {
    pub browser_id: String,
    pub visible: bool,
}

pub fn parse_browser_visibility_request(value: &Value) -> Option<BrowserVisibilityRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    Some(BrowserVisibilityRequest {
        browser_id: browser_id.as_str()?.to_string(),
        visible: record.get("visible")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserOcclusionRequest {
    pub browser_id: String,
    pub occluded: bool,
}

pub fn parse_browser_occlusion_request(value: &Value) -> Option<BrowserOcclusionRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    Some(BrowserOcclusionRequest {
        browser_id: browser_id.as_str()?.to_string(),
        occluded: record.get("occluded")?.as_bool()?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserBoundsRequest {
    pub browser_id: String,
    pub bounds: BrowserBounds,
}

/// `asBrowserBoundsRequest`: browser id plus a bounds object, rounded.
pub fn parse_browser_bounds_request(value: &Value) -> Option<BrowserBoundsRequest> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let bounds = as_browser_bounds(record.get("bounds")?)?;
    Some(BrowserBoundsRequest { browser_id: browser_id.as_str()?.to_string(), bounds })
}

pub fn as_browser_tab_command(value: &Value) -> Option<BrowserTabCommand> {
    if !is_browser_tab_command(value) {
        return None;
    }
    Some(BrowserTabCommand {
        browser_id: value.get("browserId")?.as_str()?.to_string(),
        action: value.get("action")?.as_str()?.to_string(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDownloadAction {
    pub id: String,
    pub action: String,
}

/// `asBrowserDownloadAction`: closed object with a 1..=128 id and known action.
pub fn as_browser_download_action(value: &Value) -> Option<BrowserDownloadAction> {
    let record = value.as_object()?;
    if record.len() != 2 {
        return None;
    }
    let id = record.get("id")?.as_str()?;
    let units = id.encode_utf16().count();
    if !(1..=BROWSER_DOWNLOAD_ID_MAX).contains(&units) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !BROWSER_DOWNLOAD_ACTIONS.contains(&action) {
        return None;
    }
    Some(BrowserDownloadAction { id: id.to_string(), action: action.to_string() })
}

pub fn is_browser_download_id(value: &Value) -> bool {
    value
        .as_str()
        .map(|text| (1..=BROWSER_DOWNLOAD_ID_MAX).contains(&text.encode_utf16().count()))
        .unwrap_or(false)
}

pub fn is_browser_downloads_watch(value: &Value) -> bool {
    value.is_boolean()
}

/// `BrowserPageDialogAnswerSchema` + the handler's text merge: text is
/// forwarded only for an accepted dialog that supplied one.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserPageDialogAnswer {
    pub dialog_id: String,
    pub accept: bool,
    pub text: Option<String>,
}

pub fn parse_browser_page_dialog_answer(value: &Value) -> Option<BrowserPageDialogAnswer> {
    let answer = as_browser_page_dialog_answer(value)?;
    let text = match (&answer.text, answer.accept) {
        (Some(text), true) => Some(text.clone()),
        _ => None,
    };
    Some(BrowserPageDialogAnswer { dialog_id: answer.dialog_id, accept: answer.accept, text })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnnotationCompletion {
    pub id: String,
    pub action: String,
}

/// `annotationValidators.completion`.
pub fn parse_annotation_completion(value: &Value) -> Option<AnnotationCompletion> {
    let record = value.as_object()?;
    let id = record.get("id")?.as_str()?;
    if !annotation_validators::reference_id(id) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !annotation_validators::capture_action(action) {
        return None;
    }
    Some(AnnotationCompletion { id: id.to_string(), action: action.to_string() })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnnotationMarker {
    pub id: String,
    pub ordinal: i64,
    pub locate: bool,
}

/// `annotationValidators.marker`.
pub fn parse_annotation_marker(value: &Value) -> Option<AnnotationMarker> {
    let record = value.as_object()?;
    let id = record.get("id")?.as_str()?;
    if !annotation_validators::reference_id(id) {
        return None;
    }
    let ordinal = record.get("ordinal")?.as_i64()?;
    if !(1..=1_000_000).contains(&ordinal) {
        return None;
    }
    Some(AnnotationMarker { id: id.to_string(), ordinal, locate: record.get("locate")?.as_bool()? })
}

/// `annotationValidators.retainedAssets`: an array of reference ids.
pub fn parse_annotation_retained_assets(value: &Value) -> Option<Vec<String>> {
    let items = value.as_array()?;
    if items.len() > 100_000 {
        return None;
    }
    let mut retained = Vec::with_capacity(items.len());
    for item in items {
        let id = item.as_str()?;
        if !annotation_validators::reference_id(id) {
            return None;
        }
        retained.push(id.to_string());
    }
    Some(retained)
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReceiptReadRequest {
    pub session_id: String,
    pub receipt_id: String,
}

pub fn parse_browser_receipt_read_request(value: &Value) -> Option<BrowserReceiptReadRequest> {
    let (session_id, receipt_id) = parse_browser_receipt_read(value)?;
    Some(BrowserReceiptReadRequest { session_id, receipt_id })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReceiptCopyRequest {
    pub source_id: String,
    pub target_id: String,
}

pub fn parse_browser_receipt_copy_request(value: &Value) -> Option<BrowserReceiptCopyRequest> {
    let (source_id, target_id) = parse_browser_receipt_copy(value)?;
    Some(BrowserReceiptCopyRequest { source_id, target_id })
}

// ---------------------------------------------------------------------------
// Overlay payload validators (shared/browser-overlay.ts).
// ---------------------------------------------------------------------------

/// `Id`: 1..=128 of `[A-Za-z0-9:_.-]`.
pub fn is_browser_overlay_id(value: &Value) -> bool {
    value
        .as_str()
        .map(|text| {
            let units = text.encode_utf16().count();
            (1..=BROWSER_OVERLAY_ID_MAX).contains(&units)
                && text.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '.' | '-'))
        })
        .unwrap_or(false)
}

/// `asBrowserOverlayMenuId`.
pub fn as_browser_overlay_menu_id(value: &Value) -> Option<String> {
    is_browser_overlay_id(value).then(|| value.as_str().unwrap_or_default().to_string())
}

/// `asBrowserOverlayMenuRequest`: `BrowserOverlayMenuRequestSchema.Parse`
/// followed by the anchor, width, footer and item id checks.
pub fn as_browser_overlay_menu_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if !is_browser_overlay_id(record.get("menuId")?) {
        return None;
    }
    let anchor = as_browser_bounds(record.get("anchor")?)?;
    let placement = match record.get("placement") {
        None => None,
        Some(item) => Some(match item.as_str()? {
            placement @ ("bottom-start" | "bottom-end" | "top-start" | "top-end") => placement.to_string(),
            _ => return None,
        }),
    };
    let initial_focus = match record.get("initialFocus") {
        None => None,
        Some(item) => Some(match item.as_str()? {
            focus @ ("none" | "first-item") => focus.to_string(),
            _ => return None,
        }),
    };
    for key in ["autoWidth", "preserveFocus", "submitOnCtrlEnter", "refresh"] {
        if let Some(flag) = record.get(key) {
            flag.as_bool()?;
        }
    }
    let offset = match record.get("offset") {
        None => None,
        Some(item) => {
            let number = item.as_f64().filter(|number| number.is_finite())?;
            if !(-16.0..=32.0).contains(&number) {
                return None;
            }
            Some(number)
        }
    };
    let width = match record.get("width") {
        None => None,
        Some(item) => {
            let number = item.as_f64().filter(|number| number.is_finite())?;
            if number < 180.0 {
                return None;
            }
            Some(number)
        }
    };
    let max_height = match record.get("maxHeight") {
        None => None,
        Some(item) => {
            let number = item.as_f64()?;
            if number.fract() != 0.0 || !(1.0..=4096.0).contains(&number) {
                return None;
            }
            Some(number)
        }
    };
    let items = record.get("items")?.as_array()?;
    if items.len() > BROWSER_OVERLAY_ITEMS_MAX {
        return None;
    }
    let footer_start = match record.get("footerStart") {
        None => None,
        Some(item) => {
            let number = item.as_f64()?;
            if number.fract() != 0.0 || number < 0.0 {
                return None;
            }
            Some(number as usize)
        }
    };
    let query = match record.get("query") {
        None => None,
        Some(item) => {
            let text = item.as_str()?;
            if text.encode_utf16().count() > 1024 {
                return None;
            }
            Some(text.to_string())
        }
    };
    if let Some(width) = width {
        let cap = 640.0f64.max(if record.get("preserveFocus").and_then(Value::as_bool) == Some(true) {
            anchor.width.ceil()
        } else {
            0.0
        });
        if width > cap {
            return None;
        }
    }
    if let Some(footer_start) = footer_start {
        if footer_start > items.len() {
            return None;
        }
    }
    let model_menu = match record.get("modelMenu") {
        None => None,
        Some(model_menu) => Some(as_model_select_menu_payload(model_menu)?),
    };
    let mut projected_items = Vec::with_capacity(items.len());
    let mut ids = std::collections::HashSet::new();
    for item in items {
        let projected = as_browser_overlay_menu_item(item)?;
        for id in overlay_item_ids(&projected)? {
            if !ids.insert(id) {
                return None;
            }
        }
        projected_items.push(projected);
    }
    let all_separators = projected_items
        .iter()
        .all(|item| item.get("kind").and_then(Value::as_str) == Some("separator"));
    if model_menu.is_none() && all_separators {
        return None;
    }
    let mut out = serde_json::Map::new();
    out.insert("menuId".into(), record["menuId"].clone());
    out.insert("anchor".into(), browser_bounds_to_json(&anchor));
    out.insert("items".into(), Value::Array(projected_items));
    out.insert("placement".into(), json!(placement.unwrap_or_else(|| "bottom-end".to_string())));
    out.insert("offset".into(), json!(overlay_js_round(offset.unwrap_or(4.0))));
    out.insert("width".into(), json!(overlay_js_round(width.unwrap_or(220.0))));
    if let Some(model_menu) = model_menu {
        out.insert("modelMenu".into(), model_menu);
    }
    if let Some(max_height) = max_height {
        out.insert("maxHeight".into(), json!(max_height));
    }
    if record.get("refresh").and_then(Value::as_bool) == Some(true) {
        out.insert("refresh".into(), json!(true));
    }
    if let Some(initial_focus) = initial_focus {
        out.insert("initialFocus".into(), json!(initial_focus));
    }
    if record.get("autoWidth").and_then(Value::as_bool) == Some(true) {
        out.insert("autoWidth".into(), json!(true));
    }
    if record.get("preserveFocus").and_then(Value::as_bool) == Some(true) {
        out.insert("preserveFocus".into(), json!(true));
    }
    if record.get("submitOnCtrlEnter").and_then(Value::as_bool) == Some(true) {
        out.insert("submitOnCtrlEnter".into(), json!(true));
    }
    if let Some(footer_start) = footer_start {
        out.insert("footerStart".into(), json!(footer_start));
    }
    if let Some(query) = query {
        if !query.is_empty() {
            out.insert("query".into(), json!(query));
        }
    }
    Some(Value::Object(out))
}

/// `Math.round` for the numeric fields of the menu request.
fn overlay_js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// `Id` as an owned string (`1..=128` of `[A-Za-z0-9:_.-]`).
fn overlay_id_value(value: &Value) -> Option<String> {
    is_browser_overlay_id(value).then(|| value.as_str().unwrap_or_default().to_string())
}

/// `IconName`: `1..=64` of `[A-Za-z0-9:_.-]`.
fn overlay_icon_value(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let units = text.encode_utf16().count();
    if !(1..=64).contains(&units) {
        return None;
    }
    if !text
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '.' | '-'))
    {
        return None;
    }
    Some(text.to_string())
}

/// `Label`: `1..=256`.
fn overlay_label_value(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let units = text.encode_utf16().count();
    (1..=256).contains(&units).then(|| text.to_string())
}

fn overlay_str_max(value: &Value, max: usize) -> Option<String> {
    let text = value.as_str()?;
    (text.encode_utf16().count() <= max).then(|| text.to_string())
}

fn overlay_str_len(value: &Value, min: usize, max: usize) -> Option<String> {
    let text = value.as_str()?;
    let units = text.encode_utf16().count();
    (min..=max).contains(&units).then(|| text.to_string())
}

fn overlay_nonneg_int(value: &Value) -> Option<Value> {
    let number = value.as_f64()?;
    if !number.is_finite() || number < 0.0 || number.fract() != 0.0 || number > 9_007_199_254_740_991.0 {
        return None;
    }
    if number <= i64::MAX as f64 {
        Some(json!(number as i64))
    } else {
        Some(json!(number as u64))
    }
}

/// `asMenuItem` of `shared/browser-overlay.ts`: validate one `MenuItem` union
/// branch and project it onto the schema keys, normalizing choices options and
/// notice, zoom flags, and item shortcut/favicon/flags/actions/progress.
pub fn as_browser_overlay_menu_item(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let kind = record.get("kind")?.as_str()?;
    let mut out = serde_json::Map::new();
    match kind {
        "separator" => {
            out.insert("kind".into(), json!("separator"));
        }
        "section" | "note" => {
            out.insert("kind".into(), json!(kind));
            out.insert("id".into(), Value::String(overlay_id_value(record.get("id")?)?));
            out.insert("label".into(), Value::String(overlay_str_max(record.get("label")?, 1024)?));
            if let Some(size) = record.get("size") {
                if size.as_str()? != "xs" {
                    return None;
                }
                out.insert("size".into(), json!("xs"));
            }
        }
        "choices" => {
            out.insert("kind".into(), json!("choices"));
            out.insert("id".into(), Value::String(overlay_id_value(record.get("id")?)?));
            out.insert("label".into(), Value::String(overlay_str_max(record.get("label")?, 1024)?));
            if let Some(icon) = record.get("icon") {
                out.insert("icon".into(), Value::String(overlay_icon_value(icon)?));
            }
            let value = record.get("value")?.as_str()?.to_string();
            let options = record.get("options")?.as_array()?;
            if options.is_empty() || options.len() > 8 {
                return None;
            }
            let mut option_ids = std::collections::HashSet::new();
            let mut projected = Vec::with_capacity(options.len());
            for option in options {
                let option = option.as_object()?;
                let id = overlay_id_value(option.get("id")?)?;
                let label = overlay_str_max(option.get("label")?, 256)?;
                if !option_ids.insert(id.clone()) {
                    return None;
                }
                projected.push(json!({ "id": id, "label": label }));
            }
            if !value.is_empty() && !option_ids.contains(&value) {
                return None;
            }
            out.insert("value".into(), Value::String(value));
            out.insert("options".into(), Value::Array(projected));
            if let Some(disabled) = record.get("disabled") {
                if disabled.as_bool()? {
                    out.insert("disabled".into(), json!(true));
                }
            }
            if let Some(notice) = record.get("notice") {
                let notice = notice.as_object()?;
                let message = overlay_str_max(notice.get("message")?, 256)?;
                let link_label = overlay_str_max(notice.get("linkLabel")?, 64)?;
                let action = overlay_id_value(notice.get("action")?)?;
                out.insert(
                    "notice".into(),
                    json!({ "message": message, "linkLabel": link_label, "action": action }),
                );
            }
        }
        "zoom" => {
            out.insert("kind".into(), json!("zoom"));
            out.insert("id".into(), Value::String(overlay_id_value(record.get("id")?)?));
            out.insert("label".into(), Value::String(overlay_label_value(record.get("label")?)?));
            if let Some(icon) = record.get("icon") {
                out.insert("icon".into(), Value::String(overlay_icon_value(icon)?));
            }
            out.insert("value".into(), Value::String(overlay_label_value(record.get("value")?)?));
            out.insert("decreaseAction".into(), Value::String(overlay_id_value(record.get("decreaseAction")?)?));
            out.insert("decreaseLabel".into(), Value::String(overlay_label_value(record.get("decreaseLabel")?)?));
            out.insert("increaseAction".into(), Value::String(overlay_id_value(record.get("increaseAction")?)?));
            out.insert("increaseLabel".into(), Value::String(overlay_label_value(record.get("increaseLabel")?)?));
            out.insert("resetAction".into(), Value::String(overlay_id_value(record.get("resetAction")?)?));
            out.insert("resetLabel".into(), Value::String(overlay_label_value(record.get("resetLabel")?)?));
            for key in ["decreaseDisabled", "increaseDisabled", "resetDisabled"] {
                if let Some(flag) = record.get(key) {
                    if flag.as_bool()? {
                        out.insert(key.into(), json!(true));
                    }
                }
            }
        }
        "item" => {
            out.insert("kind".into(), json!("item"));
            out.insert("id".into(), Value::String(overlay_id_value(record.get("id")?)?));
            out.insert("label".into(), Value::String(overlay_label_value(record.get("label")?)?));
            if let Some(icon) = record.get("icon") {
                out.insert("icon".into(), Value::String(overlay_icon_value(icon)?));
            }
            if let Some(favicon) = record.get("favicon") {
                as_browser_favicon(favicon)?;
                out.insert("favicon".into(), favicon.clone());
            }
            if let Some(shortcut) = record.get("shortcut") {
                let list = shortcut.as_array()?;
                if list.len() > 8 {
                    return None;
                }
                let mut projected = Vec::with_capacity(list.len());
                for entry in list {
                    projected.push(Value::String(overlay_str_len(entry, 1, 24)?));
                }
                out.insert("shortcut".into(), Value::Array(projected));
            }
            for key in ["disabled", "selected", "danger", "starred", "keepOpen"] {
                if let Some(flag) = record.get(key) {
                    let flag = flag.as_bool()?;
                    if key == "selected" || flag {
                        out.insert(key.into(), json!(flag));
                    }
                }
            }
            for key in ["labelRanges", "descriptionRanges"] {
                if let Some(ranges) = record.get(key) {
                    let list = ranges.as_array()?;
                    if list.len() > 64 {
                        return None;
                    }
                    let mut projected = Vec::with_capacity(list.len());
                    for range in list {
                        let range = range.as_object()?;
                        if range.len() != 2 {
                            return None;
                        }
                        let start = overlay_nonneg_int(range.get("start")?)?;
                        let end = overlay_nonneg_int(range.get("end")?)?;
                        projected.push(json!({ "start": start, "end": end }));
                    }
                    out.insert(key.into(), Value::Array(projected));
                }
            }
            if let Some(metrics) = record.get("metrics") {
                let list = metrics.as_array()?;
                if list.len() > 4 {
                    return None;
                }
                for metric in list {
                    let metric = metric.as_object()?;
                    overlay_label_value(metric.get("label")?)?;
                    overlay_label_value(metric.get("value")?)?;
                }
                out.insert("metrics".into(), metrics.clone());
            }
            if let Some(description) = record.get("description") {
                out.insert("description".into(), Value::String(overlay_str_max(description, 1024)?));
            }
            if let Some(detail) = record.get("detail") {
                out.insert("detail".into(), Value::String(overlay_str_max(detail, 1024)?));
            }
            if let Some(tone) = record.get("tone") {
                let tone = tone.as_str()?;
                if !matches!(tone, "warning" | "danger") {
                    return None;
                }
                out.insert("tone".into(), json!(tone));
            }
            if let Some(actions) = record.get("actions") {
                let list = actions.as_array()?;
                if list.len() > 4 {
                    return None;
                }
                let mut projected = Vec::with_capacity(list.len());
                for action in list {
                    let action = action.as_object()?;
                    let mut entry = serde_json::Map::new();
                    entry.insert("id".into(), Value::String(overlay_id_value(action.get("id")?)?));
                    entry.insert("label".into(), Value::String(overlay_label_value(action.get("label")?)?));
                    entry.insert("icon".into(), Value::String(overlay_icon_value(action.get("icon")?)?));
                    if let Some(keep_open) = action.get("keepOpen") {
                        if keep_open.as_bool()? {
                            entry.insert("keepOpen".into(), json!(true));
                        }
                    }
                    projected.push(Value::Object(entry));
                }
                out.insert("actions".into(), Value::Array(projected));
            }
            if let Some(progress) = record.get("progress") {
                let progress = progress.as_object()?;
                let mut entry = serde_json::Map::new();
                entry.insert("label".into(), Value::String(overlay_label_value(progress.get("label")?)?));
                if let Some(value) = progress.get("value") {
                    let value = value.as_f64()?;
                    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                        return None;
                    }
                    entry.insert("value".into(), json!(value));
                }
                if let Some(paused) = progress.get("paused") {
                    if paused.as_bool()? {
                        entry.insert("paused".into(), json!(true));
                    }
                }
                out.insert("progress".into(), Value::Object(entry));
            }
        }
        _ => return None,
    }
    Some(Value::Object(out))
}

/// The ids one menu item contributes to the uniqueness check; `None` when the
/// item itself fails its schema.
fn overlay_item_ids(item: &Value) -> Option<Vec<String>> {
    let record = item.as_object()?;
    let kind = record.get("kind").and_then(Value::as_str)?;
    let id = |value: Option<&Value>| -> Option<String> {
        let text = value?.as_str()?;
        is_browser_overlay_id(&Value::String(text.to_string())).then(|| text.to_string())
    };
    match kind {
        "separator" => Some(Vec::new()),
        "section" | "note" => {
            let item_id = id(record.get("id"))?;
            record.get("label")?.as_str()?;
            Some(vec![item_id])
        }
        "choices" => {
            let item_id = id(record.get("id"))?;
            record.get("label")?.as_str()?;
            record.get("value")?.as_str()?;
            let options = record.get("options")?.as_array()?;
            if options.is_empty() || options.len() > 8 {
                return None;
            }
            let mut ids = vec![item_id];
            for option in options {
                let option = option.as_object()?;
                ids.push(id(option.get("id"))?);
                option.get("label")?.as_str()?;
            }
            if let Some(notice) = record.get("notice") {
                let notice = notice.as_object()?;
                ids.push(id(notice.get("action"))?);
            }
            Some(ids)
        }
        "zoom" => {
            let mut ids = Vec::new();
            for key in ["id", "decreaseAction", "increaseAction", "resetAction"] {
                ids.push(id(record.get(key))?);
            }
            Some(ids)
        }
        "item" => {
            let mut ids = vec![id(record.get("id"))?];
            if let Some(actions) = record.get("actions") {
                for action in actions.as_array()? {
                    ids.push(id(action.as_object()?.get("id"))?);
                }
            }
            Some(ids)
        }
        _ => None,
    }
}

/// `asBrowserOverlayDialogRequest`: `DialogInput.Parse` then the normalized
/// dialog request (variant, flags, rounded viewport).
pub fn as_browser_overlay_dialog_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if !is_browser_overlay_id(record.get("dialogId")?) {
        return None;
    }
    let title = record.get("title")?.as_str()?;
    if title.encode_utf16().count() > 256 {
        return None;
    }
    for key in ["confirmLabel", "cancelLabel", "closeLabel"] {
        let text = record.get(key)?.as_str()?;
        if text.is_empty() || text.encode_utf16().count() > 128 {
            return None;
        }
    }
    let message = match record.get("message") {
        None => None,
        Some(item) => {
            let text = item.as_str()?;
            if text.encode_utf16().count() > 4096 {
                return None;
            }
            Some(text.to_string())
        }
    };
    let anchor = match record.get("anchor") {
        None => None,
        Some(item) => Some(as_browser_bounds(item)?),
    };
    let boundary = match record.get("boundary") {
        None => None,
        Some(item) => Some(as_browser_bounds(item)?),
    };
    let placement_source = match record.get("placementSource") {
        None => None,
        Some(item) => Some(match item.as_str()? {
            source @ ("page" | "anchor") => source.to_string(),
            _ => return None,
        }),
    };
    let viewport = match record.get("viewport") {
        None => None,
        Some(item) => {
            let viewport = item.as_object()?;
            let width = viewport.get("width")?.as_f64()?;
            let height = viewport.get("height")?.as_f64()?;
            if !width.is_finite() || !height.is_finite() || !(1.0..=16384.0).contains(&width) || !(1.0..=16384.0).contains(&height) {
                return None;
            }
            Some((width.round(), height.round()))
        }
    };
    let input = match record.get("input") {
        None => None,
        Some(item) => {
            let input = item.as_object()?;
            let label = input.get("label")?.as_str()?;
            if label.encode_utf16().count() > 256 {
                return None;
            }
            let value = input.get("value")?.as_str()?;
            if value.encode_utf16().count() > BROWSER_OVERLAY_TEXT_MAX {
                return None;
            }
            let placeholder = match input.get("placeholder") {
                None => None,
                Some(item) => {
                    let text = item.as_str()?;
                    if text.encode_utf16().count() > 256 {
                        return None;
                    }
                    Some(text.to_string())
                }
            };
            Some(json!({
                "label": label,
                "value": value,
                "placeholder": placeholder,
                "readOnly": input.get("readOnly").and_then(Value::as_bool),
                "singleLine": input.get("singleLine").and_then(Value::as_bool),
            }))
        }
    };
    let checkbox = match record.get("checkbox") {
        None => None,
        Some(item) => {
            let checkbox = item.as_object()?;
            let label = checkbox.get("label")?.as_str()?;
            if label.encode_utf16().count() > 256 {
                return None;
            }
            Some(json!({
                "label": label,
                "checked": checkbox.get("checked")?.as_bool()?,
                "disabled": checkbox.get("disabled").and_then(Value::as_bool),
            }))
        }
    };
    let auxiliary = match record.get("auxiliary") {
        None => None,
        Some(item) => {
            let auxiliary = item.as_object()?;
            let label = auxiliary.get("label")?.as_str()?;
            if label.encode_utf16().count() > 256 {
                return None;
            }
            Some(json!({ "label": label, "disabled": auxiliary.get("disabled").and_then(Value::as_bool) }))
        }
    };
    let agent = match record.get("agent") {
        None => None,
        Some(item) => {
            let agent = item.as_object()?;
            let label = agent.get("label")?.as_str()?;
            if !is_browser_overlay_id(&Value::String(label.to_string())) {
                return None;
            }
            let hint = agent.get("hint")?.as_str()?;
            if hint.encode_utf16().count() > 512 {
                return None;
            }
            let chosen = agent.get("chosen").and_then(Value::as_bool) == Some(true);
            Some(json!({ "label": label, "hint": hint, "chosen": chosen }))
        }
    };
    let files = match record.get("files") {
        None => None,
        Some(item) => {
            let files = item.as_array()?;
            if files.len() > 32 {
                return None;
            }
            let mut out = Vec::with_capacity(files.len());
            for file in files {
                let text = file.as_str()?;
                if text.encode_utf16().count() > 4096 {
                    return None;
                }
                out.push(text.to_string());
            }
            Some(out)
        }
    };
    let variant = if record.get("variant").and_then(Value::as_str) == Some("primary") { "primary" } else { "danger" };
    let initial_focus = match record.get("initialFocus") {
        None => None,
        Some(item) => Some(match item.as_str()? {
            focus @ ("confirm" | "cancel") => focus.to_string(),
            _ => return None,
        }),
    };
    let mut out = serde_json::Map::new();
    if let Some(item) = record.get("preserveFocus") {
        out.insert("preserveFocus".into(), item.clone());
    }
    if let Some(item) = record.get("dismissible") {
        out.insert("dismissible".into(), item.clone());
    }
    out.insert("dialogId".into(), record["dialogId"].clone());
    out.insert("title".into(), record["title"].clone());
    out.insert("confirmLabel".into(), record["confirmLabel"].clone());
    out.insert("cancelLabel".into(), record["cancelLabel"].clone());
    out.insert("closeLabel".into(), record["closeLabel"].clone());
    if let Some(anchor) = anchor {
        out.insert("anchor".into(), browser_bounds_to_json(&anchor));
    }
    if let Some(boundary) = boundary {
        out.insert("boundary".into(), browser_bounds_to_json(&boundary));
    }
    if let Some(annotation) = record.get("annotation") {
        out.insert("annotation".into(), annotation.clone());
    }
    if let Some(placement_source) = placement_source {
        out.insert("placementSource".into(), json!(placement_source));
    }
    if let Some(message) = message {
        out.insert("message".into(), json!(message));
    }
    if let Some(input) = input {
        out.insert("input".into(), input);
    }
    if let Some(checkbox) = checkbox {
        out.insert("checkbox".into(), checkbox);
    }
    if let Some(preview) = record.get("preview") {
        let preview = preview.as_object()?;
        out.insert("preview".into(), json!({ "src": preview.get("src")?, "alt": preview.get("alt")? }));
    }
    if let Some(auxiliary) = auxiliary {
        out.insert("auxiliary".into(), auxiliary);
    }
    if let Some(agent) = agent {
        out.insert("agent".into(), agent);
    }
    if record.get("singleAction").and_then(Value::as_bool) == Some(true) {
        out.insert("singleAction".into(), json!(true));
    }
    if let Some(files) = files {
        out.insert("files".into(), json!(files));
    }
    out.insert("variant".into(), json!(variant));
    if record.get("loading").and_then(Value::as_bool) == Some(true) {
        out.insert("loading".into(), json!(true));
    }
    if let Some(initial_focus) = initial_focus {
        out.insert("initialFocus".into(), json!(initial_focus));
    }
    if let Some((width, height)) = viewport {
        out.insert("viewport".into(), json!({ "width": width, "height": height }));
    }
    Some(Value::Object(out))
}

/// `IPC.browserOverlayFormAction`: `FormAction.Parse`.
pub fn parse_browser_overlay_form_action(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let request_id = record.get("requestId")?;
    if !is_browser_request_id(request_id) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !matches!(action, "confirm" | "cancel" | "auxiliary") {
        return None;
    }
    if let Some(value) = record.get("value") {
        let text = value.as_str()?;
        if text.encode_utf16().count() > BROWSER_OVERLAY_TEXT_MAX {
            return None;
        }
    }
    if let Some(checked) = record.get("checked") {
        if !checked.is_boolean() {
            return None;
        }
    }
    let mut out = serde_json::Map::new();
    out.insert("requestId".into(), request_id.clone());
    out.insert("action".into(), json!(action));
    if let Some(value) = record.get("value") {
        out.insert("value".into(), value.clone());
    }
    if let Some(checked) = record.get("checked") {
        out.insert("checked".into(), checked.clone());
    }
    Some(Value::Object(out))
}

/// `IPC.browserOverlayDialogClose` / `IPC.browserOverlayDialogDismiss`: an id.
pub fn parse_browser_overlay_dialog_id(value: &Value) -> Option<String> {
    as_browser_overlay_menu_id(value)
}

// ---------------------------------------------------------------------------
// Sender gates and error messages.
// ---------------------------------------------------------------------------

/// Each `isMainRendererSender(event.sender)` guard, by channel.
pub fn is_main_sender(host: &impl BrowserIpcHost, sender_id: &str) -> bool {
    host.is_main_renderer_sender(sender_id)
}

pub fn unknown_sender_error(channel: &str) -> String {
    format!("{channel}: unknown sender")
}

pub fn invalid_browser_id_error(channel: &str) -> String {
    format!("{channel}: invalid browser id")
}

pub fn invalid_payload_error(channel: &str) -> String {
    format!("{channel}: invalid payload")
}

pub fn invalid_request_error(channel: &str) -> String {
    format!("{channel}: invalid request")
}

pub fn invalid_state_error(channel: &str) -> String {
    format!("{channel}: invalid state")
}

pub fn invalid_browser_ids_error(channel: &str) -> String {
    format!("{channel}: invalid browser ids")
}

/// `browser-open-local-file`: a thrown open failure is re-prefixed.
pub fn open_local_file_error(message: &str) -> String {
    format!("browser-open-local-file: {message}")
}

// ---------------------------------------------------------------------------
// Navigation.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum NavigateOutcome {
    /// `takeLocalLinkGrant` consumed a grant: open the file directly.
    OpenLocalFile { browser_id: String, address: String },
    /// A local file address: decide local pages, then re-check generations.
    LocalFile { browser_id: String, address: String, generation: u64, tab_generation: Option<u64> },
    /// Normal navigation.
    Navigate { browser_id: String, address: String },
}

/// `browserNavigate` after the sender/payload gates: takes over the browser,
/// then routes granted local links, local files (which need the policy) or a
/// plain navigation.
pub fn route_browser_navigate(
    host: &mut impl BrowserIpcHost,
    request: &BrowserNavigateRequest,
) -> NavigateOutcome {
    host.take_over_browser(&request.browser_id);
    if is_local_file_url(&request.address) && host.take_local_link_grant(&request.address) {
        return NavigateOutcome::OpenLocalFile {
            browser_id: request.browser_id.clone(),
            address: request.address.clone(),
        };
    }
    if local_file_address_url(&request.address, &host.platform()).is_some() {
        let generation = host.terminal_generation();
        let tab_generation = host.browser_generation(&request.browser_id);
        return NavigateOutcome::LocalFile {
            browser_id: request.browser_id.clone(),
            address: request.address.clone(),
            generation,
            tab_generation,
        };
    }
    NavigateOutcome::Navigate { browser_id: request.browser_id.clone(), address: request.address.clone() }
}

/// The local-file branch of `browserNavigate`: the policy decides, then a
/// changed terminal or tab generation returns the current state instead of
/// navigating.
pub fn navigate_local_file(
    host: &mut impl BrowserIpcHost,
    policy: &mut LocalPagesPolicy,
    browser_id: &str,
    address: &str,
    generation: u64,
    tab_generation: Option<u64>,
) -> Result<Value, String> {
    if !policy.allowed() {
        return Err(format!("browser-navigate: {}", local_pages_error()));
    }
    if host.terminal_generation() != generation {
        return host.get_browser_state(browser_id);
    }
    if host.browser_generation(browser_id) != tab_generation {
        return host.get_browser_state(browser_id);
    }
    host.navigate_browser(browser_id, address, true)
}

#[derive(Clone, Debug, PartialEq)]
pub enum OpenLocalFileOutcome {
    /// The terminal generation changed before the file resolved.
    Stale,
    /// Opened, but the generation changed afterwards: the browser is closed.
    ClosedAfterOpen,
    /// Opened and still current.
    Opened,
    /// The open failed and the browser was closed: the error to throw.
    Failed(String),
}

/// `browserOpenLocalFile` after the sender/payload gates: policy, resolve the
/// URL, re-check the sender and generation, then open and re-check again.
pub fn open_local_file(
    host: &mut impl BrowserIpcHost,
    policy: &mut LocalPagesPolicy,
    request: &BrowserNavigateRequest,
    resolved_url: Result<String, String>,
) -> Result<OpenLocalFileOutcome, String> {
    let generation = host.terminal_generation();
    if !policy.allowed() {
        return Err(format!("browser-open-local-file: {}", local_pages_error()));
    }
    let url = match resolved_url {
        Ok(url) => url,
        Err(error) => return Err(error),
    };
    if host.terminal_generation() != generation {
        return Ok(OpenLocalFileOutcome::Stale);
    }
    host.take_over_browser(&request.browser_id);
    let failure = match host.open_browser_local_file(&request.browser_id, &url) {
        Ok(_) => None,
        Err(error) => Some(error),
    };
    if host.terminal_generation() != generation {
        host.close_browser(&request.browser_id);
        return Ok(OpenLocalFileOutcome::ClosedAfterOpen);
    }
    match failure {
        None => Ok(OpenLocalFileOutcome::Opened),
        Some(failure) => {
            host.close_browser(&request.browser_id);
            Err(open_local_file_error(&failure))
        }
    }
}

// ---------------------------------------------------------------------------
// Downloads.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum DownloadRoute {
    Retry { id: String },
    Control { id: String, action: String },
    Open { id: String, action: String },
}

/// `browserOpenDownload`: retry goes to the view, anything but open/show to
/// the control path, open/show to the dialog-driven opener.
pub fn route_browser_download_action(action: &BrowserDownloadAction) -> DownloadRoute {
    if action.action == "retry" {
        return DownloadRoute::Retry { id: action.id.clone() };
    }
    if action.action != "open" && action.action != "show" {
        return DownloadRoute::Control { id: action.id.clone(), action: action.action.clone() };
    }
    DownloadRoute::Open { id: action.id.clone(), action: action.action.clone() }
}

/// `browserChooseAgentDownloadDirectory`: a cancelled, missing or overlong
/// directory keeps the current data; otherwise the chosen directory is saved.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentDownloadChoice {
    Keep,
    Set(String),
}

pub fn choose_agent_download_directory(result: &BrowserOpenDialogResult) -> AgentDownloadChoice {
    let directory = result.file_paths.first();
    match directory {
        Some(directory)
            if !result.canceled
                && directory.encode_utf16().count() <= BROWSER_CHOOSE_DIRECTORY_PATH_MAX =>
        {
            AgentDownloadChoice::Set(directory.clone())
        }
        _ => AgentDownloadChoice::Keep,
    }
}

/// `browserChooseAgentDownloadDirectory` dialog options.
pub fn choose_download_directory_options(default_path: Option<&str>) -> Value {
    let mut options = serde_json::Map::new();
    options.insert("properties".into(), json!(["openDirectory", "createDirectory"]));
    if let Some(path) = default_path {
        options.insert("defaultPath".into(), json!(path));
    }
    Value::Object(options)
}

/// The download opener's strings for the effective locale.
pub fn download_dialog_strings(locale: Locale) -> DownloadDialogStrings {
    let tree = match locale {
        Locale::Zh => browserZh::locale_tree(),
        Locale::En => browserEn::locale_tree(),
    };
    let downloads = &tree["downloads"];
    DownloadDialogStrings {
        open_dialog: downloads["openDialog"].clone(),
        blocked_dialog: downloads["blockedDialog"].clone(),
        open_failed_dialog: downloads["openFailedDialog"].clone(),
    }
}

// ---------------------------------------------------------------------------
// Registration.
// ---------------------------------------------------------------------------

fn handle(
    registry: &mut impl BrowserIpcRegistry,
    channel: &str,
    handler: impl Fn(&BrowserIpcEvent) -> Result<Value, String> + 'static,
) {
    registry.handle(channel, Box::new(handler));
}

fn on(
    registry: &mut impl BrowserIpcRegistry,
    channel: &str,
    handler: impl Fn(&BrowserIpcEvent) + 'static,
) {
    registry.on(channel, Box::new(handler));
}

/// One `ipcMain` registration of `registerBrowserIpc`, in source order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrowserIpcChannel {
    /// `IPC.<key>`.
    pub key: &'static str,
    /// The Electron channel string.
    pub channel: &'static str,
    pub kind: BrowserIpcKind,
    /// The `isMainRendererSender(event.sender)` gate, if the listener has one.
    pub main_sender_gate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserIpcKind {
    Handle,
    On,
}

/// The exact error string each gated handler throws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserIpcError {
    /// `<channel>: unknown sender`
    UnknownSender,
    /// `<channel>: invalid browser id`
    InvalidBrowserId,
    /// `<channel>: invalid payload`
    InvalidPayload,
    /// `<channel>: invalid request`
    InvalidRequest,
    /// `<channel>: invalid state`
    InvalidState,
    /// `<channel>: invalid browser ids`
    InvalidBrowserIds,
    Literal(&'static str),
}

impl BrowserIpcError {
    pub fn message(self, channel: &str) -> String {
        match self {
            Self::UnknownSender => unknown_sender_error(channel),
            Self::InvalidBrowserId => invalid_browser_id_error(channel),
            Self::InvalidPayload => invalid_payload_error(channel),
            Self::InvalidRequest => invalid_request_error(channel),
            Self::InvalidState => invalid_state_error(channel),
            Self::InvalidBrowserIds => invalid_browser_ids_error(channel),
            Self::Literal(text) => text.to_string(),
        }
    }
}

/// One registered channel of `registerBrowserIpc`, in TS source order.
pub struct BrowserIpcRegistration {
    pub channel: BrowserIpcChannel,
    /// The `handle`/`on` body as a function over the shared host; `None` for
    /// channels that delegate their sender check to a service.
    pub handler: fn(&BrowserIpcEvent, &mut dyn BrowserIpcDispatch),
}

impl BrowserIpcRegistration {
    pub fn invoke(&self, event: &BrowserIpcEvent, dispatch: &mut dyn BrowserIpcDispatch) -> Option<Result<Value, String>> {
        let mut outcome = None;
        (self.handler)(event, dispatch);
        outcome.take()
    }
}

/// Marker trait: the host plus the per-registration shared state the handler
/// closures capture (the local-pages policy, the session store slot and the
/// download watcher).
pub trait BrowserIpcDispatch: BrowserIpcHost {
    fn local_pages(&mut self) -> &mut LocalPagesPolicy;
    fn browser_sessions(&mut self) -> &mut Option<Rc<RefCell<BrowserSessionStore>>>;
    fn new_browser_sessions(&mut self) -> BrowserSessionStore;
    fn downloads_watcher(&mut self) -> &mut DownloadsWatcher;
}

/// The channel table of `registerBrowserIpc`, in TS source order.
pub const BROWSER_IPC_CHANNELS: &[BrowserIpcChannel] = &[
    BrowserIpcChannel { key: "browserGetSessions", channel: "kimi:browser-get-sessions", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserSaveSessions", channel: "kimi:browser-save-sessions", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserSuspend", channel: "kimi:browser-suspend", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserGetState", channel: "kimi:browser-get-state", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserTabCommand", channel: "kimi:browser-tab-command", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserClone", channel: "kimi:browser-clone", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserNavigate", channel: "kimi:browser-navigate", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserLocalPagesAllowed", channel: "kimi:browser-local-pages-allowed", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserOpenLocalFile", channel: "kimi:browser-open-local-file", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserBack", channel: "kimi:browser-back", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserForward", channel: "kimi:browser-forward", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserReload", channel: "kimi:browser-reload", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserFind", channel: "kimi:browser-find", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserStopFind", channel: "kimi:browser-stop-find", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserPrint", channel: "kimi:browser-print", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserSetFocusEmulation", channel: "kimi:browser-set-focus-emulation", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserZoom", channel: "kimi:browser-zoom", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserToggleDeviceMode", channel: "kimi:browser-toggle-device-mode", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserSetDeviceMode", channel: "kimi:browser-set-device-mode", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserSetOccluded", channel: "kimi:browser-set-occluded", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserCaptureScreenshot", channel: "kimi:browser-capture-screenshot", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserFocusChrome", channel: "kimi:browser-focus-chrome", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserGetPermissionRequests", channel: "kimi:browser-get-permission-requests", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserResolvePermissionRequest", channel: "kimi:browser-resolve-permission-request", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserGetPageDialogs", channel: "kimi:browser-get-page-dialogs", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserAnswerPageDialog", channel: "kimi:browser-answer-page-dialog", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserGetSites", channel: "kimi:browser-get-sites", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserGetSite", channel: "kimi:browser-get-site", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserSetSitePermission", channel: "kimi:browser-set-site-permission", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserSetSiteAutoplay", channel: "kimi:browser-set-site-autoplay", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserSetSiteSound", channel: "kimi:browser-set-site-sound", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserClearSiteData", channel: "kimi:browser-clear-site-data", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserGetSystemPermissionStates", channel: "kimi:browser-get-system-permission-states", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserOpenSystemPermissionSettings", channel: "kimi:browser-open-system-permission-settings", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserGetData", channel: "kimi:browser-get-data", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserUpdatePreferences", channel: "kimi:browser-update-preferences", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserChooseAgentDownloadDirectory", channel: "kimi:browser-choose-agent-download-directory", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserCheckDownloadsAccess", channel: "kimi:browser-check-downloads-access", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserClearHistory", channel: "kimi:browser-clear-history", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserClearDownloads", channel: "kimi:browser-clear-downloads", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserOpenDownload", channel: "kimi:browser-open-download", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserRemoveDownload", channel: "kimi:browser-remove-download", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserGetDownloads", channel: "kimi:browser-get-downloads", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserWatchDownloads", channel: "kimi:browser-watch-downloads", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserClearData", channel: "kimi:browser-clear-data", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserPickAnnotation", channel: "kimi:browser-pick-annotation", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserCancelAnnotationPick", channel: "kimi:browser-cancel-annotation-pick", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserCompleteAnnotationCapture", channel: "kimi:browser-complete-annotation-capture", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserCollectAnnotationAssets", channel: "kimi:browser-collect-annotation-assets", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserReadAnnotationAsset", channel: "kimi:browser-read-annotation-asset", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserReadReceipt", channel: "kimi:browser-read-receipt", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserDeleteReceipts", channel: "kimi:browser-delete-receipts", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserCopyReceipts", channel: "kimi:browser-copy-receipts", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserShowAnnotation", channel: "kimi:browser-show-annotation", kind: BrowserIpcKind::Handle, main_sender_gate: true },
    BrowserIpcChannel { key: "browserHideAnnotation", channel: "kimi:browser-hide-annotation", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserSetBounds", channel: "kimi:browser-set-bounds", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserControlReady", channel: "kimi:browser-control-ready", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserControlTakeover", channel: "kimi:browser-control-takeover", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserControlDownload", channel: "kimi:browser-control-download", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserSetControls", channel: "kimi:browser-set-controls", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserSetVisible", channel: "kimi:browser-set-visible", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserClose", channel: "kimi:browser-close", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserAutomationUiResponse", channel: "kimi:browser-automation-ui-response", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserOverlayOpen", channel: "kimi:browser-overlay-open", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserOverlayClose", channel: "kimi:browser-overlay-close", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserOverlayDialogOpen", channel: "kimi:browser-overlay-dialog-open", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserOverlayDialogClose", channel: "kimi:browser-overlay-dialog-close", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserOverlayDialogDismiss", channel: "kimi:browser-overlay-dialog-dismiss", kind: BrowserIpcKind::On, main_sender_gate: true },
    BrowserIpcChannel { key: "browserOverlayReady", channel: "kimi:browser-overlay-ready", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserOverlayRendered", channel: "kimi:browser-overlay-rendered", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserOverlayHidden", channel: "kimi:browser-overlay-hidden", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserOverlayActivate", channel: "kimi:browser-overlay-activate", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserOverlayFormAction", channel: "kimi:browser-overlay-form-action", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserOverlayDismiss", channel: "kimi:browser-overlay-dismiss", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserOverlayFocus", channel: "kimi:browser-overlay-focus", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserOverlayHostConfirmRequest", channel: "kimi:browser-overlay-host-confirm-request", kind: BrowserIpcKind::On, main_sender_gate: false },
    BrowserIpcChannel { key: "browserOverlayHostConfirmResult", channel: "kimi:browser-overlay-host-confirm-result", kind: BrowserIpcKind::On, main_sender_gate: true },
];

/// `BrowserSiteAutoplay` as the shared schema spells it.
pub fn site_autoplay_str(setting: BrowserSiteAutoplay) -> &'static str {
    match setting {
        BrowserSiteAutoplay::Default => "default",
        BrowserSiteAutoplay::Allow => "allow",
        BrowserSiteAutoplay::Block => "block",
    }
}

/// `BrowserSiteSound` as the shared schema spells it.
pub fn site_sound_str(setting: BrowserSiteSound) -> &'static str {
    match setting {
        BrowserSiteSound::Default => "default",
        BrowserSiteSound::On => "on",
        BrowserSiteSound::Muted => "muted",
    }
}

/// `registerBrowserIpc`: builds the local-pages policy, wires the session
/// store lazily and registers every channel in [`BROWSER_IPC_CHANNELS`] order
/// with the exact sender gates, payload validators and error messages.
///
/// `sessions` is the lazy `BrowserSessionStore` slot (`null` until the first
/// `browserGetSessions` / `browserSaveSessions`): `session_factory` creates it
/// from `join(app.getPath('userData'), 'browser-tabs.json')` and the store is
/// handed to `setBrowserPagePersistence`.
pub fn register_browser_ipc<H: BrowserIpcHost + 'static>(
    registry: &mut impl BrowserIpcRegistry,
    host: Rc<RefCell<H>>,
    sessions: Rc<RefCell<Option<Rc<RefCell<BrowserSessionStore>>>>>,
    session_factory: Rc<dyn Fn(&H) -> BrowserSessionStore>,
) {
    let policy = Rc::new(RefCell::new(LocalPagesPolicy::new(
        host.borrow().is_packaged(),
        host.borrow().env(UNSAFE_LOCAL_PAGES_ENV),
        &host.borrow().exec_path(),
        &host.borrow().platform(),
    )));
    host.borrow_mut().set_local_pages_extra_privileges(Rc::clone(&policy));
    host.borrow_mut().set_local_pages_policy(Rc::clone(&policy));

    let get_sessions = {
        let host = Rc::clone(&host);
        let sessions = Rc::clone(&sessions);
        let session_factory = Rc::clone(&session_factory);
        move || -> Rc<RefCell<BrowserSessionStore>> {
            if let Some(store) = sessions.borrow().clone() {
                return store;
            }
            let store = Rc::new(RefCell::new(session_factory(&host.borrow())));
            *sessions.borrow_mut() = Some(Rc::clone(&store));
            host.borrow_mut().set_browser_page_persistence(Rc::clone(&store));
            store
        }
    };

    let watcher = Rc::new(RefCell::new(DownloadsWatcher::default()));
    {
        let watcher = Rc::clone(&watcher);
        let host = Rc::clone(&host);
        let weak_host = Rc::downgrade(&host);
        host.borrow_mut().on_browser_downloads_changed(Box::new(move || {
            if watcher.borrow().on_changed() {
                // Re-borrow per call so registering the callback does not keep the host borrowed.
                if let Some(host) = weak_host.upgrade() {
                    let items = host.borrow_mut().get_browser_download_items();
                    host.borrow_mut().send_to_renderer(BROWSERDOWNLOADS, items);
                }
            }
        }));
    }

    // -- session and tab state ------------------------------------------------

    {
        let host = Rc::clone(&host);
        let get_sessions = get_sessions.clone();
        handle(registry, BROWSERGETSESSIONS, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-get-sessions"));
            }
            let sessions = get_sessions().borrow().get_sessions();
            Ok::<_, String>(sessions_to_value(&sessions))
        });
    }
    {
        let host = Rc::clone(&host);
        let get_sessions = get_sessions.clone();
        handle(registry, BROWSERSAVESESSIONS, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-save-sessions"));
            }
            let sessions = as_browser_panel_sessions(event.payload())
                .ok_or_else(|| invalid_state_error("browser-save-sessions"))?;
            get_sessions().borrow_mut().save_sessions(sessions);
            Ok(Value::Null)
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSERSUSPEND, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return;
            }
            if let Some(id) = as_browser_id(event.payload()) {
                host.borrow_mut().suspend_browser(&id);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERGETSTATE, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-get-state"));
            }
            let id = as_browser_id(event.payload())
                .ok_or_else(|| invalid_browser_id_error("browser-get-state"))?;
            host.borrow_mut().restore_browser(&id)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERTABCOMMAND, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-tab-command"));
            }
            let request = as_browser_tab_command(event.payload())
                .ok_or_else(|| invalid_request_error("browser-tab-command"))?;
            host.borrow_mut().browser_tab_command(&request)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERCLONE, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-clone"));
            }
            let request = parse_browser_clone_request(event.payload())
                .ok_or_else(|| invalid_browser_ids_error("browser-clone"))?;
            host.borrow_mut().clone_browser(&request.source_id, &request.target_id)
        });
    }

    // -- navigation ----------------------------------------------------------

    {
        let host = Rc::clone(&host);
        let policy = Rc::clone(&policy);
        handle(registry, BROWSERNAVIGATE, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-navigate"));
            }
            let request = parse_browser_navigate_request(event.payload())
                .ok_or_else(|| invalid_payload_error("browser-navigate"))?;
            let outcome = route_browser_navigate(&mut *host.borrow_mut(), &request);
            match outcome {
                NavigateOutcome::OpenLocalFile { browser_id, address } => {
                    host.borrow_mut().open_browser_local_file(&browser_id, &address)
                }
                NavigateOutcome::LocalFile { browser_id, address, generation, tab_generation } => {
                    let mut policy = policy.borrow_mut();
                    navigate_local_file(&mut *host.borrow_mut(), &mut policy, &browser_id, &address, generation, tab_generation)
                }
                NavigateOutcome::Navigate { browser_id, address } => {
                    host.borrow_mut().navigate_browser(&browser_id, &address, false)
                }
            }
        });
    }
    {
        let host = Rc::clone(&host);
        let policy = Rc::clone(&policy);
        handle(registry, BROWSERLOCALPAGESALLOWED, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-local-pages-allowed"));
            }
            Ok(Value::Bool(policy.borrow_mut().allowed()))
        });
    }
    {
        let host = Rc::clone(&host);
        let policy = Rc::clone(&policy);
        handle(registry, BROWSEROPENLOCALFILE, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-open-local-file"));
            }
            let request = parse_browser_navigate_request(event.payload())
                .ok_or_else(|| invalid_payload_error("browser-open-local-file"))?;
            let resolved = resolve_local_html_file_url(&request.address, request.url_suffix.as_deref().unwrap_or(""));
            let mut policy = policy.borrow_mut();
            match open_local_file(&mut *host.borrow_mut(), &mut policy, &request, resolved)? {
                OpenLocalFileOutcome::Opened | OpenLocalFileOutcome::Stale | OpenLocalFileOutcome::ClosedAfterOpen => Ok(Value::Null),
                OpenLocalFileOutcome::Failed(failure) => Err(open_local_file_error(&failure)),
            }
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERBACK, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-back"));
            }
            let id = as_browser_id(event.payload())
                .ok_or_else(|| invalid_browser_id_error("browser-back"))?;
            host.borrow_mut().take_over_browser(&id);
            host.borrow_mut().browser_go_back(&id)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERFORWARD, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-forward"));
            }
            let id = as_browser_id(event.payload())
                .ok_or_else(|| invalid_browser_id_error("browser-forward"))?;
            host.borrow_mut().take_over_browser(&id);
            host.borrow_mut().browser_go_forward(&id)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERRELOAD, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-reload"));
            }
            let id = as_browser_id(event.payload())
                .ok_or_else(|| invalid_browser_id_error("browser-reload"))?;
            host.borrow_mut().take_over_browser(&id);
            host.borrow_mut().browser_reload(&id)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERFIND, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-find"));
            }
            let request = parse_browser_find_request(event.payload())
                .ok_or_else(|| invalid_payload_error("browser-find"))?;
            host.borrow_mut().take_over_browser(&request.browser_id);
            host.borrow_mut().browser_find(&request.browser_id, &request.text, request.forward, request.find_next);
            Ok(Value::Null)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERSTOPFIND, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-stop-find"));
            }
            let id = as_browser_id(event.payload())
                .ok_or_else(|| invalid_browser_id_error("browser-stop-find"))?;
            host.borrow_mut().browser_stop_find(&id);
            Ok(Value::Null)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERPRINT, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-print"));
            }
            let id = as_browser_id(event.payload())
                .ok_or_else(|| invalid_browser_id_error("browser-print"))?;
            host.borrow_mut().take_over_browser(&id);
            host.borrow_mut().browser_print(&id)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERSETFOCUSEMULATION, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Unknown browser focus sender".to_string());
            }
            let request = parse_browser_focus_emulation_request(event.payload())
                .ok_or_else(|| "Invalid focus emulation request".to_string())?;
            host.borrow_mut().take_over_browser(&request.browser_id);
            host.borrow_mut().update_browser_focus_emulation(&request.browser_id, request.enabled)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERZOOM, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-zoom"));
            }
            let request = parse_browser_zoom_request(event.payload())
                .ok_or_else(|| invalid_payload_error("browser-zoom"))?;
            host.borrow_mut().take_over_browser(&request.browser_id);
            host.borrow_mut().browser_zoom(&request.browser_id, &request.action)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERTOGGLEDEVICEMODE, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-toggle-device-mode"));
            }
            let id = as_browser_id(event.payload())
                .ok_or_else(|| invalid_browser_id_error("browser-toggle-device-mode"))?;
            host.borrow_mut().take_over_browser(&id);
            host.borrow_mut().toggle_browser_device_mode(&id)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERSETDEVICEMODE, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-set-device-mode"));
            }
            let update = as_browser_device_mode_update(event.payload())
                .ok_or_else(|| invalid_payload_error("browser-set-device-mode"))?;
            let browser_id = update.get("browserId").and_then(Value::as_str).unwrap_or_default().to_string();
            let request = update.get("request").cloned().unwrap_or(Value::Null);
            host.borrow_mut().take_over_browser(&browser_id);
            host.borrow_mut().update_browser_device_mode(&browser_id, &request)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERSETOCCLUDED, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-set-occluded"));
            }
            let request = parse_browser_occlusion_request(event.payload())
                .ok_or_else(|| invalid_request_error("browser-set-occluded"))?;
            host.borrow_mut().set_browser_occluded(&request.browser_id, request.occluded);
            Ok(Value::Null)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERCAPTURESCREENSHOT, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-capture-screenshot"));
            }
            let id = as_browser_id(event.payload())
                .ok_or_else(|| invalid_browser_id_error("browser-capture-screenshot"))?;
            host.borrow_mut().take_over_browser(&id);
            host.borrow_mut().capture_browser_screenshot(&id)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERFOCUSCHROME, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Unknown browser focus sender".to_string());
            }
            if let Some(window) = host.borrow().main_window() {
                if window.focused && !window.destroyed {
                    host.borrow_mut().focus_main_window_contents();
                }
            }
            Ok(Value::Null)
        });
    }

    // -- permissions, dialogs and sites ---------------------------------------

    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERGETPERMISSIONREQUESTS, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Unknown browser permission sender".to_string());
            }
            Ok(host.borrow_mut().get_browser_permission_requests())
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERRESOLVEPERMISSIONREQUEST, move |event| {
            let sender_ok = is_main_sender(&*host.borrow(), &event.sender_id);
            if !sender_ok || as_browser_permission_decision(event.payload()).is_none() {
                return Err("Invalid browser permission decision".to_string());
            }
            Ok(Value::Bool(host.borrow_mut().resolve_browser_permission_request(event.payload())))
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERGETPAGEDIALOGS, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Unknown browser dialog sender".to_string());
            }
            Ok(host.borrow_mut().list_browser_dialogs())
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERANSWERPAGEDIALOG, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Invalid browser dialog answer".to_string());
            }
            let answer = parse_browser_page_dialog_answer(event.payload())
                .ok_or_else(|| "Invalid browser dialog answer".to_string())?;
            let mut response = serde_json::Map::new();
            response.insert("accept".into(), json!(answer.accept));
            if let Some(text) = answer.text {
                response.insert("text".into(), json!(text));
            }
            Ok(Value::Bool(
                host.borrow_mut().respond_browser_dialog(&answer.dialog_id, Value::Object(response), "user") == "answered",
            ))
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERGETSITES, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Unknown site settings sender".to_string());
            }
            Ok(host.borrow_mut().get_browser_sites())
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERGETSITE, move |event| {
            let origin = browser_site_origin(event.payload());
            if !is_main_sender(&*host.borrow(), &event.sender_id) || origin.is_none() {
                return Err("Invalid site".to_string());
            }
            Ok(host.borrow_mut().get_browser_site(origin.as_deref().unwrap_or_default()))
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERSETSITEPERMISSION, move |event| {
            let update = as_browser_site_permission_update(event.payload());
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Invalid site permission".to_string());
            }
            let Some(update) = update else {
                return Err("Invalid site permission".to_string());
            };
            Ok(host.borrow_mut().update_browser_site_permission(&update.origin, update.permission.as_str(), update.setting.as_str()))
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERSETSITEAUTOPLAY, move |event| {
            let update = as_browser_site_autoplay_update(event.payload());
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Invalid site autoplay setting".to_string());
            }
            let Some(update) = update else {
                return Err("Invalid site autoplay setting".to_string());
            };
            let site = host.borrow_mut().update_browser_site_autoplay(&update.origin, site_autoplay_str(update.setting));
            host.borrow_mut().apply_browser_autoplay_policy();
            Ok(site)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERSETSITESOUND, move |event| {
            let update = as_browser_site_sound_update(event.payload());
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Invalid site sound setting".to_string());
            }
            let Some(update) = update else {
                return Err("Invalid site sound setting".to_string());
            };
            let site = host.borrow_mut().update_browser_site_sound(&update.origin, site_sound_str(update.setting));
            host.borrow_mut().apply_browser_sound();
            Ok(site)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERCLEARSITEDATA, move |event| {
            let origin = browser_site_origin(event.payload());
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Invalid site".to_string());
            }
            let Some(origin) = origin else {
                return Err("Invalid site".to_string());
            };
            let ids = host.borrow().browser_ids_for_site(&origin);
            for browser_id in ids {
                host.borrow_mut().take_over_browser(&browser_id);
            }
            host.borrow_mut().clear_browser_site_data(&origin)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERGETSYSTEMPERMISSIONSTATES, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Unknown system permission sender".to_string());
            }
            Ok(host.borrow_mut().get_browser_system_permission_denials())
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSEROPENSYSTEMPERMISSIONSETTINGS, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) || !is_browser_site_permission(event.payload()) {
                return Err("Invalid system permission settings request".to_string());
            }
            host.borrow_mut().open_browser_system_permission_settings(event.payload().as_str().unwrap_or_default());
            Ok(Value::Null)
        });
    }

    // -- data, preferences and downloads -------------------------------------

    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERGETDATA, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-get-data"));
            }
            Ok(host.borrow_mut().get_browser_data())
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERUPDATEPREFERENCES, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-update-preferences"));
            }
            let raw = event.payload().clone();
            if !is_browser_preferences_patch(&raw) {
                return Err(invalid_payload_error("browser-update-preferences"));
            }
            let next = host.borrow_mut().update_browser_preferences(&raw);
            for effect in preferences_effects(&raw) {
                match effect {
                    PreferencesEffect::SetAgentControl => {
                        let enabled = next["preferences"]["agentControl"].as_bool().unwrap_or(false);
                        host.borrow_mut().set_browser_agent_control(enabled);
                    }
                    PreferencesEffect::SetSubagentControl => {
                        let enabled = next["preferences"]["subagentControl"].as_bool().unwrap_or(false);
                        host.borrow_mut().set_browser_subagent_control(enabled);
                    }
                    PreferencesEffect::TakeOverAllAndApplyDefaultZoom => {
                        let factor = next["preferences"]["defaultZoomFactor"].as_f64().unwrap_or(1.0);
                        host.borrow_mut().take_over_all_browsers();
                        host.borrow_mut().apply_default_browser_zoom(factor);
                    }
                    PreferencesEffect::ApplyUserAgent => host.borrow_mut().apply_browser_user_agent_preference(),
                    PreferencesEffect::ApplyAutoplay => host.borrow_mut().apply_browser_autoplay_policy(),
                    PreferencesEffect::TrackAutoplayChanged => {
                        let value = next["preferences"]["autoplay"].clone();
                        host.borrow_mut().track_desktop_event(
                            "settings_changed",
                            json!({ "key": "browser-autoplay", "value": value, "source_panel": "settings" }),
                        );
                    }
                    PreferencesEffect::ApplySound => host.borrow_mut().apply_browser_sound(),
                    PreferencesEffect::TrackSoundChanged => {
                        let value = next["preferences"]["sound"].clone();
                        host.borrow_mut().track_desktop_event(
                            "settings_changed",
                            json!({ "key": "browser-sound", "value": value, "source_panel": "settings" }),
                        );
                    }
                }
            }
            Ok(next)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERCHOOSEAGENTDOWNLOADDIRECTORY, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-choose-agent-download-directory"));
            }
            let default_path = host.borrow_mut().get_browser_data()["agentDownloads"]["path"].as_str().map(str::to_string);
            let options = choose_download_directory_options(default_path.as_deref());
            let window = host.borrow().main_window();
            let parent = window.map(|window| !window.destroyed).unwrap_or(false);
            let result = host.borrow_mut().show_open_dialog(&options, parent);
            match choose_agent_download_directory(&result) {
                AgentDownloadChoice::Keep => Ok(host.borrow_mut().get_browser_data()),
                AgentDownloadChoice::Set(directory) => Ok(host.borrow_mut().set_browser_agent_download_directory(&directory)),
            }
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERCHECKDOWNLOADSACCESS, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-check-downloads-access"));
            }
            Ok(host.borrow_mut().check_browser_downloads_access())
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERCLEARHISTORY, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-clear-history"));
            }
            host.borrow_mut().forget_browser_site_visits();
            Ok(host.borrow_mut().clear_browser_history())
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERCLEARDOWNLOADS, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-clear-downloads"));
            }
            Ok(host.borrow_mut().clear_browser_downloads())
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSEROPENDOWNLOAD, move |event| {
            let request = if is_main_sender(&*host.borrow(), &event.sender_id) {
                as_browser_download_action(event.payload())
            } else {
                None
            };
            let request = request.ok_or_else(|| invalid_request_error("browser-open-download"))?;
            match route_browser_download_action(&request) {
                DownloadRoute::Retry { id } => Ok(host.borrow_mut().retry_browser_view_download(&id)),
                DownloadRoute::Control { id, action } => Ok(host.borrow_mut().control_browser_download(&id, &action)),
                DownloadRoute::Open { id, action } => {
                    let locale = if host.borrow().is_zh_locale() { Locale::Zh } else { Locale::En };
                    let strings = download_dialog_strings(locale);
                    Ok(host.borrow_mut().open_browser_download(&id, &action, strings))
                }
            }
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERREMOVEDOWNLOAD, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) || !is_browser_download_id(event.payload()) {
                return Err(invalid_request_error("browser-remove-download"));
            }
            Ok(host.borrow_mut().remove_browser_download(event.payload().as_str().unwrap_or_default()))
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERGETDOWNLOADS, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-get-downloads"));
            }
            Ok(host.borrow_mut().read_browser_downloads())
        });
    }
    {
        let host = Rc::clone(&host);
        let watcher = Rc::clone(&watcher);
        on(registry, BROWSERWATCHDOWNLOADS, move |event| {
            let watch = event.payload().clone();
            if !is_main_sender(&*host.borrow(), &event.sender_id) || !is_browser_downloads_watch(&watch) {
                return;
            }
            let watch = watch.as_bool().unwrap_or(false);
            if !watcher.borrow_mut().watch(watch, &event.sender_id) {
                return;
            }
            let contents_id = event.sender_id.clone();
            let reset_state = Rc::clone(&watcher);
            let reset = Rc::new(move || reset_state.borrow_mut().reset(&contents_id));
            if let Some(contents) = host.borrow_mut().downloads_watcher_contents(&event.sender_id) {
                let start_listener = Rc::clone(&reset);
                contents.on_did_start_loading(Box::new(move || start_listener()));
                let destroyed_listener = Rc::clone(&reset);
                contents.on_destroyed(Box::new(move || destroyed_listener()));
            }
        });
    }

    // -- data clearing and annotations ---------------------------------------

    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERCLEARDATA, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err(unknown_sender_error("browser-clear-data"));
            }
            let id = as_browser_id(event.payload())
                .ok_or_else(|| invalid_browser_id_error("browser-clear-data"))?;
            host.borrow_mut().take_over_all_browsers();
            host.borrow_mut().clear_browser_data(&id)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERPICKANNOTATION, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Unknown annotation sender".to_string());
            }
            let request = as_browser_annotation_pick_request(event.payload())
                .ok_or_else(|| "Invalid annotation request".to_string())?;
            host.borrow_mut().take_over_browser(&request.browser_id);
            Ok(host.borrow_mut().pick_browser_annotation(&request.browser_id, &request.options))
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSERCANCELANNOTATIONPICK, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return;
            }
            if let Some(id) = as_browser_id(event.payload()) {
                host.borrow_mut().cancel_browser_annotation_pick(&id);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERCOMPLETEANNOTATIONCAPTURE, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Unknown annotation sender".to_string());
            }
            let raw = parse_annotation_completion(event.payload())
                .ok_or_else(|| "Invalid annotation completion request".to_string())?;
            Ok(host.borrow_mut().complete_browser_annotation_capture(&raw.id, &raw.action))
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERCOLLECTANNOTATIONASSETS, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Unknown annotation sender".to_string());
            }
            let retained = parse_annotation_retained_assets(event.payload())
                .ok_or_else(|| "Invalid annotation collection request".to_string())?;
            host.borrow_mut().collect_browser_annotation_assets(&retained);
            Ok(Value::Null)
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERREADANNOTATIONASSET, move |event| {
            let payload = event.payload().clone();
            let valid = payload.as_str().map(annotation_validators::reference_id).unwrap_or(false);
            if !is_main_sender(&*host.borrow(), &event.sender_id) || !valid {
                return Err("Invalid annotation asset request".to_string());
            }
            Ok(host.borrow_mut().read_browser_annotation_asset(payload.as_str().unwrap_or_default()))
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERREADRECEIPT, move |event| {
            let request = if is_main_sender(&*host.borrow(), &event.sender_id) {
                parse_browser_receipt_read_request(event.payload())
            } else {
                None
            };
            let request = request.ok_or_else(|| "Invalid receipt request".to_string())?;
            Ok(host.borrow_mut().read_browser_receipt(&request.session_id, &request.receipt_id))
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERDELETERECEIPTS, move |event| {
            let payload = event.payload().clone();
            let valid = payload.as_str().map(is_receipt_session_id_text).unwrap_or(false);
            if !is_main_sender(&*host.borrow(), &event.sender_id) || !valid {
                return Err("Invalid receipt request".to_string());
            }
            Ok(host.borrow_mut().delete_browser_receipts(payload.as_str().unwrap_or_default()))
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERCOPYRECEIPTS, move |event| {
            let request = if is_main_sender(&*host.borrow(), &event.sender_id) {
                parse_browser_receipt_copy_request(event.payload())
            } else {
                None
            };
            let request = request.ok_or_else(|| "Invalid receipt request".to_string())?;
            Ok(host.borrow_mut().copy_browser_receipts(&request.source_id, &request.target_id))
        });
    }
    {
        let host = Rc::clone(&host);
        handle(registry, BROWSERSHOWANNOTATION, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return Err("Unknown annotation sender".to_string());
            }
            let raw = parse_annotation_marker(event.payload())
                .ok_or_else(|| "Invalid annotation marker request".to_string())?;
            Ok(host.borrow_mut().show_browser_annotation(&raw.id, raw.ordinal, raw.locate))
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSERHIDEANNOTATION, move |event| {
            let payload = event.payload().clone();
            let valid = payload.as_str().map(annotation_validators::reference_id).unwrap_or(false);
            if !is_main_sender(&*host.borrow(), &event.sender_id) || !valid {
                return;
            }
            host.borrow_mut().hide_browser_annotation(payload.as_str().unwrap_or_default());
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSERSETBOUNDS, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return;
            }
            if let Some(request) = parse_browser_bounds_request(event.payload()) {
                host.borrow_mut().set_browser_bounds(&request.browser_id, &request.bounds);
            }
        });
    }

    // -- browser control -----------------------------------------------------

    {
        let host = Rc::clone(&host);
        on(registry, BROWSERCONTROLREADY, move |event| host.borrow_mut().mark_browser_control_ready(&event.sender_id));
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSERCONTROLTAKEOVER, move |event| {
            let payload = event.payload().clone();
            host.borrow_mut().handle_browser_control_takeover(&event.sender_id, &payload);
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSERCONTROLDOWNLOAD, move |event| {
            let payload = event.payload().clone();
            host.borrow_mut().handle_browser_control_download(&event.sender_id, &payload);
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSERSETCONTROLS, move |event| {
            let payload = event.payload().clone();
            if is_main_sender(&*host.borrow(), &event.sender_id) && is_browser_control_config(&payload) {
                host.borrow_mut().set_browser_controls(&payload);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSERSETVISIBLE, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return;
            }
            if let Some(request) = parse_browser_visibility_request(event.payload()) {
                host.borrow_mut().set_browser_visible(&request.browser_id, request.visible);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSERCLOSE, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return;
            }
            let Some(id) = as_browser_id(event.payload()) else {
                return;
            };
            host.borrow_mut().take_over_closed_browser(&id);
            host.borrow_mut().close_browser(&id);
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSERAUTOMATIONUIRESPONSE, move |event| {
            let payload = event.payload().clone();
            host.borrow_mut().handle_browser_ui_response(&event.sender_id, &payload);
        });
    }

    // -- overlay -------------------------------------------------------------

    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYOPEN, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return;
            }
            if let Some(request) = as_browser_overlay_menu_request(event.payload()) {
                host.borrow_mut().open_browser_overlay_menu(&request);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYCLOSE, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return;
            }
            if let Some(id) = as_browser_overlay_menu_id(event.payload()) {
                host.borrow_mut().close_browser_overlay_menu(&id);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYDIALOGOPEN, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return;
            }
            if let Some(request) = as_browser_overlay_dialog_request(event.payload()) {
                host.borrow_mut().open_browser_overlay_dialog(&request);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYDIALOGCLOSE, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return;
            }
            if let Some(id) = parse_browser_overlay_dialog_id(event.payload()) {
                host.borrow_mut().close_browser_overlay_dialog(&id, "programmatic");
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYDIALOGDISMISS, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return;
            }
            if let Some(id) = parse_browser_overlay_dialog_id(event.payload()) {
                host.borrow_mut().request_browser_overlay_dialog_dismiss(&id);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYREADY, move |event| {
            if host.borrow().is_browser_overlay_sender(&event.sender_id) {
                host.borrow_mut().mark_browser_overlay_ready(&event.sender_id);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYRENDERED, move |event| {
            if !host.borrow().is_browser_overlay_sender(&event.sender_id) {
                return;
            }
            if let Some(rendered) = as_browser_overlay_rendered(event.payload()) {
                host.borrow_mut().show_browser_overlay_rendered(&event.sender_id, &rendered);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYHIDDEN, move |event| {
            if !host.borrow().is_browser_overlay_sender(&event.sender_id) {
                return;
            }
            if let Some(hidden) = as_browser_overlay_visibility_request(event.payload()) {
                host.borrow_mut().mark_browser_overlay_hidden(&event.sender_id, &hidden);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYACTIVATE, move |event| {
            if !host.borrow().is_browser_overlay_sender(&event.sender_id) {
                return;
            }
            if let Some(request) = as_browser_overlay_activate_request(event.payload()) {
                host.borrow_mut().activate_browser_overlay_item(&event.sender_id, &request);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYFORMACTION, move |event| {
            if !host.borrow().is_browser_overlay_sender(&event.sender_id) {
                return;
            }
            if let Some(action) = parse_browser_overlay_form_action(event.payload()) {
                host.borrow_mut().submit_browser_overlay_form(&event.sender_id, &action);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYDISMISS, move |event| {
            if !host.borrow().is_browser_overlay_sender(&event.sender_id) {
                return;
            }
            if let Some(request) = as_browser_overlay_dismiss_request(event.payload()) {
                host.borrow_mut().dismiss_browser_overlay(&event.sender_id, &request);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYFOCUS, move |event| {
            if host.borrow().is_browser_overlay_sender(&event.sender_id) {
                host.borrow_mut().focus_browser_overlay(&event.sender_id);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYHOSTCONFIRMREQUEST, move |event| {
            if !host.borrow().is_browser_overlay_sender(&event.sender_id) {
                return;
            }
            if let Some(request) = as_browser_overlay_visibility_request(event.payload()) {
                let request_id = request.get("requestId").and_then(Value::as_f64).unwrap_or(0.0);
                host.borrow_mut().request_browser_overlay_host_confirm(&event.sender_id, request_id);
            }
        });
    }
    {
        let host = Rc::clone(&host);
        on(registry, BROWSEROVERLAYHOSTCONFIRMRESULT, move |event| {
            if !is_main_sender(&*host.borrow(), &event.sender_id) {
                return;
            }
            if let Some(result) = as_browser_overlay_host_confirm_result(event.payload()) {
                host.borrow_mut().resolve_browser_overlay_host_confirm(&result);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn validates_browser_payloads() {
        assert!(is_browser_tab_command(&json!({ "browserId": "b1", "action": "copy-url" })));
        assert!(is_browser_tab_command(&json!({ "browserId": "b1", "action": "mute" })));
        assert!(!is_browser_tab_command(&json!({ "browserId": "b1", "action": "rename" })));
        assert!(!is_browser_tab_command(&json!({ "browserId": "b1", "action": "mute", "extra": 1 })));
        assert!(!is_browser_tab_command(&json!({ "browserId": "", "action": "mute" })));

        let find = parse_browser_find_request(&json!({ "browserId": "b1", "text": "needle", "forward": true, "findNext": false })).unwrap();
        assert_eq!(find.text, "needle");
        assert!(find.forward);
        assert!(!find.find_next);
        assert!(parse_browser_find_request(&json!({ "browserId": "b1", "text": "x", "forward": true })).is_none());
        let too_long = "x".repeat(4097);
        assert!(parse_browser_find_request(&json!({ "browserId": "b1", "text": too_long, "forward": true, "findNext": true })).is_none());
    }

    #[core::prelude::v1::test]
    fn validates_navigation_clone_and_tab_requests() {
        let request = parse_browser_navigate_request(&json!({ "browserId": "b1", "address": " https://a.test " })).unwrap();
        assert_eq!(request.address, " https://a.test ");
        assert!(parse_browser_navigate_request(&json!({ "browserId": "b1", "address": "   " })).is_none());
        assert!(parse_browser_navigate_request(&json!({ "browserId": "b1", "address": "" })).is_none());
        let long_suffix = "y".repeat(4097);
        assert!(parse_browser_navigate_request(&json!({ "browserId": "b1", "address": "x", "urlSuffix": long_suffix })).is_none());
        assert_eq!(
            parse_browser_navigate_request(&json!({ "browserId": "b1", "address": "x", "urlSuffix": "?a=1" })).unwrap().url_suffix.as_deref(),
            Some("?a=1")
        );

        assert!(parse_browser_clone_request(&json!({ "sourceId": "a", "targetId": "b" })).is_some());
        assert!(parse_browser_clone_request(&json!({ "sourceId": "a", "targetId": "a" })).is_none());
        assert!(parse_browser_clone_request(&json!({ "sourceId": "a" })).is_none());

        assert_eq!(parse_browser_zoom_request(&json!({ "browserId": "b1", "action": "in" })).unwrap().action, "in");
        assert!(parse_browser_zoom_request(&json!({ "browserId": "b1", "action": "up" })).is_none());
        assert!(parse_browser_focus_emulation_request(&json!({ "browserId": "b1", "enabled": true })).unwrap().enabled);
        assert!(!parse_browser_visibility_request(&json!({ "browserId": "b1", "visible": false })).unwrap().visible);
        assert!(parse_browser_occlusion_request(&json!({ "browserId": "b1", "occluded": true })).unwrap().occluded);
        assert_eq!(as_browser_id(&json!("b1")), Some("b1".to_string()));
        assert_eq!(as_browser_id(&json!("bad id")), None);
        assert!(is_local_file_url("file:///tmp/a.html"));
        assert!(!is_local_file_url("https://a.test"));
        assert!(!is_local_file_url("not a url"));
    }

    #[core::prelude::v1::test]
    fn validates_bounds_downloads_and_preferences() {
        let bounds = parse_browser_bounds_request(&json!({ "browserId": "b1", "bounds": { "x": 1.4, "y": 0, "width": 10, "height": 20 } })).unwrap();
        assert_eq!(bounds.bounds, BrowserBounds { x: 1.0, y: 0.0, width: 10.0, height: 20.0 });
        assert!(parse_browser_bounds_request(&json!({ "browserId": "b1", "bounds": { "x": -1, "y": 0, "width": 10, "height": 20 } })).is_none());

        assert_eq!(
            as_browser_download_action(&json!({ "id": "d1", "action": "retry" })),
            Some(BrowserDownloadAction { id: "d1".into(), action: "retry".into() })
        );
        assert!(as_browser_download_action(&json!({ "id": "", "action": "open" })).is_none());
        assert!(as_browser_download_action(&json!({ "id": "d1", "action": "erase" })).is_none());
        assert!(is_browser_download_id(&json!("x")));
        assert!(!is_browser_download_id(&json!(1)));
        assert!(is_browser_downloads_watch(&json!(true)));
        assert!(!is_browser_downloads_watch(&json!("yes")));

        assert!(is_browser_preferences_patch(&json!({ "agentControl": true, "sound": "muted", "agentDownloadDirectory": null })));
        assert!(is_browser_preferences_patch(&json!({})));
        assert!(!is_browser_preferences_patch(&json!({ "unknown": true })));
        assert!(!is_browser_preferences_patch(&json!({ "defaultZoomFactor": 2.5 })));
        assert!(is_browser_preferences_patch(&json!({ "defaultZoomFactor": 0.5 })));
        assert!(!is_browser_preferences_patch(&json!({ "autoplay": "maybe" })));
        assert!(!is_browser_preferences_patch(&json!({ "customUserAgent": "bad\nagent" })));
        assert!(is_browser_preferences_patch(&json!({ "customUserAgent": null })));
        assert!(!is_browser_preferences_patch(&json!({ "agentDownloadLimitBytes": 1.5 })));
        assert!(is_browser_preferences_patch(&json!({ "agentDownloadLimitBytes": 1024 })));
        assert!(is_browser_preferences_patch(&json!({ "agentDownloadLimitBytes": null })));
    }

    #[core::prelude::v1::test]
    fn maps_preference_patch_to_effects_in_order() {
        assert_eq!(preferences_effects(&json!({})), Vec::new());
        assert_eq!(
            preferences_effects(&json!({
                "sound": "on", "autoplay": "allow", "customUserAgent": null,
                "defaultZoomFactor": 1.0, "subagentControl": false, "agentControl": true
            })),
            vec![
                PreferencesEffect::SetAgentControl,
                PreferencesEffect::SetSubagentControl,
                PreferencesEffect::TakeOverAllAndApplyDefaultZoom,
                PreferencesEffect::ApplyUserAgent,
                PreferencesEffect::ApplyAutoplay,
                PreferencesEffect::TrackAutoplayChanged,
                PreferencesEffect::ApplySound,
                PreferencesEffect::TrackSoundChanged,
            ]
        );
    }

    #[core::prelude::v1::test]
    fn routes_downloads_and_directory_choices() {
        assert_eq!(
            route_browser_download_action(&BrowserDownloadAction { id: "d".into(), action: "retry".into() }),
            DownloadRoute::Retry { id: "d".into() }
        );
        assert_eq!(
            route_browser_download_action(&BrowserDownloadAction { id: "d".into(), action: "pause".into() }),
            DownloadRoute::Control { id: "d".into(), action: "pause".into() }
        );
        assert_eq!(
            route_browser_download_action(&BrowserDownloadAction { id: "d".into(), action: "show".into() }),
            DownloadRoute::Open { id: "d".into(), action: "show".into() }
        );
        assert_eq!(
            choose_agent_download_directory(&BrowserOpenDialogResult { canceled: false, file_paths: vec!["/tmp/x".into()] }),
            AgentDownloadChoice::Set("/tmp/x".into())
        );
        assert_eq!(
            choose_agent_download_directory(&BrowserOpenDialogResult { canceled: true, file_paths: vec!["/tmp/x".into()] }),
            AgentDownloadChoice::Keep
        );
        assert_eq!(
            choose_agent_download_directory(&BrowserOpenDialogResult { canceled: false, file_paths: vec![] }),
            AgentDownloadChoice::Keep
        );
        assert_eq!(
            choose_agent_download_directory(&BrowserOpenDialogResult { canceled: false, file_paths: vec!["x".repeat(4097)] }),
            AgentDownloadChoice::Keep
        );
        assert_eq!(
            choose_download_directory_options(Some("/d")),
            json!({ "properties": ["openDirectory", "createDirectory"], "defaultPath": "/d" })
        );
        assert_eq!(choose_download_directory_options(None), json!({ "properties": ["openDirectory", "createDirectory"] }));
    }

    #[core::prelude::v1::test]
    fn watcher_keeps_one_owner_and_resets_with_it() {
        let mut watcher = DownloadsWatcher::default();
        assert!(watcher.watch(true, "sender-a"));
        assert!(watcher.watched);
        assert_eq!(watcher.watcher_id.as_deref(), Some("sender-a"));
        assert!(!watcher.watch(true, "sender-a"));
        assert!(watcher.watch(true, "sender-b"));
        assert_eq!(watcher.watcher_id.as_deref(), Some("sender-b"));
        watcher.reset("sender-a");
        assert!(watcher.on_changed());
        watcher.reset("sender-b");
        assert!(!watcher.on_changed());
        assert_eq!(watcher.watcher_id, None);
        assert!(watcher.watch(true, "sender-a"));
        assert!(!watcher.watch(false, "sender-a"));
        assert!(!watcher.watched);
    }

    #[core::prelude::v1::test]
    fn local_pages_policy_caches_and_clears_privileges() {
        let mut packaged_fuse = LocalPagesPolicy::new(true, None, "/bin/app", "linux");
        packaged_fuse.fuse_disabled = Some(true);
        assert!(packaged_fuse.allowed());
        assert!(!packaged_fuse.extra_privileges());
        assert_eq!(packaged_fuse.decision, Some(LocalPagesDecision::FuseDisabled));

        let mut denied = LocalPagesPolicy::new(true, None, "/bin/app", "linux");
        denied.fuse_disabled = Some(false);
        assert!(!denied.allowed());
        assert!(denied.extra_privileges());
        assert_eq!(denied.decision, Some(LocalPagesDecision::Denied));

        let mut unsafe_env = LocalPagesPolicy::new(false, Some("1".into()), "/bin/app", "linux");
        assert!(unsafe_env.allowed());
        assert_eq!(unsafe_env.warnings.len(), 1);
        assert!(unsafe_env.warnings[0].contains("KIMI_DESKTOP_UNSAFE_LOCAL_PAGES=1"));
    }

    #[core::prelude::v1::test]
    fn parses_dialog_and_receipt_payloads() {
        let answer = parse_browser_page_dialog_answer(&json!({ "dialogId": "d1", "accept": true, "text": "ok" })).unwrap();
        assert_eq!(answer.text.as_deref(), Some("ok"));
        let rejected_text = parse_browser_page_dialog_answer(&json!({ "dialogId": "d1", "accept": false, "text": "ok" })).unwrap();
        assert_eq!(rejected_text.text, None);
        assert!(parse_browser_page_dialog_answer(&json!({ "dialogId": "d1", "accept": true, "extra": 1 })).is_none());

        let completion = parse_annotation_completion(&json!({ "id": "a_1", "action": "commit" })).unwrap();
        assert_eq!(completion.action, "commit");
        assert!(parse_annotation_completion(&json!({ "id": "a_1", "action": "done" })).is_none());
        let marker = parse_annotation_marker(&json!({ "id": "a_1", "ordinal": 3, "locate": true })).unwrap();
        assert_eq!(marker.ordinal, 3);
        assert!(parse_annotation_marker(&json!({ "id": "a_1", "ordinal": 0, "locate": true })).is_none());
        assert_eq!(parse_annotation_retained_assets(&json!(["a_1", "b-2"])), Some(vec!["a_1".into(), "b-2".into()]));
        assert_eq!(parse_annotation_retained_assets(&json!(["a_1", 2])), None);
        assert_eq!(parse_annotation_retained_assets(&json!({})), None);

        assert_eq!(
            parse_browser_receipt_read_request(&json!({ "sessionId": "s_1", "receiptId": "r-0123456789ab" })),
            Some(BrowserReceiptReadRequest { session_id: "s_1".into(), receipt_id: "r-0123456789ab".into() })
        );
        assert!(parse_browser_receipt_copy_request(&json!({ "sourceId": "a", "targetId": "b" })).is_some());
        assert!(parse_browser_receipt_copy_request(&json!({ "sourceId": "a" })).is_none());
        assert!(is_receipt_session_id_text("s_1"));
        assert!(!is_receipt_session_id_text("bad session"));
    }

    #[core::prelude::v1::test]
    fn routes_overlay_open_and_close_payloads() {
        let open = as_browser_overlay_menu_request(&json!({
            "menuId": "menu-1", "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 },
            "items": [{ "kind": "item", "id": "i1", "label": "L" }]
        }))
        .unwrap();
        assert_eq!(open["placement"], json!("bottom-end"));
        assert_eq!(open["offset"], json!(4.0));
        assert_eq!(open["width"], json!(220.0));
        assert!(as_browser_overlay_menu_request(&json!({
            "menuId": "menu-1", "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 },
            "items": [{ "kind": "separator" }]
        }))
        .is_none());
        assert!(as_browser_overlay_menu_request(&json!({
            "menuId": "menu-1", "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 }, "width": 700,
            "items": [{ "kind": "item", "id": "i1", "label": "L" }]
        }))
        .is_none());
        assert!(as_browser_overlay_menu_request(&json!({
            "menuId": "menu-1", "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 },
            "items": [
                { "kind": "item", "id": "i1", "label": "L" },
                { "kind": "item", "id": "i1", "label": "L" }
            ]
        }))
        .is_none());
        assert!(as_browser_overlay_menu_request(&json!({
            "menuId": "menu-1", "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 },
            "items": [{ "kind": "item", "id": "i1", "label": "L" }], "footerStart": 2
        }))
        .is_none());
        assert!(as_browser_overlay_menu_request(&json!({
            "menuId": "menu-1", "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 },
            "items": [{ "kind": "item", "id": "i1", "label": "L" }], "query": ""
        }))
        .unwrap()
        .get("query")
        .is_none());

        let dialog = as_browser_overlay_dialog_request(&json!({
            "dialogId": "d1", "title": "T", "confirmLabel": "OK", "cancelLabel": "C", "closeLabel": "X"
        }))
        .unwrap();
        assert_eq!(dialog["variant"], json!("danger"));
        let primary = as_browser_overlay_dialog_request(&json!({
            "dialogId": "d1", "title": "T", "confirmLabel": "OK", "cancelLabel": "C", "closeLabel": "X",
            "variant": "primary", "viewport": { "width": 10.4, "height": 20.6 }
        }))
        .unwrap();
        assert_eq!(primary["variant"], json!("primary"));
        assert_eq!(primary["viewport"], json!({ "width": 10.0, "height": 21.0 }));
        assert!(as_browser_overlay_dialog_request(&json!({ "dialogId": "d1", "title": "T" })).is_none());

        assert_eq!(as_browser_overlay_menu_id(&json!("menu-1")), Some("menu-1".to_string()));
        assert_eq!(as_browser_overlay_menu_id(&json!("bad id")), None);
        assert_eq!(as_browser_overlay_menu_id(&json!(7)), None);
        assert_eq!(parse_browser_overlay_dialog_id(&json!("d1")), Some("d1".to_string()));
        assert_eq!(parse_browser_overlay_dialog_id(&json!(1)), None);

        assert!(parse_browser_overlay_form_action(&json!({ "requestId": 1, "action": "confirm", "value": "v", "checked": true })).is_some());
        assert!(parse_browser_overlay_form_action(&json!({ "requestId": 0, "action": "confirm" })).is_none());
        assert!(parse_browser_overlay_form_action(&json!({ "requestId": 1, "action": "other" })).is_none());
        assert!(parse_browser_overlay_form_action(&json!({ "requestId": 1, "action": "confirm", "value": 5 })).is_none());
    }

    #[core::prelude::v1::test]
    fn builds_error_messages() {
        assert_eq!(unknown_sender_error("browser-back"), "browser-back: unknown sender");
        assert_eq!(invalid_browser_id_error("browser-print"), "browser-print: invalid browser id");
        assert_eq!(invalid_payload_error("browser-zoom"), "browser-zoom: invalid payload");
        assert_eq!(invalid_request_error("browser-set-occluded"), "browser-set-occluded: invalid request");
        assert_eq!(invalid_state_error("browser-save-sessions"), "browser-save-sessions: invalid state");
        assert_eq!(invalid_browser_ids_error("browser-clone"), "browser-clone: invalid browser ids");
        assert_eq!(open_local_file_error("file not found"), "browser-open-local-file: file not found");
        assert_eq!(BrowserIpcError::UnknownSender.message("browser-x"), "browser-x: unknown sender");
        assert_eq!(BrowserIpcError::Literal("Invalid site").message("ignored"), "Invalid site");
    }

    #[core::prelude::v1::test]
    fn channel_table_matches_the_ts_registration_order() {
        assert_eq!(BROWSER_IPC_CHANNELS.len(), 77);
        assert_eq!(BROWSER_IPC_CHANNELS[0].channel, "kimi:browser-get-sessions");
        assert_eq!(BROWSER_IPC_CHANNELS[0].kind, BrowserIpcKind::Handle);
        assert_eq!(BROWSER_IPC_CHANNELS[2].kind, BrowserIpcKind::On);
        assert_eq!(BROWSER_IPC_CHANNELS.last().unwrap().channel, "kimi:browser-overlay-host-confirm-result");
        let handles = BROWSER_IPC_CHANNELS.iter().filter(|entry| entry.kind == BrowserIpcKind::Handle).count();
        assert_eq!(handles, 51);
        let gated = BROWSER_IPC_CHANNELS.iter().filter(|entry| entry.main_sender_gate).count();
        assert_eq!(gated, 65);
        assert!(BROWSER_IPC_CHANNELS.iter().any(|entry| entry.key == "browserOverlayFocus" && !entry.main_sender_gate));
    }

    #[core::prelude::v1::test]
    fn maps_site_settings_to_schema_strings() {
        assert_eq!(site_autoplay_str(BrowserSiteAutoplay::Default), "default");
        assert_eq!(site_autoplay_str(BrowserSiteAutoplay::Allow), "allow");
        assert_eq!(site_autoplay_str(BrowserSiteAutoplay::Block), "block");
        assert_eq!(site_sound_str(BrowserSiteSound::Default), "default");
        assert_eq!(site_sound_str(BrowserSiteSound::On), "on");
        assert_eq!(site_sound_str(BrowserSiteSound::Muted), "muted");
        let zh = download_dialog_strings(Locale::Zh);
        assert_eq!(zh.open_dialog["open"], json!("打开"));
        let en = download_dialog_strings(Locale::En);
        assert_eq!(en.open_dialog["open"], json!("Open"));
        assert!(en.blocked_dialog["title"].is_string());
        assert!(en.open_failed_dialog["changed"].is_string());
    }
}
