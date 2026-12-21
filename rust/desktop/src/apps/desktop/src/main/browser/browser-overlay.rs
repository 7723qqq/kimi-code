//! Port of `apps/desktop/src/main/browser/browser-overlay.ts` (787 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayEntry {
    pub host: Value,
    pub view: Value,
    pub ready: bool,
    pub zoom: f64,
    pub disposed: bool,
    pub visible: bool,
    pub nextRequestId: f64,
    pub current: Value,
    pub closingRequestId: Value,
    pub hostConfirmRequestId: Value,
    pub restoreFocusOnHide: bool,
    pub initialUrl: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayPositionInput {
    pub contentWidth: f64,
    pub contentHeight: f64,
    pub config: Value,
    pub cardWidth: f64,
    pub cardHeight: f64,
    pub allowFlip: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayLayout {
    pub bounds: Value,
    pub placement: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserModelOverlayLayoutInput {
    pub contentWidth: f64,
    pub contentHeight: f64,
    pub anchor: Value,
    pub menuHeight: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserModelOverlayLayout {
    pub bounds: Value,
    pub menuOffset: Value,
    pub menuBottom: f64,
    pub menuFrame: Value,
}
pub const MODEL_OVERLAY_MENU_WIDTH: i64 = 240;
pub const MODEL_OVERLAY_MAX_HEIGHT: i64 = 480;
pub const MODEL_OVERLAY_ANCHOR_OFFSET: i64 = 8;
pub const MODEL_OVERLAY_FLYOUT_RESERVE_X: i64 = 244;
pub const MODEL_OVERLAY_FLYOUT_RESERVE_TOP: i64 = 260;
pub const MODEL_OVERLAY_FLYOUT_RESERVE_BOTTOM: i64 = 320;
