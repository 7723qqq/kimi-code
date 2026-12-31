//! Port of `apps/desktop/src/main/browser/browser-page-dialogs.ts` (503 lines).
//!
//! The TS module installs Electron `WebContents` hooks (run-dialog, file
//! chooser through the CDP debugger, print/prompt guards, Bluetooth, HTTP auth
//! and client certificate handlers) plus a navigation watcher. Rust keeps the
//! portable half:
//!
//! - verbatim helpers: `browserPageOrigin`, `browserFileFilters`, frame-tree
//!   lookup and origin resolution, main-frame POST/navigation extraction,
//!   `mainFrameIdOf`, the `Fetch.requestPaused` flow, run-dialog answering,
//!   `syncAgentMode` / `attach` state transitions and `holdsUserInput`;
//! - [`handle_file_chooser`] keeps the whole chooser flow over
//!   [`FileChooserHandler`];
//! - [`browser_page_dialog_control_ready`] aggregates `agentModeReady` over the
//!   installed tabs;
//! - [`install_browser_page_dialogs`] composes the `WebContents` listeners over
//!   [`PageDialogsHost`] and [`PageDialogServices`], with every handler
//!   decision kept in [`PageDialogHandlers`].
//!
//! Every `WebContents` / `BaseWindow` / `dialog` touch is an injectable host
//! method; the CDP side reuses [`browser_debugger::BrowserDebuggerHost`].
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::rc::Rc;

use url::Url;

use crate::apps::desktop::src::main::browser::browser_debugger::{
    ensure_browser_debugger, BrowserDebuggerHost, BrowserDebuggerState, Consumer,
};
use crate::apps::desktop::src::main::browser::browser_elements_read::uuid_v4;
use crate::apps::desktop::src::main::browser::browser_sites::{
    push_agent_browser_notice, AgentBrowserNotices, BrowserDialogEvent,
};
use crate::apps::desktop::src::main::diagnostics::log;
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-page-dialogs.ts";
pub const TS_LINES: usize = 503;

pub const TS_FUNCTIONS: &[&str] = &[
    "browserPageOrigin",
    "browserFileFilters",
    "installBrowserPageDialogs",
    "watchBrowserNavigationRequests",
    "refreshBrowserPageDialogControl",
    "browserPageDialogControlReady",
    "browserPageDialogMarkersForTest",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserNavigationPostData", "interface"),
    ("BrowserPageDialogOptions", "interface"),
    ("RunDialogCallback", "type"),
    ("browserPageOrigin", "function"),
    ("browserFileFilters", "function"),
    ("installBrowserPageDialogs", "function"),
    ("watchBrowserNavigationRequests", "function"),
    ("refreshBrowserPageDialogControl", "function"),
    ("browserPageDialogControlReady", "function"),
    ("browserPageDialogMarkersForTest", "function"),
];

/// `BROWSER_ANNOTATION_WORLD` from `browser-annotation-script.ts`.
pub const BROWSER_ANNOTATION_WORLD: i64 = 1002;

pub const FILE_DIALOG_TIMEOUT_MS: f64 = 600_000.0;
pub const USER_INPUT_HOLD_MS: f64 = 2_000.0;
pub const HANDBACK_RETRY_MS: [f64; 2] = [100.0, 500.0];

pub const FILE_ACCEPT_CHARS_MAX: usize = 4096;
pub const FILE_ACCEPT_ITEMS_MAX: usize = 64;

pub const SHOW_NATIVE_PICKER: &str =
    "function () { try { this.showPicker(); return true; } catch { return false; } }";

pub const CANCEL_FILE_INPUT: &str =
    "function () { this.dispatchEvent(new Event(\"cancel\", { bubbles: true })); }";

pub const STALE_FILE_INPUT: &str =
    "The page changed before the files could be attached, so nothing was uploaded.";

pub const HANDBACK_PICKER_CANCELLED: &str = "The file picker this page opened was cancelled because the built-in browser was still handing control back to you. Try again.";

pub const PRINT_BLOCKED_NOTICE: &str = "The page tried to open the print dialog. Printing is blocked while the browser tool controls the tab; ask the user to print if needed.";

pub const BLUETOOTH_NOTICE: &str = "The page asked to pair a Bluetooth device. Bluetooth pickers are not supported in the built-in browser, so the request was cancelled.";

pub const PRINT_MARKER_PREFIX: &str = "kimi-print-blocked-";

pub const PRINT_GUARD_TEMPLATE: &str = "(() => { const debug = console.debug.bind(console); const print = function print() { debug(__MARKER__); }; for (const target of [window, Window.prototype]) { try { Object.defineProperty(target, 'print', { value: print, writable: false, configurable: false, enumerable: true }); } catch {} } })()";

pub const PROMPT_RESTORE: &str = "(() => { if (typeof window.prompt === 'function' && window.prompt.name === 'prompt') return; try { const frame = document.createElement('iframe'); (document.documentElement || document).appendChild(frame); const native = frame.contentWindow.prompt; frame.remove(); if (typeof native !== 'function') return; const prompt = native.bind(window); Object.defineProperty(prompt, 'name', { value: 'prompt' }); Object.defineProperty(window, 'prompt', { value: prompt, writable: true, configurable: true, enumerable: true }); } catch {} })()";

/// `PRINT_MARKER` is `kimi-print-blocked-${randomUUID()}`, generated once per
/// process.
pub fn print_marker() -> &'static str {
    static MARKER: OnceLock<String> = OnceLock::new();
    MARKER.get_or_init(|| format!("{PRINT_MARKER_PREFIX}{}", uuid_v4()))
}

/// `PRINT_GUARD`: the print guard with the JSON-escaped marker embedded.
pub fn print_guard() -> String {
    let marker = serde_json::to_string(print_marker()).unwrap_or_else(|_| "\"\"".to_string());
    PRINT_GUARD_TEMPLATE.replace("__MARKER__", &marker)
}

/// `PAGE_GUARDS = `${PRINT_GUARD};${PROMPT_RESTORE}``.
pub fn page_guards() -> String {
    format!("{};{}", print_guard(), PROMPT_RESTORE)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageDialogMarkers {
    pub printMarker: String,
    pub printGuard: String,
    pub promptRestore: String,
    pub pageGuards: String,
}

/// `browserPageDialogMarkersForTest`.
pub fn browser_page_dialog_markers_for_test() -> PageDialogMarkers {
    PageDialogMarkers {
        printMarker: print_marker().to_string(),
        printGuard: print_guard(),
        promptRestore: PROMPT_RESTORE.to_string(),
        pageGuards: page_guards(),
    }
}

/// `browserPageOrigin`: the parsed origin, falling back to `${protocol}//` for
/// opaque origins and to `''` when the URL does not parse.
pub fn browser_page_origin(url: &str) -> String {
    let Ok(parsed) = Url::parse(url) else {
        return String::new();
    };
    let origin = parsed.origin();
    let serialized = origin.ascii_serialization();
    if serialized == "null" {
        format!("{}://", parsed.scheme())
    } else {
        serialized
    }
}

/// `clip(value, max)`: UTF-16 length semantics with an ellipsis.
pub fn clip(value: &str, max: usize) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    if units.len() <= max {
        return value.to_string();
    }
    if max == 0 {
        // JS `slice(0, -1)` drops the last UTF-16 unit.
        let cut = String::from_utf16_lossy(&units[..units.len() - 1]);
        return format!("{cut}…");
    }
    let mut cut = String::from_utf16_lossy(&units[..max - 1]);
    cut.push('…');
    cut
}

/// `clip(value, BROWSER_PAGE_DIALOG_MESSAGE_MAX)`.
pub fn clip_message(value: &str) -> String {
    clip(value, BROWSER_PAGE_DIALOG_MESSAGE_MAX)
}

/// `OpenDialogOptions['filters']` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenDialogFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

/// The subset of `OpenDialogOptions` this module builds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenDialogOptions {
    pub properties: Vec<String>,
    pub filters: Option<Vec<OpenDialogFilter>>,
}

/// `dialog.showOpenDialog` result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenDialogResult {
    pub canceled: bool,
    pub filePaths: Vec<String>,
}

/// `browserFileFilters(accept)`.
pub fn browser_file_filters(accept: &[String]) -> Option<Vec<OpenDialogFilter>> {
    let mut extensions: Vec<String> = Vec::new();
    for item in accept {
        let Some(extension) = valid_accept_extension(item) else {
            continue;
        };
        let extension = extension.to_ascii_lowercase();
        if !extensions.contains(&extension) {
            extensions.push(extension);
        }
    }
    if extensions.is_empty() {
        return None;
    }
    Some(vec![
        OpenDialogFilter { name: extensions.join(", "), extensions: extensions.clone() },
        OpenDialogFilter { name: "*".to_string(), extensions: vec!["*".to_string()] },
    ])
}

/// `^\.[A-Za-z0-9_+-]{1,32}$` over the whole item; returns the part after the
/// dot.
fn valid_accept_extension(item: &str) -> Option<&str> {
    let rest = item.strip_prefix('.')?;
    if !(1..=32).contains(&rest.chars().count()) {
        return None;
    }
    if !rest.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '+' | '-')) {
        return None;
    }
    Some(rest)
}

/// The `OpenDialogOptions` `chooseFilesForUser` builds.
pub fn open_dialog_options(accept: &[String], multiple: bool) -> OpenDialogOptions {
    OpenDialogOptions {
        properties: if multiple { vec!["openFile".to_string(), "multiSelections".to_string()] } else { vec!["openFile".to_string()] },
        filters: browser_file_filters(accept),
    }
}

/// The `BaseWindow` surface used when choosing files for the user.
pub trait BrowserDialogWindow {
    fn isDestroyed(&self) -> bool;
    fn isVisible(&self) -> bool;
}

/// `chooseFilesForUser`: parent the picker on the host window only when it
/// exists, is alive and visible.
pub fn choose_files_for_user(
    state: &PageHooks,
    accept: &[String],
    multiple: bool,
    handler: &mut dyn FileChooserHandler,
) -> Result<Vec<String>, String> {
    let options = open_dialog_options(accept, multiple);
    let use_host = (state.options.host)()
        .map(|window| {
            let window = window.borrow();
            !window.isDestroyed() && window.isVisible()
        })
        .unwrap_or(false);
    let result = handler.show_open_dialog(use_host, &options)?;
    Ok(if result.canceled { Vec::new() } else { result.filePaths })
}

/// `PAUSED_DOCUMENTS`.
pub fn paused_documents() -> Value {
    json!({ "patterns": [{ "resourceType": "Document", "requestStage": "Request" }] })
}

/// `RunDialogInfo`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunDialogInfo {
    pub frame: Option<RunDialogFrame>,
    pub dialogType: Option<String>,
    pub messageText: Option<String>,
    pub defaultPromptText: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunDialogFrame {
    pub origin: Option<String>,
    pub url: Option<String>,
}

/// `RunDialogCallback = (accept: boolean, text: string) => void`.
pub type RunDialogCallback<'a> = Box<dyn FnMut(bool, &str) + 'a>;

/// `BrowserNavigationPostData`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserNavigationPostData {
    pub bytes: Vec<u8>,
    pub contentType: Option<String>,
}

/// `BrowserPageDialogOptions`.
pub struct BrowserPageDialogOptions {
    pub browserId: String,
    pub isAgentControlled: Rc<dyn Fn() -> bool>,
    /// `host: () => BaseWindow | null`.
    pub host: Rc<dyn Fn() -> Option<Rc<RefCell<dyn BrowserDialogWindow>>>>,
    pub onNavigationRequested: Option<Rc<dyn Fn(&str, &str, Option<&BrowserNavigationPostData>)>>,
    pub interceptPost: Option<Rc<dyn Fn(&str, bool) -> bool>>,
}

impl std::fmt::Debug for BrowserPageDialogOptions {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("BrowserPageDialogOptions").field("browserId", &self.browserId).finish_non_exhaustive()
    }
}

impl Default for BrowserPageDialogOptions {
    fn default() -> Self {
        Self {
            browserId: String::new(),
            isAgentControlled: Rc::new(|| false),
            host: Rc::new(|| None),
            onNavigationRequested: None,
            interceptPost: None,
        }
    }
}

/// `PageHooks` state. `syncing` / `initializing` are the host-owned in-flight
/// flags that stand in for the TS promises.
#[derive(Debug)]
pub struct PageHooks {
    pub options: BrowserPageDialogOptions,
    pub applied: bool,
    pub syncing: bool,
    pub mainFrameId: Option<String>,
    pub initialized: bool,
    pub initializing: bool,
    pub generation: u64,
    pub pending: u32,
    pub enabling: bool,
    pub holdUntil: f64,
}

impl PageHooks {
    pub fn new(options: BrowserPageDialogOptions) -> Self {
        Self {
            options,
            applied: false,
            syncing: false,
            mainFrameId: None,
            initialized: false,
            initializing: false,
            generation: 0,
            pending: 0,
            enabling: false,
            holdUntil: 0.0,
        }
    }

    pub fn is_agent_controlled(&self) -> bool {
        (self.options.isAgentControlled)()
    }
}

impl Default for PageHooks {
    fn default() -> Self {
        Self::new(BrowserPageDialogOptions::default())
    }
}

/// `holdsUserInput(state)`.
pub fn holds_user_input(state: &PageHooks, now: f64) -> bool {
    !state.is_agent_controlled() && state.pending > 0 && (state.applied || state.enabling) && now < state.holdUntil
}

/// The decision `syncAgentMode` applies once the debugger command may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentModeAction {
    Enable,
    Disable,
    Skip,
}

pub fn next_agent_mode_action(state: &PageHooks) -> AgentModeAction {
    let enabled = state.is_agent_controlled();
    if enabled == state.applied {
        AgentModeAction::Skip
    } else if enabled {
        AgentModeAction::Enable
    } else {
        AgentModeAction::Disable
    }
}

/// `applyAgentMode`.
pub fn apply_agent_mode(contents: &mut dyn PageDebuggerContents, enabled: bool) -> Result<(), String> {
    send(contents, "Page.setInterceptFileChooserDialog", json!({ "enabled": enabled })).map(|_| ())
}

/// `syncAgentMode`: record the user-input hold window, then flip the file
/// chooser interception to match the current control state.
pub fn sync_agent_mode(contents: &mut dyn PageDebuggerContents, state: &mut PageHooks, now: f64) {
    if !state.is_agent_controlled() {
        state.holdUntil = now + USER_INPUT_HOLD_MS;
    }
    state.pending += 1;
    state.syncing = true;
    let result = (|| -> Result<(), String> {
        if contents.is_destroyed() || !contents.debugger_is_attached() {
            return Ok(());
        }
        let enabled = state.is_agent_controlled();
        if enabled == state.applied {
            return Ok(());
        }
        state.enabling = enabled;
        let sent = apply_agent_mode(contents, enabled);
        state.enabling = false;
        sent?;
        state.applied = enabled;
        Ok(())
    })();
    state.syncing = false;
    state.pending -= 1;
    if let Err(error) = result {
        log::warn(&format!("[kimi-desktop] browser dialog interception failed: {error}"));
    }
}

/// `attach`: install the page guards and start agent-mode syncing.
pub fn attach(contents: &mut dyn PageDebuggerContents, state: &mut PageHooks, now: f64) {
    if contents.is_destroyed() || (contents.debugger_is_attached() && state.initialized) {
        return;
    }
    if state.initializing {
        return;
    }
    ensure_browser_debugger(contents, Consumer::Dialogs);
    state.applied = false;
    state.mainFrameId = None;
    state.initializing = true;
    let intercept_post = state.options.interceptPost.is_some();
    let result = (|| -> Result<(), String> {
        send(contents, "Page.enable", json!({}))?;
        send(contents, "Network.enable", json!({}))?;
        send(contents, "Page.addScriptToEvaluateOnNewDocument", json!({ "source": page_guards(), "runImmediately": true }))?;
        if intercept_post {
            send(contents, "Fetch.enable", paused_documents())?;
        }
        let tree = send(contents, "Page.getFrameTree", json!({}))?;
        state.mainFrameId = main_frame_id_of(&tree);
        state.initialized = true;
        sync_agent_mode(contents, state, now);
        Ok(())
    })();
    state.initializing = false;
    if let Err(error) = result {
        log::warn(&format!("[kimi-desktop] browser dialog debugger setup failed: {error}"));
    }
}

/// `send`: reject when the debugger is not attached.
fn send(contents: &mut dyn PageDebuggerContents, method: &str, params: Value) -> Result<Value, String> {
    if contents.is_destroyed() || !contents.debugger_is_attached() {
        return Err("Browser debugger is not attached".to_string());
    }
    contents.debugger_send_command(method, params)
}

/// `WebContents` surface used by this module: the debugger host, the page URL
/// and the owner identity page dialogs are opened for.
pub trait PageDebuggerContents: BrowserDebuggerHost {
    fn get_url(&self) -> String;
    fn dialog_owner_id(&self) -> u64;
}

/// `FrameTreeNode`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameTreeNode {
    pub frame: Option<FrameInfo>,
    pub childFrames: Vec<FrameTreeNode>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameInfo {
    pub id: Option<Value>,
    pub url: Option<Value>,
    pub securityOrigin: Option<Value>,
}

/// Parse a `Page.getFrameTree` node, keeping child frames even when a node has
/// no `frame` object.
pub fn frame_tree_node_from_value(value: &Value) -> FrameTreeNode {
    let frame = value.get("frame").and_then(Value::as_object).map(|frame| FrameInfo {
        id: frame.get("id").cloned(),
        url: frame.get("url").cloned(),
        securityOrigin: frame.get("securityOrigin").cloned(),
    });
    let childFrames = value
        .get("childFrames")
        .and_then(Value::as_array)
        .map(|items| items.iter().map(frame_tree_node_from_value).collect())
        .unwrap_or_default();
    FrameTreeNode { frame, childFrames }
}

/// `findFrame`.
pub fn find_frame(node: Option<&FrameTreeNode>, frameId: &str) -> Option<FrameInfo> {
    let node = node?;
    if let Some(frame) = &node.frame {
        if frame.id.as_ref().and_then(Value::as_str) == Some(frameId) {
            return Some(frame.clone());
        }
    }
    for child in &node.childFrames {
        if let Some(found) = find_frame(Some(child), frameId) {
            return Some(found);
        }
    }
    None
}

/// `frameOrigin` resolution once the frame tree is known.
pub fn frame_origin_from_tree(tree: Option<&FrameTreeNode>, frameId: &Value) -> Option<String> {
    let frameId = frameId.as_str()?;
    let frame = find_frame(tree, frameId)?;
    let security = match frame.securityOrigin.as_ref().and_then(Value::as_str) {
        Some(origin) if origin != "null" => origin.to_string(),
        _ => String::new(),
    };
    if !security.is_empty() {
        return Some(security);
    }
    let url = frame.url.as_ref().and_then(Value::as_str).unwrap_or("");
    Some(browser_page_origin(url))
}

/// `frameOrigin`: read the frame tree and resolve the origin.
pub fn frame_origin(contents: &mut dyn PageDebuggerContents, frameId: &Value) -> Result<Option<String>, String> {
    if !frameId.is_string() {
        return Ok(None);
    }
    let tree = send(contents, "Page.getFrameTree", json!({}))?;
    let root = tree.get("frameTree").map(frame_tree_node_from_value);
    Ok(frame_origin_from_tree(root.as_ref(), frameId))
}

/// `mainFrameIdOf`.
pub fn main_frame_id_of(tree: &Value) -> Option<String> {
    tree.get("frameTree")?.get("frame")?.get("id")?.as_str().map(str::to_string)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationRequest {
    pub url: String,
    pub reason: String,
}

/// `mainFrameNavigationRequest`.
pub fn main_frame_navigation_request(mainFrameId: Option<&str>, method: &str, params: &Value) -> Option<NavigationRequest> {
    if method != "Page.frameRequestedNavigation" {
        return None;
    }
    if params.get("disposition").and_then(Value::as_str) != Some("currentTab") {
        return None;
    }
    let url = params.get("url").and_then(Value::as_str)?;
    let reason = params.get("reason").and_then(Value::as_str)?;
    if let Some(mainFrameId) = mainFrameId {
        if params.get("frameId").and_then(Value::as_str) != Some(mainFrameId) {
            return None;
        }
    }
    Some(NavigationRequest { url: url.to_string(), reason: reason.to_string() })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainFramePostRequest {
    pub url: String,
    pub data: Option<BrowserNavigationPostData>,
}

/// `mainFramePostRequest`: only main-frame POSTs; `postData` wins over
/// `postDataEntries`, and entries only count when every `bytes` is a string.
pub fn main_frame_post_request(mainFrameId: Option<&str>, params: &Value) -> Option<MainFramePostRequest> {
    if let Some(mainFrameId) = mainFrameId {
        if params.get("frameId").and_then(Value::as_str) != Some(mainFrameId) {
            return None;
        }
    }
    let request = params.get("request")?;
    if request.get("method").and_then(Value::as_str) != Some("POST") {
        return None;
    }
    let url = request.get("url").and_then(Value::as_str)?.to_string();
    let contentType = request
        .get("headers")
        .and_then(Value::as_object)
        .and_then(|headers| headers.iter().find(|(name, _)| name.to_ascii_lowercase() == "content-type").map(|(_, value)| value.clone()))
        .and_then(|value| value.as_str().map(str::to_string));
    let entries = request
        .get("postDataEntries")
        .and_then(Value::as_array)
        .map(|entries| entries.iter().map(|entry| entry.get("bytes")).collect::<Vec<_>>());
    let complete = entries
        .as_ref()
        .map(|entries| entries.iter().all(|entry| entry.as_ref().and_then(|value| value.as_str()).is_some()))
        .unwrap_or(true);
    let mut bytes: Option<Vec<u8>> = None;
    if complete {
        if let Some(postData) = request.get("postData").and_then(Value::as_str) {
            bytes = Some(postData.as_bytes().to_vec());
        } else if let Some(entries) = &entries {
            if !entries.is_empty() {
                let mut joined = Vec::new();
                for entry in entries.iter().flatten() {
                    joined.extend(decode_base64(entry.as_str().unwrap_or("")));
                }
                bytes = Some(joined);
            }
        }
    }
    Some(MainFramePostRequest {
        url,
        data: bytes.map(|bytes| BrowserNavigationPostData { bytes, contentType }),
    })
}

/// `Buffer.from(value, 'base64')`: skips characters outside the alphabet and
/// stops at padding.
pub fn decode_base64(value: &str) -> Vec<u8> {
    fn sextet(ch: u8) -> Option<u8> {
        match ch {
            b'A'..=b'Z' => Some(ch - b'A'),
            b'a'..=b'z' => Some(ch - b'a' + 26),
            b'0'..=b'9' => Some(ch - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(value.len() / 4 * 3);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for ch in value.bytes() {
        if ch == b'=' {
            break;
        }
        let Some(sextet) = sextet(ch) else {
            continue;
        };
        buffer = (buffer << 6) | u32::from(sextet);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    out
}

/// `handlePausedDocument`.
pub fn handle_paused_document(
    contents: &mut dyn PageDebuggerContents,
    mainFrameId: Option<&str>,
    params: &Value,
    interceptPost: Option<&dyn Fn(&str, bool) -> bool>,
    onRequested: Option<&dyn Fn(&str, &str, Option<&BrowserNavigationPostData>)>,
) {
    let requestId = params.get("requestId").cloned().unwrap_or(Value::Null);
    let post = mainFrameId.and_then(|mainFrameId| main_frame_post_request(Some(mainFrameId), params));
    if let Some(post) = &post {
        if let Some(data) = &post.data {
            if interceptPost.map(|intercept| intercept(&post.url, true)).unwrap_or(false) {
                if let Err(error) = send(contents, "Fetch.failRequest", json!({ "requestId": requestId, "errorReason": "Aborted" })) {
                    log::warn(&format!("[kimi-desktop] browser POST interception failed: {error}"));
                }
                if let Some(onRequested) = onRequested {
                    onRequested(&post.url, "formSubmissionPost", Some(data));
                }
                return;
            }
        }
    }
    let url = params.get("request").and_then(|request| request.get("url")).and_then(Value::as_str);
    if post.is_none() && mainFrameId.is_some() && params.get("frameId").and_then(Value::as_str) == mainFrameId {
        if let Some(url) = url {
            if interceptPost.map(|intercept| intercept(url, false)).unwrap_or(false) {
                if let Err(error) = send(contents, "Fetch.failRequest", json!({ "requestId": requestId, "errorReason": "Aborted" })) {
                    log::warn(&format!("[kimi-desktop] browser redirect interception failed: {error}"));
                }
                if let Some(onRequested) = onRequested {
                    onRequested(url, "redirect", None);
                }
                return;
            }
        }
    }
    if let Err(error) = send(contents, "Fetch.continueRequest", json!({ "requestId": requestId })) {
        log::warn(&format!("[kimi-desktop] browser document request could not continue: {error}"));
    }
}

pub fn handle_debugger_message(
    contents: &mut dyn PageDebuggerContents,
    state: &mut PageHooks,
    method: &str,
    params: &Value,
    chooser: &mut dyn FileChooserHandler,
) {
    handle_page_debugger_message(contents, state, method, params, chooser);
}

pub fn watch_browser_navigation_requests(
    contents: &mut dyn PageDebuggerContents,
    state: &mut PageHooks,
    now: f64,
) {
    attach(contents, state, now);
}

/// `handleDebuggerMessage` for one installed page.
pub fn handle_page_debugger_message(
    contents: &mut dyn PageDebuggerContents,
    state: &mut PageHooks,
    method: &str,
    params: &Value,
    chooser: &mut dyn FileChooserHandler,
) {
    if method == "Page.fileChooserOpened" {
        let params = FileChooserParams::from_params(params);
        if let Err(error) = handle_file_chooser(contents, state, &params, chooser) {
            log::warn(&format!("[kimi-desktop] browser file chooser failed: {error}"));
        }
        return;
    }
    if method == "Fetch.requestPaused" {
        let interceptPost = state.options.interceptPost.clone();
        let onRequested = state.options.onNavigationRequested.clone();
        handle_paused_document(
            contents,
            state.mainFrameId.as_deref(),
            params,
            interceptPost.as_ref().map(|f| &**f as &dyn Fn(&str, bool) -> bool),
            onRequested.as_ref().map(|f| &**f as &dyn Fn(&str, &str, Option<&BrowserNavigationPostData>)),
        );
        return;
    }
    if let Some(request) = main_frame_navigation_request(state.mainFrameId.as_deref(), method, params) {
        if let Some(onRequested) = &state.options.onNavigationRequested {
            onRequested(&request.url, &request.reason, None);
        }
    }
    let post = if method == "Network.requestWillBeSent" && params.get("type").and_then(Value::as_str) == Some("Document") {
        main_frame_post_request(state.mainFrameId.as_deref(), params)
    } else {
        None
    };
    if let Some(post) = post {
        if let Some(onRequested) = &state.options.onNavigationRequested {
            onRequested(&post.url, "formSubmissionPost", None);
        }
    }
}

/// `params` of `Page.fileChooserOpened`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileChooserParams {
    pub frameId: Option<Value>,
    pub mode: Option<String>,
    pub backendNodeId: Option<u64>,
}

impl FileChooserParams {
    pub fn from_params(params: &Value) -> Self {
        Self {
            frameId: params.get("frameId").cloned(),
            mode: params.get("mode").and_then(Value::as_str).map(str::to_string),
            backendNodeId: params.get("backendNodeId").and_then(Value::as_u64),
        }
    }
}

/// The `installed.get(contents) === state` fact plus the generation /
/// main-frame snapshot the `stale()` closure compares against. The port is
/// synchronous, so the values cannot change between checks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StaleGuard {
    pub installed: bool,
    pub generation: u64,
    pub mainFrameId: Option<String>,
}

impl StaleGuard {
    pub fn is_stale(&self, contents: &dyn PageDebuggerContents, state: &PageHooks) -> bool {
        contents.is_destroyed() || !self.installed || state.generation != self.generation || state.mainFrameId != self.mainFrameId
    }
}

/// `handleFileChooser`.
pub fn handle_file_chooser(
    contents: &mut dyn PageDebuggerContents,
    state: &mut PageHooks,
    params: &FileChooserParams,
    handler: &mut dyn FileChooserHandler,
) -> Result<(), String> {
    let browserId = state.options.browserId.clone();
    let pageOrigin = browser_page_origin(&contents.get_url());
    let Some(backendNodeId) = params.backendNodeId else {
        if !state.is_agent_controlled() {
            sync_agent_mode(contents, state, browser_now_ms() as f64);
            if !state.is_agent_controlled() {
                if !contents.is_destroyed() && handler.is_installed() {
                    handler.open_notice(state, &pageOrigin, HANDBACK_PICKER_CANCELLED, true);
                }
                return Ok(());
            }
        }
        let site = if pageOrigin.is_empty() { "The page".to_string() } else { pageOrigin.clone() };
        handler.push_agent_notice(
            &browserId,
            &format!("{site} tried to open a file system picker (File System Access API). It was cancelled because such pickers cannot be answered from the browser tool; ask the user to do this step."),
            Some(BrowserDialogEvent { kind: "file-picker".to_string(), origin: pageOrigin.clone(), ..Default::default() }),
        );
        return Ok(());
    };
    let guard = StaleGuard { installed: handler.is_installed(), generation: state.generation, mainFrameId: state.mainFrameId.clone() };
    let multiple = params.mode.as_deref() == Some("selectMultiple");
    if !state.is_agent_controlled() {
        sync_agent_mode(contents, state, browser_now_ms() as f64);
        if !state.is_agent_controlled() {
            for delay in HANDBACK_RETRY_MS {
                if guard.is_stale(contents, state) || !state.applied || state.is_agent_controlled() {
                    break;
                }
                handler.sleep_ms(delay);
                sync_agent_mode(contents, state, browser_now_ms() as f64);
            }
            if state.is_agent_controlled() {
                cancel_file_input(contents, backendNodeId);
                return Ok(());
            }
            if guard.is_stale(contents, state) {
                cancel_file_input(contents, backendNodeId);
            } else if state.applied {
                choose_intercepted_for_user(contents, state, &guard, backendNodeId, multiple, &pageOrigin, handler)?;
            } else {
                reopen_for_user(contents, backendNodeId);
            }
            return Ok(());
        }
    }
    let frameId = params.frameId.clone().unwrap_or(Value::Null);
    let origin = frame_origin(contents, &frameId).unwrap_or(None);
    if guard.is_stale(contents, state) {
        cancel_file_input(contents, backendNodeId);
        return Ok(());
    }
    let Some(origin) = origin else {
        cancel_file_input(contents, backendNodeId);
        let site = if pageOrigin.is_empty() { "The page".to_string() } else { pageOrigin.clone() };
        handler.push_agent_notice(
            &browserId,
            &format!("A frame in {site} asked for a file upload, which the browser tool cannot answer; ask the user to do this step."),
            Some(BrowserDialogEvent { kind: "file-picker".to_string(), origin: pageOrigin.clone(), ..Default::default() }),
        );
        return Ok(());
    };
    let input = describe_file_input(contents, backendNodeId).unwrap_or(None);
    if input.is_none() || guard.is_stale(contents, state) {
        cancel_file_input(contents, backendNodeId);
        return Ok(());
    }
    let input = input.unwrap();
    if input.directory {
        cancel_file_input(contents, backendNodeId);
        let site = if origin.is_empty() { "The page".to_string() } else { origin.clone() };
        handler.push_agent_notice(
            &browserId,
            &format!("{site} asked for a folder upload, which the browser tool cannot answer; ask the user to do this step."),
            Some(BrowserDialogEvent { kind: "file-picker".to_string(), origin: origin.clone(), ..Default::default() }),
        );
        return Ok(());
    }
    handler.open_file_dialog(contents, state, &origin, &input, multiple, backendNodeId, &guard);
    Ok(())
}

fn choose_intercepted_for_user(
    contents: &mut dyn PageDebuggerContents,
    state: &mut PageHooks,
    guard: &StaleGuard,
    backendNodeId: u64,
    multiple: bool,
    origin: &str,
    handler: &mut dyn FileChooserHandler,
) -> Result<(), String> {
    let input = describe_file_input(contents, backendNodeId).unwrap_or(None);
    let stale = guard.is_stale(contents, state);
    let Some(input) = input.filter(|input| !input.directory && !stale) else {
        cancel_file_input(contents, backendNodeId);
        if !guard.is_stale(contents, state) {
            handler.open_notice(state, origin, HANDBACK_PICKER_CANCELLED, true);
        }
        return Ok(());
    };
    let files = choose_files_for_user(state, &input.accept, multiple, handler)?;
    if guard.is_stale(contents, state) || files.is_empty() {
        cancel_file_input(contents, backendNodeId);
        return Ok(());
    }
    let chosen: Vec<String> = if multiple { files } else { files.into_iter().take(1).collect() };
    if set_file_input_files(contents, &chosen, backendNodeId).is_err() {
        cancel_file_input(contents, backendNodeId);
    }
    Ok(())
}

/// `describeFileInput`'s injected script.
pub fn describe_file_input_script() -> String {
    format!(
        "function () {{ return {{ accept: String(this.accept || \"\").slice(0, {FILE_ACCEPT_CHARS_MAX}), directory: this.webkitdirectory === true }}; }}"
    )
}

/// `describeFileInput` value parsing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileInputDescription {
    pub accept: Vec<String>,
    pub directory: bool,
}

pub fn parse_file_input_description(value: Option<&Value>) -> Option<FileInputDescription> {
    let value = value?;
    // JS `typeof value !== 'object' || value === null`: arrays count as objects.
    if !value.is_object() && !value.is_array() {
        return None;
    }
    let accept = match value.get("accept").and_then(Value::as_str) {
        Some(accept) => js_slice_prefix(accept, FILE_ACCEPT_CHARS_MAX)
            .split(',')
            .take(FILE_ACCEPT_ITEMS_MAX)
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect(),
        None => Vec::new(),
    };
    Some(FileInputDescription { accept, directory: value.get("directory") == Some(&Value::Bool(true)) })
}

/// `String.prototype.slice` over UTF-16 code units.
fn js_slice_prefix(text: &str, max_chars: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().take(max_chars).collect();
    String::from_utf16_lossy(&units)
}

/// `callOnFileInput`: resolve the backend node, call the function and release
/// the remote object.
pub fn call_on_file_input(
    contents: &mut dyn PageDebuggerContents,
    backendNodeId: u64,
    functionDeclaration: &str,
    userGesture: bool,
) -> Result<Value, String> {
    let resolved = send(contents, "DOM.resolveNode", json!({ "backendNodeId": backendNodeId }))?;
    let Some(objectId) = resolved.get("object").and_then(|object| object.get("objectId")).and_then(Value::as_str).map(str::to_string) else {
        return Ok(Value::Null);
    };
    let mut params = json!({ "objectId": objectId, "returnByValue": true, "functionDeclaration": functionDeclaration });
    if userGesture {
        params["userGesture"] = json!(true);
    }
    let result = send(contents, "Runtime.callFunctionOn", params);
    let _ = send(contents, "Runtime.releaseObject", json!({ "objectId": objectId }));
    Ok(result?.get("result").and_then(|result| result.get("value")).cloned().unwrap_or(Value::Null))
}

/// `describeFileInput`.
pub fn describe_file_input(contents: &mut dyn PageDebuggerContents, backendNodeId: u64) -> Result<Option<FileInputDescription>, String> {
    let value = call_on_file_input(contents, backendNodeId, &describe_file_input_script(), false)?;
    Ok(parse_file_input_description(Some(&value)))
}

/// `cancelFileInput`.
pub fn cancel_file_input(contents: &mut dyn PageDebuggerContents, backendNodeId: u64) {
    if contents.is_destroyed() {
        return;
    }
    let _ = call_on_file_input(contents, backendNodeId, CANCEL_FILE_INPUT, false);
}

/// `reopenForUser`: show the native picker; cancel the input when it did not open.
pub fn reopen_for_user(contents: &mut dyn PageDebuggerContents, backendNodeId: u64) {
    let opened = call_on_file_input(contents, backendNodeId, SHOW_NATIVE_PICKER, true).unwrap_or(Value::Bool(false));
    if opened != Value::Bool(true) {
        cancel_file_input(contents, backendNodeId);
    }
}

/// `DOM.setFileInputFiles`.
pub fn set_file_input_files(contents: &mut dyn PageDebuggerContents, files: &[String], backendNodeId: u64) -> Result<(), String> {
    send(contents, "DOM.setFileInputFiles", json!({ "files": files, "backendNodeId": backendNodeId })).map(|_| ())
}

/// `BrowserDialogAnswer`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileDialogAnswer {
    /// `answer !== null`.
    pub present: bool,
    pub accept: bool,
    pub files: Option<Vec<String>>,
    pub by: String,
    pub text: Option<String>,
}

/// The next step of the `file` dialog's `onAnswer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileAnswerAction {
    /// `answer === null || !answer.accept`: cancel the input.
    Cancel,
    /// `stale()` after acceptance: reject with `STALE_FILE_INPUT`.
    Stale,
    /// No files and a user answered: ask the user for files.
    AskUser,
    /// No files chosen: cancel and answer `{ ...answer, accept: false, files: [] }`.
    Empty { answer: FileDialogAnswer },
    /// Attach these files and answer `{ ...answer, files: chosen }`.
    Attach { files: Vec<String>, answer: FileDialogAnswer },
}

pub fn file_answer_action(answer: Option<&FileDialogAnswer>, stale: bool, multiple: bool) -> FileAnswerAction {
    let Some(answer) = answer else {
        return FileAnswerAction::Cancel;
    };
    if !answer.accept {
        return FileAnswerAction::Cancel;
    }
    if stale {
        return FileAnswerAction::Stale;
    }
    if answer.files.is_none() && answer.by == "user" {
        return FileAnswerAction::AskUser;
    }
    file_answer_with_files(answer, answer.files.clone().unwrap_or_default(), false, multiple)
}

/// The second half of `onAnswer`, after the user picked files.
pub fn file_answer_with_files(answer: &FileDialogAnswer, files: Vec<String>, stale: bool, multiple: bool) -> FileAnswerAction {
    if stale {
        return FileAnswerAction::Stale;
    }
    if files.is_empty() {
        return FileAnswerAction::Empty { answer: empty_files_answer(answer) };
    }
    let chosen: Vec<String> = if multiple { files } else { files.into_iter().take(1).collect() };
    FileAnswerAction::Attach { answer: FileDialogAnswer { files: Some(chosen.clone()), ..answer.clone() }, files: chosen }
}

pub fn empty_files_answer(answer: &FileDialogAnswer) -> FileDialogAnswer {
    FileDialogAnswer { accept: false, files: Some(Vec::new()), ..answer.clone() }
}

/// The `Electron` pieces `handleFileChooser` touches.
pub trait FileChooserHandler {
    /// `installed.get(contents) === state`, read live like the TS closure.
    fn is_installed(&self) -> bool;
    fn sleep_ms(&mut self, delay: f64);
    fn show_open_dialog(&mut self, use_host: bool, options: &OpenDialogOptions) -> Result<OpenDialogResult, String>;
    /// `openBrowserDialog` for the user-only alert notices.
    fn open_notice(&mut self, state: &PageHooks, origin: &str, message: &str, userOnly: bool) -> Option<String>;
    /// `pushAgentBrowserNotice`.
    fn push_agent_notice(&mut self, browserId: &str, message: &str, event: Option<BrowserDialogEvent>);
    /// `openBrowserDialog` for the agent file dialog; the answer flow runs
    /// through [`file_answer_action`] / [`file_answer_with_files`].
    fn open_file_dialog(
        &mut self,
        contents: &mut dyn PageDebuggerContents,
        state: &PageHooks,
        origin: &str,
        input: &FileInputDescription,
        multiple: bool,
        backendNodeId: u64,
        guard: &StaleGuard,
    );
}

/// `BrowserDialogInput` (the fields `handleRunDialog` builds).
pub struct BrowserDialogInput<'a> {
    pub browserId: String,
    pub kind: String,
    pub origin: String,
    pub message: String,
    pub defaultValue: Option<String>,
    pub owner: u64,
    pub onAnswer: Box<dyn FnMut(&RunDialogAnswer) -> RunDialogAnswer + 'a>,
}

/// `BrowserDialogAnswer`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunDialogAnswer {
    /// `answer !== null`.
    pub present: bool,
    pub accept: bool,
    pub text: Option<String>,
    pub by: String,
    pub files: Option<Vec<String>>,
}

/// `openBrowserDialog` (browser-dialogs.ts).
pub trait PageDialogOpener {
    fn open_browser_dialog(&mut self, input: BrowserDialogInput<'_>) -> Option<String>;
}

/// `handleRunDialog`.
pub fn handle_run_dialog(
    contents: &mut dyn PageDebuggerContents,
    state: &mut PageHooks,
    info: &RunDialogInfo,
    callback: &mut RunDialogCallback<'_>,
    dialogs: &mut dyn PageDialogOpener,
) {
    let kind = info.dialogType.as_deref().unwrap_or("");
    let origin = match info.frame.as_ref().and_then(|frame| frame.origin.clone()) {
        Some(origin) if !origin.is_empty() => origin,
        _ => {
            let url = info.frame.as_ref().and_then(|frame| frame.url.clone()).unwrap_or_else(|| contents.get_url());
            browser_page_origin(&url)
        }
    };
    if kind != "alert" && kind != "confirm" && kind != "prompt" {
        (*callback)(false, "");
        return;
    }
    let kind = kind.to_string();
    let defaultValue = if kind == "prompt" { Some(info.defaultPromptText.clone().unwrap_or_default()) } else { None };
    let owner = contents.dialog_owner_id();
    let contentsView: &dyn PageDebuggerContents = &*contents;
    let callbackView: &mut RunDialogCallback<'_> = &mut *callback;
    let kindView = kind.clone();
    let defaultView = defaultValue.clone();
    let id = dialogs.open_browser_dialog(BrowserDialogInput {
        browserId: state.options.browserId.clone(),
        kind: kind.clone(),
        origin,
        message: info.messageText.clone().unwrap_or_default(),
        defaultValue,
        owner,
        onAnswer: Box::new(move |answer: &RunDialogAnswer| {
            if !answer.present || contentsView.is_destroyed() {
                return answer.clone();
            }
            if kindView != "prompt" {
                // `callback(kind === 'confirm' ? answer.accept : true, '')`: alert
                // always reports acceptance, confirm forwards the answer.
                (*callbackView)(kindView != "confirm" || answer.accept, "");
                return answer.clone();
            }
            let text = if answer.accept { Some(answer.text.clone().or(defaultView.clone()).unwrap_or_default()) } else { None };
            (*callbackView)(answer.accept, text.as_deref().unwrap_or(""));
            match text {
                None => answer.clone(),
                Some(text) => RunDialogAnswer { text: Some(text), ..answer.clone() },
            }
        }),
    });
    if id.is_none() {
        (*callback)(false, "");
    }
}

/// `mainFrameIdOf` + `watch` state of `watchBrowserNavigationRequests`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavigationWatch {
    pub mainFrameId: Option<String>,
    pub initialized: bool,
    pub initializing: bool,
}

/// The `watch()` half of `watchBrowserNavigationRequests`.
pub fn watch_navigation(contents: &mut dyn PageDebuggerContents, watch: &mut NavigationWatch, interceptPost: bool) {
    if contents.is_destroyed() || watch.initializing || (contents.debugger_is_attached() && watch.initialized) {
        return;
    }
    ensure_browser_debugger(contents, Consumer::Dialogs);
    watch.mainFrameId = None;
    watch.initializing = true;
    let result = (|| -> Result<(), String> {
        send(contents, "Page.enable", json!({}))?;
        send(contents, "Network.enable", json!({}))?;
        if interceptPost {
            send(contents, "Fetch.enable", paused_documents())?;
        }
        let tree = send(contents, "Page.getFrameTree", json!({}))?;
        watch.mainFrameId = main_frame_id_of(&tree);
        watch.initialized = watch.mainFrameId.is_some();
        Ok(())
    })();
    watch.initializing = false;
    if let Err(error) = result {
        log::warn(&format!("[kimi-desktop] browser navigation debugger setup failed: {error}"));
    }
}

/// The `debugger.on('message')` half of `watchBrowserNavigationRequests`.
pub fn watch_navigation_message(
    contents: &mut dyn PageDebuggerContents,
    watch: &NavigationWatch,
    method: &str,
    params: &Value,
    interceptPost: Option<&dyn Fn(&str, bool) -> bool>,
    onRequested: &dyn Fn(&str, &str, Option<&BrowserNavigationPostData>),
) {
    if method == "Fetch.requestPaused" {
        handle_paused_document(contents, if watch.initialized { watch.mainFrameId.as_deref() } else { None }, params, interceptPost, Some(onRequested));
        return;
    }
    if !watch.initialized {
        return;
    }
    if let Some(request) = main_frame_navigation_request(watch.mainFrameId.as_deref(), method, params) {
        onRequested(&request.url, &request.reason, None);
    }
    let post = if method == "Network.requestWillBeSent" && params.get("type").and_then(Value::as_str) == Some("Document") {
        main_frame_post_request(watch.mainFrameId.as_deref(), params)
    } else {
        None
    };
    if let Some(post) = post {
        onRequested(&post.url, "formSubmissionPost", None);
    }
}

/// One entry of the `installed` map.
#[derive(Clone)]
pub struct InstalledPageDialog {
    pub browserId: String,
    pub state: Rc<RefCell<PageHooks>>,
    pub contents: Rc<RefCell<dyn PageDebuggerContents>>,
}

impl std::fmt::Debug for InstalledPageDialog {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("InstalledPageDialog").field("browserId", &self.browserId).finish_non_exhaustive()
    }
}

/// `agentModeReady`: attach + sync, retry once when still missing, then reject
/// with the state-specific message.
pub fn agent_mode_ready(contents: &mut dyn PageDebuggerContents, state: &mut PageHooks, now: f64) -> Result<(), String> {
    fn missing(contents: &dyn PageDebuggerContents, state: &PageHooks) -> bool {
        !contents.is_destroyed() && state.is_agent_controlled() && (!state.initialized || !state.applied)
    }
    attach(contents, state, now);
    sync_agent_mode(contents, state, now);
    if missing(contents, state) {
        attach(contents, state, now);
        sync_agent_mode(contents, state, now);
    }
    if missing(contents, state) {
        return Err(if state.initialized {
            "File chooser interception is not active for this tab."
        } else {
            "Page dialog guards could not be installed in this tab."
        }
        .to_string());
    }
    Ok(())
}

/// `refreshBrowserPageDialogControl`.
pub fn refresh_browser_page_dialog_control(installed: &[InstalledPageDialog], now: f64) {
    for entry in installed {
        let mut contents = entry.contents.borrow_mut();
        if !contents.is_destroyed() {
            sync_agent_mode(&mut *contents, &mut entry.state.borrow_mut(), now);
        }
    }
}

/// `browserPageDialogControlReady`: `Promise.all` over the matching tabs, so
/// every tab is processed and the first rejection is returned.
pub fn browser_page_dialog_control_ready(browserId: &str, installed: &[InstalledPageDialog], now: f64) -> Result<(), String> {
    let mut results: Vec<Result<(), String>> = Vec::new();
    for entry in installed {
        if entry.browserId != browserId {
            continue;
        }
        let mut contents = entry.contents.borrow_mut();
        if contents.is_destroyed() {
            continue;
        }
        results.push(agent_mode_ready(&mut *contents, &mut entry.state.borrow_mut(), now));
    }
    for result in results {
        result?;
    }
    Ok(())
}

/// `internal.on('-cancel-dialogs')`: the broker filter for one installed page.
pub fn cancel_page_dialogs(owner: &mut dyn PageDialogOwner, dialogs: &mut dyn PageDialogCleaner) {
    let filter = cancel_dialogs_filter(owner.dialog_owner_id());
    dialogs.discard_browser_dialogs(&filter);
}

/// Owner identity shared by the installed hooks.
pub trait PageDialogOwner {
    fn dialog_owner_id(&self) -> u64;
}

/// `discardBrowserDialogs` (browser-dialogs.ts).
pub trait PageDialogCleaner {
    fn discard_browser_dialogs(&mut self, filter: &DiscardFilter);
}

/// `console-message` decision for the print marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintMarkerAction {
    Ignore,
    /// Not agent-controlled: replay `window.print()` in the isolated world.
    ReplayPrint,
    /// Agent-controlled: block and notice.
    BlockPrint,
}

pub fn print_marker_action(message: &str, isAgentControlled: bool) -> PrintMarkerAction {
    if message != print_marker() {
        return PrintMarkerAction::Ignore;
    }
    if isAgentControlled {
        PrintMarkerAction::BlockPrint
    } else {
        PrintMarkerAction::ReplayPrint
    }
}

/// `login` notice site: the proxy host, else the page origin, else the host.
pub fn login_site(url: &str, host: &str, isProxy: bool) -> String {
    if isProxy {
        return format!("the proxy {host}");
    }
    let origin = browser_page_origin(url);
    if origin.is_empty() {
        host.to_string()
    } else {
        origin
    }
}

pub fn http_auth_notice(site: &str) -> String {
    format!("{site} asked for a username and password (HTTP authentication). HTTP authentication is not supported in the built-in browser, so the request was cancelled and neither the agent nor the user can sign in here; tell the user to open the page in their default browser if they need it.")
}

pub fn client_certificate_notice(origin: &str) -> String {
    let site = if origin.is_empty() { "The site" } else { origin };
    format!("{site} asked for a client certificate. Client certificates are not sent while the browser tool controls the tab, so the request was cancelled and the page may fail to load; tell the user to open the page in their default browser if they need it.")
}

/// `select-client-certificate`: only intercepted while the agent controls the tab.
pub fn client_certificate_handled(isAgentControlled: bool) -> bool {
    isAgentControlled
}

/// What the installed page's `did-navigate` / `render-process-gone` handlers
/// do to the dialog broker, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageLifecycleEffects {
    pub generation_bump: bool,
    pub discard: Vec<DiscardFilter>,
}

/// `discardBrowserDialogs({ owner, kinds? })` selector.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscardFilter {
    pub owner: u64,
    pub kinds: Option<Vec<String>>,
}

impl DiscardFilter {
    pub fn matches(&self, owner: u64, kind: &str) -> bool {
        self.owner == owner && self.kinds.as_ref().map(|kinds| kinds.iter().any(|item| item == kind)).unwrap_or(true)
    }
}

/// `did-navigate`: bump the generation and drop file/beforeunload dialogs.
pub fn did_navigate_effects(owner: u64) -> PageLifecycleEffects {
    PageLifecycleEffects { generation_bump: true, discard: vec![DiscardFilter { owner, kinds: Some(vec!["file".to_string(), "beforeunload".to_string()]) }] }
}

/// `render-process-gone`: bump the generation and drop every dialog.
pub fn render_process_gone_effects(owner: u64) -> PageLifecycleEffects {
    PageLifecycleEffects { generation_bump: true, discard: vec![DiscardFilter { owner, kinds: None }] }
}

/// `destroyed`: uninstall and drop every dialog (no generation bump).
pub fn destroyed_effects(owner: u64) -> PageLifecycleEffects {
    PageLifecycleEffects { generation_bump: false, discard: vec![DiscardFilter { owner, kinds: None }] }
}

/// `-cancel-dialogs`: drop alert/confirm/prompt dialogs only.
pub fn cancel_dialogs_filter(owner: u64) -> DiscardFilter {
    DiscardFilter { owner, kinds: Some(vec!["alert".to_string(), "confirm".to_string(), "prompt".to_string()]) }
}

// ---------------------------------------------------------------------------
// installBrowserPageDialogs
// ---------------------------------------------------------------------------

/// `NavigationDetails` of `did-start-navigation`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavigationDetails {
    pub isMainFrame: bool,
    pub isSameDocument: bool,
}

/// `ConsoleMessageEvent` of `console-message`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConsoleMessageEvent {
    pub message: Option<String>,
}

/// `LoginDetails` / `AuthInfo` of the `login` event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoginDetails {
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthInfo {
    pub isProxy: bool,
    pub host: String,
}

/// One listener `installBrowserPageDialogs` registers on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageDialogListener {
    RunDialog,
    CancelDialogs,
    BeforeInput,
    BeforeMouse,
    DidNavigate,
    RenderProcessGone,
    Destroyed,
    DidStartNavigation,
    ConsoleMessage,
    SelectBluetoothDevice,
    Login,
    SelectClientCertificate,
    DebuggerDetach,
    DebuggerMessage,
}

/// How a listener is subscribed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageDialogSubscriptionKind {
    On,
    Once,
    Debugger,
}

/// One `(channel, listener, kind)` subscription in registration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageDialogSubscription {
    pub channel: &'static str,
    pub listener: PageDialogListener,
    pub kind: PageDialogSubscriptionKind,
}

/// The listeners `installBrowserPageDialogs` registers, in the TS order:
/// `internal.on` run-dialog, the input holds, lifecycle handlers, the
/// `once('destroyed')`, navigation, print, Bluetooth, HTTP auth and client
/// certificate, then the debugger `detach` / `message` handlers.
pub fn page_dialog_subscriptions() -> Vec<PageDialogSubscription> {
    use PageDialogListener::*;
    use PageDialogSubscriptionKind::*;
    let subscription = |channel: &'static str, listener, kind| PageDialogSubscription { channel, listener, kind };
    vec![
        subscription("-run-dialog", RunDialog, On),
        subscription("-cancel-dialogs", CancelDialogs, On),
        subscription("before-input-event", BeforeInput, On),
        subscription("before-mouse-event", BeforeMouse, On),
        subscription("did-navigate", DidNavigate, On),
        subscription("render-process-gone", RenderProcessGone, On),
        subscription("destroyed", Destroyed, Once),
        subscription("did-start-navigation", DidStartNavigation, On),
        subscription("console-message", ConsoleMessage, On),
        subscription("select-bluetooth-device", SelectBluetoothDevice, On),
        subscription("login", Login, On),
        subscription("select-client-certificate", SelectClientCertificate, On),
        subscription("detach", DebuggerDetach, Debugger),
        subscription("message", DebuggerMessage, Debugger),
    ]
}

/// The `WebContents` surface `installBrowserPageDialogs` subscribes to. The
/// host wires each registered [`PageDialogListener`] to its Electron event and
/// calls the matching [`PageDialogHandlers`] method; defaults are no-ops.
pub trait PageDialogsHost: PageDebuggerContents {
    /// `internal.removeAllListeners('-run-dialog')`.
    fn remove_all_listeners(&mut self, _channel: &str) {}
    /// `contents.on(channel, listener)`.
    fn on(&mut self, _channel: &str, _listener: PageDialogListener) {}
    /// `contents.once(channel, listener)`.
    fn once(&mut self, _channel: &str, _listener: PageDialogListener) {}
    /// `contents.debugger.on(channel, listener)`.
    fn on_debugger(&mut self, _channel: &str, _listener: PageDialogListener) {}
    /// `contents.executeJavaScriptInIsolatedWorld(BROWSER_ANNOTATION_WORLD,
    /// [{ code: 'window.print()' }], true)`.
    fn execute_print_in_isolated_world(&mut self) -> Result<Value, String> {
        Ok(Value::Null)
    }
}

#[derive(Default)]
pub struct DesktopPageDialogsHost {
    pub debugger: BrowserDebuggerState,
    pub attached: bool,
    pub destroyed: bool,
    pub url: String,
    pub owner_id: u64,
}

impl BrowserDebuggerHost for DesktopPageDialogsHost {
    fn debugger_state(&mut self) -> &mut BrowserDebuggerState {
        &mut self.debugger
    }
    fn debugger_is_attached(&self) -> bool {
        self.attached
    }
    fn debugger_attach(&mut self, _protocol_version: &str) {
        self.attached = true;
    }
    fn debugger_detach(&mut self) {
        self.attached = false;
    }
    fn debugger_send_command(&mut self, method: &str, _params: Value) -> Result<Value, String> {
        Err(format!("CDP command '{}' requires live Electron debugger", method))
    }
    fn is_destroyed(&self) -> bool {
        self.destroyed
    }
}

impl PageDebuggerContents for DesktopPageDialogsHost {
    fn get_url(&self) -> String {
        self.url.clone()
    }
    fn dialog_owner_id(&self) -> u64 {
        self.owner_id
    }
}

impl PageDialogsHost for DesktopPageDialogsHost {}

/// The process-wide services the installed listeners call into. The dialog
/// broker store lives in the caller (the Rust twin of `browser-dialogs.ts` has
/// no runtime store yet); implementations forward to it.
pub trait PageDialogServices {
    /// `openBrowserDialog` (browser-dialogs.ts).
    fn open_browser_dialog(&mut self, input: BrowserDialogInput<'_>) -> Option<String>;
    /// `discardBrowserDialogs` (browser-dialogs.ts).
    fn discard_browser_dialogs(&mut self, filter: &DiscardFilter);
    /// `pushAgentBrowserNotice` (browser-dialogs.ts); forward as
    /// `Some(browser_id)` to [`push_agent_browser_notice`] from browser-sites.
    fn push_agent_browser_notice(&mut self, browser_id: &str, message: &str, event: Option<&BrowserDialogEvent>);
}

/// The handlers `installBrowserPageDialogs` registers. Methods take `&mut self`
/// because the page hook state is shared with the debugger listeners.
pub struct PageDialogHandlers<'a> {
    pub host: &'a mut dyn PageDialogsHost,
    pub services: &'a mut dyn PageDialogServices,
    pub state: Rc<RefCell<PageHooks>>,
}

std::thread_local! {
    static INSTALLED_PAGES: RefCell<Vec<(u64, Rc<RefCell<PageHooks>>)>> = const { RefCell::new(Vec::new()) };
}

/// `installed`: the map of pages with installed dialog hooks.
pub fn installed_pages() -> Vec<(u64, Rc<RefCell<PageHooks>>)> {
    INSTALLED_PAGES.with(|installed| installed.borrow().clone())
}

/// Clear the installed map (between hosts in tests, or when a host tears
/// down every page).
pub fn reset_installed_pages() {
    INSTALLED_PAGES.with(|installed| installed.borrow_mut().clear());
}

fn installed_set(contents_id: u64, state: &Rc<RefCell<PageHooks>>) {
    INSTALLED_PAGES.with(|installed| {
        let mut installed = installed.borrow_mut();
        if let Some(entry) = installed.iter_mut().find(|(id, _)| *id == contents_id) {
            entry.1 = state.clone();
        } else {
            installed.push((contents_id, state.clone()));
        }
    });
}

fn installed_get(contents_id: u64) -> Option<Rc<RefCell<PageHooks>>> {
    INSTALLED_PAGES.with(|installed| installed.borrow().iter().find(|(id, _)| *id == contents_id).map(|(_, state)| state.clone()))
}

/// `installed.get(contents) === state`.
pub fn installed_is(contents_id: u64, state: &Rc<RefCell<PageHooks>>) -> bool {
    installed_get(contents_id).map(|entry| Rc::ptr_eq(&entry, state)).unwrap_or(false)
}

fn installed_delete(contents_id: u64) {
    INSTALLED_PAGES.with(|installed| installed.borrow_mut().retain(|(id, _)| *id != contents_id));
}

impl<'a> PageDialogHandlers<'a> {
    /// `internal.on('-run-dialog')`.
    pub fn run_dialog(&mut self, info: &RunDialogInfo, callback: &mut RunDialogCallback<'_>) {
        let mut state = self.state.borrow_mut();
        handle_run_dialog(self.host, &mut state, info, callback, &mut ServiceDialogOpener { services: &mut *self.services });
    }

    /// `internal.on('-cancel-dialogs')`.
    pub fn cancel_dialogs(&mut self) {
        let owner = self.host.dialog_owner_id();
        self.services.discard_browser_dialogs(&cancel_dialogs_filter(owner));
    }

    /// `holdInput` on `before-input-event` / `before-mouse-event`: returns
    /// whether the host must call `event.preventDefault()`.
    pub fn hold_input(&self, now: f64) -> bool {
        holds_user_input(&self.state.borrow(), now)
    }

    /// `did-navigate`: bump the generation and drop file/beforeunload dialogs.
    pub fn did_navigate(&mut self) {
        let owner = self.host.dialog_owner_id();
        let effects = did_navigate_effects(owner);
        self.apply_lifecycle(&effects);
    }

    /// `render-process-gone`: bump the generation and drop every dialog.
    pub fn render_process_gone(&mut self) {
        let owner = self.host.dialog_owner_id();
        let effects = render_process_gone_effects(owner);
        self.apply_lifecycle(&effects);
    }

    /// `destroyed`: uninstall and drop every dialog.
    pub fn destroyed(&mut self) {
        let owner = self.host.dialog_owner_id();
        installed_delete(owner);
        let effects = destroyed_effects(owner);
        self.apply_lifecycle(&effects);
    }

    fn apply_lifecycle(&mut self, effects: &PageLifecycleEffects) {
        if effects.generation_bump {
            self.state.borrow_mut().generation += 1;
        }
        for filter in &effects.discard {
            self.services.discard_browser_dialogs(filter);
        }
    }

    /// `did-start-navigation`: re-attach on cross-document main-frame navigations.
    pub fn did_start_navigation(&mut self, details: &NavigationDetails, now: f64) {
        if details.isMainFrame && !details.isSameDocument {
            let mut state = self.state.borrow_mut();
            attach(self.host, &mut state, now);
        }
    }

    /// `console-message`: replay print for the user, block it for the agent.
    pub fn console_message(&mut self, event: &ConsoleMessageEvent) {
        let message = event.message.as_deref().unwrap_or("");
        let is_agent_controlled = self.state.borrow().is_agent_controlled();
        match print_marker_action(message, is_agent_controlled) {
            PrintMarkerAction::Ignore => {}
            PrintMarkerAction::ReplayPrint => {
                if let Err(error) = self.host.execute_print_in_isolated_world() {
                    log::warn(&format!("[kimi-desktop] browser print failed: {error}"));
                }
            }
            PrintMarkerAction::BlockPrint => {
                let browser_id = self.state.borrow().options.browserId.clone();
                let origin = browser_page_origin(&self.host.get_url());
                let event = BrowserDialogEvent { kind: "print".to_string(), origin, ..Default::default() };
                self.services.push_agent_browser_notice(&browser_id, PRINT_BLOCKED_NOTICE, Some(&event));
            }
        }
    }

    /// `select-bluetooth-device`: always cancelled, in the TS order
    /// (`preventDefault`, answer the picker with `''`, then notice).
    pub fn select_bluetooth_device(&mut self, preventDefault: &mut dyn FnMut(), choose: &mut dyn FnMut(&str)) {
        preventDefault();
        choose("");
        let browser_id = self.state.borrow().options.browserId.clone();
        let origin = browser_page_origin(&self.host.get_url());
        let event = BrowserDialogEvent { kind: "bluetooth".to_string(), origin, ..Default::default() };
        self.services.push_agent_browser_notice(&browser_id, BLUETOOTH_NOTICE, Some(&event));
    }

    /// `login`: report the HTTP authentication request.
    pub fn login(&mut self, details: &LoginDetails, auth_info: &AuthInfo) {
        let browser_id = self.state.borrow().options.browserId.clone();
        let site = login_site(&details.url, &auth_info.host, auth_info.isProxy);
        self.services.push_agent_browser_notice(&browser_id, &http_auth_notice(&site), None);
    }

    /// `select-client-certificate`: while the agent controls the tab, cancel
    /// the request in the TS order (`preventDefault`, empty callback, notice).
    pub fn select_client_certificate(&mut self, url: &str, preventDefault: &mut dyn FnMut(), certificates: &mut dyn ClientCertificateCallback) {
        let is_agent_controlled = self.state.borrow().is_agent_controlled();
        if !client_certificate_handled(is_agent_controlled) {
            return;
        }
        preventDefault();
        certificates.choose();
        let browser_id = self.state.borrow().options.browserId.clone();
        let notice = client_certificate_notice(&browser_page_origin(url));
        self.services.push_agent_browser_notice(&browser_id, &notice, None);
    }

    /// `contents.debugger.on('detach')`: `state.initialized = false`.
    pub fn debugger_detached(&mut self) {
        self.state.borrow_mut().initialized = false;
    }

    /// `contents.debugger.on('message')`.
    pub fn debugger_message(&mut self, method: &str, params: &Value, now: f64, chooser: &mut dyn FileChooserHandler) {
        if method == "Page.fileChooserOpened" {
            let params = FileChooserParams::from_params(params);
            let mut state = self.state.borrow_mut();
            if let Err(error) = handle_file_chooser(self.host, &mut state, &params, chooser) {
                log::warn(&format!("[kimi-desktop] browser file chooser failed: {error}"));
            }
            return;
        }
        if method == "Fetch.requestPaused" {
            let (main_frame_id, intercept_post, on_requested) = {
                let state = self.state.borrow();
                (state.mainFrameId.clone(), state.options.interceptPost.clone(), state.options.onNavigationRequested.clone())
            };
            handle_paused_document(
                self.host,
                main_frame_id.as_deref(),
                params,
                intercept_post.as_ref().map(|f| &**f as &dyn Fn(&str, bool) -> bool),
                on_requested.as_ref().map(|f| &**f as &dyn Fn(&str, &str, Option<&BrowserNavigationPostData>)),
            );
            return;
        }
        let (main_frame_id, on_requested) = {
            let state = self.state.borrow();
            (state.mainFrameId.clone(), state.options.onNavigationRequested.clone())
        };
        if let Some(request) = main_frame_navigation_request(main_frame_id.as_deref(), method, params) {
            if let Some(on_requested) = &on_requested {
                on_requested(&request.url, &request.reason, None);
            }
        }
        let post = if method == "Network.requestWillBeSent" && params.get("type").and_then(Value::as_str) == Some("Document") {
            main_frame_post_request(main_frame_id.as_deref(), params)
        } else {
            None
        };
        if let Some(post) = post {
            if let Some(on_requested) = &on_requested {
                on_requested(&post.url, "formSubmissionPost", None);
            }
        }
    }

    /// `watch()` of `watchBrowserNavigationRequests`.
    pub fn watch(&mut self, watch: &mut NavigationWatch, intercept_post: bool) {
        watch_navigation(self.host, watch, intercept_post);
    }

    /// `debugger.on('message')` of `watchBrowserNavigationRequests`.
    pub fn watch_message(
        &mut self,
        watch: &NavigationWatch,
        method: &str,
        params: &Value,
        intercept_post: Option<&dyn Fn(&str, bool) -> bool>,
        on_requested: &dyn Fn(&str, &str, Option<&BrowserNavigationPostData>),
    ) {
        watch_navigation_message(self.host, watch, method, params, intercept_post, on_requested);
    }

    /// Deliver one registered listener with its event payload.
    pub fn dispatch(&mut self, listener: PageDialogListener, event: PageEvent<'_, '_>, now: f64) {
        match (listener, event) {
            (PageDialogListener::RunDialog, PageEvent::RunDialog { info, callback }) => self.run_dialog(info, callback),
            (PageDialogListener::CancelDialogs, _) => self.cancel_dialogs(),
            (PageDialogListener::BeforeInput | PageDialogListener::BeforeMouse, PageEvent::Input { preventDefault }) => {
                if self.hold_input(now) {
                    preventDefault();
                }
            }
            (PageDialogListener::DidNavigate, _) => self.did_navigate(),
            (PageDialogListener::RenderProcessGone, _) => self.render_process_gone(),
            (PageDialogListener::Destroyed, _) => self.destroyed(),
            (PageDialogListener::DidStartNavigation, PageEvent::Navigation { details }) => self.did_start_navigation(details, now),
            (PageDialogListener::ConsoleMessage, PageEvent::Console { event }) => self.console_message(event),
            (PageDialogListener::SelectBluetoothDevice, PageEvent::Bluetooth { preventDefault, choose }) => {
                self.select_bluetooth_device(preventDefault, choose)
            }
            (PageDialogListener::Login, PageEvent::Login { details, auth_info }) => self.login(details, auth_info),
            (PageDialogListener::SelectClientCertificate, PageEvent::ClientCertificate { url, preventDefault, certificates }) => {
                self.select_client_certificate(url, preventDefault, certificates)
            }
            (PageDialogListener::DebuggerDetach, _) => self.debugger_detached(),
            (PageDialogListener::DebuggerMessage, PageEvent::DebuggerMessage { method, params, chooser }) => {
                self.debugger_message(method, params, now, chooser)
            }
            _ => {}
        }
    }
}

/// The payload of one listener event the host delivers. `'event` is the
/// payload lifetime and `'callback` the lifetime of the run-dialog callback.
pub enum PageEvent<'event, 'callback> {
    RunDialog { info: &'event RunDialogInfo, callback: &'event mut Box<dyn FnMut(bool, &str) + 'callback> },
    Input { preventDefault: &'event mut dyn FnMut() },
    Navigation { details: &'event NavigationDetails },
    Console { event: &'event ConsoleMessageEvent },
    Bluetooth { preventDefault: &'event mut dyn FnMut(), choose: &'event mut dyn FnMut(&str) },
    Login { details: &'event LoginDetails, auth_info: &'event AuthInfo },
    ClientCertificate { url: &'event str, preventDefault: &'event mut dyn FnMut(), certificates: &'event mut dyn ClientCertificateCallback },
    DebuggerMessage { method: &'event str, params: &'event Value, chooser: &'event mut dyn FileChooserHandler },
}

/// The certificate callback of `select-client-certificate` takes no arguments.
pub trait ClientCertificateCallback {
    fn choose(&mut self);
}

struct ServiceDialogOpener<'a> {
    services: &'a mut dyn PageDialogServices,
}

impl PageDialogOpener for ServiceDialogOpener<'_> {
    fn open_browser_dialog(&mut self, input: BrowserDialogInput<'_>) -> Option<String> {
        self.services.open_browser_dialog(input)
    }
}

/// `installBrowserPageDialogs`: seed the `PageHooks` state, replace the
/// run-dialog listeners, subscribe everything in the TS order and attach.
pub fn install_browser_page_dialogs(
    host: &mut dyn PageDialogsHost,
    options: BrowserPageDialogOptions,
    now: f64,
) -> Rc<RefCell<PageHooks>> {
    let state = Rc::new(RefCell::new(PageHooks::new(options)));
    installed_set(host.dialog_owner_id(), &state);
    host.remove_all_listeners("-run-dialog");
    for subscription in page_dialog_subscriptions() {
        match subscription.kind {
            PageDialogSubscriptionKind::On => host.on(subscription.channel, subscription.listener),
            PageDialogSubscriptionKind::Once => host.once(subscription.channel, subscription.listener),
            PageDialogSubscriptionKind::Debugger => host.on_debugger(subscription.channel, subscription.listener),
        }
    }
    {
        let mut hooks = state.borrow_mut();
        attach(host, &mut *hooks, now);
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_browser_page_origin() {
        assert_eq!(browser_page_origin("https://example.com/a/b?q=1"), "https://example.com");
        assert_eq!(browser_page_origin("https://example.com:443/x"), "https://example.com");
        assert_eq!(browser_page_origin("http://user:pw@host:8080/x"), "http://host:8080");
        assert_eq!(browser_page_origin("about:blank"), "about://");
        assert_eq!(browser_page_origin("data:text/html,hi"), "data://");
        assert_eq!(browser_page_origin("file:///tmp/a.txt"), "file://");
        assert_eq!(browser_page_origin("not a url"), "");
        assert_eq!(browser_page_origin(""), "");
    }

    #[core::prelude::v1::test]
    fn filters_file_accept_values() {
        let accept = vec![".PNG".to_string(), ".png".to_string(), "image/jpeg".to_string(), ".tar.gz".to_string(), ".a".to_string(), format!(".{}", "x".repeat(33))];
        let filters = browser_file_filters(&accept).unwrap();
        assert_eq!(filters.len(), 2);
        assert_eq!(filters[0].name, "png, a");
        assert_eq!(filters[0].extensions, vec!["png".to_string(), "a".to_string()]);
        assert_eq!(filters[1].name, "*");
        assert_eq!(filters[1].extensions, vec!["*".to_string()]);
        assert_eq!(browser_file_filters(&["image/*".to_string()]), None);
        assert_eq!(browser_file_filters(&[]), None);
        assert_eq!(browser_file_filters(&[".Ab_C+1-2".to_string()]).unwrap()[0].extensions, vec!["ab_c+1-2".to_string()]);
        // JS `$` does not match before a trailing newline, so the item is dropped.
        assert_eq!(browser_file_filters(&[".txt\n".to_string()]), None);
        let options = open_dialog_options(&accept, true);
        assert_eq!(options.properties, vec!["openFile".to_string(), "multiSelections".to_string()]);
        assert!(options.filters.is_some());
        assert_eq!(open_dialog_options(&accept, false).properties, vec!["openFile".to_string()]);
    }

    #[core::prelude::v1::test]
    fn clips_utf16_text() {
        assert_eq!(clip("short", 10), "short");
        assert_eq!(clip("abcdef", 4), "abc…");
        assert_eq!(clip("abcdef", 6), "abcdef");
        assert_eq!(clip("abcdef", 0), "abcde…");
        // UTF-16 length: each emoji is two units.
        assert_eq!(clip("😀x", 3), "😀x");
        // Slicing between surrogate halves yields a lone surrogate (U+FFFD after
        // lossy decoding), exactly like JS would keep half an emoji.
        assert_eq!(clip("😀x", 2), "\u{FFFD}…");
    }

    fn tree() -> FrameTreeNode {
        FrameTreeNode {
            frame: Some(FrameInfo { id: Some(json!("main")), url: Some(json!("https://main.test/")), securityOrigin: Some(json!("https://main.test")) }),
            childFrames: vec![FrameTreeNode {
                frame: Some(FrameInfo { id: Some(json!("child")), url: Some(json!("https://child.test/x")), securityOrigin: Some(json!("null")) }),
                childFrames: vec![FrameTreeNode {
                    frame: Some(FrameInfo { id: Some(json!("deep")), url: Some(json!("https://deep.test/y/z")), securityOrigin: None }),
                    childFrames: vec![],
                }],
            }],
        }
    }

    #[core::prelude::v1::test]
    fn finds_frames_and_their_origins() {
        assert_eq!(find_frame(Some(&tree()), "child").unwrap().url, Some(json!("https://child.test/x")));
        assert!(find_frame(Some(&tree()), "missing").is_none());
        assert!(find_frame(None, "child").is_none());
        assert_eq!(frame_origin_from_tree(Some(&tree()), &json!("main")), Some("https://main.test".to_string()));
        // A `null` security origin falls back to the frame URL origin.
        assert_eq!(frame_origin_from_tree(Some(&tree()), &json!("child")), Some("https://child.test".to_string()));
        assert_eq!(frame_origin_from_tree(Some(&tree()), &json!("deep")), Some("https://deep.test".to_string()));
        assert_eq!(frame_origin_from_tree(Some(&tree()), &json!(1)), None);
        assert_eq!(frame_origin_from_tree(None, &json!("main")), None);
        // A tree JSON without frame objects keeps nested frames addressable.
        let parsed = frame_tree_node_from_value(&json!({ "childFrames": [{ "frame": { "id": "leaf", "url": "https://leaf.test/" } }] }));
        assert_eq!(frame_origin_from_tree(Some(&parsed), &json!("leaf")), Some("https://leaf.test".to_string()));
    }

    #[core::prelude::v1::test]
    fn reads_main_frame_id() {
        assert_eq!(main_frame_id_of(&json!({ "frameTree": { "frame": { "id": "f1" } } })), Some("f1".to_string()));
        assert_eq!(main_frame_id_of(&json!({ "frameTree": { "frame": { "id": 3 } } })), None);
        assert_eq!(main_frame_id_of(&json!({})), None);
    }

    #[core::prelude::v1::test]
    fn extracts_main_frame_navigation_requests() {
        let params = json!({ "frameId": "f1", "url": "https://next.test/", "reason": "link", "disposition": "currentTab" });
        assert_eq!(
            main_frame_navigation_request(Some("f1"), "Page.frameRequestedNavigation", &params),
            Some(NavigationRequest { url: "https://next.test/".into(), reason: "link".into() })
        );
        assert_eq!(
            main_frame_navigation_request(None, "Page.frameRequestedNavigation", &params),
            Some(NavigationRequest { url: "https://next.test/".into(), reason: "link".into() })
        );
        assert!(main_frame_navigation_request(Some("other"), "Page.frameRequestedNavigation", &params).is_none());
        assert!(main_frame_navigation_request(Some("f1"), "Other", &params).is_none());
        let mut new_tab = params.clone();
        new_tab["disposition"] = json!("newForegroundTab");
        assert!(main_frame_navigation_request(Some("f1"), "Page.frameRequestedNavigation", &new_tab).is_none());
        assert!(main_frame_navigation_request(Some("f1"), "Page.frameRequestedNavigation", &json!({ "url": 1 })).is_none());
    }

    #[core::prelude::v1::test]
    fn extracts_main_frame_post_requests() {
        let params = json!({
            "frameId": "f1",
            "request": {
                "url": "https://form.test/submit",
                "method": "POST",
                "headers": { "Content-Type": "application/json", "Other": "x" },
                "postData": "{\"a\":1}"
            }
        });
        let post = main_frame_post_request(Some("f1"), &params).unwrap();
        assert_eq!(post.url, "https://form.test/submit");
        assert_eq!(post.data, Some(BrowserNavigationPostData { bytes: b"{\"a\":1}".to_vec(), contentType: Some("application/json".into()) }));
        assert!(main_frame_post_request(Some("other"), &params).is_none());
        assert!(main_frame_post_request(None, &params).is_some());

        let get = json!({ "request": { "url": "https://form.test/", "method": "GET" } });
        assert!(main_frame_post_request(None, &get).is_none());

        // Entries are used when postData is absent; base64 chunks are joined.
        let entries = json!({
            "request": {
                "url": "https://form.test/",
                "method": "POST",
                "postDataEntries": [{ "bytes": "YQ==" }, { "bytes": "YmM=" }]
            }
        });
        let post = main_frame_post_request(None, &entries).unwrap();
        assert_eq!(post.data, Some(BrowserNavigationPostData { bytes: b"abc".to_vec(), contentType: None }));

        // An incomplete entry list yields no data at all.
        let incomplete = json!({
            "request": {
                "url": "https://form.test/",
                "method": "POST",
                "postData": "x",
                "postDataEntries": [{ "bytes": "YQ==" }, {}]
            }
        });
        assert_eq!(main_frame_post_request(None, &incomplete).unwrap().data, None);

        // Empty entry list with no postData yields no data.
        let empty = json!({ "request": { "url": "https://form.test/", "method": "POST", "postDataEntries": [] } });
        assert_eq!(main_frame_post_request(None, &empty).unwrap().data, None);
    }

    #[core::prelude::v1::test]
    fn decodes_base64_like_buffer_from() {
        assert_eq!(decode_base64("YQ=="), b"a".to_vec());
        assert_eq!(decode_base64("YWJj"), b"abc".to_vec());
        assert_eq!(decode_base64("YWI="), b"ab".to_vec());
        assert_eq!(decode_base64(""), Vec::<u8>::new());
        // Unpadded input decodes up to the last complete byte.
        assert_eq!(decode_base64("YQ"), b"a".to_vec());
        // Characters outside the alphabet are skipped.
        assert_eq!(decode_base64("Y!W$Jj"), b"abc".to_vec());
    }

    #[core::prelude::v1::test]
    fn parses_file_input_descriptions() {
        assert_eq!(parse_file_input_description(None), None);
        assert_eq!(parse_file_input_description(Some(&json!("text"))), None);
        let parsed = parse_file_input_description(Some(&json!({ "accept": " .png, image/jpeg ,, .txt ", "directory": true }))).unwrap();
        assert_eq!(parsed.accept, vec![".png".to_string(), "image/jpeg".to_string(), ".txt".to_string()]);
        assert!(parsed.directory);
        let parsed = parse_file_input_description(Some(&json!({ "accept": 5 }))).unwrap();
        assert_eq!(parsed.accept, Vec::<String>::new());
        assert!(!parsed.directory);
        let many: Vec<String> = (0..100).map(|index| format!(".x{index}")).collect();
        let parsed = parse_file_input_description(Some(&json!({ "accept": many.join(",") }))).unwrap();
        assert_eq!(parsed.accept.len(), FILE_ACCEPT_ITEMS_MAX);
    }

    #[core::prelude::v1::test]
    fn clamps_file_accept_chars() {
        let long = format!("{},.txt", "a".repeat(FILE_ACCEPT_CHARS_MAX));
        let parsed = parse_file_input_description(Some(&json!({ "accept": long }))).unwrap();
        assert_eq!(parsed.accept, vec!["a".repeat(FILE_ACCEPT_CHARS_MAX)]);
        assert!(describe_file_input_script().contains(&format!("slice(0, {FILE_ACCEPT_CHARS_MAX})")));
    }

    fn hooks(agent: bool, applied: bool, enabling: bool, pending: u32, holdUntil: f64) -> PageHooks {
        let mut hooks = PageHooks::new(BrowserPageDialogOptions { browserId: "b1".into(), isAgentControlled: Rc::new(move || agent), ..Default::default() });
        hooks.applied = applied;
        hooks.enabling = enabling;
        hooks.pending = pending;
        hooks.holdUntil = holdUntil;
        hooks
    }

    #[core::prelude::v1::test]
    fn holds_user_input_only_while_handing_back() {
        assert!(holds_user_input(&hooks(false, true, false, 1, 100.0), 50.0));
        assert!(holds_user_input(&hooks(false, false, true, 1, 100.0), 50.0));
        assert!(!holds_user_input(&hooks(false, true, false, 1, 100.0), 100.0));
        assert!(!holds_user_input(&hooks(false, true, false, 0, 100.0), 50.0));
        assert!(!holds_user_input(&hooks(false, false, false, 1, 100.0), 50.0));
        assert!(!holds_user_input(&hooks(true, true, false, 1, 100.0), 50.0));
    }

    struct FakeContents {
        attached: bool,
        destroyed: bool,
        url: String,
        state: BrowserDebuggerState,
        sent: Vec<(String, Value)>,
        fail_on: Option<String>,
        frameTree: Value,
    }

    impl FakeContents {
        fn new() -> Self {
            Self {
                attached: true,
                destroyed: false,
                url: "https://page.test/".into(),
                state: BrowserDebuggerState::default(),
                sent: Vec::new(),
                fail_on: None,
                frameTree: json!({ "frameTree": { "frame": { "id": "root", "url": "https://root.test/", "securityOrigin": "https://root.test" } } }),
            }
        }
    }

    impl BrowserDebuggerHost for FakeContents {
        fn debugger_state(&mut self) -> &mut BrowserDebuggerState {
            &mut self.state
        }
        fn debugger_is_attached(&self) -> bool {
            self.attached
        }
        fn debugger_attach(&mut self, _protocolVersion: &str) {
            self.attached = true;
        }
        fn debugger_detach(&mut self) {
            self.attached = false;
        }
        fn debugger_send_command(&mut self, method: &str, params: Value) -> Result<Value, String> {
            if self.fail_on.as_deref() == Some(method) {
                return Err("send failed".into());
            }
            self.sent.push((method.to_string(), params));
            match method {
                "Page.getFrameTree" => Ok(self.frameTree.clone()),
                "DOM.resolveNode" => Ok(json!({ "object": { "objectId": "node-1" } })),
                // The describe script reports a file input with no extension filter.
                "Runtime.callFunctionOn" => Ok(json!({ "result": { "value": { "accept": "", "directory": false } } })),
                _ => Ok(Value::Null),
            }
        }
        fn is_destroyed(&self) -> bool {
            self.destroyed
        }
    }

    impl PageDebuggerContents for FakeContents {
        fn get_url(&self) -> String {
            self.url.clone()
        }
        fn dialog_owner_id(&self) -> u64 {
            7
        }
    }

    #[core::prelude::v1::test]
    fn syncs_agent_mode_and_attaches_guards() {
        let mut contents = FakeContents::new();
        let mut state = hooks(true, false, false, 0, 0.0);
        sync_agent_mode(&mut contents, &mut state, 1000.0);
        assert!(state.applied);
        assert_eq!(state.pending, 0);
        assert_eq!(contents.sent.last().unwrap().0, "Page.setInterceptFileChooserDialog");
        assert_eq!(contents.sent.last().unwrap().1, json!({ "enabled": true }));

        // Handing control back records the hold window and disables interception.
        let mut state = hooks(false, true, false, 0, 0.0);
        sync_agent_mode(&mut contents, &mut state, 50.0);
        assert!(!state.applied);
        assert_eq!(state.holdUntil, 50.0 + USER_INPUT_HOLD_MS);
        assert_eq!(contents.sent.last().unwrap().1, json!({ "enabled": false }));

        // A detached debugger sends nothing.
        contents.attached = false;
        let mut state = hooks(true, false, false, 0, 0.0);
        sync_agent_mode(&mut contents, &mut state, 0.0);
        assert!(!state.applied);

        contents.attached = true;
        let mut state = hooks(false, true, false, 0, 0.0);
        assert_eq!(next_agent_mode_action(&state), AgentModeAction::Disable);
        state.applied = false;
        assert_eq!(next_agent_mode_action(&state), AgentModeAction::Skip);
        let state = hooks(true, false, false, 0, 0.0);
        assert_eq!(next_agent_mode_action(&state), AgentModeAction::Enable);

        // Attach installs the guards and records the main frame.
        let mut contents = FakeContents::new();
        let mut state = hooks(true, false, false, 0, 0.0);
        attach(&mut contents, &mut state, 0.0);
        assert!(state.initialized);
        assert!(state.applied);
        assert_eq!(state.mainFrameId, Some("root".to_string()));
        assert_eq!(contents.sent[0].0, "Page.enable");
        assert_eq!(contents.sent[1].0, "Network.enable");
        assert_eq!(contents.sent[2].0, "Page.addScriptToEvaluateOnNewDocument");
        assert!(contents.sent[2].1["source"].as_str().unwrap().contains("kimi-print-blocked-"));
        assert!(!contents.sent.iter().any(|(method, _)| method == "Fetch.enable"));

        // With a POST interceptor the document requests are paused.
        let mut contents = FakeContents::new();
        let mut state = hooks(true, false, false, 0, 0.0);
        state.options.interceptPost = Some(Rc::new(|_, _| false));
        attach(&mut contents, &mut state, 0.0);
        assert_eq!(contents.sent.iter().find(|(method, _)| method == "Fetch.enable").unwrap().1, paused_documents());
    }

    #[core::prelude::v1::test]
    fn paused_documents_continue_or_fail() {
        let mut contents = FakeContents::new();
        let params = json!({ "requestId": "r1", "frameId": "f1", "request": { "url": "https://a.test/", "method": "GET" } });
        handle_paused_document(&mut contents, Some("f1"), &params, None, None);
        assert_eq!(contents.sent.last().unwrap().0, "Fetch.continueRequest");
        assert_eq!(contents.sent.last().unwrap().1, json!({ "requestId": "r1" }));

        // Redirect interception fails the request and reports it.
        let mut contents = FakeContents::new();
        let seen = RefCell::new(Vec::new());
        let intercept = |url: &str, post: bool| {
            seen.borrow_mut().push((url.to_string(), post));
            true
        };
        let reports = RefCell::new(Vec::new());
        let onRequested = |url: &str, reason: &str, data: Option<&BrowserNavigationPostData>| reports.borrow_mut().push((url.to_string(), reason.to_string(), data.cloned()));
        {
            let interceptRef: &dyn Fn(&str, bool) -> bool = &intercept;
            let onRef: &dyn Fn(&str, &str, Option<&BrowserNavigationPostData>) = &onRequested;
            handle_paused_document(&mut contents, Some("f1"), &params, Some(interceptRef), Some(onRef));
        }
        assert_eq!(*seen.borrow(), vec![("https://a.test/".to_string(), false)]);
        assert_eq!(contents.sent.last().unwrap().0, "Fetch.failRequest");
        assert_eq!(contents.sent.last().unwrap().1, json!({ "requestId": "r1", "errorReason": "Aborted" }));
        assert_eq!(*reports.borrow(), vec![("https://a.test/".to_string(), "redirect".to_string(), None)]);

        // A non-main frame is never a redirect candidate.
        let mut contents = FakeContents::new();
        let other = json!({ "requestId": "r2", "frameId": "other", "request": { "url": "https://a.test/", "method": "GET" } });
        let always = |_: &str, _: bool| true;
        {
            let alwaysRef: &dyn Fn(&str, bool) -> bool = &always;
            handle_paused_document(&mut contents, Some("f1"), &other, Some(alwaysRef), None);
        }
        assert_eq!(contents.sent.last().unwrap().0, "Fetch.continueRequest");

        // Without a known main frame there is no redirect interception.
        let mut contents = FakeContents::new();
        {
            let alwaysRef: &dyn Fn(&str, bool) -> bool = &always;
            handle_paused_document(&mut contents, None, &other, Some(alwaysRef), None);
        }
        assert_eq!(contents.sent.last().unwrap().0, "Fetch.continueRequest");

        // POST interception reports the post data.
        let post = json!({ "requestId": "r3", "frameId": "f1", "request": { "url": "https://a.test/", "method": "POST", "postData": "x=1" } });
        let mut contents = FakeContents::new();
        let reports = RefCell::new(Vec::new());
        let onRequested = |url: &str, reason: &str, data: Option<&BrowserNavigationPostData>| reports.borrow_mut().push((url.to_string(), reason.to_string(), data.cloned()));
        {
            let alwaysRef: &dyn Fn(&str, bool) -> bool = &always;
            let onRef: &dyn Fn(&str, &str, Option<&BrowserNavigationPostData>) = &onRequested;
            handle_paused_document(&mut contents, Some("f1"), &post, Some(alwaysRef), Some(onRef));
        }
        assert_eq!(contents.sent.last().unwrap().0, "Fetch.failRequest");
        assert_eq!(reports.borrow()[0].1, "formSubmissionPost");
        assert_eq!(reports.borrow()[0].2, Some(BrowserNavigationPostData { bytes: b"x=1".to_vec(), contentType: None }));

        // A failing continue is logged, not propagated.
        let mut contents = FakeContents::new();
        contents.fail_on = Some("Fetch.continueRequest".into());
        handle_paused_document(&mut contents, Some("f1"), &params, None, None);
        assert!(contents.sent.is_empty());
    }

    struct Opener {
        answer: RunDialogAnswer,
        inputs: Vec<(String, String, Option<String>)>,
    }

    impl PageDialogOpener for Opener {
        fn open_browser_dialog(&mut self, mut input: BrowserDialogInput<'_>) -> Option<String> {
            self.inputs.push((input.kind.clone(), input.origin.clone(), input.defaultValue.clone()));
            let answer = self.answer.clone();
            let _ = (input.onAnswer)(&answer);
            Some(format!("dialog-{}", self.inputs.len()))
        }
    }

    #[core::prelude::v1::test]
    fn answers_run_dialogs_by_kind() {
        let mut contents = FakeContents::new();
        contents.url = "https://fallback.test/path".into();
        let mut state = hooks(true, true, false, 0, 0.0);

        let mut opener = Opener { answer: RunDialogAnswer { present: true, accept: true, text: None, by: "agent".into(), files: None }, inputs: Vec::new() };
        let mut calls = Vec::new();
        {
            let mut callback: RunDialogCallback<'_> = Box::new(|accept, text| calls.push((accept, text.to_string())));
            handle_run_dialog(&mut contents, &mut state, &RunDialogInfo { frame: Some(RunDialogFrame { origin: Some("https://o.test".into()), url: None }), dialogType: Some("confirm".into()), messageText: Some("sure?".into()), defaultPromptText: None }, &mut callback, &mut opener);
        }
        assert_eq!(calls, vec![(true, String::new())]);
        assert_eq!(opener.inputs, vec![("confirm".to_string(), "https://o.test".to_string(), None)]);

        // Prompt: missing text falls back to the default value.
        let mut opener = Opener { answer: RunDialogAnswer { present: true, accept: true, text: None, by: "agent".into(), files: None }, inputs: Vec::new() };
        let mut calls = Vec::new();
        {
            let mut callback: RunDialogCallback<'_> = Box::new(|accept, text| calls.push((accept, text.to_string())));
            handle_run_dialog(&mut contents, &mut state, &RunDialogInfo { frame: None, dialogType: Some("prompt".into()), messageText: None, defaultPromptText: Some("default".into()) }, &mut callback, &mut opener);
        }
        assert_eq!(calls, vec![(true, "default".to_string())]);
        assert_eq!(opener.inputs[0].1, "https://fallback.test");

        // Alert ignores the accept flag; other kinds are rejected up front.
        let mut opener = Opener { answer: RunDialogAnswer { present: true, accept: false, text: None, by: "agent".into(), files: None }, inputs: Vec::new() };
        let mut calls = Vec::new();
        {
            let mut callback: RunDialogCallback<'_> = Box::new(|accept, text| calls.push((accept, text.to_string())));
            handle_run_dialog(&mut contents, &mut state, &RunDialogInfo { dialogType: Some("alert".into()), ..Default::default() }, &mut callback, &mut opener);
            handle_run_dialog(&mut contents, &mut state, &RunDialogInfo { dialogType: Some("beforeunload".into()), ..Default::default() }, &mut callback, &mut opener);
        }
        assert_eq!(calls, vec![(true, String::new()), (false, String::new())]);
        assert_eq!(opener.inputs.len(), 1);

        // A rejected prompt answers with an empty text.
        let mut opener = Opener { answer: RunDialogAnswer { present: true, accept: false, text: Some("typed".into()), by: "agent".into(), files: None }, inputs: Vec::new() };
        let mut calls = Vec::new();
        {
            let mut callback: RunDialogCallback<'_> = Box::new(|accept, text| calls.push((accept, text.to_string())));
            handle_run_dialog(&mut contents, &mut state, &RunDialogInfo { dialogType: Some("prompt".into()), defaultPromptText: Some("default".into()), ..Default::default() }, &mut callback, &mut opener);
        }
        assert_eq!(calls, vec![(false, String::new())]);

        // A null answer leaves the callback untouched.
        let mut opener = Opener { answer: RunDialogAnswer { present: false, ..Default::default() }, inputs: Vec::new() };
        let mut calls = Vec::new();
        {
            let mut callback: RunDialogCallback<'_> = Box::new(|accept, text| calls.push((accept, text.to_string())));
            handle_run_dialog(&mut contents, &mut state, &RunDialogInfo { dialogType: Some("alert".into()), ..Default::default() }, &mut callback, &mut opener);
        }
        assert!(calls.is_empty());

        // A destroyed page is ignored by the answer.
        let mut destroyed = FakeContents::new();
        destroyed.destroyed = true;
        let mut opener = Opener { answer: RunDialogAnswer { present: true, accept: true, text: None, by: "agent".into(), files: None }, inputs: Vec::new() };
        let mut calls = Vec::new();
        {
            let mut callback: RunDialogCallback<'_> = Box::new(|accept, text| calls.push((accept, text.to_string())));
            handle_run_dialog(&mut destroyed, &mut state, &RunDialogInfo { dialogType: Some("confirm".into()), ..Default::default() }, &mut callback, &mut opener);
        }
        assert!(calls.is_empty());
    }

    #[core::prelude::v1::test]
    fn routes_navigation_messages() {
        let mut contents = FakeContents::new();
        let reports = RefCell::new(Vec::new());
        let onRequested = |url: &str, reason: &str, _: Option<&BrowserNavigationPostData>| reports.borrow_mut().push((url.to_string(), reason.to_string()));
        let watch = NavigationWatch { mainFrameId: Some("f1".to_string()), initialized: true, initializing: false };
        let params = json!({ "frameId": "f1", "url": "https://next.test/", "reason": "link", "disposition": "currentTab" });
        watch_navigation_message(&mut contents, &watch, "Page.frameRequestedNavigation", &params, None, &onRequested);
        assert_eq!(*reports.borrow(), vec![("https://next.test/".to_string(), "link".to_string())]);
        // Before initialization nothing is reported.
        let uninitialized = NavigationWatch { mainFrameId: Some("f1".to_string()), initialized: false, initializing: false };
        watch_navigation_message(&mut contents, &uninitialized, "Page.frameRequestedNavigation", &params, None, &onRequested);
        assert_eq!(reports.borrow().len(), 1);
        // A document POST reports formSubmissionPost.
        let post = json!({ "frameId": "f1", "type": "Document", "request": { "url": "https://form.test/", "method": "POST", "postData": "a" } });
        watch_navigation_message(&mut contents, &watch, "Network.requestWillBeSent", &post, None, &onRequested);
        assert_eq!(*reports.borrow().last().unwrap(), ("https://form.test/".to_string(), "formSubmissionPost".to_string()));
        // Paused documents are handled even before initialization.
        let paused = json!({ "requestId": "r1", "request": { "url": "https://a.test/", "method": "GET" } });
        watch_navigation_message(&mut contents, &uninitialized, "Fetch.requestPaused", &paused, None, &onRequested);
        assert_eq!(contents.sent.last().unwrap().0, "Fetch.continueRequest");
    }

    #[core::prelude::v1::test]
    fn watches_navigation_setup() {
        let mut contents = FakeContents::new();
        let mut watch = NavigationWatch::default();
        watch_navigation(&mut contents, &mut watch, false);
        assert!(watch.initialized);
        assert_eq!(watch.mainFrameId, Some("root".to_string()));
        assert_eq!(contents.sent[0].0, "Page.enable");
        assert_eq!(contents.sent[1].0, "Network.enable");
        assert!(!contents.sent.iter().any(|(method, _)| method == "Fetch.enable"));

        let mut contents = FakeContents::new();
        let mut watch = NavigationWatch::default();
        watch_navigation(&mut contents, &mut watch, true);
        assert!(contents.sent.iter().any(|(method, _)| method == "Fetch.enable"));

        // `initialized` requires a main frame id.
        let mut contents = FakeContents::new();
        contents.frameTree = json!({});
        let mut watch = NavigationWatch::default();
        watch_navigation(&mut contents, &mut watch, false);
        assert!(!watch.initialized);
        assert_eq!(watch.mainFrameId, None);
    }

    #[core::prelude::v1::test]
    fn classifies_file_dialog_answers() {
        let answer = FileDialogAnswer { present: true, accept: true, files: Some(vec!["a".into(), "b".into()]), by: "agent".into(), text: None };
        assert_eq!(file_answer_action(None, false, false), FileAnswerAction::Cancel);
        assert_eq!(file_answer_action(Some(&answer), true, false), FileAnswerAction::Stale);
        let rejected = FileDialogAnswer { accept: false, ..answer.clone() };
        assert_eq!(file_answer_action(Some(&rejected), false, false), FileAnswerAction::Cancel);
        let user = FileDialogAnswer { files: None, by: "user".into(), ..answer.clone() };
        assert_eq!(file_answer_action(Some(&user), false, false), FileAnswerAction::AskUser);
        assert_eq!(file_answer_action(Some(&answer), false, false), FileAnswerAction::Attach { files: vec!["a".into()], answer: FileDialogAnswer { files: Some(vec!["a".into()]), ..answer.clone() } });
        assert_eq!(file_answer_action(Some(&answer), false, true), FileAnswerAction::Attach { files: vec!["a".into(), "b".into()], answer: answer.clone() });
        let empty = FileDialogAnswer { files: Some(vec![]), ..answer.clone() };
        assert_eq!(file_answer_action(Some(&empty), false, true), FileAnswerAction::Empty { answer: empty_files_answer(&empty) });
        assert_eq!(file_answer_with_files(&answer, vec!["c".into(), "d".into()], false, false), FileAnswerAction::Attach { files: vec!["c".into()], answer: FileDialogAnswer { files: Some(vec!["c".into()]), ..answer.clone() } });
        assert_eq!(empty_files_answer(&answer).files, Some(vec![]));
        assert!(!empty_files_answer(&answer).accept);
        assert_eq!(file_answer_with_files(&answer, vec![], true, true), FileAnswerAction::Stale);
    }

    #[core::prelude::v1::test]
    fn aggregates_control_ready_over_installed_tabs() {
        fn installed(contents: FakeContents, hooks: PageHooks) -> InstalledPageDialog {
            InstalledPageDialog { browserId: "b1".into(), state: Rc::new(RefCell::new(hooks)), contents: Rc::new(RefCell::new(contents)) }
        }

        let entry = installed(FakeContents::new(), hooks(true, false, false, 0, 0.0));
        assert_eq!(browser_page_dialog_control_ready("b1", &[entry.clone()], 0.0), Ok(()));
        assert!(entry.state.borrow().applied);

        // Another browser id is not touched.
        let entry = installed(FakeContents::new(), hooks(true, false, false, 0, 0.0));
        assert_eq!(browser_page_dialog_control_ready("other", &[entry.clone()], 0.0), Ok(()));
        assert!(!entry.state.borrow().initialized);

        // A destroyed tab is skipped.
        let mut contents = FakeContents::new();
        contents.destroyed = true;
        let entry = installed(contents, hooks(true, false, false, 0, 0.0));
        assert_eq!(browser_page_dialog_control_ready("b1", &[entry.clone()], 0.0), Ok(()));
        assert!(!entry.state.borrow().initialized);

        // Sending Page.enable fails: guards never install.
        let mut contents = FakeContents::new();
        contents.fail_on = Some("Page.enable".into());
        let entry = installed(contents, hooks(true, false, false, 0, 0.0));
        assert_eq!(browser_page_dialog_control_ready("b1", &[entry.clone()], 0.0), Err("Page dialog guards could not be installed in this tab.".into()));
        assert!(!entry.state.borrow().initialized);

        // Guards install but interception cannot be enabled.
        let mut contents = FakeContents::new();
        contents.fail_on = Some("Page.setInterceptFileChooserDialog".into());
        let entry = installed(contents, hooks(true, false, false, 0, 0.0));
        assert_eq!(browser_page_dialog_control_ready("b1", &[entry.clone()], 0.0), Err("File chooser interception is not active for this tab.".into()));
        assert!(entry.state.borrow().initialized);
        assert!(!entry.state.borrow().applied);

        // Refresh syncs every live tab.
        let entry = installed(FakeContents::new(), hooks(false, true, false, 0, 0.0));
        refresh_browser_page_dialog_control(&[entry.clone()], 10.0);
        assert!(!entry.state.borrow().applied);
    }

    #[core::prelude::v1::test]
    fn builds_page_guards_with_the_marker() {
        let markers = browser_page_dialog_markers_for_test();
        assert!(markers.printMarker.starts_with(PRINT_MARKER_PREFIX));
        assert_eq!(markers.printMarker.len(), PRINT_MARKER_PREFIX.len() + 36);
        assert_eq!(markers.printMarker, print_marker());
        assert!(markers.printGuard.contains(&format!("\"{}\"", markers.printMarker)));
        assert!(!markers.printGuard.contains("__MARKER__"));
        assert_eq!(markers.promptRestore, PROMPT_RESTORE);
        assert_eq!(markers.pageGuards, format!("{};{}", markers.printGuard, PROMPT_RESTORE));
    }

    #[core::prelude::v1::test]
    fn decides_print_bluetooth_and_login_notices() {
        assert_eq!(print_marker_action("other", true), PrintMarkerAction::Ignore);
        assert_eq!(print_marker_action(print_marker(), false), PrintMarkerAction::ReplayPrint);
        assert_eq!(print_marker_action(print_marker(), true), PrintMarkerAction::BlockPrint);
        assert_eq!(login_site("https://site.test/x", "site.test", false), "https://site.test");
        assert_eq!(login_site("not a url", "host.test", false), "host.test");
        assert_eq!(login_site("https://site.test/x", "proxy.test", true), "the proxy proxy.test");
        assert!(http_auth_notice("https://site.test").starts_with("https://site.test asked for a username and password"));
        assert!(client_certificate_notice("").starts_with("The site asked for a client certificate."));
        assert!(client_certificate_notice("https://site.test").starts_with("https://site.test asked for a client certificate."));
        assert!(!client_certificate_handled(false));
        assert!(client_certificate_handled(true));
    }

    #[core::prelude::v1::test]
    fn maps_page_lifecycle_to_dialog_cleanup() {
        let navigate = did_navigate_effects(7);
        assert!(navigate.generation_bump);
        assert!(navigate.discard[0].matches(7, "file"));
        assert!(navigate.discard[0].matches(7, "beforeunload"));
        assert!(!navigate.discard[0].matches(7, "alert"));
        assert!(!navigate.discard[0].matches(8, "file"));

        let gone = render_process_gone_effects(7);
        assert!(gone.generation_bump);
        assert!(gone.discard[0].matches(7, "alert"));

        let destroyed = destroyed_effects(7);
        assert!(!destroyed.generation_bump);
        assert!(destroyed.discard[0].matches(7, "download"));

        let cancel = cancel_dialogs_filter(7);
        assert!(cancel.matches(7, "prompt"));
        assert!(!cancel.matches(7, "file"));
        assert!(!cancel.matches(7, "beforeunload"));

        struct Owner;
        impl PageDialogOwner for Owner {
            fn dialog_owner_id(&self) -> u64 {
                7
            }
        }
        #[derive(Default)]
        struct Cleaner {
            discarded: Vec<DiscardFilter>,
        }
        impl PageDialogCleaner for Cleaner {
            fn discard_browser_dialogs(&mut self, filter: &DiscardFilter) {
                self.discarded.push(filter.clone());
            }
        }
        let mut cleaner = Cleaner::default();
        cancel_page_dialogs(&mut Owner, &mut cleaner);
        assert_eq!(cleaner.discarded, vec![cancel]);
    }

    #[core::prelude::v1::test]
    fn pushes_agent_notices_through_the_sites_host() {
        struct Notices {
            controlled: bool,
            pushed: Vec<String>,
            recorded: Vec<BrowserDialogEvent>,
        }
        impl AgentBrowserNotices for Notices {
            fn agent_controls(&mut self, _browserId: &str) -> bool {
                self.controlled
            }
            fn push_browser_notice(&mut self, _browserId: &str, message: &str) {
                self.pushed.push(message.to_string());
            }
            fn record_browser_dialog_event(&mut self, _browserId: &str, event: &BrowserDialogEvent) {
                self.recorded.push(event.clone());
            }
        }
        let event = BrowserDialogEvent { kind: "print".into(), origin: "https://a.test".into(), ..Default::default() };
        let mut notices = Notices { controlled: true, pushed: Vec::new(), recorded: Vec::new() };
        push_agent_browser_notice(&mut notices, Some("b1"), PRINT_BLOCKED_NOTICE, Some(&event));
        assert_eq!(notices.pushed, vec![PRINT_BLOCKED_NOTICE.to_string()]);
        assert_eq!(notices.recorded, vec![event.clone()]);
        let mut notices = Notices { controlled: false, pushed: Vec::new(), recorded: Vec::new() };
        push_agent_browser_notice(&mut notices, Some("b1"), BLUETOOTH_NOTICE, Some(&event));
        assert!(notices.pushed.is_empty());
        assert!(notices.recorded.is_empty());
        push_agent_browser_notice(&mut notices, None, BLUETOOTH_NOTICE, None);
        assert!(notices.pushed.is_empty());
    }

    #[core::prelude::v1::test]
    fn answers_alert_with_acceptance_even_when_answer_rejects() {
        let mut contents = FakeContents::new();
        let mut state = hooks(true, true, false, 0, 0.0);
        // TS: `callback(kind === 'confirm' ? answer.accept : true, '')`.
        let cases = [
            ("alert", false, true),
            ("alert", true, true),
            ("confirm", false, false),
            ("confirm", true, true),
        ];
        for (kind, accept, expected) in cases {
            let mut opener = Opener { answer: RunDialogAnswer { present: true, accept, text: None, by: "agent".into(), files: None }, inputs: Vec::new() };
            let mut calls = Vec::new();
            {
                let mut callback: RunDialogCallback<'_> = Box::new(|accept, text| calls.push((accept, text.to_string())));
                handle_run_dialog(&mut contents, &mut state, &RunDialogInfo { dialogType: Some(kind.into()), ..Default::default() }, &mut callback, &mut opener);
            }
            assert_eq!(calls, vec![(expected, String::new())], "{kind} accept={accept}");
        }
    }

    #[core::prelude::v1::test]
    fn subscriptions_follow_the_ts_registration_order() {
        let subscriptions = page_dialog_subscriptions();
        let channels: Vec<&str> = subscriptions.iter().map(|subscription| subscription.channel).collect();
        assert_eq!(
            channels,
            vec![
                "-run-dialog",
                "-cancel-dialogs",
                "before-input-event",
                "before-mouse-event",
                "did-navigate",
                "render-process-gone",
                "destroyed",
                "did-start-navigation",
                "console-message",
                "select-bluetooth-device",
                "login",
                "select-client-certificate",
                "detach",
                "message",
            ]
        );
        // Only `destroyed` is registered with `once`.
        let once: Vec<&str> = subscriptions
            .iter()
            .filter(|subscription| subscription.kind == PageDialogSubscriptionKind::Once)
            .map(|subscription| subscription.channel)
            .collect();
        assert_eq!(once, vec!["destroyed"]);
        let debugger: Vec<&str> = subscriptions
            .iter()
            .filter(|subscription| subscription.kind == PageDialogSubscriptionKind::Debugger)
            .map(|subscription| subscription.channel)
            .collect();
        assert_eq!(debugger, vec!["detach", "message"]);
    }

    #[derive(Default)]
    struct HostLog {
        removed: Vec<String>,
        registered: Vec<(String, PageDialogListener, PageDialogSubscriptionKind)>,
    }

    struct InstallHost {
        contents: FakeContents,
        log: Rc<RefCell<HostLog>>,
    }

    impl BrowserDebuggerHost for InstallHost {
        fn debugger_state(&mut self) -> &mut BrowserDebuggerState {
            &mut self.contents.state
        }
        fn debugger_is_attached(&self) -> bool {
            self.contents.attached
        }
        fn debugger_attach(&mut self, protocolVersion: &str) {
            self.contents.debugger_attach(protocolVersion);
        }
        fn debugger_detach(&mut self) {
            self.contents.debugger_detach();
        }
        fn debugger_send_command(&mut self, method: &str, params: Value) -> Result<Value, String> {
            self.contents.debugger_send_command(method, params)
        }
        fn is_destroyed(&self) -> bool {
            self.contents.destroyed
        }
    }

    impl PageDebuggerContents for InstallHost {
        fn get_url(&self) -> String {
            self.contents.get_url()
        }
        fn dialog_owner_id(&self) -> u64 {
            self.contents.dialog_owner_id()
        }
    }

    impl PageDialogsHost for InstallHost {
        fn remove_all_listeners(&mut self, channel: &str) {
            self.log.borrow_mut().removed.push(channel.to_string());
        }
        fn on(&mut self, channel: &str, listener: PageDialogListener) {
            self.log.borrow_mut().registered.push((channel.to_string(), listener, PageDialogSubscriptionKind::On));
        }
        fn once(&mut self, channel: &str, listener: PageDialogListener) {
            self.log.borrow_mut().registered.push((channel.to_string(), listener, PageDialogSubscriptionKind::Once));
        }
        fn on_debugger(&mut self, channel: &str, listener: PageDialogListener) {
            self.log.borrow_mut().registered.push((channel.to_string(), listener, PageDialogSubscriptionKind::Debugger));
        }
        fn execute_print_in_isolated_world(&mut self) -> Result<Value, String> {
            Ok(Value::Null)
        }
    }

    #[core::prelude::v1::test]
    fn installs_the_hooks_attaches_and_registers_the_page() {
        reset_installed_pages();
        let log = Rc::new(RefCell::new(HostLog::default()));
        let mut host = InstallHost { contents: FakeContents::new(), log: log.clone() };
        let state = install_browser_page_dialogs(&mut host, BrowserPageDialogOptions { browserId: "b1".into(), ..Default::default() }, 0.0);
        // The debugger was attached and the guards installed.
        assert!(host.contents.attached);
        assert!(state.borrow().initialized);
        assert_eq!(state.borrow().mainFrameId, Some("root".to_string()));
        // Run-dialog listeners are replaced first, then everything is registered.
        assert_eq!(log.borrow().removed, vec!["-run-dialog".to_string()]);
        assert_eq!(log.borrow().registered.len(), page_dialog_subscriptions().len());
        assert_eq!(log.borrow().registered[0], ("-run-dialog".to_string(), PageDialogListener::RunDialog, PageDialogSubscriptionKind::On));
        // The page is in the installed map.
        assert!(installed_is(7, &state));
        assert_eq!(installed_pages().len(), 1);

        // A second install for the same page replaces the entry.
        let log = Rc::new(RefCell::new(HostLog::default()));
        let mut host = InstallHost { contents: FakeContents::new(), log };
        let second = install_browser_page_dialogs(&mut host, BrowserPageDialogOptions { browserId: "b1".into(), ..Default::default() }, 0.0);
        assert_eq!(installed_pages().len(), 1);
        assert!(installed_is(7, &second));
        assert!(!installed_is(7, &state));
        reset_installed_pages();
    }

    struct Services {
        opened: Vec<(String, String)>,
        discarded: Vec<DiscardFilter>,
        notices: Vec<String>,
    }

    impl Services {
        fn new() -> Self {
            Self { opened: Vec::new(), discarded: Vec::new(), notices: Vec::new() }
        }
    }

    impl PageDialogServices for Services {
        fn open_browser_dialog(&mut self, input: BrowserDialogInput<'_>) -> Option<String> {
            self.opened.push((input.kind.clone(), input.origin.clone()));
            Some("dialog".to_string())
        }
        fn discard_browser_dialogs(&mut self, filter: &DiscardFilter) {
            self.discarded.push(filter.clone());
        }
        fn push_agent_browser_notice(&mut self, _browserId: &str, message: &str, _event: Option<&BrowserDialogEvent>) {
            self.notices.push(message.to_string());
        }
    }

    fn no_prevent() -> impl FnMut() {
        || {}
    }

    #[core::prelude::v1::test]
    fn dispatches_installed_listeners_by_kind() {
        fn with_handlers<R>(
            host: &mut InstallHost,
            services: &mut Services,
            state: &Rc<RefCell<PageHooks>>,
            run: impl FnOnce(&mut PageDialogHandlers<'_>) -> R,
        ) -> R {
            let host: &mut dyn PageDialogsHost = host;
            let services: &mut dyn PageDialogServices = services;
            let mut handlers = PageDialogHandlers { host, services, state: state.clone() };
            run(&mut handlers)
        }

        reset_installed_pages();
        let log = Rc::new(RefCell::new(HostLog::default()));
        let mut host = InstallHost { contents: FakeContents::new(), log };
        let agent = Rc::new(std::cell::Cell::new(false));
        let agent_state = agent.clone();
        let state = install_browser_page_dialogs(&mut host, BrowserPageDialogOptions { browserId: "b1".into(), isAgentControlled: Rc::new(move || agent_state.get()), ..Default::default() }, 0.0);
        let mut services = Services::new();

        // did-navigate bumps the generation and drops file/beforeunload dialogs.
        with_handlers(&mut host, &mut services, &state, |handlers| {
            handlers.dispatch(PageDialogListener::DidNavigate, PageEvent::Input { preventDefault: &mut no_prevent() }, 0.0)
        });
        assert_eq!(state.borrow().generation, 1);
        assert_eq!(services.discarded.last().unwrap(), &did_navigate_effects(7).discard[0]);

        // -cancel-dialogs drops alert/confirm/prompt.
        with_handlers(&mut host, &mut services, &state, |handlers| {
            handlers.dispatch(PageDialogListener::CancelDialogs, PageEvent::Input { preventDefault: &mut no_prevent() }, 0.0)
        });
        assert_eq!(services.discarded.last().unwrap(), &cancel_dialogs_filter(7));

        // Bluetooth is always prevented and answered with an empty string.
        let mut prevented = 0;
        let mut chose = Vec::new();
        with_handlers(&mut host, &mut services, &state, |handlers| {
            let mut prevent = || prevented += 1;
            let mut choose = |value: &str| chose.push(value.to_string());
            handlers.dispatch(PageDialogListener::SelectBluetoothDevice, PageEvent::Bluetooth { preventDefault: &mut prevent, choose: &mut choose }, 0.0);
        });
        assert_eq!((prevented, chose), (1, vec![String::new()]));
        assert!(services.notices.last().unwrap().contains("Bluetooth"));

        // Login reports the site.
        with_handlers(&mut host, &mut services, &state, |handlers| {
            handlers.dispatch(
                PageDialogListener::Login,
                PageEvent::Login { details: &LoginDetails { url: "https://site.test/x".into() }, auth_info: &AuthInfo { isProxy: false, host: "site.test".into() } },
                0.0,
            )
        });
        assert!(services.notices.last().unwrap().starts_with("https://site.test asked for a username and password"));

        // Client certificates are left alone for the user.
        struct Certificate {
            chosen: bool,
        }
        impl ClientCertificateCallback for Certificate {
            fn choose(&mut self) {
                self.chosen = true;
            }
        }
        let mut certificate = Certificate { chosen: false };
        with_handlers(&mut host, &mut services, &state, |handlers| {
            handlers.dispatch(
                PageDialogListener::SelectClientCertificate,
                PageEvent::ClientCertificate { url: "https://site.test/", preventDefault: &mut no_prevent(), certificates: &mut certificate },
                0.0,
            )
        });
        assert!(!certificate.chosen);
        assert!(!services.notices.last().unwrap().contains("client certificate"));

        // The same request is cancelled while the agent controls the tab.
        agent.set(true);
        let mut prevented = 0;
        with_handlers(&mut host, &mut services, &state, |handlers| {
            let mut prevent = || prevented += 1;
            handlers.dispatch(
                PageDialogListener::SelectClientCertificate,
                PageEvent::ClientCertificate { url: "https://site.test/", preventDefault: &mut prevent, certificates: &mut certificate },
                0.0,
            );
        });
        assert!(certificate.chosen);
        assert_eq!(prevented, 1);
        assert!(services.notices.last().unwrap().contains("client certificate"));

        // An alert run dialog goes to the opener.
        let mut calls = Vec::new();
        with_handlers(&mut host, &mut services, &state, |handlers| {
            let mut callback: RunDialogCallback<'_> = Box::new(|accept, text| calls.push((accept, text.to_string())));
            let info = RunDialogInfo { dialogType: Some("alert".into()), ..Default::default() };
            handlers.dispatch(PageDialogListener::RunDialog, PageEvent::RunDialog { info: &info, callback: &mut callback }, 0.0);
        });
        // The origin falls back to the page URL when the run-dialog frame has none.
        assert_eq!(services.opened, vec![("alert".to_string(), "https://page.test".to_string())]);
        assert!(calls.is_empty());

        // The destroyed listener removes the page from the installed map.
        with_handlers(&mut host, &mut services, &state, |handlers| {
            handlers.dispatch(PageDialogListener::Destroyed, PageEvent::Input { preventDefault: &mut no_prevent() }, 0.0)
        });
        assert!(installed_pages().is_empty());
        reset_installed_pages();
    }

    #[core::prelude::v1::test]
    fn holds_input_only_while_handing_back_through_dispatch() {
        reset_installed_pages();
        let log = Rc::new(RefCell::new(HostLog::default()));
        let mut host = InstallHost { contents: FakeContents::new(), log };
        let agent = Rc::new(std::cell::Cell::new(false));
        let agent_state = agent.clone();
        let state = install_browser_page_dialogs(&mut host, BrowserPageDialogOptions { browserId: "b1".into(), isAgentControlled: Rc::new(move || agent_state.get()), ..Default::default() }, 0.0);
        {
            let mut hooks = state.borrow_mut();
            hooks.applied = true;
            hooks.pending = 1;
            hooks.holdUntil = 100.0;
        }
        let mut services = Services::new();
        let mut handlers = PageDialogHandlers { host: &mut host, services: &mut services, state: state.clone() };
        let mut prevented = 0;
        {
            let mut prevent = || prevented += 1;
            handlers.dispatch(PageDialogListener::BeforeInput, PageEvent::Input { preventDefault: &mut prevent }, 50.0);
            handlers.dispatch(PageDialogListener::BeforeMouse, PageEvent::Input { preventDefault: &mut prevent }, 100.0);
        }
        // Held at 50ms, released at the 100ms boundary.
        assert_eq!(prevented, 1);
        agent.set(true);
        let mut prevent = || prevented += 1;
        handlers.dispatch(PageDialogListener::BeforeInput, PageEvent::Input { preventDefault: &mut prevent }, 50.0);
        assert_eq!(prevented, 1);
        reset_installed_pages();
    }

    struct Chooser {
        files: Vec<String>,
        sets: Vec<Vec<String>>,
        notices: Vec<String>,
        opened: Vec<(String, Vec<String>, bool, u64)>,
    }

    impl FileChooserHandler for Chooser {
        fn is_installed(&self) -> bool {
            true
        }
        fn sleep_ms(&mut self, _delay: f64) {}
        fn show_open_dialog(&mut self, _use_host: bool, _options: &OpenDialogOptions) -> Result<OpenDialogResult, String> {
            Ok(OpenDialogResult { canceled: false, filePaths: self.files.clone() })
        }
        fn open_notice(&mut self, _state: &PageHooks, _origin: &str, message: &str, _userOnly: bool) -> Option<String> {
            self.notices.push(message.to_string());
            Some("dialog".to_string())
        }
        fn push_agent_notice(&mut self, _browserId: &str, message: &str, _event: Option<BrowserDialogEvent>) {
            self.notices.push(message.to_string());
        }
        fn open_file_dialog(
            &mut self,
            contents: &mut dyn PageDebuggerContents,
            state: &PageHooks,
            origin: &str,
            input: &FileInputDescription,
            multiple: bool,
            backendNodeId: u64,
            guard: &StaleGuard,
        ) {
            self.opened.push((origin.to_string(), input.accept.clone(), multiple, backendNodeId));
            let files = choose_files_for_user(state, &input.accept, multiple, self).unwrap_or_default();
            let answer = FileDialogAnswer { present: true, accept: true, files: Some(files), by: "user".into(), text: None };
            let stale = guard.is_stale(contents, state);
            if let FileAnswerAction::Attach { files, .. } = file_answer_action(Some(&answer), stale, multiple) {
                self.sets.push(files.clone());
                let _ = set_file_input_files(contents, &files, backendNodeId);
            }
        }
    }

    #[core::prelude::v1::test]
    fn opens_a_file_dialog_for_an_agent_controlled_chooser() {
        reset_installed_pages();
        let log = Rc::new(RefCell::new(HostLog::default()));
        let mut host = InstallHost { contents: FakeContents::new(), log };
        let state = install_browser_page_dialogs(&mut host, BrowserPageDialogOptions { browserId: "b1".into(), isAgentControlled: Rc::new(|| true), ..Default::default() }, 0.0);
        let mut services = Services::new();
        let mut chooser = Chooser { files: vec!["/work/a.txt".into(), "/work/b.txt".into()], sets: Vec::new(), notices: Vec::new(), opened: Vec::new() };
        {
            let mut handlers = PageDialogHandlers { host: &mut host, services: &mut services, state: state.clone() };
            handlers.dispatch(
                PageDialogListener::DebuggerMessage,
                PageEvent::DebuggerMessage { method: "Page.fileChooserOpened", params: &json!({ "frameId": "root", "mode": "selectMultiple", "backendNodeId": 5 }), chooser: &mut chooser },
                0.0,
            );
        }
        // The agent saw a file dialog for the frame that opened it; the host
        // answered it and the multiple selection kept every file.
        assert!(services.opened.is_empty());
        assert_eq!(chooser.opened, vec![("https://root.test".to_string(), Vec::new(), true, 5)]);
        assert_eq!(chooser.sets, vec![vec!["/work/a.txt".to_string(), "/work/b.txt".to_string()]]);
        assert_eq!(host.contents.sent.iter().filter(|(method, _)| method == "DOM.setFileInputFiles").count(), 1);
        reset_installed_pages();
    }
}
