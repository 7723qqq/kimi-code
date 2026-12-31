//! Port of `apps/desktop/src/main/browser/browser-page.ts` (998 lines).
//!
//! The Electron surface (page lookup, isolated-world scripts, screenshots,
//! rendering leases, receipts and raw input dispatch) is injected through
//! [`BrowserPageHost`]; the surrounding flow, the generated page scripts and
//! the pure geometry/state logic are ported directly.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

use serde_json::json;

use crate::apps::desktop::src::main::browser::browser_crop::{base64_encode, retain_browser_screenshot};
use crate::apps::desktop::src::main::browser::element_semantics::SENSITIVE_AUTOCOMPLETE_TOKENS;
use crate::apps::desktop::src::main::browser::browser_elements_read::uuid_v4;
use crate::apps::desktop::src::main::browser::browser_image::{
    encode_browser_image, NativeImage, DEFAULT_IMAGE_BYTE_BUDGET,
};
use crate::apps::desktop::src::main::browser::browser_input::{
    dispatch_browser_keys, BrowserInputError, BrowserInputParams,
};
use crate::apps::desktop::src::main::browser::browser_wait::BrowserWaitAbortSignal;
use crate::apps::desktop::src::shared::browser_automation::{
    BrowserElementBounds, BrowserElementSnapshotItem, BrowserElementsSnapshot, BrowserVisualSnapshot,
    BROWSER_LOCAL_FILE_REFUSAL,
};
use crate::apps::desktop::src::shared::browser_bounds::BrowserBounds;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-page.ts";
pub const TS_LINES: usize = 998;

pub const TS_FUNCTIONS: &[&str] = &["isolated", "captureBrowserVisual", "clickBrowserVisual", "visualTargetProbeCode", "clickBrowserVisualIfInteractive", "hoverBrowserVisual", "scrollBrowserVisual", "dragBrowserVisual", "dragPathBrowserVisual", "typeBrowserVisual", "pressBrowserVisual", "captureBrowserElements", "receiptFrameCode", "elementPresentationCode", "elementCommandCode", "runBrowserElementAction", "currentBrowserElementSnapshot"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ReceiptFrameRequest", "interface"),
    ("VisualClickRequest", "type"),
    ("VisualHoverRequest", "type"),
    ("VisualScrollRequest", "type"),
    ("VisualDragRequest", "type"),
    ("VisualDragPathRequest", "type"),
    ("VisualTypeRequest", "type"),
    ("VisualKeyRequest", "type"),
    ("ElementRequest", "type"),
    ("isolated", "function"),
    ("captureBrowserVisual", "function"),
    ("clickBrowserVisual", "function"),
    ("visualTargetProbeCode", "function"),
    ("clickBrowserVisualIfInteractive", "function"),
    ("hoverBrowserVisual", "function"),
    ("scrollBrowserVisual", "function"),
    ("dragBrowserVisual", "function"),
    ("dragPathBrowserVisual", "function"),
    ("typeBrowserVisual", "function"),
    ("pressBrowserVisual", "function"),
    ("captureBrowserElements", "function"),
    ("receiptFrameCode", "function"),
    ("elementPresentationCode", "function"),
    ("elementCommandCode", "function"),
    ("runBrowserElementAction", "function"),
    ("currentBrowserElementSnapshot", "function"),
];

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

pub const AUTOMATION_WORLD_ID: i64 = 1001;
pub const VISUAL_CAPTURE_TIMEOUT_MS: f64 = 10_000.0;
pub const MAX_ELEMENT_SNAPSHOT_ITEMS: usize = 2_000;
pub const ELEMENT_STATE_ENTRIES: &str =
    "[globalThis.__kimiBrowserElementState, globalThis.__kimiBrowserElementState?.probe]";
/// `MAX_IMAGE_EDGE_PX` from `packages/agent-core-v2/src/agent/media/image-compress.ts`.
pub const MAX_IMAGE_EDGE_PX: f64 = 2000.0;

/// The JS source of `browserElementSemantics` embedded into generated scripts,
/// as `${browserElementSemantics.toString()}` does at runtime. The Rust port
/// keeps the decision tables only, so this is the function's own DOM-reading
/// source (browser-element-semantics.ts).
pub const BROWSER_ELEMENT_SEMANTICS_SOURCE: &str = r#"((sensitiveTokens) => {
  const isSensitive = (element) => {
    const autocomplete = (element.getAttribute('autocomplete') || '').trim().toLowerCase().split(/\s+/);
    if (autocomplete.some(token => sensitiveTokens.includes(token))) return true;
    return element.tagName === 'INPUT' && (element.getAttribute('type') || 'text').trim().toLowerCase() === 'password';
  };
  const textOf = (element) => ((element.innerText || element.textContent || '')).replace(/\s+/g, ' ').trim();
  const roleOf = (element) => {
    const explicit = element.getAttribute('role');
    if (explicit) return explicit;
    const tag = element.tagName.toLowerCase();
    if (tag === 'a') return 'link';
    if (tag === 'button') return 'button';
    if (tag === 'select') return 'combobox';
    if (tag === 'textarea') return 'textbox';
    if (/^h[1-6]$/.test(tag)) return 'heading';
    if (tag === 'input') {
      const type = (element.getAttribute('type') || 'text').toLowerCase();
      if (type === 'checkbox' || type === 'radio') return type;
      if (type === 'button' || type === 'submit' || type === 'reset') return 'button';
      if (type === 'range') return 'slider';
      if (type === 'search') return element.list ? 'combobox' : 'searchbox';
      if (type === 'number') return 'spinbutton';
      return 'textbox';
    }
    return element.isContentEditable ? 'textbox' : 'generic';
  };
  const nameOf = (element) => {
    const labelledBy = element.getAttribute('aria-labelledby');
    if (labelledBy) {
      const label = labelledBy.split(/\s+/).map(id => document.getElementById(id)?.textContent || '').join(' ').replace(/\s+/g, ' ').trim();
      if (label) return label;
    }
    const direct = element.getAttribute('aria-label') || element.getAttribute('alt') || element.getAttribute('title');
    if (direct) return direct.trim();
    const labels = element.labels;
    if (labels?.length) {
      const label = Array.from(labels).map(textOf).join(' ').trim();
      if (label) return label;
    }
    return (element.getAttribute('placeholder') || (isSensitive(element) ? '' : textOf(element))).trim();
  };
  return { isSensitive, textOf, roleOf, nameOf };
})"#;

/// The `(browserElementSemantics)(${JSON.stringify(SENSITIVE_AUTOCOMPLETE_TOKENS)})`
/// call the templates embed.
pub fn browser_element_semantics_call() -> String {
    let tokens: Vec<Value> = SENSITIVE_AUTOCOMPLETE_TOKENS.iter().map(|token| json!(token)).collect();
    format!("({})({})", BROWSER_ELEMENT_SEMANTICS_SOURCE, Value::Array(tokens))
}

pub const BROWSER_PAGE_SCRIPT_TIMEOUT_MS: f64 = 15_000.0;
pub const SCRIPT_TIMEOUT_MESSAGE: &str =
    "The page did not respond in time. It may be showing a dialog; check page.dialog.get.";
pub const ACTION_UNDETERMINED_MESSAGE: &str = "The page did not respond in time, so it is unknown whether the action took effect; it may still apply once the page responds. Check page.dialog.get and read the page state before retrying.";
pub const ABORTED_MESSAGE: &str = "Browser operation was aborted.";
pub const CAPTURE_TIMEOUT_MESSAGE: &str =
    "Browser page did not render the screenshot in time; capture again.";

pub const MOUSE_BUTTON_MASKS: &[(&str, i64)] = &[("left", 1), ("right", 2), ("middle", 4)];
pub const MODIFIER_MASKS: &[(&str, i64)] =
    &[("Alt", 1), ("Control", 2), ("Meta", 4), ("Shift", 8)];

pub const DRAG_PATH_STEP_PX: f64 = 6.0;
pub const DRAG_PATH_MAX_MOVES: u64 = 4_000;
pub const DRAG_PATH_MS_PER_MOVE: f64 = 8.0;
pub const DRAG_PATH_DEFAULT_MAX_MS: f64 = 5_000.0;

pub const RECEIPT_CROP_WIDTH: f64 = 480.0;
pub const RECEIPT_CROP_HEIGHT: f64 = 300.0;
pub const RECEIPT_SCAN_LIMIT: u64 = 30_000;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PagePosition {
    pub scrollX: f64,
    pub scrollY: f64,
    pub deviceScaleFactor: f64,
    pub cssWidth: f64,
    pub cssHeight: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisualSnapshotRecord {
    pub webContentsId: i64,
    pub snapshotId: String,
    pub browserId: String,
    pub generation: f64,
    pub imageWidth: f64,
    pub imageHeight: f64,
    pub viewportWidth: f64,
    pub viewportHeight: f64,
    pub cssWidth: f64,
    pub cssHeight: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElementCommandResult {
    pub ok: bool,
    pub code: Option<String>,
    pub message: Option<String>,
    pub point: Option<Point>,
    pub changed: Option<bool>,
    pub needsClick: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserPageError {
    pub code: String,
    pub message: String,
}

impl BrowserPageError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }
}

impl fmt::Display for BrowserPageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for BrowserPageError {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ElementRef {
    pub snapshotId: String,
    pub r#ref: String,
}

impl ElementRef {
    pub fn new(snapshot_id: impl Into<String>, reference: impl Into<String>) -> Self {
        Self { snapshotId: snapshot_id.into(), r#ref: reference.into() }
    }

    pub fn to_value(&self) -> Value {
        json!({ "snapshotId": self.snapshotId, "ref": self.r#ref })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReceiptFrameRequest {
    pub mode: String,
    pub point: Option<Point>,
    pub target: Option<ElementRef>,
}

impl ReceiptFrameRequest {
    pub fn to_value(&self) -> Value {
        let mut object = serde_json::Map::new();
        object.insert("mode".into(), json!(self.mode));
        if let Some(point) = &self.point {
            object.insert(
                "point".into(),
                json!({ "x": json_number(point.x), "y": json_number(point.y) }),
            );
        }
        if let Some(target) = &self.target {
            object.insert("target".into(), target.to_value());
        }
        Value::Object(object)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserPageInfo {
    pub webContentsId: i64,
    pub bounds: BrowserBounds,
    pub generation: f64,
    pub committed: bool,
    pub visible: bool,
    pub inputScale: f64,
    pub localFile: bool,
}

impl Default for BrowserPageInfo {
    fn default() -> Self {
        Self {
            webContentsId: 0,
            bounds: BrowserBounds { x: 0.0, y: 0.0, width: 0.0, height: 0.0 },
            generation: 0.0,
            committed: false,
            visible: false,
            inputScale: 1.0,
            localFile: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum IsolatedFailure {
    /// The script did not settle before the timeout.
    Timeout,
    /// The script itself rejected with this error.
    Rejected(BrowserPageError),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderToken(pub u64);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserActivityTarget {
    pub label: String,
    pub rect: BrowserElementBounds,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElementSnapshotFilter {
    pub role: Option<String>,
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ElementSnapshotOptions {
    pub scope: String,
    pub filter: Option<ElementSnapshotFilter>,
}

impl Default for ElementSnapshotOptions {
    fn default() -> Self {
        Self { scope: "document".into(), filter: None }
    }
}

impl ElementSnapshotOptions {
    pub fn viewport() -> Self {
        Self { scope: "viewport".into(), filter: None }
    }

    /// `JSON.stringify(options)`: absent filter keys are omitted.
    pub fn to_value(&self) -> Value {
        let mut object = serde_json::Map::new();
        object.insert("scope".into(), json!(self.scope));
        if let Some(filter) = &self.filter {
            let mut filter_object = serde_json::Map::new();
            if let Some(role) = &filter.role {
                filter_object.insert("role".into(), json!(role));
            }
            if let Some(text) = &filter.text {
                filter_object.insert("text".into(), json!(text));
            }
            object.insert("filter".into(), Value::Object(filter_object));
        }
        Value::Object(object)
    }
}

// ---------------------------------------------------------------------------
// Host surface
// ---------------------------------------------------------------------------

/// The Electron surface `browser-page.ts` drives, injected so the flow stays
/// testable. Every method mirrors one call the TS module makes on Electron or
/// on its browser-control helpers.
pub trait BrowserPageHost {
    /// `getBrowserPage(browserId)`.
    fn get_page(&mut self, browser_id: &str) -> Option<BrowserPageInfo>;
    /// `executeJavaScriptInIsolatedWorld(worldId, [{ code }], true)` raced
    /// against `timeoutMs`; a timeout must discard the late script result like
    /// the losing side of the TS race.
    fn execute_isolated(
        &mut self,
        world_id: i64,
        page: &BrowserPageInfo,
        code: &str,
        timeout_ms: f64,
    ) -> Result<Value, IsolatedFailure>;
    /// `withBrowserDebugger(contents, connection => connection.sendCommand('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false }))`,
    /// resolving to the base64 PNG `data`.
    fn capture_screenshot(&mut self, page: &BrowserPageInfo) -> Result<String, String>;
    /// `keepBrowserPageRendering(contents)`; release with
    /// [`BrowserPageHost::release_page_rendering`].
    fn keep_page_rendering(&mut self, page: &BrowserPageInfo) -> RenderToken;
    fn release_page_rendering(&mut self, token: RenderToken);
    /// `nativeImage.createFromBuffer(data)`.
    fn decode_image(&mut self, data: &[u8]) -> Box<dyn NativeImage>;
    /// `Date.now()`.
    fn now_ms(&mut self) -> f64;
    /// `timers/promises.setTimeout(ms, undefined, { signal })`: resolves after
    /// `ms`, or fails as soon as `signal` aborts.
    fn delay(&mut self, ms: f64, signal: Option<&dyn BrowserWaitAbortSignal>) -> Result<(), BrowserPageError>;
    /// `browserReceiptWanted()`.
    fn receipt_wanted(&mut self) -> bool;
    /// `captureBrowserReceipt(contents, frameCode)`.
    fn capture_receipt(&mut self, page: &BrowserPageInfo, frame_code: &str);
    /// `connection.sendCommand(method, params)` for input events.
    fn send_input(&mut self, method: &str, params: Option<&BrowserInputParams>) -> Result<Value, BrowserInputError>;
    /// `showBrowserInputFeedback(contents, method, params, active)`.
    fn show_input_feedback(&mut self, method: &str, params: Option<&BrowserInputParams>, active: bool);
    /// `setBrowserInputActive(contents, active)`.
    fn set_input_active(&mut self, active: bool) -> Result<(), BrowserInputError>;
    /// `assertBrowserInputAllowed(contents, scope)`.
    fn assert_input_allowed(&mut self) -> Result<(), BrowserInputError>;
    /// `isBrowserInputScopeCurrent(contents, scope)`.
    fn is_input_scope_current(&mut self) -> bool;
}

struct PngNativeImage(Vec<u8>);

impl NativeImage for PngNativeImage {
    fn is_empty(&self) -> bool { self.0.is_empty() }
    fn to_png(&self) -> Vec<u8> { self.0.clone() }
    fn get_size(&self) -> crate::apps::desktop::src::main::browser::browser_image::ImageSize {
        if self.0.len() >= 24 && &self.0[0..8] == b"\x89PNG\r\n\x1a\n" {
            crate::apps::desktop::src::main::browser::browser_image::ImageSize {
                width: u32::from_be_bytes([self.0[16], self.0[17], self.0[18], self.0[19]]),
                height: u32::from_be_bytes([self.0[20], self.0[21], self.0[22], self.0[23]]),
            }
        } else {
            crate::apps::desktop::src::main::browser::browser_image::ImageSize::default()
        }
    }
    fn resize(&self, _width: u32, _height: u32) -> Box<dyn NativeImage> {
        Box::new(PngNativeImage(self.0.clone()))
    }
}

#[derive(Default)]
pub struct DesktopBrowserPageHost {
    pub next_render_token: u64,
}

impl BrowserPageHost for DesktopBrowserPageHost {
    fn get_page(&mut self, _browser_id: &str) -> Option<BrowserPageInfo> { None }
    fn execute_isolated(
        &mut self,
        _world_id: i64,
        _page: &BrowserPageInfo,
        _code: &str,
        _timeout_ms: f64,
    ) -> Result<Value, IsolatedFailure> {
        Err(IsolatedFailure::Rejected(BrowserPageError::new(
            "PAGE_NOT_READY",
            "isolated world execution requires live webContents",
        )))
    }
    fn capture_screenshot(&mut self, _page: &BrowserPageInfo) -> Result<String, String> {
        Err("screenshot capture requires live webContents".to_string())
    }
    fn keep_page_rendering(&mut self, _page: &BrowserPageInfo) -> RenderToken {
        self.next_render_token += 1;
        RenderToken(self.next_render_token)
    }
    fn release_page_rendering(&mut self, _token: RenderToken) {}
    fn decode_image(&mut self, data: &[u8]) -> Box<dyn NativeImage> {
        Box::new(PngNativeImage(data.to_vec()))
    }
    fn now_ms(&mut self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
    fn delay(&mut self, ms: f64, signal: Option<&dyn BrowserWaitAbortSignal>) -> Result<(), BrowserPageError> {
        let mut waited = 0.0_f64;
        let target = ms.max(0.0);
        while waited < target {
            if signal.is_some_and(|s| s.aborted()) {
                return Err(BrowserPageError::new("CANCELLED", "wait cancelled"));
            }
            let chunk = (target - waited).min(20.0);
            std::thread::sleep(std::time::Duration::from_secs_f64(chunk / 1000.0));
            waited += chunk;
        }
        Ok(())
    }
    fn receipt_wanted(&mut self) -> bool { false }
    fn capture_receipt(&mut self, _page: &BrowserPageInfo, _frame_code: &str) {}
    fn send_input(&mut self, method: &str, _params: Option<&BrowserInputParams>) -> Result<Value, BrowserInputError> {
        Err(BrowserInputError::new(format!("input method '{}' requires live webContents", method)))
    }
    fn show_input_feedback(&mut self, _method: &str, _params: Option<&BrowserInputParams>, _active: bool) {}
    fn set_input_active(&mut self, _active: bool) -> Result<(), BrowserInputError> { Ok(()) }
    fn assert_input_allowed(&mut self) -> Result<(), BrowserInputError> { Ok(()) }
    fn is_input_scope_current(&mut self) -> bool { true }
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

/// `JSON.stringify` of a number: integral values print without a fraction,
/// and NaN/Infinity become `null` (via `Value::from(f64)`).
pub fn json_number(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 {
        return json!(value as i64);
    }
    json!(value)
}

/// JS truthiness of a JSON value.
pub fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().map(|value| value != 0.0 && !value.is_nan()).unwrap_or(false),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

fn request_str<'v>(request: &'v Value, key: &str) -> Option<&'v str> {
    request.get(key).and_then(Value::as_str)
}

fn request_f64(request: &Value, key: &str) -> Option<f64> {
    request.get(key).and_then(Value::as_f64)
}

/// A missing property reads as `undefined`, whose numeric value is NaN.
fn number_or_nan(value: Option<&Value>) -> f64 {
    value.and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn point_into(params: &mut BrowserInputParams, point: Point) {
    params.insert("x".into(), json_number(point.x));
    params.insert("y".into(), json_number(point.y));
}

fn mouse_params(kind: &str, point: Point) -> BrowserInputParams {
    let mut params = serde_json::Map::new();
    params.insert("type".into(), json!(kind));
    point_into(&mut params, point);
    params
}

/// `Error` code interning for the browser-input bridge: the browser error codes
/// are a closed set, so each maps back to its own static string.
pub fn static_error_code(code: &str) -> &'static str {
    match code {
        "SNAPSHOT_EXPIRED" => "SNAPSHOT_EXPIRED",
        "OUTPUT_LIMIT" => "OUTPUT_LIMIT",
        "BROWSER_USER_TAKEOVER" => "BROWSER_USER_TAKEOVER",
        "BROWSER_SUBAGENT_UNAVAILABLE" => "BROWSER_SUBAGENT_UNAVAILABLE",
        "INVALID_REQUEST" => "INVALID_REQUEST",
        "BROWSER_UNAVAILABLE" => "BROWSER_UNAVAILABLE",
        "TAB_NOT_FOUND" => "TAB_NOT_FOUND",
        "TAB_NOT_ACTIVE" => "TAB_NOT_ACTIVE",
        "NAVIGATION_FAILED" => "NAVIGATION_FAILED",
        "CANNOT_GO_BACK" => "CANNOT_GO_BACK",
        "CANNOT_GO_FORWARD" => "CANNOT_GO_FORWARD",
        "WAIT_TIMEOUT" => "WAIT_TIMEOUT",
        "OPERATION_ABORTED" => "OPERATION_ABORTED",
        "STALE_SNAPSHOT" => "STALE_SNAPSHOT",
        "COORDINATE_OUT_OF_BOUNDS" => "COORDINATE_OUT_OF_BOUNDS",
        "PAGE_NOT_READY" => "PAGE_NOT_READY",
        "LOCAL_FILE_PAGE" => "LOCAL_FILE_PAGE",
        "STALE_ELEMENT" => "STALE_ELEMENT",
        "ELEMENT_NOT_FOUND" => "ELEMENT_NOT_FOUND",
        "ELEMENT_NOT_INTERACTABLE" => "ELEMENT_NOT_INTERACTABLE",
        "UNSUPPORTED_ELEMENT" => "UNSUPPORTED_ELEMENT",
        "DIALOG_OPEN" => "DIALOG_OPEN",
        "DIALOG_NOT_FOUND" => "DIALOG_NOT_FOUND",
        "WAITING_FOR_USER" => "WAITING_FOR_USER",
        "ACTION_UNDETERMINED" => "ACTION_UNDETERMINED",
        "INTERNAL_ERROR" => "INTERNAL_ERROR",
        _ => "INTERNAL_ERROR",
    }
}

pub fn input_error_from_page(error: BrowserPageError) -> BrowserInputError {
    BrowserInputError::with_code(error.message, static_error_code(&error.code))
}

pub fn page_error_from_input(error: BrowserInputError) -> BrowserPageError {
    BrowserPageError::new(error.code, error.message)
}

// ---------------------------------------------------------------------------
// Visual snapshot store
// ---------------------------------------------------------------------------

fn visual_snapshots() -> &'static Mutex<Vec<VisualSnapshotRecord>> {
    static SNAPSHOTS: OnceLock<Mutex<Vec<VisualSnapshotRecord>>> = OnceLock::new();
    SNAPSHOTS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Keep the last 8 snapshots per tab, then at most 64 overall (oldest first).
pub fn prune_visual_snapshots(store: &mut Vec<VisualSnapshotRecord>, browser_id: &str) {
    let tab_snapshots: Vec<String> = store
        .iter()
        .filter(|record| record.browserId == browser_id)
        .map(|record| record.snapshotId.clone())
        .collect();
    if tab_snapshots.len() > 8 {
        let doomed = &tab_snapshots[..tab_snapshots.len() - 8];
        store.retain(|record| !doomed.contains(&record.snapshotId));
    }
    while store.len() > 64 {
        store.remove(0);
    }
}

// ---------------------------------------------------------------------------
// Page requirements
// ---------------------------------------------------------------------------

pub fn require_page(host: &mut dyn BrowserPageHost, browser_id: &str) -> Result<BrowserPageInfo, BrowserPageError> {
    let page = host
        .get_page(browser_id)
        .ok_or_else(|| BrowserPageError::new("PAGE_NOT_READY", "Browser page is not ready."))?;
    if page.localFile {
        return Err(BrowserPageError::new("LOCAL_FILE_PAGE", BROWSER_LOCAL_FILE_REFUSAL));
    }
    if page.bounds.width < 1.0 || page.bounds.height < 1.0 {
        return Err(BrowserPageError::new("PAGE_NOT_READY", "Browser page has no usable viewport."));
    }
    Ok(page)
}

// ---------------------------------------------------------------------------
// isolated
// ---------------------------------------------------------------------------

/// `isolated(webContents, code, timeoutMs)`: runs the code in the automation
/// world and fails with a PAGE_NOT_READY timeout error when it does not settle
/// in time. A late script result is discarded, like the losing side of the TS
/// race whose rejection is swallowed in the `finally`.
pub fn isolated(
    host: &mut dyn BrowserPageHost,
    page: &BrowserPageInfo,
    code: &str,
    timeout_ms: f64,
) -> Result<Value, BrowserPageError> {
    match host.execute_isolated(AUTOMATION_WORLD_ID, page, code, timeout_ms) {
        Ok(value) => Ok(value),
        Err(IsolatedFailure::Timeout) => {
            Err(BrowserPageError::new("PAGE_NOT_READY", SCRIPT_TIMEOUT_MESSAGE))
        }
        Err(IsolatedFailure::Rejected(error)) => Err(error),
    }
}

// ---------------------------------------------------------------------------
// readPagePosition
// ---------------------------------------------------------------------------

pub const PAGE_POSITION_CODE: &str = r#"(() => ({
      cssWidth: window.visualViewport?.width || innerWidth,
      cssHeight: window.visualViewport?.height || innerHeight,
      scrollX: Number.isFinite(window.scrollX) ? window.scrollX : 0,
      scrollY: Number.isFinite(window.scrollY) ? window.scrollY : 0,
      deviceScaleFactor: Number.isFinite(window.devicePixelRatio) && window.devicePixelRatio > 0
        ? window.devicePixelRatio
        : 1
    }))()"#;

/// `readPagePosition`'s post-processing: a non-object yields all zeros, a
/// positive finite device scale factor is kept and anything else becomes 1,
/// and each finite numeric field is kept while the rest fall back to 0.
pub fn sanitize_page_position(value: &Value) -> PagePosition {
    let Some(raw) = value.as_object() else {
        return PagePosition { scrollX: 0.0, scrollY: 0.0, deviceScaleFactor: 1.0, cssWidth: 0.0, cssHeight: 0.0 };
    };
    let finite = |key: &str| -> f64 {
        raw.get(key).and_then(Value::as_f64).filter(|number| number.is_finite()).unwrap_or(0.0)
    };
    let scale = raw
        .get("deviceScaleFactor")
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite() && *number > 0.0)
        .unwrap_or(1.0);
    PagePosition {
        cssWidth: finite("cssWidth"),
        cssHeight: finite("cssHeight"),
        scrollX: finite("scrollX"),
        scrollY: finite("scrollY"),
        deviceScaleFactor: scale,
    }
}

pub fn read_page_position(host: &mut dyn BrowserPageHost, page: &BrowserPageInfo) -> Result<PagePosition, BrowserPageError> {
    let value = isolated(host, page, PAGE_POSITION_CODE, BROWSER_PAGE_SCRIPT_TIMEOUT_MS)?;
    Ok(sanitize_page_position(&value))
}

// ---------------------------------------------------------------------------
// captureDeadline / beforeDeadline
// ---------------------------------------------------------------------------

pub fn aborted_error() -> BrowserPageError {
    BrowserPageError::new("OPERATION_ABORTED", ABORTED_MESSAGE)
}

pub fn capture_timeout_error() -> BrowserPageError {
    BrowserPageError::new("PAGE_NOT_READY", CAPTURE_TIMEOUT_MESSAGE)
}

/// The `expired` promise of `captureDeadline`: rejects with the capture
/// timeout after [`VISUAL_CAPTURE_TIMEOUT_MS`], or with the abort error as soon
/// as the signal aborts (immediately when it is already aborted). `dispose`
/// clears the timer and the abort listener.
///
/// Electron runs the timeout on the event loop; a synchronous host drives it
/// through [`CaptureDeadline::expire`] and the port re-checks
/// [`CaptureDeadline::reason`] after every awaited step, which is what the TS
/// `Promise.race` settles on.
pub struct CaptureDeadline {
    remove_abort: Option<Box<dyn Fn()>>,
    state: Rc<RefCell<CaptureDeadlineState>>,
}

#[derive(Default)]
struct CaptureDeadlineState {
    reason: Option<BrowserPageError>,
    disposed: bool,
    callbacks: Vec<Rc<dyn Fn()>>,
}

impl CaptureDeadline {
    pub fn new(signal: Option<&dyn BrowserWaitAbortSignal>) -> Self {
        let state = Rc::new(RefCell::new(CaptureDeadlineState::default()));
        let listener_state = state.clone();
        let abort: Rc<dyn Fn()> = Rc::new(move || {
            let callbacks = {
                let mut state = listener_state.borrow_mut();
                if state.reason.is_some() || state.disposed {
                    return;
                }
                state.reason = Some(aborted_error());
                std::mem::take(&mut state.callbacks)
            };
            for callback in callbacks {
                callback();
            }
        });
        let remove_abort = match signal {
            Some(signal) if signal.aborted() => {
                abort();
                None
            }
            Some(signal) => Some(signal.add_abort_listener(abort)),
            None => None,
        };
        Self { remove_abort, state }
    }

    /// Register the rejection callback; it fires immediately when the
    /// deadline already expired.
    pub fn on_expired(&self, callback: Rc<dyn Fn()>) {
        let expired = {
            let mut state = self.state.borrow_mut();
            if state.reason.is_some() {
                true
            } else {
                state.callbacks.push(callback.clone());
                false
            }
        };
        if expired {
            callback();
        }
    }

    /// Settle the deadline with the timeout reason (the timer callback).
    pub fn expire(&self) {
        let callbacks = {
            let mut state = self.state.borrow_mut();
            if state.reason.is_some() || state.disposed {
                return;
            }
            state.reason = Some(capture_timeout_error());
            std::mem::take(&mut state.callbacks)
        };
        for callback in callbacks {
            callback();
        }
    }

    pub fn reason(&self) -> Option<BrowserPageError> {
        self.state.borrow().reason.clone()
    }

    pub fn dispose(&mut self) {
        self.state.borrow_mut().disposed = true;
        if let Some(remove) = self.remove_abort.take() {
            remove();
        }
    }
}

/// `beforeDeadline(work, expired)`: the work result unless the deadline
/// settles first.
pub fn before_deadline<T>(work: Result<T, BrowserPageError>, expired: &CaptureDeadline) -> Result<T, BrowserPageError> {
    match expired.reason() {
        Some(reason) => Err(reason),
        None => work,
    }
}

// ---------------------------------------------------------------------------
// captureBrowserVisual
// ---------------------------------------------------------------------------

fn same_position(before: &PagePosition, after: &PagePosition) -> bool {
    after.scrollX == before.scrollX
        && after.scrollY == before.scrollY
        && after.cssWidth == before.cssWidth
        && after.cssHeight == before.cssHeight
        && after.deviceScaleFactor == before.deviceScaleFactor
}

fn same_page_identity(current: &BrowserPageInfo, page: &BrowserPageInfo) -> bool {
    current.webContentsId == page.webContentsId
        && current.generation == page.generation
        && current.committed
        && current.bounds.width == page.bounds.width
        && current.bounds.height == page.bounds.height
        && current.inputScale == page.inputScale
}

/// Interactive elements of the manager, snapshot id and owner page.
#[derive(Clone, Debug)]
pub struct VisualSnapshotOwner {
    pub record: VisualSnapshotRecord,
    pub page: BrowserPageInfo,
}

pub fn capture_browser_visual(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    signal: Option<&dyn BrowserWaitAbortSignal>,
    image_max_edge_px: f64,
) -> Result<BrowserVisualSnapshot, BrowserPageError> {
    if signal.map(|signal| signal.aborted()).unwrap_or(false) {
        return Err(aborted_error());
    }
    let initial = require_page(host, browser_id)?;
    if !initial.committed {
        return Err(BrowserPageError::new(
            "PAGE_NOT_READY",
            "Browser page is still navigating; capture again after it loads.",
        ));
    }
    let page = initial.clone();
    let mut deadline = CaptureDeadline::new(signal);
    let token = host.keep_page_rendering(&page);
    let captured = (|| -> Result<(PagePosition, String, PagePosition), BrowserPageError> {
        let position = before_deadline(read_page_position(host, &page), &deadline)?;
        // `connection.sendCommand` failures reject with a plain Error, which
        // browser-automation.ts reports as INTERNAL_ERROR.
        let screenshot = before_deadline(
            host.capture_screenshot(&page)
                .map_err(|message| BrowserPageError::new("INTERNAL_ERROR", message)),
            &deadline,
        )?;
        let after = before_deadline(read_page_position(host, &page), &deadline)?;
        Ok((position, screenshot, after))
    })();
    deadline.dispose();
    host.release_page_rendering(token);
    // The TS race can settle on the deadline while the work is still running;
    // the work result is discarded then, not awaited.
    if let Some(reason) = deadline.reason() {
        return Err(reason);
    }
    let (position, screenshot, after) = captured?;

    let original_data = match base64_decode(&screenshot) {
        Some(data) => data,
        None => return Err(BrowserPageError::new("INTERNAL_ERROR", "Screenshot was not valid base64.")),
    };
    let image = host.decode_image(&original_data);
    if !same_position(&position, &after) {
        return Err(BrowserPageError::new(
            "PAGE_NOT_READY",
            "Browser page moved while capturing the screenshot; capture again.",
        ));
    }
    let current = host.get_page(browser_id);
    let current_ok = match &current {
        None => false,
        Some(current) => same_page_identity(current, &page),
    };
    if !current_ok {
        return Err(BrowserPageError::new(
            "PAGE_NOT_READY",
            "Browser page changed while capturing the screenshot; capture again.",
        ));
    }
    if image.is_empty() {
        return Err(BrowserPageError::new("PAGE_NOT_READY", "Browser page produced an empty screenshot."));
    }
    let encoded = encode_browser_image(image, image_max_edge_px, DEFAULT_IMAGE_BYTE_BUDGET)
        .map_err(|error| BrowserPageError::new(error.code, error.message))?;
    let snapshot_id = format!("visual-{}", uuid_v4());
    let record = VisualSnapshotRecord {
        webContentsId: page.webContentsId,
        snapshotId: snapshot_id.clone(),
        browserId: browser_id.to_string(),
        generation: page.generation,
        imageWidth: encoded.width as f64,
        imageHeight: encoded.height as f64,
        viewportWidth: page.bounds.width,
        viewportHeight: page.bounds.height,
        cssWidth: position.cssWidth,
        cssHeight: position.cssHeight,
    };
    {
        let mut store = visual_snapshots().lock().unwrap();
        if let Some(existing) = store.iter_mut().find(|item| item.snapshotId == snapshot_id) {
            *existing = record.clone();
        } else {
            store.push(record.clone());
        }
        prune_visual_snapshots(&mut store, browser_id);
    }
    let crop_available = retain_browser_screenshot(
        browser_id,
        page.webContentsId,
        &snapshot_id,
        original_data,
        encoded.width as f64,
        encoded.height as f64,
        host.now_ms(),
    );
    Ok(BrowserVisualSnapshot {
        snapshotId: snapshot_id,
        mimeType: Value::String("image/png".into()),
        cropAvailable: crop_available,
        data: base64_encode(&encoded.data),
        width: encoded.width as f64,
        height: encoded.height as f64,
        deviceScaleFactor: position.deviceScaleFactor,
        viewport: json!({ "width": page.bounds.width, "height": page.bounds.height }),
    })
}

/// Standard base64 decoding (padding optional, whitespace ignored); `None`
/// when a character is invalid or the length is impossible.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes: Vec<u8> = text.bytes().filter(|byte| !byte.is_ascii_whitespace()).collect();
    while bytes.last() == Some(&b'=') {
        bytes.pop();
    }
    if bytes.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3 + 2);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for byte in bytes {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// requireVisualSnapshot
// ---------------------------------------------------------------------------

pub fn require_visual_snapshot(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    snapshot_id: &str,
) -> Result<VisualSnapshotOwner, BrowserPageError> {
    let page = require_page(host, browser_id)?;
    let record = visual_snapshots()
        .lock()
        .unwrap()
        .iter()
        .find(|record| record.snapshotId == snapshot_id)
        .cloned();
    let record = match record {
        Some(record)
            if record.browserId == browser_id
                && record.webContentsId == page.webContentsId
                && record.generation == page.generation =>
        {
            record
        }
        _ => {
            return Err(BrowserPageError::new(
                "STALE_SNAPSHOT",
                "Snapshot is unavailable or belongs to a different document; capture a new screenshot.",
            ))
        }
    };
    Ok(VisualSnapshotOwner { record, page })
}

// ---------------------------------------------------------------------------
// imagePointToViewport
// ---------------------------------------------------------------------------

/// The CSS width used to map image pixels back to the viewport.
pub fn snapshot_css_width(record: &VisualSnapshotRecord) -> f64 {
    if record.cssWidth != 0.0 { record.cssWidth } else { record.viewportWidth }
}

pub fn snapshot_css_height(record: &VisualSnapshotRecord) -> f64 {
    if record.cssHeight != 0.0 { record.cssHeight } else { record.viewportHeight }
}

/// Image width per CSS pixel on each axis.
pub fn snapshot_scale(record: &VisualSnapshotRecord) -> Point {
    Point {
        x: record.imageWidth / snapshot_css_width(record),
        y: record.imageHeight / snapshot_css_height(record),
    }
}

pub fn image_point_to_viewport(record: &VisualSnapshotRecord, x: f64, y: f64) -> Result<Point, BrowserPageError> {
    if x < 0.0 || y < 0.0 || x >= record.imageWidth || y >= record.imageHeight {
        return Err(BrowserPageError::new("COORDINATE_OUT_OF_BOUNDS", "The coordinate is outside the visual snapshot."));
    }
    Ok(Point {
        x: (x / record.imageWidth) * snapshot_css_width(record),
        y: (y / record.imageHeight) * snapshot_css_height(record),
    })
}

// ---------------------------------------------------------------------------
// sendClick / captureRenderedReceipt / pauseBrowserInput
// ---------------------------------------------------------------------------

pub fn click_params(point: Point, button: &str, click_count: u32, released: bool) -> BrowserInputParams {
    let mut params = serde_json::Map::new();
    params.insert("type".into(), json!(if released { "mouseReleased" } else { "mousePressed" }));
    point_into(&mut params, point);
    params.insert("button".into(), json!(button));
    params.insert("clickCount".into(), json!(click_count));
    params
}

/// Press then release, once per click count, on the wrapped send.
/// `try { send(pressed) } finally { send(released) }`: the press failure is
/// kept when the release succeeds, and the release failure wins when both
/// fail (a throw inside `finally` replaces the original error).
pub fn send_click(
    send: &mut dyn FnMut(&str, Option<&BrowserInputParams>) -> Result<Value, BrowserInputError>,
    point: Point,
    button: &str,
    click_count: u32,
) -> Result<(), BrowserInputError> {
    for count in 1..=click_count {
        let pressed = send("Input.dispatchMouseEvent", Some(&click_params(point, button, count, false)));
        let released = send("Input.dispatchMouseEvent", Some(&click_params(point, button, count, true)));
        if let Err(error) = released {
            return Err(error);
        }
        if let Err(error) = pressed {
            return Err(error);
        }
    }
    Ok(())
}

/// `captureRenderedReceipt(webContents, frameCode)`: keeps the page rendering
/// while capturing a visual receipt and always releases the rendering lease.
pub fn capture_rendered_receipt(
    host: &mut dyn BrowserPageHost,
    page: &BrowserPageInfo,
    frame_code: &str,
) {
    let release = host.keep_page_rendering(page);
    host.capture_receipt(page, frame_code);
    host.release_page_rendering(release);
}

pub fn pause_browser_input(
    host: &mut dyn BrowserPageHost,
    ms: f64,
    signal: Option<&dyn BrowserWaitAbortSignal>,
) -> Result<(), BrowserPageError> {
    match host.delay(ms, signal) {
        Ok(()) => Ok(()),
        Err(error) => {
            if signal.map(|signal| signal.aborted()).unwrap_or(false) {
                Err(aborted_error())
            } else {
                Err(error)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Drag-path planning
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragPathPlan {
    /// Requested moves per segment (`wanted`).
    pub wanted: Vec<u64>,
    /// Budgeted moves per segment (`steps`).
    pub steps: Vec<u64>,
    pub total: u64,
    /// `moves`: the sum of `steps`.
    pub moves: u64,
    pub duration: f64,
}

/// `dragPathBrowserVisual`'s step budgeting: each segment gets at least one
/// move, segments longer than [`DRAG_PATH_STEP_PX`] get one per step, and when
/// the total exceeds [`DRAG_PATH_MAX_MOVES`] every segment is scaled into the
/// budget while keeping its first move.
pub fn plan_drag_path(points: &[Point], duration_ms: Option<f64>) -> DragPathPlan {
    let lengths: Vec<f64> = points
        .windows(2)
        .map(|pair| (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y))
        .collect();
    let wanted: Vec<u64> = lengths
        .iter()
        .map(|length| 1.max((length / DRAG_PATH_STEP_PX).ceil() as u64))
        .collect();
    let total: u64 = wanted.iter().sum();
    // Floating-point arithmetic like the TS: with `extra` 0 the scaled count is
    // NaN, which saturates to 0 moves (the JS loop never runs).
    let extra = total as f64 - wanted.len() as f64;
    let budget = (DRAG_PATH_MAX_MOVES as f64 - wanted.len() as f64).max(0.0);
    let steps: Vec<u64> = if total <= DRAG_PATH_MAX_MOVES {
        wanted.clone()
    } else {
        wanted
            .iter()
            .map(|count| (1.0 + ((*count as f64 - 1.0) * budget / extra).floor()) as u64)
            .collect()
    };
    let moves: u64 = steps.iter().sum();
    let duration = duration_ms.unwrap_or(DRAG_PATH_DEFAULT_MAX_MS.min(moves as f64 * DRAG_PATH_MS_PER_MOVE));
    DragPathPlan { wanted, steps, total, moves, duration }
}

/// The interpolated point at `step` of `count` for the segment `from → to`;
/// `step` counts from 1, the last move landing exactly on `to`.
pub fn drag_segment_point(from: Point, to: Point, step: u64, count: u64) -> Point {
    let ratio = step as f64 / count as f64;
    Point { x: from.x + (to.x - from.x) * ratio, y: from.y + (to.y - from.y) * ratio }
}

/// `Math.round` for the pacing wait.
pub fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

// ---------------------------------------------------------------------------
// typeBrowserVisual / pressBrowserVisual text plans
// ---------------------------------------------------------------------------

/// What `typeBrowserVisual` does with the text, after the select-all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeTextPlan {
    Backspace,
    Insert,
    Nothing,
}

pub fn plan_type_text(text: &str, replace: bool) -> TypeTextPlan {
    if text.is_empty() && replace {
        TypeTextPlan::Backspace
    } else if !text.is_empty() {
        TypeTextPlan::Insert
    } else {
        TypeTextPlan::Nothing
    }
}

// ---------------------------------------------------------------------------
// Receipt frame code
// ---------------------------------------------------------------------------

pub const RECEIPT_FRAME_CODE_HEAD: &str = r#"(() => {
    const request = "#;

pub const RECEIPT_FRAME_BODY_MARKER: &str = "__KIMI_BROWSER_ELEMENT_SEMANTICS__";

pub const RECEIPT_FRAME_CODE_BODY: &str = r#";
    const { isSensitive } = __KIMI_BROWSER_ELEMENT_SEMANTICS__;
    let element = request.target ? [globalThis.__kimiBrowserElementState, globalThis.__kimiBrowserElementState?.probe].find(entry => entry?.snapshotId === request.target.snapshotId)?.elements?.get(request.target.ref) : null;
    if (!element?.isConnected) element = null;
    if (!element && request.mode === 'keyboard') {
      element = document.activeElement;
      while (element?.shadowRoot?.activeElement) element = element.shadowRoot.activeElement;
      if (element === document.body || element === document.documentElement) element = null;
    }
    if (element && isSensitive(element)) return null;
    const visual = globalThis.visualViewport, scale = visual?.scale || 1;
    const offsetX = visual?.offsetLeft || 0, offsetY = visual?.offsetTop || 0;
    const viewWidth = (visual?.width || innerWidth) * scale, viewHeight = (visual?.height || innerHeight) * scale;
    const rect = element ? element.getBoundingClientRect() : null;
    const box = rect && rect.width > 0 && rect.height > 0
      ? { x: (rect.x - offsetX) * scale, y: (rect.y - offsetY) * scale, width: rect.width * scale, height: rect.height * scale }
      : null;
    const point = request.point
      ? (request.target
        ? { x: (request.point.x - offsetX) * scale, y: (request.point.y - offsetY) * scale }
        : { x: request.point.x * scale, y: request.point.y * scale })
      : undefined;
    const center = point ?? (box ? { x: box.x + box.width / 2, y: box.y + box.height / 2 } : null);
    if (!center || !(viewWidth > 0) || !(viewHeight > 0)) return null;
    const width = Math.min(480, viewWidth), height = Math.min(300, viewHeight);
    const crop = {
      x: Math.min(Math.max(0, center.x - width / 2), viewWidth - width),
      y: Math.min(Math.max(0, center.y - height / 2), viewHeight - height),
      width, height,
    };
    const region = { x: crop.x / scale + offsetX, y: crop.y / scale + offsetY, width: crop.width / scale, height: crop.height / scale };
    let scanned = 0;
    const shown = (node, view) => {
      const box = node.getBoundingClientRect();
      const left = Math.max(box.left + view.x, view.left, region.x), right = Math.min(box.right + view.x, view.right, region.x + region.width);
      const top = Math.max(box.top + view.y, view.top, region.y), bottom = Math.min(box.bottom + view.y, view.bottom, region.y + region.height);
      return box.width > 0 && box.height > 0 && left < right && top < bottom ? box : null;
    };
    const inside = (node, box, view) => {
      let content = null;
      try { content = node.contentDocument; } catch {}
      if (!content || !(Math.abs(box.width - node.offsetWidth) <= 1 && Math.abs(box.height - node.offsetHeight) <= 1)) return null;
      const style = getComputedStyle(node), padding = side => parseFloat(style['padding' + side]) || 0;
      const x = box.left + view.x + node.clientLeft + padding('Left'), y = box.top + view.y + node.clientTop + padding('Top');
      const right = x + node.clientWidth - padding('Left') - padding('Right'), bottom = y + node.clientHeight - padding('Top') - padding('Bottom');
      if (![x, y, right, bottom].every(Number.isFinite)) return null;
      return { content, view: { x, y, left: Math.max(view.left, x), top: Math.max(view.top, y), right: Math.min(view.right, right), bottom: Math.min(view.bottom, bottom) } };
    };
    const exposes = (root, view) => {
      for (const node of root.querySelectorAll('*')) {
        if (++scanned > 30000) return true;
        if ((node.matches('input, textarea') ? node.value : node.hasAttribute('autocomplete')) && isSensitive(node) && shown(node, view)) return true;
        if (node.shadowRoot && exposes(node.shadowRoot, view)) return true;
        if (!node.matches('iframe, frame, object, embed')) continue;
        const box = shown(node, view);
        if (!box || box.width <= 1 || box.height <= 1 || ['hidden', 'collapse'].includes(getComputedStyle(node).visibility)) continue;
        const frame = inside(node, box, view);
        if (!frame || exposes(frame.content, frame.view)) return true;
      }
      return false;
    };
    if (exposes(document, { x: 0, y: 0, left: 0, top: 0, right: innerWidth, bottom: innerHeight })) return null;
    return { viewport: { width: viewWidth, height: viewHeight }, crop, point, box };
  })()"#;

/// Request-independent probe geometry of `receiptFrameCode`: the crop is
/// clamped inside the viewport and centered on the point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReceiptCrop {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn receipt_crop(center: Point, view_width: f64, view_height: f64) -> Option<ReceiptCrop> {
    if !(view_width > 0.0) || !(view_height > 0.0) {
        return None;
    }
    let width = RECEIPT_CROP_WIDTH.min(view_width);
    let height = RECEIPT_CROP_HEIGHT.min(view_height);
    Some(ReceiptCrop {
        x: (center.x - width / 2.0).max(0.0).min(view_width - width),
        y: (center.y - height / 2.0).max(0.0).min(view_height - height),
        width,
        height,
    })
}

pub fn receipt_frame_code(request: &ReceiptFrameRequest) -> String {
    format!(
        "{head}{request}{body}",
        head = RECEIPT_FRAME_CODE_HEAD,
        request = serde_json::to_string(&request.to_value()).unwrap_or_else(|_| "{}".into()),
        body = RECEIPT_FRAME_CODE_BODY.replace(RECEIPT_FRAME_BODY_MARKER, &browser_element_semantics_call()),
    )
}

// ---------------------------------------------------------------------------
// Element presentation code
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElementPresentation {
    pub label: String,
    pub rect: BrowserElementBounds,
}

/// `elementPresentationCode`'s label choice: the first non-blank text of
/// aria-label, the first label's inner text, the button value, placeholder,
/// alt, title, and (non-field elements only) inner text.
pub fn element_presentation_label(
    aria_label: Option<&str>,
    first_label_text: Option<&str>,
    button_value: &str,
    is_button: bool,
    placeholder: Option<&str>,
    alt: Option<&str>,
    title: Option<&str>,
    field: bool,
    inner_text: &str,
) -> String {
    let candidates: Vec<&str> = vec![
        aria_label.unwrap_or(""),
        first_label_text.unwrap_or(""),
        if is_button { button_value } else { "" },
        placeholder.unwrap_or(""),
        alt.unwrap_or(""),
        title.unwrap_or(""),
        if field { "" } else { inner_text },
    ];
    let label = candidates
        .into_iter()
        .find(|text| !text.trim().is_empty())
        .unwrap_or("");
    collapse_whitespace(label).trim().chars().take(80).collect()
}

pub fn element_presentation_code(target: &ElementRef) -> String {
    format!(
        r#"(() => {{
    const target = {target};
    const element = {entries}.find(entry => entry?.snapshotId === target.snapshotId)?.elements?.get(target.ref);
    if (!element || !element.isConnected) return null;
    const box = element.getBoundingClientRect(), viewport = globalThis.visualViewport, scale = viewport?.scale || 1;
    if (!(box.width > 0) || !(box.height > 0)) return null;
    const role = (element.getAttribute?.('role') || '').toLowerCase();
    const field = element.isContentEditable === true || ['INPUT', 'TEXTAREA', 'SELECT'].includes(element.tagName)
      || ['textbox', 'searchbox', 'combobox', 'spinbutton'].includes(role)
      || Boolean(element.querySelector?.('input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"], [role="searchbox"], [role="combobox"], [role="spinbutton"]'));
    const button = element.tagName === 'INPUT' && ['button', 'submit', 'reset'].includes(element.type);
    const label = [
      element.getAttribute?.('aria-label'), element.labels?.[0]?.innerText, button ? element.value : '',
      element.getAttribute?.('placeholder'), element.getAttribute?.('alt'), element.getAttribute?.('title'), field ? '' : element.innerText,
    ].find(text => typeof text === 'string' && text.trim() !== '') ?? '';
    return {{
      label: label.replace(/\\s+/g, ' ').trim().slice(0, 80),
      rect: {{ x: (box.x - (viewport?.offsetLeft || 0)) * scale, y: (box.y - (viewport?.offsetTop || 0)) * scale, width: box.width * scale, height: box.height * scale }},
    }};
  }})()"#,
        target = serde_json::to_string(&target.to_value()).unwrap_or_else(|_| "{}".into()),
        entries = ELEMENT_STATE_ENTRIES,
    )
}

/// `\s+` collapsed to one space (JavaScript's `\s` set).
pub fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() || ch == '\u{feff}' {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else {
            out.push(ch);
            in_space = false;
        }
    }
    out
}

/// The `BrowserActivityTarget | null` mapping applied to an
/// `elementPresentationCode` result.
pub fn activity_target_from_presentation(shown: &Value) -> Option<BrowserActivityTarget> {
    let label = shown.get("label")?.as_str()?;
    let rect = shown.get("rect")?;
    let field = |key: &str| rect.get(key).and_then(Value::as_f64).filter(|value| value.is_finite());
    Some(BrowserActivityTarget {
        label: label.to_string(),
        rect: BrowserElementBounds {
            x: field("x")?,
            y: field("y")?,
            width: field("width")?,
            height: field("height")?,
        },
    })
}

// ---------------------------------------------------------------------------
// Element command code
// ---------------------------------------------------------------------------

pub const ELEMENT_COMMAND_BODY: &str = r#"
    const expired = () => deadline !== null && Date.now() > deadline;
    const abandoned = { ok: false, code: 'ACTION_UNDETERMINED', message: 'The action was abandoned after the page did not respond in time.' };
"#;

/// `elementCommandCode`: request and deadline embedded, phase switch and
/// guard logic chosen at build time.
pub fn element_command_code(request: &Value, phase: &str, input: Option<&Value>, deadline: Option<f64>) -> String {
    element_command_code_multi(request, deadline, &[PhaseInsertion { phase, input }])
}

/// One `elementCommandCode` insertion point: the interpolated value plus the
/// phase whose condition decides whether it is active.
#[derive(Clone, Copy, Debug)]
pub struct PhaseInsertion<'a> {
    pub phase: &'a str,
    pub input: Option<&'a Value>,
}

/// `elementCommandCode` with each phase check interpolated independently, as
/// the TS template does when one script carries several phase values.
pub fn element_command_code_multi(request: &Value, deadline: Option<f64>, insertions: &[PhaseInsertion<'_>]) -> String {
    let deadline = match deadline {
        Some(value) => json_number(value),
        None => Value::Null,
    };
    let has = |phase: &str| insertions.iter().any(|insertion| insertion.phase == phase);
    let input_template = insertions
        .iter()
        .find(|insertion| insertion.phase == "guard")
        .and_then(|insertion| insertion.input)
        .map(|value| match value.as_str() {
            Some(literal) => serde_json::to_string(literal).unwrap_or_else(|_| "undefined".into()),
            None => serde_json::to_string(value).unwrap_or_else(|_| "undefined".into()),
        })
        .unwrap_or_else(|| "undefined".into());
    let semantics = browser_element_semantics_call();
    format!(
        r#"(() => {{
    const request = {request};
    const deadline = {deadline};
{body}    const elements = {entries}.find(entry => entry?.snapshotId === request.snapshotId)?.elements;
    if (!elements) {{
      return {{ ok: false, code: 'STALE_ELEMENT', message: 'The element snapshot is stale.' }};
    }}
    const element = elements.get(request.ref);
    if (!element || !element.isConnected) {{
      return {{ ok: false, code: 'STALE_ELEMENT', message: 'The element is no longer connected.' }};
    }}
    if ({phase_verify}) {{
      return element.checked === request.checked
        ? {{ ok: true }}
        : {{ ok: false, code: 'ELEMENT_NOT_INTERACTABLE', message: 'The control did not reach the requested checked state.' }};
    }}
    if ({phase_change}) {{
      if (expired()) return abandoned;
      element.dispatchEvent(new Event('change', {{ bubbles: true, composed: true }}));
      const selected = element.options?.[element.selectedIndex];
      const kept = request.value !== undefined ? selected?.value === request.value
        : request.label !== undefined ? selected?.label === request.label || selected?.text === request.label
        : element.selectedIndex === request.index;
      return kept ? {{ ok: true }} : {{ ok: false, code: 'ELEMENT_NOT_INTERACTABLE', message: 'The page changed the selection back after the option was selected.' }};
    }}
    if ('disabled' in element && (element.disabled || element.matches(':disabled'))) {{
      return {{ ok: false, code: 'ELEMENT_NOT_INTERACTABLE', message: 'The element is disabled.' }};
    }}
    const belongsToTarget = (node) => {{
      while (node) {{
        if (node === element) return true;
        node = node.parentElement || node.getRootNode()?.host;
      }}
      return false;
    }};
    if ({phase_guard}) {{
      const input = {input_template};
      if (input === 'keyboard') {{
        let active = document.activeElement;
        while (active?.shadowRoot?.activeElement) active = active.shadowRoot.activeElement;
        const textOperation = request.operation === 'page.element.fill' || request.operation === 'page.element.type_text';
        if (active !== element || (textOperation && element.readOnly)) {{
          return {{ ok: false, code: 'ELEMENT_NOT_INTERACTABLE', message: 'The original element no longer has editable focus.' }};
        }}
      }} else {{
        let hit = document.elementFromPoint(input.x, input.y);
        while (hit?.shadowRoot) {{
          const inner = hit.shadowRoot.elementFromPoint(input.x, input.y);
          if (!inner || inner === hit) break;
          hit = inner;
        }}
        if (!belongsToTarget(hit)) return {{ ok: false, code: 'ELEMENT_NOT_INTERACTABLE', message: 'The pointer no longer reaches the original element.' }};
      }}
      return {{ ok: true }};
    }}
    const hitAt = (x, y) => {{
      let hit = document.elementFromPoint(x, y);
      while (hit?.shadowRoot) {{
        const inner = hit.shadowRoot.elementFromPoint(x, y);
        if (!inner || inner === hit) break;
        hit = inner;
      }}
      return hit;
    }};
    const describeOccluder = (node) => {{
      try {{
        if (!node || typeof node.tagName !== 'string') return null;
        const {{ isSensitive, roleOf, nameOf }} = {semantics};
        const quote = (value, limit) => {{
          const text = String(value).replace(/\\s+/g, ' ').trim();
          return JSON.stringify(text.length > limit ? text.slice(0, limit - 1) + '\\u2026' : text);
        }};
        const parts = [node.tagName.toLowerCase()];
        const id = node.getAttribute('id');
        if (id) parts.push('id=' + quote(id, 40));
        const className = node.getAttribute('class');
        if (className && className.trim()) parts.push('class=' + quote(className.trim().split(/\\s+/).slice(0, 3).join(' '), 60));
        const role = roleOf(node);
        if (role && role !== 'generic') parts.push('role=' + quote(role, 30));
        const fieldLike = /^(input|textarea|select)$/i.test(node.tagName) || node.isContentEditable;
        const name = isSensitive(node) ? '' : fieldLike ? (node.getAttribute('aria-label') || node.getAttribute('title') || '') : nameOf(node);
        const label = '<' + parts.join(' ') + '>';
        return name && name.trim() ? label + ' ' + quote(name, 40) : label;
      }} catch {{
        return null;
      }}
    }};
    const interactionPoint = () => {{
      element.scrollIntoView({{ block: 'center', inline: 'center', behavior: 'instant' }});
      const rect = element.getBoundingClientRect();
      const left = Math.max(0, rect.left), right = Math.min(innerWidth, rect.right);
      const top = Math.max(0, rect.top), bottom = Math.min(innerHeight, rect.bottom);
      if (right <= left || bottom <= top) return {{ point: null, visible: false }};
      const fractions = [[0.5, 0.5], [0.5, 0.15], [0.5, 0.85], [0.15, 0.5], [0.85, 0.5], [0.15, 0.15], [0.85, 0.15], [0.15, 0.85], [0.85, 0.85]];
      let occluder = null;
      for (const [fx, fy] of fractions) {{
        const point = {{ x: left + (right - left) * fx, y: top + (bottom - top) * fy }};
        const hit = hitAt(point.x, point.y);
        if (belongsToTarget(hit)) return {{ point, visible: true }};
        if (!occluder && hit) occluder = hit;
      }}
      return {{ point: null, visible: true, occluder }};
    }};
    const focusTarget = () => {{
      if (typeof element.focus !== 'function') return false;
      element.focus({{ preventScroll: true }});
      let active = document.activeElement;
      while (active?.shadowRoot?.activeElement) active = active.shadowRoot.activeElement;
      return active === element;
    }};
    const notInteractable = (message) => ({{ ok: false, changed: true, code: 'ELEMENT_NOT_INTERACTABLE', message }});
    const reach = request.operation === 'page.element.scroll_into_view' ? null : interactionPoint();
    const point = reach?.point ?? null;
    if (reach && point === null) {{
      const covering = reach.visible ? describeOccluder(reach.occluder) : null;
      return notInteractable(covering ? 'The element is covered by ' + covering + ' at its visible bounds.' : 'The element cannot be reached at its visible bounds.');
    }}
    switch (request.operation) {{
      case 'page.element.click':
      case 'page.element.hover': {{
        return {{ ok: true, point }};
      }}
      case 'page.element.fill':
      case 'page.element.type_text': {{
        const textInputTypes = new Set(['text', 'search', 'url', 'tel', 'email', 'password', 'number']);
        const editable = (element instanceof HTMLInputElement && textInputTypes.has(element.type)) || element instanceof HTMLTextAreaElement || element.isContentEditable;
        if (!editable) return {{ ok: false, code: 'UNSUPPORTED_ELEMENT', message: 'The element does not accept text.' }};
        if (element.readOnly || !focusTarget()) return notInteractable('The element cannot receive text input.');
        return {{ ok: true }};
      }}
      case 'page.element.press_key':
        return focusTarget() ? {{ ok: true }} : notInteractable('The element could not receive keyboard focus.');
      case 'page.element.select_option': {{
        if (!(element instanceof HTMLSelectElement)) return {{ ok: false, code: 'UNSUPPORTED_ELEMENT', message: 'The element is not a select.' }};
        let option;
        if (request.value !== undefined) option = Array.from(element.options).find((item) => item.value === request.value);
        else if (request.label !== undefined) option = Array.from(element.options).find((item) => item.label === request.label || item.text === request.label);
        else option = element.options.item(request.index);
        if (!option) return {{ ok: false, code: 'ELEMENT_NOT_FOUND', message: 'The select option was not found.' }};
        if (option.disabled || option.closest('optgroup')?.disabled) return notInteractable('The select option is disabled.');
        if (expired()) return abandoned;
        element.selectedIndex = option.index;
        element.dispatchEvent(new Event('input', {{ bubbles: true, composed: true }}));
        return element.options[element.selectedIndex] === option ? {{ ok: true }} : notInteractable('The select option could not be selected.');
      }}
      case 'page.element.set_checked':
        if (!(element instanceof HTMLInputElement) || (element.type !== 'checkbox' && element.type !== 'radio')) {{
          return {{ ok: false, code: 'UNSUPPORTED_ELEMENT', message: 'The element is not checkable.' }};
        }}
        return {{ ok: true, point, needsClick: element.checked !== request.checked }};
      case 'page.element.scroll_into_view':
        element.scrollIntoView({{ block: 'center', inline: 'center', behavior: 'instant' }});
        return {{ ok: true }};
      default:
        return {{ ok: false, code: 'INVALID_REQUEST', message: 'Unknown element operation.' }};
    }}
  }})()"#,
        request = serde_json::to_string(request).unwrap_or_else(|_| "null".into()),
        deadline = deadline,
        body = ELEMENT_COMMAND_BODY,
        entries = ELEMENT_STATE_ENTRIES,
        phase_verify = json!(has("verify")),
        phase_change = json!(has("change")),
        phase_guard = json!(has("guard")),
        // The caller interpolates the guard input into its own template, so
        // it arrives already serialized; a literal is quoted like JSON.
        input_template = input_template,
    )
}

/// `ElementCommandResult` decoded from the script's JSON result; a non-object
/// result is treated as a failed command without a code.
pub fn element_command_result(value: &Value) -> ElementCommandResult {
    let Some(object) = value.as_object() else {
        return ElementCommandResult { ok: js_truthy(Some(value)), ..Default::default() };
    };
    let point = object.get("point").and_then(|point| {
        Some(Point {
            x: point.get("x").and_then(Value::as_f64)?,
            y: point.get("y").and_then(Value::as_f64)?,
        })
    });
    ElementCommandResult {
        ok: object.get("ok").and_then(Value::as_bool).unwrap_or(false),
        code: object.get("code").and_then(Value::as_str).map(str::to_string),
        message: object.get("message").and_then(Value::as_str).map(str::to_string),
        point,
        changed: object.get("changed").and_then(Value::as_bool),
        needsClick: object.get("needsClick").and_then(Value::as_bool),
    }
}

// ---------------------------------------------------------------------------
// Generated scripts
// ---------------------------------------------------------------------------

/// `visualTargetProbeCode` with the element-state expression and the
/// serialized request substituted exactly like the TS template.
pub fn visual_target_probe_code(
    snapshot_id: &str,
    point: Point,
    radius: f64,
    scale: Point,
    guard_ref: Option<&str>,
) -> String {
    let request = json!({
        "snapshotId": snapshot_id,
        "point": { "x": json_number(point.x), "y": json_number(point.y) },
        "radius": json_number(radius),
        "scale": { "x": json_number(scale.x), "y": json_number(scale.y) },
    });
    let mut request = request;
    if let Some(guard_ref) = guard_ref {
        request.as_object_mut().unwrap().insert("guardRef".into(), json!(guard_ref));
    }
    format!(
        r#"(() => {{
    const request = {request};
    const parent = node => node.parentElement || node.getRootNode()?.host;
    const disabled = node => {{
      for (let current = node; current; current = parent(current)) {{
        if (current.matches(':disabled,[inert],[aria-disabled="true"]')) return true;
      }}
      return false;
    }};
    const visible = node => {{
      for (let current = node; current; current = parent(current)) {{
        const style = getComputedStyle(current);
        if (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse' || Number(style.opacity) === 0) return false;
      }}
      return true;
    }};
    const evidence = node => {{
      if (!node || /^(CANVAS|IFRAME|EMBED|OBJECT|BODY|HTML)$/.test(node.tagName)) return 'none';
      if (node.matches('button,a[href],input:not([type="hidden"]),select,textarea,summary,[contenteditable="true"],[contenteditable=""]')) return 'native';
      if (node.matches('[role="button"],[role="link"],[role="checkbox"],[role="radio"],[role="switch"],[role="tab"],[role="menuitem"],[role="option"],[role="combobox"]')) return 'role';
      if (node.hasAttribute('onclick')) return 'handler';
      return getComputedStyle(node).cursor === 'pointer' ? 'pointer' : 'none';
    }};
    const deepHit = (x, y) => {{
      let node = document.elementFromPoint(x, y);
      while (node?.shadowRoot) {{
        const inner = node.shadowRoot.elementFromPoint(x, y);
        if (!inner || inner === node) break;
        node = inner;
      }}
      return node;
    }};
    const belongs = (node, target) => {{
      for (let current = node; current; current = parent(current)) if (current === target) return true;
      return false;
    }};
    const hit = deepHit(request.point.x, request.point.y);
    if (request.guardRef) {{
      const state = globalThis.__kimiBrowserElementState;
      const target = {entries}.find(entry => entry?.snapshotId === request.snapshotId)?.elements.get(request.guardRef);
      const interactive = Boolean(target?.isConnected && visible(target) && !disabled(target) && evidence(target) !== 'none' && belongs(hit, target));
      if (interactive && state?.probe?.snapshotId === request.snapshotId) globalThis.__kimiBrowserElementState = state.probe;
      return interactive;
    }}
    const owner = node => {{
      let pointer = null;
      for (let current = node; current; current = parent(current)) {{
        const hint = evidence(current);
        if (hint !== 'none' && hint !== 'pointer') return current;
        if (hint === 'pointer' && !pointer) pointer = current;
      }}
      return pointer;
    }};
    const target = hit && visible(hit) && !disabled(hit) && !/^(CANVAS|IFRAME|EMBED|OBJECT)$/.test(hit.tagName) ? owner(hit) : null;
    const candidates = [];
    const seen = new Set();
    const add = node => {{
      if (seen.has(node) || !visible(node)) return;
      seen.add(node);
      const rect = node.getBoundingClientRect();
      const style = getComputedStyle(node);
      if (!rect.width || !rect.height || style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse' || Number(style.opacity) === 0) return;
      const dx = Math.max(rect.left - request.point.x, 0, request.point.x - rect.right) * request.scale.x;
      const dy = Math.max(rect.top - request.point.y, 0, request.point.y - rect.bottom) * request.scale.y;
      const distance = Math.hypot(dx, dy);
      if (distance > request.radius) return;
      const hint = evidence(node);
      const isDisabled = disabled(node);
      const clickable = hint !== 'none' && !isDisabled;
      if (clickable && hint === 'pointer' && owner(node) !== node) return;
      if (!clickable && hint === 'none' && node !== hit && node.children.length > 0) return;
      const cx = Math.max(0, Math.min(innerWidth - 1, (rect.left + rect.right) / 2));
      const cy = Math.max(0, Math.min(innerHeight - 1, (rect.top + rect.bottom) / 2));
      if (node !== target && !belongs(deepHit(cx, cy), node)) return;
      const role = (node.getAttribute('role') || (node.tagName === 'BUTTON' ? 'button' : node.tagName === 'A' ? 'link' : 'generic')).slice(0, 80);
      const name = node.getAttribute('aria-label') || node.getAttribute('title') || node.getAttribute('alt') || node.getAttribute('placeholder') || (/^(INPUT|TEXTAREA|SELECT)$/.test(node.tagName) ? '' : node.textContent || '');
      candidates.push({{ node, distance, data: {{
        tagName: node.tagName.toLowerCase(), role, name: name.slice(0, 1024).replace(/\\s+/g, ' ').trim().slice(0, 160),
        ...(node.id ? {{ id: node.id.slice(0, 128) }} : {{}}), classes: [...node.classList].slice(0, 12).map(value => value.slice(0, 128)),
        clickable, disabled: isDisabled, evidence: hint,
        bounds: {{ x: rect.x * request.scale.x, y: rect.y * request.scale.y, width: rect.width * request.scale.x, height: rect.height * request.scale.y }},
      }} }});
    }};
    if (target) add(target);
    if (hit) add(hit);
    let scanned = 0;
    let truncated = false;
    const visit = root => {{
      for (const node of root.querySelectorAll('*')) {{
        if (++scanned > 10000) {{ truncated = true; return; }}
        add(node);
        if (node.shadowRoot) visit(node.shadowRoot);
        if (truncated) return;
      }}
    }};
    if (!candidates.some(item => item.node === target)) visit(document);
    candidates.sort((a, b) => Number(b.node === target) - Number(a.node === target) || Number(b.data.clickable) - Number(a.data.clickable) || a.distance - b.distance);
    if (candidates.length > 24) truncated = true;
    const selected = candidates.slice(0, 24);
    const elements = new Map();
    selected.forEach((item, index) => {{ if (item.data.clickable) {{ item.data.ref = 'e' + (index + 1); elements.set(item.data.ref, item.node); }} }});
    const probe = {{ snapshotId: request.snapshotId, elements }};
    const previous = globalThis.__kimiBrowserElementState;
    globalThis.__kimiBrowserElementState = previous ? {{ snapshotId: previous.snapshotId, elements: previous.elements, probe }} : probe;
    const targetInfo = selected.find(item => item.node === target)?.data;
    const nearby = targetInfo ? [] : selected.map(item => item.data);
    return {{ outcome: 'no_target', ...(targetInfo ? {{ target: targetInfo }} : {{}}), nearby,
      elementsSnapshotId: request.snapshotId, radius: request.radius, coordinateSpace: 'image', truncated,
      needsVisualConfirmation: !targetInfo && !nearby.some(item => item.clickable), message: '' }};
  }})()"#,
        request = serde_json::to_string(&request).unwrap_or_else(|_| "{}".into()),
        entries = ELEMENT_STATE_ENTRIES,
    )
}

/// `elementSnapshotCode` with the snapshot id, item limit and options
/// embedded.
pub fn element_snapshot_code(snapshot_id: &str, options: &ElementSnapshotOptions) -> String {
    format!(
        r#"(() => {{
    const snapshotId = {snapshot_id};
    const limit = {limit};
    const options = {options};
    let scanned = 0;
    let scanTruncated = false;
    const selector = 'a[href],button,input,select,textarea,[role],[contenteditable=""],[contenteditable="true"],[tabindex],[onclick]';
    const candidates = [];
    const seen = new Set();
    const deadline = performance.now() + 100;
    const roots = [document];
    while (roots.length > 0 && !scanTruncated) {{
      const walker = document.createTreeWalker(roots.pop(), 1);
      let element;
      while ((element = walker.nextNode()) !== null) {{
        if (++scanned > 10000 || performance.now() >= deadline) {{ scanTruncated = true; break; }}
        if ((element.matches(selector) || (element.children.length === 0 && getComputedStyle(element).cursor === 'pointer')) && !seen.has(element)) {{
          seen.add(element);
          candidates.push(element);
        }}
        if (element.shadowRoot) roots.push(element.shadowRoot);
      }}
    }}
    const transparency = new Map();
    const transparent = (node) => {{
      if (!node) return false;
      if (transparency.has(node)) return transparency.get(node);
      const value = Number(getComputedStyle(node).opacity) === 0 || transparent(node.parentElement || node.getRootNode?.()?.host);
      transparency.set(node, value);
      return value;
    }};
    const rendered = (element) => {{
      const style = getComputedStyle(element);
      if (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse') return false;
      if (transparent(element)) return false;
      const rects = element.getClientRects();
      return rects.length > 0;
    }};
    const {{ isSensitive, textOf, roleOf, nameOf }} = {semantics};
    const map = new Map();
    const elements = [];
    for (const element of candidates) {{
      if (performance.now() >= deadline) {{ scanTruncated = true; break; }}
      if (!rendered(element)) continue;
      const rect = element.getBoundingClientRect();
      const inViewport = rect.bottom > 0 && rect.right > 0 && rect.top < innerHeight && rect.left < innerWidth;
      const role = roleOf(element);
      const sensitive = isSensitive(element);
      const name = nameOf(element).slice(0, 500);
      const text = sensitive ? '' : textOf(element).slice(0, 1000);
      if (options.scope === 'viewport' && !inViewport) continue;
      if (options.filter?.role && role !== options.filter.role) continue;
      if (options.filter?.text && !name.includes(options.filter.text) && !text.includes(options.filter.text)) continue;
      if (elements.length >= limit) {{ scanTruncated = true; break; }}
      const ref = 'e' + (elements.length + 1);
      map.set(ref, element);
      const item = {{
        ref,
        role, name, text: text || undefined,
        value: !sensitive && typeof element.value === 'string' ? element.value.slice(0, 1000) : undefined,
        disabled: 'disabled' in element ? Boolean(element.disabled) || element.matches(':disabled') : undefined,
        checked: 'checked' in element ? Boolean(element.checked) : undefined,
        selected: 'selected' in element ? Boolean(element.selected) : undefined,
        expanded: element.getAttribute('aria-expanded') === null ? undefined : element.getAttribute('aria-expanded') === 'true',
        inViewport: rect.bottom > 0 && rect.right > 0 && rect.top < innerHeight && rect.left < innerWidth,
        bounds: {{ x: rect.x, y: rect.y, width: rect.width, height: rect.height }}
      }};
      for (const key of Object.keys(item)) if (item[key] === undefined) delete item[key];
      elements.push(item);
    }}
    globalThis.__kimiBrowserElementState = {{ snapshotId, elements: map }};
    return {{ snapshotId, elements, scope: options.scope, scanTruncated, truncated: scanTruncated }};
  }})()"#,
        snapshot_id = serde_json::to_string(snapshot_id).unwrap_or_else(|_| "\"\"".into()),
        limit = MAX_ELEMENT_SNAPSHOT_ITEMS,
        options = serde_json::to_string(&options.to_value()).unwrap_or_else(|_| "{}".into()),
        semantics = browser_element_semantics_call(),
    )
}

// ---------------------------------------------------------------------------
// Snapshot result validation
// ---------------------------------------------------------------------------

/// `captureBrowserElements`' validation: the result must be an object whose
/// `snapshotId` echoes and whose `elements` is an array. The TS returns the
/// result object unchanged, so the raw value is kept (typed as the shared
/// snapshot shape by the caller).
pub fn validate_elements_snapshot(result: &Value, snapshot_id: &str) -> Result<Value, BrowserPageError> {
    let invalid = || BrowserPageError::new("INTERNAL_ERROR", "Browser element snapshot returned an invalid result.");
    if !result.is_object() || result.get("snapshotId").and_then(Value::as_str) != Some(snapshot_id) {
        return Err(invalid());
    }
    if result.get("elements").and_then(Value::as_array).is_none() {
        return Err(invalid());
    }
    Ok(result.clone())
}

fn element_snapshot_item(value: &Value) -> BrowserElementSnapshotItem {
    let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let flag = |key: &str| js_truthy(value.get(key));
    let bounds = value.get("bounds");
    BrowserElementSnapshotItem {
        r#ref: text("ref"),
        role: text("role"),
        name: text("name"),
        text: text("text"),
        value: text("value"),
        disabled: flag("disabled"),
        checked: flag("checked"),
        selected: flag("selected"),
        expanded: flag("expanded"),
        inViewport: flag("inViewport"),
        bounds: BrowserElementBounds {
            x: number_or_nan(bounds.and_then(|bounds| bounds.get("x"))),
            y: number_or_nan(bounds.and_then(|bounds| bounds.get("y"))),
            width: number_or_nan(bounds.and_then(|bounds| bounds.get("width"))),
            height: number_or_nan(bounds.and_then(|bounds| bounds.get("height"))),
        },
    }
}
// ---------------------------------------------------------------------------
// runPageInput
// ---------------------------------------------------------------------------

/// `check()`: `assertBrowserInputAllowed` → signal check → `validate` →
/// abort check.
fn checked_input(
    host: &mut (dyn BrowserPageHost + '_),
    signal: Option<&dyn BrowserWaitAbortSignal>,
    validate: Option<&mut (dyn FnMut(&mut dyn BrowserPageHost) -> Result<(), BrowserPageError> + '_)>,
) -> Result<(), BrowserInputError> {
    host.assert_input_allowed()?;
    if signal.map(|signal| signal.aborted()).unwrap_or(false) {
        return Err(BrowserInputError::with_code(ABORTED_MESSAGE, "OPERATION_ABORTED"));
    }
    if let Some(validate) = validate {
        validate(&mut *host).map_err(input_error_from_page)?;
    }
    host.assert_input_allowed()
}

/// Adapts a host-free `validate` closure to the session's host-taking shape.
pub fn plain_validate<'a>(
    validate: Option<&'a mut dyn FnMut() -> Result<(), BrowserPageError>>,
) -> impl FnMut(&mut dyn BrowserPageHost) -> Result<(), BrowserPageError> + 'a {
    let mut validate = validate;
    move |_host: &mut dyn BrowserPageHost| match validate.as_deref_mut() {
        Some(validate) => validate(),
        None => Ok(()),
    }
}

/// `(method === 'Input.dispatchKeyEvent' && type === 'keyUp') ||
/// (method === 'Input.dispatchMouseEvent' && type === 'mouseReleased')`.
pub fn is_releasing_event(method: &str, params: Option<&BrowserInputParams>) -> bool {
    let event_type = params.and_then(|params| params.get("type")).and_then(Value::as_str);
    (method == "Input.dispatchKeyEvent" && event_type == Some("keyUp"))
        || (method == "Input.dispatchMouseEvent" && event_type == Some("mouseReleased"))
}

/// What `runPageInput`'s per-tab bookkeeping needs to know about the page.
#[derive(Clone, Debug, PartialEq)]
struct PageIdentity {
    web_contents_id: i64,
    generation: f64,
    width: f64,
    height: f64,
    input_scale: f64,
}

impl PageIdentity {
    fn of(page: &BrowserPageInfo) -> Self {
        Self {
            web_contents_id: page.webContentsId,
            generation: page.generation,
            width: page.bounds.width,
            height: page.bounds.height,
            input_scale: page.inputScale,
        }
    }
}

fn check_page_identity(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    expected: &PageIdentity,
    css_coordinates: bool,
) -> Result<(), BrowserPageError> {
    let current = require_page(host, browser_id)?;
    let same_size = css_coordinates
        || (current.bounds.width == expected.width
            && current.bounds.height == expected.height
            && current.inputScale == expected.input_scale);
    if current.webContentsId != expected.web_contents_id || current.generation != expected.generation || !same_size {
        return Err(BrowserPageError::new("PAGE_NOT_READY", "Browser page changed before input could be sent."));
    }
    Ok(())
}

/// The scale used to turn CSS coordinates into device coordinates:
/// `getBrowserPage(browserId)?.inputScale ?? inputScale`.
fn current_input_scale(host: &mut dyn BrowserPageHost, browser_id: &str, fallback: f64) -> f64 {
    host.get_page(browser_id).map(|page| page.inputScale).unwrap_or(fallback)
}

fn capture_receipt(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    page: &BrowserPageInfo,
    method: &str,
    params: Option<&BrowserInputParams>,
    css_coordinates: bool,
    input_scale: f64,
    receipt_target: Option<&ElementRef>,
) {
    let event_type = params.and_then(|params| params.get("type")).and_then(Value::as_str);
    if event_type == Some("mouseReleased") || event_type == Some("keyUp") || !host.receipt_wanted() {
        return;
    }
    let mouse = method == "Input.dispatchMouseEvent";
    let scale = if css_coordinates { 1.0 } else { current_input_scale(host, browser_id, input_scale) };
    let x = number_or_nan(params.and_then(|params| params.get("x"))) / scale;
    let y = number_or_nan(params.and_then(|params| params.get("y"))) / scale;
    let point = if mouse && x.is_finite() && y.is_finite() { Some(Point { x, y }) } else { None };
    let frame = receipt_frame_code(&ReceiptFrameRequest {
        mode: if mouse { "pointer".into() } else { "keyboard".into() },
        point,
        target: receipt_target.cloned(),
    });
    host.capture_receipt(page, &frame);
}

/// The live input session of `runPageInput`.
pub struct PageInputSession<'h> {
    pub host: &'h mut dyn BrowserPageHost,
    browser_id: String,
    page: BrowserPageInfo,
    identity: PageIdentity,
    input_scale: f64,
    css_coordinates: bool,
    receipt_target: Option<ElementRef>,
    points: Vec<(BrowserInputParams, Point)>,
    validate: Option<&'h mut dyn FnMut(&mut dyn BrowserPageHost) -> Result<(), BrowserPageError>>,
    before_send: Option<&'h mut dyn FnMut(&mut dyn BrowserPageHost, &str, Option<&BrowserInputParams>) -> Result<(), BrowserPageError>>,
    signal: Option<&'h dyn BrowserWaitAbortSignal>,
}

impl<'h> PageInputSession<'h> {
    /// `check()`: abort/validation gate.
    pub fn check(&mut self) -> Result<(), BrowserInputError> {
        let host: &mut (dyn BrowserPageHost + 'h) = self.host;
        let signal: Option<&dyn BrowserWaitAbortSignal> = self.signal;
        let validate: Option<&mut (dyn FnMut(&mut dyn BrowserPageHost) -> Result<(), BrowserPageError> + 'h)> =
            self.validate.as_deref_mut();
        checked_input(host, signal, validate)
    }

    /// `checkPageIdentity()`.
    pub fn check_identity(&mut self) -> Result<(), BrowserPageError> {
        check_page_identity(self.host, &self.browser_id, &self.identity, self.css_coordinates)
    }

    /// `send(method, params)`: receipt capture, CSS→device scaling, the
    /// pre-send gate and the `beforeSend` hook.
    pub fn send(&mut self, method: &str, params: Option<&BrowserInputParams>) -> Result<Value, BrowserInputError> {
        let owned = params.cloned();
        capture_receipt(
            self.host,
            &self.browser_id,
            &self.page,
            method,
            owned.as_ref(),
            self.css_coordinates,
            self.input_scale,
            self.receipt_target.as_ref(),
        );
        let mut scaled_point = false;
        let mut outgoing = if self.css_coordinates && method == "Input.dispatchMouseEvent" {
            match &owned {
                Some(params)
                    if params.get("x").and_then(Value::as_f64).is_some()
                        && params.get("y").and_then(Value::as_f64).is_some() =>
                {
                    let scale = current_input_scale(self.host, &self.browser_id, self.input_scale);
                    let original = Point {
                        x: params.get("x").and_then(Value::as_f64).unwrap_or(0.0),
                        y: params.get("y").and_then(Value::as_f64).unwrap_or(0.0),
                    };
                    let mut scaled = params.clone();
                    scaled.insert("x".into(), json_number(original.x * scale));
                    scaled.insert("y".into(), json_number(original.y * scale));
                    self.points.push((scaled.clone(), original));
                    scaled_point = true;
                    Some(scaled)
                }
                _ => owned,
            }
        } else {
            owned
        };
        if !is_releasing_event(method, outgoing.as_ref()) {
            self.host.assert_input_allowed()?;
            self.host.show_input_feedback(method, outgoing.as_ref(), true);
            self.check()?;
            if let Some(before_send) = self.before_send.as_deref_mut() {
                before_send(self.host, method, outgoing.as_ref()).map_err(input_error_from_page)?;
                // `beforeSend` mutates a CSS-space mouse event back to
                // `point * requirePage(browserId).inputScale` in place, so the
                // commanded params are the restored ones.
                if scaled_point {
                    if let Some(params) = &outgoing {
                        if let Some((_, original)) = self.points.iter().find(|(scaled, _)| scaled == params) {
                            let original = *original;
                            let scale = require_page(self.host, &self.browser_id).map_err(|error| BrowserInputError { message: error.message, code: "INVALID_REQUEST" })?.inputScale;
                            let mut adjusted = params.clone();
                            adjusted.insert("x".into(), json_number(original.x * scale));
                            adjusted.insert("y".into(), json_number(original.y * scale));
                            outgoing = Some(adjusted);
                        }
                    }
                }
            }
            self.host.assert_input_allowed()?;
        }
        let result = self.host.send_input(method, outgoing.as_ref());
        if self.host.is_input_scope_current() {
            self.host.show_input_feedback(method, outgoing.as_ref(), false);
        }
        result
    }

    /// The abort signal of the session.
    pub fn signal(&self) -> Option<&dyn BrowserWaitAbortSignal> {
        self.signal
    }
}

/// `runPageInput`: opens the input session on the page (activating input),
/// runs `work` inside it and always deactivates input afterwards, with the
/// deactivation error winning like the TS `finally`.
///
/// The TS opens the debugger first, then activates input, runs `check` and the
/// work; `BrowserPageHost` owns the debugger connection, so only the input
/// activation is modelled here.
pub fn run_page_input<'h>(
    host: &'h mut dyn BrowserPageHost,
    browser_id: &str,
    signal: Option<&'h dyn BrowserWaitAbortSignal>,
    validate: Option<&'h mut (dyn FnMut(&mut dyn BrowserPageHost) -> Result<(), BrowserPageError> + 'h)>,
    before_send: Option<&'h mut (dyn FnMut(&mut dyn BrowserPageHost, &str, Option<&BrowserInputParams>) -> Result<(), BrowserPageError> + 'h)>,
    css_coordinates: bool,
    receipt_target: Option<&ElementRef>,
    work: &'h mut (dyn FnMut(&mut PageInputSession<'h>) -> Result<(), BrowserPageError> + 'h),
) -> Result<(), BrowserPageError> {
    let page = require_page(host, browser_id)?;
    host.set_input_active(true).map_err(page_error_from_input)?;
    let mut session = PageInputSession {
        host,
        browser_id: browser_id.to_string(),
        identity: PageIdentity::of(&page),
        input_scale: page.inputScale,
        page,
        css_coordinates,
        receipt_target: receipt_target.cloned(),
        points: Vec::new(),
        validate,
        before_send,
        signal,
    };
    // `try { setBrowserInputActive(true); await check(); return work(); }
    // finally { setBrowserInputActive(false) }`: the check error survives
    // deactivation, and a deactivation failure wins over it.
    let activation = match session.check() {
        Err(error) => Err(page_error_from_input(error)),
        Ok(()) => work(&mut session),
    };
    let deactivation = session.host.set_input_active(false).map_err(page_error_from_input);
    match deactivation {
        Err(error) => Err(error),
        Ok(()) => activation,
    }
}

// ---------------------------------------------------------------------------
// Visual gestures
// ---------------------------------------------------------------------------

pub fn click_browser_visual(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    request: &Value,
    signal: Option<&dyn BrowserWaitAbortSignal>,
    validate: Option<&mut dyn FnMut() -> Result<(), BrowserPageError>>,
) -> Result<(), BrowserPageError> {
    let snapshot_id = request_str(request, "snapshotId").unwrap_or("").to_string();
    let x = request_f64(request, "x").unwrap_or(f64::NAN);
    let y = request_f64(request, "y").unwrap_or(f64::NAN);
    let button = request_str(request, "button").unwrap_or("left").to_string();
    let click_count = request_f64(request, "clickCount").unwrap_or(1.0) as u32;
    run_page_input(host, browser_id, signal, Some(&mut plain_validate(validate)), None, true, None, &mut |session| {
        let owner = require_visual_snapshot(session.host, browser_id, &snapshot_id)?;
        let point = image_point_to_viewport(&owner.record, x, y)?;
        let mut send = |method: &str, params: Option<&BrowserInputParams>| session.send(method, params);
        send_click(&mut send, point, &button, click_count).map_err(page_error_from_input)
    })
}

pub fn hover_browser_visual(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    request: &Value,
    signal: Option<&dyn BrowserWaitAbortSignal>,
    validate: Option<&mut dyn FnMut() -> Result<(), BrowserPageError>>,
) -> Result<(), BrowserPageError> {
    let snapshot_id = request_str(request, "snapshotId").unwrap_or("").to_string();
    let x = request_f64(request, "x").unwrap_or(f64::NAN);
    let y = request_f64(request, "y").unwrap_or(f64::NAN);
    run_page_input(host, browser_id, signal, Some(&mut plain_validate(validate)), None, true, None, &mut |session| {
        let owner = require_visual_snapshot(session.host, browser_id, &snapshot_id)?;
        let point = image_point_to_viewport(&owner.record, x, y)?;
        let mut params = serde_json::Map::new();
        params.insert("type".into(), json!("mouseMoved"));
        point_into(&mut params, point);
        session.send("Input.dispatchMouseEvent", Some(&params)).map_err(page_error_from_input)?;
        Ok(())
    })
}

pub fn scroll_browser_visual(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    request: &Value,
    signal: Option<&dyn BrowserWaitAbortSignal>,
    validate: Option<&mut dyn FnMut() -> Result<(), BrowserPageError>>,
) -> Result<(), BrowserPageError> {
    let snapshot_id = request_str(request, "snapshotId").unwrap_or("").to_string();
    let x = request_f64(request, "x").unwrap_or(f64::NAN);
    let y = request_f64(request, "y").unwrap_or(f64::NAN);
    let delta_x = request_f64(request, "deltaX").unwrap_or(f64::NAN);
    let delta_y = request_f64(request, "deltaY").unwrap_or(f64::NAN);
    run_page_input(host, browser_id, signal, Some(&mut plain_validate(validate)), None, true, None, &mut |session| {
        let owner = require_visual_snapshot(session.host, browser_id, &snapshot_id)?;
        let point = image_point_to_viewport(&owner.record, x, y)?;
        let steps = scroll_steps(delta_x, delta_y);
        for step in 0..steps {
            let mut params = serde_json::Map::new();
            params.insert("type".into(), json!("mouseWheel"));
            point_into(&mut params, point);
            params.insert("deltaX".into(), json_number(delta_x / steps as f64));
            params.insert("deltaY".into(), json_number(delta_y / steps as f64));
            session.send("Input.dispatchMouseEvent", Some(&params)).map_err(page_error_from_input)?;
            if step + 1 < steps {
                pause_browser_input(session.host, 50.0, session.signal)?;
            }
        }
        Ok(())
    })
}

/// `Math.max(1, Math.min(12, Math.ceil(Math.max(Math.abs(deltaX), Math.abs(deltaY)) / 100)))`.
pub fn scroll_steps(delta_x: f64, delta_y: f64) -> u32 {
    let magnitude = delta_x.abs().max(delta_y.abs());
    let steps = (magnitude / 100.0).ceil();
    1.max(12.min(if steps.is_nan() { 0 } else { steps as u32 }))
}

pub fn drag_browser_visual(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    request: &Value,
    signal: Option<&dyn BrowserWaitAbortSignal>,
    validate: Option<&mut dyn FnMut() -> Result<(), BrowserPageError>>,
) -> Result<(), BrowserPageError> {
    let snapshot_id = request_str(request, "snapshotId").unwrap_or("").to_string();
    let from_x = request.get("from").and_then(|from| from.get("x")).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let from_y = request.get("from").and_then(|from| from.get("y")).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let to_x = request.get("to").and_then(|to| to.get("x")).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let to_y = request.get("to").and_then(|to| to.get("y")).and_then(Value::as_f64).unwrap_or(f64::NAN);
    run_page_input(host, browser_id, signal, Some(&mut plain_validate(validate)), None, true, None, &mut |session| {
        let owner = require_visual_snapshot(session.host, browser_id, &snapshot_id)?;
        let from = image_point_to_viewport(&owner.record, from_x, from_y)?;
        let to = image_point_to_viewport(&owner.record, to_x, to_y)?;
        let mut last_point = from;
        let moved = mouse_params("mouseMoved", from);
        session.send("Input.dispatchMouseEvent", Some(&moved)).map_err(page_error_from_input)?;
        let mut pressed = mouse_params("mousePressed", from);
        pressed.insert("button".into(), json!("left"));
        pressed.insert("buttons".into(), json!(1));
        pressed.insert("clickCount".into(), json!(1));
        let pressed_result = session.send("Input.dispatchMouseEvent", Some(&pressed)).map_err(page_error_from_input);
        let mut failure = pressed_result.err();
        if failure.is_none() {
            for step in 1..=16u32 {
                let ratio = 1.0 - (1.0 - step as f64 / 16.0).powi(3);
                let point = Point { x: from.x + (to.x - from.x) * ratio, y: from.y + (to.y - from.y) * ratio };
                let mut moved = mouse_params("mouseMoved", point);
                moved.insert("button".into(), json!("left"));
                moved.insert("buttons".into(), json!(1));
                if let Err(error) = session.send("Input.dispatchMouseEvent", Some(&moved)) {
                    failure = Some(page_error_from_input(error));
                    break;
                }
                last_point = point;
                if let Err(error) = pause_browser_input(session.host, 16.0, session.signal) {
                    failure = Some(error);
                    break;
                }
            }
            if failure.is_none() {
                failure = pause_browser_input(session.host, 100.0, session.signal).err();
            }
        }
        let mut released = mouse_params("mouseReleased", last_point);
        released.insert("button".into(), json!("left"));
        released.insert("buttons".into(), json!(0));
        released.insert("clickCount".into(), json!(1));
        let released_result = session.send("Input.dispatchMouseEvent", Some(&released)).map_err(page_error_from_input);
        match released_result {
            Err(error) => Err(error),
            Ok(_) => match failure {
                Some(error) => Err(error),
                None => Ok(()),
            },
        }
    })
}

fn button_mask(button: &str) -> i64 {
    MOUSE_BUTTON_MASKS.iter().find(|(name, _)| *name == button).map(|(_, mask)| *mask).unwrap_or(0)
}

fn modifier_mask(modifiers: &[String]) -> i64 {
    modifiers
        .iter()
        .fold(0, |mask, key| mask | MODIFIER_MASKS.iter().find(|(name, _)| name == key).map(|(_, bit)| *bit).unwrap_or(0))
}

pub fn drag_path_browser_visual(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    request: &Value,
    signal: Option<&dyn BrowserWaitAbortSignal>,
    validate: Option<&mut dyn FnMut() -> Result<(), BrowserPageError>>,
) -> Result<(), BrowserPageError> {
    let snapshot_id = request_str(request, "snapshotId").unwrap_or("").to_string();
    let raw_points: Vec<Point> = request
        .get("points")
        .and_then(Value::as_array)
        .map(|points| {
            points
                .iter()
                .map(|point| Point {
                    x: point.get("x").and_then(Value::as_f64).unwrap_or(f64::NAN),
                    y: point.get("y").and_then(Value::as_f64).unwrap_or(f64::NAN),
                })
                .collect()
        })
        .unwrap_or_default();
    let duration_ms = request_f64(request, "durationMs");
    let button = request_str(request, "button").unwrap_or("left").to_string();
    let modifiers: Vec<String> = request
        .get("modifiers")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    run_page_input(host, browser_id, signal, Some(&mut plain_validate(validate)), None, true, None, &mut |session| {
        let owner = require_visual_snapshot(session.host, browser_id, &snapshot_id)?;
        let points: Vec<Point> = raw_points
            .iter()
            .map(|point| image_point_to_viewport(&owner.record, point.x, point.y))
            .collect::<Result<_, _>>()?;
        let plan = plan_drag_path(&points, duration_ms);
        let buttons = button_mask(&button);
        let mask = modifier_mask(&modifiers);
        let modifiers_value = if mask == 0 { serde_json::Map::new() } else { serde_json::Map::from_iter([("modifiers".to_string(), json!(mask))]) };
        let emit = |session: &mut PageInputSession<'_>, kind: &str, point: Point, buttons: i64, click_count: Option<i64>| -> Result<(), BrowserPageError> {
            let mut params = mouse_params(kind, point);
            if kind != "mouseMoved" {
                params.insert("button".into(), json!(button));
                params.insert("buttons".into(), json!(buttons));
            }
            if let Some(count) = click_count {
                params.insert("clickCount".into(), json!(count));
            }
            for (key, value) in &modifiers_value {
                params.insert(key.clone(), value.clone());
            }
            session.send("Input.dispatchMouseEvent", Some(&params)).map_err(page_error_from_input)?;
            Ok(())
        };
        let first = points.first().copied().unwrap_or_default();
        let mut last_point = first;
        emit(session, "mouseMoved", first, 0, None)?;
        let mut failure: Option<BrowserPageError> = None;
        if let Err(error) = emit(session, "mousePressed", first, buttons, Some(1)) {
            failure = Some(error);
        }
        if failure.is_none() {
            let started = session.host.now_ms();
            let mut sent: u64 = 0;
            'segments: for (index, count) in plan.steps.iter().enumerate() {
                let from = points.get(index).copied().unwrap_or_default();
                let to = points.get(index + 1).copied().unwrap_or_default();
                for step in 1..=*count {
                    let point = drag_segment_point(from, to, step, *count);
                    sent += 1;
                    let wait = started + plan.duration * sent as f64 / plan.moves.max(1) as f64 - session.host.now_ms();
                    if wait >= 1.0 {
                        let signal = session.signal;
                        let page_host = &mut *session.host;
                        if let Err(error) = pause_browser_input(page_host, js_round(wait), signal) {
                            failure = Some(error);
                            break 'segments;
                        }
                    }
                    if let Err(error) = emit(session, "mouseMoved", point, buttons, None) {
                        failure = Some(error);
                        break 'segments;
                    }
                    last_point = point;
                }
            }
            if failure.is_none() {
                let signal = session.signal;
                let page_host = &mut *session.host;
                failure = pause_browser_input(page_host, 100.0, signal).err();
            }
        }
        let released = emit(session, "mouseReleased", last_point, 0, Some(1));
        match released {
            Err(error) => Err(error),
            Ok(()) => match failure {
                Some(error) => Err(error),
                None => Ok(()),
            },
        }
    })
}

pub fn type_browser_visual(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    request: &Value,
    signal: Option<&dyn BrowserWaitAbortSignal>,
    validate: Option<&mut dyn FnMut() -> Result<(), BrowserPageError>>,
) -> Result<(), BrowserPageError> {
    let text = request_str(request, "text").unwrap_or("").to_string();
    let replace = request.get("replace").and_then(Value::as_bool) == Some(true);
    run_page_input(host, browser_id, signal, Some(&mut plain_validate(validate)), None, false, None, &mut |session| {
        let plan = plan_type_text(&text, replace);
        let mut send = |method: &str, params: Option<&BrowserInputParams>| session.send(method, params);
        if replace {
            dispatch_browser_keys(&mut send, &["ControlOrMeta", "A"]).map_err(page_error_from_input)?;
        }
        match plan {
            TypeTextPlan::Backspace => dispatch_browser_keys(&mut send, &["Backspace"]).map_err(page_error_from_input)?,
            TypeTextPlan::Insert => {
                let mut params = serde_json::Map::new();
                params.insert("text".into(), json!(text));
                send("Input.insertText", Some(&params)).map_err(page_error_from_input)?;
            }
            TypeTextPlan::Nothing => {}
        }
        Ok(())
    })
}

pub fn press_browser_visual(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    request: &Value,
    signal: Option<&dyn BrowserWaitAbortSignal>,
    validate: Option<&mut dyn FnMut() -> Result<(), BrowserPageError>>,
) -> Result<(), BrowserPageError> {
    let keys: Vec<String> = request
        .get("keys")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    run_page_input(host, browser_id, signal, Some(&mut plain_validate(validate)), None, false, None, &mut |session| {
        let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        let mut send = |method: &str, params: Option<&BrowserInputParams>| session.send(method, params);
        dispatch_browser_keys(&mut send, &key_refs).map_err(page_error_from_input)
    })
}

// ---------------------------------------------------------------------------
// clickBrowserVisualIfInteractive
// ---------------------------------------------------------------------------

/// `clickBrowserVisualIfInteractive`: probes the target under the image
/// point, reports the no-target feedback, and otherwise clicks after a guard
/// re-probe against the detected ref.
pub fn click_browser_visual_if_interactive(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    request: &Value,
    signal: Option<&dyn BrowserWaitAbortSignal>,
    _validate: Option<&mut dyn FnMut() -> Result<(), BrowserPageError>>,
) -> Result<Value, BrowserPageError> {
    let snapshot_id = request_str(request, "snapshotId").unwrap_or("").to_string();
    let x = request_f64(request, "x").unwrap_or(f64::NAN);
    let y = request_f64(request, "y").unwrap_or(f64::NAN);
    let radius = request_f64(request, "radius").unwrap_or(48.0);
    let owner = require_visual_snapshot(host, browser_id, &snapshot_id)?;
    image_point_to_viewport(&owner.record, x, y)?;
    let scale = snapshot_scale(&owner.record);
    let point = Point { x: x / scale.x, y: y / scale.y };
    let elements_snapshot_id = format!("elements-{}", uuid_v4());
    let probe_code = visual_target_probe_code(&elements_snapshot_id, point, radius, scale, None);
    let result = isolated(host, &owner.page, &probe_code, BROWSER_PAGE_SCRIPT_TIMEOUT_MS)?;
    if signal.map(|signal| signal.aborted()).unwrap_or(false) {
        return Err(aborted_error());
    }
    let target_ref = result
        .get("target")
        .and_then(|target| target.get("ref"))
        .and_then(Value::as_str)
        .filter(|reference| !reference.is_empty())
        .map(str::to_string);
    let mut result = result;
    let Some(target_ref) = target_ref else {
        let needs_visual_confirmation = js_truthy(result.get("needsVisualConfirmation"));
        let message = if needs_visual_confirmation {
            "No clickable element was detected here or nearby. No click was sent. Confirm the screenshot visually; canvas or frame content may require page.visual.click."
        } else {
            "No interactive element at the requested point. No click was sent. Inspect nearby candidates and refine with page.element.click using elementsSnapshotId and ref, or choose another visual point."
        };
        if let Some(object) = result.as_object_mut() {
            object.insert("message".into(), json!(message));
        }
        return Ok(result);
    };
    let guard_code = visual_target_probe_code(&elements_snapshot_id, point, radius, scale, Some(&target_ref));
    let guard_browser = browser_id.to_string();
    let mut guard = move |host: &mut dyn BrowserPageHost, _method: &str, _params: Option<&BrowserInputParams>| -> Result<(), BrowserPageError> {
        let page = require_page(host, &guard_browser)?;
        let valid = isolated(host, &page, &guard_code, BROWSER_PAGE_SCRIPT_TIMEOUT_MS)?;
        if !js_truthy(Some(&valid)) {
            return Err(BrowserPageError::new(
                "ELEMENT_NOT_INTERACTABLE",
                "The detected target changed or became obscured before the click. Observe again.",
            ));
        }
        Ok(())
    };
    run_page_input(host, browser_id, signal, Some(&mut plain_validate(_validate)), Some(&mut guard), true, None, &mut |session| {
        let record = require_visual_snapshot(session.host, browser_id, &snapshot_id)?.record;
        let click_point = image_point_to_viewport(&record, x, y)?;
        let mut send = |method: &str, params: Option<&BrowserInputParams>| session.send(method, params);
        send_click(&mut send, click_point, "left", 1).map_err(page_error_from_input)
    })?;
    if let Some(object) = result.as_object_mut() {
        object.insert("outcome".into(), json!("clicked"));
        object.insert(
            "message".into(),
            json!("Clicked the interactive element at the requested point. Verify the expected page result separately."),
        );
    }
    Ok(result)
}

// ---------------------------------------------------------------------------
// captureBrowserElements
// ---------------------------------------------------------------------------

pub fn capture_browser_elements(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    options: &ElementSnapshotOptions,
) -> Result<Value, BrowserPageError> {
    let page = require_page(host, browser_id)?;
    let snapshot_id = format!("elements-{}", uuid_v4());
    let code = element_snapshot_code(&snapshot_id, options);
    let result = isolated(host, &page, &code, BROWSER_PAGE_SCRIPT_TIMEOUT_MS)?;
    let current_ok = host
        .get_page(browser_id)
        .map(|current| current.webContentsId == page.webContentsId && current.generation == page.generation)
        .unwrap_or(false);
    if !current_ok {
        return Err(BrowserPageError::new("PAGE_NOT_READY", "Browser page changed while reading elements."));
    }
    validate_elements_snapshot(&result, &snapshot_id)
}

// ---------------------------------------------------------------------------
// Element actions
// ---------------------------------------------------------------------------

pub fn side_effect_phase(
    host: &mut dyn BrowserPageHost,
    page: &BrowserPageInfo,
    request: &Value,
    phase: &str,
) -> Result<ElementCommandResult, BrowserPageError> {
    let deadline = Some(host.now_ms() + BROWSER_PAGE_SCRIPT_TIMEOUT_MS);
    let code = element_command_code(request, phase, None, deadline);
    match isolated(host, page, &code, BROWSER_PAGE_SCRIPT_TIMEOUT_MS) {
        Ok(value) => Ok(element_command_result(&value)),
        Err(error) if error.code == "PAGE_NOT_READY" && error.message == SCRIPT_TIMEOUT_MESSAGE => {
            Err(BrowserPageError::new("ACTION_UNDETERMINED", ACTION_UNDETERMINED_MESSAGE))
        }
        Err(error) => Err(error),
    }
}

fn operation(request: &Value) -> &str {
    request_str(request, "operation").unwrap_or("")
}

fn result_error(result: &ElementCommandResult, fallback: &str) -> BrowserPageError {
    BrowserPageError::new(
        result.code.clone().unwrap_or_else(|| "INTERNAL_ERROR".into()),
        result.message.clone().unwrap_or_else(|| fallback.to_string()),
    )
}

/// `runBrowserElementAction`: prepares the element (side-effect phase for
/// select_option), dispatches the typed input, verifies the checked state
/// after a click, and guards every send against the element changing.
pub fn run_browser_element_action(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
    request: &Value,
    signal: Option<&dyn BrowserWaitAbortSignal>,
    validate: Option<&mut dyn FnMut() -> Result<(), BrowserPageError>>,
    on_target: Option<&mut dyn FnMut(Option<BrowserActivityTarget>)>,
) -> Result<(), BrowserPageError> {
    let request = request.clone();
    let snapshot_id = request_str(&request, "snapshotId").unwrap_or("").to_string();
    let reference = request_str(&request, "ref").unwrap_or("").to_string();
    let receipt_target = ElementRef::new(snapshot_id.clone(), reference.clone());
    let is_select = operation(&request) == "page.element.select_option";
    let is_click = operation(&request) == "page.element.click";
    let is_hover = operation(&request) == "page.element.hover";
    let is_fill = operation(&request) == "page.element.fill";
    let is_type = operation(&request) == "page.element.type_text";
    let is_press = operation(&request) == "page.element.press_key";
    let is_checked = operation(&request) == "page.element.set_checked";
    let text = request_str(&request, "text").unwrap_or("").to_string();
    let keys: Vec<String> = request
        .get("keys")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    let mut on_target = on_target;
    let guard_browser = browser_id.to_string();
    let guard_request = request.clone();
    let mut guard = move |host: &mut dyn BrowserPageHost, method: &str, params: Option<&BrowserInputParams>| -> Result<(), BrowserPageError> {
        let page = require_page(host, &guard_browser)?;
        let input = if method == "Input.dispatchMouseEvent" {
            json!({
                "x": number_or_nan(params.and_then(|params| params.get("x"))) / page.inputScale,
                "y": number_or_nan(params.and_then(|params| params.get("y"))) / page.inputScale,
            })
        } else {
            json!("keyboard")
        };
        let code = element_command_code(&guard_request, "guard", Some(&input), None);
        let result = element_command_result(&isolated(host, &page, &code, BROWSER_PAGE_SCRIPT_TIMEOUT_MS)?);
        if !result.ok {
            return Err(result_error(&result, "The original element changed before input."));
        }
        Ok(())
    };
    run_page_input(host, browser_id, signal, Some(&mut plain_validate(validate)), Some(&mut guard), false, Some(&receipt_target), &mut |session| {
        session.check().map_err(page_error_from_input)?;
        let page = require_page(session.host, browser_id)?;
        let result = if is_select {
            side_effect_phase(session.host, &page, &request, "prepare")?
        } else {
            let code = element_command_code(&request, "prepare", None, None);
            element_command_result(&isolated(session.host, &page, &code, BROWSER_PAGE_SCRIPT_TIMEOUT_MS)?)
        };
        if is_select || operation(&request) == "page.element.scroll_into_view" {
            session.check().map_err(page_error_from_input)?;
        }
        if !result.ok {
            return Err(result_error(&result, "Element operation failed."));
        }
        if is_select {
            let changed = side_effect_phase(session.host, &page, &request, "change")?;
            session.check().map_err(page_error_from_input)?;
            if !changed.ok {
                return Err(result_error(&changed, "Element operation failed."));
            }
        }
        if is_select && session.host.receipt_wanted() {
            let frame = receipt_frame_code(&ReceiptFrameRequest {
                mode: "target".into(),
                point: None,
                target: Some(ElementRef::new(snapshot_id.clone(), reference.clone())),
            });
            session.host.capture_receipt(&page, &frame);
        }
        if let Some(callback) = on_target.as_deref_mut() {
            let presentation = element_presentation_code(&ElementRef::new(snapshot_id.clone(), reference.clone()));
            let shown = isolated(session.host, &page, &presentation, BROWSER_PAGE_SCRIPT_TIMEOUT_MS).unwrap_or(Value::Null);
            callback(activity_target_from_presentation(&shown));
        }
        if is_click || is_hover {
            let point = result
                .point
                .ok_or_else(|| BrowserPageError::new("ELEMENT_NOT_INTERACTABLE", "The element has no interaction point."))?;
            let point = Point { x: point.x * page.inputScale, y: point.y * page.inputScale };
            if is_click {
                let mut send = |method: &str, params: Option<&BrowserInputParams>| session.send(method, params);
                send_click(&mut send, point, "left", 1).map_err(page_error_from_input)?;
            } else {
                let params = mouse_params("mouseMoved", point);
                session.send("Input.dispatchMouseEvent", Some(&params)).map_err(page_error_from_input)?;
            }
        } else if is_fill || is_type {
            let mut send = |method: &str, params: Option<&BrowserInputParams>| session.send(method, params);
            if is_fill {
                dispatch_browser_keys(&mut send, &["ControlOrMeta", "A"]).map_err(page_error_from_input)?;
            }
            if text.is_empty() && is_fill {
                dispatch_browser_keys(&mut send, &["Backspace"]).map_err(page_error_from_input)?;
            } else if !text.is_empty() {
                let mut params = serde_json::Map::new();
                params.insert("text".into(), json!(text));
                session.send("Input.insertText", Some(&params)).map_err(page_error_from_input)?;
            }
        } else if is_press {
            let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
            let mut send = |method: &str, params: Option<&BrowserInputParams>| session.send(method, params);
            dispatch_browser_keys(&mut send, &key_refs).map_err(page_error_from_input)?;
        } else if is_checked && result.needsClick.unwrap_or(false) {
            let point = result
                .point
                .ok_or_else(|| BrowserPageError::new("ELEMENT_NOT_INTERACTABLE", "The control has no interaction point."))?;
            let point = Point { x: point.x * page.inputScale, y: point.y * page.inputScale };
            let mut send = |method: &str, params: Option<&BrowserInputParams>| session.send(method, params);
            send_click(&mut send, point, "left", 1).map_err(page_error_from_input)?;
            let verified = side_effect_phase(session.host, &page, &request, "verify")?;
            if !verified.ok {
                return Err(result_error(&verified, "Checked state could not be verified."));
            }
        }
        Ok(())
    })
}

pub fn current_browser_element_snapshot(
    host: &mut dyn BrowserPageHost,
    browser_id: &str,
) -> Result<Option<String>, BrowserPageError> {
    let page = require_page(host, browser_id)?;
    let value = isolated(host, &page, "globalThis.__kimiBrowserElementState?.snapshotId", BROWSER_PAGE_SCRIPT_TIMEOUT_MS)?;
    Ok(value.as_str().map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::apps::desktop::src::main::browser::browser_crop::base64_encode;
    use crate::apps::desktop::src::main::browser::browser_image::{ImageSize, NativeImage};
    use crate::apps::desktop::src::main::browser::browser_wait::WaitAbortSignal;
    use std::collections::VecDeque;

    struct FakeImage {
        empty: bool,
        size: ImageSize,
        png: Vec<u8>,
    }

    impl NativeImage for FakeImage {
        fn is_empty(&self) -> bool {
            self.empty
        }
        fn to_png(&self) -> Vec<u8> {
            self.png.clone()
        }
        fn get_size(&self) -> ImageSize {
            self.size
        }
        fn resize(&self, width: u32, height: u32) -> Box<dyn NativeImage> {
            Box::new(FakeImage { empty: false, size: ImageSize { width, height }, png: vec![0; self.png.len()] })
        }
    }

    struct FakeHost {
        page: Option<BrowserPageInfo>,
        scripts: Vec<String>,
        script_results: VecDeque<Result<Value, IsolatedFailure>>,
        sent: Vec<(String, Option<BrowserInputParams>)>,
        active: Vec<bool>,
        last_receipt: Option<String>,
        receipt_wanted: bool,
        now: f64,
        delays: Vec<f64>,
        delay_failure: Option<BrowserPageError>,
        screenshot: Result<String, String>,
        image: Option<FakeImage>,
        allowed: bool,
    }

    impl Default for FakeHost {
        fn default() -> Self {
            Self {
                page: Some(BrowserPageInfo { webContentsId: 7, bounds: BrowserBounds { x: 0.0, y: 0.0, width: 800.0, height: 600.0 }, generation: 3.0, committed: true, visible: true, inputScale: 1.0, localFile: false }),
                scripts: Vec::new(),
                script_results: VecDeque::new(),
                sent: Vec::new(),
                active: Vec::new(),
                last_receipt: None,
                receipt_wanted: false,
                now: 1_000.0,
                delays: Vec::new(),
                delay_failure: None,
                screenshot: Ok(base64_encode(b"\x89PNG")),
                image: Some(FakeImage { empty: false, size: ImageSize { width: 100, height: 50 }, png: vec![1, 2, 3] }),
                allowed: true,
            }
        }
    }

    impl BrowserPageHost for FakeHost {
        fn get_page(&mut self, _browser_id: &str) -> Option<BrowserPageInfo> {
            self.page.clone()
        }
        fn execute_isolated(&mut self, _world_id: i64, _page: &BrowserPageInfo, code: &str, _timeout_ms: f64) -> Result<Value, IsolatedFailure> {
            self.scripts.push(code.to_string());
            self.script_results.pop_front().unwrap_or(Ok(Value::Null))
        }
        fn capture_screenshot(&mut self, _page: &BrowserPageInfo) -> Result<String, String> {
            self.screenshot.clone()
        }
        fn keep_page_rendering(&mut self, _page: &BrowserPageInfo) -> RenderToken {
            RenderToken(1)
        }
        fn release_page_rendering(&mut self, _token: RenderToken) {}
        fn decode_image(&mut self, _data: &[u8]) -> Box<dyn NativeImage> {
            let image = self.image.take().unwrap();
            Box::new(image)
        }
        fn now_ms(&mut self) -> f64 {
            self.now
        }
        fn delay(&mut self, ms: f64, signal: Option<&dyn BrowserWaitAbortSignal>) -> Result<(), BrowserPageError> {
            self.delays.push(ms);
            if let Some(failure) = &self.delay_failure {
                return Err(failure.clone());
            }
            if signal.map(|signal| signal.aborted()).unwrap_or(false) {
                return Err(aborted_error());
            }
            Ok(())
        }
        fn receipt_wanted(&mut self) -> bool {
            self.receipt_wanted
        }
        fn capture_receipt(&mut self, _page: &BrowserPageInfo, frame_code: &str) {
            self.last_receipt = Some(frame_code.to_string());
        }
        fn send_input(&mut self, method: &str, params: Option<&BrowserInputParams>) -> Result<Value, BrowserInputError> {
            self.sent.push((method.to_string(), params.cloned()));
            Ok(Value::Null)
        }
        fn show_input_feedback(&mut self, _method: &str, _params: Option<&BrowserInputParams>, _active: bool) {}
        fn set_input_active(&mut self, active: bool) -> Result<(), BrowserInputError> {
            self.active.push(active);
            Ok(())
        }
        fn assert_input_allowed(&mut self) -> Result<(), BrowserInputError> {
            if self.allowed {
                Ok(())
            } else {
                Err(BrowserInputError::new("Browser is controlled by the user."))
            }
        }
        fn is_input_scope_current(&mut self) -> bool {
            true
        }
    }

    fn record(id: &str, tab: &str) -> VisualSnapshotRecord {
        VisualSnapshotRecord { snapshotId: id.to_string(), browserId: tab.to_string(), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn prunes_snapshots_per_tab_then_overall() {
        let mut store: Vec<VisualSnapshotRecord> = (0..10).map(|i| record(&format!("a{i}"), "a")).collect();
        store.extend((0..70).map(|i| record(&format!("b{i}"), "b")));
        prune_visual_snapshots(&mut store, "a");
        let ids: Vec<&str> = store.iter().map(|record| record.snapshotId.as_str()).collect();
        // The oldest two of tab a are dropped (a0, a1), then the oldest 14
        // overall: the remaining 8 of tab a and b0..b5.
        assert!(!ids.contains(&"a0") && !ids.contains(&"a1"));
        assert!(!ids.contains(&"a9"));
        assert_eq!(ids.len(), 64);
        assert_eq!(ids[0], "b6");

        let mut small: Vec<VisualSnapshotRecord> = (0..8).map(|i| record(&format!("s{i}"), "s")).collect();
        prune_visual_snapshots(&mut small, "s");
        assert_eq!(small.len(), 8);
    }

    #[core::prelude::v1::test]
    fn sanitizes_page_positions() {
        assert_eq!(
            sanitize_page_position(&json!("nope")),
            PagePosition { scrollX: 0.0, scrollY: 0.0, deviceScaleFactor: 1.0, cssWidth: 0.0, cssHeight: 0.0 }
        );
        assert_eq!(
            sanitize_page_position(&json!([1, 2])),
            PagePosition { scrollX: 0.0, scrollY: 0.0, deviceScaleFactor: 1.0, cssWidth: 0.0, cssHeight: 0.0 }
        );
        let position = sanitize_page_position(&json!({
            "cssWidth": 800, "cssHeight": "600", "scrollX": 10, "scrollY": null, "deviceScaleFactor": 0
        }));
        assert_eq!(position, PagePosition { scrollX: 10.0, scrollY: 0.0, deviceScaleFactor: 1.0, cssWidth: 800.0, cssHeight: 0.0 });
        let position = sanitize_page_position(&json!({ "deviceScaleFactor": 2.5 }));
        assert_eq!(position.deviceScaleFactor, 2.5);
    }

    #[core::prelude::v1::test]
    fn maps_image_points_to_viewport() {
        let record = VisualSnapshotRecord {
            imageWidth: 960.0, imageHeight: 600.0, cssWidth: 480.0, cssHeight: 300.0, viewportWidth: 400.0, viewportHeight: 250.0, ..Default::default()
        };
        assert_eq!(image_point_to_viewport(&record, 480.0, 300.0).unwrap(), Point { x: 240.0, y: 150.0 });
        assert_eq!(snapshot_scale(&record), Point { x: 2.0, y: 2.0 });
        assert_eq!(image_point_to_viewport(&record, 960.0, 0.0).unwrap_err().code, "COORDINATE_OUT_OF_BOUNDS");
        assert_eq!(image_point_to_viewport(&record, -1.0, 0.0).unwrap_err().code, "COORDINATE_OUT_OF_BOUNDS");
        // A zero CSS size falls back to the viewport bounds.
        let zero = VisualSnapshotRecord { imageWidth: 10.0, imageHeight: 10.0, cssWidth: 0.0, cssHeight: 0.0, viewportWidth: 5.0, viewportHeight: 5.0, ..Default::default() };
        assert_eq!(snapshot_css_width(&zero), 5.0);
        // The far edge (x == imageWidth) is out of bounds, like the TS guard.
        assert_eq!(image_point_to_viewport(&zero, 10.0, 5.0).unwrap_err().code, "COORDINATE_OUT_OF_BOUNDS");
        assert_eq!(image_point_to_viewport(&zero, 5.0, 5.0).unwrap(), Point { x: 2.5, y: 2.5 });
    }

    #[core::prelude::v1::test]
    fn plans_drag_path_steps_and_duration() {
        let plan = plan_drag_path(&[Point { x: 0.0, y: 0.0 }, Point { x: 600.0, y: 0.0 }, Point { x: 600.0, y: 12.0 }], None);
        assert_eq!(plan.wanted, vec![100, 2]);
        assert_eq!(plan.steps, vec![100, 2]);
        assert_eq!(plan.total, 102);
        assert_eq!(plan.moves, 102);
        assert_eq!(plan.duration, 816.0);
        assert_eq!(plan_drag_path(&[], None).duration, 0.0);
        assert_eq!(plan_drag_path(&[Point::default(), Point::default()], Some(250.0)).duration, 250.0);

        // A million-pixel path is scaled into the move budget.
        let mut points = vec![Point::default()];
        for _ in 0..2 {
            points.push(Point { x: points.last().unwrap().x + 1_000_000.0, y: 0.0 });
        }
        let plan = plan_drag_path(&points, None);
        assert_eq!(plan.wanted, vec![166_667, 166_667]);
        assert_eq!(plan.moves, DRAG_PATH_MAX_MOVES);
        assert_eq!(plan.duration, DRAG_PATH_DEFAULT_MAX_MS);
        // First move of each segment is always kept.
        assert!(plan.steps.iter().all(|count| *count >= 1));

        let step = drag_segment_point(Point { x: 0.0, y: 0.0 }, Point { x: 10.0, y: 20.0 }, 5, 10);
        assert_eq!(step, Point { x: 5.0, y: 10.0 });
    }

    #[core::prelude::v1::test]
    fn clamps_scroll_steps() {
        assert_eq!(scroll_steps(0.0, 0.0), 1);
        assert_eq!(scroll_steps(50.0, -150.0), 2);
        assert_eq!(scroll_steps(1_000.0, 0.0), 10);
        assert_eq!(scroll_steps(10_000.0, 0.0), 12);
        assert_eq!(scroll_steps(f64::NAN, f64::NAN), 1);
    }

    #[core::prelude::v1::test]
    fn plans_type_text() {
        assert_eq!(plan_type_text("hello", false), TypeTextPlan::Insert);
        assert_eq!(plan_type_text("", true), TypeTextPlan::Backspace);
        assert_eq!(plan_type_text("hello", true), TypeTextPlan::Insert);
        assert_eq!(plan_type_text("", false), TypeTextPlan::Nothing);
    }

    #[core::prelude::v1::test]
    fn formats_json_numbers_like_js() {
        assert_eq!(serde_json::to_string(&json_number(3.0)).unwrap(), "3");
        assert_eq!(serde_json::to_string(&json_number(-12.0)).unwrap(), "-12");
        assert_eq!(serde_json::to_string(&json_number(3.5)).unwrap(), "3.5");
        assert_eq!(json_number(f64::NAN), Value::Null);
        assert_eq!(json_number(f64::INFINITY), Value::Null);
    }

    #[core::prelude::v1::test]
    fn clicks_press_then_release_with_ts_precedence() {
        let mut sent: Vec<BrowserInputParams> = Vec::new();
        let mut send = |_: &str, params: Option<&BrowserInputParams>| {
            sent.push(params.unwrap().clone());
            Ok(Value::Null)
        };
        send_click(&mut send, Point { x: 4.0, y: 5.0 }, "left", 2).unwrap();
        let types: Vec<&str> = sent.iter().map(|params| params["type"].as_str().unwrap()).collect();
        assert_eq!(types, vec!["mousePressed", "mouseReleased", "mousePressed", "mouseReleased"]);
        assert_eq!(sent[0]["x"], 4);
        assert_eq!(sent[0]["clickCount"], 1);
        assert_eq!(sent[2]["clickCount"], 2);

        let mut calls = 0;
        let mut press_fails = |_: &str, _: Option<&BrowserInputParams>| {
            calls += 1;
            if calls == 1 {
                Err(BrowserInputError::new("press failed"))
            } else {
                Ok(Value::Null)
            }
        };
        assert_eq!(send_click(&mut press_fails, Point::default(), "left", 1).unwrap_err().message, "press failed");

        let mut both_fail = |_: &str, _: Option<&BrowserInputParams>| Err(BrowserInputError::new("boom"));
        assert_eq!(send_click(&mut both_fail, Point::default(), "left", 1).unwrap_err().message, "boom");
    }

    #[core::prelude::v1::test]
    fn detects_releasing_events() {
        let key_up = json!({ "type": "keyUp" }).as_object().unwrap().clone();
        let released = json!({ "type": "mouseReleased" }).as_object().unwrap().clone();
        let moved = json!({ "type": "mouseMoved" }).as_object().unwrap().clone();
        assert!(is_releasing_event("Input.dispatchKeyEvent", Some(&key_up)));
        assert!(is_releasing_event("Input.dispatchMouseEvent", Some(&released)));
        assert!(!is_releasing_event("Input.dispatchMouseEvent", Some(&moved)));
        assert!(!is_releasing_event("Input.dispatchMouseEvent", None));
    }

    #[core::prelude::v1::test]
    fn requires_ready_pages() {
        let mut host = FakeHost::default();
        let page = require_page(&mut host, "b1").unwrap();
        assert_eq!(page.webContentsId, 7);

        host.page = None;
        assert_eq!(require_page(&mut host, "b1").unwrap_err().code, "PAGE_NOT_READY");

        host.page = Some(BrowserPageInfo { localFile: true, ..Default::default() });
        let error = require_page(&mut host, "b1").unwrap_err();
        assert_eq!(error.code, "LOCAL_FILE_PAGE");
        assert_eq!(error.message, BROWSER_LOCAL_FILE_REFUSAL);

        host.page = Some(BrowserPageInfo { bounds: BrowserBounds { x: 0.0, y: 0.0, width: 0.0, height: 10.0 }, ..Default::default() });
        assert_eq!(require_page(&mut host, "b1").unwrap_err().message, "Browser page has no usable viewport.");
    }

    #[core::prelude::v1::test]
    fn isolated_maps_timeouts_and_keeps_script_errors() {
        let mut host = FakeHost::default();
        let page = host.page.clone().unwrap();
        host.script_results.push_back(Err(IsolatedFailure::Timeout));
        let error = isolated(&mut host, &page, "code", 10.0).unwrap_err();
        assert_eq!(error.code, "PAGE_NOT_READY");
        assert_eq!(error.message, SCRIPT_TIMEOUT_MESSAGE);
        assert_eq!(host.scripts.last().map(String::as_str), Some("code"));

        host.script_results.push_back(Err(IsolatedFailure::Rejected(BrowserPageError::new("STALE_ELEMENT", "gone"))));
        let error = isolated(&mut host, &page, "code", 10.0).unwrap_err();
        assert_eq!(error.code, "STALE_ELEMENT");

        host.script_results.push_back(Ok(json!({ "ok": true })));
        assert_eq!(isolated(&mut host, &page, "code", 10.0).unwrap(), json!({ "ok": true }));
    }

    #[core::prelude::v1::test]
    fn capture_deadline_aborts_and_times_out() {
        let mut deadline = CaptureDeadline::new(None);
        let fired = Rc::new(RefCell::new(0));
        let counter = fired.clone();
        deadline.on_expired(Rc::new(move || *counter.borrow_mut() += 1));
        deadline.expire();
        assert_eq!(*fired.borrow(), 1);
        assert_eq!(deadline.reason().unwrap().code, "PAGE_NOT_READY");
        // A second settle is ignored.
        deadline.expire();
        assert_eq!(*fired.borrow(), 1);
        assert_eq!(before_deadline::<()>(Err(BrowserPageError::new("X", "work failed")), &deadline).unwrap_err().code, "PAGE_NOT_READY");
        deadline.dispose();

        let signal = WaitAbortSignal::new();
        signal.abort();
        let deadline = CaptureDeadline::new(Some(&signal));
        assert_eq!(deadline.reason().unwrap().code, "OPERATION_ABORTED");
        let live = CaptureDeadline::new(Some(&WaitAbortSignal::new()));
        assert!(live.reason().is_none());
        assert_eq!(before_deadline(Ok(5), &live), Ok(5));
    }

    #[core::prelude::v1::test]
    fn captures_a_visual_snapshot() {
        let mut host = FakeHost::default();
        let position = json!({ "cssWidth": 800, "cssHeight": 600, "scrollX": 0, "scrollY": 0, "deviceScaleFactor": 2 });
        host.script_results.push_back(Ok(position.clone()));
        host.script_results.push_back(Ok(position));
        let snapshot = capture_browser_visual(&mut host, "tab-1", None, MAX_IMAGE_EDGE_PX).unwrap();
        assert!(snapshot.snapshotId.starts_with("visual-"));
        assert_eq!(snapshot.mimeType, Value::String("image/png".into()));
        assert_eq!((snapshot.width, snapshot.height), (100.0, 50.0));
        assert_eq!(snapshot.deviceScaleFactor, 2.0);
        assert_eq!(snapshot.viewport, json!({ "width": 800.0, "height": 600.0 }));
        assert!(snapshot.cropAvailable);
        assert_eq!(snapshot.data, base64_encode(&[1, 2, 3]));
        assert_eq!(host.scripts.len(), 2);
        // The stored record is reachable by the snapshot id.
        let owner = require_visual_snapshot(&mut host, "tab-1", &snapshot.snapshotId).unwrap();
        assert_eq!(owner.record.webContentsId, 7);
        assert_eq!(owner.record.cssWidth, 800.0);
        assert_eq!(owner.record.imageWidth, 100.0);
        // An unknown snapshot id is stale.
        assert_eq!(require_visual_snapshot(&mut host, "tab-1", "visual-missing").unwrap_err().code, "STALE_SNAPSHOT");
    }

    #[core::prelude::v1::test]
    fn capture_rejects_moved_pages_and_uncommitted_pages() {
        let mut host = FakeHost::default();
        host.script_results.push_back(Ok(json!({ "cssWidth": 800, "deviceScaleFactor": 1 })));
        host.script_results.push_back(Ok(json!({ "cssWidth": 700, "deviceScaleFactor": 1 })));
        let error = capture_browser_visual(&mut host, "tab-1", None, MAX_IMAGE_EDGE_PX).unwrap_err();
        assert_eq!(error.message, "Browser page moved while capturing the screenshot; capture again.");

        let mut host = FakeHost {
            page: Some(BrowserPageInfo {
                bounds: BrowserBounds { x: 0.0, y: 0.0, width: 800.0, height: 600.0 },
                committed: false,
                ..Default::default()
            }),
            ..Default::default()
        };
        let error = capture_browser_visual(&mut host, "tab-1", None, MAX_IMAGE_EDGE_PX).unwrap_err();
        assert_eq!(error.message, "Browser page is still navigating; capture again after it loads.");

        let mut host = FakeHost::default();
        host.image = Some(FakeImage { empty: true, size: ImageSize::default(), png: vec![] });
        host.script_results.push_back(Ok(json!({ "deviceScaleFactor": 1 })));
        host.script_results.push_back(Ok(json!({ "deviceScaleFactor": 1 })));
        let error = capture_browser_visual(&mut host, "tab-1", None, MAX_IMAGE_EDGE_PX).unwrap_err();
        assert_eq!(error.message, "Browser page produced an empty screenshot.");
    }

    #[core::prelude::v1::test]
    fn decodes_base64() {
        assert_eq!(base64_decode("YWJj"), Some(b"abc".to_vec()));
        assert_eq!(base64_decode("YQ=="), Some(b"a".to_vec()));
        assert_eq!(base64_decode("YWI"), Some(b"ab".to_vec()));
        assert_eq!(base64_decode(" YW Jj\n"), Some(b"abc".to_vec()));
        assert_eq!(base64_decode("Y"), None);
        assert_eq!(base64_decode("YQ*="), None);
    }

    #[core::prelude::v1::test]
    fn receipt_geometry_is_clamped_and_centered() {
        let crop = receipt_crop(Point { x: 1_000.0, y: 1_000.0 }, 1_200.0, 900.0).unwrap();
        assert_eq!(crop, ReceiptCrop { x: 720.0, y: 600.0, width: 480.0, height: 300.0 });
        let crop = receipt_crop(Point { x: 250.0, y: 10.0 }, 1_000.0, 800.0).unwrap();
        assert_eq!(crop, ReceiptCrop { x: 10.0, y: 0.0, width: 480.0, height: 300.0 });
        let crop = receipt_crop(Point { x: 10.0, y: 10.0 }, 200.0, 100.0).unwrap();
        assert_eq!(crop, ReceiptCrop { x: 0.0, y: 0.0, width: 200.0, height: 100.0 });
        assert_eq!(receipt_crop(Point::default(), 0.0, 100.0), None);
    }

    #[core::prelude::v1::test]
    fn receipt_frame_code_embeds_request() {
        let request = ReceiptFrameRequest {
            mode: "pointer".into(),
            point: Some(Point { x: 10.0, y: 20.5 }),
            target: Some(ElementRef::new("elements-1", "e2")),
        };
        let code = receipt_frame_code(&request);
        assert!(code.contains(r#"const request = {"mode":"pointer","point":{"x":10,"y":20.5},"target":{"snapshotId":"elements-1","ref":"e2"}};"#));
        assert!(code.contains(ELEMENT_STATE_ENTRIES));
        assert!(code.contains("if (++scanned > 30000) return true;"));
        assert!(code.contains("const width = Math.min(480, viewWidth), height = Math.min(300, viewHeight);"));
        let keyboard = ReceiptFrameRequest { mode: "keyboard".into(), point: None, target: None };
        assert!(receipt_frame_code(&keyboard).contains(r#"const request = {"mode":"keyboard"};"#));
    }

    #[core::prelude::v1::test]
    fn element_presentation_label_precedence() {
        assert_eq!(
            element_presentation_label(Some(" aria "), Some("label"), "value", true, Some("ph"), None, None, false, "inner"),
            "aria"
        );
        assert_eq!(
            element_presentation_label(Some("  "), Some("label"), "value", true, Some("ph"), None, None, false, "inner"),
            "label"
        );
        assert_eq!(
            element_presentation_label(None, None, "value", true, Some("ph"), None, None, false, "inner"),
            "value"
        );
        assert_eq!(
            element_presentation_label(None, None, "value", false, Some("ph"), None, None, false, "inner"),
            "ph"
        );
        assert_eq!(
            element_presentation_label(None, None, "", false, None, None, None, false, "  inner \n text  "),
            "inner text"
        );
        assert_eq!(
            element_presentation_label(None, None, "", false, None, None, None, true, "inner"),
            ""
        );
        let long = "x".repeat(120);
        assert_eq!(element_presentation_label(Some(&long), None, "", false, None, None, None, true, "").chars().count(), 80);
    }

    #[core::prelude::v1::test]
    fn maps_activity_targets() {
        let shown = json!({ "label": "Save", "rect": { "x": 1.0, "y": 2.0, "width": 3.0, "height": 4.0 } });
        let target = activity_target_from_presentation(&shown).unwrap();
        assert_eq!(target.label, "Save");
        assert_eq!(target.rect, BrowserElementBounds { x: 1.0, y: 2.0, width: 3.0, height: 4.0 });
        assert_eq!(activity_target_from_presentation(&Value::Null), None);
        assert_eq!(activity_target_from_presentation(&json!({ "label": 1 })), None);
        assert_eq!(
            activity_target_from_presentation(&json!({ "label": "x", "rect": { "x": 1 } })),
            None
        );
    }

    #[core::prelude::v1::test]
    fn element_command_code_selects_phases() {
        let request = json!({ "operation": "page.element.click", "snapshotId": "elements-1", "ref": "e1" });
        let prepare = element_command_code(&request, "prepare", None, None);
        assert!(prepare.starts_with("(() => {\n    const request = "));
        assert!(prepare.contains("const deadline = null;"));
        assert!(prepare.contains("if (false) {"));
        assert!(prepare.contains("const input = undefined;"));
        let guard = element_command_code(&request, "guard", Some(&json!("keyboard")), Some(1234.0));
        assert!(guard.contains("const deadline = 1234;"));
        assert!(guard.contains("if (true) {"));
        assert!(guard.contains("const input = \"keyboard\";"));
        let verify = element_command_code(&request, "verify", None, None);
        assert_eq!(verify.matches("if (true) {").count(), 1);
        let multi = element_command_code_multi(
            &request,
            Some(9.0),
            &[PhaseInsertion { phase: "guard", input: Some(&json!({ "x": 4, "y": 5 })) }, PhaseInsertion { phase: "verify", input: None }],
        );
        assert_eq!(multi.matches("if (true) {").count(), 2);
        assert!(multi.contains("const input = {\"x\":4,\"y\":5};"));
        assert!(multi.contains("const deadline = 9;"));
    }

    #[core::prelude::v1::test]
    fn parses_element_command_results() {
        let result = element_command_result(&json!({ "ok": true, "point": { "x": 3, "y": 4 }, "needsClick": false }));
        assert!(result.ok);
        assert_eq!(result.point, Some(Point { x: 3.0, y: 4.0 }));
        assert_eq!(result.needsClick, Some(false));
        assert_eq!(result.code, None);
        let failed = element_command_result(&json!({ "ok": false, "code": "STALE_ELEMENT", "message": "stale", "changed": true }));
        assert!(!failed.ok);
        assert_eq!(failed.code.as_deref(), Some("STALE_ELEMENT"));
        assert_eq!(failed.message.as_deref(), Some("stale"));
        assert_eq!(failed.changed, Some(true));
        assert_eq!(failed.point, None);
        assert!(element_command_result(&json!("text")).ok);
        assert!(!element_command_result(&Value::Null).ok);
    }

    #[core::prelude::v1::test]
    fn validates_element_snapshots() {
        let value = json!({ "snapshotId": "elements-1", "elements": [{ "ref": "e1" }], "scope": "viewport" });
        assert_eq!(validate_elements_snapshot(&value, "elements-1").unwrap(), value);
        let error = validate_elements_snapshot(&value, "elements-2").unwrap_err();
        assert_eq!(error.code, "INTERNAL_ERROR");
        assert_eq!(error.message, "Browser element snapshot returned an invalid result.");
        assert_eq!(validate_elements_snapshot(&json!({ "snapshotId": "s", "elements": {} }), "s").unwrap_err().code, "INTERNAL_ERROR");
        assert_eq!(validate_elements_snapshot(&Value::Null, "s").unwrap_err().code, "INTERNAL_ERROR");
    }

    #[core::prelude::v1::test]
    fn element_snapshot_code_embeds_options() {
        let code = element_snapshot_code("elements-9", &ElementSnapshotOptions { scope: "viewport".into(), filter: Some(ElementSnapshotFilter { role: Some("button".into()), text: None }) });
        assert!(code.contains("const snapshotId = \"elements-9\";"));
        assert!(code.contains("const limit = 2000;"));
        assert!(code.contains(r#"const options = {"scope":"viewport","filter":{"role":"button"}};"#));
        assert!(element_snapshot_code("s", &ElementSnapshotOptions::default()).contains(r#"const options = {"scope":"document"};"#));
    }

    #[core::prelude::v1::test]
    fn visual_probe_code_embeds_request() {
        let code = visual_target_probe_code("elements-1", Point { x: 10.0, y: 20.0 }, 48.0, Point { x: 2.0, y: 3.0 }, None);
        assert!(code.contains(r#"const request = {"snapshotId":"elements-1","point":{"x":10,"y":20},"radius":48,"scale":{"x":2,"y":3}};"#));
        let guarded = visual_target_probe_code("elements-1", Point { x: 1.0, y: 2.0 }, 48.0, Point { x: 1.0, y: 1.0 }, Some("e4"));
        assert!(guarded.contains(r#""guardRef":"e4""#));
    }

    #[core::prelude::v1::test]
    fn runs_page_input_scaling_css_points() {
        let mut host = FakeHost::default();
        host.page = Some(BrowserPageInfo { inputScale: 2.0, ..host.page.take().unwrap() });
        host.receipt_wanted = true;
        let mut validate = || Ok(());
        let mut params = serde_json::Map::new();
        params.insert("type".into(), json!("mousePressed"));
        params.insert("x".into(), json!(10));
        params.insert("y".into(), json!(20));
        run_page_input(&mut host, "b1", None, Some(&mut plain_validate(Some(&mut validate))), None, true, None, &mut |session| {
            session.send("Input.dispatchMouseEvent", Some(&params)).map_err(page_error_from_input)?;
            Ok(())
        })
        .unwrap();
        assert_eq!(host.active, vec![true, false]);
        assert_eq!(host.sent.len(), 1);
        let (method, sent) = &host.sent[0];
        assert_eq!(method, "Input.dispatchMouseEvent");
        let sent = sent.as_ref().unwrap();
        assert_eq!(sent["x"], 20);
        assert_eq!(sent["y"], 40);
        let receipt = host.last_receipt.as_deref().unwrap();
        // CSS coordinates keep the raw 10/20 point, serialized like `JSON.stringify`.
        assert!(receipt.contains(r#""point":{"x":10,"y":20}"#));
        assert!(receipt.contains(BROWSER_ELEMENT_SEMANTICS_SOURCE));
        assert!(receipt.contains(r#"["current-password","new-password","one-time-code","cc-number","cc-csc"]"#));
    }

    #[core::prelude::v1::test]
    fn runs_page_input_deactivates_after_failures() {
        let mut host = FakeHost::default();
        let error = run_page_input(&mut host, "b1", None, None, None, false, None, &mut |_| {
            Err(BrowserPageError::new("ELEMENT_NOT_FOUND", "missing"))
        })
        .unwrap_err();
        assert_eq!(error.code, "ELEMENT_NOT_FOUND");
        assert_eq!(host.active, vec![true, false]);

        let mut host = FakeHost::default();
        host.allowed = false;
        let error = run_page_input(&mut host, "b1", None, None, None, false, None, &mut |_| Ok(())).unwrap_err();
        assert_eq!(error.code, "INVALID_REQUEST");
        // The input is activated before the failing check and deactivated after.
        assert_eq!(host.active, vec![true, false]);
        let mut host = FakeHost::default();
        let signal = WaitAbortSignal::new();
        signal.abort();
        let error = run_page_input(&mut host, "b1", Some(&signal), None, None, false, None, &mut |_| Ok(())).unwrap_err();
        assert_eq!(error.code, "OPERATION_ABORTED");
        assert_eq!(host.active, vec![true, false]);
    }

    #[core::prelude::v1::test]
    fn pauses_with_abort_translation() {
        let mut host = FakeHost::default();
        pause_browser_input(&mut host, 16.0, None).unwrap();
        assert_eq!(host.delays, vec![16.0]);
        host.delay_failure = Some(BrowserPageError::new("PAGE_NOT_READY", "other"));
        assert_eq!(pause_browser_input(&mut host, 16.0, None).unwrap_err().code, "PAGE_NOT_READY");
        let signal = WaitAbortSignal::new();
        signal.abort();
        assert_eq!(pause_browser_input(&mut host, 16.0, Some(&signal)).unwrap_err().code, "OPERATION_ABORTED");
    }

    #[core::prelude::v1::test]
    fn maps_error_codes_between_input_and_page() {
        let input = input_error_from_page(BrowserPageError::new("STALE_ELEMENT", "gone"));
        assert_eq!(input.code, "STALE_ELEMENT");
        assert_eq!(input.message, "gone");
        let page = page_error_from_input(BrowserInputError::with_code("Browser operation was aborted.", "OPERATION_ABORTED"));
        assert_eq!(page.code, "OPERATION_ABORTED");
        assert_eq!(static_error_code("NOT_A_REAL_CODE"), "INTERNAL_ERROR");
    }

    #[core::prelude::v1::test]
    fn collapses_whitespace_like_js() {
        assert_eq!(collapse_whitespace("  a 
	 b  "), " a b ");
        assert_eq!(collapse_whitespace("x\u{00a0}y"), "x y");
    }

    #[core::prelude::v1::test]
    fn js_truthiness_matches_the_language() {
        assert!(!js_truthy(None));
        assert!(!js_truthy(Some(&Value::Null)));
        assert!(!js_truthy(Some(&json!(false))));
        assert!(!js_truthy(Some(&json!(0))));
        assert!(!js_truthy(Some(&json!(""))));
        assert!(js_truthy(Some(&json!(true))));
        assert!(js_truthy(Some(&json!(1))));
        assert!(js_truthy(Some(&json!("x"))));
        assert!(js_truthy(Some(&json!([]))));
        assert!(js_truthy(Some(&json!({}))));
    }
}
