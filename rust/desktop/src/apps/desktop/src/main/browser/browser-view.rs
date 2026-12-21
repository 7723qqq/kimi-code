//! Port of `apps/desktop/src/main/browser/browser-view.ts` (2850 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-view.ts";
pub const TS_LINES: usize = 2850;

pub const TS_FUNCTIONS: &[&str] = &["setBrowserPagePersistence", "setLocalPagesExtraPrivileges", "setLocalPagesPolicy", "browserLocalPagesAllowed", "agentLocalFilesEnabled", "isBrowserOccluded", "browserHostLayerOrder", "setBrowserOccluded", "keepBrowserPageRendering", "isAllowedBrowserUrl", "isLocalFileUrl", "browserDownloadsDirectory", "browserHistoryTargetIsLocalFile", "normalizeBrowserAddress", "applyBrowserUserAgentPreference", "retryBrowserViewDownload", "grantBrowserUnload", "takeBrowserUnloadGrant", "takeLocalLinkGrant", "attachBrowserWindow", "getBrowserState", "applyBrowserAutoplayPolicy", "applyBrowserSound", "restoreBrowser", "suspendBrowser", "cloneBrowser", "listBrowserStates", "getBrowserGeneration", "getBrowserPage", "setBrowserBounds", "setBrowserVisible", "navigateBrowser", "openBrowserLocalFile", "browserGoBack", "browserGoForward", "browserReload", "runBrowserHistoryNavigation", "browserZoom", "applyDefaultBrowserZoom", "browserFind", "browserStopFind", "browserPrint", "captureBrowserScreenshot", "updateBrowserDeviceMode", "toggleBrowserDeviceMode", "browserStopLoading", "waitForBrowserLoad", "browserIdsForSite", "clearBrowserSiteData", "clearBrowserData", "closeBrowser", "destroyBrowserView", "updateBrowserFocusEmulation", "browserTabCommand"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserEntrySnapshot", "interface"),
    ("BrowserZoomAction", "type"),
    ("DeviceGuard", "type"),
    ("setBrowserPagePersistence", "function"),
    ("setLocalPagesExtraPrivileges", "function"),
    ("setLocalPagesPolicy", "function"),
    ("browserLocalPagesAllowed", "function"),
    ("agentLocalFilesEnabled", "function"),
    ("isBrowserOccluded", "function"),
    ("browserHostLayerOrder", "function"),
    ("setBrowserOccluded", "function"),
    ("keepBrowserPageRendering", "function"),
    ("isAllowedBrowserUrl", "function"),
    ("isLocalFileUrl", "function"),
    ("browserDownloadsDirectory", "function"),
    ("browserHistoryTargetIsLocalFile", "function"),
    ("normalizeBrowserAddress", "function"),
    ("applyBrowserUserAgentPreference", "function"),
    ("retryBrowserViewDownload", "function"),
    ("grantBrowserUnload", "function"),
    ("takeBrowserUnloadGrant", "function"),
    ("takeLocalLinkGrant", "function"),
    ("attachBrowserWindow", "function"),
    ("getBrowserState", "function"),
    ("applyBrowserAutoplayPolicy", "function"),
    ("applyBrowserSound", "function"),
    ("restoreBrowser", "function"),
    ("suspendBrowser", "function"),
    ("cloneBrowser", "function"),
    ("listBrowserStates", "function"),
    ("getBrowserGeneration", "function"),
    ("getBrowserPage", "function"),
    ("setBrowserBounds", "function"),
    ("setBrowserVisible", "function"),
    ("navigateBrowser", "function"),
    ("openBrowserLocalFile", "function"),
    ("browserGoBack", "function"),
    ("browserGoForward", "function"),
    ("browserReload", "function"),
    ("runBrowserHistoryNavigation", "function"),
    ("browserZoom", "function"),
    ("applyDefaultBrowserZoom", "function"),
    ("browserFind", "function"),
    ("browserStopFind", "function"),
    ("browserPrint", "function"),
    ("captureBrowserScreenshot", "function"),
    ("updateBrowserDeviceMode", "function"),
    ("toggleBrowserDeviceMode", "function"),
    ("browserStopLoading", "function"),
    ("waitForBrowserLoad", "function"),
    ("browserIdsForSite", "function"),
    ("clearBrowserSiteData", "function"),
    ("clearBrowserData", "function"),
    ("closeBrowser", "function"),
    ("destroyBrowserView", "function"),
    ("updateBrowserFocusEmulation", "function"),
    ("browserTabCommand", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserEntry {
    pub browserId: Value,
    pub restoreUrl: String,
    pub restoring: Value,
    pub view: Value,
    pub autoplayPolicy: Value,
    pub soundOverride: Value,
    pub bounds: Value,
    pub hasVisibleBounds: bool,
    pub displayed: Value,
    pub requestedVisible: bool,
    pub pageRenderable: bool,
    pub state: Value,
    pub generation: f64,
    pub committedGeneration: f64,
    pub domReadyGeneration: f64,
    pub completeGeneration: f64,
    pub waiters: Value,
    pub deviceApplyRevision: f64,
    pub deviceSyncPending: bool,
    pub deviceSyncInFlight: f64,
    pub deviceSyncFailedGeneration: Value,
    pub deviceEmulationBlocked: bool,
    pub deviceReloadAwaitingUnload: bool,
    pub appliedDeviceProfile: Value,
    pub pageDeviceProfile: Value,
    pub userAgentSync: Value,
    pub deferredNavigation: Value,
    pub deviceUpdateChain: Value,
    pub keepPageOnRefusedUnload: Value,
    pub addressLoad: Value,
    pub downloadGeneration: f64,
    pub downloadHandoff: Value,
    pub unloadTarget: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnloadTarget {
    pub kind: String,
    pub url: String,
    pub post: bool,
    pub postData: Value,
    pub at: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDeferredNavigation {
    pub generation: f64,
    pub favicon: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserLoadWaiter {
    pub state: String,
    pub generation: f64,
    pub resolve: Value,
    pub reject: Value,
    pub timer: Value,
    pub disposeAbort: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserEntrySnapshot {
    pub browserId: Value,
    pub state: Value,
    pub generation: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BeforeUnloadOptions {
    pub target: Value,
    pub retry: Value,
    pub prompt: Value,
    pub onLeave: Value,
    pub onStay: Value,
    pub onRefused: Value,
    pub onDecided: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserHistorySnapshot {
    pub entries: Vec<Value>,
    pub index: f64,
    pub postData: Value,
}
pub type BrowserZoomAction = String;
pub const BROWSER_ZOOM_ACTION_VALUES: &[&str] = &["in", "out", "reset"];
pub type DeviceGuard = Value;
