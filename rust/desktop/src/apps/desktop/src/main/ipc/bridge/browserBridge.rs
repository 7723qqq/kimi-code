//! Port of `apps/desktop/src/main/ipc/bridge/browserBridge.ts` (626 lines).
//!
//! The TS bridge forwards renderer browser calls to `ipcRenderer` and
//! validates every request and reply before handing it to the caller. Rust
//! keeps the same validators and each bridge method over an injectable
//! [`BrowserBridgeIpcHost`].
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::apps::desktop::src::main::ipc::handlers::browserIpc::{
    as_browser_download_action, as_browser_overlay_dialog_request, as_browser_overlay_menu_id,
    is_browser_download_id, is_browser_downloads_watch, is_browser_preferences_patch,
};
use crate::apps::desktop::src::main::browser::browser_overlay_preload::is_browser_overlay_shown;
use crate::apps::desktop::src::shared::browser_annotation::browser_validators as annotation_validators;
use crate::apps::desktop::src::shared::browser_control::{is_browser_control_config, is_browser_control_ownership};

pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/bridge/browserBridge.ts";
pub const TS_LINES: usize = 626;

pub const BROWSER_OVERLAY_HOST_ARG: &str = "--kimi-native-overlay-host";

// Channels (`kimi:browser-*`).
pub const CH_GET_SESSIONS: &str = "kimi:browser-get-sessions";
pub const CH_SAVE_SESSIONS: &str = "kimi:browser-save-sessions";
pub const CH_SUSPEND: &str = "kimi:browser-suspend";
pub const CH_GET_STATE: &str = "kimi:browser-get-state";
pub const CH_NAVIGATE: &str = "kimi:browser-navigate";
pub const CH_OPEN_LOCAL_FILE: &str = "kimi:browser-open-local-file";
pub const CH_LOCAL_PAGES_ALLOWED: &str = "kimi:browser-local-pages-allowed";
pub const CH_TAB_COMMAND: &str = "kimi:browser-tab-command";
pub const CH_CLONE: &str = "kimi:browser-clone";
pub const CH_BACK: &str = "kimi:browser-back";
pub const CH_FORWARD: &str = "kimi:browser-forward";
pub const CH_RELOAD: &str = "kimi:browser-reload";
pub const CH_FIND: &str = "kimi:browser-find";
pub const CH_STOP_FIND: &str = "kimi:browser-stop-find";
pub const CH_PRINT: &str = "kimi:browser-print";
pub const CH_ZOOM: &str = "kimi:browser-zoom";
pub const CH_TOGGLE_DEVICE_MODE: &str = "kimi:browser-toggle-device-mode";
pub const CH_SET_DEVICE_MODE: &str = "kimi:browser-set-device-mode";
pub const CH_PICK_ANNOTATION: &str = "kimi:browser-pick-annotation";
pub const CH_CANCEL_ANNOTATION_PICK: &str = "kimi:browser-cancel-annotation-pick";
pub const CH_COMPLETE_ANNOTATION_CAPTURE: &str = "kimi:browser-complete-annotation-capture";
pub const CH_COLLECT_ANNOTATION_ASSETS: &str = "kimi:browser-collect-annotation-assets";
pub const CH_READ_ANNOTATION_ASSET: &str = "kimi:browser-read-annotation-asset";
pub const CH_READ_RECEIPT: &str = "kimi:browser-read-receipt";
pub const CH_DELETE_RECEIPTS: &str = "kimi:browser-delete-receipts";
pub const CH_COPY_RECEIPTS: &str = "kimi:browser-copy-receipts";
pub const CH_SHOW_ANNOTATION: &str = "kimi:browser-show-annotation";
pub const CH_HIDE_ANNOTATION: &str = "kimi:browser-hide-annotation";
pub const CH_CAPTURE_SCREENSHOT: &str = "kimi:browser-capture-screenshot";
pub const CH_FOCUS_CHROME: &str = "kimi:browser-focus-chrome";
pub const CH_GET_SITES: &str = "kimi:browser-get-sites";
pub const CH_GET_SITE: &str = "kimi:browser-get-site";
pub const CH_GET_PERMISSION_REQUESTS: &str = "kimi:browser-get-permission-requests";
pub const CH_RESOLVE_PERMISSION_REQUEST: &str = "kimi:browser-resolve-permission-request";
pub const CH_PERMISSION_REQUESTS: &str = "kimi:browser-permission-requests";
pub const CH_GET_PAGE_DIALOGS: &str = "kimi:browser-get-page-dialogs";
pub const CH_ANSWER_PAGE_DIALOG: &str = "kimi:browser-answer-page-dialog";
pub const CH_PAGE_DIALOGS: &str = "kimi:browser-page-dialogs";
pub const CH_SET_SITE_PERMISSION: &str = "kimi:browser-set-site-permission";
pub const CH_SET_SITE_AUTOPLAY: &str = "kimi:browser-set-site-autoplay";
pub const CH_SET_SITE_SOUND: &str = "kimi:browser-set-site-sound";
pub const CH_CLEAR_SITE_DATA: &str = "kimi:browser-clear-site-data";
pub const CH_GET_SYSTEM_PERMISSION_STATES: &str = "kimi:browser-get-system-permission-states";
pub const CH_OPEN_SYSTEM_PERMISSION_SETTINGS: &str = "kimi:browser-open-system-permission-settings";
pub const CH_GET_DATA: &str = "kimi:browser-get-data";
pub const CH_UPDATE_PREFERENCES: &str = "kimi:browser-update-preferences";
pub const CH_CHOOSE_AGENT_DOWNLOAD_DIRECTORY: &str = "kimi:browser-choose-agent-download-directory";
pub const CH_CHECK_DOWNLOADS_ACCESS: &str = "kimi:browser-check-downloads-access";
pub const CH_CLEAR_HISTORY: &str = "kimi:browser-clear-history";
pub const CH_CLEAR_DOWNLOADS: &str = "kimi:browser-clear-downloads";
pub const CH_OPEN_DOWNLOAD: &str = "kimi:browser-open-download";
pub const CH_GET_DOWNLOADS: &str = "kimi:browser-get-downloads";
pub const CH_REMOVE_DOWNLOAD: &str = "kimi:browser-remove-download";
pub const CH_WATCH_DOWNLOADS: &str = "kimi:browser-watch-downloads";
pub const CH_DOWNLOADS: &str = "kimi:browser-downloads";
pub const CH_CLEAR_DATA: &str = "kimi:browser-clear-data";
pub const CH_SET_BOUNDS: &str = "kimi:browser-set-bounds";
pub const CH_SET_OCCLUDED: &str = "kimi:browser-set-occluded";
pub const CH_SET_FOCUS_EMULATION: &str = "kimi:browser-set-focus-emulation";
pub const CH_CONTROL_OWNERSHIP: &str = "kimi:browser-control-ownership";
pub const CH_SET_CONTROLS: &str = "kimi:browser-set-controls";
pub const CH_SET_VISIBLE: &str = "kimi:browser-set-visible";
pub const CH_CLOSE: &str = "kimi:browser-close";
pub const CH_OPEN_LINK_REQUESTED: &str = "kimi:browser-open-link-requested";
pub const CH_CLOSE_REQUESTED: &str = "kimi:browser-close-requested";
pub const CH_ANNOTATION_REQUESTED: &str = "kimi:browser-annotation-requested";
pub const CH_STATE: &str = "kimi:browser-state";
pub const CH_AUTOMATION_UI_REQUEST: &str = "kimi:browser-automation-ui-request";
pub const CH_AUTOMATION_UI_RESPONSE: &str = "kimi:browser-automation-ui-response";
pub const CH_OVERLAY_OPEN: &str = "kimi:browser-overlay-open";
pub const CH_OVERLAY_CLOSE: &str = "kimi:browser-overlay-close";
pub const CH_OVERLAY_ACTION: &str = "kimi:browser-overlay-action";
pub const CH_OVERLAY_CLOSED: &str = "kimi:browser-overlay-closed";
pub const CH_OVERLAY_DIALOG_OPEN: &str = "kimi:browser-overlay-dialog-open";
pub const CH_OVERLAY_DIALOG_CLOSE: &str = "kimi:browser-overlay-dialog-close";
pub const CH_OVERLAY_DIALOG_DISMISS: &str = "kimi:browser-overlay-dialog-dismiss";
pub const CH_OVERLAY_DIALOG_ACTION: &str = "kimi:browser-overlay-dialog-action";
pub const CH_OVERLAY_DIALOG_CLOSED: &str = "kimi:browser-overlay-dialog-closed";
pub const CH_OVERLAY_HOST_CONFIRM: &str = "kimi:browser-overlay-host-confirm";
pub const CH_OVERLAY_HOST_CONFIRM_RESULT: &str = "kimi:browser-overlay-host-confirm-result";

/// Request envelope consumed by the GPUI browser bridge runner.
pub struct BridgeReq {
    pub input: Value,
    pub session_id: Option<String>,
    pub reply: Sender<Value>,
}

/// One pending browser automation operation in the GPUI bridge.
pub struct BridgePendingOp {
    pub seq: u64,
    pub reply: Sender<Value>,
    pub input: Value,
    pub tab_id: String,
    pub kind: String,
    pub deadline: std::time::Instant,
    pub started: std::time::Instant,
    pub eval_outstanding: Option<u64>,
    pub last_poll: std::time::Instant,
    pub script: String,
    pub not_before: std::time::Instant,
    pub session_id: Option<String>,
    pub extra: Value,
    pub stable_since_ms: Option<i64>,
    pub last_evidence: Value,
}

pub type BrowserBridgeListenerId = u64;

/// The `ipcRenderer` surface the bridge calls: `invoke`, `send`, `on` and
/// `removeListener`.
pub trait BrowserBridgeIpcHost {
    fn invoke(&mut self, channel: &str, args: Vec<Value>) -> Result<Value, String>;
    fn send(&mut self, channel: &str, payload: Value);
    fn add_listener(&mut self, channel: &str, id: BrowserBridgeListenerId, listener: BrowserBridgeListener);
    fn remove_listener(&mut self, channel: &str, id: BrowserBridgeListenerId) -> bool;
}

#[derive(Default)]
pub struct DesktopBrowserBridgeIpcHost {
    pub sent: Vec<(String, Value)>,
    pub listeners: std::collections::HashMap<String, Vec<(BrowserBridgeListenerId, BrowserBridgeListener)>>,
}

impl BrowserBridgeIpcHost for DesktopBrowserBridgeIpcHost {
    fn invoke(&mut self, channel: &str, _args: Vec<Value>) -> Result<Value, String> {
        Err(format!("browser bridge channel not bound: {channel}"))
    }
    fn send(&mut self, channel: &str, payload: Value) {
        self.sent.push((channel.to_string(), payload));
    }
    fn add_listener(&mut self, channel: &str, id: BrowserBridgeListenerId, listener: BrowserBridgeListener) {
        self.listeners.entry(channel.to_string()).or_default().push((id, listener));
    }
    fn remove_listener(&mut self, channel: &str, id: BrowserBridgeListenerId) -> bool {
        let Some(list) = self.listeners.get_mut(channel) else { return false; };
        let before = list.len();
        list.retain(|(existing, _)| *existing != id);
        list.len() != before
    }
}

/// One registered event listener, validating its payload like the TS listener.
pub enum BrowserBridgeListener {
    PermissionRequests(Box<dyn Fn(Value)>),
    PageDialogs(Box<dyn Fn(Value)>),
    Downloads(Box<dyn Fn(Value)>),
    ControlOwnership(Box<dyn Fn(Value)>),
    OpenLinkRequested(Box<dyn Fn(Value)>),
    CloseRequested(Box<dyn Fn(String)>),
    AnnotationRequested(Box<dyn Fn(Value)>),
    State(Box<dyn Fn(Value, Value)>),
    AutomationUiRequest(Box<dyn Fn(Value)>),
    OverlayAction(Box<dyn Fn(Value)>),
    OverlayClosed(Box<dyn Fn(Value)>),
    OverlayDialogAction(Box<dyn Fn(Value)>),
    OverlayDialogClosed(Box<dyn Fn(Value)>),
    OverlayHostConfirm(Box<dyn Fn(Value)>),
}

impl BrowserBridgeListener {
    pub fn dispatch(&self, payload: &Value) {
        match self {
            Self::PermissionRequests(cb) => {
                if as_browser_permission_requests(payload).is_some() {
                    cb(payload.clone());
                }
            }
            Self::PageDialogs(cb) => {
                if as_browser_page_dialogs(payload).is_some() {
                    cb(payload.clone());
                }
            }
            Self::Downloads(cb) => {
                if is_browser_download_items(payload) {
                    cb(payload.clone());
                }
            }
            Self::ControlOwnership(cb) => {
                if is_browser_control_ownership(payload) {
                    cb(payload.clone());
                }
            }
            Self::OpenLinkRequested(cb) => {
                if let Some(request) = as_browser_open_link(payload) {
                    let url = request.get("url").and_then(Value::as_str).unwrap_or("");
                    let lower = url.to_ascii_lowercase();
                    if lower.starts_with("http://")
                        || lower.starts_with("https://")
                        || lower.starts_with("file://")
                    {
                        cb(request);
                    }
                }
            }
            Self::CloseRequested(cb) => {
                let id = payload
                    .as_object()
                    .and_then(|object| object.get("browserId"))
                    .and_then(as_browser_id);
                if let Some(id) = id {
                    cb(id);
                }
            }
            Self::AnnotationRequested(cb) => {
                if annotation_validators::context(payload) {
                    cb(payload.clone());
                }
            }
            Self::State(cb) => {
                if is_browser_state_event(payload) {
                    if let Some(object) = payload.as_object() {
                        if let (Some(browser_id), Some(state)) =
                            (object.get("browserId"), object.get("state"))
                        {
                            cb(browser_id.clone(), state.clone());
                        }
                    }
                }
            }
            Self::AutomationUiRequest(cb) => {
                if is_browser_ui_request(payload) {
                    cb(payload.clone());
                }
            }
            Self::OverlayAction(cb) => {
                if is_browser_overlay_action(payload) {
                    cb(payload.clone());
                }
            }
            Self::OverlayClosed(cb) => {
                if is_browser_overlay_closed(payload) {
                    cb(payload.clone());
                }
            }
            Self::OverlayDialogAction(cb) => {
                if is_browser_overlay_dialog_action(payload) {
                    cb(payload.clone());
                }
            }
            Self::OverlayDialogClosed(cb) => {
                if is_browser_overlay_dialog_closed(payload) {
                    cb(payload.clone());
                }
            }
            Self::OverlayHostConfirm(cb) => {
                if is_browser_overlay_host_confirm(payload) {
                    cb(payload.clone());
                }
            }
        }
    }
}

/// Handle returned by the `on*` subscriptions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserBridgeSubscription {
    pub channel: String,
    pub id: BrowserBridgeListenerId,
}

/// `browserBridge`: every method of the TS object over an injectable host.
pub struct BrowserBridge<H> {
    pub host: H,
    next_listener_id: BrowserBridgeListenerId,
    pub browser_overlay_supported: bool,
}

impl<H: BrowserBridgeIpcHost> BrowserBridge<H> {
    pub fn new(host: H, argv: &[String]) -> Self {
        Self {
            host,
            next_listener_id: 1,
            browser_overlay_supported: argv.iter().any(|arg| arg == BROWSER_OVERLAY_HOST_ARG),
        }
    }

    fn empty_state() -> Value {
        empty_browser_state_value()
    }

    fn subscribe(&mut self, channel: &str, listener: BrowserBridgeListener) -> BrowserBridgeSubscription {
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        self.host.add_listener(channel, id, listener);
        BrowserBridgeSubscription { channel: channel.to_string(), id }
    }

    pub fn unsubscribe(&mut self, subscription: &BrowserBridgeSubscription) -> bool {
        self.host.remove_listener(&subscription.channel, subscription.id)
    }

    // --- sessions ---------------------------------------------------------

    pub fn browser_get_sessions(&mut self) -> Result<Value, String> {
        let value = self.host.invoke(CH_GET_SESSIONS, Vec::new())?;
        match as_browser_panel_sessions(&value) {
            Some(sessions) => Ok(browser_panel_sessions_to_value(&sessions)),
            None => Err("browser-get-sessions: invalid response".to_string()),
        }
    }

    pub fn browser_save_sessions(&mut self, value: &Value) -> Result<(), String> {
        let sessions = as_browser_panel_sessions(value)
            .ok_or_else(|| "browser-save-sessions: invalid state".to_string())?;
        self.host
            .invoke(CH_SAVE_SESSIONS, vec![browser_panel_sessions_to_value(&sessions)])
            .map(|_| ())
    }

    pub fn browser_suspend(&mut self, browser_id: &Value) {
        if let Some(id) = as_browser_id(browser_id) {
            self.host.send(CH_SUSPEND, Value::String(id));
        }
    }

    // --- state / navigation ----------------------------------------------

    pub fn get_browser_state(&mut self, browser_id: &Value) -> Result<Value, String> {
        let Some(id) = as_browser_id(browser_id) else {
            return Ok(Self::empty_state());
        };
        let next = self.host.invoke(CH_GET_STATE, vec![Value::String(id)])?;
        Ok(if is_browser_state(&next) { next } else { Self::empty_state() })
    }

    pub fn browser_navigate(&mut self, browser_id: &Value, address: &Value) -> Result<Value, String> {
        let Some(request) = as_browser_navigate_request(&json!({
            "browserId": browser_id,
            "address": address,
        })) else {
            return Err("browser-navigate: invalid address".to_string());
        };
        let next = self.host.invoke(CH_NAVIGATE, vec![request])?;
        if !is_browser_state(&next) {
            return Err("browser-navigate: invalid response".to_string());
        }
        Ok(next)
    }

    pub fn browser_open_local_file(
        &mut self,
        browser_id: &Value,
        target: &Value,
        url_suffix: Option<&Value>,
    ) -> Result<(), String> {
        let mut input = serde_json::Map::new();
        input.insert("browserId".into(), browser_id.clone());
        input.insert("address".into(), target.clone());
        if let Some(suffix) = url_suffix.and_then(Value::as_str) {
            if !suffix.is_empty() {
                input.insert("urlSuffix".into(), json!(suffix));
            }
        }
        let Some(request) = as_browser_navigate_request(&Value::Object(input)) else {
            return Err("browser-open-local-file: invalid request".to_string());
        };
        self.host.invoke(CH_OPEN_LOCAL_FILE, vec![request]).map(|_| ())
    }

    pub fn browser_local_pages_allowed(&mut self) -> Result<bool, String> {
        let value = self.host.invoke(CH_LOCAL_PAGES_ALLOWED, Vec::new())?;
        Ok(value == Value::Bool(true))
    }

    pub fn browser_tab_command(&mut self, request: &Value) -> Result<Value, String> {
        if !is_browser_tab_command(request) {
            return Err("browser-tab-command: invalid request".to_string());
        }
        let next = self.host.invoke(CH_TAB_COMMAND, vec![request.clone()])?;
        if !is_browser_state(&next) {
            return Err("browser-tab-command: invalid response".to_string());
        }
        Ok(next)
    }

    pub fn browser_clone(&mut self, source_id: &Value, target_id: &Value) -> Result<Value, String> {
        let Some(request) = as_browser_clone_request(&json!({
            "sourceId": source_id,
            "targetId": target_id,
        })) else {
            return Err("browser-clone: invalid browser ids".to_string());
        };
        let next = self.host.invoke(CH_CLONE, vec![request])?;
        if !is_browser_state(&next) {
            return Err("browser-clone: invalid response".to_string());
        }
        Ok(next)
    }

    fn browser_history_call(&mut self, channel: &str, browser_id: &Value) -> Result<Value, String> {
        let Some(id) = as_browser_id(browser_id) else {
            return Ok(Self::empty_state());
        };
        let next = self.host.invoke(channel, vec![Value::String(id)])?;
        Ok(if is_browser_state(&next) { next } else { Self::empty_state() })
    }

    pub fn browser_back(&mut self, browser_id: &Value) -> Result<Value, String> {
        self.browser_history_call(CH_BACK, browser_id)
    }

    pub fn browser_forward(&mut self, browser_id: &Value) -> Result<Value, String> {
        self.browser_history_call(CH_FORWARD, browser_id)
    }

    pub fn browser_reload(&mut self, browser_id: &Value) -> Result<Value, String> {
        self.browser_history_call(CH_RELOAD, browser_id)
    }

    pub fn browser_find(
        &mut self,
        browser_id: &Value,
        text: &Value,
        forward: Option<bool>,
        find_next: Option<bool>,
    ) -> Result<(), String> {
        let Some(request) = as_browser_find_request(&json!({
            "browserId": browser_id,
            "text": text,
            "forward": forward.map(Value::Bool).unwrap_or(Value::Null),
            "findNext": find_next.map(Value::Bool).unwrap_or(Value::Null),
        })) else {
            return Err("browser-find: invalid request".to_string());
        };
        self.host.invoke(CH_FIND, vec![request]).map(|_| ())
    }

    pub fn browser_stop_find(&mut self, browser_id: &Value) -> Result<(), String> {
        if let Some(id) = as_browser_id(browser_id) {
            self.host.invoke(CH_STOP_FIND, vec![Value::String(id)])?;
        }
        Ok(())
    }

    pub fn browser_print(&mut self, browser_id: &Value) -> Result<bool, String> {
        let Some(id) = as_browser_id(browser_id) else {
            return Ok(false);
        };
        Ok(self.host.invoke(CH_PRINT, vec![Value::String(id)])? == Value::Bool(true))
    }

    pub fn browser_zoom(&mut self, browser_id: &Value, action: &Value) -> Result<Value, String> {
        let Some(request) = as_browser_zoom_request(&json!({
            "browserId": browser_id,
            "action": action,
        })) else {
            return Ok(Self::empty_state());
        };
        let next = self.host.invoke(CH_ZOOM, vec![request])?;
        Ok(if is_browser_state(&next) { next } else { Self::empty_state() })
    }

    pub fn browser_toggle_device_mode(&mut self, browser_id: &Value) -> Result<Value, String> {
        let Some(id) = as_browser_id(browser_id) else {
            return Ok(Self::empty_state());
        };
        let next = self.host.invoke(CH_TOGGLE_DEVICE_MODE, vec![Value::String(id)])?;
        Ok(if is_browser_state(&next) { next } else { Self::empty_state() })
    }

    pub fn browser_set_device_mode(&mut self, browser_id: &Value, request: &Value) -> Result<Value, String> {
        let update = as_browser_device_mode_update(&json!({
            "browserId": browser_id,
            "request": as_browser_device_mode_request(request).unwrap_or(Value::Null),
        }));
        let Some(update) = update else {
            return Ok(Self::empty_state());
        };
        let next = self.host.invoke(CH_SET_DEVICE_MODE, vec![update])?;
        Ok(if is_browser_state(&next) { next } else { Self::empty_state() })
    }

    // --- annotations ------------------------------------------------------

    pub fn browser_pick_annotation(&mut self, browser_id: &Value, options: &Value) -> Result<Value, String> {
        let options_value = match as_browser_annotation_pick_options(options) {
            Some(options) => browser_annotation_pick_options_to_value(&options),
            None => Value::Null,
        };
        let Some(request) = as_browser_annotation_pick_request_value(&json!({
            "browserId": browser_id,
            "options": options_value,
        })) else {
            return Err("Invalid annotation request".to_string());
        };
        self.host.invoke(CH_PICK_ANNOTATION, vec![request])
    }

    pub fn browser_cancel_annotation_pick(&mut self, browser_id: &Value) {
        if let Some(id) = as_browser_id(browser_id) {
            self.host.send(CH_CANCEL_ANNOTATION_PICK, Value::String(id));
        }
    }

    pub fn browser_complete_annotation_capture(&mut self, id: &Value, action: &Value) -> Result<(), String> {
        let payload = json!({ "id": id, "action": action });
        if !annotation_validators::completion(&payload) {
            return Err("Invalid annotation completion request".to_string());
        }
        self.host
            .invoke(CH_COMPLETE_ANNOTATION_CAPTURE, vec![payload])
            .map(|_| ())
    }

    pub fn browser_collect_annotation_assets(&mut self, retained: &Value) -> Result<(), String> {
        if !annotation_validators::retained_assets(retained) {
            return Err("Invalid annotation collection request".to_string());
        }
        self.host
            .invoke(CH_COLLECT_ANNOTATION_ASSETS, vec![retained.clone()])
            .map(|_| ())
    }

    pub fn browser_read_annotation_asset(&mut self, id: &Value) -> Result<Value, String> {
        let Some(text) = id.as_str() else {
            return Err("Invalid annotation asset id".to_string());
        };
        if !annotation_validators::reference_id(text) {
            return Err("Invalid annotation asset id".to_string());
        }
        self.host.invoke(CH_READ_ANNOTATION_ASSET, vec![id.clone()])
    }

    pub fn browser_read_receipt(&mut self, session_id: &Value, receipt_id: &Value) -> Result<Option<Value>, String> {
        let payload = json!({ "sessionId": session_id, "receiptId": receipt_id });
        if parse_browser_receipt_read(&payload).is_none() {
            return Ok(None);
        }
        let image = self.host.invoke(CH_READ_RECEIPT, vec![payload])?;
        Ok(if parse_browser_receipt_image(&image).is_some() { Some(image) } else { None })
    }

    pub fn browser_delete_receipts(&mut self, session_id: &Value) -> Result<(), String> {
        if let Some(text) = session_id.as_str() {
            if is_receipt_session_id_text(text) {
                self.host.invoke(CH_DELETE_RECEIPTS, vec![session_id.clone()])?;
            }
        }
        Ok(())
    }

    pub fn browser_copy_receipts(&mut self, source_id: &Value, target_id: &Value) -> Result<(), String> {
        let payload = json!({ "sourceId": source_id, "targetId": target_id });
        if parse_browser_receipt_copy(&payload).is_some() {
            self.host.invoke(CH_COPY_RECEIPTS, vec![payload])?;
        }
        Ok(())
    }

    pub fn browser_show_annotation(&mut self, id: &Value, ordinal: &Value, locate: &Value) -> Result<Value, String> {
        let payload = json!({ "id": id, "ordinal": ordinal, "locate": locate });
        if !annotation_validators::marker(&payload) {
            return Err("Invalid annotation marker request".to_string());
        }
        self.host.invoke(CH_SHOW_ANNOTATION, vec![payload])
    }

    pub fn browser_hide_annotation(&mut self, id: &Value) {
        if let Some(text) = id.as_str() {
            if annotation_validators::reference_id(text) {
                self.host.send(CH_HIDE_ANNOTATION, id.clone());
            }
        }
    }

    pub fn browser_capture_screenshot(&mut self, browser_id: &Value) -> Result<bool, String> {
        let Some(id) = as_browser_id(browser_id) else {
            return Ok(false);
        };
        Ok(self.host.invoke(CH_CAPTURE_SCREENSHOT, vec![Value::String(id)])? == Value::Bool(true))
    }

    pub fn browser_focus_chrome(&mut self) -> Result<(), String> {
        self.host.invoke(CH_FOCUS_CHROME, Vec::new()).map(|_| ())
    }

    // --- sites / permissions ---------------------------------------------

    pub fn browser_get_sites(&mut self) -> Result<Value, String> {
        let raw = self.host.invoke(CH_GET_SITES, Vec::new())?;
        let Some(items) = raw.as_array() else {
            return Err("Invalid site settings response".to_string());
        };
        if items.len() > 4000 {
            return Err("Invalid site settings response".to_string());
        }
        let mut sites = Vec::with_capacity(items.len());
        for item in items {
            let site = as_browser_site_info(item)
                .ok_or_else(|| "Invalid site settings response".to_string())?;
            sites.push(site.to_value());
        }
        Ok(Value::Array(sites))
    }

    pub fn browser_get_site(&mut self, url: &Value) -> Result<Value, String> {
        let origin = browser_site_origin(url).ok_or_else(|| "Invalid site".to_string())?;
        let site = self.host.invoke(CH_GET_SITE, vec![Value::String(origin)])?;
        let site = as_browser_site_info(&site)
            .ok_or_else(|| "Invalid site settings response".to_string())?;
        Ok(site.to_value())
    }

    pub fn browser_get_permission_requests(&mut self) -> Result<Value, String> {
        let value = self.host.invoke(CH_GET_PERMISSION_REQUESTS, Vec::new())?;
        if as_browser_permission_requests(&value).is_none() {
            return Err("Invalid browser permission requests".to_string());
        }
        Ok(value)
    }

    pub fn browser_resolve_permission_request(&mut self, decision: &Value) -> Result<bool, String> {
        if as_browser_permission_decision(decision).is_none() {
            return Err("Invalid browser permission decision".to_string());
        }
        Ok(self.host.invoke(CH_RESOLVE_PERMISSION_REQUEST, vec![decision.clone()])? == Value::Bool(true))
    }

    pub fn on_browser_permission_requests(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(
            CH_PERMISSION_REQUESTS,
            BrowserBridgeListener::PermissionRequests(Box::new(callback)),
        )
    }

    pub fn browser_get_page_dialogs(&mut self) -> Result<Value, String> {
        let value = self.host.invoke(CH_GET_PAGE_DIALOGS, Vec::new())?;
        if as_browser_page_dialogs(&value).is_none() {
            return Err("Invalid browser dialogs".to_string());
        }
        Ok(value)
    }

    pub fn browser_answer_page_dialog(&mut self, answer: &Value) -> Result<bool, String> {
        if as_browser_page_dialog_answer(answer).is_none() {
            return Err("Invalid browser dialog answer".to_string());
        }
        Ok(self.host.invoke(CH_ANSWER_PAGE_DIALOG, vec![answer.clone()])? == Value::Bool(true))
    }

    pub fn on_browser_page_dialogs(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(CH_PAGE_DIALOGS, BrowserBridgeListener::PageDialogs(Box::new(callback)))
    }

    pub fn browser_set_site_permission(
        &mut self,
        url: &Value,
        permission: &Value,
        setting: &Value,
    ) -> Result<Value, String> {
        let update = as_browser_site_permission_update(&json!({
            "origin": url,
            "permission": permission,
            "setting": setting,
        }))
        .ok_or_else(|| "Invalid site permission".to_string())?;
        let site = self.host.invoke(CH_SET_SITE_PERMISSION, vec![update.to_value()])?;
        let site = as_browser_site_info(&site)
            .ok_or_else(|| "Invalid site settings response".to_string())?;
        Ok(site.to_value())
    }

    pub fn browser_set_site_autoplay(&mut self, url: &Value, setting: &Value) -> Result<Value, String> {
        let update = as_browser_site_autoplay_update(&json!({ "origin": url, "setting": setting }))
            .ok_or_else(|| "Invalid site autoplay setting".to_string())?;
        let site = self.host.invoke(CH_SET_SITE_AUTOPLAY, vec![update.to_value()])?;
        let site = as_browser_site_info(&site)
            .ok_or_else(|| "Invalid site settings response".to_string())?;
        Ok(site.to_value())
    }

    pub fn browser_set_site_sound(&mut self, url: &Value, setting: &Value) -> Result<Value, String> {
        let update = as_browser_site_sound_update(&json!({ "origin": url, "setting": setting }))
            .ok_or_else(|| "Invalid site sound setting".to_string())?;
        let site = self.host.invoke(CH_SET_SITE_SOUND, vec![update.to_value()])?;
        let site = as_browser_site_info(&site)
            .ok_or_else(|| "Invalid site settings response".to_string())?;
        Ok(site.to_value())
    }

    pub fn browser_clear_site_data(&mut self, url: &Value) -> Result<Value, String> {
        let origin = browser_site_origin(url).ok_or_else(|| "Invalid site".to_string())?;
        let site = self.host.invoke(CH_CLEAR_SITE_DATA, vec![Value::String(origin)])?;
        let site = as_browser_site_info(&site)
            .ok_or_else(|| "Invalid site settings response".to_string())?;
        Ok(site.to_value())
    }

    pub fn browser_get_system_permission_states(&mut self) -> Result<Value, String> {
        let raw = self.host.invoke(CH_GET_SYSTEM_PERMISSION_STATES, Vec::new())?;
        let states = as_browser_system_permission_states(&raw)
            .ok_or_else(|| "Invalid system permission states response".to_string())?;
        Ok(Value::Array(states.into_iter().map(|state| json!(state.as_str())).collect()))
    }

    pub fn browser_open_system_permission_settings(&mut self, permission: &Value) -> Result<(), String> {
        if !is_browser_site_permission(permission) {
            return Err("Invalid system permission settings request".to_string());
        }
        self.host
            .invoke(CH_OPEN_SYSTEM_PERMISSION_SETTINGS, vec![permission.clone()])
            .map(|_| ())
    }

    // --- data / downloads -------------------------------------------------

    pub fn browser_get_data(&mut self) -> Result<Value, String> {
        let next = self.host.invoke(CH_GET_DATA, Vec::new())?;
        if !is_browser_data_snapshot(&next) {
            return Err("browser-get-data: invalid response".to_string());
        }
        Ok(next)
    }

    pub fn browser_update_preferences(&mut self, patch: &Value) -> Result<Value, String> {
        if !is_browser_preferences_patch(patch) {
            return Err("browser-update-preferences: invalid request".to_string());
        }
        let next = self.host.invoke(CH_UPDATE_PREFERENCES, vec![patch.clone()])?;
        if !is_browser_data_snapshot(&next) {
            return Err("browser-update-preferences: invalid response".to_string());
        }
        Ok(next)
    }

    fn browser_snapshot_call(&mut self, channel: &str, error: &str) -> Result<Value, String> {
        let next = self.host.invoke(channel, Vec::new())?;
        if !is_browser_data_snapshot(&next) {
            return Err(error.to_string());
        }
        Ok(next)
    }

    pub fn browser_choose_agent_download_directory(&mut self) -> Result<Value, String> {
        self.browser_snapshot_call(
            CH_CHOOSE_AGENT_DOWNLOAD_DIRECTORY,
            "browser-choose-agent-download-directory: invalid response",
        )
    }

    pub fn browser_check_downloads_access(&mut self) -> Result<Value, String> {
        self.browser_snapshot_call(
            CH_CHECK_DOWNLOADS_ACCESS,
            "browser-check-downloads-access: invalid response",
        )
    }

    pub fn browser_clear_history(&mut self) -> Result<Value, String> {
        self.browser_snapshot_call(CH_CLEAR_HISTORY, "browser-clear-history: invalid response")
    }

    pub fn browser_clear_downloads(&mut self) -> Result<Value, String> {
        self.browser_snapshot_call(CH_CLEAR_DOWNLOADS, "browser-clear-downloads: invalid response")
    }

    pub fn browser_open_download(&mut self, id: &Value, action: &Value) -> Result<bool, String> {
        let request = as_browser_download_action(&json!({ "id": id, "action": action }))
            .ok_or_else(|| "browser-open-download: invalid request".to_string())?;
        let payload = json!({ "id": request.id, "action": request.action });
        Ok(self.host.invoke(CH_OPEN_DOWNLOAD, vec![payload])? == Value::Bool(true))
    }

    pub fn browser_get_downloads(&mut self) -> Result<Value, String> {
        let next = self.host.invoke(CH_GET_DOWNLOADS, Vec::new())?;
        if !is_browser_download_items(&next) {
            return Err("browser-get-downloads: invalid response".to_string());
        }
        Ok(next)
    }

    pub fn browser_remove_download(&mut self, id: &Value) -> Result<bool, String> {
        if !is_browser_download_id(id) {
            return Err("browser-remove-download: invalid request".to_string());
        }
        Ok(self.host.invoke(CH_REMOVE_DOWNLOAD, vec![id.clone()])? == Value::Bool(true))
    }

    pub fn browser_watch_downloads(&mut self, watch: &Value) {
        if is_browser_downloads_watch(watch) {
            self.host.send(CH_WATCH_DOWNLOADS, watch.clone());
        }
    }

    pub fn on_browser_downloads(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(CH_DOWNLOADS, BrowserBridgeListener::Downloads(Box::new(callback)))
    }

    // --- visibility / geometry / controls --------------------------------

    pub fn browser_clear_data(&mut self, browser_id: &Value) -> Result<Value, String> {
        self.browser_history_call(CH_CLEAR_DATA, browser_id)
    }

    pub fn browser_set_bounds(&mut self, browser_id: &Value, bounds: &Value) {
        let request = as_browser_bounds_request(&json!({ "browserId": browser_id, "bounds": bounds }));
        if let Some(request) = request {
            self.host.send(CH_SET_BOUNDS, request);
        }
    }

    pub fn browser_set_occluded(&mut self, browser_id: &Value, occluded: &Value) -> Result<(), String> {
        let request = as_browser_occlusion_request(&json!({
            "browserId": browser_id,
            "occluded": occluded,
        }))
        .ok_or_else(|| "Invalid browser occlusion request".to_string())?;
        self.host.invoke(CH_SET_OCCLUDED, vec![request]).map(|_| ())
    }

    pub fn browser_set_focus_emulation(&mut self, browser_id: &Value, enabled: &Value) -> Result<Value, String> {
        let request = as_browser_focus_emulation_request(&json!({
            "browserId": browser_id,
            "enabled": enabled,
        }))
        .ok_or_else(|| "Invalid focus emulation request".to_string())?;
        let next = self.host.invoke(CH_SET_FOCUS_EMULATION, vec![request])?;
        if !is_browser_state(&next) {
            return Err("Invalid browser state".to_string());
        }
        Ok(next)
    }

    pub fn on_browser_control_ownership(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(
            CH_CONTROL_OWNERSHIP,
            BrowserBridgeListener::ControlOwnership(Box::new(callback)),
        )
    }

    pub fn browser_set_controls(&mut self, config: &Value) {
        if is_browser_control_config(config) {
            self.host.send(CH_SET_CONTROLS, config.clone());
        }
    }

    pub fn browser_set_visible(&mut self, browser_id: &Value, visible: &Value) {
        let request = as_browser_visibility_request(&json!({
            "browserId": browser_id,
            "visible": visible,
        }));
        if let Some(request) = request {
            self.host.send(CH_SET_VISIBLE, request);
        }
    }

    pub fn browser_close(&mut self, browser_id: &Value) {
        if let Some(id) = as_browser_id(browser_id) {
            self.host.send(CH_CLOSE, Value::String(id));
        }
    }

    pub fn on_browser_open_link_requested(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(
            CH_OPEN_LINK_REQUESTED,
            BrowserBridgeListener::OpenLinkRequested(Box::new(callback)),
        )
    }

    pub fn on_browser_close_requested(&mut self, callback: impl Fn(String) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(
            CH_CLOSE_REQUESTED,
            BrowserBridgeListener::CloseRequested(Box::new(callback)),
        )
    }

    pub fn on_browser_annotation_requested(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(
            CH_ANNOTATION_REQUESTED,
            BrowserBridgeListener::AnnotationRequested(Box::new(callback)),
        )
    }

    pub fn on_browser_state(&mut self, callback: impl Fn(Value, Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(CH_STATE, BrowserBridgeListener::State(Box::new(callback)))
    }

    pub fn on_browser_automation_ui_request(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(
            CH_AUTOMATION_UI_REQUEST,
            BrowserBridgeListener::AutomationUiRequest(Box::new(callback)),
        )
    }

    pub fn browser_automation_ui_respond(&mut self, response: &Value) {
        if is_browser_ui_response(response) {
            self.host.send(CH_AUTOMATION_UI_RESPONSE, response.clone());
        }
    }

    // --- overlay bridge ---------------------------------------------------

    pub fn browser_overlay_open_menu(&mut self, request: &Value) {
        if is_browser_overlay_menu_open_input(request) {
            self.host.send(CH_OVERLAY_OPEN, request.clone());
        }
    }

    pub fn browser_overlay_close_menu(&mut self, menu_id: &Value) {
        if as_browser_overlay_menu_id(menu_id).is_some() {
            self.host.send(CH_OVERLAY_CLOSE, menu_id.clone());
        }
    }

    pub fn on_browser_overlay_action(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(CH_OVERLAY_ACTION, BrowserBridgeListener::OverlayAction(Box::new(callback)))
    }

    pub fn on_browser_overlay_closed(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(CH_OVERLAY_CLOSED, BrowserBridgeListener::OverlayClosed(Box::new(callback)))
    }

    pub fn browser_overlay_open_dialog(&mut self, request: &Value) {
        if let Some(sanitized) = as_browser_overlay_dialog_request(request) {
            self.host.send(CH_OVERLAY_DIALOG_OPEN, sanitized);
        }
    }

    pub fn browser_overlay_close_dialog(&mut self, dialog_id: &Value) {
        if as_browser_overlay_menu_id(dialog_id).is_some() {
            self.host.send(CH_OVERLAY_DIALOG_CLOSE, dialog_id.clone());
        }
    }

    pub fn browser_overlay_dismiss_dialog(&mut self, dialog_id: &Value) {
        if as_browser_overlay_menu_id(dialog_id).is_some() {
            self.host.send(CH_OVERLAY_DIALOG_DISMISS, dialog_id.clone());
        }
    }

    pub fn on_browser_overlay_dialog_action(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(
            CH_OVERLAY_DIALOG_ACTION,
            BrowserBridgeListener::OverlayDialogAction(Box::new(callback)),
        )
    }

    pub fn on_browser_overlay_dialog_closed(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(
            CH_OVERLAY_DIALOG_CLOSED,
            BrowserBridgeListener::OverlayDialogClosed(Box::new(callback)),
        )
    }

    pub fn on_browser_overlay_host_confirm(&mut self, callback: impl Fn(Value) + 'static) -> BrowserBridgeSubscription {
        self.subscribe(
            CH_OVERLAY_HOST_CONFIRM,
            BrowserBridgeListener::OverlayHostConfirm(Box::new(callback)),
        )
    }

    pub fn browser_overlay_resolve_host_confirm(&mut self, payload: &Value) {
        if as_browser_overlay_host_confirm_result(payload).is_some() {
            self.host.send(CH_OVERLAY_HOST_CONFIRM_RESULT, payload.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct FakeHost {
        responses: std::collections::VecDeque<Result<Value, String>>,
        invoked: Vec<(String, Vec<Value>)>,
        sent: Vec<(String, Value)>,
        listeners: Vec<(String, BrowserBridgeListenerId)>,
        removed: Vec<(String, BrowserBridgeListenerId)>,
    }

    impl FakeHost {
        fn new() -> Self {
            Self {
                responses: std::collections::VecDeque::new(),
                invoked: Vec::new(),
                sent: Vec::new(),
                listeners: Vec::new(),
                removed: Vec::new(),
            }
        }

        fn queue(&mut self, response: Value) {
            self.responses.push_back(Ok(response));
        }

        fn queue_err(&mut self, error: &str) {
            self.responses.push_back(Err(error.to_string()));
        }
    }

    impl BrowserBridgeIpcHost for FakeHost {
        fn invoke(&mut self, channel: &str, args: Vec<Value>) -> Result<Value, String> {
            self.invoked.push((channel.to_string(), args));
            self.responses.pop_front().unwrap_or(Ok(Value::Null))
        }

        fn send(&mut self, channel: &str, payload: Value) {
            self.sent.push((channel.to_string(), payload));
        }

        fn add_listener(&mut self, channel: &str, id: BrowserBridgeListenerId, _listener: BrowserBridgeListener) {
            self.listeners.push((channel.to_string(), id));
        }

        fn remove_listener(&mut self, channel: &str, id: BrowserBridgeListenerId) -> bool {
            self.removed.push((channel.to_string(), id));
            true
        }
    }

    fn valid_state() -> Value {
        json!({
            "url": "https://example.test/",
            "title": "Example",
            "loading": false,
            "canGoBack": false,
            "canGoForward": false,
        })
    }

    #[core::prelude::v1::test]
    fn overlay_support_reads_the_argv_flag() {
        let bridge = BrowserBridge::new(FakeHost::new(), &["kimi-desktop".to_string()]);
        assert!(!bridge.browser_overlay_supported);
        let bridge = BrowserBridge::new(
            FakeHost::new(),
            &["kimi-desktop".to_string(), "--kimi-native-overlay-host".to_string()],
        );
        assert!(bridge.browser_overlay_supported);
    }

    #[core::prelude::v1::test]
    fn state_requests_fall_back_to_the_empty_state() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        assert_eq!(bridge.get_browser_state(&json!("bad id")).unwrap(), empty_browser_state_value());
        assert!(bridge.host.invoked.is_empty());

        bridge.host.queue(valid_state());
        assert_eq!(bridge.get_browser_state(&json!("browser-1")).unwrap(), valid_state());
        assert_eq!(bridge.host.invoked[0].0, CH_GET_STATE);
        assert_eq!(bridge.host.invoked[0].1, vec![json!("browser-1")]);

        bridge.host.queue(json!({ "garbage": true }));
        assert_eq!(bridge.get_browser_state(&json!("browser-1")).unwrap(), empty_browser_state_value());

        bridge.host.queue_err("boom");
        assert_eq!(bridge.get_browser_state(&json!("browser-1")).unwrap_err(), "boom");
    }

    #[core::prelude::v1::test]
    fn navigate_validates_request_and_response() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        assert_eq!(
            bridge.browser_navigate(&json!("browser-1"), &json!("   ")).unwrap_err(),
            "browser-navigate: invalid address"
        );
        bridge.host.queue(valid_state());
        let state = bridge.browser_navigate(&json!("browser-1"), &json!("https://a.test")).unwrap();
        assert_eq!(state, valid_state());
        assert_eq!(bridge.host.invoked[0].0, CH_NAVIGATE);
        assert_eq!(
            bridge.host.invoked[0].1[0],
            json!({ "browserId": "browser-1", "address": "https://a.test" })
        );

        bridge.host.queue(json!({ "bad": true }));
        assert_eq!(
            bridge.browser_navigate(&json!("browser-1"), &json!("https://a.test")).unwrap_err(),
            "browser-navigate: invalid response"
        );
    }

    #[core::prelude::v1::test]
    fn open_local_file_keeps_only_non_empty_suffixes() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        bridge.host.queue(Value::Null);
        bridge
            .browser_open_local_file(&json!("browser-1"), &json!("file:///a.html"), Some(&json!(7)))
            .unwrap();
        assert_eq!(
            bridge.host.invoked[0].1[0],
            json!({ "browserId": "browser-1", "address": "file:///a.html" })
        );
        bridge.host.queue(Value::Null);
        bridge
            .browser_open_local_file(&json!("browser-1"), &json!("file:///a.html"), Some(&json!("#hash")))
            .unwrap();
        assert_eq!(
            bridge.host.invoked[1].1[0],
            json!({ "browserId": "browser-1", "address": "file:///a.html", "urlSuffix": "#hash" })
        );
        assert_eq!(
            bridge.browser_open_local_file(&json!("bad id"), &json!("file:///a.html"), None).unwrap_err(),
            "browser-open-local-file: invalid request"
        );
    }

    #[core::prelude::v1::test]
    fn history_calls_return_the_state_or_empty() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        bridge.host.queue(valid_state());
        assert_eq!(bridge.browser_back(&json!("browser-1")).unwrap(), valid_state());
        assert_eq!(bridge.host.invoked[0].0, CH_BACK);
        bridge.host.queue(json!("invalid"));
        assert_eq!(bridge.browser_reload(&json!("browser-1")).unwrap(), empty_browser_state_value());
        assert_eq!(bridge.browser_forward(&json!(2)).unwrap(), empty_browser_state_value());
        assert_eq!(bridge.host.invoked.len(), 2);
    }

    #[core::prelude::v1::test]
    fn find_and_print_validate_requests() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        assert_eq!(
            bridge.browser_find(&json!("browser-1"), &json!("text"), None, Some(true)).unwrap_err(),
            "browser-find: invalid request"
        );
        bridge.host.queue(Value::Null);
        bridge
            .browser_find(&json!("browser-1"), &json!("text"), Some(true), Some(false))
            .unwrap();
        assert_eq!(bridge.host.invoked[0].0, CH_FIND);
        assert_eq!(
            bridge.host.invoked[0].1[0],
            json!({ "browserId": "browser-1", "text": "text", "forward": true, "findNext": false })
        );
        assert!(!bridge.browser_print(&json!("bad id")).unwrap());
        bridge.host.queue(json!(true));
        assert!(bridge.browser_print(&json!("browser-1")).unwrap());
        bridge.host.queue(json!(false));
        assert!(!bridge.browser_print(&json!("browser-1")).unwrap());
    }

    #[core::prelude::v1::test]
    fn device_mode_and_zoom_requests_validate() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        assert_eq!(
            bridge.browser_set_device_mode(&json!("browser-1"), &json!({"enabled": true})).unwrap(),
            empty_browser_state_value()
        );
        assert!(bridge.host.invoked.is_empty());
        bridge.host.queue(valid_state());
        let state = bridge
            .browser_set_device_mode(&json!("browser-1"), &json!({"enabled": false}))
            .unwrap();
        assert_eq!(state, valid_state());
        assert_eq!(
            bridge.host.invoked[0].1[0],
            json!({ "browserId": "browser-1", "request": { "enabled": false } })
        );
        assert_eq!(
            bridge.browser_zoom(&json!("browser-1"), &json!("in")).unwrap(),
            empty_browser_state_value()
        );
        bridge.host.queue(valid_state());
        bridge.browser_zoom(&json!("browser-1"), &json!("out")).unwrap();
        assert_eq!(
            bridge.host.invoked.last().unwrap().1[0],
            json!({ "browserId": "browser-1", "action": "out" })
        );
    }

    #[core::prelude::v1::test]
    fn annotation_requests_validate_and_send() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        assert_eq!(
            bridge.browser_pick_annotation(&json!("browser-1"), &json!({})).unwrap_err(),
            "Invalid annotation request"
        );
        let options = json!({
            "borderColor": "red", "ancestorColor": "blue", "fillColor": "rgba(0,0,0,0.1)",
            "borderRadius": "0px", "transitionDuration": "0s", "transitionTiming": "linear",
            "labelColor": "#fff", "labelFont": "sans", "labelFontSize": "11px",
            "labelPadding": "2px", "labelGap": "4px", "labelMaxWidth": "100px", "regionLabel": "R",
            "ordinal": 3, "extra": 1,
        });
        bridge.host.queue(json!({ "capture": {} }));
        let result = bridge.browser_pick_annotation(&json!("browser-1"), &options).unwrap();
        assert_eq!(result, json!({ "capture": {} }));
        let sent = &bridge.host.invoked[0].1[0];
        assert_eq!(sent["browserId"], json!("browser-1"));
        assert_eq!(sent["options"]["ordinal"], json!(3));
        assert!(sent["options"].get("extra").is_none());

        bridge.browser_cancel_annotation_pick(&json!("browser-1"));
        assert_eq!(bridge.host.sent[0].0, CH_CANCEL_ANNOTATION_PICK);
        assert_eq!(
            bridge
                .browser_complete_annotation_capture(&json!("bc_1"), &json!("done"))
                .unwrap_err(),
            "Invalid annotation completion request"
        );
        bridge.host.queue(Value::Null);
        bridge
            .browser_complete_annotation_capture(&json!("bc_1"), &json!("commit"))
            .unwrap();
        assert_eq!(
            bridge.host.invoked[1].1[0],
            json!({ "id": "bc_1", "action": "commit" })
        );
        bridge.host.queue(Value::Null);
        bridge.browser_collect_annotation_assets(&json!(["a_1", "b-2"])).unwrap();
        assert_eq!(bridge.host.invoked[2].1[0], json!(["a_1", "b-2"]));
        assert_eq!(
            bridge.browser_read_annotation_asset(&json!("bad id")).unwrap_err(),
            "Invalid annotation asset id"
        );
        bridge.host.queue(json!({"data":"x"}));
        assert_eq!(
            bridge.browser_read_annotation_asset(&json!("a_1")).unwrap(),
            json!({"data":"x"})
        );
    }

    #[core::prelude::v1::test]
    fn receipt_calls_validate_and_filter() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        assert_eq!(bridge.browser_read_receipt(&json!("s_1"), &json!("bad")).unwrap(), None);
        assert!(bridge.host.invoked.is_empty());
        bridge.host.queue(json!({
            "id": "r-0123456789ab", "mimeType": "image/jpeg", "data": "abc", "width": 10, "height": 20
        }));
        assert!(bridge.browser_read_receipt(&json!("s_1"), &json!("r-0123456789ab")).unwrap().is_some());
        bridge.host.queue(json!({ "id": "bad" }));
        assert_eq!(bridge.browser_read_receipt(&json!("s_1"), &json!("r-0123456789ab")).unwrap(), None);
        bridge.browser_delete_receipts(&json!("bad session")).unwrap();
        assert_eq!(bridge.host.invoked.len(), 2);
        bridge.host.queue(Value::Null);
        bridge.browser_delete_receipts(&json!("s_1")).unwrap();
        assert_eq!(bridge.host.invoked[2].0, CH_DELETE_RECEIPTS);
        bridge.browser_copy_receipts(&json!("s_1"), &json!("s_2")).unwrap();
        bridge.browser_copy_receipts(&json!("s_1"), &json!("bad id")).unwrap();
        assert_eq!(bridge.host.invoked.len(), 4);
        assert_eq!(
            bridge.browser_show_annotation(&json!("a_1"), &json!(0), &json!(true)).unwrap_err(),
            "Invalid annotation marker request"
        );
        bridge.host.queue(json!({"located": true}));
        assert_eq!(
            bridge.browser_show_annotation(&json!("a_1"), &json!(2), &json!(true)).unwrap(),
            json!({"located": true})
        );
        bridge.browser_hide_annotation(&json!("bad id"));
        assert!(bridge.host.sent.is_empty());
        bridge.browser_hide_annotation(&json!("a_1"));
        assert_eq!(bridge.host.sent[0].0, CH_HIDE_ANNOTATION);
    }

    #[core::prelude::v1::test]
    fn site_calls_normalize_info_and_validate() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        let site = json!({
            "origin": "https://Example.test:443/path",
            "lastVisitedAt": 12,
            "permissions": { "camera": "allow" },
            "cookieCount": 3,
            "extra": 1
        });
        bridge.host.queue(site.clone());
        let info = bridge.browser_get_site(&json!("https://example.test/x")).unwrap();
        assert_eq!(
            info,
            json!({
                "origin": "https://example.test",
                "lastVisitedAt": 12.0,
                "permissions": { "camera": "allow" },
                "cookieCount": 3
            })
        );
        assert_eq!(bridge.host.invoked[0].1, vec![json!("https://example.test")]);
        assert_eq!(bridge.browser_get_site(&json!("not a url")).unwrap_err(), "Invalid site");

        bridge.host.queue(json!([site.clone()]));
        let sites = bridge.browser_get_sites().unwrap();
        assert_eq!(sites.as_array().unwrap().len(), 1);
        bridge.host.queue(json!({}));
        assert_eq!(bridge.browser_get_sites().unwrap_err(), "Invalid site settings response");

        bridge.host.queue(site.clone());
        let site = bridge
            .browser_set_site_permission(&json!("https://example.test"), &json!("camera"), &json!("block"))
            .unwrap();
        assert_eq!(site["cookieCount"], json!(3));
        assert_eq!(
            bridge.host.invoked.last().unwrap().1[0],
            json!({ "origin": "https://example.test", "permission": "camera", "setting": "block" })
        );
        assert_eq!(
            bridge
                .browser_set_site_permission(&json!("https://example.test"), &json!("nope"), &json!("block"))
                .unwrap_err(),
            "Invalid site permission"
        );

        bridge.host.queue(json!(["camera", "camera", "microphone"]));
        assert_eq!(
            bridge.browser_get_system_permission_states().unwrap(),
            json!(["camera", "microphone"])
        );
        assert_eq!(
            bridge.browser_open_system_permission_settings(&json!("nope")).unwrap_err(),
            "Invalid system permission settings request"
        );
    }

    #[core::prelude::v1::test]
    fn data_download_and_preference_calls_validate() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        let snapshot = json!({
            "history": [],
            "preferences": {
                "agentControl": false, "subagentControl": false, "agentLocalFiles": false,
                "searchEngine": "google", "autoplay": "block", "sound": "muted",
                "askWhereToSave": true, "defaultZoomFactor": 1.0, "customUserAgent": null,
                "userAgentPresets": []
            },
            "defaultUserAgent": "Mozilla/5.0"
        });
        bridge.host.queue(snapshot.clone());
        assert_eq!(bridge.browser_get_data().unwrap(), snapshot);
        bridge.host.queue(json!({}));
        assert_eq!(bridge.browser_get_data().unwrap_err(), "browser-get-data: invalid response");

        assert_eq!(
            bridge.browser_update_preferences(&json!({ "unknown": 1 })).unwrap_err(),
            "browser-update-preferences: invalid request"
        );
        bridge.host.queue(snapshot.clone());
        assert_eq!(bridge.browser_update_preferences(&json!({ "agentControl": true })).unwrap(), snapshot);
        assert_eq!(
            bridge.browser_clear_history().unwrap_err(),
            "browser-clear-history: invalid response"
        );

        assert_eq!(
            bridge.browser_open_download(&json!("d1"), &json!("bogus")).unwrap_err(),
            "browser-open-download: invalid request"
        );
        bridge.host.queue(json!(true));
        assert!(bridge.browser_open_download(&json!("d1"), &json!("open")).unwrap());
        assert_eq!(
            bridge.host.invoked.last().unwrap().1[0],
            json!({ "id": "d1", "action": "open" })
        );
        bridge.host.queue(json!([
            { "id": "d1", "url": "https://a.test/x", "filename": "x", "state": "completed",
              "startedAt": 1, "receivedBytes": 1, "totalBytes": 1, "active": false }
        ]));
        assert_eq!(bridge.browser_get_downloads().unwrap().as_array().unwrap().len(), 1);
        bridge.host.queue(json!([{ "id": "d1" }]));
        assert_eq!(bridge.browser_get_downloads().unwrap_err(), "browser-get-downloads: invalid response");
        assert_eq!(bridge.browser_remove_download(&json!("")).unwrap_err(), "browser-remove-download: invalid request");
        bridge.host.queue(json!(true));
        assert!(bridge.browser_remove_download(&json!("d1")).unwrap());
        bridge.browser_watch_downloads(&json!("yes"));
        bridge.browser_watch_downloads(&json!(true));
        assert_eq!(bridge.host.sent[0].0, CH_WATCH_DOWNLOADS);
        assert_eq!(bridge.host.sent.len(), 1);
    }

    fn valid_control_config() -> Value {
        let mut activities = serde_json::Map::new();
        for name in [
            "reading", "inspecting", "capturing", "clicking", "hovering", "typing", "pressing",
            "selecting", "checking", "scrolling", "dragging", "navigating", "waiting", "answering",
        ] {
            activities.insert(name.to_string(), json!("Label"));
        }
        json!({
            "controls": [],
            "labels": {
                "running": "Running",
                "elapsed": "Elapsed",
                "takeover": "Take over",
                "takeoverHint": "Hint",
                "pointer": "Pointer",
                "typing": "Typing",
                "key": "Key",
                "scrolling": "Scrolling",
                "activityTarget": "Target",
                "activities": Value::Object(activities),
            },
            "colorScheme": "light",
            "reducedMotion": false,
        })
    }

    #[core::prelude::v1::test]
    fn visibility_bounds_and_controls_send_validated_payloads() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        bridge.browser_set_bounds(&json!("browser-1"), &json!({"x": 1.4, "y": 2.6, "width": 10, "height": 20}));
        assert_eq!(
            bridge.host.sent[0],
            (CH_SET_BOUNDS.to_string(), json!({
                "browserId": "browser-1", "bounds": { "x": 1.0, "y": 3.0, "width": 10.0, "height": 20.0 }
            }))
        );
        bridge.browser_set_bounds(&json!("bad id"), &json!({"x": 0, "y": 0, "width": 10, "height": 20}));
        assert_eq!(bridge.host.sent.len(), 1);
        bridge.browser_set_visible(&json!("browser-1"), &json!(true));
        assert_eq!(
            bridge.host.sent[1],
            (CH_SET_VISIBLE.to_string(), json!({ "browserId": "browser-1", "visible": true }))
        );
        bridge.browser_close(&json!("browser-1"));
        assert_eq!(bridge.host.sent[2], (CH_CLOSE.to_string(), json!("browser-1")));
        assert_eq!(
            bridge.browser_set_occluded(&json!("browser-1"), &json!("yes")).unwrap_err(),
            "Invalid browser occlusion request"
        );
        bridge.host.queue(Value::Null);
        bridge.browser_set_occluded(&json!("browser-1"), &json!(true)).unwrap();
        assert_eq!(
            bridge.host.invoked[0].1[0],
            json!({ "browserId": "browser-1", "occluded": true })
        );
        assert_eq!(
            bridge.browser_set_focus_emulation(&json!("browser-1"), &json!("yes")).unwrap_err(),
            "Invalid focus emulation request"
        );
        bridge.host.queue(json!({}));
        assert_eq!(bridge.browser_set_focus_emulation(&json!("browser-1"), &json!(true)).unwrap_err(), "Invalid browser state");
        bridge.browser_set_controls(&json!({"bogus": true}));
        assert_eq!(bridge.host.sent.len(), 3);
        bridge.browser_set_controls(&valid_control_config());
        assert_eq!(bridge.host.sent.len(), 4);
        assert_eq!(bridge.host.sent[3].0, CH_SET_CONTROLS);
    }

    #[core::prelude::v1::test]
    fn overlay_bridge_validates_and_sends() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        bridge.browser_overlay_open_menu(&json!({ "menuId": "m", "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 }, "items": [] }));
        assert!(bridge.host.sent.is_empty());
        bridge.browser_overlay_open_menu(&json!({
            "menuId": "m", "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 },
            "items": [{ "kind": "item", "id": "i", "label": "L" }]
        }));
        assert_eq!(bridge.host.sent[0].0, CH_OVERLAY_OPEN);
        bridge.browser_overlay_close_menu(&json!("bad id"));
        assert_eq!(bridge.host.sent.len(), 1);
        bridge.browser_overlay_close_menu(&json!("m"));
        assert_eq!(bridge.host.sent[1].0, CH_OVERLAY_CLOSE);
        bridge.browser_overlay_open_dialog(&json!({ "dialogId": "d1", "title": "T", "confirmLabel": "OK", "cancelLabel": "C", "closeLabel": "X" }));
        assert_eq!(bridge.host.sent[2].0, CH_OVERLAY_DIALOG_OPEN);
        assert_eq!(bridge.host.sent[2].1["dialogId"], json!("d1"));
        bridge.browser_overlay_open_dialog(&json!({ "dialogId": "bad id" }));
        bridge.browser_overlay_close_dialog(&json!("d1"));
        bridge.browser_overlay_dismiss_dialog(&json!("d1"));
        assert_eq!(bridge.host.sent[3].0, CH_OVERLAY_DIALOG_CLOSE);
        assert_eq!(bridge.host.sent[4].0, CH_OVERLAY_DIALOG_DISMISS);
        bridge.browser_overlay_resolve_host_confirm(&json!({ "requestId": 1, "open": true, "extra": 1 }));
        assert_eq!(bridge.host.sent.len(), 5);
        bridge.browser_overlay_resolve_host_confirm(&json!({ "requestId": 1, "confirmed": true }));
        assert_eq!(bridge.host.sent[5].0, CH_OVERLAY_HOST_CONFIRM_RESULT);
    }

    #[core::prelude::v1::test]
    fn listeners_dispatch_validated_payloads_and_unsubscribe() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        let sub = bridge.on_browser_state(|_browser, _state| {});
        assert_eq!(bridge.host.listeners[0], (CH_STATE.to_string(), 1));
        assert!(bridge.unsubscribe(&sub));
        assert_eq!(bridge.host.removed[0], (CH_STATE.to_string(), 1));

        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen_open = seen.clone();
        let _ = bridge.on_browser_open_link_requested(move |request| {
            seen_open.borrow_mut().push(request);
        });
        let seen_close = seen.clone();
        let _ = bridge.on_browser_close_requested(move |id| {
            seen_close.borrow_mut().push(json!(id));
        });
        let seen_overlay = seen.clone();
        let _ = bridge.on_browser_overlay_action(move |payload| {
            seen_overlay.borrow_mut().push(payload);
        });

        // Dispatch through a fresh listener to exercise payload validation.
        let captured = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let captured_clone = captured.clone();
        let listener = BrowserBridgeListener::State(Box::new(move |browser, state| {
            captured_clone.borrow_mut().push((browser, state));
        }));
        listener.dispatch(&json!({ "browserId": "browser-1", "state": valid_state() }));
        assert_eq!(captured.borrow().len(), 1);
        listener.dispatch(&json!({ "browserId": "browser-1", "state": {} }));
        assert_eq!(captured.borrow().len(), 1);

        let captured_links = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let captured_links_clone = captured_links.clone();
        let open = BrowserBridgeListener::OpenLinkRequested(Box::new(move |request| {
            captured_links_clone.borrow_mut().push(request);
        }));
        open.dispatch(&json!({ "browserId": "browser-1", "url": "javascript:alert(1)" }));
        open.dispatch(&json!({ "browserId": "browser-1", "url": "HTTPS://a.test/x" }));
        assert_eq!(captured_links.borrow().len(), 1);
        assert_eq!(captured_links.borrow()[0]["url"], json!("HTTPS://a.test/x"));

        let closed = BrowserBridgeListener::CloseRequested(Box::new(move |_id| {}));
        closed.dispatch(&json!({ "browserId": "bad id" }));
        let overlay = BrowserBridgeListener::OverlayAction(Box::new(|_| {}));
        overlay.dispatch(&json!({ "menuId": "m", "itemId": "i" }));
        assert!(seen.borrow().is_empty());
    }

    #[core::prelude::v1::test]
    fn sessions_save_and_suspend() {
        let mut bridge = BrowserBridge::new(FakeHost::new(), &[]);
        let sessions = json!([
            { "sessionId": "s1", "tabs": [{ "browserId": "b1", "title": "T" }], "activeBrowserId": "b1", "visible": true }
        ]);
        bridge.host.queue(sessions.clone());
        assert_eq!(bridge.browser_get_sessions().unwrap(), sessions);
        assert_eq!(bridge.browser_save_sessions(&json!([{ "sessionId": "bad id" }])).unwrap_err(), "browser-save-sessions: invalid state");
        bridge.host.queue(Value::Null);
        bridge.browser_save_sessions(&sessions).unwrap();
        assert_eq!(bridge.host.invoked.last().unwrap().0, CH_SAVE_SESSIONS);
        bridge.browser_suspend(&json!("browser-1"));
        assert_eq!(bridge.host.sent[0], (CH_SUSPEND.to_string(), json!("browser-1")));
    }
}
