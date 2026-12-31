//! Port of `apps/desktop/src/backend/browser/browser-tool.ts` (200 lines).
//!
//! `runDesktopBrowserTool` is the backend half of the `mcp__desktop_browser__run`
//! tool: it gates the call (agent control / subagent run), validates the raw
//! arguments through `asBrowserRunRequest`, dispatches to the browser host,
//! formats the result for the model, and records one `browser_operation_result`
//! telemetry event on every path. The Electron bridge is represented by the
//! [`DesktopBrowserBridge`] host trait, and a rejected `bridge.run` promise is
//! mapped to `Err`, matching the rest of this crate's synchronous host layer.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::prelude::*;

use crate::apps::desktop::src::backend::browser::browser_subagent_control::{
    DesktopBrowserSubagentRun, DESKTOP_BROWSER_SUBAGENT_RUN_REASON,
};
use crate::apps::desktop::src::backend::browser::browser_tool_output::format_browser_tool_result;
use crate::apps::desktop::src::backend::browser::host_client::BrowserAbortSignal;
use crate::apps::desktop::src::main::browser::browser_tool_schema::browser_run_tool_schema;
use crate::apps::desktop::src::main::diagnostics::log;
use crate::apps::desktop::src::shared::browser_automation::{
    as_browser_run_request_with, browser_operations, describe_invalid_browser_run_request_with,
    BrowserRunRequestOptions, BROWSER_AUTOMATION_PROTOCOL,
};
use crate::apps::desktop::src::shared::browser_local_file::local_file_address_url;
use crate::apps::desktop::src::shared::browser_run::BrowserSubagentRun;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-tool.ts";
pub const TS_LINES: usize = 200;

pub const TS_FUNCTIONS: &[&str] = &[
    "describeBlockedDesktopBrowser",
    "describeRestrictedDesktopBrowser",
    "describeToolPolicyDesktopBrowser",
    "describeRejectedDesktopBrowserApproval",
    "runDesktopBrowserTool",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DESKTOP_BROWSER_TOOL_NAME", "const"),
    ("DESKTOP_BROWSER_TOOL", "const"),
    ("DesktopBrowserAgentControl", "interface"),
    ("DesktopBrowserAccess", "interface"),
    ("DESKTOP_BROWSER_UNAVAILABLE_NOTICE", "const"),
    ("DESKTOP_BROWSER_BLOCKED_GUIDANCE", "const"),
    ("DESKTOP_BROWSER_TOOL_POLICY_GUIDANCE", "const"),
    ("DESKTOP_BROWSER_RESTRICTED_GUIDANCE", "const"),
    ("DESKTOP_BROWSER_APPROVAL_REJECTED_GUIDANCE", "const"),
    ("DESKTOP_BROWSER_APPROVAL_FEEDBACK_GUIDANCE", "const"),
    ("describeBlockedDesktopBrowser", "function"),
    ("describeRestrictedDesktopBrowser", "function"),
    ("describeToolPolicyDesktopBrowser", "function"),
    ("describeRejectedDesktopBrowserApproval", "function"),
    ("DESKTOP_BROWSER_CONTROL_OFF_REASON", "const"),
    ("DESKTOP_BROWSER_DISABLED_ERROR", "const"),
    ("DESKTOP_BROWSER_SUBAGENT_RUN_ERROR", "const"),
    ("DesktopBrowserToolContent", "type"),
    ("DesktopBrowserToolResult", "interface"),
    ("DesktopBrowserToolRequest", "interface"),
    ("DesktopBrowserBridge", "type"),
    ("runDesktopBrowserTool", "function"),
];

pub const DESKTOP_BROWSER_TOOL_NAME: &str = "mcp__desktop_browser__run";

pub const BROWSER_OPERATION_RESULT_EVENT: &str = "browser_operation_result";

const TOOL_DESCRIPTION_TEMPLATE: &str = r#"Browse and interact with web pages in Kimi Code Desktop, using screenshots or element references.

Getting started:
- Send protocol="__PROTOCOL__" and an operation. The schema lists every parameter as optional; each parameter description names the operations that require it, and calls with missing or conflicting parameters are rejected with the exact requirements.
- Use browser.get_state to discover existing tabs or browser.create_tab to open one. Use returned tab IDs for subsequent calls.
- url must be a full URL. To search the web, use tab.search or browser.create_tab with query; both use the user's configured search engine.

Tabs and control:
- browser.get_state returns activeTabId (control target) and visibleTabId (the page the user is viewing).
- browser.create_tab creates a background tab and selects it for control. browser.activate_tab selects an existing tab for control. Navigation, input, and device changes require control; reading a loaded page does not.
- browser.switch_tab shows a tab in the currently viewed conversation. browser.activate_panel reveals the existing panel. Background operations can continue while the user views another tab or hides the panel.
- When the user asks to open, visit, or see a page or search results, show it: if browser.create_tab, tab.navigate, or tab.search returns the tab with visible=false, call browser.switch_tab with its tabId, which also reveals the panel. Do not show tabs for background work the user did not ask to watch, such as research, scraping, or checks.
- browser.release_tab releases control; browser.close_tab closes the tab. Control expires at the end of the turn. On BROWSER_USER_TAKEOVER, stop browser calls for this turn; control becomes available in a new user turn.

Page interaction:
- page.wait_for waits for a condition: element {kind:"element",locator:{role,name?,exact?},state:"visible"|"hidden"|"enabled"}; text {kind:"text",text,match?:"exact"|"contains",state:"present"|"absent"}; URL {kind:"url",value,match:"exact"|"prefix"}. timeoutMs defaults to 10000 (max 30000). stableForMs means the condition remains true (0–5000), not layout stability. Positive element waits match any rendered target; hidden requires no rendered matches. Re-snapshot before input. WAIT_TIMEOUT includes lastObserved evidence.
- page.text.snapshot reads rendered DOM text as bounded TOON blocks, including noninteractive text. scope={kind:"viewport"} is the default; use {kind:"document"} for loaded content or {kind:"element",snapshotId,ref} to read a subtree. maxChars defaults to 12000 (2048–24000). Continue with cursor=nextCursor only. Text block IDs cannot be used as element refs; part/continued split long blocks. Reading never scrolls or loads more content.
- page.elements.snapshot returns bounded TOON rows (column names appear once in the header). Defaults: viewport, limit=100, maxChars=8000. Use scope={kind:"document"} for loaded offscreen elements, filter={role,text} to narrow results, and cursor=nextCursor to continue the same snapshot. scanTruncated means narrow the scope or filter; another page cannot recover unscanned content.
- Use page.elements.snapshot for element refs, then page.element operations for clicks, text entry, selections, and other control interactions.
- page.visual.crop reads a region from the original image behind a visual snapshot. Supply snapshotId and region={x,y,width,height} in returned screenshot pixels. The response has sourceSnapshotId, region and image dimensions, but no new clickable snapshotId. For local crop coordinates, sourceX=region.x+localX*region.width/width (same for Y). Cache expires after 60 seconds; SNAPSHOT_EXPIRED requires a fresh snapshot. A crop shows the original capture time, not the current page.
- Use page.visual.snapshot for an image and snapshotId, then page.visual operations for coordinate-based interaction. Coordinates refer to pixels in the returned image. Scroll x/y specifies the origin; deltaX/deltaY specifies the total scroll displacement.
- Use each snapshotId with its matching visual or element operations on the same tab. Visual snapshot coordinates remain reusable in the same document after scrolling, resizing, input, or another screenshot. They map to the original CSS viewport coordinates with the current display scale, not proportional positions in the resized window. Capture again when you need to inspect changed content. Element refs still require connected targets.
- page.visual.drag drags in a straight line from one point to another. page.visual.drag_path presses at points[0], moves through every point in order as one continuous stroke, and releases at the last point; use it to draw on canvases, sign, or follow curved sliders. Send 2–500 points in returned screenshot pixels; points are interpolated so the stroke has no gaps. Close a shape by repeating the first point, for example a circle of radius 50 around (200,150): points=[{x:250,y:150},{x:235,y:185},{x:200,y:200},{x:165,y:185},{x:150,y:150},{x:165,y:115},{x:200,y:100},{x:235,y:115},{x:250,y:150}] (use more points for a smoother curve). Optional button (default left), durationMs (total movement time), and modifiers such as ["Shift"].
- page.visual.type_text and press_key target the focused page element.
- page.visual.click_if_interactive clicks only when the exact point hits a recognized interactive element. outcome="no_target" means no click was sent; inspect the returned candidates or screenshot, and refs from an earlier page.elements.snapshot stay usable. outcome="clicked" invalidates those earlier refs, so take a new page.elements.snapshot before using them again. Candidate bounds use image pixels, and candidate refs pair with elementsSnapshotId. truncated=true indicates incomplete candidates.
- tab.wait_for_load waits for committed, dom_ready, or complete.
- Results of input operations may include receipt, the ID of a small before-action screenshot kept for the user. You cannot read it, and no operation accepts it.

Device emulation:
- Discover presets with browser.get_device_profiles; apply one or set responsive dimensions with tab.set_device_mode. Disable with device={"enabled":false}.
- The responsive preset uses mobile identity and touch input; choose a desktop preset for desktop behavior. Display scale controls the preview size, separately from page zoom. Device changes may reload the page; observe again afterward.

Dialogs:
- Pages can open dialogs: alert, confirm, prompt (window.prompt() asks for text), beforeunload (the page asks to confirm leaving), file (a file input wants files) and upload (the user's approval for an upload). The browser never blocks on them; the user sees each pending dialog, can watch you answer it, and can answer or cancel it too.
- Every result, including browser.get_state and tab operations, carries pendingDialogs while any dialog in this conversation's tabs waits for an answer: dialogId, tabId, kind, origin, message (truncated), defaultValue for prompts, answerer (agent or user), accept and multiple for file dialogs, files for upload approvals, target and retryAfterAccept for beforeunload, and ageMs. A dialog is repeated on every call until it is answered.
- Dialogs can open asynchronously, for example an alert from a timer seconds after a click returned. Check pendingDialogs on each result and answer them before continuing.
- page.dialog.get lists the pending dialogs as pendingDialogs (always present, possibly empty).
- page.dialog.respond answers one with accept=true (OK, Leave) or accept=false (Cancel, Stay); an alert only has OK, so it is always accepted. For a prompt, accept=true with text sends that text to the page (without text the page gets defaultValue) and accept=false makes prompt() return null; treat the text like typing into the page. For a file dialog send accept=true and files as absolute local paths. Files inside the workspace or Downloads are attached directly; others follow the user's approval mode and may return WAITING_FOR_USER while the user decides, and are attached automatically if allowed. Only the user answers upload approvals, and dialogs with answerer=user.
- While an alert, confirm or prompt is open, other page operations fail with DIALOG_OPEN; answer the dialog first. An operation that opens one returns early with it in pendingDialogs; it may still be applied, fully or partly, once the dialog is answered, so read the page state again before retrying it. A navigation the page refuses to leave creates a beforeunload dialog; accepting it repeats the navigation, except with retryAfterAccept (form posts, unknown targets): then repeat the action yourself.
- handledDialogs lists dialogs and blocked actions settled since your previous call, with kind, origin, outcome (accepted, dismissed, left, stayed, uploaded, saved, denied, timed-out, cancelled or blocked), answerer (agent, user or auto), files, and text for an accepted prompt.
- Blocked actions: external app links such as mailto:, screen sharing, file system pickers, folder uploads, printing and Bluetooth are refused in the built-in browser and reported in notices and handledDialogs. Downloads save automatically without a dialog and are reported the same way. Sign-in and certificate prompts are not supported; they are cancelled and reported in notices. WAITING_FOR_USER means only the user can continue; ask them instead of retrying.

History and downloads:
- browser.get_history and browser.get_downloads read retained records across conversations in the current application profile, newest first (up to 200 history entries or 100 downloads).
- Download records include status and an optional savePath; query again for progress. A recorded path does not guarantee the file still exists. Times are Unix milliseconds and sizes are bytes; totalBytes=0 may mean unknown."#;

/// `TOOL_DESCRIPTION`.
pub fn tool_description() -> &'static str {
    static DESCRIPTION: OnceLock<String> = OnceLock::new();
    DESCRIPTION
        .get_or_init(|| TOOL_DESCRIPTION_TEMPLATE.replace("__PROTOCOL__", BROWSER_AUTOMATION_PROTOCOL))
        .as_str()
}

/// `DESKTOP_BROWSER_TOOL`: name, description and parameters of the run tool.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopBrowserToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

impl DesktopBrowserToolDefinition {
    pub fn new() -> Self {
        let schema = browser_run_tool_schema();
        Self {
            name: DESKTOP_BROWSER_TOOL_NAME.to_string(),
            description: tool_description().to_string(),
            parameters: json!({
                "type": schema.r#type.clone(),
                "properties": schema.properties.clone(),
                "required": schema.required.clone(),
                "additionalProperties": schema.additionalProperties,
            }),
        }
    }
}

/// `DESKTOP_BROWSER_TOOL`.
pub fn desktop_browser_tool() -> &'static DesktopBrowserToolDefinition {
    static TOOL: OnceLock<DesktopBrowserToolDefinition> = OnceLock::new();
    TOOL.get_or_init(DesktopBrowserToolDefinition::new)
}

/// `DesktopBrowserAgentControl`: availability plus its change subscription.
pub trait DesktopBrowserAgentControl {
    fn enabled(&self) -> bool;
    fn on_did_change(&self, listener: Rc<dyn Fn(bool)>) -> Box<dyn Fn()>;
}

/// `DesktopBrowserAccess`: control gating and subagent-run resolution.
pub trait DesktopBrowserAccess {
    fn allows(&self, session_id: &str) -> bool;
    fn resolve_run(&self, session_id: &str, run: &BrowserSubagentRun) -> Option<DesktopBrowserSubagentRun>;
}

pub const DESKTOP_BROWSER_UNAVAILABLE_NOTICE: &str = "tell the user (or your parent agent) that the built-in browser is unavailable and why.";

pub const DESKTOP_BROWSER_BLOCKED_GUIDANCE: &str = "Do not load or call `mcp__desktop_browser__run`, and do not use shell or another path to bypass its unavailability. Follow the user's requested browser, profile, or tool; if it is unavailable, stop and ask before switching paths.
- When the user has not requested a specific browser, profile, or tool: for a one-off lookup of public information, prefer WebSearch or FetchURL; to view or operate a page, use Kimi Web Extension (formerly known as Kimi WebBridge) when its skill is available and both its daemon and browser extension are connected. If Kimi Web Extension is unavailable, verify that Computer Use (if available) has its local service connected (and Accessibility and Screen Recording granted on macOS), then tell the user and use it.
- Lightweight, low-risk tasks may proceed directly. For batch or high-frequency work, test-account activity, sign-out, account switching, or storage clearing, get user consent before using a real browser, or ask the user to re-enable the built-in browser.
- If an operation's result is unclear, inspect the page and relevant tabs first; do not repeat the submission or switch tools. If no browser path is available, tell the user (or your parent agent) that the built-in browser is unavailable and why. Offer the options of re-enabling the built-in browser or configuring Kimi Web Extension.";

pub const DESKTOP_BROWSER_TOOL_POLICY_GUIDANCE: &str = "`mcp__desktop_browser__run` is disabled by the active tool policy. Do not retry it or bypass this restriction through shell. For web tasks, use WebSearch, FetchURL, Kimi Web Extension (formerly known as Kimi WebBridge), or Computer Use (if available) only when they are permitted by the active tool policy; if no permitted tool can finish the task, tell the user that the built-in browser is disabled by the active tool policy.";

pub const DESKTOP_BROWSER_RESTRICTED_GUIDANCE: &str = "For public, one-off, read-only lookups, use WebSearch or FetchURL only when they are available and permitted by the active agent restrictions. Otherwise, tell the user (or your parent agent) that the built-in browser is unavailable and why. Do not switch to Kimi Web Extension (formerly known as Kimi WebBridge), Computer Use, shell, or another browser-control path to bypass the active agent restrictions.";

pub const DESKTOP_BROWSER_APPROVAL_REJECTED_GUIDANCE: &str = "The user rejected this built-in browser operation. Stop and ask how to proceed. Without the user's explicit consent, do not retry or switch to Kimi Web Extension (formerly known as Kimi WebBridge), Computer Use, shell, or any other browser-control path.";

pub const DESKTOP_BROWSER_APPROVAL_FEEDBACK_GUIDANCE: &str = "The user rejected this built-in browser operation with the feedback above. Follow the stated Reason (for example, use the alternative browser path they requested) instead of repeating the rejected operation unchanged; if the Reason does not say how to proceed, stop and ask.";

pub fn describe_blocked_desktop_browser(reason: &str) -> String {
    format!("{reason} {DESKTOP_BROWSER_BLOCKED_GUIDANCE}")
}

pub fn describe_restricted_desktop_browser(reason: &str) -> String {
    format!("{reason} {DESKTOP_BROWSER_RESTRICTED_GUIDANCE}")
}

pub fn describe_tool_policy_desktop_browser(reason: &str) -> String {
    format!("{reason} {DESKTOP_BROWSER_TOOL_POLICY_GUIDANCE}")
}

pub fn describe_rejected_desktop_browser_approval(reason: &str) -> String {
    let guidance = if reason.contains(" Reason: ") {
        DESKTOP_BROWSER_APPROVAL_FEEDBACK_GUIDANCE
    } else {
        DESKTOP_BROWSER_APPROVAL_REJECTED_GUIDANCE
    };
    format!("{reason} {guidance}")
}

pub const DESKTOP_BROWSER_CONTROL_OFF_REASON: &str = "Agent control of the built-in browser is turned off in Kimi Code Settings > Browser, so `mcp__desktop_browser__run` is unavailable. The user can turn it back on there.";

/// `DESKTOP_BROWSER_DISABLED_ERROR`.
pub fn desktop_browser_disabled_error() -> &'static str {
    static ERROR: OnceLock<String> = OnceLock::new();
    ERROR
        .get_or_init(|| describe_blocked_desktop_browser(DESKTOP_BROWSER_CONTROL_OFF_REASON))
        .as_str()
}

/// `DESKTOP_BROWSER_SUBAGENT_RUN_ERROR`.
pub fn desktop_browser_subagent_run_error() -> &'static str {
    static ERROR: OnceLock<String> = OnceLock::new();
    ERROR
        .get_or_init(|| describe_restricted_desktop_browser(DESKTOP_BROWSER_SUBAGENT_RUN_REASON))
        .as_str()
}

/// `DesktopBrowserToolContent`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DesktopBrowserToolContent {
    Text { text: String },
    Image { data: String, mimeType: String },
}

impl DesktopBrowserToolContent {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }

    pub fn image(data: impl Into<String>, mime_type: impl Into<String>) -> Self {
        Self::Image { data: data.into(), mimeType: mime_type.into() }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::Image { .. } => "image",
        }
    }

    pub fn text_value(&self) -> Option<&str> {
        match self {
            Self::Text { text } => Some(text),
            Self::Image { .. } => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopBrowserToolResult {
    pub content: Vec<DesktopBrowserToolContent>,
    pub isError: bool,
}

/// `DesktopBrowserToolRequest`. `signal` is the abort signal passed through to
/// the host run; `run` is the caller's subagent identity, resolved against the
/// access registry before dispatch.
#[derive(Clone, Default)]
pub struct DesktopBrowserToolRequest {
    pub sessionId: String,
    pub args: Value,
    pub run: Option<BrowserSubagentRun>,
    pub signal: Option<std::sync::Arc<BrowserAbortSignal>>,
    pub imageMaxEdgePx: f64,
}

/// `BrowserOperationResultEvent['operation']`: one of `BROWSER_OPERATIONS`, or
/// `"unknown"` when the arguments carry no known operation.
pub fn browser_operation_of(args: &Value) -> String {
    let operation = args.as_object().and_then(|object| object.get("operation"));
    let Some(operation) = operation.and_then(Value::as_str) else {
        return "unknown".to_string();
    };
    browser_operations()
        .iter()
        .find(|item| item.as_str() == operation)
        .map(|item| item.as_str())
        .unwrap_or("unknown")
        .to_string()
}

fn refusal(text: impl Into<String>) -> DesktopBrowserToolResult {
    DesktopBrowserToolResult {
        content: vec![DesktopBrowserToolContent::text(text)],
        isError: true,
    }
}

/// `DesktopBrowserBridge`, the slice of `DesktopBrowserHost` the tool uses.
///
/// `run` returns the host's `BrowserRunResult` JSON; `Err` is the host promise
/// rejecting (transport failure), which the tool propagates after tracking.
pub trait DesktopBrowserBridge {
    fn local_files_enabled(&self) -> bool;
    fn run(
        &mut self,
        input: &Value,
        signal: Option<std::sync::Arc<BrowserAbortSignal>>,
        session_id: &str,
        run: Option<&BrowserSubagentRun>,
        image_max_edge_px: f64,
    ) -> Result<Value, String>;
    fn takeover_refusal(
        &mut self,
        _input: &Value,
        _session_id: &str,
        _run: Option<&BrowserSubagentRun>,
        _signal: Option<std::sync::Arc<BrowserAbortSignal>>,
    ) -> Result<Option<Value>, String> {
        Ok(None)
    }
    fn track(&mut self, event: &str, properties: Option<&Value>);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrowserOperationCaller {
    #[default]
    Main,
    Subagent,
}

impl BrowserOperationCaller {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Subagent => "subagent",
        }
    }
}

/// `bridge.track('browser_operation_result', {...})` properties in spread
/// order: `operation`, `ok`, `error_code` (omitted when there is no error),
/// `duration_ms`, `caller`, `session_id`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopBrowserTrack {
    pub operation: String,
    pub errorCode: Option<String>,
    pub durationMs: f64,
    pub caller: BrowserOperationCaller,
    pub sessionId: String,
}

impl DesktopBrowserTrack {
    pub fn new(
        operation: impl Into<String>,
        error_code: Option<String>,
        duration_ms: f64,
        caller: BrowserOperationCaller,
        session_id: impl Into<String>,
    ) -> Self {
        Self {
            operation: operation.into(),
            errorCode: error_code,
            durationMs: duration_ms,
            caller,
            sessionId: session_id.into(),
        }
    }

    /// `ok: errorCode === undefined`.
    pub fn ok(&self) -> bool {
        self.errorCode.is_none()
    }

    pub fn to_value(&self) -> Value {
        let mut object = Map::new();
        object.insert("operation".to_string(), Value::String(self.operation.clone()));
        object.insert("ok".to_string(), Value::Bool(self.ok()));
        if let Some(error_code) = &self.errorCode {
            object.insert("error_code".to_string(), Value::String(error_code.clone()));
        }
        object.insert("duration_ms".to_string(), number_value(self.durationMs));
        object.insert("caller".to_string(), Value::String(self.caller.as_str().to_string()));
        object.insert("session_id".to_string(), Value::String(self.sessionId.clone()));
        Value::Object(object)
    }
}

/// JS numbers are doubles, but integral values print without a decimal point.
#[allow(clippy::cast_possible_truncation)]
fn number_value(value: f64) -> Value {
    if value.fract() == 0.0 && (-9_007_199_254_740_991.0..=9_007_199_254_740_991.0).contains(&value) {
        Value::Number(serde_json::Number::from(value as i64))
    } else {
        serde_json::Number::from_f64(value).map(Value::Number).unwrap_or(Value::Null)
    }
}

/// JS truthiness, used for the host result's `ok` flag.
fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().map(|n| n != 0.0).unwrap_or(false),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

/// `Date.now()`.
pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

/// `process.platform`, as `localFileAddressUrl` receives it.
pub fn host_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    }
}

/// Injectable clock, warning sink and platform so the telemetry path is
/// testable.
#[derive(Clone)]
pub struct DesktopBrowserToolEnv {
    pub now: Rc<dyn Fn() -> f64>,
    pub warn: Rc<dyn Fn(&str)>,
    pub platform: String,
}

impl Default for DesktopBrowserToolEnv {
    fn default() -> Self {
        Self {
            now: Rc::new(now_ms),
            warn: Rc::new(|message: &str| log::warn(message)),
            platform: host_platform().to_string(),
        }
    }
}

impl DesktopBrowserToolEnv {
    /// An env with a fixed clock, for tests.
    pub fn fixed(now: f64) -> Self {
        Self { now: Rc::new(move || now), ..Self::default() }
    }
}

pub fn refuse_desktop_browser_tool_after_takeover(
    bridge: &mut dyn DesktopBrowserBridge,
    access: &dyn DesktopBrowserAccess,
    request: DesktopBrowserToolRequest,
) -> Result<Option<DesktopBrowserToolResult>, String> {
    refuse_desktop_browser_tool_after_takeover_with(
        bridge,
        access,
        request,
        &DesktopBrowserToolEnv::default(),
    )
}

fn track_browser_operation(
    bridge: &mut dyn DesktopBrowserBridge,
    env: &DesktopBrowserToolEnv,
    operation: String,
    error_code: Option<String>,
    started_at: f64,
    caller: BrowserOperationCaller,
    session_id: String,
) {
    let track = DesktopBrowserTrack::new(
        operation,
        error_code,
        (env.now)() - started_at,
        caller,
        session_id,
    );
    let tracked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        bridge.track(BROWSER_OPERATION_RESULT_EVENT, Some(&track.to_value()));
    }));
    if let Err(payload) = tracked {
        let detail = payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let message = if detail.is_empty() {
            "[browser-tool] failed to track browser_operation_result".to_string()
        } else {
            format!("[browser-tool] failed to track browser_operation_result: {detail}")
        };
        (env.warn)(&message);
    }
}

pub fn refuse_desktop_browser_tool_after_takeover_with(
    bridge: &mut dyn DesktopBrowserBridge,
    access: &dyn DesktopBrowserAccess,
    request: DesktopBrowserToolRequest,
    env: &DesktopBrowserToolEnv,
) -> Result<Option<DesktopBrowserToolResult>, String> {
    let DesktopBrowserToolRequest { sessionId, args, run, signal, .. } = request;
    if !access.allows(&sessionId) {
        return Ok(None);
    }
    let local_files_enabled = bridge.local_files_enabled();
    let platform = env.platform.clone();
    let options = BrowserRunRequestOptions {
        isLocalFileAddress: Some(Rc::new(move |url: &str| {
            local_files_enabled && local_file_address_url(url, &platform).is_some()
        })),
    };
    let Some(input) = as_browser_run_request_with(&args, &options) else {
        return Ok(None);
    };
    let started_at = (env.now)();
    let Some(raw_result) = bridge.takeover_refusal(&input, &sessionId, run.as_ref(), signal)? else {
        return Ok(None);
    };
    let operation = raw_result
        .get("operation")
        .map(js_string)
        .unwrap_or_else(|| browser_operation_of(&args));
    let error_code = raw_result
        .get("error")
        .and_then(|error| error.get("code"))
        .filter(|code| !code.is_null())
        .map(js_string)
        .unwrap_or_else(|| "INTERNAL_ERROR".to_string());
    let caller = if run.is_some() {
        BrowserOperationCaller::Subagent
    } else {
        BrowserOperationCaller::Main
    };
    track_browser_operation(bridge, env, operation, Some(error_code), started_at, caller, sessionId);
    Ok(Some(refusal(format_browser_tool_result(&raw_result))))
}

/// `runDesktopBrowserTool(bridge, access, request)`.
///
/// The TS `finally` always records one `browser_operation_result` event with
/// the final operation, error code, duration, caller and session; a failing
/// track call is only warned about and never changes the tool outcome.
pub fn run_desktop_browser_tool(
    bridge: &mut dyn DesktopBrowserBridge,
    access: &dyn DesktopBrowserAccess,
    request: DesktopBrowserToolRequest,
) -> Result<DesktopBrowserToolResult, String> {
    run_desktop_browser_tool_with(bridge, access, request, &DesktopBrowserToolEnv::default())
}

pub fn run_desktop_browser_tool_with(
    bridge: &mut dyn DesktopBrowserBridge,
    access: &dyn DesktopBrowserAccess,
    request: DesktopBrowserToolRequest,
    env: &DesktopBrowserToolEnv,
) -> Result<DesktopBrowserToolResult, String> {
    let DesktopBrowserToolRequest { sessionId, args, run, signal, imageMaxEdgePx } = request;
    let started_at = (env.now)();
    let mut operation = browser_operation_of(&args);
    let mut caller = BrowserOperationCaller::Main;
    let mut error_code: Option<String> = Some("INTERNAL_ERROR".to_string());
    let outcome = (|| -> Result<DesktopBrowserToolResult, String> {
        if !access.allows(&sessionId) {
            error_code = Some("CONTROL_DISABLED".to_string());
            return Ok(refusal(desktop_browser_disabled_error()));
        }
        let mut resolved_run: Option<DesktopBrowserSubagentRun> = None;
        if let Some(run) = &run {
            resolved_run = access.resolve_run(&sessionId, run);
            if resolved_run.is_none() {
                error_code = Some("SUBAGENT_RUN_INVALID".to_string());
                return Ok(refusal(desktop_browser_subagent_run_error()));
            }
            caller = BrowserOperationCaller::Subagent;
        }
        let local_files_enabled = bridge.local_files_enabled();
        let platform = env.platform.clone();
        let options = BrowserRunRequestOptions {
            isLocalFileAddress: Some(Rc::new(move |url: &str| {
                local_files_enabled && local_file_address_url(url, &platform).is_some()
            })),
        };
        let Some(input) = as_browser_run_request_with(&args, &options) else {
            error_code = Some("INVALID_ARGS".to_string());
            return Ok(refusal(describe_invalid_browser_run_request_with(&args, &options)));
        };
        let run_value = resolved_run.as_ref().map(|run| run.run.clone());
        let raw_result = bridge.run(
            &input,
            signal,
            &sessionId,
            run_value.as_ref(),
            imageMaxEdgePx,
        )?;
        // `result.operation` replaces the argument-derived operation once the
        // host answers; a missing field keeps the earlier value.
        if let Some(value) = raw_result.get("operation") {
            operation = js_string(value);
        }
        let ok = js_truthy(raw_result.get("ok"));
        error_code = if ok {
            None
        } else {
            let code = raw_result
                .get("error")
                .and_then(|error| error.get("code"))
                .filter(|code| !code.is_null())
                .map(js_string);
            Some(code.unwrap_or_else(|| "INTERNAL_ERROR".to_string()))
        };
        let mut content: Vec<DesktopBrowserToolContent> =
            vec![DesktopBrowserToolContent::text(format_browser_tool_result(&raw_result))];
        let image = raw_result
            .get("visual")
            .filter(|value| !value.is_null())
            .or_else(|| raw_result.get("crop").filter(|value| !value.is_null()));
        if let Some(image) = image {
            content.push(DesktopBrowserToolContent::image(
                image.get("data").and_then(Value::as_str).unwrap_or_default(),
                image.get("mimeType").and_then(Value::as_str).unwrap_or_default(),
            ));
        }
        Ok(DesktopBrowserToolResult { content, isError: !ok })
    })();
    track_browser_operation(bridge, env, operation, error_code, started_at, caller, sessionId);
    outcome
}

/// `String(value)` for the operation field.
fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(boolean) => boolean.to_string(),
        Value::Number(number) => number.to_string(),
        _ => serde_json::to_string(value).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::backend::browser::browser_subagent_control::{
        BrowserSubagentAgent, BrowserSubagentAgentState, BrowserSubagentRunRegistry,
    };
    use std::cell::{Cell, RefCell};

    const PROTOCOL: &str = BROWSER_AUTOMATION_PROTOCOL;

    struct RecordingBridge {
        local_files: bool,
        result: Value,
        run_error: Option<String>,
        runs: RefCell<Vec<Value>>,
        events: RefCell<Vec<(String, Option<Value>)>>,
        panic_on_track: bool,
    }

    impl RecordingBridge {
        fn new(result: Value) -> Self {
            Self {
                local_files: false,
                result,
                run_error: None,
                runs: RefCell::new(Vec::new()),
                events: RefCell::new(Vec::new()),
                panic_on_track: false,
            }
        }
    }

    impl DesktopBrowserBridge for RecordingBridge {
        fn local_files_enabled(&self) -> bool {
            self.local_files
        }

        fn run(
            &mut self,
            input: &Value,
            _signal: Option<std::sync::Arc<BrowserAbortSignal>>,
            session_id: &str,
            run: Option<&BrowserSubagentRun>,
            image_max_edge_px: f64,
        ) -> Result<Value, String> {
            if let Some(error) = &self.run_error {
                return Err(error.clone());
            }
            self.runs.borrow_mut().push(json!({
                "input": input,
                "sessionId": session_id,
                "run": run.map(|run| json!({
                    "agentId": run.agent_id,
                    "generation": run.generation,
                    "turnId": run.turn_id,
                })),
                "imageMaxEdgePx": image_max_edge_px,
            }));
            Ok(self.result.clone())
        }

        fn track(&mut self, event: &str, properties: Option<&Value>) {
            if self.panic_on_track {
                panic!("track failed");
            }
            self.events.borrow_mut().push((event.to_string(), properties.cloned()));
        }
    }

    struct AllowAll;

    impl DesktopBrowserAccess for AllowAll {
        fn allows(&self, _session_id: &str) -> bool {
            true
        }
        fn resolve_run(&self, _session_id: &str, _run: &BrowserSubagentRun) -> Option<DesktopBrowserSubagentRun> {
            None
        }
    }

    struct Denied;

    impl DesktopBrowserAccess for Denied {
        fn allows(&self, _session_id: &str) -> bool {
            false
        }
        fn resolve_run(&self, _session_id: &str, _run: &BrowserSubagentRun) -> Option<DesktopBrowserSubagentRun> {
            None
        }
    }

    struct MockAgent {
        agent_id: String,
        generation: u64,
        state: Rc<RefCell<BrowserSubagentAgentState>>,
    }

    impl BrowserSubagentAgent for MockAgent {
        fn agent_id(&self) -> &str {
            &self.agent_id
        }
        fn generation(&self) -> u64 {
            self.generation
        }
        fn state(&self) -> BrowserSubagentAgentState {
            self.state.borrow().clone()
        }
    }

    /// Resolves only the expected turn id through the real run registry.
    struct TrustedRun {
        expected_turn_id: u64,
        registry: BrowserSubagentRunRegistry,
    }

    impl DesktopBrowserAccess for TrustedRun {
        fn allows(&self, _session_id: &str) -> bool {
            true
        }
        fn resolve_run(&self, session_id: &str, run: &BrowserSubagentRun) -> Option<DesktopBrowserSubagentRun> {
            if run.turn_id != self.expected_turn_id {
                return None;
            }
            self.registry.resolve(session_id, run)
        }
    }

    fn request(args: Value) -> DesktopBrowserToolRequest {
        DesktopBrowserToolRequest {
            sessionId: "session-test".to_string(),
            args,
            run: None,
            signal: None,
            imageMaxEdgePx: 1500.0,
        }
    }

    fn ok_result(operation: &str) -> Value {
        json!({ "ok": true, "operation": operation, "browser": { "available": true, "tabs": [] } })
    }

    fn tracked(events: &RefCell<Vec<(String, Option<Value>)>>) -> Vec<Value> {
        events
            .borrow()
            .iter()
            .filter(|(event, _)| event == BROWSER_OPERATION_RESULT_EVENT)
            .filter_map(|(_, properties)| properties.clone())
            .collect()
    }

    #[core::prelude::v1::test]
    fn guidance_functions_append_their_guidance() {
        assert_eq!(describe_blocked_desktop_browser("R."), format!("R. {DESKTOP_BROWSER_BLOCKED_GUIDANCE}"));
        assert_eq!(describe_restricted_desktop_browser("R."), format!("R. {DESKTOP_BROWSER_RESTRICTED_GUIDANCE}"));
        assert_eq!(describe_tool_policy_desktop_browser("R."), format!("R. {DESKTOP_BROWSER_TOOL_POLICY_GUIDANCE}"));
        assert_eq!(
            desktop_browser_disabled_error(),
            format!("{DESKTOP_BROWSER_CONTROL_OFF_REASON} {DESKTOP_BROWSER_BLOCKED_GUIDANCE}")
        );
        assert_eq!(
            desktop_browser_subagent_run_error(),
            format!("{DESKTOP_BROWSER_SUBAGENT_RUN_REASON} {DESKTOP_BROWSER_RESTRICTED_GUIDANCE}")
        );
    }

    #[core::prelude::v1::test]
    fn rejected_approval_picks_feedback_guidance_only_with_a_reason() {
        assert_eq!(
            describe_rejected_desktop_browser_approval("Rejected."),
            format!("Rejected. {DESKTOP_BROWSER_APPROVAL_REJECTED_GUIDANCE}")
        );
        assert_eq!(
            describe_rejected_desktop_browser_approval("Rejected. Reason: use Firefox"),
            format!("Rejected. Reason: use Firefox {DESKTOP_BROWSER_APPROVAL_FEEDBACK_GUIDANCE}")
        );
    }

    #[core::prelude::v1::test]
    fn blocked_and_restricted_guidance_embed_the_unavailable_notice() {
        assert!(DESKTOP_BROWSER_BLOCKED_GUIDANCE.contains(DESKTOP_BROWSER_UNAVAILABLE_NOTICE));
        assert!(DESKTOP_BROWSER_RESTRICTED_GUIDANCE.contains(DESKTOP_BROWSER_UNAVAILABLE_NOTICE));
        assert!(!DESKTOP_BROWSER_TOOL_POLICY_GUIDANCE.contains(DESKTOP_BROWSER_UNAVAILABLE_NOTICE));
    }

    #[core::prelude::v1::test]
    fn tool_description_names_protocol_and_key_sections() {
        let description = tool_description();
        assert!(description.contains(&format!("protocol=\"{PROTOCOL}\"")));
        for section in [
            "Tabs and control:",
            "Page interaction:",
            "Device emulation:",
            "Dialogs:",
            "History and downloads:",
        ] {
            assert!(description.contains(section), "{section}");
        }
        assert!(description.contains("url must be a full URL"));
        assert!(!description.contains("__PROTOCOL__"));
    }

    #[core::prelude::v1::test]
    fn desktop_browser_tool_carries_name_description_and_schema() {
        let tool = desktop_browser_tool();
        assert_eq!(tool.name, "mcp__desktop_browser__run");
        assert_eq!(tool.description, tool_description());
        assert_eq!(tool.parameters["type"], "object");
        assert_eq!(tool.parameters["required"], json!(["protocol", "operation"]));
        assert_eq!(tool.parameters["additionalProperties"], json!(false));
        let properties = tool.parameters["properties"].as_object().unwrap();
        let operations = properties["operation"]["enum"].as_array().expect("operation enum");
        assert!(operations.contains(&json!("browser.get_state")));
        for (field, schema) in properties {
            if field == "protocol" || field == "operation" {
                continue;
            }
            let description = schema.get("description").and_then(Value::as_str).unwrap_or_default();
            assert!(!description.is_empty(), "{field}");
        }
    }

    #[core::prelude::v1::test]
    fn browser_operation_of_reads_known_operations_only() {
        assert_eq!(browser_operation_of(&json!({ "operation": "browser.get_state" })), "browser.get_state");
        assert_eq!(browser_operation_of(&json!({ "operation": "browser.nope" })), "unknown");
        assert_eq!(browser_operation_of(&json!({ "operation": 5 })), "unknown");
        assert_eq!(browser_operation_of(&json!({})), "unknown");
        assert_eq!(browser_operation_of(&json!("browser.get_state")), "unknown");
        assert_eq!(browser_operation_of(&json!(["browser.get_state"])), "unknown");
        assert_eq!(browser_operation_of(&Value::Null), "unknown");
    }

    #[core::prelude::v1::test]
    fn dispatches_valid_requests_and_tracks_success_with_duration() {
        let clock = Rc::new(Cell::new(1000.0f64));
        let clock_flag = clock.clone();
        let env = DesktopBrowserToolEnv {
            now: Rc::new(move || {
                let value = clock_flag.get();
                clock_flag.set(value + 12.0);
                value
            }),
            ..DesktopBrowserToolEnv::default()
        };
        let mut bridge = RecordingBridge::new(ok_result("browser.get_state"));
        let result = run_desktop_browser_tool_with(
            &mut bridge,
            &AllowAll,
            request(json!({ "protocol": PROTOCOL, "operation": "browser.get_state" })),
            &env,
        )
        .unwrap();
        assert!(!result.isError);
        assert_eq!(result.content.len(), 1);
        assert_eq!(result.content[0].kind(), "text");
        let runs = bridge.runs.borrow();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0]["sessionId"], "session-test");
        assert_eq!(runs[0]["imageMaxEdgePx"], 1500.0);
        assert_eq!(runs[0]["run"], Value::Null);
        let events = tracked(&bridge.events);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["operation"], "browser.get_state");
        assert_eq!(events[0]["ok"], true);
        assert!(events[0].get("error_code").is_none());
        assert_eq!(events[0]["caller"], "main");
        assert_eq!(events[0]["session_id"], "session-test");
        assert_eq!(events[0]["duration_ms"], 12);
    }

    #[core::prelude::v1::test]
    fn refuses_when_control_is_off_and_tracks_control_disabled() {
        let mut bridge = RecordingBridge::new(ok_result("browser.get_state"));
        let result = run_desktop_browser_tool(
            &mut bridge,
            &Denied,
            request(json!({ "protocol": PROTOCOL, "operation": "browser.get_state" })),
        )
        .unwrap();
        assert!(result.isError);
        assert_eq!(result.content, vec![DesktopBrowserToolContent::text(desktop_browser_disabled_error())]);
        assert!(bridge.runs.borrow().is_empty());
        let events = tracked(&bridge.events);
        assert_eq!(events[0]["error_code"], "CONTROL_DISABLED");
        assert_eq!(events[0]["ok"], false);
    }

    #[core::prelude::v1::test]
    fn invalid_arguments_are_refused_before_dispatch() {
        let mut bridge = RecordingBridge::new(ok_result("browser.get_state"));
        let result = run_desktop_browser_tool(
            &mut bridge,
            &AllowAll,
            request(json!({ "protocol": PROTOCOL, "operation": "browser.get_state", "extra": true })),
        )
        .unwrap();
        assert!(result.isError);
        let text = result.content[0].text_value().unwrap();
        assert!(text.contains("Unexpected parameters: extra."), "{text}");
        assert!(bridge.runs.borrow().is_empty());
        assert_eq!(tracked(&bridge.events)[0]["error_code"], "INVALID_ARGS");
    }

    #[core::prelude::v1::test]
    fn missing_tab_ids_are_explained_without_dispatch() {
        let mut bridge = RecordingBridge::new(ok_result("page.visual.scroll"));
        let result = run_desktop_browser_tool(
            &mut bridge,
            &AllowAll,
            request(json!({ "protocol": PROTOCOL, "operation": "page.visual.scroll", "deltaY": 500 })),
        )
        .unwrap();
        assert!(result.isError);
        let text = result.content[0].text_value().unwrap();
        assert!(text.contains("Missing required parameters: tabId, snapshotId, x, y, deltaX"), "{text}");
        assert!(bridge.runs.borrow().is_empty());
    }

    #[core::prelude::v1::test]
    fn local_file_addresses_follow_the_bridge_flag_and_platform() {
        let platform = host_platform().to_string();
        let local_url = if platform == "win32" { "C:\\\\Users\\\\me\\\\notes.html" } else { "/Users/me/notes.html" };
        let args = json!({ "protocol": PROTOCOL, "operation": "browser.create_tab", "url": local_url });
        let env = DesktopBrowserToolEnv { platform: platform.clone(), ..DesktopBrowserToolEnv::fixed(0.0) };

        let mut bridge = RecordingBridge::new(ok_result("browser.create_tab"));
        let refused = run_desktop_browser_tool_with(&mut bridge, &AllowAll, request(args.clone()), &env).unwrap();
        assert!(refused.isError);
        assert!(bridge.runs.borrow().is_empty());

        let mut bridge = RecordingBridge::new(ok_result("browser.create_tab"));
        bridge.local_files = true;
        let accepted = run_desktop_browser_tool_with(&mut bridge, &AllowAll, request(args.clone()), &env).unwrap();
        assert!(!accepted.isError);
        assert_eq!(bridge.runs.borrow().len(), 1);

        // The address resolver itself is platform-specific: a POSIX path is not
        // a local file address on Windows even with local files enabled.
        let mut bridge = RecordingBridge::new(ok_result("browser.create_tab"));
        bridge.local_files = true;
        let windows = DesktopBrowserToolEnv { platform: "win32".to_string(), ..DesktopBrowserToolEnv::fixed(0.0) };
        let refused = run_desktop_browser_tool_with(
            &mut bridge,
            &AllowAll,
            request(json!({ "protocol": PROTOCOL, "operation": "browser.create_tab", "url": "/Users/me/notes.html" })),
            &windows,
        )
        .unwrap();
        assert!(refused.isError);
        assert!(bridge.runs.borrow().is_empty());
    }

    #[core::prelude::v1::test]
    fn unknown_subagent_run_is_refused_and_tracked() {
        let mut bridge = RecordingBridge::new(ok_result("browser.get_state"));
        let mut request = request(json!({ "protocol": PROTOCOL, "operation": "browser.get_state" }));
        request.run = Some(BrowserSubagentRun { agent_id: "agent-1".to_string(), generation: 2, turn_id: 7 });
        let result = run_desktop_browser_tool(&mut bridge, &AllowAll, request).unwrap();
        assert!(result.isError);
        assert!(result.content[0]
            .text_value()
            .unwrap()
            .contains("not currently running with built-in browser control enabled"));
        assert!(bridge.runs.borrow().is_empty());
        let events = tracked(&bridge.events);
        assert_eq!(events[0]["error_code"], "SUBAGENT_RUN_INVALID");
        assert_eq!(events[0]["caller"], "main");
    }

    #[core::prelude::v1::test]
    fn trusted_subagent_run_dispatches_with_caller_subagent() {
        let registry = BrowserSubagentRunRegistry::new(|| true);
        registry.attach(
            "session-test",
            Rc::new(MockAgent {
                agent_id: "agent-1".to_string(),
                generation: 2,
                state: Rc::new(RefCell::new(BrowserSubagentAgentState {
                    running: true,
                    turn_id: Some(7),
                    profile: None,
                    eligible: true,
                })),
            }),
        );
        let access = TrustedRun { expected_turn_id: 7, registry };
        let mut bridge = RecordingBridge::new(ok_result("browser.get_state"));
        let mut request = request(json!({ "protocol": PROTOCOL, "operation": "browser.get_state" }));
        request.run = Some(BrowserSubagentRun { agent_id: "agent-1".to_string(), generation: 2, turn_id: 7 });
        let result = run_desktop_browser_tool(&mut bridge, &access, request).unwrap();
        assert!(!result.isError);
        let runs = bridge.runs.borrow();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0]["run"], json!({ "agentId": "agent-1", "generation": 2, "turnId": 7 }));
        let events = tracked(&bridge.events);
        assert_eq!(events[0]["caller"], "subagent");
        assert_eq!(events[0]["ok"], true);
    }

    #[core::prelude::v1::test]
    fn failed_operation_tracks_its_error_code_and_keeps_the_result_text() {
        let mut bridge = RecordingBridge::new(json!({
            "ok": false,
            "operation": "tab.navigate",
            "error": { "code": "NAVIGATION_FAILED", "message": "Failed to load https://example.com" }
        }));
        let result = run_desktop_browser_tool(
            &mut bridge,
            &AllowAll,
            request(json!({ "protocol": PROTOCOL, "operation": "tab.navigate", "tabId": "tab-1", "url": "https://example.com" })),
        )
        .unwrap();
        assert!(result.isError);
        assert_eq!(result.content.len(), 1);
        let events = tracked(&bridge.events);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["operation"], "tab.navigate");
        assert_eq!(events[0]["ok"], false);
        assert_eq!(events[0]["error_code"], "NAVIGATION_FAILED");
    }

    #[core::prelude::v1::test]
    fn failed_operation_without_a_code_tracks_internal_error() {
        let mut bridge = RecordingBridge::new(json!({ "ok": false, "operation": "browser.get_state" }));
        let result = run_desktop_browser_tool(
            &mut bridge,
            &AllowAll,
            request(json!({ "protocol": PROTOCOL, "operation": "browser.get_state" })),
        )
        .unwrap();
        assert!(result.isError);
        assert_eq!(tracked(&bridge.events)[0]["error_code"], "INTERNAL_ERROR");
    }

    #[core::prelude::v1::test]
    fn rejected_host_run_propagates_and_still_tracks_internal_error() {
        let mut bridge = RecordingBridge::new(ok_result("browser.get_state"));
        bridge.run_error = Some("browser host offline".to_string());
        let outcome = run_desktop_browser_tool(
            &mut bridge,
            &AllowAll,
            request(json!({ "protocol": PROTOCOL, "operation": "browser.get_state" })),
        );
        assert_eq!(outcome, Err("browser host offline".to_string()));
        let events = tracked(&bridge.events);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["operation"], "browser.get_state");
        assert_eq!(events[0]["error_code"], "INTERNAL_ERROR");
        assert_eq!(events[0]["ok"], false);
    }

    #[core::prelude::v1::test]
    fn visual_and_crop_images_are_appended_as_image_content() {
        let mut bridge = RecordingBridge::new(json!({
            "ok": true,
            "operation": "page.visual.snapshot",
            "visual": { "snapshotId": "visual-1", "mimeType": "image/png", "data": "cG5n", "width": 100 }
        }));
        let result = run_desktop_browser_tool(
            &mut bridge,
            &AllowAll,
            request(json!({ "protocol": PROTOCOL, "operation": "page.visual.snapshot", "tabId": "tab-1" })),
        )
        .unwrap();
        assert!(!result.isError);
        assert_eq!(result.content.len(), 2);
        assert_eq!(result.content[1], DesktopBrowserToolContent::image("cG5n", "image/png"));
        assert!(!result.content[0].text_value().unwrap().contains("cG5n"));

        let mut bridge = RecordingBridge::new(json!({
            "ok": true,
            "operation": "page.visual.crop",
            "crop": { "sourceSnapshotId": "s1", "mimeType": "image/jpeg", "data": "Y3JvcA==" }
        }));
        let result = run_desktop_browser_tool(
            &mut bridge,
            &AllowAll,
            request(json!({ "protocol": PROTOCOL, "operation": "page.visual.crop", "tabId": "tab-1", "snapshotId": "s1", "region": { "x": 0, "y": 0, "width": 10, "height": 10 } })),
        )
        .unwrap();
        assert_eq!(result.content[1], DesktopBrowserToolContent::image("Y3JvcA==", "image/jpeg"));
    }

    #[core::prelude::v1::test]
    fn tracking_failure_is_warned_and_does_not_change_the_result() {
        let mut bridge = RecordingBridge::new(ok_result("browser.get_state"));
        bridge.panic_on_track = true;
        let warnings: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let warnings_flag = warnings.clone();
        let env = DesktopBrowserToolEnv {
            warn: Rc::new(move |message: &str| warnings_flag.borrow_mut().push(message.to_string())),
            ..DesktopBrowserToolEnv::fixed(0.0)
        };
        let result = run_desktop_browser_tool_with(
            &mut bridge,
            &AllowAll,
            request(json!({ "protocol": PROTOCOL, "operation": "browser.get_state" })),
            &env,
        )
        .unwrap();
        assert!(!result.isError);
        assert_eq!(warnings.borrow().len(), 1);
        assert!(warnings.borrow()[0].starts_with("[browser-tool] failed to track browser_operation_result"));
    }

    #[core::prelude::v1::test]
    fn track_value_omits_error_code_only_on_success() {
        let success = DesktopBrowserTrack::new("browser.get_state", None, 12.0, BrowserOperationCaller::Main, "s1");
        assert_eq!(
            success.to_value(),
            json!({ "operation": "browser.get_state", "ok": true, "duration_ms": 12, "caller": "main", "session_id": "s1" })
        );
        let failure = DesktopBrowserTrack::new(
            "tab.navigate",
            Some("WAIT_TIMEOUT".to_string()),
            12.5,
            BrowserOperationCaller::Subagent,
            "s1",
        );
        let value = failure.to_value();
        let keys: Vec<&str> = value.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["operation", "ok", "error_code", "duration_ms", "caller", "session_id"]);
        assert_eq!(value["ok"], false);
        assert_eq!(value["error_code"], "WAIT_TIMEOUT");
        assert_eq!(value["duration_ms"], 12.5);
    }

    #[core::prelude::v1::test]
    fn js_truthiness_number_and_platform_helpers() {
        assert!(!js_truthy(None));
        assert!(!js_truthy(Some(&Value::Null)));
        assert!(!js_truthy(Some(&json!(false))));
        assert!(!js_truthy(Some(&json!(0))));
        assert!(!js_truthy(Some(&json!(""))));
        assert!(js_truthy(Some(&json!(true))));
        assert!(js_truthy(Some(&json!(1))));
        assert!(js_truthy(Some(&json!({}))));
        assert_eq!(number_value(0.0), json!(0));
        assert_eq!(number_value(1500.0), json!(1500));
        assert_eq!(number_value(12.5), json!(12.5));
        assert_eq!(number_value(-3.0), json!(-3));
        assert!(["win32", "darwin", "linux"].contains(&host_platform()));
        assert!(now_ms() > 0.0);
    }

    #[core::prelude::v1::test]
    fn control_trait_reports_availability_changes() {
        struct Control {
            enabled: Cell<bool>,
        }
        impl DesktopBrowserAgentControl for Control {
            fn enabled(&self) -> bool {
                self.enabled.get()
            }
            fn on_did_change(&self, listener: Rc<dyn Fn(bool)>) -> Box<dyn Fn()> {
                listener(self.enabled.get());
                Box::new(|| {})
            }
        }
        let control = Control { enabled: Cell::new(false) };
        assert!(!control.enabled());
        let seen = Rc::new(Cell::new(None));
        let seen_flag = seen.clone();
        let _subscription = control.on_did_change(Rc::new(move |enabled| seen_flag.set(Some(enabled))));
        assert_eq!(seen.get(), Some(false));
        control.enabled.set(true);
        assert!(control.enabled());
    }
}
