//! Port of `apps/desktop/src/main/browser/browser-overlay.ts` (787 lines).
//!
//! The TS module owns one Electron `WebContentsView` overlay per main window:
//! it prewarms the view, forwards menu/dialog configs, routes activation and
//! dismissal requests, and keeps the dialog host-confirm handshake. Rust keeps
//! the portable half:
//!
//! - verbatim helpers: the anchor layout math
//!   ([`browser_overlay_position`] / [`browser_overlay_bounds`]), the model-menu
//!   height ([`model_overlay_max_height`]) and flyout layout
//!   ([`browser_model_overlay_layout`]), `hostContentSize`,
//!   `isBrowserViewportAnnotation` and `overlayUrl`;
//! - [`BrowserOverlayController`] carries the entry state machine
//!   (open/close/hide/finish, host confirm, activation routing, form
//!   submission) over the injectable [`BrowserOverlayHost`].
//!
//! Every `WebContents` / `BaseWindow` / `WebContentsView` touch is a host
//! method. Renderer/host traffic is modelled as the typed
//! [`BrowserOverlayViewMessage`] / [`BrowserOverlayHostMessage`] enums (the
//! same shape as `BrowserOverlayActionMsg` in `shared/browser-overlay.ts`).
//! `browserAnnotationViewBounds` is a host provider because its Rust twin is
//! still a manifest stub.
//!
//! Representation notes: the dialog `annotation` keeps the capture
//! (`BrowserAnnotationDetails.capture`) that this module reads, matching
//! `BrowserOverlayDialogData` in `shared/browser-overlay.rs`, and
//! `undefined` object fields are `Option::None` (typed Rust messages carry
//! the presence instead of a JSON `undefined`).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use url::Url;

use crate::apps::desktop::src::main::browser::browser_page_dialogs::NavigationDetails;
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-overlay.ts";
pub const TS_LINES: usize = 787;

pub const TS_FUNCTIONS: &[&str] = &["observeBrowserOverlayOutsidePointer", "isBrowserOverlayView", "attachBrowserOverlayWindow", "openBrowserOverlayMenu", "openBrowserOverlayDialog", "closeBrowserOverlayMenu", "closeBrowserOverlayDialog", "requestBrowserOverlayDialogDismiss", "requestBrowserOverlayHostConfirm", "resolveBrowserOverlayHostConfirm", "focusBrowserOverlay", "isBrowserOverlaySender", "markBrowserOverlayReady", "browserOverlayBounds", "modelOverlayMaxHeight", "browserModelOverlayLayout", "showBrowserOverlayRendered", "markBrowserOverlayHidden", "activateBrowserOverlayItem", "dismissBrowserOverlay", "submitBrowserOverlayForm", "destroyBrowserOverlay", "refreshBrowserAnnotationOverlay"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserOverlayPositionInput", "interface"),
    ("BrowserModelOverlayLayoutInput", "interface"),
    ("BrowserModelOverlayLayout", "interface"),
    ("MODEL_OVERLAY_MENU_WIDTH", "const"),
    ("MODEL_OVERLAY_MAX_HEIGHT", "const"),
    ("MODEL_OVERLAY_ANCHOR_OFFSET", "const"),
    ("MODEL_OVERLAY_FLYOUT_RESERVE_X", "const"),
    ("MODEL_OVERLAY_FLYOUT_RESERVE_TOP", "const"),
    ("MODEL_OVERLAY_FLYOUT_RESERVE_BOTTOM", "const"),
    ("observeBrowserOverlayOutsidePointer", "function"),
    ("isBrowserOverlayView", "function"),
    ("attachBrowserOverlayWindow", "function"),
    ("openBrowserOverlayMenu", "function"),
    ("openBrowserOverlayDialog", "function"),
    ("closeBrowserOverlayMenu", "function"),
    ("closeBrowserOverlayDialog", "function"),
    ("requestBrowserOverlayDialogDismiss", "function"),
    ("requestBrowserOverlayHostConfirm", "function"),
    ("resolveBrowserOverlayHostConfirm", "function"),
    ("focusBrowserOverlay", "function"),
    ("isBrowserOverlaySender", "function"),
    ("markBrowserOverlayReady", "function"),
    ("browserOverlayBounds", "function"),
    ("modelOverlayMaxHeight", "function"),
    ("browserModelOverlayLayout", "function"),
    ("showBrowserOverlayRendered", "function"),
    ("markBrowserOverlayHidden", "function"),
    ("activateBrowserOverlayItem", "function"),
    ("dismissBrowserOverlay", "function"),
    ("submitBrowserOverlayForm", "function"),
    ("destroyBrowserOverlay", "function"),
    ("refreshBrowserAnnotationOverlay", "function"),
];

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// `const PROVISIONAL_HEIGHT = 720` (the shared twin has the same value).
const PROVISIONAL_HEIGHT: f64 = BROWSER_OVERLAY_PROVISIONAL_HEIGHT as f64;
/// `const VIEWPORT_MARGIN = 8` (the shared twin has the same value).
const VIEWPORT_MARGIN: f64 = BROWSER_OVERLAY_VIEWPORT_MARGIN as f64;
/// `BROWSER_OVERLAY_GUTTER` (shared/browser-overlay.ts) as an `f64`.
const GUTTER: f64 = BROWSER_OVERLAY_GUTTER as f64;

pub const MODEL_OVERLAY_MENU_WIDTH: i64 = 240;
pub const MODEL_OVERLAY_MAX_HEIGHT: i64 = 480;
pub const MODEL_OVERLAY_ANCHOR_OFFSET: i64 = 8;
pub const MODEL_OVERLAY_FLYOUT_RESERVE_X: i64 = 244;
pub const MODEL_OVERLAY_FLYOUT_RESERVE_TOP: i64 = 260;
pub const MODEL_OVERLAY_FLYOUT_RESERVE_BOTTOM: i64 = 320;

/// `browser-overlay-preload.cjs`, joined onto `__dirname`.
pub const BROWSER_OVERLAY_PRELOAD_FILE: &str = "browser-overlay-preload.cjs";
/// The packaged overlay document (`app://renderer/browser-overlay.html`).
pub const BROWSER_OVERLAY_RENDERER_URL: &str = "app://renderer/browser-overlay.html";
/// `browserOverlayView.setBackgroundColor('#00000000')`.
pub const BROWSER_OVERLAY_BACKGROUND: &str = "#00000000";

// `IPC` channels used by this module. The `kimi:browser-overlay-*` constants
// that exist in `main/ipc/ipc-channels.rs` come from the prelude; these three
// are missing from the Rust twin of ipc-channels.ts, so they are mirrored here
// with the values from `apps/desktop/src/main/ipc/ipc-channels.ts`.
pub const BROWSER_OVERLAY_HOST_CONFIRM: &str = "kimi:browser-overlay-host-confirm";
pub const BROWSER_OVERLAY_HOST_CONFIRM_RESULT: &str = "kimi:browser-overlay-host-confirm-result";
pub const BROWSER_OVERLAY_DISMISS_REQUEST: &str = "kimi:browser-overlay-dismiss-request";

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

pub type BrowserOverlayWindowId = u64;
pub type BrowserOverlayViewId = u64;
pub type BrowserOverlayContentsId = u64;

/// The TS `BrowserOverlayMenuConfig['placement']` union.
pub type BrowserOverlayPlacement = str;
/// The TS `BrowserOverlayCloseReason` union.
pub type BrowserOverlayCloseReason = str;

/// `kind` discriminator of `BrowserOverlayConfig`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrowserOverlayKind {
    #[default]
    Menu,
    Dialog,
}

/// `BrowserOverlayViewport` from shared/browser-overlay.ts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserOverlayViewport {
    pub width: f64,
    pub height: f64,
}

/// `{ x: number; y: number }` of a shown menu.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuOffset {
    pub x: f64,
    pub y: f64,
}

/// `BrowserOverlayShown['menuFrame']`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuFrame {
    pub x: f64,
    pub y: f64,
    pub viewportWidth: f64,
    pub viewportHeight: f64,
}

/// `BrowserOverlayRendered`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserOverlayRendered {
    pub requestId: f64,
    pub width: f64,
    pub height: f64,
}

/// `BrowserOverlayVisibilityRequest`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserOverlayVisibilityRequest {
    pub requestId: f64,
}

/// `BrowserOverlayActivateRequest`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayActivateRequest {
    pub requestId: f64,
    pub itemId: String,
    pub modelAction: Option<Value>,
}

/// `BrowserOverlayDismissRequest`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayDismissRequest {
    pub requestId: f64,
    pub reason: String,
}

/// `BrowserOverlayHostConfirm` (`{ requestId, open }`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserOverlayHostConfirm {
    pub requestId: f64,
    pub open: bool,
}

/// `BrowserOverlayHostConfirmResult` (`{ requestId, confirmed }`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserOverlayHostConfirmResult {
    pub requestId: f64,
    pub confirmed: bool,
}

/// `BrowserOverlayFormAction`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayFormAction {
    pub requestId: f64,
    pub action: String,
    pub value: Option<String>,
    pub checked: Option<bool>,
}

/// `BrowserOverlayDialogConfig['input']`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayDialogInput {
    pub label: String,
    pub value: String,
    pub placeholder: Option<String>,
    pub readOnly: Option<bool>,
    pub singleLine: Option<bool>,
}

/// `BrowserOverlayDialogConfig['checkbox']`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayDialogCheckbox {
    pub label: String,
    pub checked: bool,
    pub disabled: Option<bool>,
}

/// `BrowserOverlayDialogConfig['auxiliary']`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayDialogAuxiliary {
    pub label: String,
    pub disabled: Option<bool>,
}

/// `BrowserOverlayDialogConfig['preview']`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayDialogPreview {
    pub src: String,
    pub alt: String,
}

/// The `webPreferences` passed to `new WebContentsView`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserOverlayWebPreferences {
    pub preload: String,
    pub contextIsolation: bool,
    pub nodeIntegration: bool,
    pub sandbox: bool,
}

impl Default for BrowserOverlayWebPreferences {
    fn default() -> Self {
        Self {
            preload: String::new(),
            contextIsolation: true,
            nodeIntegration: false,
            sandbox: true,
        }
    }
}

/// A listener target registered by this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BrowserOverlayTarget {
    HostWindow,
    HostContents,
    ViewContents(BrowserOverlayViewId),
    Contents(BrowserOverlayContentsId),
}

/// One listener body of this module, dispatched by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BrowserOverlayListener {
    HostDidStartNavigation,
    HostBlur,
    HostMove,
    HostResize,
    HostClosed,
    ViewWillNavigate,
    ViewDestroyed,
    ViewRenderProcessGone,
    OutsidePointerMouse,
}

/// Electron's `MouseInputEvent` as far as `before-mouse-event` uses it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MouseInputEvent {
    pub r#type: String,
}

/// `BrowserOverlayMenuRequest` (validated form).
#[derive(Clone, Debug)]
pub struct BrowserOverlayMenuRequest {
    pub menuId: String,
    pub anchor: BrowserBounds,
    pub placement: Option<String>,
    pub initialFocus: Option<String>,
    pub offset: Option<f64>,
    pub width: Option<f64>,
    pub maxHeight: Option<f64>,
    pub autoWidth: Option<bool>,
    pub preserveFocus: Option<bool>,
    pub submitOnCtrlEnter: Option<bool>,
    pub items: Vec<BrowserOverlayEntryData>,
    pub footerStart: Option<usize>,
    pub query: Option<String>,
    pub modelMenu: Option<Value>,
    pub refresh: Option<bool>,
}

impl Default for BrowserOverlayMenuRequest {
    fn default() -> Self {
        Self {
            menuId: String::new(),
            anchor: zero_bounds(),
            placement: None,
            initialFocus: None,
            offset: None,
            width: None,
            maxHeight: None,
            autoWidth: None,
            preserveFocus: None,
            submitOnCtrlEnter: None,
            items: Vec::new(),
            footerStart: None,
            query: None,
            modelMenu: None,
            refresh: None,
        }
    }
}

/// `BrowserOverlayDialogRequest` (validated form).
#[derive(Clone, Debug, Default)]
pub struct BrowserOverlayDialogRequest {
    pub dialogId: String,
    pub title: String,
    pub confirmLabel: String,
    pub cancelLabel: String,
    pub closeLabel: String,
    pub message: Option<String>,
    pub variant: Option<String>,
    pub loading: Option<bool>,
    pub initialFocus: Option<String>,
    pub anchor: Option<BrowserBounds>,
    pub boundary: Option<BrowserBounds>,
    pub annotation: Option<BrowserCaptureData>,
    pub placementSource: Option<String>,
    pub viewport: Option<BrowserOverlayViewport>,
    pub input: Option<BrowserOverlayDialogInput>,
    pub checkbox: Option<BrowserOverlayDialogCheckbox>,
    pub preview: Option<BrowserOverlayDialogPreview>,
    pub auxiliary: Option<BrowserOverlayDialogAuxiliary>,
    pub agent: Option<BrowserOverlayAgentMark>,
    pub singleAction: Option<bool>,
    pub files: Option<Vec<String>>,
    pub preserveFocus: Option<bool>,
    pub dismissible: Option<bool>,
}

/// `BrowserOverlayConfig = BrowserOverlayMenuConfig | BrowserOverlayDialogConfig`.
///
/// A single struct discriminated by `kind` mirrors the TS object shape; fields
/// that the TS union only carries for one kind stay `Option`/`None` otherwise.
#[derive(Clone, Debug, Default)]
pub struct BrowserOverlayConfig {
    pub kind: BrowserOverlayKind,
    pub requestId: f64,
    // menu fields
    pub menuId: Option<String>,
    pub anchor: Option<BrowserBounds>,
    pub placement: Option<String>,
    pub initialFocus: Option<String>,
    pub offset: Option<f64>,
    pub width: Option<f64>,
    pub minWidth: Option<f64>,
    pub maxHeight: Option<f64>,
    pub autoWidth: Option<bool>,
    pub preserveFocus: Option<bool>,
    pub submitOnCtrlEnter: Option<bool>,
    pub items: Option<Vec<BrowserOverlayEntryData>>,
    pub footerStart: Option<usize>,
    pub query: Option<String>,
    pub modelMenu: Option<Value>,
    // dialog fields
    pub dialogId: Option<String>,
    pub title: Option<String>,
    pub message: Option<String>,
    pub confirmLabel: Option<String>,
    pub cancelLabel: Option<String>,
    pub closeLabel: Option<String>,
    pub variant: Option<String>,
    pub loading: Option<bool>,
    pub dismissible: Option<bool>,
    pub boundary: Option<BrowserBounds>,
    pub annotation: Option<BrowserCaptureData>,
    pub placementSource: Option<String>,
    pub viewport: Option<BrowserOverlayViewport>,
    pub input: Option<BrowserOverlayDialogInput>,
    pub checkbox: Option<BrowserOverlayDialogCheckbox>,
    pub preview: Option<BrowserOverlayDialogPreview>,
    pub auxiliary: Option<BrowserOverlayDialogAuxiliary>,
    pub agent: Option<BrowserOverlayAgentMark>,
    pub singleAction: Option<bool>,
    pub files: Option<Vec<String>>,
}

impl BrowserOverlayConfig {
    /// `{ ...request, kind: 'menu', requestId }` for `openBrowserOverlayMenu`
    /// (the destructured `refresh` never reaches the config).
    pub fn menu(request: BrowserOverlayMenuRequest, request_id: f64) -> Self {
        Self {
            kind: BrowserOverlayKind::Menu,
            requestId: request_id,
            menuId: Some(request.menuId),
            anchor: Some(request.anchor),
            placement: request.placement,
            initialFocus: request.initialFocus,
            offset: request.offset,
            width: request.width,
            maxHeight: request.maxHeight,
            autoWidth: request.autoWidth,
            preserveFocus: request.preserveFocus,
            submitOnCtrlEnter: request.submitOnCtrlEnter,
            items: Some(request.items),
            footerStart: request.footerStart,
            query: request.query,
            modelMenu: request.modelMenu,
            ..Self::default()
        }
    }

    /// `{ ...request, kind: 'dialog', requestId }` for `openBrowserOverlayDialog`.
    pub fn dialog(request: BrowserOverlayDialogRequest, request_id: f64) -> Self {
        Self {
            kind: BrowserOverlayKind::Dialog,
            requestId: request_id,
            dialogId: Some(request.dialogId),
            title: Some(request.title),
            message: request.message,
            confirmLabel: Some(request.confirmLabel),
            cancelLabel: Some(request.cancelLabel),
            closeLabel: Some(request.closeLabel),
            variant: request.variant,
            loading: request.loading,
            dismissible: request.dismissible,
            anchor: request.anchor,
            boundary: request.boundary,
            annotation: request.annotation,
            placementSource: request.placementSource,
            viewport: request.viewport,
            input: request.input,
            checkbox: request.checkbox,
            preview: request.preview,
            auxiliary: request.auxiliary,
            agent: request.agent,
            singleAction: request.singleAction,
            files: request.files,
            preserveFocus: request.preserveFocus,
            ..Self::default()
        }
    }

    fn is_loading(&self) -> bool {
        self.loading == Some(true)
    }
}

/// `browserOverlayLayout` config: the `anchor` / `placement` / `offset` fields
/// it reads (a menu config or the shifted dialog anchor).
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserOverlayLayoutConfig {
    pub anchor: BrowserBounds,
    pub placement: Option<String>,
    pub offset: Option<f64>,
}

impl Default for BrowserOverlayLayoutConfig {
    fn default() -> Self {
        Self { anchor: zero_bounds(), placement: None, offset: None }
    }
}

/// `BrowserOverlayPositionInput`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayPositionInput {
    pub contentWidth: f64,
    pub contentHeight: f64,
    pub config: BrowserOverlayLayoutConfig,
    pub cardWidth: f64,
    pub cardHeight: f64,
    /// The TS default parameter `allowFlip = true`.
    pub allowFlip: Option<bool>,
}

/// `BrowserOverlayLayout`.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserOverlayLayout {
    pub bounds: BrowserBounds,
    pub placement: String,
}

impl Default for BrowserOverlayLayout {
    fn default() -> Self {
        Self { bounds: zero_bounds(), placement: String::new() }
    }
}

/// `BrowserModelOverlayLayoutInput`.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserModelOverlayLayoutInput {
    pub contentWidth: f64,
    pub contentHeight: f64,
    pub anchor: BrowserBounds,
    pub menuHeight: f64,
}

impl Default for BrowserModelOverlayLayoutInput {
    fn default() -> Self {
        Self { contentWidth: 0.0, contentHeight: 0.0, anchor: zero_bounds(), menuHeight: 0.0 }
    }
}

/// `BrowserModelOverlayLayout`.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserModelOverlayLayout {
    pub bounds: BrowserBounds,
    pub menuOffset: MenuOffset,
    pub menuBottom: Option<f64>,
    pub menuFrame: MenuFrame,
}

impl Default for BrowserModelOverlayLayout {
    fn default() -> Self {
        Self { bounds: zero_bounds(), menuOffset: MenuOffset::default(), menuBottom: None, menuFrame: MenuFrame::default() }
    }
}

/// `BrowserOverlayShown` (`menuOffset` / `menuBottom` / `menuFrame` only for
/// the model menu).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayShown {
    pub requestId: f64,
    pub placement: Option<String>,
    pub menuOffset: Option<MenuOffset>,
    pub menuBottom: Option<f64>,
    pub menuFrame: Option<MenuFrame>,
}

/// Messages this module sends to the host renderer (main → host window).
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserOverlayHostMessage {
    MenuClosed { menuId: String, reason: String },
    DialogClosed { dialogId: String, reason: String },
    Action { menuId: String, itemId: String, keepOpen: bool, modelAction: Option<Value> },
    DialogAction { dialogId: String, action: String, value: Option<String>, checked: Option<bool> },
    HostConfirm { requestId: f64, open: bool },
}

/// Messages this module sends to the overlay renderer (main → overlay view).
#[derive(Clone, Debug)]
pub enum BrowserOverlayViewMessage {
    Config(BrowserOverlayConfig),
    Hide { requestId: f64 },
    Shown(BrowserOverlayShown),
    DismissRequest { requestId: f64, reason: String },
    HostConfirmResult { requestId: f64, confirmed: bool },
}

/// `BrowserOverlayEntry`.
#[derive(Clone, Debug, Default)]
pub struct BrowserOverlayEntry {
    pub host: BrowserOverlayWindowId,
    pub view: BrowserOverlayViewId,
    pub ready: bool,
    pub zoom: f64,
    pub disposed: bool,
    pub visible: bool,
    pub nextRequestId: f64,
    pub current: Option<BrowserOverlayConfig>,
    pub closingRequestId: Option<f64>,
    pub hostConfirmRequestId: Option<f64>,
    pub restoreFocusOnHide: bool,
    pub initialUrl: String,
}

fn zero_bounds() -> BrowserBounds {
    BrowserBounds { x: 0.0, y: 0.0, width: 0.0, height: 0.0 }
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/// `overlayUrl`: packaged builds always use the bundled document; development
/// resolves `browser-overlay.html` against `rendererDevBase(...)`.
pub fn overlay_url(is_packaged: bool, dev_url: Option<&str>) -> String {
    let dev_base = if is_packaged { None } else { renderer_dev_base(dev_url) };
    match dev_base {
        None => BROWSER_OVERLAY_RENDERER_URL.to_string(),
        Some(base) => match Url::parse(&base).and_then(|base| base.join("browser-overlay.html")) {
            Ok(url) => url.to_string(),
            Err(_) => BROWSER_OVERLAY_RENDERER_URL.to_string(),
        },
    }
}

/// `join(__dirname, 'browser-overlay-preload.cjs')`.
pub fn browser_overlay_preload_path(directory: &str) -> String {
    PathBuf::from(directory).join(BROWSER_OVERLAY_PRELOAD_FILE).to_string_lossy().into_owned()
}

/// `hostContentSize(host, preferred?)`: preferred viewport, then the content
/// size, the root content view bounds, the content bounds and finally the
/// window bounds (each fallback requires a positive size).
pub fn host_content_size(host: &impl BrowserOverlayHost, preferred: Option<BrowserOverlayViewport>) -> (f64, f64) {
    if let Some(preferred) = preferred {
        return (preferred.width, preferred.height);
    }
    let size = host.content_size();
    if size.0 > 0.0 && size.1 > 0.0 {
        return size;
    }
    let root_bounds = host.content_view_bounds();
    if root_bounds.width > 0.0 && root_bounds.height > 0.0 {
        return (root_bounds.width, root_bounds.height);
    }
    let content_bounds = host.content_bounds();
    if content_bounds.width > 0.0 && content_bounds.height > 0.0 {
        return (content_bounds.width, content_bounds.height);
    }
    let window_bounds = host.window_bounds();
    (window_bounds.width.max(1.0), window_bounds.height.max(1.0))
}

/// `isBrowserViewportAnnotation`: a dialog annotation not anchored to the page.
pub fn is_browser_viewport_annotation(config: &BrowserOverlayConfig) -> bool {
    config.kind == BrowserOverlayKind::Dialog
        && config.annotation.is_some()
        && config.placementSource.as_deref() != Some("anchor")
}

/// `browserOverlayLayout`: place the card beside the anchor, flip when the
/// preferred side does not fit, clamp to the viewport and return the bounds
/// including the transparent shadow gutter.
///
/// Named `browser_overlay_position` because the shared twin
/// (`shared/browser-overlay.rs`, also in the prelude) already owns
/// `browser_overlay_layout` with a different signature.
pub fn browser_overlay_position(input: &BrowserOverlayPositionInput) -> BrowserOverlayLayout {
    let margin = VIEWPORT_MARGIN.max(GUTTER);
    let placement = input.config.placement.clone().unwrap_or_else(|| "bottom-end".to_string());
    let offset = input.config.offset.unwrap_or(4.0);
    let end_aligned = placement.ends_with("-end");
    let prefers_bottom = placement.starts_with("bottom-");
    let mut resolved_placement = placement;
    let mut card_x = if end_aligned {
        input.config.anchor.x + input.config.anchor.width - input.cardWidth
    } else {
        input.config.anchor.x
    };
    let below_y = input.config.anchor.y + input.config.anchor.height + offset;
    let above_y = input.config.anchor.y - input.cardHeight - offset;
    let mut card_y = if prefers_bottom { below_y } else { above_y };
    let preferred_fits = card_y >= margin && card_y + input.cardHeight <= input.contentHeight - margin;
    if input.allowFlip.unwrap_or(true) && !preferred_fits {
        let alternate_y = if prefers_bottom { above_y } else { below_y };
        let alternate_fits = alternate_y >= margin && alternate_y + input.cardHeight <= input.contentHeight - margin;
        if alternate_fits {
            card_y = alternate_y;
            resolved_placement = format!(
                "{}-{}",
                if prefers_bottom { "top" } else { "bottom" },
                if end_aligned { "end" } else { "start" }
            );
        }
    }
    card_x = card_x.max(margin).min((input.contentWidth - margin - input.cardWidth).max(margin));
    card_y = card_y.max(margin).min((input.contentHeight - margin - input.cardHeight).max(margin));
    let x = (card_x - GUTTER).max(0.0);
    let y = (card_y - GUTTER).max(0.0);
    BrowserOverlayLayout {
        placement: resolved_placement,
        bounds: BrowserBounds {
            x,
            y,
            width: (input.contentWidth - x).min(input.cardWidth + GUTTER * 2.0),
            height: (input.contentHeight - y).min(input.cardHeight + GUTTER * 2.0),
        },
    }
}

/// `browserOverlayBounds`.
pub fn browser_overlay_bounds(input: &BrowserOverlayPositionInput) -> BrowserBounds {
    browser_overlay_position(input).bounds
}

/// `modelOverlayMaxHeight`: `max(96, min(480, anchor.y - 16, contentHeight - 16))`.
pub fn model_overlay_max_height(anchor_y: f64, content_height: f64) -> f64 {
    let available_above = (anchor_y - VIEWPORT_MARGIN * 2.0).floor();
    96.0f64.max(
        (MODEL_OVERLAY_MAX_HEIGHT as f64)
            .min(available_above)
            .min((content_height - VIEWPORT_MARGIN * 2.0).floor()),
    )
}

/// `browserModelOverlayLayout`: reserve the flyout space around the model menu.
pub fn browser_model_overlay_layout(input: &BrowserModelOverlayLayoutInput) -> BrowserModelOverlayLayout {
    let content_width = input.contentWidth;
    let content_height = input.contentHeight;
    let anchor = &input.anchor;
    let menu_width = MODEL_OVERLAY_MENU_WIDTH as f64;
    let max_height = model_overlay_max_height(anchor.y, content_height);
    let menu_height = 1.0f64.max(input.menuHeight.min(max_height));
    let max_menu_x = VIEWPORT_MARGIN.max(content_width - VIEWPORT_MARGIN - menu_width);
    let menu_x = VIEWPORT_MARGIN.max(anchor.x + anchor.width - menu_width).min(max_menu_x);
    let menu_y = VIEWPORT_MARGIN
        .max(anchor.y - MODEL_OVERLAY_ANCHOR_OFFSET as f64 - menu_height)
        .min(VIEWPORT_MARGIN.max(content_height - VIEWPORT_MARGIN - menu_height));
    let highest_menu_y = VIEWPORT_MARGIN
        .max(anchor.y - MODEL_OVERLAY_ANCHOR_OFFSET as f64 - max_height)
        .min(VIEWPORT_MARGIN.max(content_height - VIEWPORT_MARGIN - max_height));
    let x = 0.0f64.max((menu_x - MODEL_OVERLAY_FLYOUT_RESERVE_X as f64 - GUTTER).floor());
    let y = 0.0f64.max((highest_menu_y - MODEL_OVERLAY_FLYOUT_RESERVE_TOP as f64 - GUTTER).floor());
    let right = content_width.min((menu_x + menu_width + MODEL_OVERLAY_FLYOUT_RESERVE_X as f64 + GUTTER).ceil());
    let bottom_anchor = (anchor.y - MODEL_OVERLAY_ANCHOR_OFFSET as f64).max(highest_menu_y + max_height);
    let bottom = content_height.min((bottom_anchor + MODEL_OVERLAY_FLYOUT_RESERVE_BOTTOM as f64 + GUTTER).ceil());
    let top_clamped =
        menu_y <= VIEWPORT_MARGIN && anchor.y - MODEL_OVERLAY_ANCHOR_OFFSET as f64 - menu_height < VIEWPORT_MARGIN;
    let menu_bottom = if top_clamped { None } else { Some(bottom - (anchor.y - MODEL_OVERLAY_ANCHOR_OFFSET as f64)) };
    BrowserModelOverlayLayout {
        bounds: BrowserBounds { x, y, width: 1.0f64.max(right - x), height: 1.0f64.max(bottom - y) },
        menuOffset: MenuOffset { x: menu_x - x, y: menu_y - y },
        menuBottom: menu_bottom,
        menuFrame: MenuFrame { x: menu_x, y: menu_y, viewportWidth: content_width, viewportHeight: content_height },
    }
}

/// `JSON.stringify(value)` comparison used by `refreshBrowserAnnotationOverlay`
/// (`undefined` stays the literal `"undefined"`).
fn json_stringify_bounds(bounds: Option<&BrowserBounds>) -> String {
    match bounds {
        None => "undefined".to_string(),
        Some(bounds) => json!({
            "x": bounds.x,
            "y": bounds.y,
            "width": bounds.width,
            "height": bounds.height,
        })
        .to_string(),
    }
}

// ---------------------------------------------------------------------------
// Host trait
// ---------------------------------------------------------------------------

/// The `MainWindow` / `WebContents` / `WebContentsView` surface this module
/// touches. The embedding host dispatches the listeners registered through
/// [`BrowserOverlayHost::listen`] to the matching
/// [`BrowserOverlayController`] handler.
pub trait BrowserOverlayHost {
    // Main window.
    fn host_is_destroyed(&self) -> bool;
    fn host_contents_is_destroyed(&self) -> bool;
    fn host_is_focused(&self) -> bool;
    fn focus_host(&mut self);
    fn host_zoom_factor(&self) -> f64;
    fn content_size(&self) -> (f64, f64);
    fn content_view_bounds(&self) -> BrowserBounds;
    fn content_bounds(&self) -> BrowserBounds;
    fn window_bounds(&self) -> BrowserBounds;
    fn add_child_view(&mut self, view: BrowserOverlayViewId);
    fn remove_child_view(&mut self, view: BrowserOverlayViewId);
    fn send_to_host(&mut self, message: BrowserOverlayHostMessage);
    fn listen(&mut self, target: BrowserOverlayTarget, listener: BrowserOverlayListener, once: bool);

    // Overlay WebContentsView.
    fn create_overlay_view(&mut self, preferences: &BrowserOverlayWebPreferences) -> BrowserOverlayViewId;
    fn view_contents(&self, view: BrowserOverlayViewId) -> BrowserOverlayContentsId;
    fn view_set_background_color(&mut self, view: BrowserOverlayViewId, color: &str);
    fn view_set_visible(&mut self, view: BrowserOverlayViewId, visible: bool);
    fn view_set_bounds(&mut self, view: BrowserOverlayViewId, bounds: BrowserBounds);
    fn view_get_bounds(&self, view: BrowserOverlayViewId) -> BrowserBounds;
    fn view_set_zoom_factor(&mut self, view: BrowserOverlayViewId, factor: f64);
    fn view_focus(&mut self, view: BrowserOverlayViewId);
    fn view_is_focused(&self, view: BrowserOverlayViewId) -> bool;
    fn view_close(&mut self, view: BrowserOverlayViewId);
    fn view_send(&mut self, view: BrowserOverlayViewId, message: BrowserOverlayViewMessage);
    fn view_set_window_open_handler(&mut self, view: BrowserOverlayViewId);
    fn view_load_url(&mut self, view: BrowserOverlayViewId, url: &str) -> Result<(), String>;

    // Arbitrary contents (the outside-pointer observation).
    fn contents_is_destroyed(&self, contents: BrowserOverlayContentsId) -> bool;

    // app / env / providers.
    fn is_packaged(&self) -> bool;
    fn renderer_dev_url(&self) -> Option<String>;
    fn preload_directory(&self) -> String;
    fn annotation_view_bounds(&mut self, binding_id: &str) -> Option<BrowserBounds>;
}

#[derive(Default)]
pub struct DesktopBrowserOverlayHost {
    pub next_view_id: u64,
    pub host_focused: bool,
    pub host_zoom: f64,
    pub host_size: (f64, f64),
    pub bounds_map: std::collections::BTreeMap<BrowserOverlayViewId, BrowserBounds>,
}

impl BrowserOverlayHost for DesktopBrowserOverlayHost {
    fn host_is_destroyed(&self) -> bool { false }
    fn host_contents_is_destroyed(&self) -> bool { false }
    fn host_is_focused(&self) -> bool { self.host_focused }
    fn focus_host(&mut self) { self.host_focused = true; }
    fn host_zoom_factor(&self) -> f64 { if self.host_zoom > 0.0 { self.host_zoom } else { 1.0 } }
    fn content_size(&self) -> (f64, f64) { self.host_size }
    fn content_view_bounds(&self) -> BrowserBounds {
        BrowserBounds { x: 0.0, y: 0.0, width: self.host_size.0, height: self.host_size.1 }
    }
    fn content_bounds(&self) -> BrowserBounds { self.content_view_bounds() }
    fn window_bounds(&self) -> BrowserBounds { self.content_view_bounds() }
    fn add_child_view(&mut self, _view: BrowserOverlayViewId) {}
    fn remove_child_view(&mut self, _view: BrowserOverlayViewId) {}
    fn send_to_host(&mut self, _message: BrowserOverlayHostMessage) {}
    fn listen(&mut self, _target: BrowserOverlayTarget, _listener: BrowserOverlayListener, _once: bool) {}
    fn create_overlay_view(&mut self, _preferences: &BrowserOverlayWebPreferences) -> BrowserOverlayViewId {
        self.next_view_id += 1;
        self.next_view_id
    }
    fn view_contents(&self, view: BrowserOverlayViewId) -> BrowserOverlayContentsId {
        view
    }
    fn view_set_background_color(&mut self, _view: BrowserOverlayViewId, _color: &str) {}
    fn view_set_visible(&mut self, _view: BrowserOverlayViewId, _visible: bool) {}
    fn view_set_bounds(&mut self, view: BrowserOverlayViewId, bounds: BrowserBounds) {
        self.bounds_map.insert(view, bounds);
    }
    fn view_get_bounds(&self, view: BrowserOverlayViewId) -> BrowserBounds {
        self.bounds_map.get(&view).cloned().unwrap_or(BrowserBounds { x: 0.0, y: 0.0, width: 0.0, height: 0.0 })
    }
    fn view_set_zoom_factor(&mut self, _view: BrowserOverlayViewId, _factor: f64) {}
    fn view_focus(&mut self, _view: BrowserOverlayViewId) {}
    fn view_is_focused(&self, _view: BrowserOverlayViewId) -> bool { false }
    fn view_close(&mut self, view: BrowserOverlayViewId) { self.bounds_map.remove(&view); }
    fn view_send(&mut self, _view: BrowserOverlayViewId, _message: BrowserOverlayViewMessage) {}
    fn view_set_window_open_handler(&mut self, _view: BrowserOverlayViewId) {}
    fn view_load_url(&mut self, _view: BrowserOverlayViewId, _url: &str) -> Result<(), String> { Ok(()) }
    fn contents_is_destroyed(&self, _contents: BrowserOverlayContentsId) -> bool { false }
    fn is_packaged(&self) -> bool { !cfg!(debug_assertions) }
    fn renderer_dev_url(&self) -> Option<String> {
        std::env::var("KIMI_RENDERER_URL").ok().filter(|s| !s.is_empty())
    }
    fn preload_directory(&self) -> String { String::new() }
    fn annotation_view_bounds(&mut self, _binding_id: &str) -> Option<BrowserBounds> { None }
}

// ---------------------------------------------------------------------------
// Controller
// ---------------------------------------------------------------------------

/// Module state of `browser-overlay.ts`: `hostWindow`, `overlayEntry` and
/// `outsidePointerContents`, over one [`BrowserOverlayHost`].
pub struct BrowserOverlayController<H: BrowserOverlayHost> {
    pub host: H,
    host_window: Option<BrowserOverlayWindowId>,
    pub entry: Option<BrowserOverlayEntry>,
    outside_pointer_contents: HashSet<BrowserOverlayContentsId>,
    outside_pointer_surfaces: HashMap<BrowserOverlayContentsId, Rc<dyn Fn() -> bool>>,
}

impl<H: BrowserOverlayHost> BrowserOverlayController<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            host_window: None,
            entry: None,
            outside_pointer_contents: HashSet::new(),
            outside_pointer_surfaces: HashMap::new(),
        }
    }

    fn live_host(&self) -> bool {
        self.host_window.is_some() && !self.host.host_is_destroyed()
    }

    /// `liveEntry()`: destroy the entry when its host or view contents died.
    fn live_entry(&mut self) -> bool {
        let Some(entry) = self.entry.as_ref() else {
            return false;
        };
        let contents = self.host.view_contents(entry.view);
        if self.host.host_is_destroyed() || self.host.contents_is_destroyed(contents) {
            self.destroy_entry("host-closed");
            return false;
        }
        true
    }

    fn current(&self) -> Option<&BrowserOverlayConfig> {
        self.entry.as_ref().and_then(|entry| entry.current.as_ref())
    }

    fn send_to_host(&mut self, message: BrowserOverlayHostMessage) {
        if !self.live_host() {
            return;
        }
        self.host.send_to_host(message);
    }

    /// `sendClosed(config, reason)`.
    fn send_closed(&mut self, config: &BrowserOverlayConfig, reason: &str) {
        if config.kind == BrowserOverlayKind::Dialog {
            let dialog_id = config.dialogId.clone().unwrap_or_default();
            self.send_to_host(BrowserOverlayHostMessage::DialogClosed { dialogId: dialog_id, reason: reason.to_string() });
        } else {
            let menu_id = config.menuId.clone().unwrap_or_default();
            self.send_to_host(BrowserOverlayHostMessage::MenuClosed { menuId: menu_id, reason: reason.to_string() });
        }
    }

    /// `syncOverlayVisibility(entry)`.
    fn sync_overlay_visibility(&mut self) {
        let Some(entry) = self.entry.as_ref() else {
            return;
        };
        let visible = entry.visible && entry.hostConfirmRequestId.is_none();
        self.host.view_set_visible(entry.view, visible);
    }

    /// `clearHostConfirm(entry)`.
    fn clear_host_confirm(&mut self, entry: &mut BrowserOverlayEntry) -> Option<f64> {
        let request_id = entry.hostConfirmRequestId?;
        entry.hostConfirmRequestId = None;
        if self.live_host() && !self.host.host_contents_is_destroyed() {
            self.host.send_to_host(BrowserOverlayHostMessage::HostConfirm { requestId: request_id, open: false });
        }
        Some(request_id)
    }

    /// `hideEntry(entry, reason, animate = true)`.
    fn hide_entry(&mut self, reason: &str, animate: bool) {
        let Some(mut entry) = self.entry.take() else {
            return;
        };
        let Some(current) = entry.current.clone() else {
            self.entry = Some(entry);
            return;
        };
        let request_id = current.requestId;
        let had_host_confirm = self.clear_host_confirm(&mut entry).is_some();
        entry.current = None;
        entry.closingRequestId = Some(request_id);
        let dialog_keeps_focus =
            current.kind == BrowserOverlayKind::Dialog && current.preserveFocus == Some(true) && current.anchor.is_some();
        entry.restoreFocusOnHide = !dialog_keeps_focus
            && matches!(reason, "action" | "escape" | "dismiss" | "programmatic");
        self.send_closed(&current, reason);
        let contents = self.host.view_contents(entry.view);
        if animate && !had_host_confirm && entry.ready && entry.visible && !self.host.contents_is_destroyed(contents) {
            self.host.view_send(entry.view, BrowserOverlayViewMessage::Hide { requestId: request_id });
            self.entry = Some(entry);
            return;
        }
        finish_hide_entry(&mut self.host, &mut entry, request_id);
        self.entry = Some(entry);
    }

    /// `markBrowserOverlayHidden(contents, payload)`: the renderer finished the
    /// hide animation.
    pub fn mark_hidden(&mut self, contents: BrowserOverlayContentsId, payload: BrowserOverlayVisibilityRequest) {
        if !self.live_entry() {
            return;
        }
        let view = self.entry.as_ref().unwrap().view;
        if self.host.view_contents(view) != contents {
            return;
        }
        let Some(mut entry) = self.entry.take() else {
            return;
        };
        finish_hide_entry(&mut self.host, &mut entry, payload.requestId);
        self.entry = Some(entry);
    }

    /// `destroyEntry(entry?, reason = 'host-closed')`.
    fn destroy_entry(&mut self, reason: &str) {
        let Some(mut entry) = self.entry.take() else {
            return;
        };
        if entry.disposed {
            self.entry = Some(entry);
            return;
        }
        entry.disposed = true;
        if let Some(current) = entry.current.clone() {
            if !self.host.host_is_destroyed() && !self.host.host_contents_is_destroyed() {
                self.send_closed(&current, reason);
            }
        }
        self.clear_host_confirm(&mut entry);
        entry.current = None;
        entry.closingRequestId = None;
        entry.visible = false;
        self.host.view_set_visible(entry.view, false);
        if !self.host.host_is_destroyed() {
            self.host.remove_child_view(entry.view);
        }
        let contents = self.host.view_contents(entry.view);
        if !self.host.contents_is_destroyed(contents) {
            self.host.view_close(entry.view);
        }
    }

    /// `flushConfig(entry)`: push the config and the layout-derived bounds.
    fn flush_config(&mut self) {
        let Some(mut entry) = self.entry.take() else {
            return;
        };
        let contents = self.host.view_contents(entry.view);
        let Some(kind) = entry.current.as_ref().map(|config| config.kind) else {
            self.entry = Some(entry);
            return;
        };
        if !entry.ready || self.host.contents_is_destroyed(contents) {
            self.entry = Some(entry);
            return;
        }
        let zoom = if kind == BrowserOverlayKind::Menu { self.host.host_zoom_factor() } else { 1.0 };
        entry.zoom = zoom;
        let view = entry.view;
        self.host.view_set_zoom_factor(view, zoom);
        let current = entry.current.as_mut().unwrap();
        if current.kind == BrowserOverlayKind::Dialog {
            let browser_confined = is_browser_viewport_annotation(current);
            if browser_confined {
                let binding = current
                    .annotation
                    .as_ref()
                    .map(|annotation| annotation.binding_id().to_string())
                    .unwrap_or_default();
                current.boundary = self.host.annotation_view_bounds(&binding);
            }
            let size = host_content_size(&self.host, current.viewport);
            if browser_confined && current.anchor.is_some() {
                let bounds = current
                    .boundary
                    .clone()
                    .unwrap_or_else(|| BrowserBounds { x: 0.0, y: 0.0, width: size.0, height: size.1 });
                self.host.view_set_bounds(view, bounds);
            } else if !entry.visible || current.annotation.is_none() {
                let bounds = if current.anchor.is_none() && current.boundary.is_some() {
                    current.boundary.clone().unwrap()
                } else {
                    BrowserBounds {
                        x: 0.0,
                        y: 0.0,
                        width: if current.anchor.is_none() { size.0 } else { PROVISIONAL_HEIGHT.min(size.0) },
                        height: if current.anchor.is_none() { size.1 } else { PROVISIONAL_HEIGHT.min(size.1) },
                    }
                };
                self.host.view_set_bounds(view, bounds);
            }
            let visible = entry.hostConfirmRequestId.is_none();
            self.host.view_set_visible(view, visible);
        } else {
            let (raw_width, raw_height) = host_content_size(&self.host, None);
            let content_width = raw_width / entry.zoom;
            let content_height = raw_height / entry.zoom;
            if current.modelMenu.is_some() {
                current.minWidth = Some(MODEL_OVERLAY_MENU_WIDTH as f64);
                current.width = Some(MODEL_OVERLAY_MENU_WIDTH as f64);
                current.autoWidth = Some(false);
                current.offset = Some(MODEL_OVERLAY_ANCHOR_OFFSET as f64);
                let anchor_y = current.anchor.as_ref().map(|anchor| anchor.y).unwrap_or(0.0);
                let max_height = model_overlay_max_height(anchor_y, content_height);
                current.maxHeight = Some(max_height);
                if !entry.visible {
                    let provisional_width = content_width.min(
                        MODEL_OVERLAY_MENU_WIDTH as f64 + (MODEL_OVERLAY_FLYOUT_RESERVE_X as f64 + GUTTER) * 2.0,
                    );
                    let provisional_height = content_height.min(
                        max_height
                            + MODEL_OVERLAY_FLYOUT_RESERVE_TOP as f64
                            + MODEL_OVERLAY_FLYOUT_RESERVE_BOTTOM as f64
                            + GUTTER * 2.0,
                    );
                    self.host.view_set_bounds(
                        view,
                        BrowserBounds {
                            x: 0.0,
                            y: 0.0,
                            width: (provisional_width * entry.zoom).ceil(),
                            height: (provisional_height * entry.zoom).ceil(),
                        },
                    );
                }
            } else {
                let max_width = 1.0f64.max(content_width - GUTTER * 2.0);
                let min_width = current.minWidth.or(current.width).unwrap_or(220.0).min(max_width);
                current.minWidth = Some(min_width);
                current.width = Some(if current.autoWidth == Some(true) { max_width } else { min_width });
                let capped = current
                    .maxHeight
                    .unwrap_or(PROVISIONAL_HEIGHT)
                    .min(PROVISIONAL_HEIGHT)
                    .min(content_height - GUTTER * 2.0);
                current.maxHeight = Some(1.0f64.max(capped));
                let width = current.width.unwrap() + GUTTER * 2.0;
                if !entry.visible {
                    let max_height = current.maxHeight.unwrap();
                    self.host.view_set_bounds(
                        view,
                        BrowserBounds {
                            x: 0.0,
                            y: 0.0,
                            width: (width * entry.zoom).ceil(),
                            height: ((max_height + GUTTER * 2.0) * entry.zoom).ceil(),
                        },
                    );
                }
            }
        }
        let message = BrowserOverlayViewMessage::Config(current.clone());
        self.host.view_send(view, message);
        self.entry = Some(entry);
    }

    /// `ensureEntry()`: prewarm the transparent, isolated overlay view.
    fn ensure_entry(&mut self) {
        if self.live_entry() {
            return;
        }
        if !self.live_host() {
            panic!("browser-overlay: main window is unavailable");
        }
        let initial_url = overlay_url(self.host.is_packaged(), self.host.renderer_dev_url().as_deref());
        let preferences = BrowserOverlayWebPreferences {
            preload: browser_overlay_preload_path(&self.host.preload_directory()),
            ..BrowserOverlayWebPreferences::default()
        };
        let view = self.host.create_overlay_view(&preferences);
        self.host.view_set_background_color(view, BROWSER_OVERLAY_BACKGROUND);
        self.host.view_set_visible(view, false);
        self.host.view_set_bounds(view, BrowserBounds { x: 0.0, y: 0.0, width: 1.0, height: 1.0 });
        self.host.add_child_view(view);
        let entry = BrowserOverlayEntry {
            host: self.host_window.unwrap_or(0),
            view,
            ready: false,
            zoom: 1.0,
            disposed: false,
            visible: false,
            nextRequestId: 0.0,
            current: None,
            closingRequestId: None,
            hostConfirmRequestId: None,
            restoreFocusOnHide: false,
            initialUrl: initial_url.clone(),
        };
        self.entry = Some(entry);
        self.host.view_set_window_open_handler(view);
        self.host.listen(BrowserOverlayTarget::ViewContents(view), BrowserOverlayListener::ViewWillNavigate, false);
        self.host.listen(BrowserOverlayTarget::ViewContents(view), BrowserOverlayListener::ViewDestroyed, true);
        self.host.listen(BrowserOverlayTarget::ViewContents(view), BrowserOverlayListener::ViewRenderProcessGone, false);
        if let Err(error) = self.host.view_load_url(view, &initial_url) {
            crate::apps::desktop::src::main::diagnostics::log::error(&format!("[kimi-desktop] browser overlay failed to load: {error}"), None);
            self.destroy_entry("replaced");
        }
    }

    // --- public API, named after the TS functions ---------------------------

    /// `observeBrowserOverlayOutsidePointer(contents, isUserSurface = () => true)`.
    pub fn observe_outside_pointer(&mut self, contents: BrowserOverlayContentsId, is_user_surface: Option<Rc<dyn Fn() -> bool>>) {
        if self.outside_pointer_contents.contains(&contents) {
            return;
        }
        self.outside_pointer_contents.insert(contents);
        self.outside_pointer_surfaces
            .insert(contents, is_user_surface.unwrap_or_else(|| Rc::new(|| true)));
        self.host.listen(
            BrowserOverlayTarget::Contents(contents),
            BrowserOverlayListener::OutsidePointerMouse,
            false,
        );
    }

    /// The `before-mouse-event` body of `observeBrowserOverlayOutsidePointer`.
    pub fn on_outside_pointer_mouse(&mut self, contents: BrowserOverlayContentsId, mouse: &MouseInputEvent) {
        if mouse.r#type != "mouseDown" {
            return;
        }
        let is_user_surface = self.outside_pointer_surfaces.get(&contents).map(|surface| surface()).unwrap_or(true);
        if !is_user_surface {
            return;
        }
        self.close_menu(None, "dismiss");
        self.live_entry();
        let dialog_id = self
            .current()
            .filter(|config| config.kind == BrowserOverlayKind::Dialog && config.anchor.is_some())
            .and_then(|config| config.dialogId.clone());
        if let Some(dialog_id) = dialog_id {
            self.request_dialog_dismiss(Some(&dialog_id));
        }
    }

    /// `isBrowserOverlayView(view)`.
    pub fn is_overlay_view(&self, view: BrowserOverlayViewId) -> bool {
        self.entry.as_ref().map(|entry| entry.view == view).unwrap_or(false)
    }

    /// `attachBrowserOverlayWindow(win)`.
    pub fn attach_window(&mut self, window: BrowserOverlayWindowId) {
        if self.host_window.is_some() && self.host_window != Some(window) {
            self.destroy_entry("host-closed");
        }
        self.host_window = Some(window);
        self.ensure_entry();
        self.host.listen(BrowserOverlayTarget::HostContents, BrowserOverlayListener::HostDidStartNavigation, false);
        self.host.listen(BrowserOverlayTarget::HostWindow, BrowserOverlayListener::HostBlur, false);
        self.host.listen(BrowserOverlayTarget::HostWindow, BrowserOverlayListener::HostMove, false);
        self.host.listen(BrowserOverlayTarget::HostWindow, BrowserOverlayListener::HostResize, false);
        self.host.listen(BrowserOverlayTarget::HostWindow, BrowserOverlayListener::HostClosed, true);
    }

    /// `openBrowserOverlayMenu({ refresh, ...request })`.
    pub fn open_menu(&mut self, request: BrowserOverlayMenuRequest) {
        self.ensure_entry();
        if self.entry.is_none() {
            return;
        }
        let same_menu = match self.current() {
            Some(current) if current.kind == BrowserOverlayKind::Menu && current.menuId.as_deref() == Some(request.menuId.as_str()) => {
                Some(current.requestId)
            }
            _ => None,
        };
        if let Some(request_id) = same_menu {
            let entry = self.entry.as_mut().unwrap();
            entry.current = Some(BrowserOverlayConfig::menu(request, request_id));
            self.flush_config();
            return;
        }
        if request.refresh == Some(true) {
            return;
        }
        if self.entry.as_ref().map(|entry| entry.current.is_some()).unwrap_or(false) {
            self.hide_entry("replaced", false);
        }
        if let Some(entry) = self.entry.as_mut() {
            if entry.closingRequestId.is_some() {
                entry.closingRequestId = None;
                entry.visible = false;
                let view = entry.view;
                self.host.view_set_visible(view, false);
            }
            entry.nextRequestId += 1.0;
            let request_id = entry.nextRequestId;
            entry.current = Some(BrowserOverlayConfig::menu(request, request_id));
        }
        self.flush_config();
    }

    /// `openBrowserOverlayDialog(request)`.
    pub fn open_dialog(&mut self, request: BrowserOverlayDialogRequest) {
        self.ensure_entry();
        if self.entry.is_none() {
            return;
        }
        let same_dialog = match self.current() {
            Some(current)
                if current.kind == BrowserOverlayKind::Dialog
                    && current.dialogId.as_deref() == Some(request.dialogId.as_str()) =>
            {
                Some(current.requestId)
            }
            _ => None,
        };
        if let Some(request_id) = same_dialog {
            let entry = self.entry.as_mut().unwrap();
            entry.current = Some(BrowserOverlayConfig::dialog(request, request_id));
            self.flush_config();
            return;
        }
        if self.entry.as_ref().map(|entry| entry.current.is_some()).unwrap_or(false) {
            self.hide_entry("replaced", false);
        }
        if let Some(entry) = self.entry.as_mut() {
            if entry.closingRequestId.is_some() {
                entry.closingRequestId = None;
                entry.visible = false;
                let view = entry.view;
                self.host.view_set_visible(view, false);
            }
            entry.nextRequestId += 1.0;
            entry.current = Some(BrowserOverlayConfig::dialog(request, entry.nextRequestId));
        }
        self.flush_config();
    }

    /// `closeBrowserOverlayMenu(menuId?, reason = 'dismiss')`.
    pub fn close_menu(&mut self, menu_id: Option<&str>, reason: &str) {
        if !self.live_entry() {
            return;
        }
        let matches_menu = match self.current() {
            Some(current) if current.kind == BrowserOverlayKind::Menu => {
                menu_id.map_or(true, |menu_id| current.menuId.as_deref() == Some(menu_id))
            }
            _ => false,
        };
        if !matches_menu {
            return;
        }
        self.hide_entry(reason, true);
    }

    /// `closeBrowserOverlayDialog(dialogId?, reason = 'dismiss')`.
    pub fn close_dialog(&mut self, dialog_id: Option<&str>, reason: &str) {
        if !self.live_entry() {
            return;
        }
        let (matches_dialog, loading) = match self.current() {
            Some(current) if current.kind == BrowserOverlayKind::Dialog => (
                dialog_id.map_or(true, |dialog_id| current.dialogId.as_deref() == Some(dialog_id)),
                current.is_loading(),
            ),
            _ => return,
        };
        if !matches_dialog {
            return;
        }
        if (reason == "dismiss" || reason == "escape") && loading {
            return;
        }
        self.hide_entry(reason, true);
    }

    /// `requestBrowserOverlayDialogDismiss(dialogId?)`.
    pub fn request_dialog_dismiss(&mut self, dialog_id: Option<&str>) {
        if !self.live_entry() {
            return;
        }
        let view = self.entry.as_ref().unwrap().view;
        let Some(current) = self.current() else {
            return;
        };
        if current.kind != BrowserOverlayKind::Dialog {
            return;
        }
        if let Some(dialog_id) = dialog_id {
            if current.dialogId.as_deref() != Some(dialog_id) {
                return;
            }
        }
        if current.is_loading() || current.dismissible == Some(false) || self.entry.as_ref().unwrap().hostConfirmRequestId.is_some() {
            return;
        }
        let request_id = current.requestId;
        self.host.view_send(view, BrowserOverlayViewMessage::DismissRequest { requestId: request_id, reason: "dismiss".to_string() });
    }

    /// `requestBrowserOverlayHostConfirm(contents, payload)`.
    pub fn request_host_confirm(&mut self, contents: BrowserOverlayContentsId, payload: BrowserOverlayVisibilityRequest) {
        if !self.live_entry() {
            return;
        }
        if !self.live_host() || self.host.host_contents_is_destroyed() {
            return;
        }
        let view = self.entry.as_ref().unwrap().view;
        let eligible = match self.current() {
            Some(current) => {
                current.kind == BrowserOverlayKind::Dialog
                    && current.annotation.is_some()
                    && !current.is_loading()
                    && current.requestId == payload.requestId
            }
            None => false,
        };
        if !eligible || self.host.view_contents(view) != contents || self.entry.as_ref().unwrap().hostConfirmRequestId.is_some() {
            return;
        }
        self.entry.as_mut().unwrap().hostConfirmRequestId = Some(payload.requestId);
        self.sync_overlay_visibility();
        if self.host.host_is_focused() {
            self.host.focus_host();
        }
        self.send_to_host(BrowserOverlayHostMessage::HostConfirm { requestId: payload.requestId, open: true });
    }

    /// `resolveBrowserOverlayHostConfirm(payload)`.
    pub fn resolve_host_confirm(&mut self, payload: BrowserOverlayHostConfirmResult) {
        if !self.live_entry() {
            return;
        }
        if self.entry.as_ref().unwrap().hostConfirmRequestId != Some(payload.requestId) {
            return;
        }
        {
            let Some(mut entry) = self.entry.take() else {
                return;
            };
            self.clear_host_confirm(&mut entry);
            self.entry = Some(entry);
        }
        let view = self.entry.as_ref().unwrap().view;
        let (request_matches, view_destroyed) = {
            let entry = self.entry.as_ref().unwrap();
            (
                entry.current.as_ref().map(|current| current.requestId) == Some(payload.requestId),
                self.host.contents_is_destroyed(self.host.view_contents(view)),
            )
        };
        if !request_matches || view_destroyed {
            return;
        }
        self.sync_overlay_visibility();
        if !payload.confirmed && self.host.host_is_focused() {
            self.host.view_focus(view);
        }
        self.host.view_send(
            view,
            BrowserOverlayViewMessage::HostConfirmResult { requestId: payload.requestId, confirmed: payload.confirmed },
        );
    }

    /// `focusBrowserOverlay(contents)`.
    pub fn focus(&mut self, contents: BrowserOverlayContentsId) {
        if !self.live_entry() {
            return;
        }
        let view = self.entry.as_ref().unwrap().view;
        if self.host.view_contents(view) != contents {
            return;
        }
        let Some(current) = self.current() else {
            return;
        };
        if current.kind == BrowserOverlayKind::Dialog && current.preserveFocus == Some(true) {
            return;
        }
        if self.host.host_is_focused() {
            self.host.view_focus(view);
        }
    }

    /// `isBrowserOverlaySender(contents)`.
    pub fn is_sender(&mut self, contents: BrowserOverlayContentsId) -> bool {
        if !self.live_entry() {
            return false;
        }
        self.entry.as_ref().map(|entry| self.host.view_contents(entry.view) == contents).unwrap_or(false)
    }

    /// `markBrowserOverlayReady(contents)`.
    pub fn mark_ready(&mut self, contents: BrowserOverlayContentsId) {
        if !self.live_entry() {
            return;
        }
        let view = self.entry.as_ref().unwrap().view;
        if self.host.view_contents(view) != contents {
            return;
        }
        self.entry.as_mut().unwrap().ready = true;
        self.flush_config();
    }

    /// `showBrowserOverlayRendered(contents, rendered)`.
    pub fn show_rendered(&mut self, contents: BrowserOverlayContentsId, rendered: BrowserOverlayRendered) {
        if !self.live_entry() {
            return;
        }
        let Some(current) = self.current().cloned() else {
            return;
        };
        let view = self.entry.as_ref().unwrap().view;
        if self.host.view_contents(view) != contents || current.requestId != rendered.requestId {
            return;
        }
        let browser_confined = is_browser_viewport_annotation(&current);
        if browser_confined && current.anchor.is_some() {
            if self.entry.as_ref().unwrap().visible {
                return;
            }
            self.host.remove_child_view(view);
            self.host.add_child_view(view);
            self.entry.as_mut().unwrap().visible = true;
            self.sync_overlay_visibility();
            if current.preserveFocus != Some(true) {
                self.host.view_focus(view);
            }
            self.host.view_send(
                view,
                BrowserOverlayViewMessage::Shown(BrowserOverlayShown { requestId: current.requestId, ..BrowserOverlayShown::default() }),
            );
            return;
        }
        if current.kind == BrowserOverlayKind::Dialog && current.anchor.is_none() {
            let size = host_content_size(&self.host, current.viewport);
            self.host.remove_child_view(view);
            self.host.add_child_view(view);
            let bounds = current
                .boundary
                .clone()
                .unwrap_or_else(|| BrowserBounds { x: 0.0, y: 0.0, width: size.0, height: size.1 });
            self.host.view_set_bounds(view, bounds);
            self.entry.as_mut().unwrap().visible = true;
            self.sync_overlay_visibility();
            if current.preserveFocus != Some(true) && self.host.host_is_focused() {
                self.host.view_focus(view);
            }
            self.host.view_send(
                view,
                BrowserOverlayViewMessage::Shown(BrowserOverlayShown { requestId: current.requestId, ..BrowserOverlayShown::default() }),
            );
            return;
        }
        let was_visible = self.entry.as_ref().unwrap().visible;
        if current.kind == BrowserOverlayKind::Menu && current.modelMenu.is_some() {
            let size = host_content_size(&self.host, None);
            let zoom = self.entry.as_ref().unwrap().zoom;
            let layout = browser_model_overlay_layout(&BrowserModelOverlayLayoutInput {
                contentWidth: size.0 / zoom,
                contentHeight: size.1 / zoom,
                anchor: current.anchor.clone().unwrap_or_else(zero_bounds),
                menuHeight: rendered.height,
            });
            let bounds = &layout.bounds;
            let next = BrowserBounds {
                x: (bounds.x * zoom).floor(),
                y: (bounds.y * zoom).floor(),
                width: ((bounds.x + bounds.width) * zoom).ceil() - (bounds.x * zoom).floor(),
                height: ((bounds.y + bounds.height) * zoom).ceil() - (bounds.y * zoom).floor(),
            };
            let previous = self.host.view_get_bounds(view);
            let changed = previous.x != next.x || previous.y != next.y || previous.width != next.width || previous.height != next.height;
            if was_visible && !changed {
                return;
            }
            if !was_visible {
                self.host.remove_child_view(view);
                self.host.add_child_view(view);
            }
            self.host.view_set_bounds(view, next);
            self.entry.as_mut().unwrap().visible = true;
            self.sync_overlay_visibility();
            if !was_visible && current.preserveFocus != Some(true) {
                self.host.view_focus(view);
            }
            self.host.view_send(
                view,
                BrowserOverlayViewMessage::Shown(BrowserOverlayShown {
                    requestId: current.requestId,
                    placement: Some("top-end".to_string()),
                    menuOffset: Some(layout.menuOffset),
                    menuBottom: layout.menuBottom,
                    menuFrame: Some(layout.menuFrame),
                }),
            );
            return;
        }
        let content_size = host_content_size(&self.host, if current.kind == BrowserOverlayKind::Dialog { current.viewport } else { None });
        let boundary = if current.kind == BrowserOverlayKind::Dialog { current.boundary.clone() } else { None };
        let config = if current.kind == BrowserOverlayKind::Dialog {
            let anchor = current.anchor.clone().unwrap_or_else(zero_bounds);
            BrowserOverlayLayoutConfig {
                anchor: BrowserBounds {
                    x: anchor.x - boundary.as_ref().map_or(0.0, |bounds| bounds.x),
                    y: anchor.y - boundary.as_ref().map_or(0.0, |bounds| bounds.y),
                    width: anchor.width,
                    height: anchor.height,
                },
                placement: Some("bottom-start".to_string()),
                offset: None,
            }
        } else {
            BrowserOverlayLayoutConfig {
                anchor: current.anchor.clone().unwrap_or_else(zero_bounds),
                placement: current.placement.clone(),
                offset: current.offset,
            }
        };
        let zoom = self.entry.as_ref().unwrap().zoom;
        let layout = browser_overlay_position(&BrowserOverlayPositionInput {
            contentWidth: boundary.as_ref().map_or(content_size.0 / zoom, |bounds| bounds.width),
            contentHeight: boundary.as_ref().map_or(content_size.1 / zoom, |bounds| bounds.height),
            config,
            cardWidth: rendered.width,
            cardHeight: rendered.height,
            allowFlip: Some(!browser_confined),
        });
        let reorder = !was_visible
            || if current.kind == BrowserOverlayKind::Menu {
                current.preserveFocus != Some(true)
            } else {
                current.annotation.is_none()
            };
        if reorder {
            self.host.remove_child_view(view);
            self.host.add_child_view(view);
        }
        let bounds = &layout.bounds;
        let offset_x = boundary.as_ref().map_or(0.0, |bounds| bounds.x);
        let offset_y = boundary.as_ref().map_or(0.0, |bounds| bounds.y);
        let next = BrowserBounds {
            x: (bounds.x * zoom).floor() + offset_x,
            y: (bounds.y * zoom).floor() + offset_y,
            width: ((bounds.x + bounds.width) * zoom).ceil() - (bounds.x * zoom).floor(),
            height: ((bounds.y + bounds.height) * zoom).ceil() - (bounds.y * zoom).floor(),
        };
        self.host.view_set_bounds(view, next);
        self.entry.as_mut().unwrap().visible = true;
        self.sync_overlay_visibility();
        let should_focus = if current.kind == BrowserOverlayKind::Menu {
            current.preserveFocus != Some(true)
        } else {
            current.preserveFocus != Some(true) && !was_visible
        };
        if should_focus {
            self.host.view_focus(view);
        }
        self.host.view_send(
            view,
            BrowserOverlayViewMessage::Shown(BrowserOverlayShown {
                requestId: current.requestId,
                placement: Some(layout.placement),
                ..BrowserOverlayShown::default()
            }),
        );
    }

    /// `activateBrowserOverlayItem(contents, request)`.
    pub fn activate_item(&mut self, contents: BrowserOverlayContentsId, request: &BrowserOverlayActivateRequest) {
        if !self.live_entry() {
            return;
        }
        let view = self.entry.as_ref().unwrap().view;
        if self.host.view_contents(view) != contents {
            return;
        }
        let Some(current) = self.current().cloned() else {
            return;
        };
        if current.requestId != request.requestId {
            return;
        }
        let item_id = request.itemId.as_str();
        if current.kind == BrowserOverlayKind::Menu && current.modelMenu.is_some() {
            let Some(model_action) = request.modelAction.clone() else {
                return;
            };
            self.send_to_host(BrowserOverlayHostMessage::Action {
                menuId: current.menuId.clone().unwrap_or_default(),
                itemId: request.itemId.clone(),
                keepOpen: true,
                modelAction: Some(model_action),
            });
            return;
        }
        if current.kind == BrowserOverlayKind::Dialog {
            if !matches!(item_id, "confirm" | "cancel" | "auxiliary") {
                return;
            }
            if item_id == "auxiliary" && current.auxiliary.as_ref().map_or(true, |auxiliary| auxiliary.disabled == Some(true)) {
                return;
            }
            if current.is_loading() && item_id == "cancel" {
                return;
            }
            self.send_to_host(BrowserOverlayHostMessage::DialogAction {
                dialogId: current.dialogId.clone().unwrap_or_default(),
                action: item_id.to_string(),
                value: None,
                checked: None,
            });
            return;
        }
        let items = current.items.as_deref().unwrap_or(&[]);
        let item = items
            .iter()
            .find(|candidate| matches!(candidate, BrowserOverlayEntryData::Item { id, .. } if id.as_str() == item_id));
        let owner = item.or_else(|| {
            items.iter().find(|candidate| {
                matches!(candidate, BrowserOverlayEntryData::Item { actions, .. } if actions.iter().any(|action| action.id.as_str() == item_id))
            })
        });
        if let Some(BrowserOverlayEntryData::Item { id: owner_id, disabled, keep_open, actions, .. }) = owner {
            if *disabled {
                return;
            }
            let menu_id = current.menuId.clone().unwrap_or_default();
            let keep_open = if owner_id.as_str() == item_id {
                *keep_open
            } else {
                actions.iter().find(|action| action.id.as_str() == item_id).map(|action| action.keep_open).unwrap_or(false)
            };
            if keep_open {
                self.send_to_host(BrowserOverlayHostMessage::Action {
                    menuId: menu_id,
                    itemId: request.itemId.clone(),
                    keepOpen: true,
                    modelAction: None,
                });
                return;
            }
            self.hide_entry("action", true);
            let should_focus_host = match self.entry.as_ref() {
                Some(entry) => {
                    entry.visible
                        && !self.host.host_is_destroyed()
                        && !self.host.host_contents_is_destroyed()
                        && self.host.host_is_focused()
                        && self.host.view_is_focused(entry.view)
                }
                None => false,
            };
            if should_focus_host {
                self.entry.as_mut().unwrap().restoreFocusOnHide = false;
                self.host.focus_host();
            }
            self.send_to_host(BrowserOverlayHostMessage::Action {
                menuId: menu_id,
                itemId: request.itemId.clone(),
                keepOpen: false,
                modelAction: None,
            });
            return;
        }
        let choice = items.iter().find(|candidate| {
            matches!(candidate, BrowserOverlayEntryData::Choices { options, .. } if options.iter().any(|(id, _)| id.as_str() == item_id))
        });
        if choice.is_some() {
            self.send_to_host(BrowserOverlayHostMessage::Action {
                menuId: current.menuId.clone().unwrap_or_default(),
                itemId: request.itemId.clone(),
                keepOpen: true,
                modelAction: None,
            });
            return;
        }
        let notice = items.iter().find(|candidate| {
            matches!(candidate, BrowserOverlayEntryData::Choices { notice: Some((_, _, action)), .. } if action.as_str() == item_id)
        });
        if notice.is_some() {
            self.send_to_host(BrowserOverlayHostMessage::Action {
                menuId: current.menuId.clone().unwrap_or_default(),
                itemId: request.itemId.clone(),
                keepOpen: true,
                modelAction: None,
            });
            return;
        }
        let zoom = items.iter().find(|candidate| {
            matches!(candidate, BrowserOverlayEntryData::Zoom { decrease_action, increase_action, reset_action, .. }
                if decrease_action.as_str() == item_id || increase_action.as_str() == item_id || reset_action.as_str() == item_id)
        });
        let Some(BrowserOverlayEntryData::Zoom { decrease_action, increase_action, reset_action, decrease_disabled, increase_disabled, reset_disabled, .. }) = zoom else {
            return;
        };
        if (decrease_action.as_str() == item_id && *decrease_disabled)
            || (increase_action.as_str() == item_id && *increase_disabled)
            || (reset_action.as_str() == item_id && *reset_disabled)
        {
            return;
        }
        self.send_to_host(BrowserOverlayHostMessage::Action {
            menuId: current.menuId.clone().unwrap_or_default(),
            itemId: request.itemId.clone(),
            keepOpen: true,
            modelAction: None,
        });
    }

    /// `dismissBrowserOverlay(contents, request)`.
    pub fn dismiss(&mut self, contents: BrowserOverlayContentsId, request: &BrowserOverlayDismissRequest) {
        if !self.live_entry() {
            return;
        }
        let view = self.entry.as_ref().unwrap().view;
        if self.host.view_contents(view) != contents {
            return;
        }
        let (request_id, kind, loading, dismissible) = match self.current() {
            Some(current) => (current.requestId, current.kind, current.is_loading(), current.dismissible == Some(false)),
            None => return,
        };
        if request_id != request.requestId {
            return;
        }
        if kind == BrowserOverlayKind::Dialog && (loading || dismissible) {
            return;
        }
        self.hide_entry(&request.reason, true);
    }

    /// `submitBrowserOverlayForm(contents, action)`.
    pub fn submit_form(&mut self, contents: BrowserOverlayContentsId, action: &BrowserOverlayFormAction) {
        if !self.live_entry() {
            return;
        }
        let view = self.entry.as_ref().unwrap().view;
        if self.host.view_contents(view) != contents {
            return;
        }
        let Some(current) = self.current().cloned() else {
            return;
        };
        if current.kind != BrowserOverlayKind::Dialog || current.requestId != action.requestId {
            return;
        }
        if current.input.is_none() && current.checkbox.is_none() {
            return;
        }
        if current.is_loading() {
            return;
        }
        if action.action == "auxiliary" && current.auxiliary.as_ref().map_or(true, |auxiliary| auxiliary.disabled == Some(true)) {
            return;
        }
        let value = match &current.input {
            None => None,
            Some(input) => {
                if input.readOnly == Some(true) {
                    Some(input.value.clone())
                } else {
                    action.value.clone()
                }
            }
        };
        let checked = match &current.checkbox {
            None => None,
            Some(checkbox) => {
                if checkbox.disabled == Some(true) || current.input.as_ref().map(|input| input.readOnly == Some(true)).unwrap_or(false) {
                    Some(checkbox.checked)
                } else {
                    action.checked.or(Some(checkbox.checked))
                }
            }
        };
        self.send_to_host(BrowserOverlayHostMessage::DialogAction {
            dialogId: current.dialogId.clone().unwrap_or_default(),
            action: action.action.clone(),
            value,
            checked,
        });
    }

    /// `destroyBrowserOverlay()`.
    pub fn destroy(&mut self) {
        self.destroy_entry("host-closed");
    }

    /// `refreshBrowserAnnotationOverlay()`.
    pub fn refresh_annotation_overlay(&mut self) {
        if !self.live_entry() {
            return;
        }
        let Some(current) = self.current() else {
            return;
        };
        if !is_browser_viewport_annotation(current) {
            return;
        }
        let binding = current
            .annotation
            .as_ref()
            .map(|annotation| annotation.binding_id().to_string())
            .unwrap_or_default();
        let boundary = current.boundary.clone();
        let next = self.host.annotation_view_bounds(&binding);
        if json_stringify_bounds(next.as_ref()) != json_stringify_bounds(boundary.as_ref()) {
            self.flush_config();
        }
    }

    // --- host event handlers ------------------------------------------------

    /// The `did-start-navigation` body of `attachBrowserOverlayWindow`.
    pub fn on_host_did_start_navigation(&mut self, details: &NavigationDetails) {
        if !details.isMainFrame || details.isSameDocument {
            return;
        }
        if self.live_entry() {
            self.hide_entry("host-closed", false);
        }
    }

    /// The `blur` body of `attachBrowserOverlayWindow`.
    pub fn on_host_blur(&mut self) {
        self.live_entry();
        if self.current().map(|current| current.kind) == Some(BrowserOverlayKind::Menu) {
            self.close_menu(None, "window-blur");
        }
        self.live_entry();
        let dismiss = self
            .current()
            .map(|current| current.kind == BrowserOverlayKind::Dialog && current.anchor.is_some() && current.annotation.is_none())
            .unwrap_or(false);
        if dismiss {
            self.close_dialog(None, "window-blur");
        }
    }

    /// The `move` body of `attachBrowserOverlayWindow`.
    pub fn on_host_move(&mut self) {
        self.live_entry();
        if self.current().map(|current| current.kind) == Some(BrowserOverlayKind::Menu) {
            self.close_menu(None, "window-move");
        }
    }

    /// The `resize` body of `attachBrowserOverlayWindow`.
    pub fn on_host_resize(&mut self) {
        self.live_entry();
        let info = self.current().map(|current| (current.kind, current.anchor.is_some(), current.annotation.is_none()));
        match info {
            Some((BrowserOverlayKind::Dialog, true, true)) => self.close_dialog(None, "window-resize"),
            Some((BrowserOverlayKind::Dialog, _, _)) => self.flush_config(),
            _ => self.close_menu(None, "window-resize"),
        }
    }

    /// The `closed` body of `attachBrowserOverlayWindow`.
    pub fn on_host_closed(&mut self, window: BrowserOverlayWindowId) {
        if self.host_window != Some(window) {
            return;
        }
        self.destroy_entry("host-closed");
        self.host_window = None;
    }

    /// The `will-navigate` body: `true` allows the navigation.
    pub fn on_view_will_navigate(&mut self, view: BrowserOverlayViewId, url: &str) -> bool {
        match self.entry.as_ref() {
            Some(entry) if entry.view == view => url == entry.initialUrl,
            _ => false,
        }
    }

    /// The `destroyed` body of the overlay view.
    pub fn on_view_destroyed(&mut self, view: BrowserOverlayViewId) {
        if self.entry.as_ref().map(|entry| entry.view) == Some(view) {
            self.destroy_entry("replaced");
        }
    }

    /// The `render-process-gone` body of the overlay view.
    pub fn on_view_render_process_gone(&mut self, view: BrowserOverlayViewId) {
        if self.entry.as_ref().map(|entry| entry.view) == Some(view) {
            self.destroy_entry("replaced");
        }
    }
}

/// `finishHideEntry(entry, requestId)`: only the request that started the hide
/// may finish it, and the entry must not have a newer config.
fn finish_hide_entry(host: &mut impl BrowserOverlayHost, entry: &mut BrowserOverlayEntry, request_id: f64) {
    if entry.closingRequestId != Some(request_id) || entry.current.is_some() {
        return;
    }
    let restore_focus = entry.restoreFocusOnHide
        && !host.host_is_destroyed()
        && !host.host_contents_is_destroyed()
        && host.host_is_focused()
        && host.view_is_focused(entry.view);
    entry.closingRequestId = None;
    entry.restoreFocusOnHide = false;
    entry.visible = false;
    host.view_set_visible(entry.view, false);
    if restore_focus && !host.host_is_destroyed() && !host.host_contents_is_destroyed() {
        host.focus_host();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug)]
    struct FakeView {
        contents: BrowserOverlayContentsId,
        destroyed: bool,
        focused: bool,
        visible: bool,
        bounds: BrowserBounds,
        background: String,
        zoom: f64,
        sent: Vec<BrowserOverlayViewMessage>,
        closed: bool,
        window_open_handler: bool,
    }

    struct FakeHost {
        host_destroyed: bool,
        host_contents_destroyed: bool,
        host_focused: bool,
        host_focus_calls: usize,
        zoom: f64,
        content_size: (f64, f64),
        content_view_bounds: BrowserBounds,
        content_bounds: BrowserBounds,
        window_bounds: BrowserBounds,
        children: Vec<BrowserOverlayViewId>,
        host_messages: Vec<BrowserOverlayHostMessage>,
        listeners: Vec<(BrowserOverlayTarget, BrowserOverlayListener, bool)>,
        views: HashMap<BrowserOverlayViewId, BrowserOverlayView>,
        next_view: BrowserOverlayViewId,
        packaged: bool,
        dev_url: Option<String>,
        preload_dir: String,
        annotation_bounds: Option<BrowserBounds>,
        created_preferences: Vec<BrowserOverlayWebPreferences>,
        loaded_urls: Vec<String>,
        load_error: Option<String>,
    }

    type BrowserOverlayView = FakeView;

    impl FakeHost {
        fn new(width: f64, height: f64) -> Self {
            Self {
                host_destroyed: false,
                host_contents_destroyed: false,
                host_focused: true,
                host_focus_calls: 0,
                zoom: 1.0,
                content_size: (width, height),
                content_view_bounds: BrowserBounds { x: 0.0, y: 0.0, width, height },
                content_bounds: BrowserBounds { x: 0.0, y: 0.0, width, height },
                window_bounds: BrowserBounds { x: 0.0, y: 0.0, width, height },
                children: Vec::new(),
                host_messages: Vec::new(),
                listeners: Vec::new(),
                views: HashMap::new(),
                next_view: 0,
                packaged: false,
                dev_url: None,
                preload_dir: "C:/app/out".to_string(),
                annotation_bounds: None,
                created_preferences: Vec::new(),
                loaded_urls: Vec::new(),
                load_error: None,
            }
        }
    }

    impl BrowserOverlayHost for FakeHost {
        fn host_is_destroyed(&self) -> bool {
            self.host_destroyed
        }
        fn host_contents_is_destroyed(&self) -> bool {
            self.host_contents_destroyed
        }
        fn host_is_focused(&self) -> bool {
            self.host_focused
        }
        fn focus_host(&mut self) {
            self.host_focus_calls += 1;
        }
        fn host_zoom_factor(&self) -> f64 {
            self.zoom
        }
        fn content_size(&self) -> (f64, f64) {
            self.content_size
        }
        fn content_view_bounds(&self) -> BrowserBounds {
            self.content_view_bounds.clone()
        }
        fn content_bounds(&self) -> BrowserBounds {
            self.content_bounds.clone()
        }
        fn window_bounds(&self) -> BrowserBounds {
            self.window_bounds.clone()
        }
        fn add_child_view(&mut self, view: BrowserOverlayViewId) {
            if let Some(index) = self.children.iter().position(|child| *child == view) {
                self.children.remove(index);
            }
            self.children.push(view);
        }
        fn remove_child_view(&mut self, view: BrowserOverlayViewId) {
            if let Some(index) = self.children.iter().position(|child| *child == view) {
                self.children.remove(index);
            }
        }
        fn send_to_host(&mut self, message: BrowserOverlayHostMessage) {
            self.host_messages.push(message);
        }
        fn listen(&mut self, target: BrowserOverlayTarget, listener: BrowserOverlayListener, once: bool) {
            self.listeners.push((target, listener, once));
        }
        fn create_overlay_view(&mut self, preferences: &BrowserOverlayWebPreferences) -> BrowserOverlayViewId {
            self.created_preferences.push(preferences.clone());
            self.next_view += 1;
            let view = self.next_view;
            self.views.insert(
                view,
                FakeView {
                    contents: 100 + view,
                    destroyed: false,
                    focused: false,
                    visible: false,
                    bounds: zero_bounds(),
                    background: String::new(),
                    zoom: 1.0,
                    sent: Vec::new(),
                    closed: false,
                    window_open_handler: false,
                },
            );
            view
        }
        fn view_contents(&self, view: BrowserOverlayViewId) -> BrowserOverlayContentsId {
            self.views.get(&view).map(|entry| entry.contents).unwrap_or(0)
        }
        fn view_set_background_color(&mut self, view: BrowserOverlayViewId, color: &str) {
            if let Some(entry) = self.views.get_mut(&view) {
                entry.background = color.to_string();
            }
        }
        fn view_set_visible(&mut self, view: BrowserOverlayViewId, visible: bool) {
            if let Some(entry) = self.views.get_mut(&view) {
                entry.visible = visible;
            }
        }
        fn view_set_bounds(&mut self, view: BrowserOverlayViewId, bounds: BrowserBounds) {
            if let Some(entry) = self.views.get_mut(&view) {
                entry.bounds = bounds;
            }
        }
        fn view_get_bounds(&self, view: BrowserOverlayViewId) -> BrowserBounds {
            self.views.get(&view).map(|entry| entry.bounds.clone()).unwrap_or_else(zero_bounds)
        }
        fn view_set_zoom_factor(&mut self, view: BrowserOverlayViewId, factor: f64) {
            if let Some(entry) = self.views.get_mut(&view) {
                entry.zoom = factor;
            }
        }
        fn view_focus(&mut self, view: BrowserOverlayViewId) {
            if let Some(entry) = self.views.get_mut(&view) {
                entry.focused = true;
            }
        }
        fn view_is_focused(&self, view: BrowserOverlayViewId) -> bool {
            self.views.get(&view).map(|entry| entry.focused).unwrap_or(false)
        }
        fn view_close(&mut self, view: BrowserOverlayViewId) {
            if let Some(entry) = self.views.get_mut(&view) {
                entry.destroyed = true;
                entry.closed = true;
            }
        }
        fn view_send(&mut self, view: BrowserOverlayViewId, message: BrowserOverlayViewMessage) {
            if let Some(entry) = self.views.get_mut(&view) {
                entry.sent.push(message);
            }
        }
        fn view_set_window_open_handler(&mut self, view: BrowserOverlayViewId) {
            if let Some(entry) = self.views.get_mut(&view) {
                entry.window_open_handler = true;
            }
        }
        fn view_load_url(&mut self, view: BrowserOverlayViewId, url: &str) -> Result<(), String> {
            self.loaded_urls.push(url.to_string());
            match &self.load_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
        fn contents_is_destroyed(&self, contents: BrowserOverlayContentsId) -> bool {
            self.views.values().find(|entry| entry.contents == contents).map(|entry| entry.destroyed).unwrap_or(false)
        }
        fn is_packaged(&self) -> bool {
            self.packaged
        }
        fn renderer_dev_url(&self) -> Option<String> {
            self.dev_url.clone()
        }
        fn preload_directory(&self) -> String {
            self.preload_dir.clone()
        }
        fn annotation_view_bounds(&mut self, _binding_id: &str) -> Option<BrowserBounds> {
            self.annotation_bounds.clone()
        }
    }

    fn new_controller(width: f64, height: f64) -> BrowserOverlayController<FakeHost> {
        let mut controller = BrowserOverlayController::new(FakeHost::new(width, height));
        controller.attach_window(1);
        controller
    }

    fn item(id: &str, label: &str, icon: &str) -> BrowserOverlayEntryData {
        browser_overlay_item(id, label, icon)
    }

    fn with_item_field(id: &str, apply: impl FnOnce(&mut BrowserOverlayEntryData)) -> BrowserOverlayEntryData {
        let mut entry = item(id, id, "file");
        apply(&mut entry);
        entry
    }

    fn menu_request() -> BrowserOverlayMenuRequest {
        BrowserOverlayMenuRequest {
            menuId: "panel-tabs.add".to_string(),
            anchor: BrowserBounds { x: 1000.0, y: 20.0, width: 28.0, height: 28.0 },
            placement: Some("bottom-end".to_string()),
            offset: Some(4.0),
            width: Some(220.0),
            items: vec![item("browser", "Browser", "browser"), item("term", "Terminal", "terminal")],
            ..BrowserOverlayMenuRequest::default()
        }
    }

    fn dialog_request(id: &str) -> BrowserOverlayDialogRequest {
        BrowserOverlayDialogRequest {
            dialogId: id.to_string(),
            title: "Confirm".to_string(),
            confirmLabel: "OK".to_string(),
            cancelLabel: "Cancel".to_string(),
            closeLabel: "Close".to_string(),
            ..BrowserOverlayDialogRequest::default()
        }
    }

    fn current_view(controller: &BrowserOverlayController<FakeHost>) -> BrowserOverlayViewId {
        controller.entry.as_ref().expect("entry").view
    }

    fn view_of<'a>(controller: &'a BrowserOverlayController<FakeHost>) -> &'a FakeView {
        controller.host.views.get(&current_view(controller)).expect("view")
    }

    fn configs(controller: &BrowserOverlayController<FakeHost>) -> Vec<BrowserOverlayConfig> {
        view_of(controller)
            .sent
            .iter()
            .filter_map(|message| match message {
                BrowserOverlayViewMessage::Config(config) => Some(config.clone()),
                _ => None,
            })
            .collect()
    }

    fn shown(controller: &BrowserOverlayController<FakeHost>) -> Vec<BrowserOverlayShown> {
        view_of(controller)
            .sent
            .iter()
            .filter_map(|message| match message {
                BrowserOverlayViewMessage::Shown(shown) => Some(shown.clone()),
                _ => None,
            })
            .collect()
    }

    fn hide_count(controller: &BrowserOverlayController<FakeHost>) -> usize {
        view_of(controller)
            .sent
            .iter()
            .filter(|message| matches!(message, BrowserOverlayViewMessage::Hide { .. }))
            .count()
    }

    fn menu_closed(controller: &BrowserOverlayController<FakeHost>) -> Vec<(String, String)> {
        controller
            .host
            .host_messages
            .iter()
            .filter_map(|message| match message {
                BrowserOverlayHostMessage::MenuClosed { menuId, reason } => Some((menuId.clone(), reason.clone())),
                _ => None,
            })
            .collect()
    }

    fn dialog_closed(controller: &BrowserOverlayController<FakeHost>) -> Vec<(String, String)> {
        controller
            .host
            .host_messages
            .iter()
            .filter_map(|message| match message {
                BrowserOverlayHostMessage::DialogClosed { dialogId, reason } => Some((dialogId.clone(), reason.clone())),
                _ => None,
            })
            .collect()
    }

    fn actions(controller: &BrowserOverlayController<FakeHost>) -> Vec<(String, String, bool, Option<Value>)> {
        controller
            .host
            .host_messages
            .iter()
            .filter_map(|message| match message {
                BrowserOverlayHostMessage::Action { menuId, itemId, keepOpen, modelAction } => {
                    Some((menuId.clone(), itemId.clone(), *keepOpen, modelAction.clone()))
                }
                _ => None,
            })
            .collect()
    }

    fn dialog_actions(controller: &BrowserOverlayController<FakeHost>) -> Vec<(String, String, Option<String>, Option<bool>)> {
        controller
            .host
            .host_messages
            .iter()
            .filter_map(|message| match message {
                BrowserOverlayHostMessage::DialogAction { dialogId, action, value, checked } => {
                    Some((dialogId.clone(), action.clone(), value.clone(), *checked))
                }
                _ => None,
            })
            .collect()
    }

    fn host_confirms(controller: &BrowserOverlayController<FakeHost>) -> Vec<(f64, bool)> {
        controller
            .host
            .host_messages
            .iter()
            .filter_map(|message| match message {
                BrowserOverlayHostMessage::HostConfirm { requestId, open } => Some((*requestId, *open)),
                _ => None,
            })
            .collect()
    }

    fn clear_host_messages(controller: &mut BrowserOverlayController<FakeHost>) {
        controller.host.host_messages.clear();
    }

    fn clear_view_messages(controller: &mut BrowserOverlayController<FakeHost>) {
        let view = current_view(controller);
        controller.host.views.get_mut(&view).unwrap().sent.clear();
    }

    // --- layout math -------------------------------------------------------

    #[core::prelude::v1::test]
    fn lays_out_end_aligned_menu_with_shadow_gutter() {
        let bounds = browser_overlay_bounds(&BrowserOverlayPositionInput {
            contentWidth: 1200.0,
            contentHeight: 800.0,
            config: BrowserOverlayLayoutConfig {
                anchor: BrowserBounds { x: 1000.0, y: 20.0, width: 28.0, height: 28.0 },
                placement: Some("bottom-end".to_string()),
                offset: Some(4.0),
            },
            cardWidth: 220.0,
            cardHeight: 160.0,
            allowFlip: None,
        });
        assert_eq!(bounds, BrowserBounds { x: 796.0, y: 40.0, width: 244.0, height: 184.0 });
    }

    #[core::prelude::v1::test]
    fn flips_and_clamps_menu_near_window_edges() {
        let layout = browser_overlay_position(&BrowserOverlayPositionInput {
            contentWidth: 900.0,
            contentHeight: 780.0,
            config: BrowserOverlayLayoutConfig {
                anchor: BrowserBounds { x: 2.0, y: 740.0, width: 20.0, height: 20.0 },
                placement: Some("bottom-start".to_string()),
                offset: None,
            },
            cardWidth: 220.0,
            cardHeight: 180.0,
            allowFlip: None,
        });
        assert_eq!(layout.placement, "top-start");
        assert_eq!(layout.bounds, BrowserBounds { x: 0.0, y: 544.0, width: 244.0, height: 204.0 });
    }

    #[core::prelude::v1::test]
    fn retains_complete_gutter_when_card_fills_width() {
        let bounds = browser_overlay_bounds(&BrowserOverlayPositionInput {
            contentWidth: 700.0,
            contentHeight: 600.0,
            config: BrowserOverlayLayoutConfig {
                anchor: BrowserBounds { x: 0.0, y: 500.0, width: 20.0, height: 20.0 },
                placement: Some("bottom-end".to_string()),
                offset: None,
            },
            cardWidth: 676.0,
            cardHeight: 120.0,
            allowFlip: None,
        });
        assert_eq!(bounds.x, 0.0);
        assert_eq!(bounds.width, 700.0);
        assert_eq!(bounds.height, 144.0);
    }

    #[core::prelude::v1::test]
    fn clamps_non_flipping_popover_inside_height() {
        let config = BrowserOverlayLayoutConfig {
            anchor: BrowserBounds { x: 40.0, y: 350.0, width: 100.0, height: 30.0 },
            placement: Some("bottom-start".to_string()),
            offset: None,
        };
        let small = browser_overlay_bounds(&BrowserOverlayPositionInput {
            contentWidth: 460.0,
            contentHeight: 600.0,
            config: config.clone(),
            cardWidth: 416.0,
            cardHeight: 200.0,
            allowFlip: Some(false),
        });
        let large = browser_overlay_bounds(&BrowserOverlayPositionInput {
            contentWidth: 460.0,
            contentHeight: 600.0,
            config,
            cardWidth: 416.0,
            cardHeight: 576.0,
            allowFlip: Some(false),
        });
        assert!(large.y < small.y);
        assert!(large.y >= 0.0);
        assert!(large.y + large.height <= 600.0);
        assert!(large.x + large.width <= 460.0);
    }

    #[core::prelude::v1::test]
    fn computes_model_overlay_max_height() {
        assert_eq!(model_overlay_max_height(840.0, 900.0), 480.0);
        assert_eq!(model_overlay_max_height(300.0, 900.0), 284.0);
        assert_eq!(model_overlay_max_height(100.0, 160.0), 96.0);
        assert_eq!(model_overlay_max_height(0.0, 0.0), 96.0);
    }

    #[core::prelude::v1::test]
    fn lays_out_model_overlay_and_keeps_bottom_inset() {
        let anchor = BrowserBounds { x: 700.0, y: 840.0, width: 140.0, height: 32.0 };
        let tall = browser_model_overlay_layout(&BrowserModelOverlayLayoutInput {
            contentWidth: 1440.0,
            contentHeight: 900.0,
            anchor: anchor.clone(),
            menuHeight: 474.0,
        });
        let short = browser_model_overlay_layout(&BrowserModelOverlayLayoutInput {
            contentWidth: 1440.0,
            contentHeight: 900.0,
            anchor: anchor.clone(),
            menuHeight: 282.0,
        });
        assert_eq!(tall.menuBottom, Some(68.0));
        assert_eq!(short.bounds, tall.bounds);
        assert_eq!(short.menuBottom, tall.menuBottom);
        assert_eq!(tall.bounds.y + tall.bounds.height - tall.menuBottom.unwrap(), 832.0);
        assert_eq!(short.bounds.y + short.bounds.height - short.menuBottom.unwrap(), 832.0);
        assert_eq!(tall.bounds.y + tall.bounds.height - tall.menuBottom.unwrap() - 474.0, tall.menuFrame.y);
        assert_eq!(short.bounds.y + short.bounds.height - short.menuBottom.unwrap() - 282.0, short.menuFrame.y);
        assert_eq!(tall.bounds, BrowserBounds { x: 344.0, y: 80.0, width: 752.0, height: 820.0 });
        assert_eq!(tall.menuOffset, MenuOffset { x: 256.0, y: 278.0 });
        assert_eq!(tall.menuFrame, MenuFrame { x: 600.0, y: 358.0, viewportWidth: 1440.0, viewportHeight: 900.0 });

        let cramped = browser_model_overlay_layout(&BrowserModelOverlayLayoutInput {
            contentWidth: 800.0,
            contentHeight: 160.0,
            anchor: BrowserBounds { x: 400.0, y: 100.0, width: 120.0, height: 28.0 },
            menuHeight: 200.0,
        });
        assert_eq!(cramped.menuFrame.y, 8.0);
        assert_eq!(cramped.menuBottom, None);
    }

    #[core::prelude::v1::test]
    fn falls_back_through_host_content_sizes() {
        let mut host = FakeHost::new(1200.0, 800.0);
        assert_eq!(host_content_size(&host, Some(BrowserOverlayViewport { width: 5.0, height: 6.0 })), (5.0, 6.0));
        assert_eq!(host_content_size(&host, None), (1200.0, 800.0));
        host.content_size = (0.0, 0.0);
        assert_eq!(host_content_size(&host, None), (1200.0, 800.0));
        host.content_view_bounds = zero_bounds();
        assert_eq!(host_content_size(&host, None), (1200.0, 800.0));
        host.content_bounds = zero_bounds();
        assert_eq!(host_content_size(&host, None), (1200.0, 800.0));
        host.window_bounds = zero_bounds();
        assert_eq!(host_content_size(&host, None), (1.0, 1.0));
    }

    #[core::prelude::v1::test]
    fn builds_overlay_url_from_packaged_and_dev_base() {
        assert_eq!(overlay_url(true, Some("http://127.0.0.1:9999/")), "app://renderer/browser-overlay.html");
        assert_eq!(overlay_url(false, None), "app://renderer/browser-overlay.html");
        assert_eq!(overlay_url(false, Some("http://127.0.0.1:9999/")), "http://127.0.0.1:9999/browser-overlay.html");
        assert_eq!(overlay_url(false, Some("http://127.0.0.1:9999/sub")), "http://127.0.0.1:9999/browser-overlay.html");
        assert_eq!(overlay_url(false, Some("ftp://example.test/")), "app://renderer/browser-overlay.html");
    }

    // --- entry lifecycle ---------------------------------------------------

    #[core::prelude::v1::test]
    fn attaches_transparent_isolated_view_and_shows_rendered_menu() {
        let mut controller = new_controller(1200.0, 800.0);
        assert_eq!(controller.host.children, vec![1]);
        assert_eq!(controller.host.created_preferences[0].preload, browser_overlay_preload_path("C:/app/out"));
        assert!(controller.host.created_preferences[0].contextIsolation);
        assert!(!controller.host.created_preferences[0].nodeIntegration);
        assert!(controller.host.created_preferences[0].sandbox);
        assert_eq!(view_of(&controller).background, "#00000000");
        assert!(!view_of(&controller).visible);
        assert_eq!(controller.host.loaded_urls, vec!["app://renderer/browser-overlay.html".to_string()]);
        assert!(view_of(&controller).window_open_handler);
        assert!(controller.is_overlay_view(1));
        let contents = controller.host.view_contents(1);
        assert!(controller.is_sender(contents));

        controller.open_menu(menu_request());
        controller.mark_ready(contents);
        let config = configs(&controller).pop().unwrap();
        assert_eq!(config.kind, BrowserOverlayKind::Menu);
        assert_eq!(config.menuId.as_deref(), Some("panel-tabs.add"));
        assert_eq!(config.requestId, 1.0);

        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 220.0, height: 160.0 });
        assert!(view_of(&controller).visible);
        assert_eq!(controller.host.children.last(), Some(&1));
        assert!(view_of(&controller).focused);
        assert_eq!(
            shown(&controller).pop().unwrap(),
            BrowserOverlayShown { requestId: 1.0, placement: Some("bottom-end".to_string()), ..BrowserOverlayShown::default() }
        );
        assert_eq!(view_of(&controller).bounds, BrowserBounds { x: 796.0, y: 40.0, width: 244.0, height: 184.0 });
    }

    #[core::prelude::v1::test]
    fn ignores_activations_from_replaced_menu() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.open_menu(BrowserOverlayMenuRequest { menuId: "site-a".to_string(), ..menu_request() });
        controller.mark_ready(contents);
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 220.0, height: 160.0 });
        controller.open_menu(BrowserOverlayMenuRequest { menuId: "site-b".to_string(), ..menu_request() });
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 2.0, width: 220.0, height: 160.0 });
        clear_host_messages(&mut controller);
        controller.activate_item(
            contents,
            &BrowserOverlayActivateRequest { requestId: 1.0, itemId: "browser".to_string(), modelAction: None },
        );
        controller.dismiss(contents, &BrowserOverlayDismissRequest { requestId: 1.0, reason: "escape".to_string() });
        assert!(controller.host.host_messages.is_empty());
        assert!(view_of(&controller).visible);
        controller.activate_item(
            contents,
            &BrowserOverlayActivateRequest { requestId: 2.0, itemId: "browser".to_string(), modelAction: None },
        );
        assert_eq!(actions(&controller), vec![("site-b".to_string(), "browser".to_string(), false, None)]);
    }

    #[core::prelude::v1::test]
    fn keeps_menu_closed_after_escape_when_refresh_arrives() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.open_menu(menu_request());
        controller.mark_ready(contents);
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 220.0, height: 160.0 });
        clear_view_messages(&mut controller);
        controller.dismiss(contents, &BrowserOverlayDismissRequest { requestId: 1.0, reason: "escape".to_string() });
        assert_eq!(hide_count(&controller), 1);
        controller.open_menu(BrowserOverlayMenuRequest { refresh: Some(true), ..menu_request() });
        assert!(configs(&controller).is_empty());
        controller.mark_hidden_for_test(1.0);
        assert!(!view_of(&controller).visible);
        assert_eq!(menu_closed(&controller), vec![("panel-tabs.add".to_string(), "escape".to_string())]);
        controller.open_menu(BrowserOverlayMenuRequest { menuId: "panel-tabs.add.reopened".to_string(), ..menu_request() });
        assert_eq!(configs(&controller).pop().unwrap().requestId, 2.0);
    }

    #[core::prelude::v1::test]
    fn updates_same_menu_in_place_on_refresh() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.open_menu(menu_request());
        controller.mark_ready(contents);
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 220.0, height: 160.0 });
        clear_view_messages(&mut controller);
        controller.open_menu(BrowserOverlayMenuRequest { refresh: Some(true), items: vec![item("browser", "Browser", "browser")], ..menu_request() });
        let config = configs(&controller).pop().unwrap();
        assert_eq!(config.requestId, 1.0);
        assert_eq!(config.items.as_ref().unwrap().len(), 1);
    }

    #[core::prelude::v1::test]
    fn keeps_replaced_overlay_when_late_refresh_arrives() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.open_menu(BrowserOverlayMenuRequest { menuId: "menu-a".to_string(), ..menu_request() });
        controller.mark_ready(contents);
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 220.0, height: 160.0 });
        controller.open_dialog(dialog_request("confirm"));
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 2.0, width: 440.0, height: 240.0 });
        clear_host_messages(&mut controller);
        clear_view_messages(&mut controller);
        controller.open_menu(BrowserOverlayMenuRequest { menuId: "menu-a".to_string(), refresh: Some(true), ..menu_request() });
        assert!(view_of(&controller).sent.is_empty());
        assert!(controller.host.host_messages.is_empty());
        assert!(view_of(&controller).visible);
        controller.dismiss(contents, &BrowserOverlayDismissRequest { requestId: 2.0, reason: "escape".to_string() });
        assert_eq!(controller.host.host_messages.len(), 1);
        assert_eq!(dialog_closed(&controller), vec![("confirm".to_string(), "escape".to_string())]);
    }

    #[core::prelude::v1::test]
    fn keeps_zoom_and_choices_and_notices_open() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        let zoom = BrowserOverlayEntryData::Zoom {
            id: "zoom".to_string(),
            label: "Zoom".to_string(),
            icon: "zoom-scan".to_string(),
            value: "100%".to_string(),
            decrease_action: "zoom-out".to_string(),
            decrease_label: "Zoom out".to_string(),
            increase_action: "zoom-in".to_string(),
            increase_label: "Zoom in".to_string(),
            reset_action: "zoom-reset".to_string(),
            reset_label: "Reset zoom".to_string(),
            decrease_disabled: false,
            increase_disabled: false,
            reset_disabled: true,
        };
        let choices = BrowserOverlayEntryData::Choices {
            id: "camera".to_string(),
            label: "Camera".to_string(),
            icon: String::new(),
            value: "camera.ask".to_string(),
            options: vec![("camera.ask".to_string(), "Ask".to_string())],
            disabled: true,
            notice: Some(("System permission not granted".to_string(), "Open System Settings".to_string(), "camera.system-settings".to_string())),
        };
        controller.open_menu(BrowserOverlayMenuRequest { items: vec![zoom, choices], ..menu_request() });
        controller.mark_ready(contents);
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 220.0, height: 80.0 });
        clear_host_messages(&mut controller);
        controller.activate_item(
            contents,
            &BrowserOverlayActivateRequest { requestId: 1.0, itemId: "zoom-in".to_string(), modelAction: None },
        );
        assert_eq!(actions(&controller), vec![("panel-tabs.add".to_string(), "zoom-in".to_string(), true, None)]);
        assert!(view_of(&controller).visible);
        clear_host_messages(&mut controller);
        controller.activate_item(
            contents,
            &BrowserOverlayActivateRequest { requestId: 1.0, itemId: "zoom-reset".to_string(), modelAction: None },
        );
        assert!(controller.host.host_messages.is_empty());
        controller.activate_item(
            contents,
            &BrowserOverlayActivateRequest { requestId: 1.0, itemId: "camera.ask".to_string(), modelAction: None },
        );
        assert_eq!(actions(&controller), vec![("panel-tabs.add".to_string(), "camera.ask".to_string(), true, None)]);
        clear_host_messages(&mut controller);
        controller.activate_item(
            contents,
            &BrowserOverlayActivateRequest { requestId: 1.0, itemId: "camera.system-settings".to_string(), modelAction: None },
        );
        assert_eq!(actions(&controller), vec![("panel-tabs.add".to_string(), "camera.system-settings".to_string(), true, None)]);
        assert!(view_of(&controller).visible);
    }

    #[core::prelude::v1::test]
    fn routes_row_actions_and_rejects_disabled_rows() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        let row = with_item_field("row:a", |entry| {
            if let BrowserOverlayEntryData::Item { actions, keep_open, .. } = entry {
                *keep_open = true;
                actions.push(BrowserOverlayActionButton { id: "pause:a".to_string(), label: "Pause".to_string(), icon: "pause".to_string(), keep_open: true });
                actions.push(BrowserOverlayActionButton { id: "show:a".to_string(), label: "Show".to_string(), icon: "folder".to_string(), keep_open: false });
            }
        });
        let disabled = with_item_field("row:b", |entry| {
            if let BrowserOverlayEntryData::Item { disabled, actions, .. } = entry {
                *disabled = true;
                actions.push(BrowserOverlayActionButton { id: "cancel:b".to_string(), label: "Cancel".to_string(), icon: "close".to_string(), keep_open: true });
            }
        });
        controller.open_menu(BrowserOverlayMenuRequest { items: vec![row, disabled], ..menu_request() });
        controller.mark_ready(contents);
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 220.0, height: 80.0 });
        clear_host_messages(&mut controller);
        controller.activate_item(contents, &BrowserOverlayActivateRequest { requestId: 1.0, itemId: "pause:a".to_string(), modelAction: None });
        assert_eq!(actions(&controller), vec![("panel-tabs.add".to_string(), "pause:a".to_string(), true, None)]);
        clear_host_messages(&mut controller);
        controller.activate_item(contents, &BrowserOverlayActivateRequest { requestId: 1.0, itemId: "cancel:b".to_string(), modelAction: None });
        controller.activate_item(contents, &BrowserOverlayActivateRequest { requestId: 1.0, itemId: "missing:a".to_string(), modelAction: None });
        assert!(controller.host.host_messages.is_empty());
        controller.activate_item(contents, &BrowserOverlayActivateRequest { requestId: 1.0, itemId: "show:a".to_string(), modelAction: None });
        assert_eq!(actions(&controller), vec![("panel-tabs.add".to_string(), "show:a".to_string(), false, None)]);
        assert_eq!(menu_closed(&controller), vec![("panel-tabs.add".to_string(), "action".to_string())]);
    }

    #[core::prelude::v1::test]
    fn blocks_loading_dialog_dismiss_but_honors_programmatic_close() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.mark_ready(contents);
        controller.open_dialog(BrowserOverlayDialogRequest { loading: Some(true), variant: Some("danger".to_string()), ..dialog_request("global-confirm") });
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 440.0, height: 240.0 });
        clear_host_messages(&mut controller);
        controller.close_dialog(Some("global-confirm"), "dismiss");
        controller.close_dialog(Some("global-confirm"), "escape");
        assert!(view_of(&controller).visible);
        assert!(controller.host.host_messages.is_empty());
        controller.close_dialog(Some("global-confirm"), "programmatic");
        assert_eq!(dialog_closed(&controller), vec![("global-confirm".to_string(), "programmatic".to_string())]);
        controller.mark_hidden_for_test(1.0);
        assert!(!view_of(&controller).visible);
    }

    #[core::prelude::v1::test]
    fn submits_form_values_with_read_only_fallbacks() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.mark_ready(contents);
        let form = BrowserOverlayDialogRequest {
            input: Some(BrowserOverlayDialogInput { label: "Comment".to_string(), value: "Original".to_string(), ..BrowserOverlayDialogInput::default() }),
            checkbox: Some(BrowserOverlayDialogCheckbox { label: "Include screenshot".to_string(), checked: true, disabled: None }),
            ..dialog_request("annotation")
        };
        controller.open_dialog(form.clone());
        clear_host_messages(&mut controller);
        controller.submit_form(contents, &BrowserOverlayFormAction { requestId: 999.0, action: "confirm".to_string(), value: Some("Wrong request".to_string()), checked: None });
        assert!(controller.host.host_messages.is_empty());
        controller.submit_form(contents, &BrowserOverlayFormAction { requestId: 1.0, action: "confirm".to_string(), value: Some("New comment".to_string()), checked: Some(false) });
        assert_eq!(
            dialog_actions(&controller),
            vec![("annotation".to_string(), "confirm".to_string(), Some("New comment".to_string()), Some(false))]
        );
        clear_host_messages(&mut controller);
        controller.open_dialog(BrowserOverlayDialogRequest {
            input: Some(BrowserOverlayDialogInput { label: "Comment".to_string(), value: "Original".to_string(), readOnly: Some(true), ..BrowserOverlayDialogInput::default() }),
            checkbox: form.checkbox.clone(),
            ..dialog_request("annotation")
        });
        controller.submit_form(contents, &BrowserOverlayFormAction { requestId: 1.0, action: "confirm".to_string(), value: Some("Cannot edit".to_string()), checked: Some(false) });
        assert_eq!(
            dialog_actions(&controller),
            vec![("annotation".to_string(), "confirm".to_string(), Some("Original".to_string()), Some(true))]
        );
    }

    #[core::prelude::v1::test]
    fn routes_checkbox_only_forms_and_refuses_plain_dialogs() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.mark_ready(contents);
        controller.open_dialog(BrowserOverlayDialogRequest {
            checkbox: Some(BrowserOverlayDialogCheckbox { label: "Continue these sessions".to_string(), checked: true, disabled: None }),
            ..dialog_request("global-confirm:1")
        });
        clear_host_messages(&mut controller);
        controller.submit_form(contents, &BrowserOverlayFormAction { requestId: 1.0, action: "confirm".to_string(), value: Some("ignored".to_string()), checked: Some(false) });
        assert_eq!(controller.host.host_messages.len(), 1);
        assert_eq!(
            dialog_actions(&controller),
            vec![("global-confirm:1".to_string(), "confirm".to_string(), None, Some(false))]
        );
        clear_host_messages(&mut controller);
        controller.open_dialog(dialog_request("global-confirm:2"));
        clear_host_messages(&mut controller);
        controller.submit_form(contents, &BrowserOverlayFormAction { requestId: 2.0, action: "confirm".to_string(), value: Some(String::new()), checked: None });
        assert!(controller.host.host_messages.is_empty());
    }

    #[core::prelude::v1::test]
    fn restores_focus_only_when_the_overlay_still_owns_it() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.mark_ready(contents);
        controller.open_menu(menu_request());
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 220.0, height: 160.0 });
        let view = current_view(&controller);
        controller.close_menu(Some("panel-tabs.add"), "escape");
        controller.host.views.get_mut(&view).unwrap().focused = false;
        controller.mark_hidden_for_test(1.0);
        assert_eq!(controller.host.host_focus_calls, 0);
        assert!(!view_of(&controller).visible);

        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.mark_ready(contents);
        controller.open_menu(menu_request());
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 220.0, height: 160.0 });
        controller.close_menu(Some("panel-tabs.add"), "escape");
        controller.mark_hidden_for_test(1.0);
        assert_eq!(controller.host.host_focus_calls, 1);
    }

    #[core::prelude::v1::test]
    fn outside_pointer_closes_menu_and_requests_dialog_dismiss() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.mark_ready(contents);
        controller.open_menu(menu_request());
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 220.0, height: 160.0 });
        controller.observe_outside_pointer(7, None);
        controller.on_outside_pointer_mouse(7, &MouseInputEvent { r#type: "mouseDown".to_string() });
        assert_eq!(menu_closed(&controller), vec![("panel-tabs.add".to_string(), "dismiss".to_string())]);
        controller.mark_hidden_for_test(1.0);

        controller.open_dialog(BrowserOverlayDialogRequest {
            anchor: Some(BrowserBounds { x: 600.0, y: 100.0, width: 80.0, height: 30.0 }),
            ..dialog_request("annotation-popover")
        });
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 2.0, width: 360.0, height: 400.0 });
        clear_view_messages(&mut controller);
        controller.on_outside_pointer_mouse(7, &MouseInputEvent { r#type: "mouseDown".to_string() });
        let dismiss_requests = view_of(&controller)
            .sent
            .iter()
            .filter(|message| matches!(message, BrowserOverlayViewMessage::DismissRequest { .. }))
            .count();
        assert_eq!(dismiss_requests, 1);
        assert!(dialog_closed(&controller).is_empty());
    }

    #[core::prelude::v1::test]
    fn host_confirm_hides_view_until_resolved() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.mark_ready(contents);
        controller.open_dialog(BrowserOverlayDialogRequest {
            anchor: Some(BrowserBounds { x: 600.0, y: 100.0, width: 80.0, height: 30.0 }),
            annotation: Some(parse_browser_capture(&json!({
                "version": 1, "id": "bc_capture", "ordinal": 1, "label": "Button: Save", "capturedAt": "2026-09-07T00:00:00.000Z",
                "page": { "title": "Example", "url": "https://example.test" },
                "target": { "kind": "element", "tagName": "button", "bounds": { "x": 10, "y": 10, "width": 100, "height": 30 } },
                "viewport": { "width": 800, "height": 600, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 1 }
            }), "").unwrap()),
            input: Some(BrowserOverlayDialogInput { label: "Comment".to_string(), value: String::new(), ..BrowserOverlayDialogInput::default() }),
            ..dialog_request("annotation-host-confirm")
        });
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 416.0, height: 300.0 });
        assert!(view_of(&controller).visible);
        clear_host_messages(&mut controller);
        clear_view_messages(&mut controller);
        controller.host.host_focus_calls = 0;
        let view = current_view(&controller);
        controller.host.views.get_mut(&view).unwrap().focused = false;

        controller.request_host_confirm(contents, BrowserOverlayVisibilityRequest { requestId: 2.0 });
        assert!(controller.host.host_messages.is_empty());
        controller.request_host_confirm(contents, BrowserOverlayVisibilityRequest { requestId: 1.0 });
        assert!(!view_of(&controller).visible);
        assert_eq!(controller.host.host_focus_calls, 1);
        assert_eq!(host_confirms(&controller), vec![(1.0, true)]);

        controller.on_host_resize();
        assert!(!view_of(&controller).visible);
        controller.request_dialog_dismiss(Some("annotation-host-confirm"));
        assert!(!view_of(&controller).sent.iter().any(|message| matches!(message, BrowserOverlayViewMessage::DismissRequest { .. })));
        controller.request_host_confirm(contents, BrowserOverlayVisibilityRequest { requestId: 1.0 });
        assert_eq!(host_confirms(&controller), vec![(1.0, true)]);

        controller.host.host_focus_calls = 0;
        clear_view_messages(&mut controller);
        controller.resolve_host_confirm(BrowserOverlayHostConfirmResult { requestId: 1.0, confirmed: false });
        assert_eq!(host_confirms(&controller), vec![(1.0, true), (1.0, false)]);
        assert!(view_of(&controller).visible);
        assert!(view_of(&controller).focused);
        assert!(matches!(
            view_of(&controller).sent.last(),
            Some(BrowserOverlayViewMessage::HostConfirmResult { requestId, confirmed }) if *requestId == 1.0 && !confirmed
        ));
        assert!(dialog_closed(&controller).is_empty());

        controller.request_host_confirm(contents, BrowserOverlayVisibilityRequest { requestId: 1.0 });
        assert!(!view_of(&controller).visible);
        let view = current_view(&controller);
        controller.host.views.get_mut(&view).unwrap().focused = false;
        controller.resolve_host_confirm(BrowserOverlayHostConfirmResult { requestId: 1.0, confirmed: true });
        assert!(view_of(&controller).visible);
        assert!(!view_of(&controller).focused);
        controller.dismiss(contents, &BrowserOverlayDismissRequest { requestId: 1.0, reason: "dismiss".to_string() });
        assert_eq!(dialog_closed(&controller), vec![("annotation-host-confirm".to_string(), "dismiss".to_string())]);
    }

    #[core::prelude::v1::test]
    fn confines_permission_dialogs_to_browser_bounds() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.mark_ready(contents);
        let boundary = BrowserBounds { x: 600.0, y: 100.0, width: 600.0, height: 600.0 };
        controller.open_dialog(BrowserOverlayDialogRequest {
            boundary: Some(boundary.clone()),
            preserveFocus: Some(true),
            dismissible: Some(false),
            auxiliary: Some(BrowserOverlayDialogAuxiliary { label: "Always".to_string(), disabled: None }),
            ..dialog_request("permission")
        });
        assert_eq!(view_of(&controller).bounds, boundary);
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 440.0, height: 240.0 });
        assert_eq!(view_of(&controller).bounds, boundary);
        assert!(!view_of(&controller).focused);
        controller.dismiss(contents, &BrowserOverlayDismissRequest { requestId: 1.0, reason: "escape".to_string() });
        assert!(view_of(&controller).visible);
        controller.activate_item(contents, &BrowserOverlayActivateRequest { requestId: 1.0, itemId: "auxiliary".to_string(), modelAction: None });
        assert_eq!(
            dialog_actions(&controller),
            vec![("permission".to_string(), "auxiliary".to_string(), None, None)]
        );
    }

    #[core::prelude::v1::test]
    fn keeps_annotation_native_bounds_stable_across_content_sizes() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.mark_ready(contents);
        controller.host.annotation_bounds = Some(BrowserBounds { x: 640.0, y: 60.0, width: 540.0, height: 520.0 });
        controller.open_dialog(BrowserOverlayDialogRequest {
            anchor: Some(BrowserBounds { x: 700.0, y: 500.0, width: 100.0, height: 30.0 }),
            annotation: Some(parse_browser_capture(&json!({
                "version": 1, "id": "bc_page", "ordinal": 1, "label": "Button: Save", "capturedAt": "2026-09-07T00:00:00.000Z",
                "page": { "title": "Example", "url": "https://example.test" },
                "target": { "kind": "element", "tagName": "button", "bounds": { "x": 10, "y": 10, "width": 100, "height": 30 } },
                "viewport": { "width": 800, "height": 600, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 1 }
            }), "").unwrap()),
            ..dialog_request("annotation-page")
        });
        assert_eq!(view_of(&controller).bounds, BrowserBounds { x: 640.0, y: 60.0, width: 540.0, height: 520.0 });
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 416.0, height: 380.0 });
        let initial = view_of(&controller).bounds.clone();
        controller.host.children.clear();
        controller.host.views.get_mut(&current_view(&controller)).unwrap().focused = false;
        for height in [320.0, 350.0, 500.0, 700.0, 550.0, 300.0] {
            controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 416.0, height });
        }
        assert!(controller.host.children.is_empty());
        assert!(!view_of(&controller).focused);
        assert_eq!(view_of(&controller).bounds, initial);
    }

    #[core::prelude::v1::test]
    fn refreshes_annotation_boundary_only_when_it_changed() {
        let mut controller = new_controller(1200.0, 800.0);
        let contents = controller.host.view_contents(1);
        controller.mark_ready(contents);
        controller.open_dialog(BrowserOverlayDialogRequest {
            anchor: Some(BrowserBounds { x: 700.0, y: 500.0, width: 100.0, height: 30.0 }),
            annotation: Some(parse_browser_capture(&json!({
                "version": 1, "id": "bc_page", "ordinal": 1, "label": "Button: Save", "capturedAt": "2026-09-07T00:00:00.000Z",
                "page": { "title": "Example", "url": "https://example.test" },
                "target": { "kind": "element", "tagName": "button", "bounds": { "x": 10, "y": 10, "width": 100, "height": 30 } },
                "viewport": { "width": 800, "height": 600, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 1 }
            }), "").unwrap()),
            ..dialog_request("annotation-refresh")
        });
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 416.0, height: 300.0 });
        clear_view_messages(&mut controller);
        controller.refresh_annotation_overlay();
        assert!(configs(&controller).is_empty());
        controller.host.annotation_bounds = Some(BrowserBounds { x: 10.0, y: 20.0, width: 300.0, height: 200.0 });
        controller.refresh_annotation_overlay();
        let config = configs(&controller).pop().unwrap();
        assert_eq!(config.boundary, Some(BrowserBounds { x: 10.0, y: 20.0, width: 300.0, height: 200.0 }));
    }

    #[core::prelude::v1::test]
    fn recreates_crashed_overlay_on_next_open() {
        let mut controller = new_controller(1200.0, 800.0);
        let previous = current_view(&controller);
        controller.on_view_render_process_gone(previous);
        assert!(controller.host.views.get(&previous).unwrap().destroyed);
        controller.open_menu(menu_request());
        let next = current_view(&controller);
        assert_ne!(next, previous);
        assert!(!controller.host.views.get(&previous).unwrap().sent.iter().any(|message| matches!(message, BrowserOverlayViewMessage::Config(_))));
    }

    #[core::prelude::v1::test]
    fn keeps_model_menu_bounds_when_height_changes_while_open() {
        let mut controller = new_controller(1440.0, 900.0);
        let contents = controller.host.view_contents(1);
        controller.mark_ready(contents);
        let anchor = BrowserBounds { x: 700.0, y: 840.0, width: 140.0, height: 32.0 };
        controller.open_menu(BrowserOverlayMenuRequest {
            width: Some(240.0),
            maxHeight: Some(480.0),
            anchor: anchor.clone(),
            items: Vec::new(),
            modelMenu: Some(json!({ "models": [] })),
            ..menu_request()
        });
        let config = configs(&controller).pop().unwrap();
        assert_eq!(config.width, Some(240.0));
        assert_eq!(config.maxHeight, Some(480.0));
        assert_eq!(config.autoWidth, Some(false));
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 240.0, height: 474.0 });
        let shown_model = shown(&controller).pop().unwrap();
        assert_eq!(shown_model.placement.as_deref(), Some("top-end"));
        assert_eq!(shown_model.menuOffset, Some(MenuOffset { x: 256.0, y: 278.0 }));
        assert_eq!(shown_model.menuBottom, Some(68.0));
        assert_eq!(shown_model.menuFrame, Some(MenuFrame { x: 600.0, y: 358.0, viewportWidth: 1440.0, viewportHeight: 900.0 }));
        assert_eq!(view_of(&controller).bounds, BrowserBounds { x: 344.0, y: 80.0, width: 752.0, height: 820.0 });

        let initial = view_of(&controller).bounds.clone();
        let sent_before = view_of(&controller).sent.len();
        controller.open_menu(BrowserOverlayMenuRequest {
            refresh: Some(true),
            width: Some(240.0),
            maxHeight: Some(480.0),
            anchor,
            items: Vec::new(),
            modelMenu: Some(json!({ "models": [] })),
            ..menu_request()
        });
        controller.show_rendered(contents, BrowserOverlayRendered { requestId: 1.0, width: 240.0, height: 282.0 });
        assert_eq!(view_of(&controller).bounds, initial);
        assert_eq!(view_of(&controller).sent.len(), sent_before + 1);
        assert!(matches!(view_of(&controller).sent.last(), Some(BrowserOverlayViewMessage::Config(config)) if config.requestId == 1.0));
    }

    impl BrowserOverlayController<FakeHost> {
        fn mark_hidden_for_test(&mut self, request_id: f64) {
            let contents = self.host.view_contents(self.entry.as_ref().unwrap().view);
            self.mark_hidden(contents, BrowserOverlayVisibilityRequest { requestId: request_id });
        }
    }
}

pub fn observe_browser_overlay_outside_pointer<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    contents: BrowserOverlayContentsId,
    is_user_surface: Option<Rc<dyn Fn() -> bool>>,
) {
    controller.observe_outside_pointer(contents, is_user_surface);
}

pub fn is_browser_overlay_view<H: BrowserOverlayHost>(
    controller: &BrowserOverlayController<H>,
    view: BrowserOverlayViewId,
) -> bool {
    controller.is_overlay_view(view)
}

pub fn attach_browser_overlay_window<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    window: BrowserOverlayWindowId,
) {
    controller.attach_window(window);
}

pub fn open_browser_overlay_menu<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    request: BrowserOverlayMenuRequest,
) {
    controller.open_menu(request);
}

pub fn open_browser_overlay_dialog<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    request: BrowserOverlayDialogRequest,
) {
    controller.open_dialog(request);
}

pub fn close_browser_overlay_menu<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    menu_id: Option<&str>,
    reason: &str,
) {
    controller.close_menu(menu_id, reason);
}

pub fn close_browser_overlay_dialog<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    dialog_id: Option<&str>,
    reason: &str,
) {
    controller.close_dialog(dialog_id, reason);
}

pub fn request_browser_overlay_dialog_dismiss<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    dialog_id: Option<&str>,
) {
    controller.request_dialog_dismiss(dialog_id);
}

pub fn request_browser_overlay_host_confirm<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    contents: BrowserOverlayContentsId,
    payload: BrowserOverlayVisibilityRequest,
) {
    controller.request_host_confirm(contents, payload);
}

pub fn resolve_browser_overlay_host_confirm<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    payload: BrowserOverlayHostConfirmResult,
) {
    controller.resolve_host_confirm(payload);
}

pub fn focus_browser_overlay<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    contents: BrowserOverlayContentsId,
) {
    controller.focus(contents);
}

pub fn is_browser_overlay_sender<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    contents: BrowserOverlayContentsId,
) -> bool {
    controller.is_sender(contents)
}

pub fn mark_browser_overlay_ready<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    contents: BrowserOverlayContentsId,
) {
    controller.mark_ready(contents);
}

pub fn show_browser_overlay_rendered<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    contents: BrowserOverlayContentsId,
    rendered: BrowserOverlayRendered,
) {
    controller.show_rendered(contents, rendered);
}

pub fn mark_browser_overlay_hidden<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    contents: BrowserOverlayContentsId,
    payload: BrowserOverlayVisibilityRequest,
) {
    controller.mark_hidden(contents, payload);
}

pub fn activate_browser_overlay_item<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    contents: BrowserOverlayContentsId,
    request: &BrowserOverlayActivateRequest,
) {
    controller.activate_item(contents, request);
}

pub fn dismiss_browser_overlay<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    contents: BrowserOverlayContentsId,
    request: &BrowserOverlayDismissRequest,
) {
    controller.dismiss(contents, request);
}

pub fn submit_browser_overlay_form<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
    contents: BrowserOverlayContentsId,
    action: &BrowserOverlayFormAction,
) {
    controller.submit_form(contents, action);
}

pub fn destroy_browser_overlay<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
) {
    controller.destroy();
}

pub fn refresh_browser_annotation_overlay<H: BrowserOverlayHost>(
    controller: &mut BrowserOverlayController<H>,
) {
    controller.refresh_annotation_overlay();
}
