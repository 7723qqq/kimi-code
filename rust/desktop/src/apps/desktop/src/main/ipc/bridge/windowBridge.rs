//! Port of `apps/desktop/src/main/ipc/bridge/windowBridge.ts` (360 lines).
//!
//! The TS module exports the preload-side window bridge: IPC plumbing plus the
//! pure payload guards it applies to renderer input and bridge replies. Rust
//! keeps the guards, the typed payload shapes and the channel constants; the
//! Electron `ipcRenderer` surface becomes [`WindowBridgeHost`].
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Map;

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/bridge/windowBridge.ts";
pub const TS_LINES: usize = 360;

pub const TS_FUNCTIONS: &[&str] = &[
    "asLinuxNativeTitleBarResult",
    "asCount",
    "asTrayAttentionItem",
    "asTrayRecentSessionItem",
    "asTrayAttention",
    "asJumpListWorkspaces",
    "asLaunchActionPayload",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("LinuxNativeTitleBarResult", "type"),
    ("TrayAttentionItem", "type"),
    ("TrayRecentSessionItem", "type"),
    ("TrayAttention", "type"),
    ("JumpListWorkspace", "type"),
    ("LaunchActionPayload", "type"),
    ("WindowBridge", "type"),
    ("windowBridge", "const"),
];

// `ipcRenderer` channels used by this bridge (see `main/ipc/ipc-channels.ts`).
pub const THEME_CHANNEL: &str = "kimi:theme";
pub const MENU_POPUP_CHANNEL: &str = "kimi:menu-popup";
pub const DOCK_ICON_CHOICE_CHANNEL: &str = "kimi:dock-icon-choice";
pub const MENU_ACTION_CHANNEL: &str = "kimi:menu-action";
pub const SHORTCUT_CHANNEL: &str = "kimi:shortcut";
pub const SET_ONBOARDED_CHANNEL: &str = "kimi:set-onboarded";
pub const IS_FULLSCREEN_CHANNEL: &str = "kimi:is-fullscreen";
pub const SET_FULLSCREEN_CHANNEL: &str = "kimi:set-fullscreen";
pub const FULLSCREEN_CHANGED_CHANNEL: &str = "kimi:fullscreen-changed";
pub const TRAY_ATTENTION_CHANNEL: &str = "kimi:tray-attention";
pub const TRAY_SELECT_SESSION_CHANNEL: &str = "kimi:tray-select-session";
pub const LOCALE_CHANNEL: &str = "kimi:locale";
pub const MENU_SHORTCUT_CHANNEL: &str = "kimi:menu-shortcut";
pub const MENU_SUSPEND_CHANNEL: &str = "kimi:menu-suspend";
pub const MENU_TERMINAL_FOCUS_CHANNEL: &str = "kimi:menu-terminal-focus";
pub const GLOBAL_SHORTCUT_CHANNEL: &str = "kimi:global-shortcut";
pub const GLOBAL_SHORTCUT_SUSPEND_CHANNEL: &str = "kimi:global-shortcut-suspend";
pub const SHOW_WINDOW_CHANNEL: &str = "kimi:show-window";
pub const HIDE_WINDOW_CHANNEL: &str = "kimi:hide-window";
pub const SELECTION_CONTEXT_MENU_CHANNEL: &str = "kimi:selection-context-menu";
pub const JUMP_LIST_CHANNEL: &str = "kimi:jump-list";
pub const LAUNCH_ACTION_CHANNEL: &str = "kimi:launch-action";
pub const QUIT_CONFIRM_CHANNEL: &str = "kimi:quit-confirm";
pub const QUIT_CONFIRM_CANCEL_CHANNEL: &str = "kimi:quit-confirm-cancel";
pub const QUIT_CONFIRM_RESPONSE_CHANNEL: &str = "kimi:quit-confirm-response";
pub const DEEP_LINK_AUTH_CHANNEL: &str = "kimi:deep-link-auth";
pub const VIBRANCY_CHANNEL: &str = "kimi:vibrancy";
pub const GET_VIBRANCY_CHANNEL: &str = "kimi:get-vibrancy";
pub const LINUX_NATIVE_TITLEBAR_CHANNEL: &str = "kimi:linux-native-titlebar";
pub const SESSION_LINKS_ARG: &str = "--kimi-session-links";

/// `sessionLinksSupported`: the renderer launch argument is present.
pub fn session_links_supported(argv: &[String]) -> bool {
    argv.iter().any(|arg| arg == SESSION_LINKS_ARG)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinuxNativeTitleBarStatus {
    Relaunching,
    Cancelled,
    Unavailable,
    Error,
}

impl LinuxNativeTitleBarStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Relaunching => "relaunching",
            Self::Cancelled => "cancelled",
            Self::Unavailable => "unavailable",
            Self::Error => "error",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "relaunching" => Some(Self::Relaunching),
            "cancelled" => Some(Self::Cancelled),
            "unavailable" => Some(Self::Unavailable),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinuxNativeTitleBarResult {
    pub status: LinuxNativeTitleBarStatus,
}

impl LinuxNativeTitleBarResult {
    pub fn unavailable() -> Self {
        Self { status: LinuxNativeTitleBarStatus::Unavailable }
    }
}

/// `asLinuxNativeTitleBarResult`: only a known status string is accepted.
pub fn as_linux_native_title_bar_result(value: &Value) -> Option<LinuxNativeTitleBarResult> {
    let candidate = value.as_object()?;
    let status = LinuxNativeTitleBarStatus::from_str(candidate.get("status")?.as_str()?)?;
    Some(LinuxNativeTitleBarResult { status })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrayAttentionItem {
    pub sessionId: String,
    pub title: String,
    pub unread: bool,
    pub approvals: f64,
    pub questions: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayRecentSessionItem {
    pub sessionId: String,
    pub title: String,
    pub workspaceName: String,
    pub updatedAt: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrayAttention {
    pub unread: f64,
    pub approvals: f64,
    pub questions: f64,
    pub items: Vec<TrayAttentionItem>,
    pub recentItems: Vec<TrayRecentSessionItem>,
}

/// `asCount`: a finite number `>= 0` (kept as the original JSON number).
fn as_count(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_f64)
        .is_some_and(|number| number.is_finite() && number >= 0.0)
}

pub fn as_tray_attention_item(value: &Value) -> Option<TrayAttentionItem> {
    let candidate = value.as_object()?;
    let sessionId = candidate.get("sessionId").and_then(Value::as_str)?;
    if sessionId.is_empty() {
        return None;
    }
    let title = candidate.get("title").and_then(Value::as_str)?;
    let unread = candidate.get("unread").and_then(Value::as_bool)?;
    if !as_count(candidate.get("approvals")) || !as_count(candidate.get("questions")) {
        return None;
    }
    Some(TrayAttentionItem {
        sessionId: sessionId.to_string(),
        title: title.to_string(),
        unread,
        approvals: candidate.get("approvals").and_then(Value::as_f64)?,
        questions: candidate.get("questions").and_then(Value::as_f64)?,
    })
}

pub fn as_tray_recent_session_item(value: &Value) -> Option<TrayRecentSessionItem> {
    let candidate = value.as_object()?;
    let sessionId = candidate.get("sessionId").and_then(Value::as_str)?;
    if sessionId.is_empty() {
        return None;
    }
    Some(TrayRecentSessionItem {
        sessionId: sessionId.to_string(),
        title: candidate.get("title").and_then(Value::as_str)?.to_string(),
        workspaceName: candidate.get("workspaceName").and_then(Value::as_str)?.to_string(),
        updatedAt: candidate.get("updatedAt").and_then(Value::as_str)?.to_string(),
    })
}

/// `asTrayAttention`: every count is a non-negative finite number and every
/// item of both lists validates.
pub fn as_tray_attention(value: &Value) -> Option<TrayAttention> {
    let candidate = value.as_object()?;
    if !as_count(candidate.get("unread")) || !as_count(candidate.get("approvals")) || !as_count(candidate.get("questions")) {
        return None;
    }
    let items = candidate
        .get("items")?
        .as_array()?
        .iter()
        .map(as_tray_attention_item)
        .collect::<Option<Vec<_>>>()?;
    let recentItems = candidate
        .get("recentItems")?
        .as_array()?
        .iter()
        .map(as_tray_recent_session_item)
        .collect::<Option<Vec<_>>>()?;
    Some(TrayAttention {
        unread: candidate.get("unread").and_then(Value::as_f64)?,
        approvals: candidate.get("approvals").and_then(Value::as_f64)?,
        questions: candidate.get("questions").and_then(Value::as_f64)?,
        items,
        recentItems,
    })
}

/// Reuses `main/shell/jump-list.ts`'s `JumpListWorkspace`.
pub type JumpListWorkspace = crate::apps::desktop::src::main::shell::jump_list::JumpListWorkspace;

/// `asJumpListWorkspaces` (bridge-local copy): any malformed entry rejects the
/// whole list; every root is non-empty.
pub fn as_jump_list_workspaces(value: &Value) -> Option<Vec<JumpListWorkspace>> {
    value
        .as_array()?
        .iter()
        .map(|item| {
            let candidate = item.as_object()?;
            let name = candidate.get("name")?.as_str()?;
            let root = candidate.get("root")?.as_str()?;
            if root.is_empty() {
                return None;
            }
            Some(JumpListWorkspace { name: name.to_string(), root: root.to_string() })
        })
        .collect()
}

/// Reuses `renderer/composables/useJumpList.ts`'s `LaunchActionPayload`.
pub type LaunchActionPayload = crate::apps::desktop::src::renderer::composables::useJumpList::LaunchActionPayload;

/// `asLaunchActionPayload`: each action variant validates its own fields;
/// `newChat` must be absent or a boolean, `pr` a positive safe integer.
pub fn as_launch_action_payload(value: &Value) -> Option<LaunchActionPayload> {
    let candidate = value.as_object()?;
    let action = candidate.get("action").and_then(Value::as_str)?;
    match action {
        "new-chat" => Some(LaunchActionPayload::NewChat),
        "open-session" => {
            let session_id = candidate.get("sessionId").and_then(Value::as_str)?;
            if session_id.is_empty() {
                return None;
            }
            Some(LaunchActionPayload::OpenSession { session_id: session_id.to_string() })
        }
        "open-settings" => {
            let tab = candidate.get("tab").and_then(Value::as_str)?;
            if tab.is_empty() {
                return None;
            }
            Some(LaunchActionPayload::OpenSettings { tab: tab.to_string() })
        }
        "open-workspace" => {
            let root = candidate.get("root").and_then(Value::as_str)?;
            if root.is_empty() {
                return None;
            }
            let new_chat = match candidate.get("newChat") {
                None => None,
                Some(Value::Bool(flag)) => Some(*flag),
                Some(_) => return None,
            };
            Some(LaunchActionPayload::OpenWorkspace { root: root.to_string(), new_chat })
        }
        "pr-preview" => {
            let pr = candidate.get("pr")?.as_f64()?;
            if !(pr.is_finite() && pr.fract() == 0.0 && pr.abs() <= 9_007_199_254_740_991.0 && pr > 0.0) {
                return None;
            }
            Some(LaunchActionPayload::PrPreview { pr: pr as u64 })
        }
        _ => None,
    }
}

/// A quit-confirm request as the bridge forwards it to `cb`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuitConfirmRequest {
    pub requestId: u64,
    pub reasons: Vec<QuitBlockReason>,
    pub details: QuitConfirmDetails,
}

/// `onQuitConfirm` payload handling: a non-integer request id is dropped,
/// unknown reasons are filtered out and details are normalized.
pub fn parse_quit_confirm(request_id: &Value, reasons: &Value, details: &Value) -> Option<QuitConfirmRequest> {
    let requestId = valid_request_id(request_id)?;
    let reasons = match reasons.as_array() {
        Some(list) => list
            .iter()
            .filter_map(|reason| match reason.as_str() {
                Some("busy") => Some(QuitBlockReason::Busy),
                Some("remote-control") => Some(QuitBlockReason::RemoteControl),
                _ => None,
            })
            .collect(),
        None => Vec::new(),
    };
    Some(QuitConfirmRequest { requestId, reasons, details: as_quit_confirm_details(Some(details)) })
}

/// `onQuitConfirmCancel` / `respondQuitConfirm` request-id guard
/// (`Number.isInteger`). JS ids are doubles; the Rust id is a `u64`, so ids
/// that are negative or beyond `u64` are not representable and are rejected.
pub fn valid_request_id(request_id: &Value) -> Option<u64> {
    let requestId = request_id.as_f64()?;
    if requestId.is_finite() && requestId.fract() == 0.0 && (0.0..=u64::MAX as f64).contains(&requestId) {
        Some(requestId as u64)
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitConfirmChoice {
    Quit,
    Cancel,
    Unavailable,
}

impl QuitConfirmChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quit => "quit",
            Self::Cancel => "cancel",
            Self::Unavailable => "unavailable",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "quit" => Some(Self::Quit),
            "cancel" => Some(Self::Cancel),
            "unavailable" => Some(Self::Unavailable),
            _ => None,
        }
    }
}

/// `respondQuitConfirm` payload: `None` for an invalid choice or request id;
/// `continueSessions` is true only for an explicit `true`.
pub fn quit_confirm_response(choice: &Value, request_id: &Value, continue_sessions: &Value) -> Option<Value> {
    let choice = QuitConfirmChoice::from_str(choice.as_str()?)?;
    let requestId = valid_request_id(request_id)?;
    Some(json!({
        "choice": choice.as_str(),
        "requestId": requestId,
        "continueSessions": continue_sessions == &Value::Bool(true),
    }))
}

/// `setGlobalShortcut` request guard: `(action, binding)` or the `invalid`
/// failure the TS returns without invoking IPC.
pub fn global_shortcut_request(action: &Value, binding: &Value) -> Result<(String, Option<String>), GlobalShortcutResult> {
    let action = action.as_str().ok_or(GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Invalid))?;
    let binding = match binding {
        Value::Null => None,
        Value::String(binding) => Some(binding.clone()),
        _ => return Err(GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Invalid)),
    };
    Ok((action.to_string(), binding))
}

/// `setGlobalShortcut` reply: an unparsable result defaults to `conflicted`.
pub fn global_shortcut_reply(value: &Value) -> GlobalShortcutResult {
    as_global_shortcut_result(value).unwrap_or(GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Conflicted))
}

/// `setGlobalShortcutSuspended`: non-boolean input short-circuits to false,
/// otherwise only a `true` reply counts.
pub fn global_shortcut_suspended(suspended: &Value, reply: impl FnOnce(bool) -> Value) -> bool {
    let Some(suspended) = suspended.as_bool() else {
        return false;
    };
    reply(suspended) == Value::Bool(true)
}

/// `setMenuShortcuts`: a plain object (not null, not an array) is forwarded;
/// entries stay protocol data (`string | null` bindings).
pub fn menu_shortcuts_bindings(bindings: &Value) -> Option<Map<String, Value>> {
    bindings.as_object().cloned()
}

/// `setTheme` / `setDockIconChoice` / `setLocale` allowed values.
pub fn valid_theme(scheme: &str) -> bool {
    matches!(scheme, "light" | "dark" | "system")
}

pub fn valid_dock_icon_choice(choice: &str) -> bool {
    matches!(choice, "light" | "dark")
}

pub fn valid_locale(locale: &str) -> bool {
    matches!(locale, "en" | "zh")
}

/// `onFullscreenChanged` payload: `flag === true`.
pub fn fullscreen_flag(flag: &Value) -> bool {
    flag == &Value::Bool(true)
}

/// `onTraySelectSession` payload: a non-empty session id string.
pub fn tray_selected_session(session_id: &Value) -> Option<String> {
    session_id.as_str().filter(|session_id| !session_id.is_empty()).map(str::to_string)
}

/// `getVibrancy`: anything but an explicit `false` replies reads as enabled.
pub fn vibrancy_reply(value: &Value) -> bool {
    value != &Value::Bool(false)
}

/// `setLinuxNativeTitleBar`: a non-boolean request is `unavailable` without
/// invoking IPC; an unparsable reply is `unavailable`.
pub fn linux_native_title_bar_request(enabled: &Value, reply: impl FnOnce(bool) -> Value) -> LinuxNativeTitleBarResult {
    let Some(enabled) = enabled.as_bool() else {
        return LinuxNativeTitleBarResult::unavailable();
    };
    as_linux_native_title_bar_result(&reply(enabled)).unwrap_or_else(LinuxNativeTitleBarResult::unavailable)
}

/// The Electron `ipcRenderer` surface the bridge is built on.
pub trait WindowBridgeHost {
    /// `ipcRenderer.send(channel, payload)`.
    fn send(&mut self, channel: &str, payload: Value);
    /// `ipcRenderer.invoke(channel, payload)`.
    fn invoke(&mut self, channel: &str, payload: Value) -> Value;
    /// `ipcRenderer.on(channel, listener)`; returns the listener id used by
    /// `remove_listener`.
    fn on(&mut self, channel: &str, listener: Box<dyn Fn(&[Value])>) -> u64;
    /// The function returned by every `on*` subscription.
    fn remove_listener(&mut self, channel: &str, id: u64);
}

#[derive(Default)]
pub struct DesktopWindowBridgeHost {
    pub sent: Vec<(String, Value)>,
    listeners: std::collections::HashMap<String, Vec<(u64, Box<dyn Fn(&[Value])>)>>,
    next_id: u64,
}

impl WindowBridgeHost for DesktopWindowBridgeHost {
    fn send(&mut self, channel: &str, payload: Value) {
        self.sent.push((channel.to_string(), payload));
    }
    fn invoke(&mut self, _channel: &str, _payload: Value) -> Value {
        Value::Null
    }
    fn on(&mut self, channel: &str, listener: Box<dyn Fn(&[Value])>) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.listeners.entry(channel.to_string()).or_default().push((id, listener));
        id
    }
    fn remove_listener(&mut self, channel: &str, id: u64) {
        if let Some(list) = self.listeners.get_mut(channel) {
            list.retain(|(existing, _)| *existing != id);
        }
    }
}

/// The `windowBridge` object: every method's logic over a [`WindowBridgeHost`].
pub struct WindowBridge<'a, H: WindowBridgeHost> {
    pub sessionLinksSupported: bool,
    host: &'a mut H,
}

impl<'a, H: WindowBridgeHost> WindowBridge<'a, H> {
    pub fn new(host: &'a mut H, argv: &[String]) -> Self {
        Self { sessionLinksSupported: session_links_supported(argv), host }
    }

    pub fn set_theme(&mut self, scheme: &str) {
        if valid_theme(scheme) {
            self.host.send(THEME_CHANNEL, json!(scheme));
        }
    }

    pub fn popup_windows_menu(&mut self, request: &Value) -> Value {
        self.host.invoke(MENU_POPUP_CHANNEL, request.clone())
    }

    pub fn set_dock_icon_choice(&mut self, choice: &str) {
        if valid_dock_icon_choice(choice) {
            self.host.send(DOCK_ICON_CHOICE_CHANNEL, json!(choice));
        }
    }

    pub fn on_menu_action(&mut self, cb: Box<dyn Fn(&str)>) -> u64 {
        self.host.on(MENU_ACTION_CHANNEL, Box::new(move |args: &[Value]| {
            if let Some(id) = args.get(1).and_then(Value::as_str) {
                cb(id);
            }
        }))
    }

    pub fn on_shortcut(&mut self, cb: Box<dyn Fn(&str)>) -> u64 {
        self.host.on(SHORTCUT_CHANNEL, Box::new(move |args: &[Value]| {
            if let Some(accel) = args.get(1).and_then(Value::as_str) {
                cb(accel);
            }
        }))
    }

    pub fn set_onboarded(&mut self) {
        self.host.send(SET_ONBOARDED_CHANNEL, Value::Null);
    }

    pub fn is_fullscreen(&mut self) -> Value {
        self.host.invoke(IS_FULLSCREEN_CHANNEL, Value::Null)
    }

    pub fn set_fullscreen(&mut self, fullscreen: &Value) {
        if let Some(fullscreen) = fullscreen.as_bool() {
            self.host.send(SET_FULLSCREEN_CHANNEL, json!(fullscreen));
        }
    }

    pub fn on_fullscreen_changed(&mut self, cb: Box<dyn Fn(bool)>) -> u64 {
        self.host.on(FULLSCREEN_CHANGED_CHANNEL, Box::new(move |args: &[Value]| {
            let flag = args.get(1).cloned().unwrap_or(Value::Null);
            cb(fullscreen_flag(&flag));
        }))
    }

    pub fn set_tray_attention(&mut self, attention: &Value) {
        if as_tray_attention(attention).is_some() {
            self.host.send(TRAY_ATTENTION_CHANNEL, attention.clone());
        }
    }

    pub fn on_tray_select_session(&mut self, cb: Box<dyn Fn(&str)>) -> u64 {
        self.host.on(TRAY_SELECT_SESSION_CHANNEL, Box::new(move |args: &[Value]| {
            if let Some(session_id) = args.get(1).and_then(tray_selected_session) {
                cb(&session_id);
            }
        }))
    }

    pub fn set_locale(&mut self, locale: &str) {
        if valid_locale(locale) {
            self.host.send(LOCALE_CHANNEL, json!(locale));
        }
    }

    pub fn set_menu_shortcuts(&mut self, bindings: &Value) {
        if let Some(bindings) = menu_shortcuts_bindings(bindings) {
            self.host.send(MENU_SHORTCUT_CHANNEL, Value::Object(bindings));
        }
    }

    pub fn set_menu_suspended(&mut self, suspended: &Value) {
        if let Some(suspended) = suspended.as_bool() {
            self.host.send(MENU_SUSPEND_CHANNEL, json!(suspended));
        }
    }

    pub fn set_terminal_menu_focus(&mut self, focused: &Value) {
        if let Some(focused) = focused.as_bool() {
            self.host.send(MENU_TERMINAL_FOCUS_CHANNEL, json!(focused));
        }
    }

    pub fn set_global_shortcut(&mut self, action: &Value, binding: &Value) -> GlobalShortcutResult {
        let (action, binding) = match global_shortcut_request(action, binding) {
            Ok(request) => request,
            Err(result) => return result,
        };
        let reply = self.host.invoke(GLOBAL_SHORTCUT_CHANNEL, json!({ "action": action, "binding": binding }));
        global_shortcut_reply(&reply)
    }

    pub fn set_global_shortcut_suspended(&mut self, suspended: &Value) -> bool {
        let Some(suspended) = suspended.as_bool() else {
            return false;
        };
        let reply = self.host.invoke(GLOBAL_SHORTCUT_SUSPEND_CHANNEL, json!(suspended));
        reply == Value::Bool(true)
    }

    pub fn show_window(&mut self) {
        self.host.send(SHOW_WINDOW_CHANNEL, Value::Null);
    }

    pub fn hide_window(&mut self) {
        self.host.send(HIDE_WINDOW_CHANNEL, Value::Null);
    }

    pub fn show_selection_context_menu(&mut self, selection_text: &str) {
        self.host.send(SELECTION_CONTEXT_MENU_CHANNEL, json!(selection_text));
    }

    pub fn set_jump_list(&mut self, workspaces: &Value) {
        if as_jump_list_workspaces(workspaces).is_some() {
            self.host.send(JUMP_LIST_CHANNEL, workspaces.clone());
        }
    }

    pub fn on_launch_action(&mut self, cb: Box<dyn Fn(LaunchActionPayload)>) -> u64 {
        self.host.on(LAUNCH_ACTION_CHANNEL, Box::new(move |args: &[Value]| {
            if let Some(action) = args.get(1).and_then(as_launch_action_payload) {
                cb(action);
            }
        }))
    }

    pub fn on_quit_confirm(&mut self, cb: Box<dyn Fn(QuitConfirmRequest)>) -> u64 {
        self.host.on(QUIT_CONFIRM_CHANNEL, Box::new(move |args: &[Value]| {
            let request_id = args.get(1).cloned().unwrap_or(Value::Null);
            let reasons = args.get(2).cloned().unwrap_or(Value::Null);
            let details = args.get(3).cloned().unwrap_or(Value::Null);
            if let Some(request) = parse_quit_confirm(&request_id, &reasons, &details) {
                cb(request);
            }
        }))
    }

    pub fn on_quit_confirm_cancel(&mut self, cb: Box<dyn Fn(u64)>) -> u64 {
        self.host.on(QUIT_CONFIRM_CANCEL_CHANNEL, Box::new(move |args: &[Value]| {
            if let Some(request_id) = args.get(1).and_then(valid_request_id) {
                cb(request_id);
            }
        }))
    }

    pub fn respond_quit_confirm(&mut self, choice: &Value, request_id: &Value, continue_sessions: Option<bool>) {
        let continue_sessions = continue_sessions.map(Value::Bool).unwrap_or(Value::Null);
        if let Some(payload) = quit_confirm_response(choice, request_id, &continue_sessions) {
            self.host.invoke(QUIT_CONFIRM_RESPONSE_CHANNEL, payload);
        }
    }

    pub fn on_deep_link_auth(&mut self, cb: Box<dyn Fn()>) -> u64 {
        self.host.on(DEEP_LINK_AUTH_CHANNEL, Box::new(move |_args: &[Value]| cb()))
    }

    pub fn set_vibrancy(&mut self, enabled: &Value) {
        if let Some(enabled) = enabled.as_bool() {
            self.host.send(VIBRANCY_CHANNEL, json!(enabled));
        }
    }

    pub fn get_vibrancy(&mut self) -> bool {
        vibrancy_reply(&self.host.invoke(GET_VIBRANCY_CHANNEL, Value::Null))
    }

    pub fn set_linux_native_title_bar(&mut self, enabled: &Value) -> LinuxNativeTitleBarResult {
        let Some(enabled) = enabled.as_bool() else {
            return LinuxNativeTitleBarResult::unavailable();
        };
        let reply = self.host.invoke(LINUX_NATIVE_TITLEBAR_CHANNEL, json!(enabled));
        as_linux_native_title_bar_result(&reply).unwrap_or_else(LinuxNativeTitleBarResult::unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    #[derive(Default)]
    struct HostInner {
        sent: Vec<(String, Value)>,
        invoked: Vec<(String, Value)>,
        listeners: HashMap<u64, (String, Box<dyn Fn(&[Value])>)>,
        removed: Vec<(String, u64)>,
        next: u64,
        replies: HashMap<String, Value>,
    }

    #[derive(Clone, Default)]
    struct Host(Rc<RefCell<HostInner>>);

    impl Host {
        fn with_replies(replies: &[(&str, Value)]) -> Self {
            let host = Self::default();
            for (channel, reply) in replies {
                host.0.borrow_mut().replies.insert((*channel).to_string(), reply.clone());
            }
            host
        }

        fn emit(&self, id: u64, args: &[Value]) {
            let guard = self.0.borrow();
            let (_, listener) = guard.listeners.get(&id).unwrap();
            listener(args);
        }
    }

    impl WindowBridgeHost for Host {
        fn send(&mut self, channel: &str, payload: Value) {
            self.0.borrow_mut().sent.push((channel.to_string(), payload));
        }

        fn invoke(&mut self, channel: &str, payload: Value) -> Value {
            let mut guard = self.0.borrow_mut();
            guard.invoked.push((channel.to_string(), payload));
            guard.replies.get(channel).cloned().unwrap_or(Value::Null)
        }

        fn on(&mut self, channel: &str, listener: Box<dyn Fn(&[Value])>) -> u64 {
            let mut guard = self.0.borrow_mut();
            guard.next += 1;
            let id = guard.next;
            guard.listeners.insert(id, (channel.to_string(), listener));
            id
        }

        fn remove_listener(&mut self, channel: &str, id: u64) {
            self.0.borrow_mut().removed.push((channel.to_string(), id));
        }
    }

    fn argv() -> Vec<String> {
        vec!["app".to_string(), SESSION_LINKS_ARG.to_string()]
    }

    #[core::prelude::v1::test]
    fn parses_linux_titlebar_statuses() {
        assert_eq!(
            as_linux_native_title_bar_result(&json!({ "status": "relaunching" })),
            Some(LinuxNativeTitleBarResult { status: LinuxNativeTitleBarStatus::Relaunching })
        );
        assert_eq!(as_linux_native_title_bar_result(&json!({ "status": "error", "extra": 1 })).unwrap().status.as_str(), "error");
        assert_eq!(as_linux_native_title_bar_result(&json!({ "status": "nope" })), None);
        assert_eq!(as_linux_native_title_bar_result(&json!({ "status": 1 })), None);
        assert_eq!(as_linux_native_title_bar_result(&json!({})), None);
        assert_eq!(as_linux_native_title_bar_result(&json!(null)), None);
        assert_eq!(LinuxNativeTitleBarStatus::from_str("cancelled"), Some(LinuxNativeTitleBarStatus::Cancelled));
    }

    #[core::prelude::v1::test]
    fn validates_tray_attention() {
        let attention = json!({
            "unread": 2,
            "approvals": 0,
            "questions": 1.5,
            "items": [
                { "sessionId": "s1", "title": "T", "unread": true, "approvals": 1, "questions": 0 }
            ],
            "recentItems": [
                { "sessionId": "s2", "title": "R", "workspaceName": "w", "updatedAt": "2026-01-01" }
            ]
        });
        let parsed = as_tray_attention(&attention).unwrap();
        assert_eq!(parsed.unread, 2.0);
        assert_eq!(parsed.questions, 1.5);
        assert_eq!(parsed.items.len(), 1);
        assert!(parsed.items[0].unread);
        assert_eq!(parsed.recentItems[0].workspaceName, "w");
        assert_eq!(parsed.items[0].approvals, 1.0);
        assert_eq!(parsed.recentItems[0].sessionId, "s2");

        assert!(as_tray_attention(&json!({ "unread": -1, "approvals": 0, "questions": 0, "items": [], "recentItems": [] })).is_none());
        assert!(as_tray_attention(&json!({ "unread": 0, "approvals": 0, "questions": 0, "items": {}, "recentItems": [] })).is_none());
        assert!(as_tray_attention(&json!({ "unread": 0, "approvals": 0, "questions": 0, "items": [{}], "recentItems": [] })).is_none());
        assert!(as_tray_attention(&json!([])).is_none());

        assert!(as_tray_attention_item(&json!({ "sessionId": "", "title": "T", "unread": true, "approvals": 0, "questions": 0 })).is_none());
        assert!(as_tray_attention_item(&json!({ "sessionId": "s", "title": "T", "unread": 1, "approvals": 0, "questions": 0 })).is_none());
        assert!(as_tray_attention_item(&json!({ "sessionId": "s", "title": "T", "unread": true, "approvals": "1", "questions": 0 })).is_none());
        assert!(as_tray_recent_session_item(&json!({ "sessionId": "s", "title": "T", "workspaceName": "w" })).is_none());
        assert!(as_tray_recent_session_item(&json!({ "sessionId": "s", "title": "T", "workspaceName": "w", "updatedAt": 3 })).is_none());
    }

    #[core::prelude::v1::test]
    fn validates_jump_list_workspaces() {
        let parsed = as_jump_list_workspaces(&json!([{ "name": "a", "root": "C:/a" }])).unwrap();
        assert_eq!(parsed[0].root, "C:/a");
        assert_eq!(as_jump_list_workspaces(&json!([])), Some(Vec::new()));
        assert!(as_jump_list_workspaces(&json!([{ "name": "a", "root": "" }])).is_none());
        assert!(as_jump_list_workspaces(&json!([{ "name": "a", "root": "r" }, null])).is_none());
        assert!(as_jump_list_workspaces(&json!([{ "name": 1, "root": "r" }])).is_none());
        assert!(as_jump_list_workspaces(&json!({ "name": "a" })).is_none());
    }

    #[core::prelude::v1::test]
    fn validates_launch_action_payloads() {
        assert_eq!(as_launch_action_payload(&json!({ "action": "new-chat" })), Some(LaunchActionPayload::NewChat));
        assert_eq!(
            as_launch_action_payload(&json!({ "action": "open-workspace", "root": "/r" })),
            Some(LaunchActionPayload::OpenWorkspace { root: "/r".into(), new_chat: None })
        );
        assert_eq!(
            as_launch_action_payload(&json!({ "action": "open-workspace", "root": "/r", "newChat": true })),
            Some(LaunchActionPayload::OpenWorkspace { root: "/r".into(), new_chat: Some(true) })
        );
        assert_eq!(as_launch_action_payload(&json!({ "action": "open-workspace", "root": "", "newChat": true })), None);
        assert_eq!(as_launch_action_payload(&json!({ "action": "open-workspace", "root": "/r", "newChat": "yes" })), None);
        assert_eq!(
            as_launch_action_payload(&json!({ "action": "open-session", "sessionId": "s" })),
            Some(LaunchActionPayload::OpenSession { session_id: "s".into() })
        );
        assert_eq!(as_launch_action_payload(&json!({ "action": "open-session", "sessionId": "" })), None);
        assert_eq!(
            as_launch_action_payload(&json!({ "action": "open-settings", "tab": "general" })),
            Some(LaunchActionPayload::OpenSettings { tab: "general".into() })
        );
        assert_eq!(as_launch_action_payload(&json!({ "action": "open-settings", "tab": 2 })), None);
        assert_eq!(
            as_launch_action_payload(&json!({ "action": "pr-preview", "pr": 12 })),
            Some(LaunchActionPayload::PrPreview { pr: 12 })
        );
        assert_eq!(as_launch_action_payload(&json!({ "action": "pr-preview", "pr": 0 })), None);
        assert_eq!(as_launch_action_payload(&json!({ "action": "pr-preview", "pr": 1.5 })), None);
        assert_eq!(as_launch_action_payload(&json!({ "action": "pr-preview", "pr": "1" })), None);
        assert_eq!(as_launch_action_payload(&json!({ "action": "nope" })), None);
        assert_eq!(as_launch_action_payload(&json!("new-chat")), None);
    }

    #[core::prelude::v1::test]
    fn parses_quit_confirm_payloads() {
        let request = parse_quit_confirm(
            &json!(7),
            &json!(["busy", "other", "remote-control", 3]),
            &json!({ "purpose": "restart", "sessionTitles": ["a", 1] }),
        )
        .unwrap();
        assert_eq!(request.requestId, 7);
        assert_eq!(request.reasons, vec![QuitBlockReason::Busy, QuitBlockReason::RemoteControl]);
        assert_eq!(request.details.purpose, QuitConfirmPurpose::Restart);
        assert_eq!(request.details.session_titles, vec!["a"]);

        let no_reasons = parse_quit_confirm(&json!(1), &json!("busy"), &json!(null)).unwrap();
        assert!(no_reasons.reasons.is_empty());
        assert_eq!(no_reasons.details.purpose, QuitConfirmPurpose::Quit);
        assert_eq!(parse_quit_confirm(&json!(1.5), &json!([]), &json!({})), None);
        assert_eq!(parse_quit_confirm(&json!("1"), &json!([]), &json!({})), None);
        assert_eq!(valid_request_id(&json!(3)), Some(3));
        assert_eq!(valid_request_id(&json!(3.2)), None);
        assert_eq!(valid_request_id(&json!(-1)), None);
        assert_eq!(valid_request_id(&json!(null)), None);
    }

    #[core::prelude::v1::test]
    fn builds_quit_confirm_response() {
        assert_eq!(
            quit_confirm_response(&json!("quit"), &json!(4), &json!(true)),
            Some(json!({ "choice": "quit", "requestId": 4, "continueSessions": true }))
        );
        assert_eq!(
            quit_confirm_response(&json!("cancel"), &json!(4), &Value::Null),
            Some(json!({ "choice": "cancel", "requestId": 4, "continueSessions": false }))
        );
        assert_eq!(quit_confirm_response(&json!("maybe"), &json!(4), &Value::Null), None);
        assert_eq!(quit_confirm_response(&json!("quit"), &json!(1.5), &Value::Null), None);
        assert_eq!(QuitConfirmChoice::from_str("unavailable").unwrap().as_str(), "unavailable");
        assert_eq!(QuitConfirmChoice::from_str("other"), None);
    }

    #[core::prelude::v1::test]
    fn guards_global_shortcut_calls() {
        assert_eq!(global_shortcut_request(&json!("toggle"), &json!("Ctrl+K")), Ok(("toggle".into(), Some("Ctrl+K".into()))));
        assert_eq!(global_shortcut_request(&json!("toggle"), &Value::Null), Ok(("toggle".into(), None)));
        assert_eq!(
            global_shortcut_request(&json!(1), &Value::Null),
            Err(GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Invalid))
        );
        assert_eq!(
            global_shortcut_request(&json!("toggle"), &json!(2)),
            Err(GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Invalid))
        );
        assert_eq!(global_shortcut_reply(&json!({ "ok": true })), GlobalShortcutResult::Ok);
        assert_eq!(
            global_shortcut_reply(&json!({ "ok": false, "reason": "channel-disabled" })),
            GlobalShortcutResult::Failed(GlobalShortcutFailureReason::ChannelDisabled)
        );
        assert_eq!(
            global_shortcut_reply(&json!("garbage")),
            GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Conflicted)
        );
        assert!(!global_shortcut_suspended(&json!("no"), |_| json!(true)));
        assert!(global_shortcut_suspended(&json!(true), |flag| json!(flag)));
        assert!(!global_shortcut_suspended(&json!(true), |_| json!("true")));
    }

    #[core::prelude::v1::test]
    fn guards_small_payloads() {
        assert!(valid_theme("light") && valid_theme("dark") && valid_theme("system") && !valid_theme("blue"));
        assert!(valid_dock_icon_choice("light") && !valid_dock_icon_choice("system"));
        assert!(valid_locale("en") && valid_locale("zh") && !valid_locale("ja"));
        assert!(fullscreen_flag(&json!(true)));
        assert!(!fullscreen_flag(&json!(1)));
        assert_eq!(tray_selected_session(&json!("s1")), Some("s1".into()));
        assert_eq!(tray_selected_session(&json!("")), None);
        assert_eq!(tray_selected_session(&json!(3)), None);
        assert!(menu_shortcuts_bindings(&json!({ "a": "Ctrl+A", "b": null })).is_some());
        assert!(menu_shortcuts_bindings(&json!([])).is_none());
        assert!(menu_shortcuts_bindings(&Value::Null).is_none());
        assert!(vibrancy_reply(&json!(true)));
        assert!(vibrancy_reply(&json!(null)));
        assert!(!vibrancy_reply(&json!(false)));
        assert_eq!(
            linux_native_title_bar_request(&json!("yes"), |_| json!(null)),
            LinuxNativeTitleBarResult::unavailable()
        );
        assert_eq!(
            linux_native_title_bar_request(&json!(true), |_| json!({ "status": "relaunching" })).status,
            LinuxNativeTitleBarStatus::Relaunching
        );
        assert_eq!(
            linux_native_title_bar_request(&json!(true), |_| json!({ "status": "weird" })),
            LinuxNativeTitleBarResult::unavailable()
        );
        assert!(session_links_supported(&argv()));
        assert!(!session_links_supported(&["app".to_string()]));
    }

    #[core::prelude::v1::test]
    fn bridge_forwards_valid_payloads_and_filters_listeners() {
        let host = Host::with_replies(&[
            (GLOBAL_SHORTCUT_CHANNEL, json!({ "ok": false, "reason": "invalid" })),
            (GLOBAL_SHORTCUT_SUSPEND_CHANNEL, json!(true)),
            (GET_VIBRANCY_CHANNEL, json!(false)),
            (LINUX_NATIVE_TITLEBAR_CHANNEL, json!({ "status": "cancelled" })),
        ]);
        let mut handle = host.clone();
        let mut bridge = WindowBridge::new(&mut handle, &argv());
        assert!(bridge.sessionLinksSupported);

        bridge.set_theme("dark");
        bridge.set_theme("blue");
        bridge.set_dock_icon_choice("light");
        bridge.set_locale("zh");
        bridge.set_menu_suspended(&json!(true));
        bridge.set_menu_suspended(&json!("true"));
        bridge.set_fullscreen(&json!(true));
        bridge.set_vibrancy(&json!(false));
        bridge.set_onboarded();
        let menu_reply = bridge.popup_windows_menu(&json!({ "id": "file", "x": 1, "y": 2 }));
        assert_eq!(menu_reply, Value::Null);
        bridge.set_menu_shortcuts(&json!({ "save": "Ctrl+S" }));
        bridge.set_menu_shortcuts(&json!(["save"]));
        bridge.set_jump_list(&json!([{ "name": "a", "root": "C:/a" }]));
        bridge.set_jump_list(&json!([{ "name": "a", "root": "" }]));
        bridge.set_tray_attention(&json!({
            "unread": 1, "approvals": 0, "questions": 0,
            "items": [], "recentItems": []
        }));
        bridge.set_tray_attention(&json!({ "unread": 1 }));
        assert_eq!(
            bridge.set_global_shortcut(&json!("toggle"), &Value::Null),
            GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Invalid)
        );
        assert_eq!(
            bridge.set_global_shortcut(&json!("toggle"), &json!("Ctrl+K")),
            GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Invalid)
        );
        assert!(bridge.set_global_shortcut_suspended(&json!(true)));
        assert!(!bridge.set_global_shortcut_suspended(&json!("true")));
        assert!(!bridge.get_vibrancy());
        assert_eq!(bridge.set_linux_native_title_bar(&json!(true)).status, LinuxNativeTitleBarStatus::Cancelled);
        assert_eq!(bridge.set_linux_native_title_bar(&json!(1)), LinuxNativeTitleBarResult::unavailable());

        let seen = Rc::new(RefCell::new(Vec::<String>::new()));
        let menu_seen = seen.clone();
        let menu_id = bridge.on_menu_action(Box::new(move |id| menu_seen.borrow_mut().push(format!("menu:{id}"))));
        let launch_seen = seen.clone();
        let launch_id = bridge.on_launch_action(Box::new(move |action| launch_seen.borrow_mut().push(format!("launch:{action:?}"))));
        let quit_seen = seen.clone();
        let quit_id = bridge.on_quit_confirm(Box::new(move |request| quit_seen.borrow_mut().push(format!("quit:{}", request.requestId))));
        let cancel_seen = seen.clone();
        let cancel_id = bridge.on_quit_confirm_cancel(Box::new(move |id| cancel_seen.borrow_mut().push(format!("cancel:{id}"))));
        let fullscreen_seen = seen.clone();
        let fullscreen_id = bridge.on_fullscreen_changed(Box::new(move |flag| fullscreen_seen.borrow_mut().push(format!("fullscreen:{flag}"))));
        let tray_seen = seen.clone();
        let tray_id = bridge.on_tray_select_session(Box::new(move |id| tray_seen.borrow_mut().push(format!("tray:{id}"))));
        let auth_seen = seen.clone();
        let auth_id = bridge.on_deep_link_auth(Box::new(move || auth_seen.borrow_mut().push("auth".into())));

        host.emit(menu_id, &[Value::Null, json!("open")]);
        host.emit(launch_id, &[Value::Null, json!({ "action": "open-session", "sessionId": "s" })]);
        host.emit(launch_id, &[Value::Null, json!({ "action": "bad" })]);
        host.emit(quit_id, &[Value::Null, json!(2), json!(["busy"]), json!({ "purpose": "update" })]);
        host.emit(quit_id, &[Value::Null, json!(2.5), json!([]), Value::Null]);
        host.emit(cancel_id, &[Value::Null, json!(3)]);
        host.emit(cancel_id, &[Value::Null, json!("3")]);
        host.emit(fullscreen_id, &[Value::Null, json!(true)]);
        host.emit(fullscreen_id, &[Value::Null, json!(1)]);
        host.emit(fullscreen_id, &[Value::Null]);
        host.emit(tray_id, &[Value::Null, json!("s9")]);
        host.emit(tray_id, &[Value::Null, json!("")]);
        host.emit(auth_id, &[]);

        assert_eq!(
            *seen.borrow(),
            vec![
                "menu:open",
                "launch:OpenSession { session_id: \"s\" }",
                "quit:2",
                "cancel:3",
                "fullscreen:true",
                "fullscreen:false",
                "fullscreen:false",
                "tray:s9",
                "auth",
            ]
        );

        for id in [menu_id, launch_id, quit_id, cancel_id, fullscreen_id, tray_id, auth_id] {
            bridge.host.remove_listener(TRAY_SELECT_SESSION_CHANNEL, id);
        }

        let inner = host.0.borrow();
        let sent: Vec<&str> = inner.sent.iter().map(|(channel, _)| channel.as_str()).collect();
        assert_eq!(
            sent,
            vec![
                THEME_CHANNEL,
                DOCK_ICON_CHOICE_CHANNEL,
                LOCALE_CHANNEL,
                MENU_SUSPEND_CHANNEL,
                SET_FULLSCREEN_CHANNEL,
                VIBRANCY_CHANNEL,
                SET_ONBOARDED_CHANNEL,
                MENU_SHORTCUT_CHANNEL,
                JUMP_LIST_CHANNEL,
                TRAY_ATTENTION_CHANNEL,
            ]
        );
        assert_eq!(inner.sent[0].1, json!("dark"));
        assert_eq!(inner.sent[7].1, json!({ "save": "Ctrl+S" }));
        assert_eq!(inner.sent[8].1, json!([{ "name": "a", "root": "C:/a" }]));
        assert_eq!(inner.sent[9].1, json!({
            "unread": 1, "approvals": 0, "questions": 0,
            "items": [], "recentItems": []
        }));
        assert_eq!(inner.invoked.len(), 6);
        assert_eq!(inner.invoked[0].0, MENU_POPUP_CHANNEL);
        assert_eq!(inner.invoked[1].1, json!({ "action": "toggle", "binding": null }));
        assert_eq!(inner.invoked[2].1, json!({ "action": "toggle", "binding": "Ctrl+K" }));
        assert_eq!(inner.invoked[3].0, GLOBAL_SHORTCUT_SUSPEND_CHANNEL);
        assert_eq!(inner.invoked[4].0, GET_VIBRANCY_CHANNEL);
        assert_eq!(inner.invoked[5].0, LINUX_NATIVE_TITLEBAR_CHANNEL);
        assert_eq!(inner.removed.len(), 7);
    }
}
