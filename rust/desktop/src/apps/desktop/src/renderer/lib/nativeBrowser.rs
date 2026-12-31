//! Port of `apps/desktop/src/renderer/lib/nativeBrowser.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/nativeBrowser.ts";
pub const TS_LINES: usize = 148;

pub const TS_FUNCTIONS: &[&str] = &["getNativeBrowserBridge", "canUseNativeBrowser", "getLocalFileBrowserBridge", "getNativeBrowserAutomationBridge"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("NativeBrowserBridge", "interface"),
    ("NativeBrowserAutomationBridge", "interface"),
    ("LocalFileBrowserBridge", "interface"),
    ("getNativeBrowserBridge", "function"),
    ("canUseNativeBrowser", "function"),
    ("getLocalFileBrowserBridge", "function"),
    ("getNativeBrowserAutomationBridge", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeBrowserBridge {
    pub browserGetSessions: Value,
    pub browserSaveSessions: Value,
    pub browserSuspend: Value,
    pub getBrowserState: Value,
    pub browserNavigate: Value,
    pub browserBack: Value,
    pub browserForward: Value,
    pub browserReload: Value,
    pub browserFind: Value,
    pub browserId: Value,
    pub text: String,
    pub options: Value,
    pub browserStopFind: Value,
    pub browserPrint: Value,
    pub browserZoom: Value,
    pub browserToggleDeviceMode: Value,
    pub browserSetDeviceMode: Value,
    pub request: Value,
    pub browserCaptureScreenshot: Value,
    pub browserFocusChrome: Value,
    pub browserGetSites: Value,
    pub browserGetSite: Value,
    pub browserSetSitePermission: Value,
    pub browserSetSiteAutoplay: Value,
    pub browserSetSiteSound: Value,
    pub browserClearSiteData: Value,
    pub browserGetSystemPermissionStates: Value,
    pub browserOpenSystemPermissionSettings: Value,
    pub browserGetData: Value,
    pub browserUpdatePreferences: Value,
    pub browserChooseAgentDownloadDirectory: Value,
    pub browserCheckDownloadsAccess: Value,
    pub browserClearHistory: Value,
    pub browserClearDownloads: Value,
    pub browserOpenDownload: Value,
    pub browserGetDownloads: Value,
    pub browserRemoveDownload: Value,
    pub browserWatchDownloads: Value,
    pub onBrowserDownloads: Value,
    pub browserClearData: Value,
    pub browserSetBounds: Value,
    pub browserSetOccluded: Value,
    pub browserSetFocusEmulation: Value,
    pub browserSetVisible: Value,
    pub browserClose: Value,
    pub browserClone: Value,
    pub browserTabCommand: Value,
    pub onBrowserState: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeBrowserAutomationBridge {
    pub onBrowserAutomationUiRequest: Value,
    pub browserAutomationUiRespond: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalFileBrowserBridge {
    pub browserOpenLocalFile: Value,
    pub browserLocalPagesAllowed: Value,
}

/// Every method `getNativeBrowserBridge` requires before handing out the bridge.
pub const REQUIRED_NATIVE_BROWSER_METHODS: &[&str] = &[
    "getBrowserState",
    "browserNavigate",
    "browserBack",
    "browserForward",
    "browserReload",
    "browserFind",
    "browserStopFind",
    "browserPrint",
    "browserZoom",
    "browserToggleDeviceMode",
    "browserSetDeviceMode",
    "browserCaptureScreenshot",
    "browserSetOccluded",
    "browserSetFocusEmulation",
    "browserFocusChrome",
    "browserGetSites",
    "browserGetSite",
    "browserSetSitePermission",
    "browserSetSiteAutoplay",
    "browserSetSiteSound",
    "browserClearSiteData",
    "browserGetSystemPermissionStates",
    "browserOpenSystemPermissionSettings",
    "browserGetData",
    "browserUpdatePreferences",
    "browserClearHistory",
    "browserClearDownloads",
    "browserOpenDownload",
    "browserGetDownloads",
    "browserRemoveDownload",
    "browserWatchDownloads",
    "onBrowserDownloads",
    "browserClearData",
    "browserSetBounds",
    "browserSetVisible",
    "browserClose",
    "browserClone",
    "browserTabCommand",
    "browserGetSessions",
    "browserSaveSessions",
    "browserSuspend",
    "onBrowserState",
];

/// The first required method the candidate is missing, if any.
pub fn first_missing_browser_method(has: impl Fn(&str) -> bool) -> Option<&'static str> {
    REQUIRED_NATIVE_BROWSER_METHODS.iter().copied().find(|method| !has(method))
}

pub fn native_browser_available(has: impl Fn(&str) -> bool) -> bool {
    first_missing_browser_method(has).is_none()
}

pub fn local_file_browser_available(has: impl Fn(&str) -> bool) -> bool {
    has("browserOpenLocalFile")
}

pub fn native_browser_automation_available(has: impl Fn(&str) -> bool) -> bool {
    has("onBrowserAutomationUiRequest") && has("browserAutomationUiRespond")
}

pub fn bridge_candidate<T>(candidate: Option<T>) -> Option<T> {
    candidate
}

pub fn get_native_browser_bridge(
    candidate: Option<NativeBrowserBridge>,
    has: impl Fn(&str) -> bool,
) -> Option<NativeBrowserBridge> {
    if !native_browser_available(has) {
        return None;
    }
    bridge_candidate(candidate)
}

pub fn can_use_native_browser(has: impl Fn(&str) -> bool) -> bool {
    native_browser_available(has)
}

pub fn get_local_file_browser_bridge(
    candidate: Option<LocalFileBrowserBridge>,
    has: impl Fn(&str) -> bool,
) -> Option<LocalFileBrowserBridge> {
    if !local_file_browser_available(has) {
        return None;
    }
    candidate
}

pub fn get_native_browser_automation_bridge(
    candidate: Option<NativeBrowserAutomationBridge>,
    has: impl Fn(&str) -> bool,
) -> Option<NativeBrowserAutomationBridge> {
    if !native_browser_automation_available(has) {
        return None;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn all() -> HashSet<&'static str> {
        REQUIRED_NATIVE_BROWSER_METHODS.iter().copied().collect()
    }

    #[core::prelude::v1::test]
    fn requires_every_method() {
        let set = all();
        assert!(native_browser_available(|method| set.contains(method)));
        assert_eq!(first_missing_browser_method(|method| set.contains(method)), None);
        for missing in REQUIRED_NATIVE_BROWSER_METHODS {
            let without: HashSet<&str> = set.iter().copied().filter(|m| m != missing).collect();
            assert_eq!(first_missing_browser_method(|method| without.contains(method)), Some(*missing));
            assert!(!native_browser_available(|method| without.contains(method)));
        }
        assert_eq!(REQUIRED_NATIVE_BROWSER_METHODS.len(), 42);
    }

    #[core::prelude::v1::test]
    fn local_file_and_automation_bridges_need_their_own_methods() {
        let set = all();
        assert!(!local_file_browser_available(|method| set.contains(method)));
        assert!(local_file_browser_available(|method| method == "browserOpenLocalFile"));
        assert!(!native_browser_automation_available(|method| set.contains(method)));
        assert!(!native_browser_automation_available(|method| method == "onBrowserAutomationUiRequest"));
        assert!(native_browser_automation_available(|method| method == "onBrowserAutomationUiRequest" || method == "browserAutomationUiRespond"));
    }
}
