//! Port of `apps/desktop/src/main/browser/browser-sites.ts` (269 lines).
//!
//! Per-site permission/settings records persisted in `browser-sites.json`, the
//! pending permission-request queue answered by the agent or the user, the
//! Electron permission handlers, and the site listing/storage helpers.
//!
//! Electron-bound pieces are injectable: the browser session is a cookie jar,
//! `WebContents` is [`BrowserPermissionContents`], the dialog window is
//! [`BrowserPermissionWindow`], and `getBrowserData` / `pushAgentBrowserNotice`
//! are providers because their Rust twins are still manifest stubs.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use crate::prelude::*;

use crate::apps::desktop::src::main::diagnostics::log;
use crate::apps::desktop::src::shared::browser_autoplay::{
    resolve_browser_autoplay_policy, BrowserAutoplay, BrowserAutoplayPolicy, BrowserSiteAutoplay,
};
use crate::apps::desktop::src::shared::browser_data_records::BrowserHistoryEntry;
use crate::apps::desktop::src::shared::browser_overlay_model::browser_now_ms;
use crate::apps::desktop::src::shared::browser_sites::{
    as_browser_site_record, browser_site_origin, BrowserPermissionDecision,
    BrowserPermissionRequest, BrowserSiteInfo, BrowserSitePermission, BrowserSiteRecord,
    BrowserSiteSetting,
};
use crate::apps::desktop::src::shared::browser_sound::{
    resolve_browser_sound_muted, BrowserSiteSound, BrowserSound,
};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-sites.ts";
pub const TS_LINES: usize = 269;

pub const TS_FUNCTIONS: &[&str] = &["onBrowserPermissionUserAnswer", "getBrowserPermissionRequests", "resolveBrowserPermissionRequest", "recordBrowserSiteVisit", "forgetBrowserSiteVisits", "configureBrowserSitePermissions", "getBrowserSites", "getBrowserSite", "updateBrowserSitePermission", "browserAutoplayPolicy", "updateBrowserSiteAutoplay", "browserSoundMuted", "updateBrowserSiteSound", "clearBrowserSiteStorage", "resetBrowserSitesForTest"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BROWSER_PARTITION", "const"),
    ("onBrowserPermissionUserAnswer", "function"),
    ("getBrowserPermissionRequests", "function"),
    ("resolveBrowserPermissionRequest", "function"),
    ("recordBrowserSiteVisit", "function"),
    ("forgetBrowserSiteVisits", "function"),
    ("configureBrowserSitePermissions", "function"),
    ("getBrowserSites", "function"),
    ("getBrowserSite", "function"),
    ("updateBrowserSitePermission", "function"),
    ("browserAutoplayPolicy", "function"),
    ("updateBrowserSiteAutoplay", "function"),
    ("browserSoundMuted", "function"),
    ("updateBrowserSiteSound", "function"),
    ("clearBrowserSiteStorage", "function"),
    ("resetBrowserSitesForTest", "function"),
];

pub const BROWSER_PARTITION: &str = "persist:kimi-browser";

/// browser-sites.ts: the literal `2000` record cap (load slice and save guard).
pub const MAX_BROWSER_SITES: usize = 2000;
/// browser-sites.ts: `[...all.values()].slice(0, 4000)`.
pub const MAX_BROWSER_SITE_LIST: usize = 4000;
/// browser-sites.ts: `pending.size >= 64`.
pub const MAX_PENDING_PERMISSION_REQUESTS: usize = 64;
/// browser-sites.ts: `existing.callbacks.length < 64`.
pub const MAX_PENDING_CALLBACKS: usize = 64;

const INVALID_SITE: &str = "Invalid site";
const BROWSER_SITES_FILE: &str = "browser-sites.json";
const PERMISSION_REQUESTS_CHANNEL: &str = "kimi:browser-permission-requests";

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `String.prototype.slice` works on UTF-16 code units; lone surrogates cannot
/// exist in a Rust `String`, so the lossy decode is the closest exact form.
fn utf16_slice(text: &str, start: usize, end: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let end = end.min(units.len());
    if start >= end {
        return String::new();
    }
    String::from_utf16_lossy(&units[start..end])
}

fn invalid_site() -> String {
    INVALID_SITE.to_string()
}

/// `browserSiteOrigin` from `shared/browser-sites.ts` over a plain URL string.
fn origin_of_url(url: &str) -> Option<String> {
    browser_site_origin(&Value::String(url.to_string()))
}

fn empty_site_record(origin: &str) -> BrowserSiteRecord {
    BrowserSiteRecord {
        origin: origin.to_string(),
        last_visited_at: 0.0,
        permissions: BTreeMap::new(),
        autoplay: None,
        sound: None,
    }
}

fn ordered_get<'a, V>(entries: &'a [(String, V)], key: &str) -> Option<&'a V> {
    entries.iter().find(|(entry_key, _)| entry_key == key).map(|(_, value)| value)
}

fn ordered_contains<V>(entries: &[(String, V)], key: &str) -> bool {
    entries.iter().any(|(entry_key, _)| entry_key == key)
}

/// `Map.set`: an existing key keeps its position, a new key appends.
fn ordered_set<V>(entries: &mut Vec<(String, V)>, key: String, value: V) {
    if let Some((_, existing)) = entries.iter_mut().find(|(entry_key, _)| entry_key == &key) {
        *existing = value;
    } else {
        entries.push((key, value));
    }
}

fn ordered_remove<V>(entries: &mut Vec<(String, V)>, key: &str) -> Option<(String, V)> {
    let index = entries.iter().position(|(entry_key, _)| entry_key == key)?;
    Some(entries.remove(index))
}

/// `randomUUID()` from `node:crypto` (16 random bytes, v4 layout).
fn random_uuid() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = |slice: &[u8]| slice.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    format!(
        "{}-{}-{}-{}-{}",
        hex(&bytes[0..4]),
        hex(&bytes[4..6]),
        hex(&bytes[6..8]),
        hex(&bytes[8..10]),
        hex(&bytes[10..16])
    )
}

/// `JSON.stringify` of a JS number: integral safe values print without `.0`;
/// non-finite values serialize as `null`.
fn number_json(value: f64) -> Value {
    if !value.is_finite() {
        Value::Null
    } else if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn site_record_json(site: &BrowserSiteRecord) -> Value {
    let mut object = serde_json::Map::new();
    object.insert("origin".into(), Value::String(site.origin.clone()));
    object.insert("lastVisitedAt".into(), number_json(site.last_visited_at));
    let mut permissions = serde_json::Map::new();
    for (permission, setting) in &site.permissions {
        permissions.insert(permission.as_str().into(), Value::String(setting.as_str().into()));
    }
    object.insert("permissions".into(), Value::Object(permissions));
    if let Some(autoplay) = site.autoplay {
        let text = match autoplay {
            BrowserSiteAutoplay::Default => "default",
            BrowserSiteAutoplay::Allow => "allow",
            BrowserSiteAutoplay::Block => "block",
        };
        object.insert("autoplay".into(), Value::String(text.into()));
    }
    if let Some(sound) = site.sound {
        let text = match sound {
            BrowserSiteSound::Default => "default",
            BrowserSiteSound::On => "on",
            BrowserSiteSound::Muted => "muted",
        };
        object.insert("sound".into(), Value::String(text.into()));
    }
    Value::Object(object)
}

fn records_json(records: &[(String, BrowserSiteRecord)]) -> Value {
    Value::Array(records.iter().map(|(_, record)| site_record_json(record)).collect())
}

fn permission_requests_json(requests: &[BrowserPermissionRequest]) -> Value {
    Value::Array(
        requests
            .iter()
            .map(|request| {
                json!({
                    "requestId": request.request_id,
                    "browserId": request.browser_id,
                    "origin": request.origin,
                    "permissions": request.permissions.iter().map(|permission| permission.as_str()).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// Host seams
// ---------------------------------------------------------------------------

/// `app.getPath('userData')` for the sites file.
pub fn configure_browser_sites_user_data_dir(directory: impl Into<PathBuf>) {
    browser_sites_state().lock().unwrap().set_user_data_dir(directory.into());
}

/// `getBrowserData()`: the history entries and the autoplay/sound preferences
/// the site policy resolves against. Install via [`set_browser_sites_data_provider`].
/// Defaults are `ui-state.ts`'s (`autoplay: 'block'`, `sound: 'muted'`).
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserSitesData {
    pub history: Vec<BrowserHistoryEntry>,
    pub autoplay: BrowserAutoplay,
    pub sound: BrowserSound,
}

impl Default for BrowserSitesData {
    fn default() -> Self {
        Self { history: Vec::new(), autoplay: BrowserAutoplay::Block, sound: BrowserSound::Muted }
    }
}

pub type BrowserSitesDataProvider = Arc<dyn Fn() -> BrowserSitesData + Send + Sync>;

pub fn set_browser_sites_data_provider(provider: BrowserSitesDataProvider) {
    browser_sites_state().lock().unwrap().set_data_provider(provider);
}

/// `BrowserDialogEvent` from `browser-dialogs.ts`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserDialogEvent {
    pub kind: String,
    pub origin: String,
    pub message: Option<String>,
    pub files: Option<Vec<String>>,
    pub download_id: Option<String>,
}

/// `pushAgentBrowserNotice` host: agent-control check, notice queue and event
/// recorder backed by `browser-dialogs.rs`.
pub trait AgentBrowserNotices: Send {
    fn agent_controls(&mut self, browser_id: &str) -> bool;
    fn push_browser_notice(&mut self, browser_id: &str, message: &str);
    fn record_browser_dialog_event(&mut self, browser_id: &str, event: &BrowserDialogEvent);
}

/// browser-sites.ts: `pushAgentBrowserNotice`
pub fn push_agent_browser_notice(
    notices: &mut dyn AgentBrowserNotices,
    browser_id: Option<&str>,
    message: &str,
    event: Option<&BrowserDialogEvent>,
) {
    let Some(browser_id) = browser_id else {
        return;
    };
    if !notices.agent_controls(browser_id) {
        return;
    }
    notices.push_browser_notice(browser_id, message);
    if let Some(event) = event {
        notices.record_browser_dialog_event(browser_id, event);
    }
}

/// Electron `Cookie` fields used by the site listing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserCookie {
    pub domain: String,
    pub host_only: Option<bool>,
    pub name: String,
    pub path: String,
    pub secure: bool,
}

/// The `Session` surface: `cookies.get/remove`, `clearData`, `clearStorageData`.
pub trait BrowserSitesCookieJar {
    fn get_cookies(&mut self) -> Result<Vec<BrowserCookie>, String>;
    fn remove_cookie(&mut self, url: &str, name: &str) -> Result<(), String>;
    fn clear_data(&mut self, origins: &[String], data_types: &[&str], origin_matching_mode: &str) -> Result<(), String>;
    fn clear_storage_data(&mut self, origin: &str, storages: &[&str]) -> Result<(), String>;
}

/// Events a permission request listens to on `WebContents`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BrowserContentsEvent {
    Destroyed,
    RenderProcessGone,
    DidStartNavigation,
    BeforeInput,
    BeforeMouse,
}

/// Listeners registered by `configureBrowserSitePermissions`. The host
/// dispatches them: cancel/navigate feed [`BrowserSitesStore::cancel_permission_request`]
/// and [`BrowserSitesStore::navigate_permission_request`], block-input feeds
/// [`BrowserSitesStore::should_prevent_contents_input`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserContentsListener {
    CancelPermission(String),
    NavigatePermission(String),
    BlockInput(String),
}

/// The `WebContents` surface used by the permission handler.
pub trait BrowserPermissionContents: Send {
    fn contents_id(&self) -> i64;
    fn is_destroyed(&self) -> bool;
    fn get_url(&self) -> String;
    fn on(&mut self, event: BrowserContentsEvent, listener: BrowserContentsListener);
    fn once(&mut self, event: BrowserContentsEvent, listener: BrowserContentsListener);
    fn remove_listener(&mut self, event: BrowserContentsEvent, listener: BrowserContentsListener);
}

/// Shared handle to one `WebContents`.
#[derive(Clone)]
pub struct SharedPermissionContents {
    inner: Arc<Mutex<Box<dyn BrowserPermissionContents + Send>>>,
}

impl SharedPermissionContents {
    pub fn new(contents: impl BrowserPermissionContents + 'static) -> Self {
        Self { inner: Arc::new(Mutex::new(Box::new(contents))) }
    }

    pub fn lock(&self) -> MutexGuard<'_, Box<dyn BrowserPermissionContents + Send>> {
        self.inner.lock().unwrap()
    }
}

/// The `MainWindow` surface used to publish permission requests.
pub trait BrowserPermissionWindow: Send {
    fn is_destroyed(&self) -> bool;
    fn web_contents_is_destroyed(&self) -> bool;
    fn send(&mut self, channel: &str, payload: Value);
}

#[derive(Clone)]
pub struct SharedPermissionWindow {
    inner: Arc<Mutex<Box<dyn BrowserPermissionWindow + Send>>>,
}

impl SharedPermissionWindow {
    pub fn new(window: impl BrowserPermissionWindow + 'static) -> Self {
        Self { inner: Arc::new(Mutex::new(Box::new(window))) }
    }

    pub fn lock(&self) -> MutexGuard<'_, Box<dyn BrowserPermissionWindow + Send>> {
        self.inner.lock().unwrap()
    }
}

/// `permissionHost: () => MainWindow | null`
pub type PermissionHost = Arc<dyn Fn() -> Option<SharedPermissionWindow> + Send + Sync>;

/// `browserIdFor: (contents: WebContents) => string | undefined`
pub type BrowserIdFor = Box<dyn FnMut(&mut dyn BrowserPermissionContents) -> Option<String> + Send>;

/// `details` of `setPermissionCheckHandler`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionCheckDetails {
    pub security_origin: Option<String>,
    pub requesting_origin: String,
    pub media_type: Option<String>,
}

/// `details` of `setPermissionRequestHandler`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionRequestDetails {
    pub security_origin: Option<String>,
    pub requesting_url: String,
    pub media_types: Option<Vec<String>>,
    pub external_url: Option<String>,
    pub is_main_frame: bool,
}

/// The `Session` surface that installs the two permission handlers.
pub trait BrowserPermissionSession {
    fn set_permission_check_handler(&mut self, handler: Box<dyn Fn(&str, &PermissionCheckDetails) -> bool + Send>);
    fn set_permission_request_handler(
        &mut self,
        handler: Box<
            dyn FnMut(SharedPermissionContents, &str, &PermissionRequestDetails, Box<dyn FnMut(bool) + Send>)
                + Send,
        >,
    );
}

/// `before-input-event` / `before-mouse-event` facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavigationEvent {
    pub is_same_document: bool,
    pub is_main_frame: Option<bool>,
}

// ---------------------------------------------------------------------------
// Store
// ---------------------------------------------------------------------------

type AnswerListener = Arc<dyn Fn(&str) + Send + Sync>;

pub struct PendingPermissionEntry {
    pub key: String,
    pub request: BrowserPermissionRequest,
    pub callbacks: Vec<Box<dyn FnMut(bool) + Send>>,
    pub contents: SharedPermissionContents,
    pub document_origin: Option<String>,
    pub is_main_frame: bool,
}

pub struct BrowserSitesStore {
    records: Option<Vec<(String, BrowserSiteRecord)>>,
    pending: Vec<(String, PendingPermissionEntry)>,
    protected_contents: HashSet<i64>,
    permission_host: Option<PermissionHost>,
    answer_listeners: Vec<(usize, AnswerListener)>,
    next_listener_id: usize,
    user_data_dir: Option<PathBuf>,
    data_provider: Option<BrowserSitesDataProvider>,
    agent_notices: Option<Box<dyn AgentBrowserNotices + Send>>,
}

impl Default for BrowserSitesStore {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserSitesStore {
    pub fn new() -> Self {
        Self {
            records: None,
            pending: Vec::new(),
            protected_contents: HashSet::new(),
            permission_host: None,
            answer_listeners: Vec::new(),
            next_listener_id: 1,
            user_data_dir: None,
            data_provider: None,
            agent_notices: None,
        }
    }

    pub fn set_user_data_dir(&mut self, directory: PathBuf) {
        self.user_data_dir = Some(directory);
    }

    pub fn set_data_provider(&mut self, provider: BrowserSitesDataProvider) {
        self.data_provider = Some(provider);
    }

    pub fn set_agent_notices(&mut self, notices: Option<Box<dyn AgentBrowserNotices + Send>>) {
        self.agent_notices = notices;
    }

    pub fn set_permission_host(&mut self, host: PermissionHost) {
        self.permission_host = Some(host);
    }

    pub fn browser_data(&self) -> BrowserSitesData {
        self.data_provider.as_ref().map(|provider| provider()).unwrap_or_default()
    }

    // -- records ------------------------------------------------------------

    fn is_file_url(url: &str) -> bool {
        url.len() >= 5 && url[..5].eq_ignore_ascii_case("file:")
    }

    fn stored_sites(&mut self) -> &[(String, BrowserSiteRecord)] {
        self.ensure_records_loaded();
        self.records.as_deref().unwrap_or(&[])
    }

    fn ensure_records_loaded(&mut self) {
        if self.records.is_some() {
            return;
        }
        let Some(directory) = self.user_data_dir.clone() else {
            // `app.getPath('userData')` is always available in Electron; here the
            // host supplies it. Leave the cache empty so a later configuration
            // still loads the file.
            return;
        };
        let mut records: Vec<(String, BrowserSiteRecord)> = Vec::new();
        if let Ok(text) = std::fs::read_to_string(directory.join(BROWSER_SITES_FILE)) {
            if let Ok(raw) = serde_json::from_str::<Value>(&text) {
                if let Some(items) = raw.as_array() {
                    for value in items.iter().take(MAX_BROWSER_SITES) {
                        if let Some(site) = as_browser_site_record(value) {
                            ordered_set(&mut records, site.origin.clone(), site);
                        }
                    }
                }
            }
        }
        self.records = Some(records);
    }

    fn save_sites(&mut self, next: Vec<(String, BrowserSiteRecord)>) -> Result<(), String> {
        if next.len() > MAX_BROWSER_SITES {
            return Err("Too many site settings".to_string());
        }
        let directory = self
            .user_data_dir
            .clone()
            .ok_or_else(|| "Browser user data directory is not configured".to_string())?;
        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let file = directory.join(BROWSER_SITES_FILE);
        let temporary = directory.join(format!("{BROWSER_SITES_FILE}.tmp"));
        let text = records_json(&next).to_string();
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut handle = options.open(&temporary).map_err(|error| error.to_string())?;
        handle.write_all(text.as_bytes()).map_err(|error| error.to_string())?;
        drop(handle);
        std::fs::rename(&temporary, &file).map_err(|error| error.to_string())?;
        self.records = Some(next);
        Ok(())
    }

    pub fn site_record(&mut self, origin: &str) -> BrowserSiteRecord {
        self.ensure_records_loaded();
        self.records
            .as_ref()
            .and_then(|records| ordered_get(records, origin))
            .cloned()
            .unwrap_or_else(|| empty_site_record(origin))
    }

    /// browser-sites.ts: `recordBrowserSiteVisit`
    pub fn record_browser_site_visit(&mut self, url: &str) {
        let Some(origin) = origin_of_url(url) else {
            return;
        };
        self.ensure_records_loaded();
        let (exists, size) = {
            let records = self.records.as_deref().unwrap_or(&[]);
            (ordered_contains(records, &origin), records.len())
        };
        if !exists && size >= MAX_BROWSER_SITES {
            return;
        }
        let mut next = self.records.clone().unwrap_or_default();
        let mut record = ordered_get(&next, &origin).cloned().unwrap_or_else(|| empty_site_record(&origin));
        record.last_visited_at = browser_now_ms() as f64;
        ordered_set(&mut next, origin, record);
        if let Err(error) = self.save_sites(next) {
            log::warn(&format!("[kimi-desktop] site history could not be saved: {error}"));
        }
    }

    /// browser-sites.ts: `forgetBrowserSiteVisits` (the TS `void` function can
    /// throw from `saveSites`, hence `Result`).
    pub fn forget_browser_site_visits(&mut self) -> Result<(), String> {
        self.ensure_records_loaded();
        let records = self.records.clone().unwrap_or_default();
        let mut next: Vec<(String, BrowserSiteRecord)> = Vec::new();
        for (key, site) in records {
            let keeps_permissions = !site.permissions.is_empty();
            let keeps_autoplay = matches!(site.autoplay, Some(value) if value != BrowserSiteAutoplay::Default);
            let keeps_sound = matches!(site.sound, Some(value) if value != BrowserSiteSound::Default);
            if keeps_permissions || keeps_autoplay || keeps_sound {
                let mut kept = site;
                kept.last_visited_at = 0.0;
                ordered_set(&mut next, key, kept);
            }
        }
        self.save_sites(next)
    }

    // -- pending permission requests ---------------------------------------

    pub fn permission_requests(&self) -> Vec<BrowserPermissionRequest> {
        self.pending
            .iter()
            .map(|(_, entry)| BrowserPermissionRequest {
                request_id: entry.request.request_id.clone(),
                browser_id: entry.request.browser_id.clone(),
                origin: entry.request.origin.clone(),
                permissions: entry.request.permissions.clone(),
            })
            .collect()
    }

    fn publish_permission_requests(&self) {
        let Some(provider) = &self.permission_host else {
            return;
        };
        let Some(window) = provider() else {
            return;
        };
        let mut window = window.lock();
        if window.is_destroyed() || window.web_contents_is_destroyed() {
            return;
        }
        window.send(PERMISSION_REQUESTS_CHANNEL, permission_requests_json(&self.permission_requests()));
    }

    pub fn add_answer_listener(&mut self, listener: AnswerListener) -> usize {
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        self.answer_listeners.push((id, listener));
        id
    }

    pub fn remove_answer_listener(&mut self, id: usize) {
        self.answer_listeners.retain(|(listener_id, _)| *listener_id != id);
    }

    fn notify_user_answer(&self, browser_id: &str) {
        let inbox = super::live::browser_control_input_inbox();
        let mut events = inbox.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if events.len() >= 256 { events.remove(0); }
        events.push(super::live::BrowserControlInputEvent {
            tab_id: browser_id.to_string(), kind: "permission-answer".to_string(), pointer_kind: String::new(), input_type: String::new(), x: None, y: None, drag: None,
        });
        drop(events);
        let listeners: Vec<AnswerListener> =
            self.answer_listeners.iter().map(|(_, listener)| listener.clone()).collect();
        for listener in listeners {
            listener(browser_id);
        }
    }

    /// browser-sites.ts: `resolveBrowserPermissionRequest`
    pub fn resolve_permission_request(&mut self, request_id: &str, decision: BrowserPermissionDecision) -> bool {
        let Some(browser_id) = ordered_get(&self.pending, request_id).map(|entry| entry.request.browser_id.clone())
        else {
            return false;
        };
        self.notify_user_answer(&browser_id);
        self.finish_permission_request(request_id, Some(decision));
        true
    }

    /// browser-sites.ts: the `finish` closure of the permission request handler.
    pub fn finish_permission_request(&mut self, request_id: &str, decision: Option<BrowserPermissionDecision>) {
        let Some((_, entry)) = ordered_remove(&mut self.pending, request_id) else {
            return;
        };
        {
            let mut contents = entry.contents.lock();
            contents.remove_listener(
                BrowserContentsEvent::Destroyed,
                BrowserContentsListener::CancelPermission(request_id.to_string()),
            );
            contents.remove_listener(
                BrowserContentsEvent::RenderProcessGone,
                BrowserContentsListener::CancelPermission(request_id.to_string()),
            );
            contents.remove_listener(
                BrowserContentsEvent::DidStartNavigation,
                BrowserContentsListener::NavigatePermission(request_id.to_string()),
            );
        }
        let destroyed = entry.contents.lock().is_destroyed();
        let current_origin = origin_of_url(&entry.contents.lock().get_url());
        let mut allowed = false;
        if !destroyed && current_origin == entry.document_origin && decision.is_some() {
            let outcome = (|| -> Result<(), String> {
                if decision != Some(BrowserPermissionDecision::AllowOnce) {
                    let setting = if decision == Some(BrowserPermissionDecision::AllowAlways) {
                        BrowserSiteSetting::Allow
                    } else {
                        BrowserSiteSetting::Block
                    };
                    self.set_permission(&entry.request.origin, &entry.request.permissions, setting)?;
                }
                Ok(())
            })();
            match outcome {
                Ok(()) => allowed = decision != Some(BrowserPermissionDecision::Block),
                Err(error) => log::warn(&format!(
                    "[kimi-desktop] permission decision could not be saved: {error}"
                )),
            }
        }
        self.publish_permission_requests();
        let mut callbacks = entry.callbacks;
        for callback in callbacks.iter_mut() {
            callback(allowed);
        }
    }

    /// browser-sites.ts: the `cancel` listener (`destroyed`, `render-process-gone`).
    pub fn cancel_permission_request(&mut self, request_id: &str) {
        self.finish_permission_request(request_id, None);
    }

    /// browser-sites.ts: the `navigate` listener (`did-start-navigation`).
    pub fn navigate_permission_request(&mut self, request_id: &str, event: &NavigationEvent) {
        let Some(is_main_frame) = ordered_get(&self.pending, request_id).map(|entry| entry.is_main_frame)
        else {
            return;
        };
        if !event.is_same_document && (!is_main_frame || event.is_main_frame != Some(false)) {
            self.finish_permission_request(request_id, None);
        }
    }

    /// browser-sites.ts: the `block` listener registered on `before-input-event`
    /// and `before-mouse-event`; the host calls `event.preventDefault()` when
    /// this returns true.
    pub fn should_prevent_contents_input(&self, browser_id: &str) -> bool {
        self.pending.iter().any(|(_, entry)| entry.request.browser_id == browser_id)
    }

    /// browser-sites.ts: `setPermission`
    fn set_permission(
        &mut self,
        origin: &str,
        permissions: &[BrowserSitePermission],
        setting: BrowserSiteSetting,
    ) -> Result<(), String> {
        let previous = self.site_record(origin);
        let mut next = self.records.clone().unwrap_or_default();
        let mut updated = previous;
        for permission in permissions {
            updated.permissions.insert(*permission, setting);
        }
        ordered_set(&mut next, origin.to_string(), updated);
        self.save_sites(next)?;
        let waiting: Vec<String> = self.pending.iter().map(|(request_id, _)| request_id.clone()).collect();
        for request_id in waiting {
            let Some((entry_origin, requested, browser_id)) = ordered_get(&self.pending, &request_id)
                .map(|entry| {
                    (
                        entry.request.origin.clone(),
                        entry.request.permissions.clone(),
                        entry.request.browser_id.clone(),
                    )
                })
            else {
                continue;
            };
            if entry_origin != origin {
                continue;
            }
            let policy = self.site_record(origin).permissions;
            let decision = if requested
                .iter()
                .any(|key| policy.get(key) == Some(&BrowserSiteSetting::Block))
            {
                Some(BrowserPermissionDecision::Block)
            } else if requested
                .iter()
                .all(|key| policy.get(key) == Some(&BrowserSiteSetting::Allow))
            {
                Some(BrowserPermissionDecision::AllowOnce)
            } else {
                None
            };
            let Some(decision) = decision else {
                continue;
            };
            if ordered_get(&self.pending, &request_id).is_none() {
                continue;
            }
            self.notify_user_answer(&browser_id);
            self.finish_permission_request(
                &request_id,
                if decision == BrowserPermissionDecision::Block { None } else { Some(decision) },
            );
        }
        Ok(())
    }

    // -- permission handlers ------------------------------------------------

    /// browser-sites.ts: the `setPermissionCheckHandler` callback.
    pub fn check_permission(&mut self, permission: &str, details: &PermissionCheckDetails) -> bool {
        let raw_origin = details
            .security_origin
            .clone()
            .unwrap_or_else(|| details.requesting_origin.clone());
        let origin = origin_of_url(&raw_origin);
        let media: Vec<String> = details
            .media_type
            .iter()
            .filter(|kind| kind.as_str() == "audio" || kind.as_str() == "video")
            .cloned()
            .collect();
        let requested = requested_permissions(permission, &media);
        let Some(origin) = origin else {
            return false;
        };
        if requested.is_empty() {
            return false;
        }
        let policy = self.site_record(&origin).permissions;
        requested
            .iter()
            .all(|key| policy.get(key) == Some(&BrowserSiteSetting::Allow))
    }

    /// browser-sites.ts: the `setPermissionRequestHandler` callback.
    ///
    /// `browser_id_for` and the stored contents run under this store's lock, so
    /// neither they nor the callbacks may re-enter the store.
    pub fn handle_permission_request(
        &mut self,
        contents: SharedPermissionContents,
        permission: &str,
        details: &PermissionRequestDetails,
        mut callback: Box<dyn FnMut(bool) + Send>,
        browser_id_for: &mut dyn FnMut(&mut dyn BrowserPermissionContents) -> Option<String>,
    ) {
        let raw_origin = details
            .security_origin
            .clone()
            .unwrap_or_else(|| details.requesting_url.clone());
        let origin = origin_of_url(&raw_origin);
        let media_types = details.media_types.clone();
        let requested =
            requested_permissions(permission, media_types.as_deref().unwrap_or(&[]));
        let destroyed = contents.lock().is_destroyed();
        if requested.is_empty()
            && !destroyed
            && (permission != "media"
                || media_types.as_ref().map(|types| types.is_empty()).unwrap_or(false))
        {
            let browser_id = {
                let mut guard = contents.lock();
                browser_id_for(&mut **guard)
            };
            self.note_denied_permission(
                browser_id.as_deref(),
                permission,
                details.external_url.as_deref(),
                origin.as_deref().unwrap_or(""),
            );
        }
        if origin.is_none() || requested.is_empty() || contents.lock().is_destroyed() {
            callback(false);
            return;
        }
        let origin = origin.unwrap();
        let policy = self.site_record(&origin).permissions;
        if requested
            .iter()
            .any(|key| policy.get(key) == Some(&BrowserSiteSetting::Block))
        {
            callback(false);
            return;
        }
        if requested
            .iter()
            .all(|key| policy.get(key) == Some(&BrowserSiteSetting::Allow))
        {
            callback(true);
            return;
        }
        let browser_id = {
            let mut guard = contents.lock();
            browser_id_for(&mut **guard)
        };
        let browser_id = match browser_id {
            Some(browser_id) if !browser_id.is_empty() => browser_id,
            _ => {
                callback(false);
                return;
            }
        };
        let contents_id = contents.lock().contents_id();
        if !self.protected_contents.contains(&contents_id) {
            {
                let mut guard = contents.lock();
                guard.on(
                    BrowserContentsEvent::BeforeInput,
                    BrowserContentsListener::BlockInput(browser_id.clone()),
                );
                guard.on(
                    BrowserContentsEvent::BeforeMouse,
                    BrowserContentsListener::BlockInput(browser_id.clone()),
                );
            }
            self.protected_contents.insert(contents_id);
        }
        let document_origin = origin_of_url(&contents.lock().get_url());
        let key = format!(
            "{}:{}:{}:{}",
            contents_id,
            details.is_main_frame,
            origin,
            requested.iter().map(|permission| permission.as_str()).collect::<Vec<_>>().join(",")
        );
        if let Some(index) = self.pending.iter().position(|(_, entry)| entry.key == key) {
            if self.pending[index].1.callbacks.len() < MAX_PENDING_CALLBACKS {
                self.pending[index].1.callbacks.push(callback);
            } else {
                callback(false);
            }
            return;
        }
        if self.pending.len() >= MAX_PENDING_PERMISSION_REQUESTS {
            callback(false);
            return;
        }
        let request_id = format!("permission-{}", random_uuid());
        let request = BrowserPermissionRequest {
            request_id: request_id.clone(),
            browser_id,
            origin,
            permissions: requested,
        };
        self.pending.push((
            request_id.clone(),
            PendingPermissionEntry {
                key,
                request,
                callbacks: vec![callback],
                contents: contents.clone(),
                document_origin,
                is_main_frame: details.is_main_frame,
            },
        ));
        {
            let mut guard = contents.lock();
            guard.once(
                BrowserContentsEvent::Destroyed,
                BrowserContentsListener::CancelPermission(request_id.clone()),
            );
            guard.once(
                BrowserContentsEvent::RenderProcessGone,
                BrowserContentsListener::CancelPermission(request_id.clone()),
            );
            guard.on(
                BrowserContentsEvent::DidStartNavigation,
                BrowserContentsListener::NavigatePermission(request_id.clone()),
            );
        }
        self.publish_permission_requests();
    }

    fn note_denied_permission(
        &mut self,
        browser_id: Option<&str>,
        permission: &str,
        external_url: Option<&str>,
        origin: &str,
    ) {
        let (message, event) = if permission == "media" || permission == "display-capture" {
            (
                "The page asked to capture the screen or a window. Screen sharing is not supported in the built-in browser, so the request was denied.".to_string(),
                BrowserDialogEvent {
                    kind: "screen-capture".into(),
                    origin: origin.to_string(),
                    ..Default::default()
                },
            )
        } else if permission == "openExternal" {
            let url = external_url.unwrap_or("").to_string();
            let length = utf16_len(&url);
            let scheme = reqwest::Url::parse(&url)
                .map(|parsed| format!("{}:", parsed.scheme()))
                .unwrap_or_else(|_| "External".to_string());
            let shown = if length > 200 {
                format!("{}…", utf16_slice(&url, 0, 199))
            } else if url.is_empty() {
                "an external app".to_string()
            } else {
                url.clone()
            };
            let message = format!(
                "The page tried to open {shown}. {scheme} links are blocked in the built-in browser; ask the user to open it in another app if needed."
            );
            let event_message = if length > 200 {
                format!("{}…", utf16_slice(&url, 0, 199))
            } else {
                url.clone()
            };
            (
                message,
                BrowserDialogEvent {
                    kind: "external-app".into(),
                    origin: origin.to_string(),
                    message: Some(event_message),
                    ..Default::default()
                },
            )
        } else {
            return;
        };
        if let Some(notices) = self.agent_notices.as_mut() {
            push_agent_browser_notice(&mut **notices, browser_id, &message, Some(&event));
        }
    }

    // -- sites --------------------------------------------------------------

    /// browser-sites.ts: `getBrowserSites`
    pub fn get_browser_sites(
        &mut self,
        jar: &mut dyn BrowserSitesCookieJar,
    ) -> Result<Vec<BrowserSiteInfo>, String> {
        self.ensure_records_loaded();
        let mut all = self.records.clone().unwrap_or_default();
        let data = self.browser_data();
        for entry in &data.history {
            let Some(origin) = origin_of_url(&entry.url) else {
                continue;
            };
            if !ordered_contains(&all, &origin) {
                let mut record = empty_site_record(&origin);
                record.last_visited_at = entry.visited_at;
                ordered_set(&mut all, origin, record);
            }
        }
        let cookies = jar.get_cookies()?;
        for cookie in &cookies {
            if cookie.domain.is_empty() {
                continue;
            }
            let domain = cookie.domain.strip_prefix('.').unwrap_or(&cookie.domain);
            let Some(origin) = origin_of_url(&format!("https://{domain}")) else {
                continue;
            };
            if !ordered_contains(&all, &origin) {
                ordered_set(&mut all, origin.clone(), empty_site_record(&origin));
            }
        }
        Ok(all
            .into_iter()
            .take(MAX_BROWSER_SITE_LIST)
            .map(|(_, site)| BrowserSiteInfo {
                cookie_count: site_cookies(&site.origin, &cookies).len() as u64,
                site: BrowserSiteRecord { permissions: site.permissions.clone(), ..site },
            })
            .collect())
    }

    /// browser-sites.ts: `getBrowserSite`
    pub fn get_browser_site(
        &mut self,
        url: &str,
        jar: &mut dyn BrowserSitesCookieJar,
    ) -> Result<BrowserSiteInfo, String> {
        let origin = origin_of_url(url).ok_or_else(invalid_site)?;
        let cookies = jar.get_cookies()?;
        let site = self.site_record(&origin);
        Ok(BrowserSiteInfo {
            cookie_count: site_cookies(&origin, &cookies).len() as u64,
            site: BrowserSiteRecord { permissions: site.permissions.clone(), ..site },
        })
    }

    /// browser-sites.ts: `updateBrowserSitePermission`
    pub fn update_browser_site_permission(
        &mut self,
        origin: &str,
        permission: BrowserSitePermission,
        setting: BrowserSiteSetting,
        jar: &mut dyn BrowserSitesCookieJar,
    ) -> Result<BrowserSiteInfo, String> {
        let canonical = origin_of_url(origin).ok_or_else(invalid_site)?;
        self.set_permission(&canonical, &[permission], setting)?;
        self.get_browser_site(&canonical, jar)
    }

    /// browser-sites.ts: `browserAutoplayPolicy`
    pub fn browser_autoplay_policy(&mut self, url: &str) -> BrowserAutoplayPolicy {
        let origin = origin_of_url(url);
        let site = origin.map(|origin| self.site_record(&origin)).and_then(|site| site.autoplay);
        let data = self.browser_data();
        resolve_browser_autoplay_policy(data.autoplay, site.unwrap_or(BrowserSiteAutoplay::Default))
    }

    /// browser-sites.ts: `updateBrowserSiteAutoplay`
    pub fn update_browser_site_autoplay(
        &mut self,
        origin: &str,
        setting: BrowserSiteAutoplay,
        jar: &mut dyn BrowserSitesCookieJar,
    ) -> Result<BrowserSiteInfo, String> {
        let canonical = origin_of_url(origin).ok_or_else(invalid_site)?;
        let mut updated = self.site_record(&canonical);
        let mut next = self.records.clone().unwrap_or_default();
        updated.autoplay = Some(setting);
        ordered_set(&mut next, canonical.clone(), updated);
        self.save_sites(next)?;
        self.get_browser_site(&canonical, jar)
    }

    /// browser-sites.ts: `browserSoundMuted`
    pub fn browser_sound_muted(&mut self, url: &str) -> bool {
        let origin = origin_of_url(url);
        let site = origin.map(|origin| self.site_record(&origin)).and_then(|site| site.sound);
        let data = self.browser_data();
        resolve_browser_sound_muted(data.sound, site.unwrap_or(BrowserSiteSound::Default))
    }

    /// browser-sites.ts: `updateBrowserSiteSound`
    pub fn update_browser_site_sound(
        &mut self,
        origin: &str,
        setting: BrowserSiteSound,
        jar: &mut dyn BrowserSitesCookieJar,
    ) -> Result<BrowserSiteInfo, String> {
        let canonical = origin_of_url(origin).ok_or_else(invalid_site)?;
        let mut updated = self.site_record(&canonical);
        let mut next = self.records.clone().unwrap_or_default();
        updated.sound = Some(setting);
        ordered_set(&mut next, canonical.clone(), updated);
        self.save_sites(next)?;
        self.get_browser_site(&canonical, jar)
    }

    /// browser-sites.ts: `clearBrowserSiteStorage`
    pub fn clear_browser_site_storage(
        &mut self,
        origin: &str,
        jar: &mut dyn BrowserSitesCookieJar,
    ) -> Result<BrowserSiteInfo, String> {
        let canonical = origin_of_url(origin).ok_or_else(invalid_site)?;
        let origin = canonical;
        let cookies = site_cookies(&origin, &jar.get_cookies()?);
        for cookie in cookies {
            let mut url = reqwest::Url::parse(&origin).map_err(|error| error.to_string())?;
            let _ = url.set_scheme(if cookie.secure { "https" } else { "http" });
            url.set_port(None).map_err(|_| "Invalid port".to_string())?;
            url.set_path(if cookie.path.is_empty() { "/" } else { &cookie.path });
            jar.remove_cookie(url.as_str(), &cookie.name)?;
        }
        jar.clear_data(&[origin.clone()], &["cache"], "origin-in-all-contexts")?;
        jar.clear_storage_data(
            &origin,
            &["indexdb", "localstorage", "serviceworkers", "cachestorage", "filesystem"],
        )?;
        self.get_browser_site(&origin, jar)
    }

    /// browser-sites.ts: `resetBrowserSitesForTest`
    pub fn reset(&mut self) {
        let waiting: Vec<String> = self.pending.iter().map(|(request_id, _)| request_id.clone()).collect();
        for request_id in waiting {
            self.finish_permission_request(&request_id, None);
        }
        self.records = None;
        self.pending.clear();
        self.permission_host = None;
    }
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/// browser-sites.ts: `requestedPermissions`
fn requested_permissions(permission: &str, media: &[String]) -> Vec<BrowserSitePermission> {
    if permission == "media" {
        if media.iter().all(|kind| kind == "audio" || kind == "video") {
            media
                .iter()
                .map(|kind| {
                    if kind == "audio" {
                        BrowserSitePermission::Microphone
                    } else {
                        BrowserSitePermission::Camera
                    }
                })
                .collect()
        } else {
            Vec::new()
        }
    } else {
        let mapped = match permission {
            "geolocation" => Some(BrowserSitePermission::Location),
            "notifications" => Some(BrowserSitePermission::Notifications),
            "clipboard-read" => Some(BrowserSitePermission::Clipboard),
            "clipboard-sanitized-write" => Some(BrowserSitePermission::ClipboardWrite),
            "deprecated-sync-clipboard-read" => Some(BrowserSitePermission::Clipboard),
            "fullscreen" => Some(BrowserSitePermission::Fullscreen),
            "midi" => Some(BrowserSitePermission::Midi),
            "midiSysex" => Some(BrowserSitePermission::MidiSysex),
            _ => None,
        };
        mapped.into_iter().collect()
    }
}

/// browser-sites.ts: `siteCookies`
pub fn site_cookies(origin: &str, cookies: &[BrowserCookie]) -> Vec<BrowserCookie> {
    let Ok(url) = reqwest::Url::parse(origin) else {
        return Vec::new();
    };
    let Some(hostname) = url.host_str().map(str::to_string) else {
        return Vec::new();
    };
    cookies
        .iter()
        .filter(|cookie| {
            if cookie.domain.is_empty() {
                return false;
            }
            let domain = cookie.domain.strip_prefix('.').unwrap_or(&cookie.domain);
            hostname == domain
                || (cookie.host_only != Some(true) && hostname.ends_with(&format!(".{domain}")))
        })
        .cloned()
        .collect()
}

// ---------------------------------------------------------------------------
// Singleton wiring (the TS module-level state)
// ---------------------------------------------------------------------------

pub fn browser_sites_state() -> &'static Mutex<BrowserSitesStore> {
    static INSTANCE: OnceLock<Mutex<BrowserSitesStore>> = OnceLock::new();
    INSTANCE.get_or_init(|| Mutex::new(BrowserSitesStore::new()))
}

/// browser-sites.ts: `onBrowserPermissionUserAnswer`
pub fn on_browser_permission_user_answer(
    listener: impl Fn(&str) + Send + Sync + 'static,
) -> Box<dyn Fn() + Send> {
    let id = browser_sites_state()
        .lock()
        .unwrap()
        .add_answer_listener(Arc::new(listener));
    Box::new(move || {
        browser_sites_state().lock().unwrap().remove_answer_listener(id);
    })
}

/// browser-sites.ts: `getBrowserPermissionRequests`
pub fn get_browser_permission_requests() -> Vec<BrowserPermissionRequest> {
    browser_sites_state().lock().unwrap().permission_requests()
}

/// browser-sites.ts: `resolveBrowserPermissionRequest`
pub fn resolve_browser_permission_request(
    request_id: &str,
    decision: BrowserPermissionDecision,
) -> bool {
    browser_sites_state()
        .lock()
        .unwrap()
        .resolve_permission_request(request_id, decision)
}

/// browser-sites.ts: `recordBrowserSiteVisit`
pub fn record_browser_site_visit(url: &str) {
    browser_sites_state().lock().unwrap().record_browser_site_visit(url);
}

/// browser-sites.ts: `forgetBrowserSiteVisits`
pub fn forget_browser_site_visits() -> Result<(), String> {
    browser_sites_state().lock().unwrap().forget_browser_site_visits()
}

/// browser-sites.ts: `configureBrowserSitePermissions` (the TS
/// `browserIdFor` default `() => undefined` is the two-argument form).
pub fn configure_browser_site_permissions(
    session: &mut dyn BrowserPermissionSession,
    host: PermissionHost,
) {
    configure_browser_site_permissions_with_browser_ids(session, host, Box::new(|_| None));
}

pub fn configure_browser_site_permissions_with_browser_ids(
    session: &mut dyn BrowserPermissionSession,
    host: PermissionHost,
    browser_id_for: BrowserIdFor,
) {
    browser_sites_state().lock().unwrap().set_permission_host(host);
    session.set_permission_check_handler(Box::new(|permission, details| {
        browser_sites_state().lock().unwrap().check_permission(permission, details)
    }));
    let mut browser_id_for = browser_id_for;
    session.set_permission_request_handler(Box::new(move |contents, permission, details, callback| {
        browser_sites_state()
            .lock()
            .unwrap()
            .handle_permission_request(contents, permission, details, callback, &mut *browser_id_for);
    }));
}

/// browser-sites.ts: `getBrowserSites`
pub fn get_browser_sites(jar: &mut dyn BrowserSitesCookieJar) -> Result<Vec<BrowserSiteInfo>, String> {
    browser_sites_state().lock().unwrap().get_browser_sites(jar)
}

/// browser-sites.ts: `getBrowserSite`
pub fn get_browser_site(
    url: &str,
    jar: &mut dyn BrowserSitesCookieJar,
) -> Result<BrowserSiteInfo, String> {
    browser_sites_state().lock().unwrap().get_browser_site(url, jar)
}

/// browser-sites.ts: `updateBrowserSitePermission`
pub fn update_browser_site_permission(
    origin: &str,
    permission: BrowserSitePermission,
    setting: BrowserSiteSetting,
    jar: &mut dyn BrowserSitesCookieJar,
) -> Result<BrowserSiteInfo, String> {
    browser_sites_state()
        .lock()
        .unwrap()
        .update_browser_site_permission(origin, permission, setting, jar)
}

/// browser-sites.ts: `browserAutoplayPolicy`
pub fn browser_autoplay_policy(url: &str) -> BrowserAutoplayPolicy {
    browser_sites_state().lock().unwrap().browser_autoplay_policy(url)
}

/// browser-sites.ts: `updateBrowserSiteAutoplay`
pub fn update_browser_site_autoplay(
    origin: &str,
    setting: BrowserSiteAutoplay,
    jar: &mut dyn BrowserSitesCookieJar,
) -> Result<BrowserSiteInfo, String> {
    browser_sites_state()
        .lock()
        .unwrap()
        .update_browser_site_autoplay(origin, setting, jar)
}

/// browser-sites.ts: `browserSoundMuted`
pub fn browser_sound_muted(url: &str) -> bool {
    browser_sites_state().lock().unwrap().browser_sound_muted(url)
}

/// browser-sites.ts: `updateBrowserSiteSound`
pub fn update_browser_site_sound(
    origin: &str,
    setting: BrowserSiteSound,
    jar: &mut dyn BrowserSitesCookieJar,
) -> Result<BrowserSiteInfo, String> {
    browser_sites_state()
        .lock()
        .unwrap()
        .update_browser_site_sound(origin, setting, jar)
}

/// browser-sites.ts: `clearBrowserSiteStorage`
pub fn clear_browser_site_storage(
    origin: &str,
    jar: &mut dyn BrowserSitesCookieJar,
) -> Result<BrowserSiteInfo, String> {
    browser_sites_state().lock().unwrap().clear_browser_site_storage(origin, jar)
}

/// browser-sites.ts: `resetBrowserSitesForTest`
pub fn reset_browser_sites_for_test() {
    browser_sites_state().lock().unwrap().reset();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::shared::browser_autoplay::{
        BrowserAutoplay, BrowserAutoplayPolicy, BrowserSiteAutoplay,
    };
    use crate::apps::desktop::src::shared::browser_data_records::BrowserHistoryEntry;
    use crate::apps::desktop::src::shared::browser_sites::{
        as_browser_site_record, BrowserSitePermission, BrowserSiteSetting,
    };
    use crate::apps::desktop::src::shared::browser_sound::{BrowserSiteSound, BrowserSound};
    use serde_json::{json, Value};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, MutexGuard};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("kimi-browser-sites-{label}-{}-{nanos}", std::process::id()))
    }

    fn store_with_dir(label: &str) -> (BrowserSitesStore, PathBuf) {
        let dir = temp_dir(label);
        let _ = std::fs::create_dir_all(&dir);
        let mut store = BrowserSitesStore::new();
        store.set_user_data_dir(dir.clone());
        (store, dir)
    }

    fn test_lock() -> MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[derive(Default)]
    struct FakeJar {
        cookies: Vec<BrowserCookie>,
        removed: Vec<(String, String)>,
        cleared: Vec<(Vec<String>, Vec<String>, String)>,
        cleared_storage: Vec<(String, Vec<String>)>,
    }

    impl BrowserSitesCookieJar for FakeJar {
        fn get_cookies(&mut self) -> Result<Vec<BrowserCookie>, String> {
            Ok(self.cookies.clone())
        }
        fn remove_cookie(&mut self, url: &str, name: &str) -> Result<(), String> {
            self.removed.push((url.to_string(), name.to_string()));
            self.cookies.retain(|cookie| cookie.name != name);
            Ok(())
        }
        fn clear_data(&mut self, origins: &[String], data_types: &[&str], origin_matching_mode: &str) -> Result<(), String> {
            self.cleared.push((
                origins.to_vec(),
                data_types.iter().map(|value| value.to_string()).collect(),
                origin_matching_mode.to_string(),
            ));
            Ok(())
        }
        fn clear_storage_data(&mut self, origin: &str, storages: &[&str]) -> Result<(), String> {
            self.cleared_storage.push((
                origin.to_string(),
                storages.iter().map(|value| value.to_string()).collect(),
            ));
            Ok(())
        }
    }

    fn cookie(domain: &str, host_only: Option<bool>, name: &str, path: &str, secure: bool) -> BrowserCookie {
        BrowserCookie { domain: domain.into(), host_only, name: name.into(), path: path.into(), secure }
    }

    #[derive(Clone, Default)]
    struct ContentsLog {
        listeners: Arc<Mutex<Vec<(BrowserContentsEvent, bool, BrowserContentsListener)>>>,
    }

    #[derive(Default)]
    struct ContentsState {
        destroyed: bool,
        url: String,
    }

    struct FakeContents {
        id: i64,
        state: Arc<Mutex<ContentsState>>,
        log: ContentsLog,
    }

    impl BrowserPermissionContents for FakeContents {
        fn contents_id(&self) -> i64 {
            self.id
        }
        fn is_destroyed(&self) -> bool {
            self.state.lock().unwrap().destroyed
        }
        fn get_url(&self) -> String {
            self.state.lock().unwrap().url.clone()
        }
        fn on(&mut self, event: BrowserContentsEvent, listener: BrowserContentsListener) {
            self.log.listeners.lock().unwrap().push((event, false, listener));
        }
        fn once(&mut self, event: BrowserContentsEvent, listener: BrowserContentsListener) {
            self.log.listeners.lock().unwrap().push((event, true, listener));
        }
        fn remove_listener(&mut self, event: BrowserContentsEvent, listener: BrowserContentsListener) {
            let mut listeners = self.log.listeners.lock().unwrap();
            listeners.retain(|(entry_event, _, entry_listener)| {
                !(*entry_event == event && *entry_listener == listener)
            });
        }
    }

    fn contents(id: i64, url: &str) -> (SharedPermissionContents, Arc<Mutex<ContentsState>>, ContentsLog) {
        let state = Arc::new(Mutex::new(ContentsState { destroyed: false, url: url.into() }));
        let log = ContentsLog::default();
        let handle = SharedPermissionContents::new(FakeContents {
            id,
            state: state.clone(),
            log: log.clone(),
        });
        (handle, state, log)
    }

    fn request_details(is_main_frame: bool) -> PermissionRequestDetails {
        PermissionRequestDetails {
            security_origin: None,
            requesting_url: "https://a.com/page".into(),
            media_types: None,
            external_url: None,
            is_main_frame,
        }
    }

    fn callback(log: Arc<Mutex<Vec<bool>>>) -> Box<dyn FnMut(bool) + Send> {
        Box::new(move |allowed| log.lock().unwrap().push(allowed))
    }

    #[derive(Clone, Default)]
    struct NoticesLog {
        entries: Arc<Mutex<Vec<String>>>,
    }

    struct FakeNotices {
        controls: bool,
        log: NoticesLog,
    }

    impl AgentBrowserNotices for FakeNotices {
        fn agent_controls(&mut self, _: &str) -> bool {
            self.controls
        }
        fn push_browser_notice(&mut self, browser_id: &str, message: &str) {
            self.log.entries.lock().unwrap().push(format!("notice:{browser_id}:{message}"));
        }
        fn record_browser_dialog_event(&mut self, browser_id: &str, event: &BrowserDialogEvent) {
            self.log.entries.lock().unwrap().push(format!(
                "event:{browser_id}:{}:{}:{:?}",
                event.kind, event.origin, event.message
            ));
        }
    }

    #[derive(Default)]
    struct FakeWindow {
        destroyed: bool,
        web_contents_destroyed: bool,
        sent: Arc<Mutex<Vec<(String, Value)>>>,
    }

    impl BrowserPermissionWindow for FakeWindow {
        fn is_destroyed(&self) -> bool {
            self.destroyed
        }
        fn web_contents_is_destroyed(&self) -> bool {
            self.web_contents_destroyed
        }
        fn send(&mut self, channel: &str, payload: Value) {
            self.sent.lock().unwrap().push((channel.to_string(), payload));
        }
    }

    #[core::prelude::v1::test]
    fn maps_requested_permissions() {
        assert_eq!(
            requested_permissions("media", &["audio".to_string()]),
            vec![BrowserSitePermission::Microphone]
        );
        assert_eq!(
            requested_permissions("media", &["video".to_string(), "audio".to_string()]),
            vec![BrowserSitePermission::Camera, BrowserSitePermission::Microphone]
        );
        assert!(requested_permissions("media", &["audio".to_string(), "screen".to_string()]).is_empty());
        assert!(requested_permissions("media", &[]).is_empty());
        assert_eq!(requested_permissions("geolocation", &[]), vec![BrowserSitePermission::Location]);
        assert_eq!(
            requested_permissions("clipboard-sanitized-write", &[]),
            vec![BrowserSitePermission::ClipboardWrite]
        );
        assert!(requested_permissions("unknown", &[]).is_empty());
    }

    #[core::prelude::v1::test]
    fn filters_site_cookies_by_domain_and_host_only() {
        let cookies = vec![
            cookie(".example.com", None, "a", "/", true),
            cookie("example.com", Some(true), "b", "/", true),
            cookie("sub.example.com", None, "c", "/", true),
            cookie("", None, "d", "/", true),
        ];
        let matched = site_cookies("https://sub.example.com/x", &cookies);
        assert_eq!(matched.iter().map(|value| value.name.as_str()).collect::<Vec<_>>(), vec!["a", "c"]);
        let matched = site_cookies("https://example.com", &cookies);
        assert_eq!(matched.iter().map(|value| value.name.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
    }

    #[core::prelude::v1::test]
    fn persists_records_and_forgets_visits() {
        let (mut store, dir) = store_with_dir("persist");
        store.record_browser_site_visit("https://a.com/x");
        let text = std::fs::read_to_string(dir.join("browser-sites.json")).unwrap();
        let parsed: Value = serde_json::from_str(&text).unwrap();
        let record = as_browser_site_record(&parsed[0]).unwrap();
        assert_eq!(record.origin, "https://a.com");
        assert!(record.last_visited_at > 0.0);

        let mut reloaded = BrowserSitesStore::new();
        reloaded.set_user_data_dir(dir.clone());
        assert!(reloaded.site_record("https://a.com").last_visited_at > 0.0);
        reloaded.forget_browser_site_visits().unwrap();
        let text = std::fs::read_to_string(dir.join("browser-sites.json")).unwrap();
        assert_eq!(text, "[]");

        store
            .set_permission("https://a.com", &[BrowserSitePermission::Camera], BrowserSiteSetting::Allow)
            .unwrap();
        store.record_browser_site_visit("https://b.com");
        store.forget_browser_site_visits().unwrap();
        let kept = store.site_record("https://a.com");
        assert_eq!(kept.last_visited_at, 0.0);
        assert_eq!(kept.permissions[&BrowserSitePermission::Camera], BrowserSiteSetting::Allow);
        let text = std::fs::read_to_string(dir.join("browser-sites.json")).unwrap();
        let parsed: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn caps_stored_sites_at_two_thousand() {
        let (mut store, dir) = store_with_dir("cap");
        let existing: Vec<Value> = (0..MAX_BROWSER_SITES)
            .map(|index| json!({"origin": format!("https://s{index}.com"), "lastVisitedAt": 1, "permissions": {}}))
            .collect();
        std::fs::write(dir.join("browser-sites.json"), serde_json::to_string(&existing).unwrap()).unwrap();
        store.record_browser_site_visit("https://new.com");
        let text = std::fs::read_to_string(dir.join("browser-sites.json")).unwrap();
        let parsed: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), MAX_BROWSER_SITES);
        // The load slice keeps the first 2000 entries and the save guard rejects
        // a 2001st record, so an existing origin is updated but nothing grows.
        store.record_browser_site_visit("https://s1999.com");
        let text = std::fs::read_to_string(dir.join("browser-sites.json")).unwrap();
        let parsed: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), MAX_BROWSER_SITES);
        assert!(as_browser_site_record(&parsed[1999]).unwrap().last_visited_at > 1.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn merges_sites_from_records_history_and_cookies() {
        let (mut store, dir) = store_with_dir("merge");
        store.record_browser_site_visit("https://b.com/first");
        store.set_data_provider(Arc::new(|| BrowserSitesData {
            history: vec![
                BrowserHistoryEntry { id: "h1".into(), url: "https://a.com/1".into(), title: "A".into(), favicon: None, visited_at: 5.0 },
                BrowserHistoryEntry { id: "h2".into(), url: "https://b.com/2".into(), title: "B".into(), favicon: None, visited_at: 9.0 },
                BrowserHistoryEntry { id: "h3".into(), url: "not a url".into(), title: "X".into(), favicon: None, visited_at: 1.0 },
            ],
            autoplay: BrowserAutoplay::Allow,
            sound: BrowserSound::Muted,
        }));
        let mut jar = FakeJar {
            cookies: vec![cookie(".a.com", None, "one", "/", true), cookie("b.com", None, "two", "/", true)],
            ..Default::default()
        };
        let sites = store.get_browser_sites(&mut jar).unwrap();
        assert_eq!(sites.iter().map(|site| site.site.origin.as_str()).collect::<Vec<_>>(), vec!["https://b.com", "https://a.com"]);
        assert!(sites[0].site.last_visited_at > 9.0);
        assert_eq!(sites[1].site.last_visited_at, 5.0);
        assert_eq!(sites[0].cookie_count, 1);
        assert_eq!(sites[1].cookie_count, 1);
        assert_eq!(
            store.browser_autoplay_policy("https://a.com"),
            BrowserAutoplayPolicy::NoUserGestureRequired
        );
        assert!(store.browser_sound_muted("https://a.com"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn updates_site_settings_and_reads_back() {
        let (mut store, dir) = store_with_dir("settings");
        let mut jar = FakeJar::default();
        let info = store
            .update_browser_site_permission("https://A.com/x", BrowserSitePermission::Fullscreen, BrowserSiteSetting::Block, &mut jar)
            .unwrap();
        assert_eq!(info.site.origin, "https://a.com");
        assert_eq!(info.site.permissions[&BrowserSitePermission::Fullscreen], BrowserSiteSetting::Block);
        assert_eq!(
            store.update_browser_site_permission("file:///x", BrowserSitePermission::Fullscreen, BrowserSiteSetting::Allow, &mut jar).unwrap_err(),
            "Invalid site"
        );
        store.update_browser_site_autoplay("https://a.com", BrowserSiteAutoplay::Block, &mut jar).unwrap();
        assert_eq!(store.site_record("https://a.com").autoplay, Some(BrowserSiteAutoplay::Block));
        assert_eq!(store.browser_autoplay_policy("https://a.com"), BrowserAutoplayPolicy::UserGestureRequired);
        store.update_browser_site_sound("https://a.com", BrowserSiteSound::Muted, &mut jar).unwrap();
        assert!(store.browser_sound_muted("https://a.com"));
        store.update_browser_site_sound("https://a.com", BrowserSiteSound::On, &mut jar).unwrap();
        assert!(!store.browser_sound_muted("https://a.com"));
        assert_eq!(store.get_browser_site("file:///x", &mut jar).unwrap_err(), "Invalid site");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn clears_site_storage() {
        let (mut store, dir) = store_with_dir("clear");
        let mut jar = FakeJar {
            cookies: vec![
                cookie(".a.com", Some(false), "one", "/x", true),
                cookie("a.com", Some(true), "two", "", false),
                cookie("b.com", None, "three", "/", true),
            ],
            ..Default::default()
        };
        let info = store.clear_browser_site_storage("https://a.com:8443/path", &mut jar).unwrap();
        assert_eq!(
            jar.removed,
            vec![
                ("https://a.com/x".to_string(), "one".to_string()),
                ("http://a.com/".to_string(), "two".to_string()),
            ]
        );
        assert_eq!(
            jar.cleared,
            vec![(
                vec!["https://a.com:8443".to_string()],
                vec!["cache".to_string()],
                "origin-in-all-contexts".to_string(),
            )]
        );
        assert_eq!(
            jar.cleared_storage,
            vec![(
                "https://a.com:8443".to_string(),
                vec![
                    "indexdb".to_string(),
                    "localstorage".to_string(),
                    "serviceworkers".to_string(),
                    "cachestorage".to_string(),
                    "filesystem".to_string(),
                ],
            )]
        );
        assert_eq!(info.cookie_count, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn opens_and_resolves_pending_requests() {
        let (mut store, dir) = store_with_dir("resolve");
        let (contents_handle, state, log) = contents(7, "https://a.com/page");
        let callback_log = Arc::new(Mutex::new(Vec::new()));
        let mut browser_id_for = |_: &mut dyn BrowserPermissionContents| Some("b1".to_string());
        store.handle_permission_request(
            contents_handle,
            "fullscreen",
            &request_details(true),
            callback(callback_log.clone()),
            &mut browser_id_for,
        );
        let requests = store.permission_requests();
        assert_eq!(requests.len(), 1);
        let request = &store.pending[0].1.request;
        assert!(request.request_id.starts_with("permission-"));
        assert_eq!(store.pending[0].1.key, "7:true:https://a.com:fullscreen");
        assert!(store.should_prevent_contents_input("b1"));
        assert!(!store.should_prevent_contents_input("b2"));
        let registered = log.listeners.lock().unwrap().clone();
        assert_eq!(registered.len(), 5);

        let request_id = request.request_id.clone();
        store
            .set_permission("https://a.com", &[BrowserSitePermission::Fullscreen], BrowserSiteSetting::Allow)
            .unwrap();
        assert!(store.pending.is_empty());
        assert_eq!(*callback_log.lock().unwrap(), vec![true]);
        let remaining = log.listeners.lock().unwrap().clone();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.iter().all(|(event, _, listener)| {
            matches!(event, BrowserContentsEvent::BeforeInput | BrowserContentsEvent::BeforeMouse)
                && matches!(listener, BrowserContentsListener::BlockInput(id) if id == "b1")
        }));
        assert_eq!(store.site_record("https://a.com").permissions[&BrowserSitePermission::Fullscreen], BrowserSiteSetting::Allow);
        assert!(!store.resolve_permission_request(&request_id, BrowserPermissionDecision::Block));
        assert_eq!(state.lock().unwrap().url, "https://a.com/page");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn resolves_allow_once_without_saving_and_blocks_on_destroyed_contents() {
        let mut store = BrowserSitesStore::new();
        let (contents_handle, state, _) = contents(1, "https://a.com/page");
        let callback_log = Arc::new(Mutex::new(Vec::new()));
        let mut browser_id_for = |_: &mut dyn BrowserPermissionContents| Some("b1".to_string());
        store.handle_permission_request(
            contents_handle,
            "fullscreen",
            &request_details(true),
            callback(callback_log.clone()),
            &mut browser_id_for,
        );
        let request_id = store.pending[0].0.clone();
        assert!(store.resolve_permission_request(&request_id, BrowserPermissionDecision::AllowOnce));
        assert_eq!(*callback_log.lock().unwrap(), vec![true]);
        assert!(store.site_record("https://a.com").permissions.is_empty());

        let (contents_handle, state, _) = contents(2, "https://a.com/page");
        let callback_log = Arc::new(Mutex::new(Vec::new()));
        store.handle_permission_request(
            contents_handle,
            "fullscreen",
            &request_details(true),
            callback(callback_log.clone()),
            &mut browser_id_for,
        );
        state.lock().unwrap().destroyed = true;
        let request_id = store.pending[0].0.clone();
        assert!(store.resolve_permission_request(&request_id, BrowserPermissionDecision::Block));
        assert_eq!(*callback_log.lock().unwrap(), vec![false]);
        assert!(store.site_record("https://a.com").permissions.is_empty());
    }

    #[core::prelude::v1::test]
    fn dedupes_by_key_and_caps_callbacks() {
        let mut store = BrowserSitesStore::new();
        let (contents_handle, _, _) = contents(3, "https://a.com/page");
        let callback_log = Arc::new(Mutex::new(Vec::new()));
        let mut browser_id_for = |_: &mut dyn BrowserPermissionContents| Some("b1".to_string());
        for _ in 0..(MAX_PENDING_CALLBACKS + 1) {
            store.handle_permission_request(
                contents_handle.clone(),
                "fullscreen",
                &request_details(true),
                callback(callback_log.clone()),
                &mut browser_id_for,
            );
        }
        assert_eq!(store.pending.len(), 1);
        assert_eq!(store.pending[0].1.callbacks.len(), MAX_PENDING_CALLBACKS);
        assert_eq!(*callback_log.lock().unwrap(), vec![false]);
        let request_id = store.pending[0].0.clone();
        store.resolve_permission_request(&request_id, BrowserPermissionDecision::AllowOnce);
        let results = callback_log.lock().unwrap().clone();
        assert_eq!(results.len(), MAX_PENDING_CALLBACKS + 1);
        assert_eq!(results[0], false);
        assert!(results[1..].iter().all(|value| *value));
    }

    #[core::prelude::v1::test]
    fn caps_pending_requests_at_sixty_four() {
        let mut store = BrowserSitesStore::new();
        let mut browser_id_for = |_: &mut dyn BrowserPermissionContents| Some("b1".to_string());
        for index in 0..MAX_PENDING_PERMISSION_REQUESTS {
            let (contents_handle, _, _) = contents(index as i64, "https://a.com/page");
            store.handle_permission_request(
                contents_handle,
                "fullscreen",
                &request_details(true),
                callback(Arc::new(Mutex::new(Vec::new()))),
                &mut browser_id_for,
            );
        }
        assert_eq!(store.pending.len(), MAX_PENDING_PERMISSION_REQUESTS);
        let (contents_handle, _, _) = contents(999, "https://a.com/page");
        let callback_log = Arc::new(Mutex::new(Vec::new()));
        store.handle_permission_request(
            contents_handle,
            "fullscreen",
            &request_details(true),
            callback(callback_log.clone()),
            &mut browser_id_for,
        );
        assert_eq!(store.pending.len(), MAX_PENDING_PERMISSION_REQUESTS);
        assert_eq!(*callback_log.lock().unwrap(), vec![false]);
    }

    #[core::prelude::v1::test]
    fn navigation_cancels_only_matching_requests() {
        let mut store = BrowserSitesStore::new();
        let mut browser_id_for = |_: &mut dyn BrowserPermissionContents| Some("b1".to_string());
        let (contents_handle, _, _) = contents(4, "https://a.com/page");
        store.handle_permission_request(
            contents_handle,
            "fullscreen",
            &request_details(true),
            callback(Arc::new(Mutex::new(Vec::new()))),
            &mut browser_id_for,
        );
        let request_id = store.pending[0].0.clone();
        store.navigate_permission_request(&request_id, &NavigationEvent { is_same_document: true, is_main_frame: Some(false) });
        assert_eq!(store.pending.len(), 1);
        store.navigate_permission_request(&request_id, &NavigationEvent { is_same_document: false, is_main_frame: Some(false) });
        assert_eq!(store.pending.len(), 1);
        store.navigate_permission_request(&request_id, &NavigationEvent { is_same_document: false, is_main_frame: None });
        assert_eq!(store.pending.len(), 0);

        let (contents_handle, _, _) = contents(5, "https://a.com/page");
        store.handle_permission_request(
            contents_handle,
            "fullscreen",
            &request_details(false),
            callback(Arc::new(Mutex::new(Vec::new()))),
            &mut browser_id_for,
        );
        let request_id = store.pending[0].0.clone();
        store.navigate_permission_request(&request_id, &NavigationEvent { is_same_document: false, is_main_frame: Some(false) });
        assert_eq!(store.pending.len(), 0);
    }

    #[core::prelude::v1::test]
    fn checks_permission_policy() {
        let (mut store, dir) = store_with_dir("check");
        let details = PermissionCheckDetails {
            security_origin: Some("https://a.com".into()),
            requesting_origin: "https://other.com".into(),
            media_type: None,
        };
        assert!(!store.check_permission("fullscreen", &details));
        store
            .set_permission("https://a.com", &[BrowserSitePermission::Fullscreen], BrowserSiteSetting::Allow)
            .unwrap();
        assert!(store.check_permission("fullscreen", &details));
        let media = PermissionCheckDetails {
            security_origin: None,
            requesting_origin: "https://a.com".into(),
            media_type: Some("audio".into()),
        };
        store
            .set_permission("https://a.com", &[BrowserSitePermission::Microphone], BrowserSiteSetting::Allow)
            .unwrap();
        assert!(store.check_permission("media", &media));
        let screen = PermissionCheckDetails { media_type: Some("screen".into()), ..media };
        assert!(!store.check_permission("media", &screen));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn notes_denied_permissions() {
        let mut store = BrowserSitesStore::new();
        let log = NoticesLog::default();
        store.set_agent_notices(Some(Box::new(FakeNotices { controls: true, log: log.clone() })));
        let mut browser_id_for = |_: &mut dyn BrowserPermissionContents| Some("b1".to_string());

        let (contents_handle, _, _) = contents(1, "https://a.com/page");
        store.handle_permission_request(
            contents_handle,
            "display-capture",
            &request_details(true),
            callback(Arc::new(Mutex::new(Vec::new()))),
            &mut browser_id_for,
        );
        let entries = log.entries.lock().unwrap().clone();
        assert!(entries[0].starts_with("notice:b1:The page asked to capture the screen"));
        assert!(entries[1].starts_with("event:b1:screen-capture:https://a.com"));

        let long_url = format!("https://a.com/{}", "x".repeat(300));
        let mut details = request_details(true);
        details.external_url = Some(long_url);
        let (contents_handle, _, _) = contents(2, "https://a.com/page");
        store.handle_permission_request(
            contents_handle,
            "openExternal",
            &details,
            callback(Arc::new(Mutex::new(Vec::new()))),
            &mut browser_id_for,
        );
        let entries = log.entries.lock().unwrap().clone();
        assert!(entries[2].contains("https: links are blocked"));
        assert!(entries[2].contains('…'));
        assert!(entries[3].starts_with("event:b1:external-app"));

        let mut details = request_details(true);
        details.media_types = None;
        let (contents_handle, _, _) = contents(3, "https://a.com/page");
        store.handle_permission_request(
            contents_handle,
            "media",
            &details,
            callback(Arc::new(Mutex::new(Vec::new()))),
            &mut browser_id_for,
        );
        assert_eq!(log.entries.lock().unwrap().len(), 4);
        details.media_types = Some(vec![]);
        let (contents_handle, _, _) = contents(4, "https://a.com/page");
        store.handle_permission_request(
            contents_handle,
            "media",
            &details,
            callback(Arc::new(Mutex::new(Vec::new()))),
            &mut browser_id_for,
        );
        assert_eq!(log.entries.lock().unwrap().len(), 6);
    }

    #[core::prelude::v1::test]
    fn pushes_agent_notices_with_events() {
        let log = NoticesLog::default();
        let mut notices = FakeNotices { controls: true, log: log.clone() };
        push_agent_browser_notice(&mut notices, None, "x", None);
        assert!(log.entries.lock().unwrap().is_empty());
        push_agent_browser_notice(&mut notices, Some("b1"), "hello", None);
        push_agent_browser_notice(
            &mut notices,
            Some("b1"),
            "with event",
            Some(&BrowserDialogEvent { kind: "screen-capture".into(), origin: "https://a.com".into(), ..Default::default() }),
        );
        let entries = log.entries.lock().unwrap().clone();
        assert_eq!(entries[0], "notice:b1:hello");
        assert_eq!(entries[1], "notice:b1:with event");
        assert!(entries[2].starts_with("event:b1:screen-capture:https://a.com"));
        let mut blocked = FakeNotices { controls: false, log: log.clone() };
        push_agent_browser_notice(&mut blocked, Some("b1"), "no", None);
        assert_eq!(log.entries.lock().unwrap().len(), 3);
    }

    #[core::prelude::v1::test]
    fn permission_answers_enqueue_browser_scoped_download_attribution() {
        let mut store = BrowserSitesStore::new();
        let browser_id = format!("permission-download-{}", uuid_v4_string());
        let mut browser_id_for = |_: &mut dyn BrowserPermissionContents| Some(browser_id.clone());
        let (contents_handle, _, _) = contents(6, "https://a.com/page");
        store.handle_permission_request(
            contents_handle, "fullscreen", &request_details(true), callback(Arc::new(Mutex::new(Vec::new()))), &mut browser_id_for,
        );
        let request_id = store.pending[0].0.clone();
        assert!(store.resolve_permission_request(&request_id, BrowserPermissionDecision::AllowOnce));
        assert!(!store.resolve_permission_request(&request_id, BrowserPermissionDecision::AllowOnce));
        let inbox = super::super::live::browser_control_input_inbox();
        let mut events = inbox.lock().unwrap();
        let matching = events.iter().filter(|event| event.tab_id == browser_id).collect::<Vec<_>>();
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].kind, "permission-answer");
        events.retain(|event| event.tab_id != browser_id);
    }

    #[core::prelude::v1::test]
    fn notifies_answer_listeners_and_publishes_requests() {
        let mut store = BrowserSitesStore::new();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let listener = {
            let seen = seen.clone();
            Arc::new(move |browser_id: &str| seen.lock().unwrap().push(browser_id.to_string()))
                as Arc<dyn Fn(&str) + Send + Sync>
        };
        let id = store.add_answer_listener(listener);
        let sent = Arc::new(Mutex::new(Vec::new()));
        let window = FakeWindow { sent: sent.clone(), ..Default::default() };
        let handle = SharedPermissionWindow::new(window);
        store.set_permission_host(Arc::new(move || Some(handle.clone())));
        let (contents_handle, _, _) = contents(6, "https://a.com/page");
        let mut browser_id_for = |_: &mut dyn BrowserPermissionContents| Some("b1".to_string());
        store.handle_permission_request(
            contents_handle,
            "fullscreen",
            &request_details(true),
            callback(Arc::new(Mutex::new(Vec::new()))),
            &mut browser_id_for,
        );
        assert_eq!(sent.lock().unwrap().len(), 1);
        assert_eq!(sent.lock().unwrap()[0].0, "kimi:browser-permission-requests");
        assert_eq!(sent.lock().unwrap()[0].1[0]["origin"], "https://a.com");
        let request_id = store.pending[0].0.clone();
        store.resolve_permission_request(&request_id, BrowserPermissionDecision::AllowOnce);
        assert_eq!(*seen.lock().unwrap(), vec!["b1".to_string()]);
        store.remove_answer_listener(id);
        let (contents_handle, _, _) = contents(7, "https://a.com/page");
        store.handle_permission_request(
            contents_handle,
            "fullscreen",
            &request_details(true),
            callback(Arc::new(Mutex::new(Vec::new()))),
            &mut browser_id_for,
        );
        let request_id = store.pending[0].0.clone();
        store.resolve_permission_request(&request_id, BrowserPermissionDecision::AllowOnce);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[derive(Default)]
    struct FakeSession {
        check: Option<Box<dyn Fn(&str, &PermissionCheckDetails) -> bool + Send>>,
        request: Option<
            Box<
                dyn FnMut(SharedPermissionContents, &str, &PermissionRequestDetails, Box<dyn FnMut(bool) + Send>)
                    + Send,
            >,
        >,
    }

    impl BrowserPermissionSession for FakeSession {
        fn set_permission_check_handler(&mut self, handler: Box<dyn Fn(&str, &PermissionCheckDetails) -> bool + Send>) {
            self.check = Some(handler);
        }
        fn set_permission_request_handler(
            &mut self,
            handler: Box<
                dyn FnMut(SharedPermissionContents, &str, &PermissionRequestDetails, Box<dyn FnMut(bool) + Send>)
                    + Send,
            >,
        ) {
            self.request = Some(handler);
        }
    }

    #[core::prelude::v1::test]
    fn configures_permission_handlers() {
        let _guard = test_lock();
        reset_browser_sites_for_test();
        let dir = temp_dir("configure");
        let _ = std::fs::create_dir_all(&dir);
        configure_browser_sites_user_data_dir(dir.clone());
        let mut session = FakeSession::default();
        configure_browser_site_permissions_with_browser_ids(
            &mut session,
            Arc::new(|| None),
            Box::new(|_: &mut dyn BrowserPermissionContents| Some("b1".to_string())),
        );
        let check = session.check.as_ref().unwrap();
        assert!(!check("fullscreen", &PermissionCheckDetails::default()));
        browser_sites_state()
            .lock()
            .unwrap()
            .set_permission("https://a.com", &[BrowserSitePermission::Fullscreen], BrowserSiteSetting::Allow)
            .unwrap();
        assert!(check(
            "fullscreen",
            &PermissionCheckDetails { requesting_origin: "https://a.com".into(), ..Default::default() }
        ));
        let mut request = session.request.take().unwrap();
        let (contents_handle, _, _) = contents(8, "https://b.com/page");
        let callback_log = Arc::new(Mutex::new(Vec::new()));
        request(
            contents_handle,
            "fullscreen",
            &PermissionRequestDetails { requesting_url: "https://b.com/page".into(), ..Default::default() },
            callback(callback_log.clone()),
        );
        let requests = get_browser_permission_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].browser_id, "b1");
        assert_eq!(requests[0].origin, "https://b.com");
        assert!(resolve_browser_permission_request(&requests[0].request_id, BrowserPermissionDecision::AllowOnce));
        assert_eq!(*callback_log.lock().unwrap(), vec![true]);
        reset_browser_sites_for_test();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
