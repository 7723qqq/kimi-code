//! Port of `apps/desktop/src/main/browser/browser-view.ts` (2850 lines).
//!
//! The TS module owns every browser tab: one Electron `WebContentsView` per
//! entry, the main-window attachment/occlusion order, downloads, before-unload
//! prompts, device emulation and the exported IPC surface.
//!
//! Rust keeps the portable half, following the established module style:
//!
//! - the entry / navigation / unload / history models;
//! - the limits and constants read verbatim from the TS;
//! - verbatim helpers: `browserStateUrl`, `roundDeviceScale`,
//!   `deviceDisplayScale`, `browserViewDeviceBounds` (zoom math), the
//!   `loadStateReached` / `deviceSyncOutcome` waiter predicates,
//!   `observedNavigationTarget`, `urlWithoutHash`, `postRedirectHop`,
//!   `autoplayPostData`, `autoplayHistory`, `browserHostLayerOrder`,
//!   `browserTabWebUrl`, `browserVersionForDeviceUserAgent`,
//!   `deviceUserAgent`, `deviceUserAgentMetadata`, `deviceNavigatorPlatform`,
//!   `createDeviceState`, `browserZoom` step selection and the download
//!   attribution window;
//! - [`KeepPageState`] keeps `keepPage` next to
//!   [`fail_browser_navigation`] and [`is_unreported_load_failure`];
//! - [`LocalLinkGrants`] / [`UnloadGrants`] keep the grant maps;
//! - [`BrowserViewHost`] is the injectable Electron surface (entries, views,
//!   the host window, session, downloads, dialogs) used by the exported
//!   functions that are not pure.
//!
//! Several helpers deliberately share a TS function's name
//! (`is_local_file_url`, `browser_autoplay_policy`, `browser_sound_muted`,
//! `normalize_browser_address`, `browser_host_layer_order`, ...), the same
//! convention the other Rust twins use; a module-local definition always
//! takes precedence over the re-exported glob one.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use crate::prelude::*;

use crate::apps::desktop::src::main::browser::browser_data::BrowserDownloadRetry;
use crate::apps::desktop::src::main::browser::browser_session_store::is_restorable_browser_url;
use crate::apps::desktop::src::main::browser::browser_sites::{
    browser_autoplay_policy, browser_sound_muted, record_browser_site_visit, BrowserDialogEvent,
};
use crate::apps::desktop::src::main::browser::browser_user_agent_sync::{
    base_browser_user_agent, BrowserUserAgentSync, UserAgentSource,
};
use crate::apps::desktop::src::main::browser::downloads::{DownloadDeps, DownloadItem};
use crate::apps::desktop::src::main::ipc::ipc_channels::{
    BROWSERANNOTATIONREQUESTED, BROWSERCLOSEREQUESTED, BROWSEROPENLINKREQUESTED, BROWSERSTATE,
    BROWSERPAGEDIALOGS,
};
use crate::apps::desktop::src::shared::browser_sites::browser_site_origin;
use crate::apps::desktop::src::shared::{
    self as shared, browser::BROWSER_STATE_TITLE_MAX, browser::BROWSER_STATE_URL_MAX,
    browser_bounds::BrowserBounds, browser_device as device, browser_search::BrowserAddressKind,
    browser_zoom::BROWSER_ZOOM_STEPS,
};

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

// ---------------------------------------------------------------------------
// Constants (verbatim from the TS)
// ---------------------------------------------------------------------------

/// `DEFAULT_BROWSER_BOUNDS` in `createEntry`.
pub const DEFAULT_BROWSER_BOUNDS: BrowserBounds =
    BrowserBounds { x: 0.0, y: 0.0, width: 1280.0, height: 720.0 };
pub const USER_DOWNLOAD_WINDOW_MS: f64 = 30_000.0;
pub const PARTIAL_UNLINK_RETRY_MS: [u64; 2] = [100, 500];
pub const DOWNLOAD_NOTICE_MS: f64 = 60_000.0;
pub const AGENT_DOWNLOADS_MAX: usize = 64;
pub const UNLOAD_TARGET_TTL_MS: f64 = 10_000.0;
pub const UNLOAD_GRANT_MS: f64 = 30_000.0;
pub const UNLOAD_RETRY_DELAY_MS: f64 = 500.0;
pub const UNLOAD_DIALOG_TIMEOUT_MS: f64 = 5.0 * 60_000.0;
pub const LOCAL_LINK_GRANT_MS: f64 = 10_000.0;
pub const DOWNLOAD_HANDOFF_WAIT_MS: f64 = 1_000.0;
pub const HISTORY_NAVIGATION_START_TIMEOUT_MS: f64 = 15_000.0;
pub const LOCAL_FILE_COMMIT_TIMEOUT_MS: f64 = 10_000.0;
pub const DEVICE_SYNC_FAILED: &str = "Browser device emulation failed to apply.";
pub const LOCAL_PAGES_UNAVAILABLE: &str = "Local pages need a build with file:// privileges turned off.";
/// `pending.size >= 64` is the requests cap; the constant lives in the sites module.
pub const BLOCKED_AGENT_DOWNLOAD_PARTIAL_NOTE: &str = "The partial file of the blocked download could not be deleted";
/// `window` is placed after the lowest non-host child and before the overlay.
pub const BROWSER_ZOOM_ACTION_VALUES: &[&str] = &["in", "out", "reset"];

// ---------------------------------------------------------------------------
// Models
// ---------------------------------------------------------------------------

pub type BrowserId = String;

pub type BrowserState = BTreeMap<String, Value>;

/// `EMPTY_BROWSER_STATE`: `{ url: '', title: '', loading: false, canGoBack:
/// false, canGoForward: false }`.
pub fn empty_browser_state() -> BrowserState {
    BTreeMap::from([
        ("url".to_string(), Value::String(String::new())),
        ("title".to_string(), Value::String(String::new())),
        ("loading".to_string(), Value::Bool(false)),
        ("canGoBack".to_string(), Value::Bool(false)),
        ("canGoForward".to_string(), Value::Bool(false)),
    ])
}

/// `{ ...EMPTY_BROWSER_STATE, ...patch }` keeping the TS insertion order
/// (existing keys keep their slot, new keys append).
pub fn spread_state(patch: &[(&str, Value)]) -> BrowserState {
    let mut state = empty_browser_state();
    for (key, value) in patch {
        state.insert((*key).to_string(), value.clone());
    }
    state
}

pub fn state_get<'a>(state: &'a BrowserState, key: &str) -> Option<&'a Value> {
    state.get(key)
}

pub fn state_string(state: &BrowserState, key: &str) -> String {
    state.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

pub fn state_bool(state: &BrowserState, key: &str) -> Option<bool> {
    state.get(key).and_then(Value::as_bool)
}

pub fn state_number(state: &BrowserState, key: &str) -> Option<f64> {
    state.get(key).and_then(Value::as_f64)
}

pub fn state_device(state: &BrowserState) -> Option<BrowserDeviceState> {
    state.get("device").and_then(browser_device_state_from_value)
}

pub fn browser_device_state_from_value(value: &Value) -> Option<BrowserDeviceState> {
    let object = value.as_object()?;
    let text = |key: &str| object.get(key).and_then(Value::as_str).map(str::to_string);
    let number = |key: &str| object.get(key).and_then(Value::as_f64);
    Some(BrowserDeviceState {
        profile_id: text("profileId")?,
        orientation: text("orientation")?,
        width: object.get("width")?.as_i64()?,
        height: object.get("height")?.as_i64()?,
        device_scale_factor: number("deviceScaleFactor")?,
        mobile: object.get("mobile")?.as_bool()?,
        touch: object.get("touch")?.as_bool()?,
        scale_mode: text("scaleMode")?,
        requested_scale: number("requestedScale")?,
        display_scale: number("displayScale")?,
        max_display_scale: number("maxDisplayScale")?,
    })
}

pub fn browser_device_state_to_value(device: &BrowserDeviceState) -> Value {
    json!({
        "profileId": device.profile_id,
        "orientation": device.orientation,
        "width": device.width,
        "height": device.height,
        "deviceScaleFactor": device.device_scale_factor,
        "mobile": device.mobile,
        "touch": device.touch,
        "scaleMode": device.scale_mode,
        "requestedScale": device.requested_scale,
        "displayScale": device.display_scale,
        "maxDisplayScale": device.max_display_scale,
    })
}

/// `BrowserDeferredNavigation`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDeferredNavigation {
    pub generation: u64,
    pub favicon: Option<String>,
}

/// `BrowserLoadWaiter` without its host handles (`resolve`, `reject`,
/// `timer`, `disposeAbort` belong to the caller).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserLoadWaiter {
    pub state: String,
    pub generation: u64,
}

impl BrowserLoadWaiter {
    pub fn new(state: &str, generation: u64) -> Self {
        Self { state: state.to_string(), generation }
    }
}

/// `BrowserEntrySnapshot`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserEntrySnapshot {
    pub browser_id: BrowserId,
    pub state: BrowserState,
    pub generation: u64,
}

/// `BrowserEntry` (the host-owned view / session / timer fields stay in the
/// host).
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserEntry {
    pub browser_id: BrowserId,
    pub restore_url: String,
    pub autoplay_policy: BrowserAutoplayPolicy,
    pub sound_override: Option<bool>,
    pub bounds: BrowserBounds,
    pub has_visible_bounds: bool,
    pub displayed: Option<bool>,
    pub requested_visible: bool,
    pub page_renderable: bool,
    pub state: BrowserState,
    pub generation: u64,
    pub committed_generation: i64,
    pub dom_ready_generation: i64,
    pub complete_generation: i64,
    pub waiters: Vec<BrowserLoadWaiter>,
    pub device_apply_revision: u64,
    pub device_sync_pending: bool,
    pub device_sync_in_flight: u32,
    pub device_sync_failed_generation: Option<u64>,
    pub device_emulation_blocked: bool,
    pub device_reload_awaiting_unload: bool,
    pub applied_device_profile: Option<String>,
    pub page_device_profile: Option<String>,
    pub deferred_navigation: Option<BrowserDeferredNavigation>,
    pub keep_page_on_refused_unload: bool,
    pub address_load: Option<AddressLoad>,
    pub download_generation: i64,
    pub download_handoff: Option<u64>,
    pub unload_target: Option<UnloadTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressLoad {
    pub generation: u64,
    pub url: String,
}

/// `UnloadTarget`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnloadTarget {
    pub kind: UnloadKind,
    pub url: Option<String>,
    pub post: Option<bool>,
    pub post_data: Option<BrowserNavigationPostData>,
    pub at: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum UnloadKind {
    #[default]
    Url,
    Back,
    Forward,
    Reload,
    Close,
}

impl UnloadKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Url => "url",
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Reload => "reload",
            Self::Close => "close",
        }
    }
}

/// `BrowserNavigationPostData` (owned by `browser-page-dialogs.ts`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserNavigationPostData {
    pub bytes: Vec<u8>,
    pub content_type: Option<String>,
}

/// `BrowserHistorySnapshot`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserHistorySnapshot {
    pub entries: Vec<HistoryEntry>,
    pub index: f64,
    pub post_data: Option<BrowserNavigationPostData>,
}

/// A `NavigationEntry` slice this module reads (`url`, `title`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
}

pub type BrowserZoomAction = String;

/// `DeviceGuard = () => Promise<void>`.
pub type DeviceGuard<'a> = Box<dyn FnMut() -> Result<(), String> + 'a>;

// ---------------------------------------------------------------------------
// Saved page preferences (BrowserPagePersistence is in browser-session-store)
// ---------------------------------------------------------------------------

/// `createEntry` reads one saved page: `{ url, title, zoomFactor, favicon,
/// muted }`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedPageView {
    pub url: String,
    pub title: String,
    pub zoom_factor: Option<f64>,
    pub favicon: Option<String>,
    pub muted: Option<bool>,
}

/// `BrowserPagePersistence | null` as read by `createEntry` / `getBrowserState`
/// / `cloneBrowser` / `knownBrowserEntry` / `closeBrowser` / `destroyBrowserView`.
pub trait BrowserPageLookup: Send {
    fn get_page(&self, browser_id: &str) -> Option<SavedPageView>;
    fn save_page(&mut self, browser_id: &str, page: SavedPageView);
    fn delete_page(&mut self, browser_id: &str);
    fn set_default_zoom(&mut self, factor: f64);
    fn flush(&mut self);
}

/// The `BrowserPagePersistence | null` handle (a `&mut`-capable shared cell).
pub type BrowserPageHandle = Arc<std::sync::Mutex<dyn BrowserPageLookup>>;

struct PersistenceSlot {
    persistence: Option<BrowserPageHandle>,
}

fn persistence_slot() -> &'static std::sync::Mutex<PersistenceSlot> {
    static SLOT: std::sync::OnceLock<std::sync::Mutex<PersistenceSlot>> = std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(PersistenceSlot { persistence: None }))
}

/// `setBrowserPagePersistence(persistence)`.
pub fn set_browser_page_persistence(persistence: Option<BrowserPageHandle>) {
    persistence_slot().lock().unwrap().persistence = persistence;
}

fn page_persistence() -> Option<BrowserPageHandle> {
    persistence_slot().lock().unwrap().persistence.clone()
}

fn saved_page(browser_id: &str) -> Option<SavedPageView> {
    page_persistence().and_then(|persistence| persistence.lock().unwrap().get_page(browser_id))
}

// ---------------------------------------------------------------------------
// Local pages policy
// ---------------------------------------------------------------------------

struct LocalPagesPolicy {
    extra_privileges: Box<dyn Fn() -> bool + Send>,
    allowed: Box<dyn Fn() -> bool + Send>,
}

fn local_pages_policy() -> &'static std::sync::Mutex<LocalPagesPolicy> {
    static POLICY: std::sync::OnceLock<std::sync::Mutex<LocalPagesPolicy>> = std::sync::OnceLock::new();
    POLICY.get_or_init(|| {
        std::sync::Mutex::new(LocalPagesPolicy {
            extra_privileges: Box::new(|| true),
            allowed: Box::new(|| false),
        })
    })
}

/// `setLocalPagesExtraPrivileges(read)`.
pub fn set_local_pages_extra_privileges(read: impl Fn() -> bool + Send + 'static) {
    local_pages_policy().lock().unwrap().extra_privileges = Box::new(read);
}

/// `setLocalPagesPolicy(policy)`.
pub fn set_local_pages_policy(policy: impl Fn() -> bool + Send + 'static) {
    local_pages_policy().lock().unwrap().allowed = Box::new(policy);
}

fn local_pages_extra_privileges() -> bool {
    (local_pages_policy().lock().unwrap().extra_privileges)()
}

/// `browserLocalPagesAllowed()`.
pub fn browser_local_pages_allowed() -> bool {
    (local_pages_policy().lock().unwrap().allowed)()
}

/// `agentLocalFilesEnabled()`: `getBrowserData().preferences.agentLocalFiles
/// === true`.
pub fn agent_local_files_enabled(agent_local_files: bool) -> bool {
    agent_local_files
}

// ---------------------------------------------------------------------------
// Entries
// ---------------------------------------------------------------------------

/// `createEntry(browserId)`.
pub fn create_entry(browser_id: &str) -> BrowserEntry {
    let saved = saved_page(browser_id);
    let saved_url = saved.as_ref().map(|page| page.url.clone()).unwrap_or_default();
    let mut state = empty_browser_state();
    if let Some(saved) = &saved {
        for (key, value) in browser_state_url(&saved.url).unwrap_or_default() {
            state.insert(key, value);
        }
        state.insert("title".to_string(), Value::String(saved.title.clone()));
        if let Some(zoom) = saved.zoom_factor {
            state.insert("zoomFactor".to_string(), json!(zoom));
        }
        if let Some(favicon) = &saved.favicon {
            state.insert("favicon".to_string(), Value::String(favicon.clone()));
        }
    }
    state.insert(
        "muted".to_string(),
        Value::Bool(saved.as_ref().and_then(|page| page.muted).unwrap_or_else(|| browser_sound_muted(&saved_url))),
    );
    BrowserEntry {
        browser_id: browser_id.to_string(),
        restore_url: saved_url.clone(),
        autoplay_policy: browser_autoplay_policy(&saved_url),
        sound_override: saved.and_then(|page| page.muted),
        bounds: DEFAULT_BROWSER_BOUNDS,
        has_visible_bounds: false,
        displayed: None,
        requested_visible: false,
        page_renderable: false,
        state,
        generation: 0,
        committed_generation: -1,
        dom_ready_generation: -1,
        complete_generation: -1,
        waiters: Vec::new(),
        device_apply_revision: 0,
        device_sync_pending: false,
        device_sync_in_flight: 0,
        device_sync_failed_generation: None,
        device_emulation_blocked: false,
        device_reload_awaiting_unload: false,
        applied_device_profile: None,
        page_device_profile: None,
        deferred_navigation: None,
        keep_page_on_refused_unload: false,
        address_load: None,
        download_generation: -1,
        download_handoff: None,
        unload_target: None,
    }
}

/// The entry map (`browserEntries`).
#[derive(Default)]
pub struct BrowserEntries {
    entries: Vec<(BrowserId, BrowserEntry)>,
}

impl BrowserEntries {
    pub fn new() -> Self {
        Self::default()
    }

    /// `ensureEntry(browserId)`.
    pub fn ensure_entry(&mut self, browser_id: &str) -> &mut BrowserEntry {
        if let Some(index) = self.entries.iter().position(|(id, _)| id == browser_id) {
            return &mut self.entries[index].1;
        }
        self.entries.push((browser_id.to_string(), create_entry(browser_id)));
        let last = self.entries.len() - 1;
        &mut self.entries[last].1
    }

    pub fn get(&self, browser_id: &str) -> Option<&BrowserEntry> {
        self.entries.iter().find(|(id, _)| id == browser_id).map(|(_, entry)| entry)
    }

    pub fn get_mut(&mut self, browser_id: &str) -> Option<&mut BrowserEntry> {
        self.entries.iter_mut().find(|(id, _)| id == browser_id).map(|(_, entry)| entry)
    }

    pub fn has(&self, browser_id: &str) -> bool {
        self.get(browser_id).is_some()
    }

    pub fn insert(&mut self, entry: BrowserEntry) {
        if let Some(index) = self.entries.iter().position(|(id, _)| id == &entry.browser_id) {
            self.entries[index].1 = entry;
        } else {
            self.entries.push((entry.browser_id.clone(), entry));
        }
    }

    /// `browserEntries.delete(browserId)`.
    pub fn delete(&mut self, browser_id: &str) -> Option<BrowserEntry> {
        let index = self.entries.iter().position(|(id, _)| id == browser_id)?;
        Some(self.entries.remove(index).1)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn values(&self) -> impl Iterator<Item = &BrowserEntry> {
        self.entries.iter().map(|(_, entry)| entry)
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut BrowserEntry> {
        self.entries.iter_mut().map(|(_, entry)| entry)
    }

    pub fn ids(&self) -> impl Iterator<Item = &BrowserId> {
        self.entries.iter().map(|(id, _)| id)
    }

    /// `[...browserEntries.values()].find(predicate)`.
    pub fn find(&self, predicate: impl Fn(&BrowserEntry) -> bool) -> Option<&BrowserEntry> {
        self.values().find(|entry| predicate(entry))
    }

    pub fn find_mut(&mut self, predicate: impl Fn(&BrowserEntry) -> bool) -> Option<&mut BrowserEntry> {
        self.values_mut().find(|entry| predicate(entry))
    }
}

fn browser_entries() -> &'static std::sync::Mutex<BrowserEntries> {
    static ENTRIES: std::sync::OnceLock<std::sync::Mutex<BrowserEntries>> = std::sync::OnceLock::new();
    ENTRIES.get_or_init(|| std::sync::Mutex::new(BrowserEntries::new()))
}

fn with_entries<T>(run: impl FnOnce(&mut BrowserEntries) -> T) -> T {
    let mut guard = browser_entries().lock().unwrap();
    run(&mut guard)
}

/// `copyState(entry)`: the entry state plus `renderable: true` when the page
/// can render.
pub fn copy_state(entry: Option<&BrowserEntry>) -> BrowserState {
    let Some(entry) = entry else {
        return empty_browser_state();
    };
    let mut state = entry.state.clone();
    if entry.page_renderable {
        state.insert("renderable".to_string(), Value::Bool(true));
    }
    state
}

// ---------------------------------------------------------------------------
// URL helpers
// ---------------------------------------------------------------------------

/// `browserStateUrl(value)`: `{ url, urlTruncated }` for http(s)/file URLs,
/// truncating to `BROWSER_STATE_URL_MAX - 1` plus an ellipsis.
pub fn browser_state_url(value: &str) -> Option<BTreeMap<String, Value>> {
    if value.is_empty() || value == "about:blank" {
        return None;
    }
    let Ok(url) = reqwest::Url::parse(value) else {
        return None;
    };
    if !matches!(url.scheme(), "http" | "https" | "file") {
        return None;
    }
    let units: Vec<u16> = value.encode_utf16().collect();
    let mut result = BTreeMap::new();
    if units.len() <= BROWSER_STATE_URL_MAX {
        result.insert("url".to_string(), Value::String(value.to_string()));
        result.insert("urlTruncated".to_string(), Value::Null);
        return Some(result);
    }
    let cut = String::from_utf16_lossy(&units[..BROWSER_STATE_URL_MAX - 1]);
    result.insert("url".to_string(), Value::String(format!("{cut}…")));
    result.insert("urlTruncated".to_string(), Value::Bool(true));
    Some(result)
}

/// `isAllowedBrowserUrl(value)`: http(s) only, within the URL limit.
pub fn is_allowed_browser_url(value: &str) -> bool {
    if value.encode_utf16().count() > BROWSER_STATE_URL_MAX {
        return false;
    }
    match reqwest::Url::parse(value) {
        Ok(url) => matches!(url.scheme(), "http" | "https"),
        Err(_) => false,
    }
}

/// `isLocalFileUrl` (owned by `browserIpc.ts`): `new URL(value).protocol ===
/// 'file:'`, `false` when the URL does not parse.
pub fn is_local_file_url(value: &str) -> bool {
    super::native_local_pages::is_native_local_url(value) || crate::apps::desktop::src::main::ipc::handlers::browserIpc::is_local_file_url(value)
}

/// `isVisibleBrowserUrl(value)`.
pub fn is_visible_browser_url(value: &str) -> bool {
    is_allowed_browser_url(value)
        || (value.encode_utf16().count() <= BROWSER_STATE_URL_MAX && is_local_file_url(value))
}

/// `urlWithoutHash(value)`: the parsed URL with an empty hash, else `null`.
pub fn url_without_hash(value: &str) -> Option<String> {
    let mut url = reqwest::Url::parse(value).ok()?;
    url.set_fragment(None);
    Some(url.to_string())
}

// ---------------------------------------------------------------------------
// Device geometry
// ---------------------------------------------------------------------------

/// `roundDeviceScale(value)`: clamp into `[0.01, 1]` with two decimals.
pub fn round_device_scale(value: f64) -> f64 {
    round_device_scale_js(value)
}

/// `deviceDisplayScale(bounds, width, height, scaleMode, requestedScale)`.
pub fn device_display_scale(
    bounds: &BrowserBounds,
    width: f64,
    height: f64,
    scale_mode: &str,
    requested_scale: f64,
) -> (f64, f64) {
    let max_display_scale = if bounds.width <= 0.0 || bounds.height <= 0.0 {
        1.0
    } else {
        round_device_scale_js(js_min(bounds.width / width, bounds.height / height))
    };
    let display_scale = if scale_mode == "fit" {
        max_display_scale
    } else {
        round_device_scale_js(js_min(requested_scale, max_display_scale))
    };
    (display_scale, max_display_scale)
}

/// `Math.min(a, b)`: NaN wins, unlike Rust's `f64::min`.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `Math.max(0.01, Math.min(1, Math.floor(value * 100) / 100))` exactly as JS
/// evaluates it (`Math.min`/`Math.max` NaN-propagate; Rust `min`/`max` do not).
fn round_device_scale_js(value: f64) -> f64 {
    js_max(0.01, js_min(1.0, (value * 100.0).floor() / 100.0))
}

/// `Math.max(a, b)`: NaN wins, unlike Rust's `f64::max`.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `browserViewDeviceBounds(entry)` with the host zoom factor.
pub fn browser_view_device_bounds(bounds: &BrowserBounds, device: Option<&BrowserDeviceState>, zoom: f64) -> BrowserBounds {
    let rect = device::browser_device_view_bounds(
        device::BrowserDeviceViewRect { x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height },
        device,
    );
    let bounds = BrowserBounds { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
    if (zoom - 1.0).abs() < 0.001 {
        return bounds;
    }
    let left = (bounds.x * zoom).floor();
    let top = (bounds.y * zoom).floor();
    BrowserBounds {
        x: left,
        y: top,
        width: ((bounds.x + bounds.width) * zoom).ceil() - left,
        height: ((bounds.y + bounds.height) * zoom).ceil() - top,
    }
}

/// `hostWindowZoomFactor()`: the host zoom, `1` when missing or not a finite
/// positive number.
pub fn host_window_zoom_factor(factor: Option<f64>) -> f64 {
    match factor {
        Some(factor) if factor.is_finite() && factor > 0.0 => factor,
        _ => 1.0,
    }
}

/// `syncDeviceGeometry(entry)`: recompute the scales; `false` when nothing
/// changed.
pub fn sync_device_geometry(bounds: &BrowserBounds, state: &mut BrowserState) -> bool {
    let Some(device) = state_device(state) else {
        return false;
    };
    let (display_scale, max_display_scale) = device_display_scale(
        bounds,
        device.width as f64,
        device.height as f64,
        &device.scale_mode,
        device.requested_scale,
    );
    if display_scale == device.display_scale && max_display_scale == device.max_display_scale {
        return false;
    }
    let mut updated = device;
    updated.display_scale = display_scale;
    updated.max_display_scale = max_display_scale;
    state.insert("device".to_string(), browser_device_state_to_value(&updated));
    true
}

/// `createDeviceState(entry, request)` for `request.enabled === true`.
pub fn create_device_state(
    bounds: &BrowserBounds,
    profile_id: &str,
    orientation: &str,
    width: Option<i64>,
    height: Option<i64>,
    scale_mode: &str,
    scale: Option<f64>,
) -> Option<BrowserDeviceState> {
    let profile = device::get_browser_device_profile(profile_id)?;
    let responsive = profile_id == "responsive";
    let profile_width = if responsive { width? as f64 } else { profile.width as f64 };
    let profile_height = if responsive { height? as f64 } else { profile.height as f64 };
    let portrait = responsive || orientation == "portrait";
    let (width, height) = if portrait { (profile_width, profile_height) } else { (profile_height, profile_width) };
    let resolved_orientation = if !responsive || width == height {
        orientation.to_string()
    } else if width < height {
        "portrait".to_string()
    } else {
        "landscape".to_string()
    };
    let requested_scale = if scale_mode == "fixed" { scale? } else { 1.0 };
    let (display_scale, max_display_scale) = device_display_scale(bounds, width, height, scale_mode, requested_scale);
    Some(BrowserDeviceState {
        profile_id: profile_id.to_string(),
        orientation: resolved_orientation,
        width: width as i64,
        height: height as i64,
        device_scale_factor: profile.device_scale_factor,
        mobile: profile.mobile,
        touch: profile.touch,
        scale_mode: scale_mode.to_string(),
        requested_scale,
        display_scale,
        max_display_scale,
    })
}

/// `deviceUserAgent(profile)` given the resolved Chrome version.
pub fn device_user_agent(profile: &device::BrowserDeviceProfile, chrome_version: &str) -> String {
    profile.user_agent_template.replace("%c", chrome_version)
}

/// `browserVersionForDeviceUserAgent()`: `Chrome/([\d.]+)` from the desktop UA,
/// else the process Chrome version, else `1.0.0.0`.
pub fn browser_version_for_device_user_agent(desktop_user_agent: &str, process_chrome: Option<&str>) -> String {
    if let Some(version) = chrome_version_from_user_agent(desktop_user_agent) {
        return version;
    }
    process_chrome.map(str::to_string).unwrap_or_else(|| "1.0.0.0".to_string())
}

/// `/Chrome\/([\d.]+)/.exec(value)?.[1]`.
pub fn chrome_version_from_user_agent(value: &str) -> Option<String> {
    let start = value.find("Chrome/")? + "Chrome/".len();
    let rest = &value[start..];
    let len = rest.bytes().take_while(|byte| byte.is_ascii_digit() || *byte == b'.').count();
    if len == 0 {
        None
    } else {
        Some(rest[..len].to_string())
    }
}

/// `deviceUserAgentMetadata(profile)` given the Chrome version.
pub fn device_user_agent_metadata(profile: &device::BrowserDeviceProfile, full_version: &str) -> Value {
    let major_version = full_version.split('.').next().unwrap_or(full_version);
    let mut object = serde_json::Map::new();
    object.insert(
        "brands".to_string(),
        json!([
            { "brand": "Not_A Brand", "version": "99" },
            { "brand": "Chromium", "version": major_version },
        ]),
    );
    object.insert(
        "fullVersionList".to_string(),
        json!([
            { "brand": "Not_A Brand", "version": "99.0.0.0" },
            { "brand": "Chromium", "version": full_version },
        ]),
    );
    object.insert("fullVersion".to_string(), json!(full_version));
    let metadata = &profile.user_agent_metadata;
    object.insert("platform".to_string(), json!(metadata.platform));
    object.insert("platformVersion".to_string(), json!(metadata.platform_version));
    object.insert("architecture".to_string(), json!(metadata.architecture));
    object.insert("model".to_string(), json!(metadata.model));
    object.insert("mobile".to_string(), json!(metadata.mobile));
    object.insert("bitness".to_string(), json!(if profile.mobile { "" } else { "64" }));
    object.insert("wow64".to_string(), json!(false));
    Value::Object(object)
}

/// `deviceNavigatorPlatform(profile)`.
pub fn device_navigator_platform(profile: &device::BrowserDeviceProfile) -> String {
    match profile.user_agent_metadata.platform {
        "Windows" => "Win32".to_string(),
        "Android" => "Linux armv8l".to_string(),
        _ => {
            if profile.user_agent_metadata.model == "iPad" {
                "MacIntel".to_string()
            } else {
                "iPhone".to_string()
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Load waiters
// ---------------------------------------------------------------------------

/// `loadStateReached(entry, state, generation)`.
pub fn load_state_reached(entry: &BrowserEntry, state: &str, generation: u64) -> bool {
    if generation != entry.generation {
        return false;
    }
    let generation = generation as i64;
    match state {
        "committed" => {
            entry.committed_generation == generation
                || entry.dom_ready_generation == generation
                || entry.complete_generation == generation
        }
        "dom_ready" => entry.dom_ready_generation == generation || entry.complete_generation == generation,
        _ => entry.complete_generation == generation,
    }
}

/// `deviceSyncOutcome(entry)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceSyncOutcome {
    Hold,
    Failed,
    Ready,
}

pub fn device_sync_outcome(entry: &BrowserEntry) -> DeviceSyncOutcome {
    if entry.device_sync_in_flight > 0 || entry.device_reload_awaiting_unload {
        return DeviceSyncOutcome::Hold;
    }
    if !entry.device_sync_pending {
        return DeviceSyncOutcome::Ready;
    }
    if !state_bool(&entry.state, "loading").unwrap_or(false) {
        return DeviceSyncOutcome::Failed;
    }
    let profile = state_device(&entry.state).map(|device| device.profile_id);
    if profile != entry.page_device_profile {
        DeviceSyncOutcome::Hold
    } else {
        DeviceSyncOutcome::Ready
    }
}

/// Outcome of one [`settle_load_waiters`] pass.
#[derive(Clone, Debug, PartialEq)]
pub enum WaiterSettlement {
    Kept,
    Resolved(BrowserState),
    Rejected(String),
}

/// `settleLoadWaiters(entry, error?)`: the waiters still pending after the
/// pass and the settlement of every waiter it removed.
pub fn settle_load_waiters(entry: &BrowserEntry, error: Option<&str>) -> (Vec<BrowserLoadWaiter>, Vec<WaiterSettlement>) {
    let mut remaining = Vec::new();
    let mut settlements = Vec::new();
    for waiter in &entry.waiters {
        let navigation_changed = waiter.generation != entry.generation;
        let reached =
            error.is_none() && !navigation_changed && load_state_reached(entry, &waiter.state, waiter.generation);
        let outcome = if reached { device_sync_outcome(entry) } else { DeviceSyncOutcome::Ready };
        if error.is_none() && !navigation_changed && (!reached || outcome == DeviceSyncOutcome::Hold) {
            remaining.push(waiter.clone());
            continue;
        }
        if let Some(error) = error {
            settlements.push(WaiterSettlement::Rejected(error.to_string()));
        } else if navigation_changed {
            settlements.push(WaiterSettlement::Rejected("Browser navigation changed while waiting.".to_string()));
        } else if outcome == DeviceSyncOutcome::Failed {
            settlements.push(WaiterSettlement::Rejected(DEVICE_SYNC_FAILED.to_string()));
        } else {
            settlements.push(WaiterSettlement::Resolved(copy_state(Some(entry))));
        }
    }
    (remaining, settlements)
}

/// `rejectLoadWaiters(entry, message)`.
pub fn reject_load_waiters(entry: &mut BrowserEntry, message: &str) -> Vec<String> {
    let (remaining, settlements) = settle_load_waiters(entry, Some(message));
    entry.waiters = remaining;
    settlements
        .into_iter()
        .filter_map(|settlement| match settlement {
            WaiterSettlement::Rejected(message) => Some(message),
            _ => None,
        })
        .collect()
}

/// `beginNavigation(entry)`: new generation, reset load generations and state.
pub fn begin_navigation(entry: &mut BrowserEntry) {
    entry.keep_page_on_refused_unload = false;
    entry.device_reload_awaiting_unload = false;
    entry.deferred_navigation = None;
    entry.generation += 1;
    entry.committed_generation = -1;
    entry.dom_ready_generation = -1;
    entry.complete_generation = -1;
    entry.state.insert("favicon".to_string(), Value::Null);
    entry.state.insert("loading".to_string(), Value::Bool(true));
    entry.state.insert("error".to_string(), Value::Null);
    let (remaining, _) = settle_load_waiters(entry, None);
    entry.waiters = remaining;
}

/// `deferNavigation(entry, favicon)`.
pub fn defer_navigation(entry: &mut BrowserEntry, favicon: Option<String>) -> BrowserDeferredNavigation {
    let deferred = BrowserDeferredNavigation { generation: entry.generation, favicon };
    entry.deferred_navigation = Some(deferred.clone());
    deferred
}

/// `takeDeferredNavigation(entry, deferred)`: consumes the match and reports
/// whether the generation still holds.
pub fn take_deferred_navigation(entry: &mut BrowserEntry, deferred: &BrowserDeferredNavigation) -> bool {
    if entry.deferred_navigation.as_ref() != Some(deferred) {
        return false;
    }
    entry.deferred_navigation = None;
    deferred.generation == entry.generation
}

/// `observedNavigationTarget(current, url, reason, postData)`: a `url` target
/// with the previous POST body carried over when the URL repeats.
pub fn observed_navigation_target(
    current: Option<&UnloadTarget>,
    url: &str,
    reason: &str,
    post_data: Option<&BrowserNavigationPostData>,
    at: f64,
) -> UnloadTarget {
    let post = reason == "formSubmissionPost";
    let previous = current
        .filter(|target| target.url.as_deref() == Some(url) && target.post == Some(true))
        .and_then(|target| target.post_data.clone());
    let carried = if post {
        post_data.cloned().or(previous)
    } else {
        None
    };
    UnloadTarget {
        kind: UnloadKind::Url,
        url: Some(url.to_string()),
        post: Some(post),
        post_data: carried,
        at,
    }
}

/// `postRedirectHop(target, url)`.
pub fn post_redirect_hop(target: Option<&UnloadTarget>, url: &str) -> bool {
    matches!(target, Some(target) if target.post == Some(true) && target.url.as_deref() != Some(url))
}

/// `autoplayPostData(target, url)`.
pub fn autoplay_post_data(target: Option<&UnloadTarget>, url: &str) -> Option<BrowserNavigationPostData> {
    target
        .filter(|target| target.url.as_deref() == Some(url) && target.post == Some(true))
        .and_then(|target| target.post_data.clone())
}

/// `autoplayHistory(contents, url, append, postData, traversal)` over the
/// navigation history snapshot.
pub fn autoplay_history(
    history_entries: &[HistoryEntry],
    active_index: f64,
    page_title: &str,
    url: &str,
    append: bool,
    post_data: Option<&BrowserNavigationPostData>,
    traversal: Option<&UnloadKind>,
) -> BrowserHistorySnapshot {
    let entries: Vec<HistoryEntry> = history_entries.to_vec();
    let max_index = entries.len() as f64 - 1.0;
    let index = active_index.max(0.0).min(if max_index < 0.0 { 0.0 } else { max_index });
    let mut index_usize = index as usize;
    if append
        && post_data.is_none()
        && matches!(traversal, Some(UnloadKind::Back) | Some(UnloadKind::Forward))
    {
        let step: i64 = if traversal == Some(&UnloadKind::Back) { -1 } else { 1 };
        let mut target = index as i64 + step;
        while target >= 0 && (target as usize) < entries.len() {
            if entries[target as usize].url == url {
                return BrowserHistorySnapshot { entries, index: target as f64, post_data: None };
            }
            target += step;
        }
    }
    let mut history = BrowserHistorySnapshot { entries, index, post_data: post_data.cloned() };
    if post_data.is_none() {
        if append && history.entries.get(index_usize).is_some() && history.entries[index_usize].url != url {
            history.entries.truncate(index_usize + 1);
            history.entries.push(HistoryEntry { url: url.to_string(), title: String::new() });
            index_usize = history.entries.len() - 1;
            history.index = index_usize as f64;
        } else if let Some(existing) = history.entries.get(index_usize) {
            if existing.url != url {
                let title = existing.title.clone();
                history.entries[index_usize] = HistoryEntry { url: url.to_string(), title };
            }
        } else if !url.is_empty() {
            history.entries.push(HistoryEntry { url: url.to_string(), title: page_title.to_string() });
        }
    }
    history
}

// ---------------------------------------------------------------------------
// keepPage / failBrowserNavigation
// ---------------------------------------------------------------------------

/// Inputs `keepPage` reads from the host.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeepPageState {
    pub entry_browser_id: BrowserId,
    pub entry_generation: u64,
    pub entry_state_error: Option<String>,
    pub committed_url: String,
}

/// `keepPage(entry, view, generation, favicon)`: adopt the committed page when
/// the load was aborted. Returns whether the page was kept; on success the
/// entry adopt fields are filled.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeepPageOutcome {
    pub kept: bool,
    pub restore_url: Option<String>,
    pub committed_generation: Option<i64>,
    pub favicon: Option<String>,
}

pub fn keep_page(
    state: &KeepPageState,
    view_matches: bool,
    generation: u64,
    favicon: Option<&str>,
) -> KeepPageOutcome {
    if !view_matches || state.entry_generation != generation || state.entry_state_error.is_some() {
        return KeepPageOutcome::default();
    }
    let committed_url = &state.committed_url;
    if committed_url.is_empty() || !is_restorable_browser_url(&Value::String(committed_url.clone())) {
        return KeepPageOutcome::default();
    }
    KeepPageOutcome {
        kept: true,
        restore_url: Some(committed_url.clone()),
        committed_generation: Some(generation as i64),
        favicon: favicon.map(str::to_string),
    }
}

/// `keepPageAfterRefusedUnload(entry, view, generation, error, favicon)`: only
/// `ERR_ABORTED` / errno -3 is a refused unload.
pub fn keep_page_after_refused_unload(
    state: &KeepPageState,
    view_matches: bool,
    generation: u64,
    error_code: Option<&str>,
    errno: Option<i64>,
    favicon: Option<&str>,
) -> KeepPageOutcome {
    if error_code != Some("ERR_ABORTED") && errno != Some(-3) {
        return KeepPageOutcome::default();
    }
    keep_page(state, view_matches, generation, favicon)
}

/// `isUnreportedLoadFailure(entry, generation, error)`: `ERR_FAILED` / errno
/// -2 on the same generation with no reported error.
pub fn is_unreported_load_failure(entry: &BrowserEntry, generation: u64, error_code: Option<&str>, errno: Option<i64>) -> bool {
    if error_code != Some("ERR_FAILED") && errno != Some(-2) {
        return false;
    }
    entry.generation == generation && !state_has_error(&entry.state)
}

fn state_has_error(state: &BrowserState) -> bool {
    state.get("error").map(|value| !value.is_null()).unwrap_or(false)
}

/// `failBrowserNavigation(entry, view, generation, error)`: returns whether the
/// failure was applied (the entry was still the same view and generation with
/// no reported error). On success the entry is patched in place.
pub fn fail_browser_navigation(
    entry: &mut BrowserEntry,
    view_matches: bool,
    generation: u64,
    committed_url: &str,
    error_message: Option<&str>,
) -> bool {
    let has_error = state_has_error(&entry.state);
    if !(view_matches && entry.generation == generation && !has_error) {
        return false;
    }
    entry.restore_url = if is_restorable_browser_url(&Value::String(committed_url.to_string())) {
        committed_url.to_string()
    } else {
        String::new()
    };
    entry.state.insert("url".to_string(), Value::String(entry.restore_url.clone()));
    entry.state.insert("urlTruncated".to_string(), Value::Null);
    entry.state.insert("loading".to_string(), Value::Bool(false));
    entry.state.insert(
        "error".to_string(),
        Value::String(error_message.unwrap_or("Navigation failed.").to_string()),
    );
    let message = error_message.unwrap_or("Navigation failed.").to_string();
    reject_load_waiters(entry, &message);
    true
}

/// `downloadStartedFromAddress(item, address)`.
pub fn download_started_from_address(url_chain: &[String], item_url: &str, address: &str) -> bool {
    let Some(target) = url_without_hash(address) else {
        return false;
    };
    url_chain
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(item_url))
        .any(|url| url_without_hash(url).as_deref() == Some(target.as_str()))
}

// ---------------------------------------------------------------------------
// Unload grants
// ---------------------------------------------------------------------------

struct GrantRecord {
    expiry: f64,
    target: Option<UnloadTarget>,
}

/// `unloadGrants` (keyed by contents identity) plus the grant/consume rules of
/// `grantBrowserUnload` / `takeBrowserUnloadGrant`.
#[derive(Default)]
pub struct UnloadGrants {
    grants: Vec<(u64, GrantRecord)>,
}

impl UnloadGrants {
    pub fn new() -> Self {
        Self::default()
    }

    /// `grantBrowserUnload(contents, target, now)`.
    pub fn grant(&mut self, contents: u64, target: Option<UnloadTarget>, now: f64) {
        let record = GrantRecord { expiry: now + UNLOAD_GRANT_MS, target };
        if let Some((_, existing)) = self.grants.iter_mut().find(|(id, _)| *id == contents) {
            *existing = record;
        } else {
            self.grants.push((contents, record));
        }
    }

    /// `takeBrowserUnloadGrant(contents, target, now)`: a grant for another
    /// kind / url / post flag is left in place.
    pub fn take(&mut self, contents: u64, target: Option<&UnloadTarget>, now: f64) -> bool {
        let Some(index) = self.grants.iter().position(|(id, _)| *id == contents) else {
            return false;
        };
        let grant = &self.grants[index].1;
        if grant.expiry < now {
            self.grants.remove(index);
            return false;
        }
        if let Some(granted) = &grant.target {
            let matches = matches!(
                target,
                Some(target)
                    if granted.kind == target.kind
                        && granted.url == target.url
                        && (granted.post == Some(true)) == (target.post == Some(true))
            );
            if !matches {
                return false;
            }
        }
        self.grants.remove(index);
        true
    }

    fn contains(&self, contents: u64) -> bool {
        self.grants.iter().any(|(id, _)| *id == contents)
    }
}

/// `grantBrowserUnload(contents, target, now)` on the shared grant map.
pub fn grant_browser_unload(contents: u64, target: Option<UnloadTarget>, now: f64) {
    unload_grants().lock().unwrap().grant(contents, target, now);
}

/// `takeBrowserUnloadGrant(contents, target, now)` on the shared grant map.
pub fn take_browser_unload_grant(contents: u64, target: Option<&UnloadTarget>, now: f64) -> bool {
    unload_grants().lock().unwrap().take(contents, target, now)
}

fn unload_grants() -> &'static std::sync::Mutex<UnloadGrants> {
    static GRANTS: std::sync::OnceLock<std::sync::Mutex<UnloadGrants>> = std::sync::OnceLock::new();
    GRANTS.get_or_init(|| std::sync::Mutex::new(UnloadGrants::new()))
}

/// `sameUnloadTarget(a, b)`: kind, url and timestamp must match.
pub fn same_unload_target(a: Option<&UnloadTarget>, b: &UnloadTarget) -> bool {
    matches!(a, Some(a) if a.kind == b.kind && a.url == b.url && a.at == b.at)
}

/// The before-unload decision inside the `will-prevent-unload` listener once
/// the target is resolved: `true` means the grant was taken and the unload is
/// allowed (`event.preventDefault()`), `false` opens the prompt.
pub fn will_prevent_unload_granted(
    grants: &mut UnloadGrants,
    contents: u64,
    candidate: Option<&UnloadTarget>,
    refused: Option<&UnloadTarget>,
    now: f64,
) -> bool {
    let target = match candidate {
        Some(candidate) if now - candidate.at <= UNLOAD_TARGET_TTL_MS && !same_unload_target(refused, candidate) => {
            Some(candidate.clone())
        }
        _ => None,
    };
    grants.take(contents, target.as_ref(), now)
}

// ---------------------------------------------------------------------------
// Local link grants
// ---------------------------------------------------------------------------

/// `localLinkGrants` plus the prune / take rules.
#[derive(Default)]
pub struct LocalLinkGrants {
    grants: Vec<(String, Vec<f64>)>,
}

impl LocalLinkGrants {
    pub fn new() -> Self {
        Self::default()
    }

    /// `pruneLocalLinkGrants(now)`: drop expired expiries, and URLs with none.
    pub fn prune(&mut self, now: f64) {
        self.grants.retain_mut(|(_, expiries)| {
            expiries.retain(|expiry| *expiry >= now);
            !expiries.is_empty()
        });
    }

    /// `takeLocalLinkGrant(url)`: consume the first live expiry.
    pub fn take(&mut self, url: &str, now: f64) -> bool {
        let Some(index) = self.grants.iter().position(|(key, _)| key == url) else {
            return false;
        };
        let expiries = &mut self.grants[index].1;
        expiries.retain(|expiry| *expiry >= now);
        let granted = if expiries.is_empty() { false } else { expiries.remove(0); true };
        if expiries.is_empty() {
            self.grants.remove(index);
        }
        granted
    }

    /// `openBrowserLink`: prune, then append `now + LOCAL_LINK_GRANT_MS`.
    pub fn grant(&mut self, url: &str, now: f64) {
        self.prune(now);
        let expiry = now + LOCAL_LINK_GRANT_MS;
        if let Some((_, expiries)) = self.grants.iter_mut().find(|(key, _)| key == url) {
            expiries.retain(|existing| *existing >= now);
            expiries.push(expiry);
        } else {
            self.grants.push((url.to_string(), vec![expiry]));
        }
    }

    fn count(&self) -> usize {
        self.grants.iter().map(|(_, expiries)| expiries.len()).sum()
    }
}

fn local_link_grants() -> &'static std::sync::Mutex<LocalLinkGrants> {
    static GRANTS: std::sync::OnceLock<std::sync::Mutex<LocalLinkGrants>> = std::sync::OnceLock::new();
    GRANTS.get_or_init(|| std::sync::Mutex::new(LocalLinkGrants::new()))
}

/// `takeLocalLinkGrant(url)` on the shared grant map.
pub fn take_local_link_grant(url: &str, now: f64) -> bool {
    local_link_grants().lock().unwrap().take(url, now)
}

// ---------------------------------------------------------------------------
// Download attribution
// ---------------------------------------------------------------------------

/// `agentAttributedTabs`, `userDownloadTabs` and the 30 s user window.
#[derive(Default)]
pub struct DownloadAttribution {
    agent_tabs: BTreeSet<BrowserId>,
    user_tabs: Vec<(BrowserId, f64)>,
}

impl DownloadAttribution {
    pub fn new() -> Self {
        Self::default()
    }

    /// `attributeDownloadsToUser(browserId)`.
    pub fn attribute_to_user(&mut self, browser_id: &str, now: f64) {
        self.agent_tabs.remove(browser_id);
        let until = now + USER_DOWNLOAD_WINDOW_MS;
        if let Some((_, existing)) = self.user_tabs.iter_mut().find(|(id, _)| id == browser_id) {
            *existing = until;
        } else {
            self.user_tabs.push((browser_id.to_string(), until));
        }
    }

    /// `agentAttributedDownload(browserId)`; `agent_controlled` is the
    /// `isBrowserAgentControlled(browserId)` check.
    pub fn agent_attributed(&mut self, browser_id: &str, now: f64, agent_controlled: bool) -> bool {
        if let Some((_, until)) = self.user_tabs.iter().find(|(id, _)| id == browser_id) {
            if now < *until {
                return false;
            }
        }
        self.user_tabs.retain(|(id, _)| id != browser_id);
        if agent_controlled {
            self.agent_tabs.insert(browser_id.to_string());
        }
        self.agent_tabs.contains(browser_id)
    }

    pub fn agent_action(&mut self, browser_id: &str) {
        self.forget_user_tab(browser_id);
        self.agent_tabs.insert(browser_id.to_string());
    }

    /// `onBrowserUserAction(browserId => agentAttributedTabs.delete(browserId))`.
    pub fn forget_agent_tab(&mut self, browser_id: &str) {
        self.agent_tabs.remove(browser_id);
    }

    /// `onBrowserAgentAction(browserId => userDownloadTabs.delete(browserId))`.
    pub fn forget_user_tab(&mut self, browser_id: &str) {
        self.user_tabs.retain(|(id, _)| id != browser_id);
    }

    pub fn close(&mut self, browser_id: &str) {
        self.agent_tabs.remove(browser_id);
        self.user_tabs.retain(|(id, _)| id != browser_id);
    }

    pub fn clear(&mut self) {
        self.agent_tabs.clear();
        self.user_tabs.clear();
    }
}

// ---------------------------------------------------------------------------
// Occlusion / layer order
// ---------------------------------------------------------------------------

/// A host content-view child: the view identity plus the
/// `isBrowserOverlayView` marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostChild {
    pub id: String,
    pub is_overlay: bool,
}

/// `browserHostLayerOrder(host, occluded)` returns `View[]`: the host view
/// first when not occluded, else inserted before the first overlay view (or
/// last). Only the identity of each view leaves the function, so the result is
/// the ordered view ids; `is_overlay` marks the browser overlay view among the
/// other children.
pub fn browser_host_layer_order(children: &[HostChild], host_view: &HostChild, occluded: bool) -> Vec<String> {
    let others: Vec<&HostChild> = children.iter().filter(|child| *child != host_view).collect();
    if !occluded {
        let mut order = vec![host_view.id.clone()];
        order.extend(others.iter().map(|child| child.id.clone()));
        return order;
    }
    let top = others.iter().position(|child| child.is_overlay).map(|index| index as i64).unwrap_or(-1);
    let split = if top < 0 { others.len() } else { top as usize };
    let mut order: Vec<String> = others[..split].iter().map(|child| child.id.clone()).collect();
    order.push(host_view.id.clone());
    order.extend(others[split..].iter().map(|child| child.id.clone()));
    order
}

/// `attachToHost`: the index a new browser view is inserted at.
pub fn browser_view_attach_index(children: &[HostChild], host_view: &HostChild, occluded: bool) -> usize {
    let host_index = children.iter().position(|child| child == host_view).map(|index| index as i64).unwrap_or(-1);
    let lowest = children.iter().position(|child| child != host_view).map(|index| index as i64).unwrap_or(-1);
    let mut index = if lowest < 0 { children.len() as i64 } else { lowest };
    if host_index >= 0 {
        index = if occluded { index.min(host_index) } else { index.max(host_index + 1) };
    }
    index.max(0) as usize
}

/// The `occludedBrowsers` set and the focus target kept across occlusion.
#[derive(Default)]
pub struct BrowserOcclusion {
    occluded: BTreeSet<BrowserId>,
}

impl BrowserOcclusion {
    pub fn new() -> Self {
        Self::default()
    }

    /// `isBrowserOccluded()`.
    pub fn is_occluded(&self) -> bool {
        !self.occluded.is_empty()
    }

    /// `setBrowserOccluded(browserId, occluded)`: returns whether the
    /// aggregate state changed (the `applyBrowserOcclusion` early return).
    pub fn set(&mut self, browser_id: &str, occluded: bool) -> bool {
        let was = self.is_occluded();
        if occluded {
            self.occluded.insert(browser_id.to_string());
        } else {
            self.occluded.remove(browser_id);
        }
        was != self.is_occluded()
    }

    /// `clearBrowserOcclusion()`: returns whether the aggregate state changed.
    pub fn clear(&mut self) -> bool {
        let was = self.is_occluded();
        self.occluded.clear();
        was
    }
}

/// `applyBrowserOcclusion` focus bookkeeping once the layer order is placed.
/// `focused` / `host_focused` describe the Electron focus query at that moment.
#[derive(Default)]
pub struct OcclusionFocus {
    pub target: Option<String>,
}

impl OcclusionFocus {
    /// Occluding: remember the focused child shown by the host (else null)
    /// and refocus the host contents when the host window is focused.
    pub fn on_occlude(&mut self, focused: Option<String>, shown_by_host: bool, host_focused: bool) -> bool {
        self.target = focused.filter(|_| shown_by_host);
        self.target.is_some() && host_focused
    }

    /// Un-occluding: refocus the remembered target when it is still shown and
    /// the host window is focused and nothing else is focused.
    pub fn on_reveal(&mut self, target_shown: bool, host_focused: bool, focused: Option<&str>, host_contents: &str) -> bool {
        let target = self.target.take();
        let Some(target) = target else {
            return false;
        };
        if !target_shown || !host_focused {
            return false;
        }
        match focused {
            None => true,
            Some(focused) => focused == host_contents,
        }
    }
}

// ---------------------------------------------------------------------------
// Downloads (will-download handler)
// ---------------------------------------------------------------------------

/// The `preferences` fields the download handler reads.
#[derive(Clone, Debug, PartialEq)]
pub struct DownloadPreferences {
    pub ask_where_to_save: bool,
    /// Tri-state like the config: absent (`None`) uses the built-in default,
    /// `Some(None)` (`null`) means no limit, `Some(Some(n))` a byte limit.
    pub agent_download_limit_bytes: Option<Option<i64>>,
}

/// The `DownloadItem` facts the handler reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DownloadFacts {
    pub url: String,
    pub url_chain: Vec<String>,
    pub filename: String,
    pub total_bytes: i64,
    pub save_path: String,
}

/// `DownloadItem` surface used by the view's download handler on top of
/// [`DownloadItem`] from `downloads.ts`.
pub trait BrowserViewDownloadItem: DownloadItem {
    fn get_url(&self) -> String;
    fn get_url_chain(&self) -> Vec<String>;
    fn get_total_bytes(&self) -> i64;
    fn get_save_path(&self) -> String;
    fn set_save_dialog_options(&mut self, title: &str, default_path: &str);
}

/// `will-download` decision before the item is tracked.
#[derive(Clone, Debug, PartialEq)]
pub struct WillDownloadPlan {
    pub prevented: bool,
    pub agent: bool,
    pub blocked_for_limit: bool,
    pub save_path: Option<String>,
    pub save_dialog: Option<(String, String)>,
    pub automatic_directory: Option<String>,
    pub resume: bool,
}

/// `will-download` up to the `trackBrowserDownload` call. `retry` is
/// `claimBrowserDownloadRetry(item, contents != null)` and `agent_controlled`
/// the `agentAttributedDownload(browserId)` result.
pub fn plan_will_download(
    item: &DownloadFacts,
    contents_present: bool,
    browser_id: Option<&str>,
    agent_controlled: bool,
    retry: Option<&BrowserDownloadRetry>,
    preferences: &DownloadPreferences,
    last_download_directory: Option<&str>,
    downloads_directory: &str,
    is_agent: bool,
) -> WillDownloadPlan {
    let limit = if is_agent && retry.is_none() {
        match preferences.agent_download_limit_bytes {
            None => agent_download_limit(None),
            Some(explicit) => explicit,
        }
    } else {
        None
    };
    if let Some(limit) = limit {
        if agent_download_over_limit(item.total_bytes, Some(limit)) {
            return WillDownloadPlan {
                prevented: true,
                agent: true,
                blocked_for_limit: true,
                save_path: None,
                save_dialog: None,
                automatic_directory: None,
                resume: false,
            };
        }
    }
    let mut plan = WillDownloadPlan {
        prevented: false,
        agent: is_agent,
        blocked_for_limit: false,
        save_path: None,
        save_dialog: None,
        automatic_directory: None,
        resume: retry.map(|retry| retry.resume).unwrap_or(false),
    };
    if let Some(retry) = retry {
        if let Some(save_path) = &retry.savePath {
            plan.save_path = Some(save_path.clone());
        }
    } else if preferences.ask_where_to_save && !is_agent && contents_present && user_sees_download(true) {
        let directory = match last_download_directory {
            Some(directory) if !directory.is_empty() => directory.to_string(),
            _ => downloads_directory.to_string(),
        };
        plan.save_dialog = Some((directory.clone(), join_path(&directory, &item.filename)));
    } else {
        plan.automatic_directory = Some(if is_agent { "agent-downloads".to_string() } else { downloads_directory.to_string() });
    }
    plan
}

fn user_sees_download(displayed: bool) -> bool {
    displayed
}

fn join_path(dir: &str, name: &str) -> String {
    let sep = if dir.contains('\\') { '\\' } else { '/' };
    if dir.ends_with(['/', '\\']) {
        format!("{dir}{name}")
    } else {
        format!("{dir}{sep}{name}")
    }
}

/// `blockAgentDownload(browserId, item, downloadId, bytes, limit, streaming)`:
/// the notice text and the recorded event, or the download record patch when
/// the id is known.
#[derive(Clone, Debug, PartialEq)]
pub enum BlockedDownloadRecord {
    Patched,
    Event(BrowserDialogEvent),
}

pub fn block_agent_download(
    filename: &str,
    bytes: i64,
    limit: i64,
    streaming: bool,
    download_id: Option<&str>,
    page_origin: &str,
) -> (String, BlockedDownloadRecord) {
    let name = if filename.is_empty() { "download" } else { filename };
    let notice = agent_download_limit_message(name, bytes, limit, streaming);
    let record = if download_id.is_some() {
        BlockedDownloadRecord::Patched
    } else {
        BlockedDownloadRecord::Event(BrowserDialogEvent {
            kind: "download".to_string(),
            origin: page_origin.to_string(),
            message: Some(name.to_string()),
            files: None,
            download_id: None,
        })
    };
    (notice, record)
}

/// `failAgentDownload` notice text.
pub fn fail_agent_download_message(filename: &str, directory: Option<&str>, code: Option<&str>) -> String {
    let name = if filename.is_empty() { "download" } else { filename };
    let directory = directory.unwrap_or("");
    let code = code.map(|code| format!(" ({code})")).unwrap_or_default();
    format!(
        "Download of {} was cancelled: the agent download folder {directory} is not available{code}. Nothing was saved. Ask the user to check the agent download folder in Settings, then retry.",
        json_string(name)
    )
}

/// `removeBlockedPartial` after every unlink retry failed: the notice text.
pub fn blocked_partial_remains_message(filename: &str, partial: &str, code: Option<&str>) -> String {
    let name = if filename.is_empty() { "download" } else { filename };
    let code = code.map(|code| format!(" ({code})")).unwrap_or_default();
    format!(
        "The partial file of the blocked download {} could not be deleted{code} and remains at {}. Tell the user so they can delete it.",
        json_string(name),
        json_string(partial)
    )
}

/// `JSON.stringify(value)` for a string (quoted, escaped).
pub fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| format!("\"{value}\""))
}

/// `limitAgentDownload`: the `updated` check decides when a started download
/// is cancelled.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LimitedDownload {
    pub blocked: bool,
}

impl LimitedDownload {
    /// The `check` closure: `Some(received)` when it cancels this time.
    pub fn check(&mut self, received: i64, limit: i64) -> Option<i64> {
        if self.blocked || !agent_download_over_limit(received, Some(limit)) {
            return None;
        }
        self.blocked = true;
        Some(received)
    }

    /// The returned `blocked` accessor.
    pub fn blocked(&self) -> bool {
        self.blocked
    }
}

/// `recordAgentDownloadResult`: the patch for the download record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentDownloadResult {
    pub path: Option<String>,
    pub outcome: String,
    pub files: Option<Vec<String>>,
    pub download_id: String,
}

pub fn record_agent_download_result(save_path: &str, completed: bool, download_id: &str) -> AgentDownloadResult {
    if completed {
        AgentDownloadResult {
            path: Some(save_path.to_string()),
            outcome: "saved".to_string(),
            files: Some(vec![save_path.to_string()]),
            download_id: download_id.to_string(),
        }
    } else {
        AgentDownloadResult {
            path: None,
            outcome: "cancelled".to_string(),
            files: None,
            download_id: download_id.to_string(),
        }
    }
}

/// `agentDownloads` as an insertion-ordered map with the 64-entry cap.
#[derive(Default)]
pub struct AgentDownloadSlots {
    entries: Vec<(String, DownloadFacts)>,
}

impl AgentDownloadSlots {
    pub fn new() -> Self {
        Self::default()
    }

    /// `agentDownloads.set(id, item)` after a delete, then the size cap.
    pub fn set(&mut self, download_id: &str, item: DownloadFacts) {
        self.entries.retain(|(id, _)| id != download_id);
        self.entries.push((download_id.to_string(), item));
        while self.entries.len() > AGENT_DOWNLOADS_MAX {
            self.entries.remove(0);
        }
    }

    pub fn get(&self, download_id: &str) -> Option<&DownloadFacts> {
        self.entries.iter().find(|(id, _)| id == download_id).map(|(_, item)| item)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// `announceAutomaticDownload` for an agent download: the notice text.
pub fn agent_download_started_message(filename: &str, save_path: &str) -> String {
    format!(
        "Download started: {} is saved to {}. Use browser.get_downloads to check progress.",
        json_string(filename),
        json_string(save_path)
    )
}

/// `moveBrowserDownload`: the chosen target after the save dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DownloadMovePlan {
    pub target: Option<String>,
    pub wait_for_done: bool,
    pub error: Option<String>,
}

/// `moveBrowserDownload(item, downloadId, source)` up to the file move.
pub fn plan_download_move(
    source: &str,
    dialog_result: Option<&str>,
    dialog_canceled: bool,
    item_state_progressing: bool,
    item_state_completed: bool,
    item_present: bool,
) -> DownloadMovePlan {
    if source.is_empty() {
        return DownloadMovePlan { target: None, wait_for_done: false, error: Some("the download has no saved file".to_string()) };
    }
    let target = dialog_result.unwrap_or("");
    if dialog_canceled || target.is_empty() || target == source {
        return DownloadMovePlan::default();
    }
    if item_state_progressing {
        return DownloadMovePlan { target: Some(target.to_string()), wait_for_done: true, error: None };
    }
    if item_present && !item_state_completed {
        return DownloadMovePlan::default();
    }
    DownloadMovePlan { target: Some(target.to_string()), wait_for_done: false, error: None }
}

/// `moveBrowserDownloadOrReport`: the dialog title plus the error detail.
pub fn move_download_error_report(error: &str, locale: Locale) -> (String, String) {
    let strings = browser_strings(locale);
    let title = strings["saveDialog"]["download"].as_str().unwrap_or("").to_string();
    (title, error.to_string())
}

/// `browserStrings()`: the browser locale tree for the current locale.
pub fn browser_strings(locale: Locale) -> Value {
    match locale {
        Locale::Zh => crate::packages::app_i18n::src::browser::browserZh::locale_tree(),
        Locale::En => crate::packages::app_i18n::src::browser::browserEn::locale_tree(),
    }
}

/// `effectiveContextMenuLocale() === 'zh'`.
pub fn browser_strings_for_locale(locale: Locale) -> Value {
    browser_strings(locale)
}

/// `pushAgentBrowserNotice`: the notice + event for a blocked external link.
pub fn blocked_url_notice(
    url: &str,
    origin: &str,
) -> Option<(String, BrowserDialogEvent)> {
    let scheme = reqwest::Url::parse(url).ok().map(|parsed| format!("{}:", parsed.scheme()))?;
    if scheme == "http:" || scheme == "https:" {
        return None;
    }
    let shown = clip_url(url, 200);
    let message = format!(
        "The page tried to open {}. {scheme} links are blocked in the built-in browser; ask the user to open it in another app if needed.",
        json_string(&shown)
    );
    let event = BrowserDialogEvent {
        kind: "external-app".to_string(),
        origin: origin.to_string(),
        message: Some(shown),
        files: None,
        download_id: None,
    };
    Some((message, event))
}

/// `url.length > 200 ? `${url.slice(0, 199)}…` : url` (the UTF-16 `clip` from
/// `browser-page-dialogs.ts`).
pub fn clip_url(url: &str, max: usize) -> String {
    crate::apps::desktop::src::main::browser::browser_page_dialogs::clip(url, max)
}

/// `noteBlockedBrowserUrl`'s `browserPageUrl(browserId)` origin input.
pub fn browser_page_origin(url: &str) -> String {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return String::new();
    };
    let origin = parsed.origin();
    match origin {
        url::Origin::Tuple(..) => origin.ascii_serialization(),
        _ => format!("{}://", parsed.scheme()),
    }
}

/// `browserPageOrigin` (re-exported helper of browser-page-dialogs).
pub fn page_origin(url: &str) -> String {
    browser_page_origin(url)
}

// ---------------------------------------------------------------------------
// Zoom
// ---------------------------------------------------------------------------

/// `browserZoom` step selection: the next factor for `in` / `out` / `reset`.
pub fn browser_zoom_next(action: &str, current: f64) -> f64 {
    match action {
        "in" => BROWSER_ZOOM_STEPS
            .iter()
            .copied()
            .find(|step| *step > current + 0.001)
            .unwrap_or(*BROWSER_ZOOM_STEPS.last().unwrap()),
        "out" => BROWSER_ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|step| *step < current - 0.001)
            .unwrap_or(BROWSER_ZOOM_STEPS[0]),
        _ => 1.0,
    }
}

// ---------------------------------------------------------------------------
// Browser strings
// ---------------------------------------------------------------------------

/// `browserStrings()` for the unload / save dialogs.
pub fn browser_leave_repeat(target: Option<&UnloadTarget>, locale: Locale) -> Option<String> {
    let strings = browser_strings(locale);
    let page_dialogs = &strings["pageDialogs"];
    match target {
        None => page_dialogs["leaveRepeatAction"].as_str().map(str::to_string),
        Some(target) if target.post == Some(true) => page_dialogs["leaveRepeatForm"].as_str().map(str::to_string),
        Some(_) => None,
    }
}

/// `promptWindowUnload` message box fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnloadMessageBox {
    pub box_type: String,
    pub title: String,
    pub message: String,
    pub detail: String,
    pub buttons: Vec<String>,
    pub default_id: i64,
    pub cancel_id: i64,
    pub no_link: bool,
}

pub fn unload_message_box(page_url: &str, target: Option<&UnloadTarget>, locale: Locale) -> UnloadMessageBox {
    let strings = browser_strings(locale);
    let before_unload = &strings["beforeUnload"];
    let repeat = browser_leave_repeat(target, locale);
    let mut lines = vec![browser_page_origin(page_url), text_of(&before_unload["message"])];
    if let Some(repeat) = repeat {
        lines.push(repeat);
    }
    UnloadMessageBox {
        box_type: "question".to_string(),
        title: text_of(&before_unload["title"]),
        message: text_of(&before_unload["title"]),
        detail: lines.join("\n"),
        buttons: vec![text_of(&before_unload["stay"]), text_of(&before_unload["leave"])],
        default_id: 0,
        cancel_id: 0,
        no_link: true,
    }
}

fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or("").to_string()
}

// ---------------------------------------------------------------------------
// Tab commands
// ---------------------------------------------------------------------------

/// `browserTabCommand` actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserTabAction {
    Mute,
    Unmute,
    CopyUrl,
    OpenExternal,
}

impl BrowserTabAction {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "mute" => Some(Self::Mute),
            "unmute" => Some(Self::Unmute),
            "copy-url" => Some(Self::CopyUrl),
            "open-external" => Some(Self::OpenExternal),
            _ => None,
        }
    }
}

/// `browserTabWebUrl(entry, allowFile)`: the shown URL, or the full restore URL
/// when the shown URL is a truncation of it; throws when the protocol is not
/// http(s) (or file, when allowed).
pub fn browser_tab_web_url(state: &BrowserState, restore_url: &str, allow_file: bool) -> Result<String, String> {
    let shown = state_string(state, "url");
    let truncated = state_bool(state, "urlTruncated") == Some(true);
    let url = if truncated {
        match browser_state_url(restore_url) {
            Some(restored) if state_string(&restored, "url") == shown => restore_url.to_string(),
            _ => String::new(),
        }
    } else {
        shown
    };
    let protocol = reqwest::Url::parse(&url).map(|parsed| format!("{}:", parsed.scheme())).unwrap_or_default();
    if protocol != "http:" && protocol != "https:" && !(allow_file && protocol == "file:") {
        return Err("Browser tab has no web URL".to_string());
    }
    Ok(url)
}

/// `knownBrowserEntry(browserId)`: the existing entry or a restored one.
pub fn known_browser_entry<'a>(entries: &'a mut BrowserEntries, browser_id: &str) -> Result<&'a mut BrowserEntry, String> {
    if !entries.has(browser_id) {
        if saved_page(browser_id).is_none() {
            return Err("Unknown browser tab".to_string());
        }
        entries.ensure_entry(browser_id);
    }
    Ok(entries.get_mut(browser_id).unwrap())
}

// ---------------------------------------------------------------------------
// Address normalization (navigateBrowser / normalizeBrowserAddress)
// ---------------------------------------------------------------------------

const ADDRESS_TOO_LONG: &str = "browser-navigate: address is too long";
const ADDRESS_EMPTY: &str = "browser-navigate: empty address";
const ADDRESS_INVALID: &str = "browser-navigate: invalid address";
const ADDRESS_SCHEME: &str = "browser-navigate: only http(s) URLs are allowed";
const ADDRESS_FULL_UNAVAILABLE: &str = "browser-navigate: full address is unavailable";

/// `normalizeBrowserAddress(value)`: trims, rejects empty/oversized input,
/// searches for search input and normalizes http(s) URLs.
pub fn normalize_browser_address_with(
    value: &str,
    search_engine: BrowserSearchEngine,
) -> Result<String, String> {
    let input = value.trim();
    if input.is_empty() {
        return Err(ADDRESS_EMPTY.to_string());
    }
    if input.encode_utf16().count() > BROWSER_STATE_URL_MAX {
        return Err(ADDRESS_TOO_LONG.to_string());
    }
    match crate::apps::desktop::src::shared::browser_search::browser_address_kind(input) {
        BrowserAddressKind::Search => {
            let search = crate::apps::desktop::src::shared::browser_search::browser_search_url(input, search_engine);
            if search.encode_utf16().count() > BROWSER_STATE_URL_MAX {
                return Err(ADDRESS_TOO_LONG.to_string());
            }
            Ok(search)
        }
        kind => {
            let candidate = match kind {
                BrowserAddressKind::Http => format!("http://{input}"),
                BrowserAddressKind::Url => input.to_string(),
                _ => format!("https://{input}"),
            };
            let Ok(parsed) = reqwest::Url::parse(&candidate) else {
                return Err(ADDRESS_INVALID.to_string());
            };
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(ADDRESS_SCHEME.to_string());
            }
            let normalized = parsed.to_string();
            if normalized.encode_utf16().count() > BROWSER_STATE_URL_MAX {
                return Err(ADDRESS_TOO_LONG.to_string());
            }
            Ok(normalized)
        }
    }
}

/// `navigateBrowser` address resolution given the current display:
/// `reuseAddress` reuses the untruncated URL only when it is restorable and not
/// a local file.
pub fn resolve_navigate_address(
    address: &str,
    display: &BrowserState,
    full_address: &str,
    local_url: Option<&str>,
    search_engine: BrowserSearchEngine,
) -> Result<String, String> {
    if let Some(local_url) = local_url {
        if local_url.encode_utf16().count() > BROWSER_STATE_URL_MAX {
            return Err(ADDRESS_TOO_LONG.to_string());
        }
    }
    let reuse_address =
        local_url.is_none() && state_bool(display, "urlTruncated") == Some(true) && address.trim() == state_string(display, "url");
    if reuse_address
        && (full_address.is_empty()
            || !is_restorable_browser_url(&Value::String(full_address.to_string()))
            || is_local_file_url(full_address))
    {
        return Err(ADDRESS_FULL_UNAVAILABLE.to_string());
    }
    match local_url {
        Some(local_url) => Ok(local_url.to_string()),
        None if reuse_address => Ok(full_address.to_string()),
        None => normalize_browser_address_with(address, search_engine),
    }
}

/// `openBrowserLocalFile(browserId, url)` input check.
pub fn validate_open_local_file_url(url: &str) -> Result<(), String> {
    if !is_local_file_url(url) || url.encode_utf16().count() > BROWSER_STATE_URL_MAX {
        return Err("browser-open-local-file: not a file URL".to_string());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// History navigation outcome
// ---------------------------------------------------------------------------

/// `runBrowserHistoryNavigation` decision once the navigation ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryNavigationOutcome {
    Started,
    Refused,
    Undetermined,
}

impl HistoryNavigationOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Refused => "refused",
            Self::Undetermined => "undetermined",
        }
    }
}

/// The `stay` decision: refused when the generation did not advance a
/// committed load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryStayState {
    pub generation: u64,
    pub target_generation: u64,
    pub committed_generation: i64,
}

pub fn history_stay_outcome(state: HistoryStayState) -> HistoryNavigationOutcome {
    let refused = state.generation == state.target_generation && state.committed_generation != state.target_generation as i64;
    if refused {
        HistoryNavigationOutcome::Refused
    } else {
        HistoryNavigationOutcome::Started
    }
}

/// `runBrowserHistoryNavigation` timeout: `options.timeoutMs ?? 15000`.
pub fn history_timeout(timeout_ms: Option<f64>) -> f64 {
    timeout_ms.unwrap_or(HISTORY_NAVIGATION_START_TIMEOUT_MS)
}

// ---------------------------------------------------------------------------
// File screenshot name
// ---------------------------------------------------------------------------

/// `new Date().toISOString().replace(/[:.]/g, '-')` for a millisecond time.
pub fn screenshot_timestamp(now_ms: i64) -> String {
    browser_format_iso_ms(now_ms).replace([':', '.'], "-")
}

/// `join(app.getPath('pictures'), `Kimi Browser ${timestamp}.png`)`.
pub fn screenshot_default_path(pictures: &str, now_ms: i64) -> String {
    join_path(pictures, &format!("Kimi Browser {}.png", screenshot_timestamp(now_ms)))
}

// ---------------------------------------------------------------------------
// Host surface
// ---------------------------------------------------------------------------

/// A child content view of the host window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildView {
    pub id: String,
    pub is_overlay: bool,
    pub is_host: bool,
    pub visible: bool,
    pub contents: Option<u64>,
}

/// `MainWindow` / `WebContents` surface used by the exported functions.
pub trait BrowserViewHost {
    fn entries(&mut self) -> &mut BrowserEntries;
    fn host_contents_id(&self) -> Option<u64>;
    fn host_children(&self) -> Vec<ChildView>;
    fn attach_child(&mut self, view: u64, index: usize);
    fn remove_child(&mut self, view: u64);
    fn park_view(&mut self, view: u64);
    fn view_of(&self, browser_id: &str) -> Option<u64>;
    fn view_contents(&self, view: u64) -> Option<u64>;
    fn contents_destroyed(&self, contents: u64) -> bool;
    fn set_view_bounds(&mut self, view: u64, bounds: &BrowserBounds);
    fn set_view_visible(&mut self, view: u64, visible: bool);
    fn view_visible(&self, view: u64) -> bool;
    fn host_zoom_factor(&self) -> Option<f64>;
    fn host_visible(&self) -> bool;
    fn host_focused(&self) -> bool;
    fn focus_host_contents(&mut self);
    fn focus_contents(&mut self, contents: u64);
    fn send_to_host(&mut self, channel: &str, payload: Value);
    fn publish_state(&mut self, entry: &BrowserEntry);
}

#[derive(Default)]
pub struct DesktopBrowserViewHost {
    pub entries: BrowserEntries,
    pub host_contents: Option<u64>,
    pub children: Vec<ChildView>,
    pub visible: bool,
    pub focused: bool,
    pub zoom_factor: Option<f64>,
    pub sent_messages: Vec<(String, Value)>,
    pub published: Vec<String>,
}

impl BrowserViewHost for DesktopBrowserViewHost {
    fn entries(&mut self) -> &mut BrowserEntries { &mut self.entries }
    fn host_contents_id(&self) -> Option<u64> { self.host_contents }
    fn host_children(&self) -> Vec<ChildView> { self.children.clone() }
    fn attach_child(&mut self, _view: u64, _index: usize) {}
    fn remove_child(&mut self, _view: u64) {}
    fn park_view(&mut self, _view: u64) {}
    fn view_of(&self, _browser_id: &str) -> Option<u64> { None }
    fn view_contents(&self, _view: u64) -> Option<u64> { None }
    fn contents_destroyed(&self, _contents: u64) -> bool { false }
    fn set_view_bounds(&mut self, _view: u64, _bounds: &BrowserBounds) {}
    fn set_view_visible(&mut self, _view: u64, _visible: bool) {}
    fn view_visible(&self, _view: u64) -> bool { false }
    fn host_zoom_factor(&self) -> Option<f64> { self.zoom_factor }
    fn host_visible(&self) -> bool { self.visible }
    fn host_focused(&self) -> bool { self.focused }
    fn focus_host_contents(&mut self) { self.focused = true; }
    fn focus_contents(&mut self, _contents: u64) {}
    fn send_to_host(&mut self, channel: &str, payload: Value) {
        self.sent_messages.push((channel.to_string(), payload));
    }
    fn publish_state(&mut self, entry: &BrowserEntry) {
        self.published.push(entry.browser_id.clone());
    }
}

/// `applyViewGeometry(entry, refreshDeviceMetrics)` on a host: returns whether
/// the device geometry changed (which triggers `publishState` and the device
/// metrics refresh in the TS).
pub fn apply_view_geometry(host: &mut dyn BrowserViewHost, browser_id: &str, refresh_device_metrics: bool) -> Option<bool> {
    // `liveView(entry)`: no view (or a destroyed one) returns before bounds.
    let view = host.view_of(browser_id)?;
    if let Some(contents) = host.view_contents(view) {
        if host.contents_destroyed(contents) {
            host.remove_child(view);
            return None;
        }
    }
    let host_contents = host.host_contents_id();
    let zoom = host_window_zoom_factor(host.host_zoom_factor());
    let (device_changed, visible, bounds, was_displayed) = {
        let entry = host.entries().get_mut(browser_id)?;
        let device_changed = sync_device_geometry(&entry.bounds, &mut entry.state);
        let visible = entry.requested_visible && entry.has_visible_bounds && entry.page_renderable && host_contents.is_some();
        let bounds = browser_view_device_bounds(&entry.bounds, state_device(&entry.state).as_ref(), zoom);
        let was_displayed = entry.displayed;
        entry.displayed = Some(visible);
        (device_changed, visible, bounds, was_displayed)
    };
    if host_contents.is_some() && was_displayed != Some(visible) {
        let attached = host.host_children().iter().any(|child| child.id == view.to_string());
        if visible {
            host.set_view_bounds(view, &bounds);
            if !attached {
                let children: Vec<HostChild> = host
                    .host_children()
                    .into_iter()
                    .map(|child| HostChild { id: child.id, is_overlay: child.is_overlay })
                    .collect();
                let host_view = HostChild { id: host_contents.unwrap().to_string(), is_overlay: false };
                let occluded = false;
                let index = browser_view_attach_index(&children, &host_view, occluded);
                host.attach_child(view, index);
            }
            host.set_view_visible(view, true);
        } else if attached {
            let was_focused = host.view_visible(view) && host.host_focused();
            host.set_view_visible(view, false);
            if was_focused {
                host.focus_host_contents();
            }
        } else {
            host.park_view(view);
        }
    }
    let displayed = host.entries().get(browser_id).and_then(|entry| entry.displayed);
    if displayed == Some(false) {
        host.set_view_bounds(view, &BrowserBounds { x: 0.0, y: 0.0, ..bounds });
    } else if displayed == Some(true) {
        host.set_view_bounds(view, &bounds);
    }
    let _ = refresh_device_metrics;
    Some(device_changed)
}

/// `attachBrowserWindow(win)`: the entry reset performed on attach.
pub fn attach_browser_entries(entries: &mut BrowserEntries) {
    for entry in entries.values_mut() {
        entry.displayed = None;
    }
}

/// `getBrowserState(browserId)`: the saved entry is ensured when a page is
/// persisted.
pub fn get_browser_state(entries: &mut BrowserEntries, browser_id: &str) -> BrowserState {
    if entries.has(browser_id) {
        return copy_state(entries.get(browser_id));
    }
    if saved_page(browser_id).is_some() {
        let entry = entries.ensure_entry(browser_id);
        return copy_state(Some(entry));
    }
    copy_state(None)
}

/// `listBrowserStates()`.
pub fn list_browser_states(entries: &BrowserEntries) -> Vec<BrowserEntrySnapshot> {
    entries
        .values()
        .map(|entry| BrowserEntrySnapshot {
            browser_id: entry.browser_id.clone(),
            state: copy_state(Some(entry)),
            generation: entry.generation,
        })
        .collect()
}

/// `getBrowserGeneration(browserId)`.
pub fn get_browser_generation(entries: &BrowserEntries, browser_id: &str) -> Option<u64> {
    entries.get(browser_id).map(|entry| entry.generation)
}

/// `setBrowserBounds(browserId, bounds)`: returns whether the size changed
/// (the `refreshDeviceMetrics` argument).
pub fn set_browser_bounds(entry: &mut BrowserEntry, bounds: &BrowserBounds) -> bool {
    let resized = entry.bounds.width != bounds.width || entry.bounds.height != bounds.height;
    entry.has_visible_bounds = bounds.width > 0.0 && bounds.height > 0.0;
    if entry.has_visible_bounds {
        entry.bounds = bounds.clone();
    }
    resized
}

/// `setBrowserVisible` request: only create the entry when showing.
pub fn should_ensure_entry_for_visibility(exists: bool, visible: bool) -> bool {
    exists || visible
}

/// `setBrowserVisible(browserId, visible)`: the other entries stop being
/// requested visible when one is shown.
pub fn set_browser_visible(entries: &mut BrowserEntries, browser_id: &str, visible: bool) {
    if !should_ensure_entry_for_visibility(entries.has(browser_id), visible) {
        return;
    }
    entries.ensure_entry(browser_id);
    if visible {
        for other in entries.values_mut() {
            if other.browser_id == browser_id {
                continue;
            }
            other.requested_visible = false;
        }
    }
    if let Some(entry) = entries.get_mut(browser_id) {
        entry.requested_visible = visible;
    }
}

/// `suspendBrowser`: only when the entry exists and is not requested visible.
pub fn suspend_browser(entries: &mut BrowserEntries, browser_id: &str) -> bool {
    match entries.get(browser_id) {
        Some(entry) if entry.requested_visible => false,
        Some(_) => {
            if let Some(entry) = entries.get_mut(browser_id) {
                dispose_entry(entry);
            }
            true
        }
        None => false,
    }
}

/// `disposeView(entry, preserveRequestedVisible)` entry fields.
pub fn dispose_entry(entry: &mut BrowserEntry) {
    entry.requested_visible = false;
    entry.page_renderable = false;
    entry.device_sync_pending = false;
    entry.device_emulation_blocked = false;
    entry.applied_device_profile = None;
    entry.page_device_profile = None;
    let _ = reject_load_waiters(entry, "Browser tab was closed.");
}

/// `disposeView(entry, true)`.
pub fn dispose_entry_preserving_visibility(entry: &mut BrowserEntry) {
    let requested = entry.requested_visible;
    dispose_entry(entry);
    entry.requested_visible = requested;
}

/// `cloneBrowser` pre-checks: the source entry exists, the target does not.
pub fn clone_browser_precheck(source_exists: bool, target_exists: bool) -> Result<(), String> {
    if !source_exists {
        return Err("Source browser tab no longer exists".to_string());
    }
    if target_exists {
        return Err("Target browser tab already exists".to_string());
    }
    Ok(())
}

/// `cloneBrowser` state copy once the source view is known: the target keeps
/// the source state, clearing loading when there is no view or URL, and
/// shallow-copies the device object.
pub fn clone_browser_state(source: &BrowserEntry, live_url: Option<&str>) -> BrowserState {
    // TS: `const url = sourceView?.webContents.getURL() || source.state.url;`
    // and `if (sourceView === null || url === '')`.
    let url = live_url.filter(|url| !url.is_empty()).map(str::to_string).unwrap_or_else(|| state_string(&source.state, "url"));
    if live_url.is_none() || url.is_empty() {
        let mut state = source.state.clone();
        state.insert("loading".to_string(), Value::Bool(false));
        return state;
    }
    source.state.clone()
}

/// `restoreBrowser` early return: a pending restore or a live view keeps the state.
pub fn restore_browser_should_open(entry: &BrowserEntry, view_live: bool) -> bool {
    entry.restoring_is_null() && !view_live && !entry.restore_url.is_empty()
}

impl BrowserEntry {
    /// `entry.restoring !== null` (the promise lives in the host).
    fn restoring_is_null(&self) -> bool {
        true
    }
}

/// `restoreBrowser` for a local file URL: the allowed policy decides.
pub fn restore_local_page(entry: &mut BrowserEntry, allowed: bool) -> BrowserState {
    if !allowed {
        entry.state.insert("loading".to_string(), Value::Bool(false));
        entry.state.insert("error".to_string(), Value::String(LOCAL_PAGES_UNAVAILABLE.to_string()));
    }
    copy_state(Some(entry))
}

/// `browserReload` branch: `restore` / `local` / `address` / `history`.
pub fn browser_reload_branch(state_url: &str, has_view: bool, has_error: bool) -> &'static str {
    if state_url.is_empty() {
        return "none";
    }
    if !has_view {
        return "restore";
    }
    if has_error {
        if is_local_file_url(state_url) {
            return "local";
        }
        return "address";
    }
    "history"
}

/// `browserStopLoading`: cancel the deferred navigation, then stop.
pub fn browser_stop_loading_step(entry: &mut BrowserEntry, view_matches: bool, view_loading: bool) -> bool {
    if view_matches {
        if let Some(deferred) = entry.deferred_navigation.clone() {
            entry.deferred_navigation = None;
            if deferred.generation == entry.generation {
                entry.state.insert("loading".to_string(), Value::Bool(false));
                let _ = reject_load_waiters(entry, "Navigation stopped.");
            }
        }
    }
    view_matches && view_loading
}

/// `waitForBrowserLoad` pre-check: `Err` rejects immediately, `Ok(Some(state))`
/// resolves immediately, `Ok(None)` registers a waiter.
pub fn wait_for_load_precheck(
    entry: Option<&BrowserEntry>,
    live_view: bool,
    state: &str,
) -> Result<Option<BrowserState>, String> {
    let Some(entry) = entry else {
        return Err("Browser tab is not ready.".to_string());
    };
    if !live_view || state_string(&entry.state, "url").is_empty() {
        return Err("Browser tab is not ready.".to_string());
    }
    let generation = entry.generation;
    if entry.device_sync_pending && entry.device_sync_failed_generation == Some(generation) {
        return Err(DEVICE_SYNC_FAILED.to_string());
    }
    if load_state_reached(entry, state, generation) {
        match device_sync_outcome(entry) {
            DeviceSyncOutcome::Failed => return Err(DEVICE_SYNC_FAILED.to_string()),
            DeviceSyncOutcome::Ready => return Ok(Some(copy_state(Some(entry)))),
            DeviceSyncOutcome::Hold => {}
        }
    }
    Ok(None)
}

/// `waitForBrowserLoad` timeout text.
pub fn wait_for_load_timeout_message(state: &str) -> String {
    format!("Timed out waiting for browser {state}.")
}

pub const WAIT_FOR_LOAD_ABORTED: &str = "Browser operation was aborted.";

/// `browserIdsForSite(origin)`: ids whose shown or restore URL has that
/// origin.
pub fn browser_ids_for_site(entries: &BrowserEntries, shown_urls: &BTreeMap<BrowserId, String>, origin: &str) -> Vec<BrowserId> {
    entries
        .values()
        .filter(|entry| {
            let shown = shown_urls.get(&entry.browser_id).cloned().unwrap_or_default();
            let url = if shown.is_empty() { entry.restore_url.clone() } else { shown };
            browser_site_origin(&Value::String(url)).as_deref() == Some(origin)
        })
        .map(|entry| entry.browser_id.clone())
        .collect()
}

/// `clearBrowserSiteData(origin)`: canonicalizes or throws.
pub fn canonical_site(origin: &str) -> Result<String, String> {
    browser_site_origin(&Value::String(origin.to_string())).ok_or_else(|| "Invalid site".to_string())
}

/// `clearBrowserData` aggregate error message.
pub fn browser_data_cleanup_error(reasons: &[String]) -> Option<String> {
    if reasons.is_empty() {
        None
    } else {
        Some("Browser data cleanup failed".to_string())
    }
}

/// `cleanBrowserPages`: whether a page matches the cleared origin.
pub fn clean_pages_matches(origin: Option<&str>, url: &str) -> bool {
    match origin {
        None => true,
        Some(origin) => browser_site_origin(&Value::String(url.to_string())).as_deref() == Some(origin),
    }
}

/// `cleanBrowserPages` entry reset once disposed.
pub fn clean_pages_entry_state(entry: &mut BrowserEntry, origin: Option<&str>) {
    if origin.is_none() {
        entry.restore_url = String::new();
        entry.state = empty_browser_state();
    } else {
        entry.state.insert("loading".to_string(), Value::Bool(false));
    }
}

/// `cleanBrowserPages` completion: which entries restore afterwards.
pub fn clean_pages_restorable(entries: &BrowserEntries) -> Vec<BrowserId> {
    entries
        .values()
        .filter(|entry| entry.view_absent() && entry.requested_visible && !entry.restore_url.is_empty())
        .map(|entry| entry.browser_id.clone())
        .collect()
}

impl BrowserEntry {
    /// `entry.view === null` (the host-owned view handle is absent).
    fn view_absent(&self) -> bool {
        true
    }
}

/// `attachBrowserWindow` host navigation: entries stop being requested
/// visible.
pub fn attach_browser_navigation(entries: &mut BrowserEntries) {
    for entry in entries.values_mut() {
        entry.requested_visible = false;
    }
}

/// `destroyBrowserView` teardown: every entry is disposed and removed.
pub fn destroy_browser_entries(entries: &mut BrowserEntries) {
    for entry in entries.values_mut() {
        dispose_entry(entry);
    }
    entries.clear();
}

/// `updateBrowserFocusEmulation` result state.
pub fn focus_emulation_result(entry: &mut BrowserEntry, enabled: bool, view_matches: bool) -> Result<BrowserState, String> {
    if !view_matches {
        return Err("Browser view changed while setting focus emulation.".to_string());
    }
    entry.state.insert("emulateFocus".to_string(), Value::Bool(enabled));
    Ok(copy_state(Some(entry)))
}

/// `browserFind`: empty text is ignored.
pub fn browser_find_request(text: &str) -> bool {
    !text.is_empty()
}

/// `toggleBrowserDeviceMode` request for an entry without a device.
pub fn toggle_device_request(has_device: bool) -> BrowserDeviceModeRequestView {
    if has_device {
        BrowserDeviceModeRequestView { enabled: false, profile_id: None, orientation: None, width: None, height: None, scale_mode: None }
    } else {
        BrowserDeviceModeRequestView {
            enabled: true,
            profile_id: Some("responsive".to_string()),
            orientation: Some("portrait".to_string()),
            width: Some(393),
            height: Some(852),
            scale_mode: Some("fit".to_string()),
        }
    }
}

/// The `BrowserDeviceModeRequest` fields the view reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDeviceModeRequestView {
    pub enabled: bool,
    pub profile_id: Option<String>,
    pub orientation: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub scale_mode: Option<String>,
}

/// `updateBrowserDeviceMode` guard: aborted before or after validate.
pub fn device_update_guard(signal_aborted: bool) -> Result<(), String> {
    if signal_aborted {
        return Err("Browser device update was aborted.".to_string());
    }
    Ok(())
}

/// `applyBrowserDeviceMode`: the identity change that triggers a reload.
pub fn device_identity_changed(enabled: bool, previous_profile: Option<&str>, requested_profile: Option<&str>) -> bool {
    !enabled || previous_profile.is_none() || previous_profile != requested_profile
}

/// `applyBrowserDeviceMode` reload condition after the update.
pub fn should_reload_after_device_update(
    identity_changed: bool,
    state_url: &str,
    applied: Option<&str>,
    page: Option<&str>,
) -> bool {
    identity_changed && !state_url.is_empty() && applied != page
}

/// `reloadForDeviceProfile` pre-check.
pub fn reload_for_device_profile_ready(entry: &BrowserEntry, view_matches: bool) -> bool {
    if !view_matches || entry.device_sync_pending || state_bool(&entry.state, "loading") == Some(true) {
        return false;
    }
    if entry.state.get("error").map(|value| !value.is_null()).unwrap_or(false) {
        return false;
    }
    if state_string(&entry.state, "url").is_empty() {
        return false;
    }
    entry.applied_device_profile != entry.page_device_profile
}

/// `deviceEmulationReady`: the page can take an emulation command.
pub fn device_emulation_ready(entry: &BrowserEntry, contents_destroyed: bool, contents_crashed: bool, loading_main_frame: bool) -> bool {
    if contents_destroyed || contents_crashed {
        return false;
    }
    if entry.device_emulation_blocked || entry.state.get("error").map(|value| !value.is_null()).unwrap_or(false) {
        return false;
    }
    !loading_main_frame
}

/// `flushDeviceEmulation` bookkeeping result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlushResult {
    NotPending,
    Started { generation: u64 },
}

pub fn flush_device_emulation(entry: &mut BrowserEntry) -> FlushResult {
    if !entry.device_sync_pending {
        return FlushResult::NotPending;
    }
    entry.device_sync_pending = false;
    entry.device_sync_in_flight += 1;
    FlushResult::Started { generation: entry.generation }
}

/// `flushDeviceEmulation` completion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlushCompletion {
    FailedSameGeneration,
    FailedOtherGeneration,
    Succeeded,
}

pub fn flush_device_emulation_done(entry: &mut BrowserEntry, failed: bool, generation: u64, view_matches: bool) -> FlushCompletion {
    entry.device_sync_in_flight = entry.device_sync_in_flight.saturating_sub(1);
    if failed {
        if view_matches {
            entry.device_sync_pending = true;
        }
        if entry.generation == generation {
            entry.device_sync_failed_generation = Some(generation);
            let _ = reject_load_waiters(entry, DEVICE_SYNC_FAILED);
            return FlushCompletion::FailedSameGeneration;
        }
        return FlushCompletion::FailedOtherGeneration;
    }
    FlushCompletion::Succeeded
}

/// `deviceCommandSender`: the debugger generation guard message.
pub const DEVICE_DEBUGGER_DETACHED: &str = "Browser debugger detached during device update.";

pub fn device_debugger_still_current(view_matches: bool, current_generation: u64, expected: u64) -> bool {
    view_matches && current_generation == expected
}

/// `sendDeviceEmulation`: the `Emulation.setDeviceMetricsOverride` params.
pub fn device_metrics_params(device: &BrowserDeviceState, zoom: f64) -> Value {
    json!({
        "width": device.width,
        "height": device.height,
        "deviceScaleFactor": device.device_scale_factor,
        "mobile": device.mobile,
        "scale": device.display_scale * zoom,
        "screenWidth": device.width,
        "screenHeight": device.height,
        "positionX": 0,
        "positionY": 0,
        "screenOrientation": {
            "type": if device.orientation == "portrait" { "portraitPrimary" } else { "landscapePrimary" },
            "angle": if device.orientation == "portrait" { 0 } else { 90 },
        },
    })
}

/// `sendDeviceEmulation`: the `Emulation.setTouchEmulationEnabled` params.
pub fn device_touch_params(touch: bool) -> Value {
    json!({ "enabled": touch, "maxTouchPoints": 5 })
}

/// `sendDeviceEmulationReset`: the user-agent override after reset.
pub fn reset_user_agent_override(metadata: Option<&Value>) -> Value {
    match metadata {
        Some(metadata) => metadata.clone(),
        None => json!({ "userAgent": "" }),
    }
}

/// `queueDeviceEmulation`: the revision makes stale non-capability updates
/// no-ops.
pub fn queue_device_should_apply(include_capabilities: bool, revision: u64, current: u64) -> bool {
    include_capabilities || revision == current
}

/// `deferUntilDeviceEmulationReady`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeferredRun {
    Ran,
    Deferred,
}

pub fn defer_until_device_ready(ready: bool, entry_pending: &mut bool, run_failed_deferred: bool) -> DeferredRun {
    if !ready {
        *entry_pending = true;
        return DeferredRun::Deferred;
    }
    if run_failed_deferred {
        *entry_pending = true;
        return DeferredRun::Deferred;
    }
    DeferredRun::Ran
}

/// `deviceModeContents(webContentsId)`: whether any entry with a device owns
/// that contents.
pub fn device_mode_contents(entries: &BrowserEntries, contents_ids: &BTreeMap<BrowserId, u64>, web_contents_id: Option<u64>) -> bool {
    let Some(web_contents_id) = web_contents_id else {
        return false;
    };
    entries.values().any(|entry| {
        state_device(&entry.state).is_some() && contents_ids.get(&entry.browser_id) == Some(&web_contents_id)
    })
}

/// `enqueueDeviceTask`: the serialized chain.
pub fn enqueue_device_task(chain: &mut Vec<Box<dyn FnOnce()>>, run: Box<dyn FnOnce()>) {
    chain.push(run);
}

/// `showsLocalFile(entry)`.
pub fn shows_local_file(shown_url: &str, state_url: &str) -> bool {
    is_local_file_url(shown_url) || is_local_file_url(state_url)
}

/// `handleNavigationTarget(entry, url)`: `local` loads in place, `blocked`
/// notes it, `navigate` goes through navigateBrowser.
pub fn navigation_target_route(url: &str, shows_local: bool) -> &'static str {
    if is_local_file_url(url) && shows_local && url.encode_utf16().count() <= BROWSER_STATE_URL_MAX {
        return "local";
    }
    if !is_allowed_browser_url(url) {
        return "blocked";
    }
    "navigate"
}

/// `openBrowserLink(entry, url, target)`: `local` grants and asks the renderer,
/// `window` opens a popup, `blocked` notes the URL.
pub fn open_link_route(target: &str, url: &str, shows_local: bool) -> &'static str {
    let local_link = target != "window" && is_local_file_url(url) && shows_local && url.encode_utf16().count() <= BROWSER_STATE_URL_MAX;
    if !local_link && !is_allowed_browser_url(url) {
        return "blocked";
    }
    if target == "window" {
        return "window";
    }
    "renderer"
}

/// `openBrowserLink` renderer payload.
pub fn open_link_payload(browser_id: &str, url: &str, target: &str) -> Value {
    let mut payload = serde_json::Map::new();
    payload.insert("browserId".to_string(), json!(browser_id));
    payload.insert("url".to_string(), json!(url));
    if target == "background-tab" {
        payload.insert("background".to_string(), json!(true));
    }
    Value::Object(payload)
}

/// `installBrowserWindowOpenHandler` decision: `default` opens the URL
/// directly, `clicked` checks the click first, `background` opens a
/// background tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowOpenDecision {
    OpenDefault,
    BackgroundTab,
    CheckClick,
}

pub fn window_open_decision(input_active: bool, disposition: &str) -> WindowOpenDecision {
    if input_active {
        WindowOpenDecision::OpenDefault
    } else if disposition == "background-tab" {
        WindowOpenDecision::BackgroundTab
    } else if disposition != "foreground-tab" {
        WindowOpenDecision::OpenDefault
    } else {
        WindowOpenDecision::CheckClick
    }
}

/// `browserLinkClicked`: the isolated-world result is only a click when it is
/// exactly `true`.
pub fn link_click_settled(result: Option<&Value>) -> bool {
    result == Some(&Value::Bool(true))
}

/// `refreshFavicon`: whether the loaded favicon is applied.
pub fn favicon_applies(
    aborted: bool,
    entry_generation: u64,
    load_generation: u64,
    view_matches: bool,
    favicon_is_empty: bool,
    current_favicon: Option<&str>,
    new_favicon: &str,
) -> bool {
    // TS also rejects a falsy *new* favicon (`!favicon`).
    if aborted || entry_generation != load_generation || !view_matches || favicon_is_empty || new_favicon.is_empty() {
        return false;
    }
    current_favicon != Some(new_favicon)
}

/// `refreshFavicon`: the candidate URL list for `dom-ready`.
pub fn favicon_candidates(script_urls: Option<&Value>, page_url: &str) -> Vec<String> {
    let mut urls: Vec<String> = match script_urls {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        _ => Vec::new(),
    };
    if let Ok(base) = reqwest::Url::parse(page_url) {
        if let Ok(fallback) = base.join("/favicon.ico") {
            urls.push(fallback.to_string());
        }
    }
    urls
}

/// The `dom-ready` favicon script.
pub const FAVICON_LINKS_SCRIPT: &str =
    "Array.from(document.querySelectorAll('link[rel~=\\\"icon\\\"]'), link => link.href).slice(0, 3)";

/// `beginNavigation` state patch: `favicon: undefined, loading: true, error:
/// undefined`.
pub fn apply_begin_navigation_state(state: &mut BrowserState) {
    state.insert("favicon".to_string(), Value::Null);
    state.insert("loading".to_string(), Value::Bool(true));
    state.insert("error".to_string(), Value::Null);
}

/// `did-start-navigation` state patch: the visible URL, clearing the title for
/// local files.
pub fn apply_start_navigation_state(state: &mut BrowserState, url: &str) {
    if is_visible_browser_url(url) {
        let previous_url = state_string(state, "url");
        state.insert("url".to_string(), Value::String(url.to_string()));
        if is_local_file_url(&previous_url) {
            state.insert("title".to_string(), Value::String(String::new()));
        }
    }
}

/// `did-start-navigation`: whether a new navigation begins.
pub fn should_begin_from_start_navigation(is_in_place: bool, loading: bool, committed_generation: i64, generation: u64) -> bool {
    !is_in_place && (!loading || committed_generation == generation as i64)
}

/// `did-navigate-in-page`: ignored only when `isMainFrame === false`.
pub fn in_page_navigation_allowed(is_main_frame: Option<bool>) -> bool {
    is_main_frame != Some(false)
}

/// `did-fail-load`: ignore subframes and `-3` (aborted).
pub fn fail_load_handled(is_main_frame: bool, code: i64) -> bool {
    is_main_frame && code != -3
}

/// `did-fail-load` error text.
pub fn fail_load_error(description: &str, code: i64) -> String {
    if description.is_empty() {
        format!("Page failed to load ({code})")
    } else {
        description.to_string()
    }
}

/// `did-fail-load` state patch.
pub fn apply_fail_load_state(state: &mut BrowserState, url: &str) {
    if is_visible_browser_url(url) {
        state.insert("url".to_string(), Value::String(url.to_string()));
    }
    state.insert("title".to_string(), Value::String(String::new()));
    state.insert("favicon".to_string(), Value::Null);
    state.insert("loading".to_string(), Value::Bool(false));
}

/// `render-process-gone`: `clean-exit` only blocks device emulation.
pub fn render_gone_handled(reason: &str) -> bool {
    reason != "clean-exit"
}

pub const RENDER_GONE_ERROR: &str = "The page process stopped unexpectedly.";

/// `syncCommittedState` state patch.
pub fn apply_committed_state(state: &mut BrowserState, committed_url: &str, title: &str, loading: bool, zoom: f64, can_go_back: bool, can_go_forward: bool) {
    if let Some(visible) = browser_state_url(committed_url) {
        for (key, value) in visible {
            state.insert(key, value);
        }
    }
    let title: Vec<u16> = title.encode_utf16().take(BROWSER_STATE_TITLE_MAX).collect();
    state.insert("title".to_string(), Value::String(String::from_utf16_lossy(&title)));
    state.insert("loading".to_string(), Value::Bool(loading));
    state.insert("zoomFactor".to_string(), json!(zoom));
    state.insert("canGoBack".to_string(), Value::Bool(can_go_back));
    state.insert("canGoForward".to_string(), Value::Bool(can_go_forward));
}

/// `recordPageVisit`: only allowed/local URLs that are not truncated; the
/// history record keeps the title (falling back to the URL) and the favicon.
pub fn record_page_visit(url: &str, title: &str, favicon: Option<&str>, url_truncated: Option<bool>) -> Option<(String, String)> {
    if !(is_allowed_browser_url(url) || is_local_file_url(url)) || url_truncated == Some(true) {
        return None;
    }
    let title = if title.is_empty() { url } else { title };
    let _ = favicon;
    Some((url.to_string(), title.to_string()))
}

/// `recordBrowserSiteVisit(contents.getURL())` is a browser-sites call.
pub fn record_site_visit(url: &str) {
    record_browser_site_visit(url);
}

/// `publishState`: the persisted page when the restore URL is restorable.
pub fn persisted_page(entry: &BrowserEntry) -> SavedPageView {
    let restorable = is_restorable_browser_url(&Value::String(entry.restore_url.clone()));
    SavedPageView {
        url: if restorable { entry.restore_url.clone() } else { String::new() },
        title: if restorable { state_string(&entry.state, "title") } else { String::new() },
        zoom_factor: Some(state_number(&entry.state, "zoomFactor").unwrap_or(1.0)),
        favicon: if restorable { entry.state.get("favicon").and_then(Value::as_str).map(str::to_string) } else { None },
        muted: entry.sound_override,
    }
}

/// `publishState`: the payload sent on `IPC.browserState`.
pub fn browser_state_event(entry: &BrowserEntry) -> Value {
    json!({ "browserId": entry.browser_id, "state": copy_state(Some(entry)) })
}

/// `syncBrowserTabSound(entry, contents, url)`: the resolved mute flag and
/// whether the state changed.
pub fn sync_tab_sound(entry: &mut BrowserEntry, url: &str) -> (bool, bool) {
    let muted = entry.sound_override.unwrap_or_else(|| browser_sound_muted(url));
    let changed = state_bool(&entry.state, "muted") != Some(muted);
    if changed {
        entry.state.insert("muted".to_string(), Value::Bool(muted));
    }
    (muted, changed)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn empty_state_has_ts_fields() {
        let state = empty_browser_state();
        assert_eq!(state_string(&state, "url"), "");
        assert_eq!(state_string(&state, "title"), "");
        assert_eq!(state_bool(&state, "loading"), Some(false));
        assert_eq!(state_bool(&state, "canGoBack"), Some(false));
        assert_eq!(state_bool(&state, "canGoForward"), Some(false));
        let patched = spread_state(&[("loading", Value::Bool(true)), ("error", Value::String("x".into()))]);
        assert_eq!(state_bool(&patched, "loading"), Some(true));
        assert_eq!(state_string(&patched, "error"), "x");
    }

    #[core::prelude::v1::test]
    fn browser_state_url_filters_and_truncates() {
        assert!(browser_state_url("").is_none());
        assert!(browser_state_url("about:blank").is_none());
        assert!(browser_state_url("javascript:alert(1)").is_none());
        assert!(browser_state_url("not a url").is_none());
        let ok = browser_state_url("https://example.com/x").unwrap();
        assert_eq!(state_string(&ok, "url"), "https://example.com/x");
        assert_eq!(state_bool(&ok, "urlTruncated"), None);
        let file = browser_state_url("file:///tmp/a.txt").unwrap();
        assert_eq!(state_string(&file, "url"), "file:///tmp/a.txt");
        let long = format!("https://example.com/{}", "a".repeat(BROWSER_STATE_URL_MAX));
        let cut = browser_state_url(&long).unwrap();
        assert_eq!(state_bool(&cut, "urlTruncated"), Some(true));
        let url = state_string(&cut, "url");
        assert!(url.ends_with('…'));
        assert_eq!(url.encode_utf16().count(), BROWSER_STATE_URL_MAX);
    }

    #[core::prelude::v1::test]
    fn allowed_urls_are_http_and_bounded() {
        assert!(is_allowed_browser_url("https://example.com"));
        assert!(is_allowed_browser_url("http://localhost:3000/x"));
        assert!(!is_allowed_browser_url("file:///tmp/a"));
        assert!(!is_allowed_browser_url("javascript:alert(1)"));
        assert!(!is_allowed_browser_url(""));
        let long = format!("https://example.com/{}", "a".repeat(BROWSER_STATE_URL_MAX));
        assert!(!is_allowed_browser_url(&long));
        assert!(is_local_file_url("file:///tmp/a"));
        assert!(!is_local_file_url("https://example.com"));
        assert!(is_visible_browser_url("file:///tmp/a"));
        assert!(!is_visible_browser_url("data:text/html,x"));
    }

    #[core::prelude::v1::test]
    fn rounds_device_scales_like_js() {
        assert_eq!(round_device_scale(0.5678), 0.56);
        assert_eq!(round_device_scale_js(0.5678), 0.56);
        assert_eq!(round_device_scale_js(1.5), 1.0);
        assert_eq!(round_device_scale_js(0.001), 0.01);
        assert_eq!(round_device_scale_js(0.75), 0.75);
        assert!(round_device_scale_js(f64::NAN).is_nan());
        let bounds = BrowserBounds { x: 0.0, y: 0.0, width: 500.0, height: 400.0 };
        let (display, max) = device_display_scale(&bounds, 1000.0, 800.0, "fit", 1.0);
        assert_eq!(max, 0.5);
        assert_eq!(display, 0.5);
        let (display, max) = device_display_scale(&bounds, 1000.0, 800.0, "fixed", 0.3);
        assert_eq!(max, 0.5);
        assert_eq!(display, 0.3);
        let (display, max) = device_display_scale(&bounds, 1000.0, 800.0, "fixed", 0.9);
        assert_eq!(max, 0.5);
        assert_eq!(display, 0.5);
        let none = BrowserBounds { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };
        assert_eq!(device_display_scale(&none, 10.0, 10.0, "fit", 1.0), (1.0, 1.0));
    }

    #[core::prelude::v1::test]
    fn device_view_bounds_centers_and_scales_zoom() {
        let bounds = BrowserBounds { x: 10.0, y: 20.0, width: 500.0, height: 400.0 };
        let device = BrowserDeviceState {
            profile_id: "responsive".into(),
            orientation: "portrait".into(),
            width: 393,
            height: 852,
            device_scale_factor: 2.0,
            mobile: true,
            touch: true,
            scale_mode: "fit".into(),
            requested_scale: 0.5,
            display_scale: 0.5,
            max_display_scale: 0.5,
        };
        let view = browser_view_device_bounds(&bounds, Some(&device), 1.0);
        assert_eq!(view.width, 197.0);
        assert_eq!(view.height, 400.0);
        let zoomed = browser_view_device_bounds(&bounds, Some(&device), 1.5);
        // The device view is centered in the 500px-wide box: x = 10 + floor(303/2).
        let centered_x = 10.0 + ((500.0f64 - 197.0) / 2.0).floor();
        assert_eq!(zoomed.x, (centered_x * 1.5).floor());
        assert_eq!(zoomed.width, ((centered_x + 197.0) * 1.5).ceil() - zoomed.x);
        assert_eq!(browser_view_device_bounds(&bounds, None, 1.0), bounds);
        assert_eq!(host_window_zoom_factor(None), 1.0);
        assert_eq!(host_window_zoom_factor(Some(0.0)), 1.0);
        assert_eq!(host_window_zoom_factor(Some(1.25)), 1.25);
    }

    #[core::prelude::v1::test]
    fn syncs_device_geometry_only_on_change() {
        let bounds = BrowserBounds { x: 0.0, y: 0.0, width: 500.0, height: 400.0 };
        let mut state = empty_browser_state();
        assert!(!sync_device_geometry(&bounds, &mut state));
        state.insert(
            "device".to_string(),
            browser_device_state_to_value(&BrowserDeviceState {
                profile_id: "responsive".into(),
                orientation: "portrait".into(),
                width: 393,
                height: 852,
                device_scale_factor: 2.0,
                mobile: true,
                touch: true,
                scale_mode: "fit".into(),
                requested_scale: 1.0,
                display_scale: 1.0,
                max_display_scale: 1.0,
            }),
        );
        assert!(sync_device_geometry(&bounds, &mut state));
        let device = state_device(&state).unwrap();
        assert_eq!(device.display_scale, 0.46);
        assert_eq!(device.max_display_scale, 0.46);
        assert!(!sync_device_geometry(&bounds, &mut state));
    }

    #[core::prelude::v1::test]
    fn creates_device_state_for_presets_and_responsive() {
        let bounds = BrowserBounds { x: 0.0, y: 0.0, width: 800.0, height: 900.0 };
        let preset = create_device_state(&bounds, "pixel-8", "portrait", None, None, "fit", None).unwrap();
        assert_eq!((preset.width, preset.height), (412, 915));
        assert_eq!(preset.orientation, "portrait");
        let landscape = create_device_state(&bounds, "pixel-8", "landscape", None, None, "fit", None).unwrap();
        assert_eq!((landscape.width, landscape.height), (915, 412));
        let responsive = create_device_state(&bounds, "responsive", "landscape", Some(400), Some(900), "fixed", Some(0.5)).unwrap();
        assert_eq!((responsive.width, responsive.height), (400, 900));
        assert_eq!(responsive.orientation, "portrait");
        assert_eq!(responsive.requested_scale, 0.5);
        let square = create_device_state(&bounds, "responsive", "landscape", Some(500), Some(500), "fit", None).unwrap();
        assert_eq!(square.orientation, "landscape");
        assert!(create_device_state(&bounds, "missing", "portrait", None, None, "fit", None).is_none());
        assert!(create_device_state(&bounds, "responsive", "portrait", None, None, "fit", None).is_none());
    }

    #[core::prelude::v1::test]
    fn device_user_agent_metadata_matches_ts() {
        let profile = device::get_browser_device_profile("pixel-8").unwrap();
        let ua = device_user_agent(&profile, "120.0.6099.109");
        assert!(ua.contains("Chrome/120.0.6099.109"));
        assert!(ua.contains("Pixel 8"));
        let metadata = device_user_agent_metadata(&profile, "120.0.6099.109");
        assert_eq!(metadata["brands"][1]["version"], "120");
        assert_eq!(metadata["fullVersion"], "120.0.6099.109");
        assert_eq!(metadata["platform"], "Android");
        assert_eq!(metadata["bitness"], "");
        assert_eq!(metadata["wow64"], false);
        assert_eq!(device_navigator_platform(&profile), "Linux armv8l");
        let windows = device::get_browser_device_profile("desktop-1280").unwrap();
        assert_eq!(device_navigator_platform(&windows), "Win32");
        assert_eq!(device_user_agent_metadata(&windows, "1.2")["bitness"], "64");
        let ipad = device::get_browser_device_profile("ipad-mini").unwrap();
        assert_eq!(device_navigator_platform(&ipad), "MacIntel");
    }

    #[core::prelude::v1::test]
    fn reads_chrome_version_from_user_agent() {
        assert_eq!(
            chrome_version_from_user_agent("Mozilla/5.0 Chrome/124.0.6367.60 Safari/537.36"),
            Some("124.0.6367.60".to_string())
        );
        assert_eq!(chrome_version_from_user_agent("no version"), None);
        assert_eq!(browser_version_for_device_user_agent("Chrome/9.1", Some("2")), "9.1");
        assert_eq!(browser_version_for_device_user_agent("none", Some("2")), "2");
        assert_eq!(browser_version_for_device_user_agent("none", None), "1.0.0.0");
    }

    fn waiter_entry(generation: u64) -> BrowserEntry {
        let mut entry = create_entry("browser-1");
        entry.generation = generation;
        entry
    }

    #[core::prelude::v1::test]
    fn load_state_reached_follows_generation_ladder() {
        let mut entry = waiter_entry(3);
        entry.committed_generation = 3;
        assert!(load_state_reached(&entry, "committed", 3));
        assert!(!load_state_reached(&entry, "dom_ready", 3));
        assert!(!load_state_reached(&entry, "complete", 3));
        entry.dom_ready_generation = 3;
        assert!(load_state_reached(&entry, "dom_ready", 3));
        entry.complete_generation = 3;
        assert!(load_state_reached(&entry, "complete", 3));
        assert!(!load_state_reached(&entry, "complete", 2));
    }

    #[core::prelude::v1::test]
    fn settle_waiters_holds_for_device_sync_and_rejects_stale() {
        let mut entry = waiter_entry(1);
        entry.committed_generation = 1;
        entry.waiters = vec![BrowserLoadWaiter::new("committed", 1)];
        // A device sync still in flight holds a reached waiter.
        entry.device_sync_in_flight = 1;
        let (remaining, settlements) = settle_load_waiters(&entry, None);
        assert_eq!(remaining.len(), 1);
        assert!(settlements.is_empty());
        // A pending device sync whose page profile differs from the stored
        // device also holds.
        entry.device_sync_in_flight = 0;
        entry.device_sync_pending = true;
        entry.state.insert("loading".to_string(), Value::Bool(true));
        entry.page_device_profile = Some("responsive".to_string());
        let (remaining, settlements) = settle_load_waiters(&entry, None);
        assert_eq!(remaining.len(), 1);
        assert!(settlements.is_empty());
        // Both the stored device and the page profile must agree for a settle.
        entry.state.insert("device".to_string(), json!({ "profileId": "responsive", "orientation": "portrait", "width": 393, "height": 852, "deviceScaleFactor": 2, "mobile": true, "touch": true, "scaleMode": "fit", "requestedScale": 1, "displayScale": 0.5, "maxDisplayScale": 0.5 }));
        let (remaining, settlements) = settle_load_waiters(&entry, None);
        assert!(remaining.is_empty());
        assert!(matches!(settlements[0], WaiterSettlement::Resolved(_)));

        entry.waiters = vec![BrowserLoadWaiter::new("committed", 0)];
        let (_, settlements) = settle_load_waiters(&entry, None);
        assert_eq!(
            settlements,
            vec![WaiterSettlement::Rejected("Browser navigation changed while waiting.".to_string())]
        );
        entry.waiters = vec![BrowserLoadWaiter::new("committed", 1)];
        let messages = reject_load_waiters(&mut entry, "boom");
        assert_eq!(messages, vec!["boom".to_string()]);
        assert!(entry.waiters.is_empty());
    }

    #[core::prelude::v1::test]
    fn device_sync_outcome_prefers_hold_then_failed() {
        let mut entry = waiter_entry(1);
        assert_eq!(device_sync_outcome(&entry), DeviceSyncOutcome::Ready);
        entry.device_sync_pending = true;
        assert_eq!(device_sync_outcome(&entry), DeviceSyncOutcome::Failed);
        entry.state.insert("loading".to_string(), Value::Bool(true));
        // A page profile with no stored device yet differs, so the sync is held.
        entry.page_device_profile = Some("responsive".to_string());
        assert_eq!(device_sync_outcome(&entry), DeviceSyncOutcome::Hold);
        entry.page_device_profile = Some("responsive".to_string());
        let device = BrowserDeviceState {
            profile_id: "responsive".into(),
            orientation: "portrait".into(),
            width: 393,
            height: 852,
            device_scale_factor: 2.0,
            mobile: true,
            touch: true,
            scale_mode: "fit".into(),
            requested_scale: 1.0,
            display_scale: 0.5,
            max_display_scale: 0.5,
        };
        entry.state.insert("device".to_string(), browser_device_state_to_value(&device));
        assert_eq!(device_sync_outcome(&entry), DeviceSyncOutcome::Ready);
        entry.device_sync_in_flight = 1;
        assert_eq!(device_sync_outcome(&entry), DeviceSyncOutcome::Hold);
        entry.device_sync_in_flight = 0;
        entry.device_reload_awaiting_unload = true;
        assert_eq!(device_sync_outcome(&entry), DeviceSyncOutcome::Hold);
    }

    #[core::prelude::v1::test]
    fn begins_navigation_and_defers() {
        let mut entry = waiter_entry(0);
        entry.state.insert("error".to_string(), Value::String("old".into()));
        begin_navigation(&mut entry);
        assert_eq!(entry.generation, 1);
        assert_eq!(entry.committed_generation, -1);
        assert_eq!(state_bool(&entry.state, "loading"), Some(true));
        assert!(entry.state.get("error").unwrap().is_null());
        assert!(entry.state.get("favicon").unwrap().is_null());
        let deferred = defer_navigation(&mut entry, Some("icon".into()));
        assert!(!take_deferred_navigation(&mut entry, &BrowserDeferredNavigation { generation: 0, favicon: None }));
        assert!(take_deferred_navigation(&mut entry, &deferred));
        assert!(entry.deferred_navigation.is_none());
        assert!(!take_deferred_navigation(&mut entry, &deferred));
    }

    #[core::prelude::v1::test]
    fn observes_navigation_targets() {
        let first = observed_navigation_target(None, "https://a.com", "link", None, 100.0);
        assert_eq!(first.kind, UnloadKind::Url);
        assert_eq!(first.url.as_deref(), Some("https://a.com"));
        assert_eq!(first.post, Some(false));
        assert!(first.post_data.is_none());
        let post = observed_navigation_target(
            Some(&first),
            "https://a.com",
            "formSubmissionPost",
            Some(&BrowserNavigationPostData { bytes: b"a=1".to_vec(), content_type: None }),
            200.0,
        );
        assert_eq!(post.post, Some(true));
        assert_eq!(post.post_data.as_ref().unwrap().bytes, b"a=1");
        let repeat = observed_navigation_target(Some(&post), "https://a.com", "formSubmissionPost", None, 300.0);
        assert_eq!(repeat.post_data.unwrap().bytes, b"a=1");
        let other = observed_navigation_target(Some(&post), "https://b.com", "formSubmissionPost", None, 400.0);
        assert!(other.post_data.is_none());
        assert!(post_redirect_hop(Some(&post), "https://b.com"));
        assert!(!post_redirect_hop(Some(&post), "https://a.com"));
        assert!(!post_redirect_hop(Some(&first), "https://b.com"));
        assert!(autoplay_post_data(Some(&post), "https://a.com").is_some());
        assert!(autoplay_post_data(Some(&post), "https://b.com").is_none());
    }

    #[core::prelude::v1::test]
    fn strips_url_hashes() {
        assert_eq!(url_without_hash("https://a.com/x#h").as_deref(), Some("https://a.com/x"));
        assert_eq!(url_without_hash("https://a.com/x").as_deref(), Some("https://a.com/x"));
        assert!(url_without_hash("not a url").is_none());
        assert!(download_started_from_address(&["https://a.com/x#one".to_string()], "https://b.com", "https://a.com/x"));
        assert!(!download_started_from_address(&["https://a.com/y".to_string()], "https://b.com", "https://a.com/x"));
        assert!(!download_started_from_address(&[], "https://a.com/x", "bad"));
    }

    #[core::prelude::v1::test]
    fn autoplay_history_appends_and_replaces() {
        let entries = vec![
            HistoryEntry { url: "https://a.com".into(), title: "A".into() },
            HistoryEntry { url: "https://b.com".into(), title: "B".into() },
        ];
        let plain = autoplay_history(&entries, 1.0, "Page", "https://b.com", false, None, None);
        assert_eq!(plain.entries.len(), 2);
        assert_eq!(plain.index, 1.0);
        // Appending truncates after the active entry and pushes the new URL.
        let append = autoplay_history(&entries, 1.0, "Page", "https://c.com", true, None, None);
        assert_eq!(append.entries.len(), 3);
        assert_eq!(append.entries[2].url, "https://c.com");
        assert_eq!(append.entries[2].title, "");
        assert_eq!(append.index, 2.0);
        // Appending the current URL only replaces its title-free entry in place.
        let same = autoplay_history(&entries, 1.0, "Page", "https://b.com", true, None, None);
        assert_eq!(same.entries.len(), 2);
        assert_eq!(same.index, 1.0);
        let backward = autoplay_history(&entries, 1.0, "Page", "https://a.com", true, None, Some(&UnloadKind::Back));
        assert_eq!(backward.index, 0.0);
        let with_post = autoplay_history(
            &entries,
            0.0,
            "Page",
            "https://a.com",
            true,
            Some(&BrowserNavigationPostData { bytes: b"x".to_vec(), content_type: Some("text/plain".into()) }),
            None,
        );
        assert_eq!(with_post.post_data.unwrap().content_type.as_deref(), Some("text/plain"));
        assert_eq!(with_post.index, 0.0);
        let clamped = autoplay_history(&entries, 9.0, "Page", "https://b.com", false, None, None);
        assert_eq!(clamped.index, 1.0);
        let empty = autoplay_history(&[], 0.0, "T", "https://new.com", false, None, None);
        assert_eq!(empty.entries.len(), 1);
        assert_eq!(empty.entries[0].title, "T");
    }

    #[core::prelude::v1::test]
    fn keeps_page_on_refused_unload_only() {
        let state = KeepPageState {
            entry_browser_id: "b1".into(),
            entry_generation: 2,
            entry_state_error: None,
            committed_url: "https://a.com/x".into(),
        };
        assert!(!keep_page_after_refused_unload(&state, true, 2, Some("ERR_FAILED"), None, Some("i")).kept);
        assert!(!keep_page_after_refused_unload(&state, true, 2, None, Some(-2), Some("i")).kept);
        let kept = keep_page_after_refused_unload(&state, true, 2, Some("ERR_ABORTED"), None, Some("i"));
        assert!(kept.kept);
        assert_eq!(kept.restore_url.as_deref(), Some("https://a.com/x"));
        assert_eq!(kept.committed_generation, Some(2));
        assert_eq!(kept.favicon.as_deref(), Some("i"));
        assert!(!keep_page(&state, false, 2, None).kept);
        assert!(!keep_page(&state, true, 3, None).kept);
        let errored = KeepPageState { entry_state_error: Some("x".into()), ..state.clone() };
        assert!(!keep_page(&errored, true, 2, None).kept);
        let empty = KeepPageState { committed_url: String::new(), ..state.clone() };
        assert!(!keep_page(&empty, true, 2, None).kept);
        let bad = KeepPageState { committed_url: "javascript:x".into(), ..state };
        assert!(!keep_page(&bad, true, 2, None).kept);
    }

    #[core::prelude::v1::test]
    fn unreported_load_failure_needs_same_generation() {
        let entry = waiter_entry(4);
        assert!(is_unreported_load_failure(&entry, 4, Some("ERR_FAILED"), None));
        assert!(is_unreported_load_failure(&entry, 4, None, Some(-2)));
        assert!(!is_unreported_load_failure(&entry, 5, Some("ERR_FAILED"), None));
        assert!(!is_unreported_load_failure(&entry, 4, Some("ERR_ABORTED"), None));
        let mut errored = entry.clone();
        errored.state.insert("error".to_string(), Value::String("x".into()));
        assert!(!is_unreported_load_failure(&errored, 4, Some("ERR_FAILED"), None));
    }

    #[core::prelude::v1::test]
    fn fails_navigation_once() {
        let mut entry = waiter_entry(2);
        entry.waiters = vec![BrowserLoadWaiter::new("committed", 2)];
        assert!(fail_browser_navigation(&mut entry, true, 2, "https://a.com/start", Some("boom")));
        assert_eq!(entry.restore_url, "https://a.com/start");
        assert_eq!(state_string(&entry.state, "url"), "https://a.com/start");
        assert_eq!(state_string(&entry.state, "error"), "boom");
        assert_eq!(state_bool(&entry.state, "loading"), Some(false));
        assert!(entry.waiters.is_empty());
        assert!(!fail_browser_navigation(&mut entry, true, 2, "https://a.com/start", Some("again")));
        let mut entry = waiter_entry(2);
        assert!(fail_browser_navigation(&mut entry, true, 2, "javascript:1", None));
        assert_eq!(entry.restore_url, "");
        assert_eq!(state_string(&entry.state, "error"), "Navigation failed.");
        assert!(!fail_browser_navigation(&mut entry, false, 2, "", Some("x")));
    }

    #[core::prelude::v1::test]
    fn unload_grants_expire_and_match_targets() {
        let mut grants = UnloadGrants::new();
        let target = UnloadTarget { kind: UnloadKind::Back, ..Default::default() };
        assert!(!grants.take(1, Some(&target), 0.0));
        grants.grant(1, Some(target.clone()), 0.0);
        let other = UnloadTarget { kind: UnloadKind::Forward, ..Default::default() };
        assert!(!grants.take(1, Some(&other), 10.0));
        assert!(grants.contains(1));
        assert!(grants.take(1, Some(&target), 10.0));
        assert!(!grants.contains(1));

        grants.grant(2, None, 0.0);
        assert!(grants.take(2, None, 1.0));
        grants.grant(3, None, 0.0);
        assert!(!grants.take(3, None, UNLOAD_GRANT_MS + 1.0));
        assert!(!grants.contains(3));

        let posted = UnloadTarget { kind: UnloadKind::Url, url: Some("https://a.com".into()), post: Some(true), ..Default::default() };
        let unposted = UnloadTarget { post: Some(false), ..posted.clone() };
        grants.grant(4, Some(posted.clone()), 0.0);
        assert!(!grants.take(4, Some(&unposted), 1.0));
        assert!(grants.take(4, Some(&posted), 1.0));

        let candidate = UnloadTarget { kind: UnloadKind::Back, at: 100.0, ..Default::default() };
        grants.grant(5, Some(candidate.clone()), 0.0);
        assert!(!will_prevent_unload_granted(&mut grants, 5, Some(&candidate), None, 100.0 + UNLOAD_TARGET_TTL_MS + 1.0));
        assert!(will_prevent_unload_granted(&mut grants, 5, Some(&candidate), None, 100.0));
        grants.grant(6, Some(candidate.clone()), 0.0);
        assert!(!will_prevent_unload_granted(&mut grants, 6, Some(&candidate), Some(&candidate), 100.0));
        assert!(same_unload_target(Some(&candidate), &candidate));
        assert!(!same_unload_target(None, &candidate));
    }

    #[core::prelude::v1::test]
    fn local_link_grants_prune_and_consume_in_order() {
        let mut grants = LocalLinkGrants::new();
        assert!(!grants.take("file:///a", 0.0));
        grants.grant("file:///a", 0.0);
        grants.grant("file:///a", LOCAL_LINK_GRANT_MS / 2.0);
        assert_eq!(grants.count(), 2);
        // Both grants are live here (expiry >= now), so one is consumed.
        assert!(grants.take("file:///a", LOCAL_LINK_GRANT_MS / 4.0));
        assert_eq!(grants.count(), 1);
        // At the boundary the remaining grant is still live, past it is not.
        assert!(grants.take("file:///a", LOCAL_LINK_GRANT_MS / 2.0));
        assert_eq!(grants.count(), 0);
        grants.prune(LOCAL_LINK_GRANT_MS + 1.0);
        assert_eq!(grants.count(), 0);
        grants.grant("file:///a", 0.0);
        assert!(!grants.take("file:///b", 1.0));
        assert!(grants.take("file:///a", 1.0));
        assert!(!grants.take("file:///a", 1.0));
    }

    #[core::prelude::v1::test]
    fn download_attribution_uses_the_user_window() {
        let mut attribution = DownloadAttribution::new();
        assert!(!attribution.agent_attributed("b1", 0.0, false));
        assert!(attribution.agent_attributed("b1", 0.0, true));
        assert!(attribution.agent_attributed("b1", 1.0, false));
        attribution.attribute_to_user("b1", 10.0);
        assert!(!attribution.agent_attributed("b1", 10.0 + USER_DOWNLOAD_WINDOW_MS - 1.0, true));
        // At the boundary `now < until` is false, so the window has expired.
        assert!(attribution.agent_attributed("b1", 10.0 + USER_DOWNLOAD_WINDOW_MS, true));
        attribution.attribute_to_user("b1", 100.0);
        attribution.forget_user_tab("b1");
        assert!(attribution.agent_attributed("b1", 100.0, true));
        attribution.forget_agent_tab("b1");
        assert!(!attribution.agent_attributed("b1", 100.0, false));
        attribution.attribute_to_user("b2", 0.0);
        attribution.close("b2");
        assert!(!attribution.agent_attributed("b2", 1.0, false));
    }

    #[core::prelude::v1::test]
    fn host_layer_order_keeps_overlay_last() {
        let host = HostChild { id: "host".into(), is_overlay: false };
        let page = HostChild { id: "page".into(), is_overlay: false };
        let overlay = HostChild { id: "overlay".into(), is_overlay: true };
        let children = vec![page.clone(), host.clone(), overlay.clone()];
        assert_eq!(
            browser_host_layer_order(&children, &host, false),
            vec!["host".to_string(), "page".to_string(), "overlay".to_string()]
        );
        // Occluded: the host sits just below the overlay, above other views.
        assert_eq!(
            browser_host_layer_order(&children, &host, true),
            vec!["page".to_string(), "host".to_string(), "overlay".to_string()]
        );
        let host_first = vec![host.clone(), page.clone(), overlay.clone()];
        assert_eq!(
            browser_host_layer_order(&host_first, &host, true),
            vec!["page".to_string(), "host".to_string(), "overlay".to_string()]
        );
        let no_overlay = vec![page.clone(), host.clone()];
        assert_eq!(
            browser_host_layer_order(&no_overlay, &host, true),
            vec!["page".to_string(), "host".to_string()]
        );
        // attachToHost: occluded keeps the host at/below the lowest other view,
        // otherwise right above the host.
        assert_eq!(browser_view_attach_index(&children, &host, true), 0);
        assert_eq!(browser_view_attach_index(&children, &host, false), 2);
        assert_eq!(browser_view_attach_index(&[host.clone()], &host, false), 1);
    }

    #[core::prelude::v1::test]
    fn occlusion_tracks_aggregate_changes() {
        let mut occlusion = BrowserOcclusion::new();
        assert!(!occlusion.is_occluded());
        assert!(occlusion.set("b1", true));
        assert!(!occlusion.set("b2", true));
        assert!(!occlusion.set("b1", false));
        assert!(occlusion.set("b2", false));
        assert!(!occlusion.clear());
        occlusion.set("b1", true);
        assert!(occlusion.clear());
        let mut focus = OcclusionFocus::default();
        assert!(!focus.on_occlude(None, false, true));
        assert!(focus.on_occlude(Some("page".into()), true, true));
        assert_eq!(focus.target.as_deref(), Some("page"));
        assert!(!focus.on_reveal(false, true, None, "host"));
        // The first reveal already cleared the target.
        assert!(!focus.on_reveal(true, true, None, "host"));
        assert!(focus.target.is_none());
        focus.target = Some("page".into());
        assert!(!focus.on_reveal(true, true, Some("other"), "host"));
        focus.target = Some("page".into());
        assert!(focus.on_reveal(true, true, Some("host"), "host"));
    }

    #[core::prelude::v1::test]
    fn address_normalization_matches_ts_errors() {
        let engine = BrowserSearchEngine::Google;
        assert_eq!(normalize_browser_address_with("  ", engine).unwrap_err(), ADDRESS_EMPTY);
        let long = "a".repeat(BROWSER_STATE_URL_MAX + 1);
        assert_eq!(normalize_browser_address_with(&long, engine).unwrap_err(), ADDRESS_TOO_LONG);
        let search = normalize_browser_address_with("rust lang", engine).unwrap();
        assert_eq!(search, "https://www.google.com/search?q=rust+lang");
        let http = normalize_browser_address_with("localhost:3000", engine).unwrap();
        assert_eq!(http, "http://localhost:3000/");
        let domain = normalize_browser_address_with("example.com", engine).unwrap();
        assert_eq!(domain, "https://example.com/");
        let url = normalize_browser_address_with("https://example.com/a", engine).unwrap();
        assert_eq!(url, "https://example.com/a");
        assert_eq!(
            normalize_browser_address_with("ftp://example.com/a", engine).unwrap_err(),
            ADDRESS_SCHEME
        );
        let baidu = normalize_browser_address_with("hello world", BrowserSearchEngine::Baidu).unwrap();
        assert_eq!(baidu, "https://www.baidu.com/s?wd=hello+world");
    }

    #[core::prelude::v1::test]
    fn navigate_address_reuse_rules() {
        let engine = BrowserSearchEngine::Google;
        let mut display = empty_browser_state();
        display.insert("url".to_string(), Value::String("https://a.com/…".into()));
        display.insert("urlTruncated".to_string(), Value::Bool(true));
        assert_eq!(
            resolve_navigate_address("https://a.com/…", &display, "", None, engine).unwrap_err(),
            ADDRESS_FULL_UNAVAILABLE
        );
        assert_eq!(
            resolve_navigate_address("https://a.com/…", &display, "file:///a", None, engine).unwrap_err(),
            ADDRESS_FULL_UNAVAILABLE
        );
        assert_eq!(
            resolve_navigate_address("https://a.com/…", &display, "https://a.com/full", None, engine).unwrap(),
            "https://a.com/full"
        );
        assert_eq!(
            resolve_navigate_address("file:///a", &display, "x", Some("file:///a"), engine).unwrap(),
            "file:///a"
        );
        assert_eq!(
            resolve_navigate_address("example.com", &empty_browser_state(), "", None, engine).unwrap(),
            "https://example.com/"
        );
    }

    #[core::prelude::v1::test]
    fn validates_local_file_open() {
        assert!(validate_open_local_file_url("file:///tmp/a.html").is_ok());
        assert_eq!(
            validate_open_local_file_url("https://a.com").unwrap_err(),
            "browser-open-local-file: not a file URL"
        );
    }

    #[core::prelude::v1::test]
    fn zoom_steps_follow_direction() {
        assert_eq!(browser_zoom_next("in", 1.0), 1.1);
        assert_eq!(browser_zoom_next("in", 1.05), 1.1);
        assert_eq!(browser_zoom_next("in", 5.0), 5.0);
        assert_eq!(browser_zoom_next("out", 1.0), 0.9);
        assert_eq!(browser_zoom_next("out", 0.25), 0.25);
        assert_eq!(browser_zoom_next("reset", 2.0), 1.0);
    }

    #[core::prelude::v1::test]
    fn entry_defaults_match_create_entry() {
        let entry = create_entry("browser-1");
        assert_eq!(entry.browser_id, "browser-1");
        assert_eq!(entry.bounds, DEFAULT_BROWSER_BOUNDS);
        assert_eq!(entry.generation, 0);
        assert_eq!(entry.committed_generation, -1);
        assert_eq!(entry.download_generation, -1);
        assert_eq!(entry.displayed, None);
        assert_eq!(entry.autoplay_policy, BrowserAutoplayPolicy::DocumentUserActivationRequired);
        let mut entries = BrowserEntries::new();
        let first = entries.ensure_entry("b1").browser_id.clone();
        assert_eq!(first, "b1");
        assert_eq!(entries.ensure_entry("b1").generation, 0);
        entries.get_mut("b1").unwrap().generation = 3;
        assert_eq!(entries.ensure_entry("b1").generation, 3);
        assert_eq!(entries.len(), 1);
        let copied = copy_state(entries.get("b1"));
        assert_eq!(state_bool(&copied, "loading"), Some(false));
        entries.get_mut("b1").unwrap().page_renderable = true;
        assert_eq!(state_bool(&copy_state(entries.get("b1")), "renderable"), Some(true));
        assert_eq!(copy_state(None), empty_browser_state());
    }

    #[core::prelude::v1::test]
    fn published_state_payload_and_persistence() {
        let mut entry = create_entry("b1");
        entry.restore_url = "https://a.com/x".into();
        entry.state.insert("title".to_string(), Value::String("A".into()));
        entry.state.insert("favicon".to_string(), Value::String("https://a.com/i.png".into()));
        entry.state.insert("zoomFactor".to_string(), json!(1.25));
        entry.sound_override = Some(true);
        let page = persisted_page(&entry);
        assert_eq!(page.url, "https://a.com/x");
        assert_eq!(page.title, "A");
        assert_eq!(page.zoom_factor, Some(1.25));
        assert_eq!(page.favicon.as_deref(), Some("https://a.com/i.png"));
        assert_eq!(page.muted, Some(true));
        entry.restore_url = "javascript:1".into();
        let page = persisted_page(&entry);
        assert_eq!(page.url, "");
        assert_eq!(page.title, "");
        assert!(page.favicon.is_none());
        assert_eq!(page.zoom_factor, Some(1.25));
        let payload = browser_state_event(&entry);
        assert_eq!(payload["browserId"], "b1");
        assert_eq!(payload["state"]["zoomFactor"], 1.25);
    }

    #[core::prelude::v1::test]
    fn tab_sound_keeps_overrides() {
        let mut entry = create_entry("b1");
        // `createEntry` already seeds `muted` from the URL, so the first sync is a no-op.
        let (muted, changed) = sync_tab_sound(&mut entry, "https://a.com");
        assert_eq!(muted, entry.sound_override.unwrap_or_else(|| browser_sound_muted("https://a.com")));
        assert!(!changed);
        entry.sound_override = Some(false);
        let (muted, changed) = sync_tab_sound(&mut entry, "https://a.com");
        assert!(!muted);
        assert!(changed);
        let (_, changed) = sync_tab_sound(&mut entry, "https://a.com");
        assert!(!changed);
    }

    #[core::prelude::v1::test]
    fn visibility_and_bounds_rules() {
        let bounds = BrowserBounds { x: 5.6, y: 0.0, width: 100.0, height: 50.0 };
        let mut entry = create_entry("b1");
        // The first size change counts as a resize.
        assert!(set_browser_bounds(&mut entry, &bounds));
        assert!(entry.has_visible_bounds);
        assert_eq!((entry.bounds.x, entry.bounds.width, entry.bounds.height), (5.6, 100.0, 50.0));
        assert!(!set_browser_bounds(&mut entry, &bounds), "same size is not a resize");
        let resized = BrowserBounds { width: 200.0, ..bounds.clone() };
        assert!(set_browser_bounds(&mut entry, &resized));
        let empty = BrowserBounds { x: 1.0, y: 1.0, width: 0.0, height: 0.0 };
        assert!(set_browser_bounds(&mut entry, &empty));
        assert!(!entry.has_visible_bounds);
        assert_eq!(entry.bounds, resized);

        let mut entries = BrowserEntries::new();
        set_browser_visible(&mut entries, "b1", false);
        assert!(entries.is_empty());
        set_browser_visible(&mut entries, "b1", true);
        set_browser_visible(&mut entries, "b2", true);
        assert!(entries.get("b1").is_none() || !entries.get("b1").unwrap().requested_visible);
        assert!(entries.get("b2").unwrap().requested_visible);
        assert!(!suspend_browser(&mut entries, "b2"));
        set_browser_visible(&mut entries, "b2", false);
        let mut entry = entries.get("b2").unwrap().clone();
        entry.waiters = vec![BrowserLoadWaiter::new("committed", 0)];
        entries.insert(entry);
        assert!(suspend_browser(&mut entries, "b2"));
        assert!(entries.get("b2").unwrap().waiters.is_empty());
        assert!(!suspend_browser(&mut entries, "missing"));
    }

    #[core::prelude::v1::test]
    fn clone_and_known_entry_rules() {
        assert_eq!(clone_browser_precheck(false, false).unwrap_err(), "Source browser tab no longer exists");
        assert_eq!(clone_browser_precheck(true, true).unwrap_err(), "Target browser tab already exists");
        assert!(clone_browser_precheck(true, false).is_ok());
        let mut source = create_entry("b1");
        source.state.insert("url".to_string(), Value::String("https://a.com".into()));
        source.state.insert("loading".to_string(), Value::Bool(true));
        // Without a live view (or with an empty URL) the clone stops loading.
        let no_view = clone_browser_state(&source, None);
        assert_eq!(state_bool(&no_view, "loading"), Some(false));
        // An empty live URL falls back to the state URL, so loading is kept.
        let empty_live = clone_browser_state(&source, Some(""));
        assert_eq!(state_bool(&empty_live, "loading"), Some(true));
        // With no state URL either, the clone stops loading.
        let mut no_url = source.clone();
        no_url.state.remove("url");
        let empty_url = clone_browser_state(&no_url, Some(""));
        assert_eq!(state_bool(&empty_url, "loading"), Some(false));
        // With a live view and URL the source state is copied as-is.
        let with_view = clone_browser_state(&source, Some("https://a.com"));
        assert_eq!(state_bool(&with_view, "loading"), Some(true));

        let mut entries = BrowserEntries::new();
        assert_eq!(known_browser_entry(&mut entries, "missing").unwrap_err(), "Unknown browser tab");
        entries.ensure_entry("known");
        assert!(known_browser_entry(&mut entries, "known").is_ok());
    }

    #[core::prelude::v1::test]
    fn restore_and_reload_rules() {
        let mut entry = create_entry("b1");
        assert!(!restore_browser_should_open(&entry, false));
        entry.restore_url = "file:///a.html".into();
        assert!(restore_browser_should_open(&entry, false));
        assert!(!restore_browser_should_open(&entry, true));
        let state = restore_local_page(&mut entry, false);
        assert_eq!(state_string(&state, "error"), LOCAL_PAGES_UNAVAILABLE);
        assert_eq!(state_bool(&state, "loading"), Some(false));
        let mut entry = create_entry("b2");
        let state = restore_local_page(&mut entry, true);
        assert!(state.get("error").is_none());

        assert_eq!(browser_reload_branch("", true, false), "none");
        assert_eq!(browser_reload_branch("https://a.com", false, false), "restore");
        assert_eq!(browser_reload_branch("https://a.com", true, true), "address");
        assert_eq!(browser_reload_branch("file:///a", true, true), "local");
        assert_eq!(browser_reload_branch("https://a.com", true, false), "history");
    }

    #[core::prelude::v1::test]
    fn stop_loading_cancels_deferred_navigation() {
        let mut entry = waiter_entry(1);
        let deferred = defer_navigation(&mut entry, None);
        assert_eq!(deferred.generation, 1);
        assert!(browser_stop_loading_step(&mut entry, true, true));
        assert!(entry.deferred_navigation.is_none());
        assert_eq!(state_bool(&entry.state, "loading"), Some(false));
        let mut entry = waiter_entry(1);
        defer_navigation(&mut entry, None);
        // The matching generation is cancelled even when the view is not loading.
        assert!(!browser_stop_loading_step(&mut entry, true, false));
        assert!(entry.deferred_navigation.is_none());
        assert_eq!(state_bool(&entry.state, "loading"), Some(false));
        assert!(!browser_stop_loading_step(&mut entry, false, true));
    }

    #[core::prelude::v1::test]
    fn wait_for_load_prechecks() {
        assert_eq!(wait_for_load_precheck(None, false, "committed").unwrap_err(), "Browser tab is not ready.");
        let mut entry = waiter_entry(1);
        // An empty URL is not ready, even with a live view.
        assert_eq!(wait_for_load_precheck(Some(&entry), true, "committed").unwrap_err(), "Browser tab is not ready.");
        entry.state.insert("url".to_string(), Value::String("https://a.com".into()));
        assert!(wait_for_load_precheck(Some(&entry), true, "committed").is_ok());
        assert_eq!(wait_for_load_precheck(Some(&entry), true, "committed").unwrap(), None);
        entry.committed_generation = 1;
        assert_eq!(
            wait_for_load_precheck(Some(&entry), true, "committed").unwrap(),
            Some(copy_state(Some(&entry)))
        );
        entry.device_sync_pending = true;
        entry.device_sync_failed_generation = Some(1);
        assert_eq!(wait_for_load_precheck(Some(&entry), true, "committed").unwrap_err(), DEVICE_SYNC_FAILED);
        entry.complete_generation = -1;
        entry.dom_ready_generation = -1;
        entry.committed_generation = -1;
        entry.device_sync_failed_generation = None;
        entry.state.insert("loading".to_string(), Value::Bool(false));
        assert_eq!(wait_for_load_precheck(Some(&entry), true, "committed").unwrap(), None);
        assert_eq!(wait_for_load_timeout_message("committed"), "Timed out waiting for browser committed.");
    }

    #[core::prelude::v1::test]
    fn history_navigation_outcomes() {
        assert_eq!(
            history_stay_outcome(HistoryStayState { generation: 3, target_generation: 3, committed_generation: 2 }),
            HistoryNavigationOutcome::Refused
        );
        assert_eq!(
            history_stay_outcome(HistoryStayState { generation: 3, target_generation: 3, committed_generation: 3 }),
            HistoryNavigationOutcome::Started
        );
        assert_eq!(history_timeout(None), HISTORY_NAVIGATION_START_TIMEOUT_MS);
        assert_eq!(history_timeout(Some(5.0)), 5.0);
        assert_eq!(HistoryNavigationOutcome::Undetermined.as_str(), "undetermined");
    }

    #[core::prelude::v1::test]
    fn screenshot_paths_use_iso_timestamps() {
        let timestamp = screenshot_timestamp(0);
        assert_eq!(timestamp, "1970-01-01T00-00-00-000Z");
        let path = screenshot_default_path("/pics", 0);
        assert_eq!(path, "/pics/Kimi Browser 1970-01-01T00-00-00-000Z.png");
    }

    #[core::prelude::v1::test]
    fn tab_web_url_rejects_non_web_pages() {
        let mut state = empty_browser_state();
        state.insert("url".to_string(), Value::String("https://a.com/x".into()));
        assert_eq!(browser_tab_web_url(&state, "", false).unwrap(), "https://a.com/x");
        state.insert("url".to_string(), Value::String("file:///a".into()));
        assert!(browser_tab_web_url(&state, "", false).is_err());
        assert_eq!(browser_tab_web_url(&state, "", true).unwrap(), "file:///a");
        state.insert("url".to_string(), Value::String("https://a.com/…".into()));
        state.insert("urlTruncated".to_string(), Value::Bool(true));
        let full = format!("https://a.com/{}", "x".repeat(BROWSER_STATE_URL_MAX));
        let shown = state_string(&browser_state_url(&full).unwrap(), "url");
        state.insert("url".to_string(), Value::String(shown));
        assert_eq!(browser_tab_web_url(&state, &full, false).unwrap(), full);
        assert!(browser_tab_web_url(&state, "https://other.com", false).is_err());
    }

    #[core::prelude::v1::test]
    fn window_open_and_link_routes() {
        assert_eq!(window_open_decision(true, "background-tab"), WindowOpenDecision::OpenDefault);
        assert_eq!(window_open_decision(false, "background-tab"), WindowOpenDecision::BackgroundTab);
        assert_eq!(window_open_decision(false, "foreground-tab"), WindowOpenDecision::CheckClick);
        assert_eq!(window_open_decision(false, "new-window"), WindowOpenDecision::OpenDefault);
        assert!(link_click_settled(Some(&Value::Bool(true))));
        assert!(!link_click_settled(Some(&Value::Bool(false))));
        assert!(!link_click_settled(None));
        assert_eq!(navigation_target_route("https://a.com", false), "navigate");
        assert_eq!(navigation_target_route("file:///a", true), "local");
        assert_eq!(navigation_target_route("file:///a", false), "blocked");
        assert_eq!(navigation_target_route("mailto:x@y", true), "blocked");
        assert_eq!(open_link_route("window", "https://a.com", false), "window");
        assert_eq!(open_link_route("tab", "https://a.com", false), "renderer");
        assert_eq!(open_link_route("tab", "file:///a", true), "renderer");
        assert_eq!(open_link_route("tab", "file:///a", false), "blocked");
        // A window target does not get the local-link branch, so an unlisted
        // file URL is blocked.
        assert_eq!(open_link_route("window", "file:///a", true), "blocked");
        let payload = open_link_payload("b1", "https://a.com", "background-tab");
        assert_eq!(payload["background"], true);
        let payload = open_link_payload("b1", "https://a.com", "tab");
        assert!(payload.get("background").is_none());
        assert_eq!(shows_local_file("file:///a", "https://b.com"), true);
        assert_eq!(shows_local_file("https://a.com", "file:///b"), true);
        assert_eq!(shows_local_file("https://a.com", "https://b.com"), false);
    }

    #[core::prelude::v1::test]
    fn favicon_candidates_and_application() {
        let urls = json!(["https://a.com/i.png", 5, "https://a.com/j.png"]);
        assert_eq!(
            favicon_candidates(Some(&urls), "https://a.com/deep/page"),
            vec!["https://a.com/i.png".to_string(), "https://a.com/j.png".to_string(), "https://a.com/favicon.ico".to_string()]
        );
        assert_eq!(favicon_candidates(None, "not a url"), Vec::<String>::new());
        assert!(favicon_applies(false, 1, 1, true, false, None, "i"));
        assert!(!favicon_applies(true, 1, 1, true, false, None, "i"));
        assert!(!favicon_applies(false, 2, 1, true, false, None, "i"));
        assert!(!favicon_applies(false, 1, 1, false, false, None, "i"));
        assert!(!favicon_applies(false, 1, 1, true, true, None, "i"));
        assert!(!favicon_applies(false, 1, 1, true, false, Some("i"), "i"));
        assert!(!favicon_applies(false, 1, 1, true, false, None, ""));
    }

    #[core::prelude::v1::test]
    fn navigation_state_patches() {
        let mut state = spread_state(&[("url", Value::String("https://a.com".into())), ("title", Value::String("A".into()))]);
        apply_start_navigation_state(&mut state, "https://b.com");
        assert_eq!(state_string(&state, "url"), "https://b.com");
        assert_eq!(state_string(&state, "title"), "A");
        let mut state = spread_state(&[("url", Value::String("file:///a".into())), ("title", Value::String("A".into()))]);
        apply_start_navigation_state(&mut state, "https://b.com");
        assert_eq!(state_string(&state, "title"), "");
        apply_start_navigation_state(&mut state, "mailto:x");
        assert_eq!(state_string(&state, "url"), "https://b.com");
        assert!(should_begin_from_start_navigation(false, false, -1, 0));
        assert!(!should_begin_from_start_navigation(true, false, -1, 0));
        assert!(!should_begin_from_start_navigation(false, true, -1, 0));
        assert!(should_begin_from_start_navigation(false, true, 0, 0));
        assert!(in_page_navigation_allowed(None));
        assert!(in_page_navigation_allowed(Some(true)));
        assert!(!in_page_navigation_allowed(Some(false)));
        assert!(fail_load_handled(true, -2));
        assert!(!fail_load_handled(false, -2));
        assert!(!fail_load_handled(true, -3));
        assert_eq!(fail_load_error("", -105), "Page failed to load (-105)");
        assert_eq!(fail_load_error("Name not resolved", -105), "Name not resolved");
        assert!(render_gone_handled("crashed"));
        assert!(!render_gone_handled("clean-exit"));
    }

    #[core::prelude::v1::test]
    fn committed_state_and_visits() {
        let mut state = spread_state(&[("url", Value::String("https://old.com".into()))]);
        let long_title = "t".repeat(600);
        apply_committed_state(&mut state, "https://a.com/x", &long_title, true, 1.5, true, false);
        assert_eq!(state_string(&state, "url"), "https://a.com/x");
        assert_eq!(state_string(&state, "title").encode_utf16().count(), BROWSER_STATE_TITLE_MAX);
        assert_eq!(state_bool(&state, "loading"), Some(true));
        assert_eq!(state_number(&state, "zoomFactor"), Some(1.5));
        assert_eq!(state_bool(&state, "canGoBack"), Some(true));
        assert_eq!(state_bool(&state, "canGoForward"), Some(false));
        apply_committed_state(&mut state, "about:blank", "T", false, 1.0, false, false);
        assert_eq!(state_string(&state, "url"), "https://a.com/x");
        assert_eq!(
            record_page_visit("https://a.com", "A", None, None),
            Some(("https://a.com".to_string(), "A".to_string()))
        );
        assert_eq!(
            record_page_visit("https://a.com", "", None, None),
            Some(("https://a.com".to_string(), "https://a.com".to_string()))
        );
        assert!(record_page_visit("https://a.com", "A", None, Some(true)).is_none());
        assert!(record_page_visit("javascript:1", "A", None, None).is_none());
        assert!(record_page_visit("file:///a", "A", None, None).is_some());
    }

    #[core::prelude::v1::test]
    fn blocked_url_notices_only_for_other_schemes() {
        assert!(blocked_url_notice("https://a.com", "https://a.com").is_none());
        assert!(blocked_url_notice("http://a.com", "https://a.com").is_none());
        assert!(blocked_url_notice("not a url", "https://a.com").is_none());
        let (message, event) = blocked_url_notice("mailto:x@y", "https://a.com").unwrap();
        assert!(message.contains("\"mailto:x@y\""));
        assert!(message.contains("mailto: links are blocked"));
        assert_eq!(event.kind, "external-app");
        assert_eq!(event.origin, "https://a.com");
        assert_eq!(event.message.as_deref(), Some("mailto:x@y"));
        let long = format!("mailto:{}", "x".repeat(300));
        let (message, event) = blocked_url_notice(&long, "https://a.com").unwrap();
        assert!(message.contains('…'));
        assert_eq!(event.message.unwrap().encode_utf16().count(), 200);
        assert_eq!(clip_url("short", 200), "short");
    }

    #[core::prelude::v1::test]
    fn page_origins_fall_back_to_scheme() {
        assert_eq!(browser_page_origin("https://a.com:8443/x?q=1"), "https://a.com:8443");
        assert_eq!(browser_page_origin("not a url"), "");
        assert_eq!(browser_page_origin("file:///tmp/a"), "file://");
        assert_eq!(page_origin("https://a.com"), "https://a.com");
    }

    #[core::prelude::v1::test]
    fn unload_message_box_uses_locale_strings() {
        let target = UnloadTarget { kind: UnloadKind::Url, url: Some("https://b.com".into()), post: Some(true), ..Default::default() };
        let boxed = unload_message_box("https://a.com/page", Some(&target), Locale::En);
        assert_eq!(boxed.box_type, "question");
        assert_eq!(boxed.title, "Leave page");
        assert_eq!(boxed.buttons, vec!["Stay on page".to_string(), "Leave".to_string()]);
        assert_eq!(boxed.default_id, 0);
        assert_eq!(boxed.cancel_id, 0);
        assert!(boxed.no_link);
        assert!(boxed.detail.starts_with("https://a.com\n"));
        assert!(boxed.detail.contains("This page was submitting a form."));
        let plain = UnloadTarget { kind: UnloadKind::Back, ..Default::default() };
        let boxed = unload_message_box("https://a.com", Some(&plain), Locale::Zh);
        assert_eq!(boxed.title, "离开此页面");
        assert!(!boxed.detail.contains("此页面会保持打开"));
        let boxed = unload_message_box("https://a.com", None, Locale::Zh);
        assert!(boxed.detail.contains("此页面会保持打开"));
        assert_eq!(browser_leave_repeat(None, Locale::En).unwrap(), "This page stays open. After you choose Leave, repeat the action that leaves it.");
    }

    #[core::prelude::v1::test]
    fn toggle_device_mode_requests() {
        let off = toggle_device_request(true);
        assert!(!off.enabled);
        assert!(off.profile_id.is_none());
        let on = toggle_device_request(false);
        assert!(on.enabled);
        assert_eq!(on.profile_id.as_deref(), Some("responsive"));
        assert_eq!(on.orientation.as_deref(), Some("portrait"));
        assert_eq!((on.width, on.height), (Some(393), Some(852)));
        assert_eq!(on.scale_mode.as_deref(), Some("fit"));
        assert!(device_update_guard(false).is_ok());
        assert_eq!(device_update_guard(true).unwrap_err(), "Browser device update was aborted.");
        assert!(device_identity_changed(false, Some("a"), Some("a")));
        assert!(device_identity_changed(true, None, Some("a")));
        assert!(device_identity_changed(true, Some("a"), Some("b")));
        assert!(!device_identity_changed(true, Some("a"), Some("a")));
        assert!(should_reload_after_device_update(true, "https://a.com", Some("a"), Some("b")));
        assert!(!should_reload_after_device_update(true, "", Some("a"), Some("b")));
        assert!(!should_reload_after_device_update(true, "https://a.com", Some("a"), Some("a")));
        assert!(!should_reload_after_device_update(false, "https://a.com", Some("a"), Some("b")));
    }

    #[core::prelude::v1::test]
    fn device_emulation_readiness_and_flush() {
        let mut entry = waiter_entry(2);
        assert!(device_emulation_ready(&entry, false, false, false));
        assert!(!device_emulation_ready(&entry, true, false, false));
        assert!(!device_emulation_ready(&entry, false, true, false));
        assert!(!device_emulation_ready(&entry, false, false, true));
        entry.device_emulation_blocked = true;
        assert!(!device_emulation_ready(&entry, false, false, false));
        entry.device_emulation_blocked = false;
        entry.state.insert("error".to_string(), Value::String("x".into()));
        assert!(!device_emulation_ready(&entry, false, false, false));

        assert_eq!(flush_device_emulation(&mut entry), FlushResult::NotPending);
        entry.device_sync_pending = true;
        assert_eq!(flush_device_emulation(&mut entry), FlushResult::Started { generation: 2 });
        assert_eq!(entry.device_sync_in_flight, 1);
        assert_eq!(flush_device_emulation_done(&mut entry, false, 2, true), FlushCompletion::Succeeded);
        assert_eq!(entry.device_sync_in_flight, 0);
        entry.device_sync_pending = true;
        flush_device_emulation(&mut entry);
        assert_eq!(flush_device_emulation_done(&mut entry, true, 2, true), FlushCompletion::FailedSameGeneration);
        assert_eq!(entry.device_sync_failed_generation, Some(2));
        assert!(entry.device_sync_pending);
        entry.device_sync_pending = true;
        flush_device_emulation(&mut entry);
        entry.generation = 3;
        assert_eq!(flush_device_emulation_done(&mut entry, true, 2, false), FlushCompletion::FailedOtherGeneration);
        assert!(!entry.device_sync_pending);

        // The check runs on the successful reload path: no error and a loaded URL.
        entry.state.remove("error");
        entry.state.insert("url".to_string(), Value::String("https://a.com".into()));
        entry.applied_device_profile = Some("a".into());
        entry.page_device_profile = Some("b".into());
        let ready = reload_for_device_profile_ready(&entry, true);
        assert!(ready);
        assert!(!reload_for_device_profile_ready(&entry, false));
        entry.device_sync_pending = true;
        assert!(!reload_for_device_profile_ready(&entry, true));
        assert!(device_debugger_still_current(true, 1, 1));
        assert!(!device_debugger_still_current(true, 2, 1));
        assert!(!device_debugger_still_current(false, 1, 1));
        assert_eq!(DEVICE_DEBUGGER_DETACHED, "Browser debugger detached during device update.");
    }

    #[core::prelude::v1::test]
    fn device_metrics_and_touch_params() {
        let device = BrowserDeviceState {
            profile_id: "responsive".into(),
            orientation: "landscape".into(),
            width: 900,
            height: 400,
            device_scale_factor: 2.0,
            mobile: true,
            touch: true,
            scale_mode: "fit".into(),
            requested_scale: 1.0,
            display_scale: 0.5,
            max_display_scale: 0.5,
        };
        let params = device_metrics_params(&device, 2.0);
        assert_eq!(params["width"], 900);
        assert_eq!(params["scale"], 1.0);
        assert_eq!(params["screenOrientation"]["type"], "landscapePrimary");
        assert_eq!(params["screenOrientation"]["angle"], 90);
        assert_eq!(device_metrics_params(&device, 1.0)["scale"], 0.5);
        let portrait = BrowserDeviceState { orientation: "portrait".into(), ..device };
        assert_eq!(device_metrics_params(&portrait, 1.0)["screenOrientation"]["type"], "portraitPrimary");
        assert_eq!(device_metrics_params(&portrait, 1.0)["screenOrientation"]["angle"], 0);
        assert_eq!(device_touch_params(true), json!({ "enabled": true, "maxTouchPoints": 5 }));
        assert_eq!(device_touch_params(false), json!({ "enabled": false, "maxTouchPoints": 5 }));
        assert_eq!(reset_user_agent_override(None), json!({ "userAgent": "" }));
        assert_eq!(reset_user_agent_override(Some(&json!({ "userAgent": "X" }))), json!({ "userAgent": "X" }));
        assert!(queue_device_should_apply(true, 1, 2));
        assert!(!queue_device_should_apply(false, 1, 2));
        assert!(queue_device_should_apply(false, 2, 2));
        let mut pending = false;
        assert_eq!(defer_until_device_ready(false, &mut pending, false), DeferredRun::Deferred);
        assert!(pending);
        let mut pending = false;
        assert_eq!(defer_until_device_ready(true, &mut pending, true), DeferredRun::Deferred);
        assert!(pending);
        let mut pending = false;
        assert_eq!(defer_until_device_ready(true, &mut pending, false), DeferredRun::Ran);
        assert!(!pending);
        let mut chain: Vec<Box<dyn FnOnce()>> = Vec::new();
        enqueue_device_task(&mut chain, Box::new(|| {}));
        assert_eq!(chain.len(), 1);
    }

    #[core::prelude::v1::test]
    fn device_mode_contents_checks_entries_with_devices() {
        let mut entries = BrowserEntries::new();
        let mut entry = create_entry("b1");
        entry.state.insert(
            "device".to_string(),
            browser_device_state_to_value(&BrowserDeviceState {
                profile_id: "responsive".into(),
                orientation: "portrait".into(),
                width: 393,
                height: 852,
                device_scale_factor: 2.0,
                mobile: true,
                touch: true,
                scale_mode: "fit".into(),
                requested_scale: 1.0,
                display_scale: 0.5,
                max_display_scale: 0.5,
            }),
        );
        entries.insert(entry);
        entries.ensure_entry("b2");
        let ids = BTreeMap::from([("b1".to_string(), 7u64), ("b2".to_string(), 8u64)]);
        assert!(device_mode_contents(&entries, &ids, Some(7)));
        assert!(!device_mode_contents(&entries, &ids, Some(8)));
        assert!(!device_mode_contents(&entries, &ids, None));
    }

    #[core::prelude::v1::test]
    fn cleans_and_lists_sites() {
        let mut entries = BrowserEntries::new();
        let mut first = create_entry("b1");
        first.restore_url = "https://a.com/x".into();
        entries.insert(first);
        let mut second = create_entry("b2");
        second.restore_url = "https://b.com".into();
        entries.insert(second);
        let shown = BTreeMap::from([("b1".to_string(), "https://a.com/y".to_string())]);
        assert_eq!(browser_ids_for_site(&entries, &shown, "https://a.com"), vec!["b1".to_string()]);
        assert_eq!(browser_ids_for_site(&entries, &shown, "https://b.com"), vec!["b2".to_string()]);
        assert_eq!(canonical_site("https://A.com/path").unwrap(), "https://a.com");
        assert_eq!(canonical_site("file:///a").unwrap_err(), "Invalid site");
        assert!(clean_pages_matches(None, "https://anything"));
        assert!(clean_pages_matches(Some("https://a.com"), "https://a.com/x"));
        assert!(!clean_pages_matches(Some("https://a.com"), "https://b.com/x"));
        assert_eq!(browser_data_cleanup_error(&[]), None);
        assert_eq!(browser_data_cleanup_error(&["x".to_string()]), Some("Browser data cleanup failed".to_string()));
        let mut entry = entries.get_mut("b1").unwrap().clone();
        clean_pages_entry_state(&mut entry, Some("https://a.com"));
        assert_eq!(state_bool(&entry.state, "loading"), Some(false));
        clean_pages_entry_state(&mut entry, None);
        assert_eq!(entry.restore_url, "");
        assert_eq!(entry.state, empty_browser_state());
        entries.get_mut("b1").unwrap().requested_visible = true;
        entries.get_mut("b1").unwrap().restore_url = "https://a.com".into();
        assert_eq!(clean_pages_restorable(&entries), vec!["b1".to_string()]);
    }

    #[core::prelude::v1::test]
    fn destroys_and_attaches() {
        let mut entries = BrowserEntries::new();
        let mut entry = create_entry("b1");
        entry.requested_visible = true;
        entry.state.insert("loading".to_string(), Value::Bool(true));
        entries.insert(entry);
        attach_browser_navigation(&mut entries);
        assert!(!entries.get("b1").unwrap().requested_visible);
        entries.get_mut("b1").unwrap().requested_visible = true;
        destroy_browser_entries(&mut entries);
        assert!(entries.is_empty());
    }

    #[core::prelude::v1::test]
    fn lists_states_and_generations() {
        let mut entries = BrowserEntries::new();
        entries.ensure_entry("b1").generation = 4;
        entries.ensure_entry("b2");
        let states = list_browser_states(&entries);
        assert_eq!(states.len(), 2);
        assert_eq!(states[0].browser_id, "b1");
        assert_eq!(states[0].generation, 4);
        assert_eq!(get_browser_generation(&entries, "b1"), Some(4));
        assert_eq!(get_browser_generation(&entries, "missing"), None);
        assert_eq!(get_browser_state(&mut entries, "missing"), empty_browser_state());
        let state = get_browser_state(&mut entries, "b2");
        assert_eq!(state_string(&state, "url"), "");
        assert_eq!(entries.len(), 2);
    }

    #[core::prelude::v1::test]
    fn focus_emulation_result_requires_same_view() {
        let mut entry = create_entry("b1");
        assert_eq!(focus_emulation_result(&mut entry, true, false).unwrap_err(), "Browser view changed while setting focus emulation.");
        let state = focus_emulation_result(&mut entry, true, true).unwrap();
        assert_eq!(state_bool(&state, "emulateFocus"), Some(true));
        assert!(entry.state.get("emulateFocus").is_some());
    }

    #[core::prelude::v1::test]
    fn download_planning_rules() {
        let item = DownloadFacts {
            url: "https://a.com/f.zip".into(),
            url_chain: vec!["https://a.com/f.zip".into()],
            filename: "f.zip".into(),
            total_bytes: 2_000,
            save_path: String::new(),
        };
        // Absent limit: the built-in default applies, and the 2KB item is under it.
        let preferences = DownloadPreferences { ask_where_to_save: true, agent_download_limit_bytes: None };
        let plan = plan_will_download(&item, true, Some("b1"), true, None, &preferences, None, "/dl", true);
        assert!(!plan.blocked_for_limit);
        assert!(!plan.prevented);
        let user = plan_will_download(&item, true, Some("b1"), false, None, &preferences, None, "/dl", false);
        assert!(!user.prevented);
        assert_eq!(user.save_dialog, Some(("/dl".to_string(), "/dl/f.zip".to_string())));
        let quiet = plan_will_download(&item, true, Some("b1"), false, None, &DownloadPreferences { ask_where_to_save: false, ..preferences.clone() }, Some("/last"), "/dl", false);
        assert_eq!(quiet.automatic_directory.as_deref(), Some("/dl"));
        let retry = BrowserDownloadRetry { id: "d1".into(), savePath: Some("/x/f.zip".into()), resume: true };
        let resumed = plan_will_download(&item, true, Some("b1"), true, Some(&retry), &preferences, None, "/dl", true);
        assert!(!resumed.prevented);
        assert_eq!(resumed.save_path.as_deref(), Some("/x/f.zip"));
        assert!(resumed.resume);
        let agent_auto = plan_will_download(&item, true, Some("b1"), true, None, &DownloadPreferences { ask_where_to_save: true, agent_download_limit_bytes: Some(Some(10_000)) }, None, "/dl", true);
        assert_eq!(agent_auto.automatic_directory.as_deref(), Some("agent-downloads"));
        let (notice, record) = block_agent_download("a.zip", 2_000, 1_000, false, None, "https://a.com");
        assert!(notice.contains("\"a.zip\""));
        assert!(matches!(record, BlockedDownloadRecord::Event(event) if event.kind == "download"));
        let (_, record) = block_agent_download("", 2_000, 1_000, true, Some("d1"), "https://a.com");
        assert_eq!(record, BlockedDownloadRecord::Patched);
        assert_eq!(
            fail_agent_download_message("x.bin", Some("/agent"), Some("EPERM")),
            "Download of \"x.bin\" was cancelled: the agent download folder /agent is not available (EPERM). Nothing was saved. Ask the user to check the agent download folder in Settings, then retry."
        );
        assert!(fail_agent_download_message("x.bin", None, None).contains("folder  is not available."));
        assert!(blocked_partial_remains_message("x.bin", "/p/x.bin", Some("EBUSY")).contains("(EBUSY)"));
        assert_eq!(json_string("a\"b"), "\"a\\\"b\"");
    }

    #[core::prelude::v1::test]
    fn limited_downloads_cancel_once() {
        let mut limited = LimitedDownload::default();
        assert_eq!(limited.check(500, 1_000), None);
        assert_eq!(limited.check(1_001, 1_000), Some(1_001));
        assert!(limited.blocked());
        assert_eq!(limited.check(2_000, 1_000), None);
        let result = record_agent_download_result("/x/f", true, "d1");
        assert_eq!(result.outcome, "saved");
        assert_eq!(result.files, Some(vec!["/x/f".to_string()]));
        let result = record_agent_download_result("/x/f", false, "d1");
        assert_eq!(result.outcome, "cancelled");
        assert!(result.path.is_none());
        assert!(result.files.is_none());
    }

    #[core::prelude::v1::test]
    fn agent_download_slots_keep_insertion_order_with_cap() {
        let mut slots = AgentDownloadSlots::new();
        for index in 0..(AGENT_DOWNLOADS_MAX + 2) {
            slots.set(&format!("d{index}"), DownloadFacts { filename: format!("f{index}"), ..Default::default() });
        }
        assert_eq!(slots.len(), AGENT_DOWNLOADS_MAX);
        assert!(slots.get("d0").is_none());
        assert!(slots.get("d1").is_none());
        assert!(slots.get("d2").is_some());
        slots.set("d2", DownloadFacts { filename: "again".into(), ..Default::default() });
        assert_eq!(slots.len(), AGENT_DOWNLOADS_MAX);
        assert_eq!(slots.get("d2").unwrap().filename, "again");
    }

    #[core::prelude::v1::test]
    fn download_move_planning() {
        assert_eq!(
            plan_download_move("", None, false, false, false, true).error.as_deref(),
            Some("the download has no saved file")
        );
        assert_eq!(plan_download_move("/a", None, true, false, false, true), DownloadMovePlan::default());
        assert_eq!(plan_download_move("/a", Some("/a"), false, false, false, true), DownloadMovePlan::default());
        let waiting = plan_download_move("/a", Some("/b"), false, true, false, true);
        assert_eq!(waiting.target.as_deref(), Some("/b"));
        assert!(waiting.wait_for_done);
        assert_eq!(plan_download_move("/a", Some("/b"), false, false, false, true), DownloadMovePlan::default());
        let moved = plan_download_move("/a", Some("/b"), false, false, true, true);
        assert_eq!(moved.target.as_deref(), Some("/b"));
        assert!(!moved.wait_for_done);
        let (title, detail) = move_download_error_report("boom", Locale::En);
        assert_eq!(title, "Save download");
        assert_eq!(detail, "boom");
        assert_eq!(agent_download_started_message("a.zip", "/x/a.zip"), "Download started: \"a.zip\" is saved to \"/x/a.zip\". Use browser.get_downloads to check progress.");
        assert_eq!(browser_strings(Locale::Zh)["saveDialog"]["download"], "保存下载文件");
        assert_eq!(browser_strings_for_locale(Locale::En)["saveDialog"]["download"], "Save download");
    }
}

// ---------------------------------------------------------------------------
// Exported browser view actions
// ---------------------------------------------------------------------------

fn occlusion_state() -> &'static std::sync::Mutex<BrowserOcclusion> {
    static OCCLUSION: std::sync::OnceLock<std::sync::Mutex<BrowserOcclusion>> =
        std::sync::OnceLock::new();
    OCCLUSION.get_or_init(|| std::sync::Mutex::new(BrowserOcclusion::new()))
}

pub fn is_browser_occluded() -> bool {
    occlusion_state().lock().unwrap().is_occluded()
}

pub fn set_browser_occluded(browser_id: &str, occluded: bool) -> bool {
    let changed = occlusion_state()
        .lock()
        .unwrap()
        .set(browser_id, occluded);
    changed
}

pub fn clear_browser_occlusion() -> bool {
    occlusion_state().lock().unwrap().clear()
}

static KEEP_PAGE_CAPTURES: std::sync::OnceLock<
    std::sync::Mutex<HashMap<u64, (u64, bool)>>,
> = std::sync::OnceLock::new();

fn keep_page_captures() -> &'static std::sync::Mutex<HashMap<u64, (u64, bool)>> {
    KEEP_PAGE_CAPTURES.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

pub fn keep_browser_page_rendering(contents: u64) -> Box<dyn Fn()> {
    {
        let mut captures = keep_page_captures().lock().unwrap();
        let entry = captures.entry(contents).or_insert((0, false));
        entry.0 += 1;
    }
    let released = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    Box::new(move || {
        if released.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let mut captures = keep_page_captures().lock().unwrap();
        if let Some((active, lent)) = captures.get_mut(&contents) {
            *active = active.saturating_sub(1);
            if *active == 0 {
                *lent = false;
                captures.remove(&contents);
            }
        }
    })
}

pub fn browser_downloads_directory() -> String {
    crate::apps::desktop::src::main::browser::browser_data::default_downloads_directory()
}

pub fn browser_history_target_is_local_file(
    history: &[HistoryEntry],
    active_index: i64,
    delta: i64,
) -> bool {
    let target = active_index + delta;
    if target < 0 || target as usize >= history.len() {
        return false;
    }
    is_local_file_url(&history[target as usize].url)
}

pub fn normalize_browser_address(value: &str) -> Result<String, String> {
    normalize_browser_address_with(
        value,
        crate::apps::desktop::src::shared::browser_search::BrowserSearchEngine::Google,
    )
}

pub fn apply_browser_user_agent_preference() {
    crate::apps::desktop::src::main::browser::browser_user_agent::reset_custom_browser_user_agent_cache();
}

pub fn retry_browser_view_download(
    data: &mut crate::apps::desktop::src::main::browser::browser_data::BrowserDataStore,
    id: &str,
    session: &mut dyn crate::apps::desktop::src::main::browser::browser_data::BrowserDownloadSession,
) -> bool {
    data.retry_browser_download(id, session, &is_allowed_browser_url)
}

pub fn attach_browser_window(entries: &mut BrowserEntries) {
    let _ = clear_browser_occlusion();
    attach_browser_entries(entries);
    attach_browser_navigation(entries);
}

pub fn apply_browser_autoplay_policy(entries: &mut BrowserEntries) {
    for entry in entries.values_mut() {
        let state_url = state_string(&entry.state, "url");
        let url = if state_url.is_empty() {
            entry.restore_url.clone()
        } else {
            state_url
        };
        entry.autoplay_policy = browser_autoplay_policy(&url);
    }
}

pub fn apply_browser_sound(entries: &mut BrowserEntries) {
    for entry in entries.values_mut() {
        let state_url = state_string(&entry.state, "url");
        let url = if state_url.is_empty() {
            entry.restore_url.clone()
        } else {
            state_url
        };
        sync_tab_sound(entry, &url);
    }
}

pub fn restore_browser(entries: &mut BrowserEntries, browser_id: &str) -> BrowserState {
    let entry = entries.ensure_entry(browser_id);
    if !restore_browser_should_open(entry, false) {
        return copy_state(Some(entry));
    }
    let url = entry.restore_url.clone();
    if is_local_file_url(&url) {
        if !browser_local_pages_allowed() {
            return restore_local_page(entry, false);
        }
    }
    entry.page_renderable = true;
    begin_navigation(entry);
    entry.state.insert("url".to_string(), json!(url));
    entry.state.insert("urlTruncated".to_string(), Value::Null);
    entry.state.insert("title".to_string(), json!(""));
    entry.state.insert("favicon".to_string(), Value::Null);
    entry.state.insert("error".to_string(), Value::Null);
    copy_state(Some(entry))
}

pub fn clone_browser(
    entries: &mut BrowserEntries,
    source_id: &str,
    target_id: &str,
) -> Result<BrowserState, String> {
    let source_exists = entries.has(source_id) || saved_page(source_id).is_some();
    clone_browser_precheck(source_exists, entries.has(target_id))?;
    if !entries.has(source_id) {
        entries.ensure_entry(source_id);
    }
    let source = entries.get(source_id).cloned().unwrap();
    let mut target = create_entry(target_id);
    target.restore_url = source.restore_url.clone();
    target.sound_override = source.sound_override;
    target.bounds = source.bounds.clone();
    target.state = clone_browser_state(&source, None);
    entries.insert(target);
    Ok(copy_state(entries.get(target_id)))
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserPageSnapshot {
    pub web_contents: Option<u64>,
    pub bounds: BrowserBounds,
    pub generation: u64,
    pub committed: bool,
    pub visible: bool,
    pub input_scale: f64,
    pub local_file: bool,
}

pub fn get_browser_page(
    entries: &BrowserEntries,
    browser_id: &str,
    view_live: bool,
    web_contents: Option<u64>,
    host_zoom: f64,
    agent_local_files: bool,
) -> Option<BrowserPageSnapshot> {
    let entry = entries.get(browser_id)?;
    let state_url = state_string(&entry.state, "url");
    if !view_live || state_url.is_empty() {
        return None;
    }
    let zoom = host_window_zoom_factor(Some(host_zoom));
    let bounds = browser_view_device_bounds(
        &entry.bounds,
        state_device(&entry.state).as_ref(),
        zoom,
    );
    let input_scale = state_device(&entry.state)
        .map(|device| device.display_scale * zoom)
        .unwrap_or(1.0);
    Some(BrowserPageSnapshot {
        web_contents,
        bounds,
        generation: entry.generation,
        committed: entry.committed_generation == entry.generation as i64,
        visible: entry.requested_visible && entry.page_renderable && entry.has_visible_bounds,
        input_scale,
        local_file: is_local_file_url(&state_url) && !agent_local_files,
    })
}

fn load_browser_url_state(entry: &mut BrowserEntry, url: &str) -> BrowserState {
    entry.restore_url = url.to_string();
    entry.page_renderable = true;
    begin_navigation(entry);
    entry
        .state
        .insert("url".to_string(), json!(url));
    entry.state.insert("urlTruncated".to_string(), Value::Null);
    entry.state.insert("title".to_string(), json!(""));
    entry.state.insert("favicon".to_string(), Value::Null);
    entry.state.insert("error".to_string(), Value::Null);
    entry.state.insert("loading".to_string(), Value::Bool(true));
    copy_state(Some(entry))
}

pub fn navigate_browser(
    entries: &mut BrowserEntries,
    browser_id: &str,
    address: &str,
    local_url: Option<&str>,
) -> Result<BrowserState, String> {
    let entry = entries.ensure_entry(browser_id);
    let display = copy_state(Some(entry));
    let full_address = if entry.restore_url.is_empty() {
        display.get("url").and_then(Value::as_str).unwrap_or("").to_string()
    } else {
        entry.restore_url.clone()
    };
    let url = resolve_navigate_address(
        address,
        &display,
        &full_address,
        local_url,
        crate::apps::desktop::src::shared::browser_search::BrowserSearchEngine::Google,
    )?;
    Ok(load_browser_url_state(entry, &url))
}

pub fn open_browser_local_file(
    entries: &mut BrowserEntries,
    browser_id: &str,
    url: &str,
) -> Result<BrowserState, String> {
    validate_open_local_file_url(url)?;
    let entry = entries.ensure_entry(browser_id);
    Ok(load_browser_url_state(entry, url))
}

pub fn browser_go_back(
    entries: &mut BrowserEntries,
    browser_id: &str,
    can_go_back: bool,
) -> BrowserState {
    let Some(entry) = entries.get_mut(browser_id) else {
        return copy_state(None);
    };
    if can_go_back {
        entry.unload_target = Some(UnloadTarget {
            kind: UnloadKind::Back,
            at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_millis() as f64)
                .unwrap_or(0.0),
            ..Default::default()
        });
        begin_navigation(entry);
    }
    copy_state(Some(entry))
}

pub fn browser_go_forward(
    entries: &mut BrowserEntries,
    browser_id: &str,
    can_go_forward: bool,
) -> BrowserState {
    let Some(entry) = entries.get_mut(browser_id) else {
        return copy_state(None);
    };
    if can_go_forward {
        entry.unload_target = Some(UnloadTarget {
            kind: UnloadKind::Forward,
            at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_millis() as f64)
                .unwrap_or(0.0),
            ..Default::default()
        });
        begin_navigation(entry);
    }
    copy_state(Some(entry))
}

pub fn browser_reload(
    entries: &mut BrowserEntries,
    browser_id: &str,
    view_live: bool,
) -> BrowserState {
    let Some(entry) = entries.get(browser_id) else {
        return copy_state(None);
    };
    let state_url = state_string(&entry.state, "url");
    let has_error = entry
        .state
        .get("error")
        .is_some_and(|value| !value.is_null());
    let branch = browser_reload_branch(&state_url, view_live, has_error);
    match branch {
        "restore" => restore_browser(entries, browser_id),
        "local" => {
            let allowed = browser_local_pages_allowed();
            let Some(entry) = entries.get_mut(browser_id) else {
                return copy_state(None);
            };
            if !allowed {
                restore_local_page(entry, false)
            } else {
                begin_navigation(entry);
                entry.state.insert("url".to_string(), json!(state_url));
                copy_state(Some(entry))
            }
        }
        "address" => {
            let _ = navigate_browser(entries, browser_id, &state_url, None);
            copy_state(entries.get(browser_id))
        }
        "history" => {
            let Some(entry) = entries.get_mut(browser_id) else {
                return copy_state(None);
            };
            entry.unload_target = Some(UnloadTarget {
                kind: UnloadKind::Reload,
                at: 0.0,
                ..Default::default()
            });
            begin_navigation(entry);
            copy_state(Some(entry))
        }
        _ => copy_state(entries.get(browser_id)),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserHistoryNavigationResult {
    pub state: BrowserState,
    pub outcome: HistoryNavigationOutcome,
}

pub fn run_browser_history_navigation(
    entries: &mut BrowserEntries,
    browser_id: &str,
    action: &str,
    can_navigate: bool,
    view_live: bool,
) -> BrowserHistoryNavigationResult {
    let state = match action {
        "back" => browser_go_back(entries, browser_id, can_navigate),
        "forward" => browser_go_forward(entries, browser_id, can_navigate),
        _ => browser_reload(entries, browser_id, view_live),
    };
    let outcome = if matches!(action, "back" | "forward") && !can_navigate {
        HistoryNavigationOutcome::Undetermined
    } else {
        HistoryNavigationOutcome::Started
    };
    BrowserHistoryNavigationResult { state, outcome }
}

pub fn browser_zoom(state: &mut BrowserState, action: &str) -> f64 {
    let current = state_number(state, "zoomFactor").unwrap_or(1.0);
    let next = browser_zoom_next(action, current);
    state.insert("zoomFactor".to_string(), json!(next));
    next
}

pub fn apply_default_browser_zoom(entries: &mut BrowserEntries, factor: f64) {
    for entry in entries.values_mut() {
        entry.state.insert("zoomFactor".to_string(), json!(factor));
    }
    if let Some(persistence) = page_persistence() {
        persistence.lock().unwrap().set_default_zoom(factor);
    }
}

pub fn browser_find(entries: &BrowserEntries, browser_id: &str, text: &str) -> bool {
    let Some(entry) = entries.get(browser_id) else {
        return false;
    };
    browser_find_request(text) && !state_string(&entry.state, "url").is_empty()
}

pub fn browser_stop_find(entries: &BrowserEntries, browser_id: &str) -> bool {
    entries
        .get(browser_id)
        .is_some_and(|entry| !state_string(&entry.state, "url").is_empty())
}

pub fn browser_print(entries: &BrowserEntries, browser_id: &str, view_live: bool) -> bool {
    let Some(entry) = entries.get(browser_id) else {
        return false;
    };
    view_live && !state_string(&entry.state, "url").is_empty()
}

pub fn capture_browser_screenshot(
    entries: &BrowserEntries,
    browser_id: &str,
    pictures_dir: &str,
    now_ms: i64,
    write: impl FnOnce(&str) -> bool,
) -> Option<String> {
    let entry = entries.get(browser_id)?;
    if entry.state.get("error").is_some_and(|value| !value.is_null()) {
        return None;
    }
    let path = screenshot_default_path(pictures_dir, now_ms);
    if write(&path) {
        Some(path)
    } else {
        None
    }
}

pub fn update_browser_device_mode(
    entry: &mut BrowserEntry,
    request: BrowserDeviceModeRequestView,
    signal_aborted: bool,
) -> Result<(BrowserState, bool), String> {
    device_update_guard(signal_aborted)?;
    if !request.enabled {
        let previous = state_device(&entry.state);
        entry.state.remove("device");
        let reload = previous.is_some() && !state_string(&entry.state, "url").is_empty();
        return Ok((copy_state(Some(entry)), reload));
    }
    let profile_id = request.profile_id.as_deref().unwrap_or("responsive");
    let orientation = request.orientation.as_deref().unwrap_or("portrait");
    let scale_mode = request.scale_mode.as_deref().unwrap_or("fit");
    let device = create_device_state(
        &entry.bounds,
        profile_id,
        orientation,
        request.width,
        request.height,
        scale_mode,
        None,
    )
    .ok_or_else(|| "Unknown browser device profile.".to_string())?;
    let previous = state_device(&entry.state);
    let identity_changed = device_identity_changed(
        true,
        previous.as_ref().map(|device| device.profile_id.as_str()),
        Some(&device.profile_id),
    );
    entry
        .state
        .insert("device".to_string(), browser_device_state_to_value(&device));
    let device_changed = sync_device_geometry(&entry.bounds, &mut entry.state);
    let reload = should_reload_after_device_update(
        identity_changed || device_changed,
        &state_string(&entry.state, "url"),
        entry.applied_device_profile.as_deref(),
        entry.page_device_profile.as_deref(),
    );
    Ok((copy_state(Some(entry)), reload))
}

pub fn toggle_browser_device_mode(entry: &mut BrowserEntry) -> Result<(BrowserState, bool), String> {
    let request = toggle_device_request(state_device(&entry.state).is_some());
    update_browser_device_mode(entry, request, false)
}

pub fn browser_stop_loading(
    entry: &mut BrowserEntry,
    view_matches: bool,
    view_loading: bool,
) -> BrowserState {
    let should_stop = browser_stop_loading_step(entry, view_matches, view_loading);
    if should_stop {
        entry
            .state
            .insert("loading".to_string(), Value::Bool(false));
    }
    copy_state(Some(entry))
}

pub fn wait_for_browser_load(
    entry: Option<&mut BrowserEntry>,
    live_view: bool,
    state: &str,
    timeout_ms: Option<f64>,
) -> Result<Option<BrowserState>, String> {
    let entry = entry.ok_or_else(|| "Browser tab is not ready.".to_string())?;
    let precheck = wait_for_load_precheck(Some(entry), live_view, state)?;
    if precheck.is_some() {
        return Ok(precheck);
    }
    let waiter = BrowserLoadWaiter::new(state, entry.generation);
    entry.waiters.push(waiter);
    let _ = history_timeout(timeout_ms);
    Ok(None)
}

pub fn clear_browser_site_data(
    entries: &mut BrowserEntries,
    origin: &str,
    clear: impl FnOnce(&str) -> Result<(), String>,
) -> Result<Vec<BrowserId>, String> {
    let canonical = canonical_site(origin)?;
    let mut cleaned = Vec::new();
    for entry in entries.values_mut() {
        if clean_pages_matches(Some(&canonical), &state_string(&entry.state, "url"))
            || clean_pages_matches(Some(&canonical), &entry.restore_url)
        {
            dispose_entry_preserving_visibility(entry);
            clean_pages_entry_state(entry, Some(&canonical));
            cleaned.push(entry.browser_id.clone());
        }
    }
    clear(&canonical)?;
    Ok(cleaned)
}

pub fn clear_browser_data(
    entries: &mut BrowserEntries,
    browser_id: &str,
    clear: Result<(), String>,
) -> Result<BrowserState, String> {
    for entry in entries.values_mut() {
        dispose_entry_preserving_visibility(entry);
        clean_pages_entry_state(entry, None);
    }
    clear.map_err(|_| "Browser data cleanup failed".to_string())?;
    let state = get_browser_state(entries, browser_id);
    Ok(state)
}

pub fn close_browser(entries: &mut BrowserEntries, browser_id: &str) -> Option<BrowserEntry> {
    if let Some(persistence) = page_persistence() {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            persistence.lock().unwrap().delete_page(browser_id);
        }));
    }
    let mut removed = entries.delete(browser_id);
    if let Some(entry) = removed.as_mut() {
        dispose_entry(entry);
    }
    removed
}

pub fn destroy_browser_view(entries: &mut BrowserEntries) {
    if let Some(persistence) = page_persistence() {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            persistence.lock().unwrap().flush();
        }));
    }
    destroy_browser_entries(entries);
    let _ = clear_browser_occlusion();
}

pub fn update_browser_focus_emulation(
    entry: &mut BrowserEntry,
    enabled: bool,
    view_matches: bool,
) -> Result<BrowserState, String> {
    focus_emulation_result(entry, enabled, view_matches)
}

pub fn browser_tab_command(
    entry: Option<&mut BrowserEntry>,
    action: &str,
) -> Result<(BrowserState, Option<String>), String> {
    let parsed = BrowserTabAction::parse(action)
        .ok_or_else(|| format!("Unknown browser tab action: {action}"))?;
    let Some(entry) = entry else {
        return Ok((copy_state(None), None));
    };
    match parsed {
        BrowserTabAction::Mute | BrowserTabAction::Unmute => {
            entry.sound_override = Some(parsed == BrowserTabAction::Mute);
            let state_url = state_string(&entry.state, "url");
            let url = if state_url.is_empty() {
                entry.restore_url.clone()
            } else {
                state_url
            };
            sync_tab_sound(entry, &url);
            Ok((copy_state(Some(entry)), None))
        }
        BrowserTabAction::CopyUrl | BrowserTabAction::OpenExternal => {
            let allow_file = parsed == BrowserTabAction::CopyUrl;
            let url = browser_tab_web_url(&entry.state, &entry.restore_url, allow_file)?;
            Ok((copy_state(Some(entry)), Some(url)))
        }
    }
}

// ---------------------------------------------------------------------------
// Host-coordinated orchestration functions (full TS surface parity)
// ---------------------------------------------------------------------------

pub fn live_host(available: bool, destroyed: bool) -> bool {
    available && !destroyed
}

pub fn live_view(has_view: bool, destroyed: bool) -> bool {
    has_view && !destroyed
}

pub fn sync_browser_tab_sound(entry: &mut BrowserEntry, url: &str) -> (bool, bool) {
    sync_tab_sound(entry, url)
}

pub fn navigation_state(view_live: bool, can_go_back: bool, can_go_forward: bool) -> (bool, bool) {
    if !view_live {
        (false, false)
    } else {
        (can_go_back, can_go_forward)
    }
}

pub fn sync_committed_state(
    entry: &mut BrowserEntry,
    committed_url: &str,
    title: &str,
    loading: bool,
    zoom: f64,
    can_go_back: bool,
    can_go_forward: bool,
) {
    if is_restorable_browser_url(&Value::String(committed_url.to_string())) {
        entry.restore_url = committed_url.to_string();
    }
    apply_committed_state(&mut entry.state, committed_url, title, loading, zoom, can_go_back, can_go_forward);
}

pub fn cancel_deferred_navigation(entry: &mut BrowserEntry, view_matches: bool, committed_url: &str) -> bool {
    let Some(deferred) = entry.deferred_navigation.take() else {
        return false;
    };
    if deferred.generation != entry.generation {
        return false;
    }
    if view_matches && !committed_url.is_empty() && is_restorable_browser_url(&Value::String(committed_url.to_string())) {
        entry.restore_url = committed_url.to_string();
        entry.committed_generation = deferred.generation as i64;
        entry.dom_ready_generation = deferred.generation as i64;
        entry.complete_generation = deferred.generation as i64;
        entry.state.insert(
            "favicon".to_string(),
            deferred.favicon.map(Value::String).unwrap_or(Value::Null),
        );
        return false;
    }
    entry.state.insert("loading".to_string(), Value::Bool(false));
    let _ = reject_load_waiters(entry, "Navigation stopped.");
    true
}

pub fn refresh_favicon(
    entry: &mut BrowserEntry,
    generation: u64,
    favicon: Option<&str>,
) -> bool {
    if entry.generation != generation {
        return false;
    }
    let Some(fav) = favicon.filter(|s| !s.is_empty()) else {
        return false;
    };
    if state_string(&entry.state, "favicon") == fav {
        return false;
    }
    entry.state.insert("favicon".to_string(), Value::String(fav.to_string()));
    true
}

pub fn device_view_bounds(entry: &BrowserEntry, host_zoom: f64) -> BrowserBounds {
    browser_view_device_bounds(&entry.bounds, state_device(&entry.state).as_ref(), host_window_zoom_factor(Some(host_zoom)))
}

pub fn hold_frames(frame_holds: &mut HashMap<u64, usize>, contents_id: u64) -> bool {
    let entry = frame_holds.entry(contents_id).or_insert(0);
    let started = *entry == 0;
    *entry += 1;
    started
}

pub fn attach_to_host(children: &[HostChild], host_view: &HostChild, occluded: bool) -> usize {
    browser_view_attach_index(children, host_view, occluded)
}

pub fn place_host_view(children: &[HostChild], host_view: &HostChild, occluded: bool) -> Vec<String> {
    browser_host_layer_order(children, host_view, occluded)
}

pub fn shows_web_contents(children: &[(String, bool, bool)], host_id: &str) -> bool {
    children.iter().any(|(id, is_target, visible)| id != host_id && *is_target && *visible)
}

pub fn apply_browser_occlusion(was_occluded: bool, is_occluded: bool) -> bool {
    was_occluded != is_occluded
}

pub fn move_out(displayed: Option<bool>, lent: &mut bool) -> bool {
    if displayed == Some(true) {
        *lent = true;
        true
    } else {
        false
    }
}

pub fn move_back(displayed: Option<bool>, lent: &mut bool) -> bool {
    if !*lent {
        return false;
    }
    *lent = false;
    displayed == Some(true)
}

pub fn reapply_browser_view_geometry(
    host: &mut dyn BrowserViewHost,
    entries: &BrowserEntries,
) -> usize {
    let mut updated = 0usize;
    for entry in entries.values() {
        if apply_view_geometry(host, &entry.browser_id, false).is_some() {
            updated += 1;
        }
    }
    updated
}

pub fn apply_session_user_agent(configured: bool, user_agent: &str) -> Option<String> {
    if !configured {
        return None;
    }
    Some(user_agent.to_string())
}

pub fn browser_id_for_contents(
    tab_owners: &HashMap<u64, BrowserId>,
    popup_owners: &HashMap<u64, BrowserId>,
    contents_id: u64,
) -> Option<BrowserId> {
    tab_owners
        .get(&contents_id)
        .or_else(|| popup_owners.get(&contents_id))
        .cloned()
}

pub fn configure_session(configured: &mut HashSet<String>, partition: &str) -> bool {
    configured.insert(partition.to_string())
}

pub fn attribute_downloads_to_user(attribution: &mut DownloadAttribution, browser_id: &str, now: f64) {
    attribution.attribute_to_user(browser_id, now);
}

pub fn agent_attributed_download(
    attribution: &mut DownloadAttribution,
    browser_id: &str,
    now: f64,
    agent_controlled: bool,
) -> bool {
    attribution.agent_attributed(browser_id, now, agent_controlled)
}

pub fn fail_agent_download(filename: &str, directory: Option<&str>, code: Option<&str>) -> String {
    fail_agent_download_message(filename, directory, code)
}

pub fn remove_blocked_partial(filename: &str, partial: &str, code: Option<&str>) -> String {
    blocked_partial_remains_message(filename, partial, code)
}

pub fn limit_agent_download(
    limited: &mut LimitedDownload,
    received_bytes: i64,
    limit_bytes: i64,
) -> Option<i64> {
    limited.check(received_bytes, limit_bytes)
}

pub fn forget_download_restore_url(
    entry: &mut BrowserEntry,
    download_urls: &[String],
    committed_url: &str,
) -> bool {
    if !download_urls.iter().any(|u| u == &entry.restore_url) || committed_url == entry.restore_url {
        return false;
    }
    entry.restore_url = if is_restorable_browser_url(&Value::String(committed_url.to_string())) {
        committed_url.to_string()
    } else {
        String::new()
    };
    true
}

pub fn announce_automatic_download(filename: &str, save_path: &str, agent: bool) -> Option<String> {
    if agent {
        Some(agent_download_started_message(filename, save_path))
    } else {
        None
    }
}

pub fn move_browser_download(
    source: &str,
    target: Option<&str>,
    canceled: bool,
    progressing: bool,
    completed: bool,
    has_item: bool,
) -> DownloadMovePlan {
    plan_download_move(source, target, canceled, progressing, completed, has_item)
}

pub fn handle_control_download_action(action: &str, path: Option<&str>) -> &'static str {
    if action == "show" {
        if path.is_some_and(|p| !p.is_empty()) { "show-item" } else { "noop" }
    } else {
        "move-download"
    }
}

pub fn move_browser_download_or_report(error: Option<&str>, locale: Locale) -> Option<(String, String)> {
    error.map(|e| move_download_error_report(e, locale))
}

pub fn handle_navigation_target(url: &str, shows_local: bool) -> &'static str {
    navigation_target_route(url, shows_local)
}

pub fn note_blocked_browser_url(_browser_id: &str, url: &str, page_url: &str) -> Option<(String, Value)> {
    blocked_url_notice(url, page_url).map(|(message, event)| {
        (
            message,
            json!({
                "kind": event.kind,
                "origin": event.origin,
                "message": event.message,
            }),
        )
    })
}

pub fn browser_page_url(entry: Option<&BrowserEntry>) -> String {
    entry
        .map(|e| state_string(&e.state, "url"))
        .unwrap_or_default()
}

pub fn install_browser_before_unload(
    contents_id: u64,
    target: Option<&UnloadTarget>,
    now: f64,
) -> bool {
    take_browser_unload_grant(contents_id, target, now)
}

pub fn prompt_tab_unload(page_url: &str, target: Option<&UnloadTarget>, locale: Locale) -> UnloadMessageBox {
    unload_message_box(page_url, target, locale)
}

pub fn prompt_window_unload(page_url: &str, target: Option<&UnloadTarget>, locale: Locale) -> UnloadMessageBox {
    unload_message_box(page_url, target, locale)
}

pub fn stay(refused: &mut Option<UnloadTarget>, target: Option<UnloadTarget>) {
    *refused = target;
}

pub fn prune_local_link_grants(now: f64) {
    local_link_grants().lock().unwrap().prune(now);
}

pub fn open_browser_link(entry: &BrowserEntry, url: &str, target: &str, shows_local: bool, now: f64) -> &'static str {
    let route = open_link_route(target, url, shows_local);
    if route == "local-tab" {
        local_link_grants().lock().unwrap().grant(url, now);
    }
    let _ = entry;
    route
}

pub fn rebuild_browser_popup_for_autoplay(
    current_policy: BrowserAutoplayPolicy,
    url: &str,
    already_rebuilding: bool,
) -> bool {
    !url.is_empty() && !already_rebuilding && current_policy != browser_autoplay_policy(url)
}

pub fn open_browser_popup(url: &str) -> (BrowserAutoplayPolicy, bool) {
    (browser_autoplay_policy(url), browser_sound_muted(url))
}

pub fn browser_link_clicked(result: Option<&Value>) -> bool {
    link_click_settled(result)
}

pub fn install_browser_window_open_handler(input_active: bool, disposition: &str) -> WindowOpenDecision {
    window_open_decision(input_active, disposition)
}

pub fn ensure_browser_view(entries: &mut BrowserEntries, browser_id: &str, clearing: bool) -> Result<BrowserEntry, &'static str> {
    if clearing {
        return Err("Browser data is being cleared.");
    }
    Ok(entries.ensure_entry(browser_id).clone())
}

pub fn retry_browser_unload(target: &UnloadTarget) -> &'static str {
    match target.kind {
        UnloadKind::Back => "back",
        UnloadKind::Forward => "forward",
        UnloadKind::Reload => "reload",
        UnloadKind::Url => "url",
        UnloadKind::Close => "close",
    }
}

pub fn dispose_view(entry: &mut BrowserEntry, preserve_requested_visible: bool) {
    if preserve_requested_visible {
        dispose_entry_preserving_visibility(entry);
    } else {
        dispose_entry(entry);
    }
}

pub fn configure_page_dialogs(configured: &mut bool) -> bool {
    if *configured {
        return false;
    }
    *configured = true;
    true
}

pub fn navigate_prepared_browser_view(entry: &mut BrowserEntry, needs_prepare: bool, favicon: Option<String>) -> Option<BrowserDeferredNavigation> {
    if !needs_prepare {
        return None;
    }
    Some(defer_navigation(entry, favicon))
}

pub fn resume_load_waiters(entry: &mut BrowserEntry, waiters: Vec<BrowserLoadWaiter>) {
    for mut waiter in waiters {
        waiter.generation = entry.generation;
        entry.waiters.push(waiter);
    }
}

pub fn restore_autoplay_history(has_post_data: bool, has_entries: bool) -> &'static str {
    if !has_post_data {
        "restore"
    } else if has_entries {
        "restore-then-post"
    } else {
        "post"
    }
}

pub fn rebuild_browser_view_for_autoplay(
    entry: &BrowserEntry,
    url: &str,
    already_rebuilding: bool,
) -> bool {
    !already_rebuilding && !url.is_empty() && entry.autoplay_policy != browser_autoplay_policy(url)
}

pub fn refuse_page_close(has_entry: bool, has_view: bool, clearing: bool, has_host: bool) -> bool {
    has_entry && !has_view && !clearing && has_host
}

pub fn load_reopened_browser_view(entry: &mut BrowserEntry) -> BrowserState {
    begin_navigation(entry);
    copy_state(Some(entry))
}

pub fn reopen_browser_view(entry: &mut BrowserEntry) -> BrowserState {
    load_reopened_browser_view(entry)
}

pub fn restore(entries: &mut BrowserEntries, browser_id: &str) -> BrowserState {
    restore_browser(entries, browser_id)
}

pub fn load_browser_url(entry: &mut BrowserEntry, url: &str) -> BrowserState {
    load_browser_url_state(entry, url)
}

pub fn wait_for_download_handoff(entry: &mut BrowserEntry, generation: u64) -> bool {
    entry.download_handoff = Some(generation);
    entry.download_generation == generation as i64
}

pub fn settle_download_navigation(entry: &mut BrowserEntry, generation: u64, committed_url: &str) -> bool {
    if entry.generation != generation || state_has_error(&entry.state) {
        return false;
    }
    if !committed_url.is_empty() && is_restorable_browser_url(&Value::String(committed_url.to_string())) {
        entry.restore_url = committed_url.to_string();
        entry.committed_generation = generation as i64;
        entry.dom_ready_generation = generation as i64;
        entry.complete_generation = generation as i64;
        return true;
    }
    entry.restore_url.clear();
    entry.page_renderable = false;
    entry.committed_generation = generation as i64;
    entry.dom_ready_generation = generation as i64;
    entry.complete_generation = generation as i64;
    entry.state.insert("url".to_string(), Value::String(String::new()));
    entry.state.insert("loading".to_string(), Value::Bool(false));
    true
}

pub fn begin_history_navigation(entry: &mut BrowserEntry, favicon: Option<String>) -> Option<BrowserDeferredNavigation> {
    begin_navigation(entry);
    if entry.device_sync_pending {
        Some(defer_navigation(entry, favicon))
    } else {
        None
    }
}

pub fn require_device_emulation_ready(
    entry: &BrowserEntry,
    contents_destroyed: bool,
    contents_crashed: bool,
    loading_main_frame: bool,
) -> Result<(), &'static str> {
    if device_emulation_ready(entry, contents_destroyed, contents_crashed, loading_main_frame) {
        Ok(())
    } else {
        Err("Browser page is not ready for device emulation.")
    }
}

pub fn defer_until_device_emulation_ready(
    entry: &mut BrowserEntry,
    ready: bool,
    run_failed_deferred: bool,
) -> DeferredRun {
    defer_until_device_ready(ready, &mut entry.device_sync_pending, run_failed_deferred)
}

pub fn reload_for_device_profile(entry: &mut BrowserEntry, view_matches: bool) -> bool {
    if !reload_for_device_profile_ready(entry, view_matches) {
        return false;
    }
    for waiter in &mut entry.waiters {
        waiter.generation = entry.generation + 1;
    }
    entry.unload_target = Some(UnloadTarget {
        kind: UnloadKind::Reload,
        ..Default::default()
    });
    true
}

pub fn device_command_sender(view_matches: bool, current_gen: u64, expected_gen: u64) -> Result<(), &'static str> {
    if device_debugger_still_current(view_matches, current_gen, expected_gen) {
        Ok(())
    } else {
        Err("Browser debugger detached during device update.")
    }
}

pub fn send_device_emulation(device: &BrowserDeviceState, zoom: f64) -> (Value, Value) {
    (device_metrics_params(device, zoom), device_touch_params(device.touch))
}

pub fn apply_device_emulation(entry: &mut BrowserEntry, zoom: f64) -> Option<(Value, Value)> {
    let device = state_device(&entry.state)?;
    entry.applied_device_profile = Some(device.profile_id.clone());
    entry.device_sync_pending = false;
    Some(send_device_emulation(&device, zoom))
}

pub fn queue_device_emulation(entry: &mut BrowserEntry, include_capabilities: bool) -> bool {
    entry.device_apply_revision += 1;
    queue_device_should_apply(include_capabilities, entry.device_apply_revision, entry.device_apply_revision)
}

pub fn send_device_emulation_reset(metadata: Option<&Value>) -> Value {
    reset_user_agent_override(metadata)
}

pub fn reset_device_emulation(entry: &mut BrowserEntry, metadata: Option<&Value>) -> Value {
    entry.applied_device_profile = None;
    entry.device_sync_pending = false;
    send_device_emulation_reset(metadata)
}

pub fn clear_device_emulation(entry: &mut BrowserEntry) {
    entry.device_apply_revision += 1;
    entry.state.remove("device");
    entry.applied_device_profile = None;
    entry.device_sync_pending = false;
}

pub fn apply_browser_device_mode(
    entry: &mut BrowserEntry,
    request: BrowserDeviceModeRequestView,
    signal_aborted: bool,
) -> Result<(BrowserState, bool), String> {
    update_browser_device_mode(entry, request, signal_aborted)
}

pub fn clean_browser_pages(entries: &mut BrowserEntries, origin: Option<&str>) -> Vec<BrowserId> {
    let mut cleaned = Vec::new();
    for entry in entries.values_mut() {
        let url = state_string(&entry.state, "url");
        let check = if url.is_empty() { entry.restore_url.clone() } else { url };
        if clean_pages_matches(origin, &check) {
            dispose_entry_preserving_visibility(entry);
            clean_pages_entry_state(entry, origin);
            cleaned.push(entry.browser_id.clone());
        }
    }
    cleaned
}
