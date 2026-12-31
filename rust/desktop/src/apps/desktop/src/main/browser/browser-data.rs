//! Port of `apps/desktop/src/main/browser/browser-data.ts` (770 lines).
//!
//! The history/download record store, the bounded file-check scheduler, the
//! download retry claims and the open/show download dialogs over injectable
//! host seams. Electron's `DownloadItem`, `Session`, `Shell`,
//! `MessageBoxOptions`, `node:fs/promises`, `setTimeout` and the `ui-state.ts`
//! preference/record store have no Rust twin, so each becomes a trait here:
//! [`BrowserDataHost`], [`DownloadItemHandle`], [`BrowserDownloadSession`],
//! [`BrowserDownloadShell`], [`BrowserDownloadDialogs`], [`BrowserDataTimers`],
//! [`BrowserDataClock`] and [`BrowserFileSystem`]. [`BrowserDataStore`] owns the
//! module-level state those functions share.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use crate::apps::desktop::src::main::browser::agent_downloads::{
    downloads_access_from_error, resolve_agent_download_location,
    BrowserDownloadsAccess as AgentBrowserDownloadsAccess,
};
use crate::apps::desktop::src::main::browser::browser_user_agent::{
    default_browser_user_agent, reset_custom_browser_user_agent_cache,
};
use crate::apps::desktop::src::main::diagnostics::track::uuid_v4_string;
use crate::apps::desktop::src::main::home::kimi_home;
use crate::apps::desktop::src::shared::browser_autoplay::{is_browser_autoplay, BrowserAutoplay};
use crate::apps::desktop::src::shared::browser_data_records::{
    as_browser_download_entry, as_browser_history_entry, persistable_browser_favicon,
    BrowserDownloadRecord, BrowserDownloadResume, BrowserHistoryEntry, BROWSER_DOWNLOAD_URL_CHAIN_MAX,
    BROWSER_RECORD_FILENAME_MAX, BROWSER_RECORD_PATH_MAX, BROWSER_RECORD_TITLE_MAX, BROWSER_RECORD_URL_MAX,
};
use crate::apps::desktop::src::shared::browser_search::is_browser_search_engine;
use crate::apps::desktop::src::shared::browser_sound::{is_browser_sound, BrowserSound};
use crate::apps::desktop::src::shared::browser_user_agent::{
    browser_user_agent_saved_presets_from, is_browser_custom_user_agent,
    is_browser_user_agent_saved_presets, BrowserUserAgentSavedPreset,
};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-data.ts";
pub const TS_LINES: usize = 770;

pub const TS_FUNCTIONS: &[&str] = &["onBrowserDownloadsChanged", "flushBrowserRecords", "configureBrowserDownloadsDirectory", "browserAgentDownloadLocation", "ensureBrowserDownloadsAccess", "noteBrowserDownloadsFailure", "checkBrowserDownloadsAccess", "setBrowserAgentDownloadDirectory", "getBrowserData", "getBrowserDownloads", "updateBrowserPreferences", "recordBrowserHistory", "updateBrowserHistoryFavicon", "trackBrowserDownload", "relocateBrowserDownload", "clearBrowserHistory", "clearBrowserDownloads", "removeBrowserDownload", "getBrowserDownloadItems", "controlBrowserDownload", "retryBrowserDownload", "claimBrowserDownloadRetry", "refreshBrowserDownloadFiles", "readBrowserDownloads", "isExecutableDownload", "openBrowserDownload", "getBrowserFileCheckStateForTest", "resetBrowserDataForTest"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserDownloadRetry", "interface"),
    ("BrowserDownloadRetryDeps", "interface"),
    ("BrowserDownloadDialogStrings", "interface"),
    ("BrowserDownloadOpenDeps", "interface"),
    ("FileProbe", "type"),
    ("FileStatResult", "type"),
    ("PendingRetry", "type"),
    ("onBrowserDownloadsChanged", "function"),
    ("flushBrowserRecords", "function"),
    ("configureBrowserDownloadsDirectory", "function"),
    ("browserAgentDownloadLocation", "function"),
    ("ensureBrowserDownloadsAccess", "function"),
    ("noteBrowserDownloadsFailure", "function"),
    ("checkBrowserDownloadsAccess", "function"),
    ("setBrowserAgentDownloadDirectory", "function"),
    ("getBrowserData", "function"),
    ("getBrowserDownloads", "function"),
    ("updateBrowserPreferences", "function"),
    ("recordBrowserHistory", "function"),
    ("updateBrowserHistoryFavicon", "function"),
    ("trackBrowserDownload", "function"),
    ("relocateBrowserDownload", "function"),
    ("clearBrowserHistory", "function"),
    ("clearBrowserDownloads", "function"),
    ("removeBrowserDownload", "function"),
    ("getBrowserDownloadItems", "function"),
    ("controlBrowserDownload", "function"),
    ("retryBrowserDownload", "function"),
    ("claimBrowserDownloadRetry", "function"),
    ("refreshBrowserDownloadFiles", "function"),
    ("readBrowserDownloads", "function"),
    ("isExecutableDownload", "function"),
    ("openBrowserDownload", "function"),
    ("getBrowserFileCheckStateForTest", "function"),
    ("resetBrowserDataForTest", "function"),
];

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

pub const MAX_HISTORY: usize = 200;
pub const MAX_DOWNLOADS: usize = 100;
pub const DOWNLOAD_PROGRESS_INTERVAL_MS: i64 = 200;
pub const DOWNLOAD_FILE_CHECK_TIMEOUT_MS: i64 = 1_000;
pub const BACKGROUND_FILE_CHECK_SLOTS: usize = 2;
pub const BACKGROUND_FS_CALL_LIMIT: usize = 3;
pub const MAX_OUTSTANDING_FS_CALLS: usize = 6;
pub const IDENTITY_PROBE_CALLS: usize = 3;
pub const DOWNLOAD_RETRY_CLAIM_MS: i64 = 60_000;
pub const OPEN_ERROR_DETAIL_MAX: usize = 300;
pub const RECORDS_SAVE_DELAY_MS: i64 = 250;
pub const HISTORY_DEDUPE_WINDOW_MS: f64 = 5_000.0;
pub const BROWSER_AGENT_DOWNLOAD_LIMIT_MAX: i64 = i64::MAX;

/// `BROWSER_HISTORY_BYTES_MAX` / `BROWSER_DOWNLOAD_BYTES_MAX` from
/// `apps/desktop/src/main/app/ui-state.ts`.
pub const BROWSER_HISTORY_BYTES_MAX: usize = 384 * 1_024;
pub const BROWSER_DOWNLOAD_BYTES_MAX: usize = 128 * 1_024;

pub const BROWSER_DOWNLOAD_STATES: &[&str] = &["progressing", "completed", "cancelled", "interrupted"];

// ---------------------------------------------------------------------------
// Shared record shapes (shared/browser-data.ts, shared/browser-data-records.ts)
// ---------------------------------------------------------------------------

/// `BrowserDownloadsAccessSchema`: `'unknown' | 'granted' | 'denied'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserDownloadsAccess {
    Unknown,
    Granted,
    Denied,
}

impl BrowserDownloadsAccess {
    pub fn as_str(self) -> &'static str {        match self {
            Self::Unknown => "unknown",
            Self::Granted => "granted",
            Self::Denied => "denied",
        }
    }

    /// `getBrowserDownloadsAccess`: only `granted` / `denied` are stored.
    pub fn from_stored(value: &Value) -> Self {
        match value.as_str() {
            Some("granted") => Self::Granted,
            Some("denied") => Self::Denied,
            _ => Self::Unknown,
        }
    }

    pub fn from_agent(access: AgentBrowserDownloadsAccess) -> Self {
        match access {
            AgentBrowserDownloadsAccess::Granted => Self::Granted,
            AgentBrowserDownloadsAccess::Denied => Self::Denied,
        }
    }
}

impl Default for BrowserDownloadsAccess {
    fn default() -> Self {
        Self::Unknown
    }
}

/// `BrowserAgentDownloadLocationSchema`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserAgentDownloadLocationRecord {
    pub path: String,
    pub custom: bool,
    pub fallback: bool,
    pub access: BrowserDownloadsAccess,
}

/// `BrowserPreferencesSchema`.
#[derive(Clone, Debug, )]
pub struct BrowserPreferences {
    pub agentControl: bool,
    pub subagentControl: bool,
    pub agentLocalFiles: bool,
    pub searchEngine: String,
    pub autoplay: String,
    pub sound: String,
    pub askWhereToSave: bool,
    pub defaultZoomFactor: f64,
    pub customUserAgent: Option<String>,
    pub userAgentPresets: Vec<BrowserUserAgentSavedPreset>,
    pub agentDownloadDirectory: Option<String>,
    /// Absent (schema default), `Some(None)` (`null`: no limit) or a byte count.
    pub agentDownloadLimitBytes: Option<Option<i64>>,
}

impl BrowserPreferences {
    /// `getBrowserPreferences` defaults.
    pub fn defaults() -> Self {
        Self {
            agentControl: true,
            subagentControl: false,
            agentLocalFiles: false,
            searchEngine: "google".to_string(),
            autoplay: "block".to_string(),
            sound: "muted".to_string(),
            askWhereToSave: true,
            defaultZoomFactor: 1.0,
            customUserAgent: None,
            userAgentPresets: Vec::new(),
            agentDownloadDirectory: None,
            agentDownloadLimitBytes: None,
        }
    }

    pub fn autoplay_value(&self) -> BrowserAutoplay {
        match self.autoplay.as_str() {
            "allow" => BrowserAutoplay::Allow,
            _ => BrowserAutoplay::Block,
        }
    }

    pub fn sound_value(&self) -> BrowserSound {
        match self.sound.as_str() {
            "on" => BrowserSound::On,
            _ => BrowserSound::Muted,
        }
    }
}

/// `BrowserPreferencesPatchSchema` partial: absent keys stay `None`
/// (`Option<Option<_>>` distinguishes an explicit `null`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserPreferencesPatch {
    pub agentControl: Option<bool>,
    pub subagentControl: Option<bool>,
    pub agentLocalFiles: Option<bool>,
    pub searchEngine: Option<String>,
    pub autoplay: Option<String>,
    pub sound: Option<String>,
    pub askWhereToSave: Option<bool>,
    pub defaultZoomFactor: Option<f64>,
    pub customUserAgent: Option<Option<String>>,
    pub userAgentPresets: Option<Value>,
    pub agentDownloadDirectory: Option<Value>,
    pub agentDownloadLimitBytes: Option<Option<i64>>,
}

/// `BrowserDataSnapshot`.
#[derive(Clone, Debug)]
pub struct BrowserDataSnapshot {
    pub history: Vec<BrowserHistoryEntry>,
    pub preferences: BrowserPreferences,
    pub defaultUserAgent: String,
    pub agentDownloads: Option<BrowserAgentDownloadLocationRecord>,
}

/// `BrowserDownloadEntry` (a record without the `resume` metadata).
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDownloadEntry {
    pub id: String,
    pub url: String,
    pub urlTruncated: Option<bool>,
    pub filename: String,
    pub savePath: Option<String>,
    pub pathTruncated: Option<bool>,
    pub state: String,
    pub startedAt: f64,
    pub endedAt: Option<f64>,
    pub receivedBytes: f64,
    pub totalBytes: f64,
}

impl BrowserDownloadEntry {
    pub fn from_record(record: &BrowserDownloadRecord) -> Self {
        Self {
            id: record.id.clone(),
            url: record.url.clone(),
            urlTruncated: record.url_truncated,
            filename: record.filename.clone(),
            savePath: record.save_path.clone(),
            pathTruncated: record.path_truncated,
            state: record.state.clone(),
            startedAt: record.started_at,
            endedAt: record.ended_at,
            receivedBytes: record.received_bytes,
            totalBytes: record.total_bytes,
        }
    }
}

/// `BrowserDownloadItem` = the public entry plus the live-only fields.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDownloadItem {
    pub id: String,
    pub url: String,
    pub url_truncated: Option<bool>,
    pub filename: String,
    pub save_path: Option<String>,
    pub path_truncated: Option<bool>,
    pub state: String,
    pub started_at: f64,
    pub ended_at: Option<f64>,
    pub received_bytes: f64,
    pub total_bytes: f64,
    pub file_missing: Option<bool>,
    pub active: Option<bool>,
    pub resumable: Option<bool>,
    pub speed: Option<f64>,
}

/// `BrowserDownloadAction & { action: 'open' | 'show' }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserDownloadOpenRequest {
    pub id: String,
    pub action: String,
}

/// `BrowserDownloadControl`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserDownloadControl {
    pub id: String,
    pub action: String,
}

/// The TS `FileProbe`: one settled `stat` + `lstat` + `realpath` triple.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileProbe {
    pub stats: BrowserFileStats,
    pub link: Option<BrowserFileStats>,
    pub real: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatKind {
    File,
    Directory,
    Symlink,
    Other,
}

/// The `Stats` slice these functions read (`isFile` / `isDirectory` /
/// `isSymbolicLink` and the numbers `sameFile` compares).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrowserFileStats {
    pub kind: FileStatKind,
    pub dev: f64,
    pub ino: f64,
    pub mode: u32,
    pub size: f64,
    pub mtimeMs: f64,
    pub ctimeMs: f64,
}

impl Default for BrowserFileStats {
    fn default() -> Self {
        Self { kind: FileStatKind::Other, dev: 0.0, ino: 0.0, mode: 0, size: 0.0, mtimeMs: 0.0, ctimeMs: 0.0 }
    }
}

impl BrowserFileStats {
    pub fn isFile(&self) -> bool {
        self.kind == FileStatKind::File
    }

    pub fn isDirectory(&self) -> bool {
        self.kind == FileStatKind::Directory
    }

    pub fn isSymbolicLink(&self) -> bool {
        self.kind == FileStatKind::Symlink
    }

    /// Build the TS `Stats` slice; Windows probes fill volume/file IDs from the open handle.
    pub fn from_metadata(metadata: &std::fs::Metadata) -> Self {
        let kind = if metadata.file_type().is_symlink() {
            FileStatKind::Symlink
        } else if metadata.is_file() {
            FileStatKind::File
        } else if metadata.is_dir() {
            FileStatKind::Directory
        } else {
            FileStatKind::Other
        };
        #[cfg(unix)]
        let (dev, ino, mode, mtime_ms, ctime_ms) = {
            use std::os::unix::fs::MetadataExt;
            (
                metadata.dev() as f64,
                metadata.ino() as f64,
                metadata.mode(),
                metadata.mtime() as f64 * 1_000.0 + metadata.mtime_nsec() as f64 / 1_000_000.0,
                metadata.ctime() as f64 * 1_000.0 + metadata.ctime_nsec() as f64 / 1_000_000.0,
            )
        };
        #[cfg(not(unix))]
        let (dev, ino, mode, mtime_ms, ctime_ms) = {
            let time_ms = |time: std::io::Result<std::time::SystemTime>| {
                time.ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|duration| duration.as_secs_f64() * 1_000.0)
                    .unwrap_or(0.0)
            };
            let mode = if metadata.permissions().readonly() { 0o444 } else { 0o644 };
            (0.0, 0.0, mode, time_ms(metadata.modified()), time_ms(metadata.created()))
        };
        Self { kind, dev, ino, mode, size: metadata.len() as f64, mtimeMs: mtime_ms, ctimeMs: ctime_ms }
    }
}

/// A rejected filesystem call: only the `code` is read (`ENOENT`, `ENOTDIR`,
/// `EPERM`, `EACCES`, `EROFS`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsError {
    pub code: Option<String>,
}

impl FsError {
    pub fn new(code: &str) -> Self {
        Self { code: Some(code.to_string()) }
    }

    pub fn from_io(error: &std::io::Error) -> Self {
        let code = match error.kind() {
            std::io::ErrorKind::NotFound => Some("ENOENT".to_string()),
            std::io::ErrorKind::PermissionDenied => Some("EACCES".to_string()),
            std::io::ErrorKind::AlreadyExists => Some("EEXIST".to_string()),
            _ => error.raw_os_error().and_then(raw_error_code),
        };
        Self { code }
    }

    pub fn code_str(&self) -> Option<&str> {
        self.code.as_deref()
    }
}

/// The errno names this module inspects (unix values; Windows relies on the
/// `io::ErrorKind` mapping in [`FsError::from_io`]).
fn raw_error_code(raw: i32) -> Option<String> {
    let name = match raw {
        2 => "ENOENT",
        13 => "EACCES",
        20 => "ENOTDIR",
        1 => "EPERM",
        30 => "EROFS",
        5 => "EIO",
        28 => "ENOSPC",
        17 => "EEXIST",
        _ => return None,
    };
    Some(name.to_string())
}

/// `FileStatResult = FileProbe | { error }`.
#[derive(Clone, Debug, PartialEq)]
pub enum FileStatResult {
    Probe(FileProbe),
    Error(FsError),
}

/// `PendingRetry`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PendingRetry {
    pub id: String,
    pub urls: HashSet<String>,
    pub save_path: Option<String>,
    pub resume: bool,
    pub expires: f64,
}

/// `BrowserDownloadRetry`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserDownloadRetry {
    pub id: String,
    pub savePath: Option<String>,
    pub resume: bool,
}

/// `createInterruptedDownload` options.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InterruptedDownloadOptions {
    pub path: String,
    pub urlChain: Vec<String>,
    pub mimeType: Option<String>,
    pub offset: f64,
    pub length: f64,
    pub lastModified: Option<String>,
    pub eTag: Option<String>,
    pub startTime: f64,
}

/// `BrowserDownloadDialogStrings`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDownloadDialogStrings {
    pub openDialog: OpenDialogStrings,
    pub blockedDialog: BlockedDialogStrings,
    pub openFailedDialog: OpenFailedDialogStrings,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenDialogStrings {
    pub title: String,
    pub message: String,
    pub detail: String,
    pub open: String,
    pub cancel: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockedDialogStrings {
    pub title: String,
    pub message: String,
    pub detail: String,
    pub showInFolder: String,
    pub ok: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenFailedDialogStrings {
    pub title: String,
    pub message: String,
    pub detail: String,
    pub unavailable: String,
    pub changed: String,
    pub ok: String,
}

/// `MessageBoxOptions` (the fields `openBrowserDownload` sets).
#[derive(Clone, Debug, PartialEq)]
pub struct MessageBoxOptions {
    pub kind: String,
    pub title: String,
    pub message: String,
    pub detail: String,
    pub buttons: Vec<String>,
    pub defaultId: i64,
    pub cancelId: i64,
    pub noLink: bool,
}

// ---------------------------------------------------------------------------
// Host seams
// ---------------------------------------------------------------------------

/// `ui-state.ts` preference/record/access persistence.
pub trait BrowserDataHost {
    fn preferences(&self) -> BrowserPreferences;
    fn save_preferences(&self, preferences: &BrowserPreferences);
    fn records(&self) -> (Vec<BrowserHistoryEntry>, Vec<BrowserDownloadRecord>);
    fn save_records(&self, history: &[BrowserHistoryEntry], downloads: &[BrowserDownloadRecord]);
    fn save_records_checked(&self, history: &[BrowserHistoryEntry], downloads: &[BrowserDownloadRecord]) -> Result<(), String> {
        self.save_records(history, downloads);
        Ok(())
    }
    fn downloads_access(&self) -> BrowserDownloadsAccess;
    fn save_downloads_access(&self, access: BrowserDownloadsAccess);
}

/// `ui-state.ts` persistence shared with the native settings surface.
#[derive(Clone, Debug, Default)]
pub struct UiStateBrowserDataHost;

impl UiStateBrowserDataHost {
    pub fn state_path() -> std::path::PathBuf {
        crate::apps::desktop::src::main::app::ui_state::default_ui_state_file()
    }

    fn read_state(&self) -> Map<String, Value> {
        std::fs::read_to_string(Self::state_path())
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default()
    }

    /// `writeUiState`: merge the patch into the existing object; keys listed in
    /// `remove` are dropped (JSON.stringify drops `undefined`).
    fn write_state(&self, patch: Map<String, Value>, remove: &[&str]) {
        let mut state = self.read_state();
        for key in remove {
            state.remove(*key);
        }
        for (key, value) in patch {
            state.insert(key, value);
        }
        let _ = crate::prelude::write_json_atomic(&Self::state_path(), &Value::Object(state));
    }

    fn write_records(&self, history: &[BrowserHistoryEntry], downloads: &[BrowserDownloadRecord], durable: bool) -> Result<(), String> {
        let mut state = self.read_state();
        state.insert("browserHistory".to_string(), bounded_history_value(history, MAX_HISTORY, BROWSER_HISTORY_BYTES_MAX));
        state.insert("browserDownloads".to_string(), bounded_downloads_value(downloads, MAX_DOWNLOADS, BROWSER_DOWNLOAD_BYTES_MAX));
        let path = Self::state_path();
        crate::prelude::write_json_atomic(&path, &Value::Object(state))?;
        if durable {
            std::fs::OpenOptions::new().write(true).open(&path).and_then(|file| file.sync_all()).map_err(|error| error.to_string())?;
            #[cfg(unix)]
            if let Some(directory) = path.parent() {
                std::fs::File::open(directory).and_then(|file| file.sync_all()).map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }
}

impl BrowserDataHost for UiStateBrowserDataHost {
    fn preferences(&self) -> BrowserPreferences {
        BrowserPreferences::from_ui_state(&Value::Object(self.read_state()))
    }

    fn save_preferences(&self, preferences: &BrowserPreferences) {
        self.write_state(preferences.to_ui_state(), &preferences.absent_ui_state_keys());
    }

    fn records(&self) -> (Vec<BrowserHistoryEntry>, Vec<BrowserDownloadRecord>) {
        browser_records_from_ui_state(&Value::Object(self.read_state()))
    }

    fn save_records(&self, history: &[BrowserHistoryEntry], downloads: &[BrowserDownloadRecord]) {
        if let Err(error) = self.write_records(history, downloads, false) {
            crate::apps::desktop::src::main::diagnostics::log::warn(&format!("Could not persist browser records: {error}"));
        }
    }

    fn save_records_checked(&self, history: &[BrowserHistoryEntry], downloads: &[BrowserDownloadRecord]) -> Result<(), String> {
        self.write_records(history, downloads, true)
    }

    fn downloads_access(&self) -> BrowserDownloadsAccess {
        BrowserDownloadsAccess::from_stored(self.read_state().get("browserDownloadsAccess").unwrap_or(&Value::Null))
    }

    fn save_downloads_access(&self, access: BrowserDownloadsAccess) {
        let mut patch = Map::new();
        patch.insert("browserDownloadsAccess".to_string(), Value::String(access.as_str().to_string()));
        self.write_state(patch, &[]);
    }
}

impl BrowserPreferences {
    /// `getBrowserPreferences`: validate every stored field, else default it.
    pub fn from_ui_state(state: &Value) -> Self {
        let zoom = state.get("browserDefaultZoomFactor").and_then(Value::as_f64);
        let directory = state.get("browserAgentDownloadDirectory").and_then(Value::as_str);
        let limit = state.get("browserAgentDownloadLimitBytes");
        let mut preferences = Self {
            agentControl: state.get("browserAgentControl") != Some(&Value::Bool(false)),
            subagentControl: state.get("browserSubagentControl") == Some(&Value::Bool(true)),
            agentLocalFiles: state.get("browserAgentLocalFiles") == Some(&Value::Bool(true)),
            searchEngine: state
                .get("browserSearchEngine")
                .and_then(Value::as_str)
                .filter(|engine| is_browser_search_engine(engine))
                .unwrap_or("google")
                .to_string(),
            autoplay: state
                .get("browserAutoplay")
                .filter(|value| is_browser_autoplay(value))
                .and_then(Value::as_str)
                .unwrap_or("block")
                .to_string(),
            sound: state
                .get("browserSound")
                .filter(|value| is_browser_sound(value))
                .and_then(Value::as_str)
                .unwrap_or("muted")
                .to_string(),
            askWhereToSave: state.get("browserAskWhereToSave") != Some(&Value::Bool(false)),
            defaultZoomFactor: match zoom {
                Some(zoom) if zoom.is_finite() && (0.5..=2.0).contains(&zoom) => zoom,
                _ => 1.0,
            },
            customUserAgent: state
                .get("browserCustomUserAgent")
                .and_then(Value::as_str)
                .filter(|value| is_browser_custom_user_agent(value))
                .map(str::to_string),
            userAgentPresets: browser_user_agent_saved_presets_from(
                state.get("browserUserAgentPresets").unwrap_or(&Value::Null),
            ),
            agentDownloadDirectory: None,
            agentDownloadLimitBytes: None,
        };
        if let Some(directory) = directory {
            if !directory.is_empty() && js_utf16_len(directory) <= 4096 {
                preferences.agentDownloadDirectory = Some(directory.to_string());
            }
        }
        match limit {
            Some(Value::Null) => preferences.agentDownloadLimitBytes = Some(None),
            Some(value) => {
                if let Some(number) = value.as_f64() {
                    if number.is_finite()
                        && number.fract() == 0.0
                        && number > 0.0
                        && number <= 9_007_199_254_740_991.0
                    {
                        preferences.agentDownloadLimitBytes = Some(Some(number as i64));
                    }
                }
            }
            None => {}
        }
        preferences
    }

    /// `saveBrowserPreferences`: the UI-state keys the preferences own.
    pub fn to_ui_state(&self) -> Map<String, Value> {
        let mut patch = Map::new();
        patch.insert("browserAgentControl".to_string(), json!(self.agentControl));
        patch.insert("browserSubagentControl".to_string(), json!(self.subagentControl));
        patch.insert("browserAgentLocalFiles".to_string(), json!(self.agentLocalFiles));
        patch.insert("browserSearchEngine".to_string(), json!(self.searchEngine));
        patch.insert("browserAutoplay".to_string(), json!(self.autoplay));
        patch.insert("browserSound".to_string(), json!(self.sound));
        patch.insert("browserAskWhereToSave".to_string(), json!(self.askWhereToSave));
        patch.insert("browserDefaultZoomFactor".to_string(), json!(self.defaultZoomFactor));
        patch.insert(
            "browserCustomUserAgent".to_string(),
            match &self.customUserAgent {
                Some(value) => json!(value),
                None => Value::Null,
            },
        );
        patch.insert(
            "browserUserAgentPresets".to_string(),
            Value::Array(
                self.userAgentPresets
                    .iter()
                    .map(|preset| json!({ "name": preset.name, "value": preset.value }))
                    .collect(),
            ),
        );
        if let Some(directory) = &self.agentDownloadDirectory {
            patch.insert("browserAgentDownloadDirectory".to_string(), json!(directory));
        }
        if let Some(limit) = self.agentDownloadLimitBytes {
            patch.insert(
                "browserAgentDownloadLimitBytes".to_string(),
                match limit {
                    Some(limit) => json!(limit),
                    None => Value::Null,
                },
            );
        }
        patch
    }

    /// Keys `saveBrowserPreferences` writes as `undefined` (dropped by JSON).
    pub fn absent_ui_state_keys(&self) -> Vec<&'static str> {
        let mut keys = Vec::new();
        if self.agentDownloadDirectory.is_none() {
            keys.push("browserAgentDownloadDirectory");
        }
        if self.agentDownloadLimitBytes.is_none() {
            keys.push("browserAgentDownloadLimitBytes");
        }
        keys
    }
}

/// `getBrowserRecords`: parse each stored record, stop at the count/byte caps.
pub fn browser_records_from_ui_state(state: &Value) -> (Vec<BrowserHistoryEntry>, Vec<BrowserDownloadRecord>) {
    let history = match state.get("browserHistory").and_then(Value::as_array) {
        Some(values) => bounded_history(values, MAX_HISTORY, BROWSER_HISTORY_BYTES_MAX),
        None => Vec::new(),
    };
    let downloads = match state.get("browserDownloads").and_then(Value::as_array) {
        Some(values) => bounded_downloads(values, MAX_DOWNLOADS, BROWSER_DOWNLOAD_BYTES_MAX),
        None => Vec::new(),
    };
    (history, downloads)
}

/// `boundedBrowserRecords` for history: a 2-byte JSON baseline, one extra byte
/// per record, stop on the first record that would exceed the byte cap.
fn bounded_history(values: &[Value], limit: usize, max_bytes: usize) -> Vec<BrowserHistoryEntry> {
    let mut records = Vec::new();
    let mut bytes = 2usize;
    for value in values {
        if records.len() >= limit {
            break;
        }
        let Some(record) = as_browser_history_entry(value) else { continue };
        let record_bytes = value_json_len(&history_to_value(&record));
        if bytes + record_bytes > max_bytes {
            break;
        }
        records.push(record);
        bytes += record_bytes;
    }
    records
}

fn bounded_downloads(values: &[Value], limit: usize, max_bytes: usize) -> Vec<BrowserDownloadRecord> {
    let mut records = Vec::new();
    let mut bytes = 2usize;
    for value in values {
        if records.len() >= limit {
            break;
        }
        let Some(record) = as_browser_download_entry(value) else { continue };
        let record_bytes = value_json_len(&download_to_value(&record));
        if bytes + record_bytes > max_bytes {
            break;
        }
        records.push(record);
        bytes += record_bytes;
    }
    records
}

/// The serialized `saveBrowserRecords` array for one bounded list.
pub fn bounded_history_value(history: &[BrowserHistoryEntry], limit: usize, max_bytes: usize) -> Value {
    let mut records = Vec::new();
    let mut bytes = 2usize;
    for entry in history {
        if records.len() >= limit {
            break;
        }
        let Some(record) = as_browser_history_entry(&history_to_value(entry)) else { continue };
        let value = history_to_value(&record);
        let record_bytes = value_json_len(&value);
        if bytes + record_bytes > max_bytes {
            break;
        }
        records.push(value);
        bytes += record_bytes;
    }
    Value::Array(records)
}

pub fn bounded_downloads_value(downloads: &[BrowserDownloadRecord], limit: usize, max_bytes: usize) -> Value {
    let mut records = Vec::new();
    let mut bytes = 2usize;
    for entry in downloads {
        if records.len() >= limit {
            break;
        }
        let Some(record) = as_browser_download_entry(&download_to_value(entry)) else { continue };
        let value = download_to_value(&record);
        let record_bytes = value_json_len(&value);
        if bytes + record_bytes > max_bytes {
            break;
        }
        records.push(value);
        bytes += record_bytes;
    }
    Value::Array(records)
}

fn value_json_len(value: &Value) -> usize {
    serde_json::to_string(value).map(|text| text.len() + 1).unwrap_or(usize::MAX)
}

/// `JSON.stringify` of one number: integral values within the safe range print
/// without a fraction (`12`, not `12.0`).
pub fn js_number_value(value: f64) -> Value {
    if !value.is_finite() {
        return Value::Null;
    }
    if value == 0.0 {
        return json!(0);
    }
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 {
        return json!(value as i64);
    }
    json!(value)
}

pub fn history_to_value(entry: &BrowserHistoryEntry) -> Value {
    let mut value = json!({
        "id": entry.id,
        "url": entry.url,
        "title": entry.title,
        "visitedAt": js_number_value(entry.visited_at),
    });
    if let Some(favicon) = &entry.favicon {
        value.as_object_mut().unwrap().insert("favicon".to_string(), json!(favicon));
    }
    value
}

pub fn download_to_value(record: &BrowserDownloadRecord) -> Value {
    let entry = BrowserDownloadEntry::from_record(record);
    let mut value = download_entry_to_value(&entry);
    if let Some(resume) = &record.resume {
        value.as_object_mut().unwrap().insert("resume".to_string(), resume_to_value(resume));
    }
    value
}

pub fn download_entry_to_value(entry: &BrowserDownloadEntry) -> Value {
    let mut value = json!({
        "id": entry.id,
        "url": entry.url,
        "filename": entry.filename,
        "state": entry.state,
        "startedAt": js_number_value(entry.startedAt),
        "receivedBytes": js_number_value(entry.receivedBytes),
        "totalBytes": js_number_value(entry.totalBytes),
    });
    let object = value.as_object_mut().unwrap();
    if let Some(flag) = entry.urlTruncated {
        object.insert("urlTruncated".to_string(), json!(flag));
    }
    if let Some(path) = &entry.savePath {
        object.insert("savePath".to_string(), json!(path));
    }
    if let Some(flag) = entry.pathTruncated {
        object.insert("pathTruncated".to_string(), json!(flag));
    }
    if let Some(ended) = entry.endedAt {
        object.insert("endedAt".to_string(), js_number_value(ended));
    }
    value
}

pub fn resume_to_value(resume: &BrowserDownloadResume) -> Value {
    let mut value = json!({ "urlChain": resume.url_chain });
    let object = value.as_object_mut().unwrap();
    if let Some(mime) = &resume.mime_type {
        object.insert("mimeType".to_string(), json!(mime));
    }
    if let Some(e_tag) = &resume.e_tag {
        object.insert("eTag".to_string(), json!(e_tag));
    }
    if let Some(last_modified) = &resume.last_modified {
        object.insert("lastModified".to_string(), json!(last_modified));
    }
    value
}

/// The timer surface: `setTimeout` / `clearTimeout` plus their `unref`. The
/// host owns the callback and calls [`BrowserDataStore::fire_records_timer`] /
/// [`BrowserDataStore::fire_downloads_timer`] when the timer fires.
pub trait BrowserDataTimers {
    fn set_timeout(&self, delay_ms: i64) -> u64;
    fn clear_timeout(&self, handle: u64);
    /// `timer.unref?.()`.
    fn unref(&self, handle: u64);
}

/// One Electron `DownloadItem` with its events.
pub trait DownloadItemHandle {
    fn getURL(&self) -> String;
    fn getURLChain(&self) -> Vec<String>;
    fn getMimeType(&self) -> String;
    fn getETag(&self) -> String;
    fn getLastModifiedTime(&self) -> String;
    fn getFilename(&self) -> String;
    fn getSavePath(&self) -> String;
    fn getStartTime(&self) -> f64;
    fn getReceivedBytes(&self) -> f64;
    fn getTotalBytes(&self) -> f64;
    fn getState(&self) -> String;
    fn isPaused(&self) -> bool;
    fn getCurrentBytesPerSecond(&self) -> f64;
    fn canResume(&self) -> bool;
    fn canPause(&self) -> bool { self.getState() == "progressing" && !self.isPaused() }
    fn pause(&mut self) -> bool;
    fn resume(&mut self) -> bool;
    fn cancel(&mut self) -> bool;
    fn stop_for_shutdown(&mut self) { self.cancel(); }
    fn on_updated(&mut self, callback: Box<dyn FnMut(&str)>);
    fn once_done(&mut self, callback: Box<dyn FnOnce(&str)>);
}

/// One event from a [`DownloadItemHandle`], dispatched by the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserDownloadEvent {
    Updated { state: String },
    Done { state: String },
}

/// The `Session` slice retries use.
pub trait BrowserDownloadSession {
    fn supports_interrupted_downloads(&self) -> bool;
    fn createInterruptedDownload(&mut self, options: &InterruptedDownloadOptions) -> bool;
    fn downloadURL(&mut self, url: &str) -> bool;
}

/// The `Shell` slice the dialogs use.
pub trait BrowserDownloadShell {
    fn openPath(&mut self, path: &str) -> String;
    fn showItemInFolder(&mut self, path: &str);
}

/// The dialog surface: resolves to the pressed button index.
pub trait BrowserDownloadDialogs {
    fn showMessageBox(&mut self, options: &MessageBoxOptions) -> i64;
}

/// Time and async gaps, standing in for `Date.now()` and awaited promises.
pub trait BrowserDataClock {
    fn now_ms(&self) -> f64;
    fn sleep_ms(&self, ms: i64);
}

#[derive(Clone, Debug, Default)]
pub struct SystemBrowserDataClock;

impl BrowserDataClock for SystemBrowserDataClock {
    fn now_ms(&self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as f64)
            .unwrap_or(0.0)
    }

    fn sleep_ms(&self, ms: i64) {
        if ms > 0 {
            std::thread::sleep(Duration::from_millis(ms as u64));
        }
    }
}

#[cfg(windows)]
fn windows_file_stats(path: &str, follow: bool) -> Result<BrowserFileStats, FsError> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE};
    let flags = FILE_FLAG_BACKUP_SEMANTICS.0 | if follow { 0 } else { FILE_FLAG_OPEN_REPARSE_POINT.0 };
    let file = std::fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0).share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0).custom_flags(flags).open(path).map_err(|error| FsError::from_io(&error))?;
    let metadata = file.metadata().map_err(|error| FsError::from_io(&error))?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.map_err(|error| FsError::from_io(&std::io::Error::from_raw_os_error((error.code().0 & 0xffff) as i32)))?;
    let mut stats = BrowserFileStats::from_metadata(&metadata);
    stats.dev = info.dwVolumeSerialNumber as f64;
    stats.ino = (((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64) as f64;
    Ok(stats)
}

/// The `node:fs/promises` slice the probes and the access probe use.
pub trait BrowserFileSystem {
    fn uses_process_jobs(&self) -> bool { false }
    fn stat(&mut self, path: &str) -> Result<BrowserFileStats, FsError>;
    fn lstat(&mut self, path: &str) -> Result<BrowserFileStats, FsError>;
    fn realpath(&mut self, path: &str) -> Result<String, FsError>;
    /// `readdir(directory)` (only success/failure matters).
    fn readdir(&mut self, path: &str) -> Result<Vec<String>, FsError>;
    /// `writeFile(probe, '', { flag: 'wx' })`.
    fn write_probe(&mut self, path: &str) -> Result<(), FsError>;
    fn unlink(&mut self, path: &str) -> Result<(), FsError>;
}

#[derive(Clone, Debug, Default)]
pub struct RealBrowserFileSystem;

impl BrowserFileSystem for RealBrowserFileSystem {
    fn uses_process_jobs(&self) -> bool { true }
    fn stat(&mut self, path: &str) -> Result<BrowserFileStats, FsError> {
        #[cfg(windows)]
        return windows_file_stats(path, true);
        #[cfg(not(windows))]
        std::fs::metadata(path)
            .map(|metadata| BrowserFileStats::from_metadata(&metadata))
            .map_err(|error| FsError::from_io(&error))
    }

    fn lstat(&mut self, path: &str) -> Result<BrowserFileStats, FsError> {
        #[cfg(windows)]
        return windows_file_stats(path, false);
        #[cfg(not(windows))]
        std::fs::symlink_metadata(path)
            .map(|metadata| BrowserFileStats::from_metadata(&metadata))
            .map_err(|error| FsError::from_io(&error))
    }

    fn realpath(&mut self, path: &str) -> Result<String, FsError> {
        std::fs::canonicalize(path)
            .map(|path| path.to_string_lossy().to_string())
            .map_err(|error| FsError::from_io(&error))
    }

    fn readdir(&mut self, path: &str) -> Result<Vec<String>, FsError> {
        match std::fs::read_dir(path) {
            Ok(entries) => Ok(entries
                .filter_map(|entry| entry.ok().map(|entry| entry.file_name().to_string_lossy().to_string()))
                .collect()),
            Err(error) => Err(FsError::from_io(&error)),
        }
    }

    fn write_probe(&mut self, path: &str) -> Result<(), FsError> {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map(|_| ())
            .map_err(|error| FsError::from_io(&error))
    }

    fn unlink(&mut self, path: &str) -> Result<(), FsError> {
        std::fs::remove_file(path).map_err(|error| FsError::from_io(&error))
    }
}

/// `process.platform` values.
pub mod platform {
    pub const DARWIN: &str = "darwin";
    pub const WIN32: &str = "win32";
    pub const LINUX: &str = "linux";

    pub fn current() -> &'static str {
        if cfg!(target_os = "windows") {
            WIN32
        } else if cfg!(target_os = "macos") {
            DARWIN
        } else {
            LINUX
        }
    }
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/// UTF-16 length, how JavaScript measures a string.
pub fn js_utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// JS `String.prototype.slice(0, max)` on UTF-16 code units.
pub fn slice_utf16(text: &str, max: usize) -> String {
    if js_utf16_len(text) <= max {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let width = ch.len_utf16();
        if used + width > max {
            break;
        }
        out.push(ch);
        used += width;
    }
    out
}

/// `basename` from `node:path` for `/` and `\` separators.
pub fn basename(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed).to_string()
}

/// `join(directory, name)` choosing the separator the directory uses.
pub fn join_directory_path(directory: &str, name: &str) -> String {
    if directory.is_empty() {
        return name.to_string();
    }
    let separator = if directory.contains('\\') { '\\' } else { '/' };
    format!("{}{separator}{name}", directory.trim_end_matches(['/', '\\']))
}

pub fn home_directory() -> String {
    std::env::var("USERPROFILE")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| std::env::var("HOME").ok().filter(|value| !value.is_empty()))
        .unwrap_or_else(|| ".".to_string())
}

/// `join(homedir(), 'Downloads')` for the default downloads directory.
pub fn default_downloads_directory() -> String {
    join_directory_path(&home_directory(), "Downloads")
}

pub fn identity_key(path: &str) -> String {
    format!("\0identity:{path}")
}

/// `Math.round` (ties toward +∞, `-0` normalized).
pub fn js_round(value: f64) -> f64 {
    let rounded = (value + 0.5).floor();
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// `sameFile`: same file identity, size, mtime, ctime, link identity and
/// resolved target; every optional piece must be present on both sides.
pub fn same_file(before: &FileProbe, after: Option<&FileStatResult>) -> bool {
    let Some(FileStatResult::Probe(after)) = after else { return false };
    let stats = &after.stats;
    let Some(link) = after.link.as_ref() else { return false };
    let Some(before_link) = before.link.as_ref() else { return false };
    stats.isFile()
        && stats.dev == before.stats.dev
        && stats.ino == before.stats.ino
        && stats.size == before.stats.size
        && stats.mtimeMs == before.stats.mtimeMs
        && stats.ctimeMs == before.stats.ctimeMs
        && link.dev == before_link.dev
        && link.ino == before_link.ino
        && link.isSymbolicLink() == before_link.isSymbolicLink()
        && after.real.is_some()
        && after.real == before.real
}

/// `fileExists`: `Some(isFile)` for a probe, `Some(false)` for ENOENT/ENOTDIR,
/// `None` when unknown (timed out or another error).
pub fn file_exists(result: Option<&FileStatResult>) -> Option<bool> {
    match result {
        None => None,
        Some(FileStatResult::Probe(probe)) => Some(probe.stats.isFile()),
        Some(FileStatResult::Error(error)) => match error.code_str() {
            Some("ENOENT") | Some("ENOTDIR") => Some(false),
            _ => None,
        },
    }
}

/// `readableOpenError`: a single-line trimmed reason within the length cap.
pub fn readable_open_error(error: &str) -> Option<String> {
    let reason = error.trim();
    if reason.is_empty() || js_utf16_len(reason) > OPEN_ERROR_DETAIL_MAX || reason.contains(['\r', '\n']) {
        None
    } else {
        Some(reason.to_string())
    }
}

/// `message.replace('{name}', () => name)`: only the first literal `{name}`,
/// never a `$`-pattern.
pub fn replace_name(message: &str, name: &str) -> String {
    message.replacen("{name}", name, 1)
}

/// `publicDownload`: the record without its `resume` metadata.
pub fn public_download(record: &BrowserDownloadRecord) -> BrowserDownloadEntry {
    BrowserDownloadEntry::from_record(record)
}

/// `trimDownloads`: while over the cap drop the oldest entry that is not in
/// `active`; if every entry is active the newest index is dropped.
pub fn trim_downloads(list: &[BrowserDownloadRecord], active: &HashSet<String>, max: usize) -> Vec<BrowserDownloadRecord> {
    let mut next = list.to_vec();
    while next.len() > max {
        let mut index = next.len() - 1;
        for candidate in (0..next.len()).rev() {
            if !active.contains(&next[candidate].id) {
                index = candidate;
                break;
            }
        }
        next.remove(index);
    }
    next
}

/// `resumeMetadata`: reject an empty/oversized chain or an oversized URL;
/// empty optional fields are omitted.
pub fn resume_metadata(url_chain: Vec<String>, mime_type: &str, e_tag: &str, last_modified: &str) -> Option<BrowserDownloadResume> {
    if url_chain.is_empty()
        || url_chain.len() > BROWSER_DOWNLOAD_URL_CHAIN_MAX
        || url_chain.iter().any(|url| js_utf16_len(url) > BROWSER_RECORD_URL_MAX)
    {
        return None;
    }
    let optional = |value: &str, max: usize| -> Option<String> {
        if value.is_empty() || js_utf16_len(value) > max {
            None
        } else {
            Some(value.to_string())
        }
    };
    Some(BrowserDownloadResume {
        url_chain,
        mime_type: optional(mime_type, 256),
        e_tag: optional(e_tag, 1_024),
        last_modified: optional(last_modified, 256),
    })
}

/// `liveDownloadState` over the item's control surface:
/// `(active, resumable, speed)`.
pub fn live_download_state(entry: &BrowserDownloadRecord, item: &dyn DownloadItemHandle) -> (Option<bool>, Option<bool>, Option<f64>) {
    if entry.state == "progressing" {
        if item.isPaused() {
            return (Some(true), item.canResume().then_some(true), None);
        }
    } else if item.canResume() {
        return (Some(true), Some(true), None);
    }
    let speed = if entry.state == "progressing" { item.getCurrentBytesPerSecond() } else { 0.0 };
    if speed.is_finite() && speed > 0.0 {
        (Some(true), None, Some(js_round(speed)))
    } else {
        (Some(true), None, None)
    }
}

// ---------------------------------------------------------------------------
// Executable download detection
// ---------------------------------------------------------------------------

pub const EXECUTABLE_DOWNLOAD_EXTENSIONS_ALL: &[&str] = &[
    ".app", ".pkg", ".mpkg", ".sh", ".command", ".tool", ".bash", ".zsh", ".csh", ".ksh", ".py", ".pyw", ".pyc", ".pyo", ".pyz", ".pyzw", ".pl", ".rb", ".js", ".jar",
    ".scpt", ".applescript", ".workflow", ".terminal",
    ".deb", ".rpm", ".flatpak", ".flatpakref", ".flatpakrepo", ".snap", ".appimage", ".run", ".desktop", ".apk", ".xbps",
    ".pkg.tar.zst", ".pkg.tar.xz",
    ".prefpane", ".saver", ".qlgenerator", ".kext", ".osax", ".scptd", ".mobileconfig", ".fileloc", ".inetloc", ".jnlp",
];

pub const EXECUTABLE_DOWNLOAD_EXTENSIONS_WINDOWS: &[&str] = &[
    ".exe", ".msi", ".bat", ".cmd", ".com", ".ps1", ".vbs", ".wsf", ".scr", ".lnk", ".reg", ".hta", ".cpl",
    ".msix", ".msixbundle", ".appx", ".appxbundle", ".appinstaller", ".application", ".appref-ms",
    ".msp", ".mst", ".pif", ".gadget", ".vbe", ".jse", ".wsh", ".psc1", ".ws", ".settingcontent-ms",
    ".diagcab", ".library-ms", ".url", ".website", ".xbap",
    ".chm", ".hlp", ".inf", ".ins", ".isp", ".job", ".msc", ".msh", ".msh1", ".msh2", ".mshxml", ".msh1xml", ".msh2xml",
    ".ps1xml", ".ps2", ".ps2xml", ".psc2", ".scf", ".sct", ".shb", ".shs", ".vb", ".vxd", ".wsc", ".xll",
    ".ade", ".adp", ".mda", ".mde", ".accde", ".search-ms", ".searchconnector-ms", ".theme", ".themepack",
    ".appcontent-ms", ".bas", ".bgi", ".cdxml", ".cnt", ".fxp", ".grp", ".hpj", ".htc", ".its", ".mad", ".maf", ".mag",
    ".mam", ".maq", ".mar", ".mas", ".mat", ".mau", ".mav", ".maw", ".mcf", ".mdb", ".mdt", ".mdw", ".mdz", ".msu",
    ".ops", ".osd", ".pcd", ".plg", ".prf", ".prg", ".printerexport", ".psd1", ".psdm1", ".psm1", ".pssc", ".udl",
    ".vbp", ".vbscript", ".vsmacros", ".vsw", ".webpnp", ".wsb", ".xnk", ".ahk", ".au3", ".a3x", ".rdp",
];

/// `EXECUTABLE_DOWNLOAD_EXTENSIONS` (`{ all, windows } as const`).
pub struct ExecutableDownloadExtensions {
    pub all: &'static [&'static str],
    pub windows: &'static [&'static str],
}

pub const EXECUTABLE_DOWNLOAD_EXTENSIONS: ExecutableDownloadExtensions = ExecutableDownloadExtensions {
    all: EXECUTABLE_DOWNLOAD_EXTENSIONS_ALL,
    windows: EXECUTABLE_DOWNLOAD_EXTENSIONS_WINDOWS,
};

/// `isExecutableDownload`.
pub fn isExecutableDownload(path: &str, file: &BrowserFileStats, platform: &str) -> bool {
    let name = basename(path).to_lowercase();
    let matches = |extensions: &[&str]| extensions.iter().any(|extension| name.ends_with(extension));
    if matches(EXECUTABLE_DOWNLOAD_EXTENSIONS.all) {
        return true;
    }
    if platform == "win32" {
        return matches(EXECUTABLE_DOWNLOAD_EXTENSIONS.windows);
    }
    if file.isDirectory() {
        return true;
    }
    file.isFile() && (file.mode & 0o111) != 0
}

/// `isExecutableTarget`: the path itself or its resolved target is executable.
pub fn isExecutableTarget(path: &str, probe: &FileProbe, platform: &str) -> bool {
    isExecutableDownload(path, &probe.stats, platform)
        || probe
            .real
            .as_deref()
            .map(|real| isExecutableDownload(real, &probe.stats, platform))
            .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// File-check scheduler
// ---------------------------------------------------------------------------

/// One registered check: the key and the generation that owns it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileTaskSlot {
    pub key: String,
    pub generation: u64,
}

/// The counters shared by every file check (`fileTasks`, `hungFileKeys`,
/// `outstandingFsCalls`, `outstandingBackgroundFsCalls`, `fsCallGeneration`,
/// `backgroundSlotsInUse`, `backgroundSlotWaiters`).
#[derive(Clone, Debug, Default)]
pub struct FileCheckShared {
    pub tasks: Arc<Mutex<HashMap<String, FileTaskSlot>>>,
    pub hung: Arc<Mutex<HashSet<String>>>,
    pub waiters: Arc<Mutex<VecDeque<String>>>,
    pub outstanding: Arc<AtomicU64>,
    pub outstanding_background: Arc<AtomicU64>,
    pub generation: Arc<AtomicU64>,
    pub slots_in_use: Arc<AtomicU64>,
}

impl FileCheckShared {
    /// `countedFsCall`: tag the call with the current generation so a reset
    /// discards the settlement of earlier calls.
    pub fn begin_call(&self, background: bool) -> u64 {
        self.outstanding.fetch_add(1, AtomicOrdering::SeqCst);
        if background {
            self.outstanding_background.fetch_add(1, AtomicOrdering::SeqCst);
        }
        self.generation.load(AtomicOrdering::SeqCst)
    }

    pub fn settle_call(&self, generation: u64, background: bool) {
        if generation != self.generation.load(AtomicOrdering::SeqCst) {
            return;
        }
        self.outstanding.fetch_sub(1, AtomicOrdering::SeqCst);
        if background {
            self.outstanding_background.fetch_sub(1, AtomicOrdering::SeqCst);
        }
    }

    pub fn outstanding_count(&self) -> usize {
        self.outstanding.load(AtomicOrdering::SeqCst) as usize
    }

    pub fn outstanding_background_count(&self) -> usize {
        self.outstanding_background.load(AtomicOrdering::SeqCst) as usize
    }

    pub fn slots_in_use(&self) -> usize {
        self.slots_in_use.load(AtomicOrdering::SeqCst) as usize
    }

    /// `isHung`: the path or its identity key timed out before.
    pub fn is_hung(&self, path: &str) -> bool {
        let hung = self.hung.lock().unwrap();
        hung.contains(path) || hung.contains(&identity_key(path))
    }

    pub fn hung_count(&self) -> usize {
        self.hung.lock().unwrap().len()
    }

    pub fn task_count(&self) -> usize {
        self.tasks.lock().unwrap().len()
    }

    pub fn queued_count(&self) -> usize {
        self.waiters.lock().unwrap().len()
    }

    pub fn counted_fs_call<R>(&self, background: bool, call: impl FnOnce() -> R) -> R {
        let generation = self.begin_call(background);
        let result = call();
        self.settle_call(generation, background);
        result
    }

    pub fn register_file_task(&self, key: &str) -> bool {
        self.register_task(key)
    }

    pub fn acquire_background_slot(&self) -> bool {
        if self.slots_in_use() >= BACKGROUND_FILE_CHECK_SLOTS {
            return false;
        }
        self.slots_in_use.fetch_add(1, AtomicOrdering::SeqCst);
        true
    }

    pub fn release_background_slot(&self) -> Option<String> {
        let prev = self.slots_in_use.load(AtomicOrdering::SeqCst);
        if prev > 0 {
            self.slots_in_use.fetch_sub(1, AtomicOrdering::SeqCst);
        }
        self.waiters.lock().unwrap().pop_front()
    }

    /// `registerFileTask`: install a key unless a pending task already owns it.
    pub fn register_task(&self, key: &str) -> bool {
        let generation = self.generation.load(AtomicOrdering::SeqCst);
        let mut tasks = self.tasks.lock().unwrap();
        if tasks.contains_key(key) {
            return false;
        }
        tasks.insert(key.to_string(), FileTaskSlot { key: key.to_string(), generation });
        true
    }

    pub fn finish_task(&self, key: &str) {
        self.tasks.lock().unwrap().remove(key);
    }

    /// `resetBrowserDataForTest`'s scheduler half: clear the maps, zero the
    /// counters and bump the generation.
    pub fn reset(&self) {
        self.tasks.lock().unwrap().clear();
        self.hung.lock().unwrap().clear();
        self.outstanding.store(0, AtomicOrdering::SeqCst);
        self.outstanding_background.store(0, AtomicOrdering::SeqCst);
        self.generation.fetch_add(1, AtomicOrdering::SeqCst);
        self.slots_in_use.store(0, AtomicOrdering::SeqCst);
        self.waiters.lock().unwrap().clear();
    }
}

/// `identityProbe`: start three counted calls (they stay counted until every
/// one settles, like `Promise.allSettled`), run them, then settle; the first
/// rejection wins.
pub fn identity_probe(shared: &FileCheckShared, path: &str, fs: &mut dyn BrowserFileSystem) -> FileStatResult {
    let stat_generation = shared.begin_call(false);
    let link_generation = shared.begin_call(false);
    let real_generation = shared.begin_call(false);
    let stat_result = fs.stat(path);
    let link_result = fs.lstat(path);
    let real_result = fs.realpath(path);
    shared.settle_call(stat_generation, false);
    shared.settle_call(link_generation, false);
    shared.settle_call(real_generation, false);
    let stats = match stat_result {
        Ok(stats) => stats,
        Err(error) => return FileStatResult::Error(error),
    };
    let link = match link_result {
        Ok(link) => link,
        Err(error) => return FileStatResult::Error(error),
    };
    let real = match real_result {
        Ok(real) => real,
        Err(error) => return FileStatResult::Error(error),
    };
    FileStatResult::Probe(FileProbe { stats, link: Some(link), real: Some(real) })
}

/// `backgroundStatProbe`: one counted `stat` mapped into a result.
pub fn background_stat_probe(shared: &FileCheckShared, path: &str, fs: &mut dyn BrowserFileSystem) -> FileStatResult {
    let generation = shared.begin_call(true);
    let result = fs.stat(path);
    shared.settle_call(generation, true);
    match result {
        Ok(stats) => FileStatResult::Probe(FileProbe { stats, link: None, real: None }),
        Err(error) => FileStatResult::Error(error),
    }
}

// ---------------------------------------------------------------------------
// The module store
// ---------------------------------------------------------------------------

/// In-memory state of one records load plus the sequence counters.
#[derive(Clone, Debug, Default)]
pub struct BrowserDataState {
    pub history: Vec<BrowserHistoryEntry>,
    pub downloads: Vec<BrowserDownloadRecord>,
    pub records_loaded: bool,
    pub history_sequence: u64,
    pub download_sequence: u64,
}

struct PendingDownloadOpen {
    entry: BrowserDownloadRecord,
    action: String,
    key: String,
    before: Option<FileProbe>,
    strings: BrowserDownloadDialogStrings,
    platform: String,
}

/// Every module-level binding of the TS file, owned by one store.
pub struct BrowserDataStore {
    pub host: Box<dyn BrowserDataHost>,
    pub timers: Box<dyn BrowserDataTimers>,
    pub clock: Box<dyn BrowserDataClock>,
    pub fs: Box<dyn BrowserFileSystem>,
    pub state: BrowserDataState,
    pub records_timer: Option<u64>,
    pub downloads_timer: Option<u64>,
    pub download_listeners: Vec<(u64, Box<dyn FnMut()>)>,
    pub next_listener_id: u64,
    pub download_file_missing: HashMap<String, bool>,
    pub active_downloads: HashMap<String, Box<dyn DownloadItemHandle>>,
    pub started_at_by_id: HashMap<String, f64>,
    pub download_events: Rc<RefCell<VecDeque<(String, BrowserDownloadEvent)>>>,
    pub shared: FileCheckShared,
    pub downloads_directory: Box<dyn Fn() -> String>,
    pub pending_retries: Vec<PendingRetry>,
    pub electron_user_agent: String,
    pub logs: Vec<String>,
    file_jobs: super::native_file_jobs::NativeFileJobs,
    pending_opens: Vec<PendingDownloadOpen>,
    open_sequence: u64,
    background_check_due: HashMap<String, std::time::Instant>,
}

impl BrowserDataStore {
    pub fn new(
        host: impl BrowserDataHost + 'static,
        timers: impl BrowserDataTimers + 'static,
        clock: impl BrowserDataClock + 'static,
        fs: impl BrowserFileSystem + 'static,
    ) -> Self {
        Self {
            host: Box::new(host),
            timers: Box::new(timers),
            clock: Box::new(clock),
            fs: Box::new(fs),
            state: BrowserDataState::default(),
            records_timer: None,
            downloads_timer: None,
            download_listeners: Vec::new(),
            next_listener_id: 1,
            download_file_missing: HashMap::new(),
            active_downloads: HashMap::new(),
            started_at_by_id: HashMap::new(),
            download_events: Rc::new(RefCell::new(VecDeque::new())),
            shared: FileCheckShared::default(),
            downloads_directory: Box::new(default_downloads_directory),
            pending_retries: Vec::new(),
            electron_user_agent: "Mozilla/5.0".to_string(),
            logs: Vec::new(),
            file_jobs: Default::default(),
            pending_opens: Vec::new(),
            open_sequence: 0,
            background_check_due: HashMap::new(),
        }
    }

    /// `app.userAgentFallback`.
    pub fn configure_electron_user_agent(&mut self, user_agent: impl Into<String>) {
        self.electron_user_agent = user_agent.into();
    }

    fn log_error(&mut self, message: &str) {
        self.logs.push(format!("error: {message}"));
    }

    fn log_warn(&mut self, message: &str) {
        self.logs.push(format!("warn: {message}"));
    }

    fn now(&self) -> f64 {
        self.clock.now_ms()
    }

    // -- records ----------------------------------------------------------

    /// `ensureRecordsLoaded`: unfinished downloads become interrupted.
    pub fn ensure_records_loaded(&mut self) {
        if self.state.records_loaded {
            return;
        }
        self.state.records_loaded = true;
        let (history, downloads) = self.host.records();
        self.state.history = history;
        self.state.downloads = downloads;
        let now = self.now();
        let unfinished: Vec<String> = self
            .state
            .downloads
            .iter()
            .filter(|entry| entry.state == "progressing")
            .map(|entry| entry.id.clone())
            .collect();
        self.state.downloads = self
            .state
            .downloads
            .iter()
            .map(|entry| {
                if unfinished.contains(&entry.id) {
                    BrowserDownloadRecord { state: "interrupted".to_string(), ended_at: Some(now), ..entry.clone() }
                } else {
                    entry.clone()
                }
            })
            .collect();
        if !unfinished.is_empty() {
            self.persist_records();
        }
    }

    /// `persistRecords`: cancel the pending save and write now.
    pub fn persist_records(&mut self) {
        if let Some(handle) = self.records_timer.take() {
            self.timers.clear_timeout(handle);
        }
        self.host.save_records(&self.state.history, &self.state.downloads);
    }

    /// `scheduleRecords`: one 250 ms save timer.
    pub fn schedule_records(&mut self) {
        if self.records_timer.is_some() {
            return;
        }
        let handle = self.timers.set_timeout(RECORDS_SAVE_DELAY_MS);
        self.timers.unref(handle);
        self.records_timer = Some(handle);
    }

    /// `flushBrowserRecords`.
    pub fn flush_browser_records(&mut self) {
        if self.records_timer.is_some() {
            self.persist_records();
        }
    }

    /// The 250 ms records timer fired; a failing save is logged, not thrown.
    pub fn fire_records_timer(&mut self) {
        self.records_timer = None;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.persist_records()));
        if result.is_err() {
            self.log_error("[kimi-desktop] failed to save browser records");
        }
    }

    // -- download change notifications ------------------------------------

    /// `onBrowserDownloadsChanged`: returns the unsubscribe id.
    pub fn on_browser_downloads_changed(&mut self, listener: Box<dyn FnMut()>) -> u64 {
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        self.download_listeners.push((id, listener));
        id
    }

    pub fn off_browser_downloads_changed(&mut self, id: u64) {
        self.download_listeners.retain(|(listener_id, _)| *listener_id != id);
    }

    /// `emitDownloadsChanged`: clear the throttle timer and call every
    /// listener, logging (not propagating) a listener failure.
    pub fn emit_downloads_changed(&mut self) {
        if let Some(handle) = self.downloads_timer.take() {
            self.timers.clear_timeout(handle);
        }
        let mut failures = 0usize;
        for (_, listener) in self.download_listeners.iter_mut() {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listener()));
            if result.is_err() {
                failures += 1;
            }
        }
        for _ in 0..failures {
            self.log_error("[kimi-desktop] browser downloads listener failed");
        }
    }

    /// `scheduleDownloadsChanged`: one 200 ms throttle timer.
    pub fn schedule_downloads_changed(&mut self) {
        if self.downloads_timer.is_some() {
            return;
        }
        let handle = self.timers.set_timeout(DOWNLOAD_PROGRESS_INTERVAL_MS);
        self.timers.unref(handle);
        self.downloads_timer = Some(handle);
    }

    /// The 200 ms throttle fired.
    pub fn fire_downloads_timer(&mut self) {
        self.downloads_timer = None;
        self.emit_downloads_changed();
    }

    // -- preferences and download location --------------------------------

    pub fn preferences(&self) -> BrowserPreferences {
        self.host.preferences()
    }

    pub fn configure_browser_downloads_directory(&mut self, resolve: impl Fn() -> String + 'static) {
        self.downloads_directory = Box::new(resolve);
    }

    pub fn downloads_directory(&self) -> String {
        (self.downloads_directory)()
    }

    /// `browserAgentDownloadLocation`.
    pub fn browser_agent_download_location(&self) -> BrowserAgentDownloadLocationRecord {
        let preferences = self.preferences();
        let kimi_code_home = std::env::var("KIMI_CODE_HOME").ok();
        resolve_agent_download_location_value(
            preferences.agentDownloadDirectory.as_deref(),
            self.host.downloads_access(),
            &self.downloads_directory(),
            kimi_code_home.as_deref(),
            &home_directory(),
        )
    }

    /// `ensureBrowserDownloadsAccess`: probe once when the access is unknown.
    pub fn ensure_browser_downloads_access(&mut self) -> BrowserAgentDownloadLocationRecord {
        let location = self.browser_agent_download_location();
        if location.custom || location.access != BrowserDownloadsAccess::Unknown {
            return location;
        }
        let access = self.probe_downloads_access_sync();
        self.host.save_downloads_access(if access == BrowserDownloadsAccess::Denied {
            BrowserDownloadsAccess::Denied
        } else {
            BrowserDownloadsAccess::Granted
        });
        self.browser_agent_download_location()
    }

    /// `noteBrowserDownloadsFailure`: a denied write error revokes access.
    pub fn note_browser_downloads_failure(&mut self, error_code: Option<&str>) {
        let location = self.browser_agent_download_location();
        if !location.custom
            && location.access == BrowserDownloadsAccess::Granted
            && downloads_access_from_error(error_code) == AgentBrowserDownloadsAccess::Denied
        {
            self.host.save_downloads_access(BrowserDownloadsAccess::Denied);
        }
    }

    /// `checkBrowserDownloadsAccess`: probe, store, return the snapshot.
    pub fn check_browser_downloads_access(&mut self) -> BrowserDataSnapshot {
        let access = self.probe_downloads_access_sync();
        self.host.save_downloads_access(if access == BrowserDownloadsAccess::Denied {
            BrowserDownloadsAccess::Denied
        } else {
            BrowserDownloadsAccess::Granted
        });
        self.get_browser_data()
    }

    /// `probeDownloadsAccessSync` / `probeDownloadsAccess`: list the
    /// directory, then create and remove a write-probe file; a failure maps
    /// through `downloadsAccessFromError`.
    pub fn probe_downloads_access_sync(&mut self) -> BrowserDownloadsAccess {
        let directory = self.downloads_directory();
        match self.fs.readdir(&directory) {
            Err(error) => BrowserDownloadsAccess::from_agent(downloads_access_from_error(error.code_str())),
            Ok(_) => {
                let probe = write_probe_path(&directory);
                match self.fs.write_probe(&probe) {
                    Err(error) => BrowserDownloadsAccess::from_agent(downloads_access_from_error(error.code_str())),
                    Ok(()) => {
                        let _ = self.fs.unlink(&probe);
                        BrowserDownloadsAccess::Granted
                    }
                }
            }
        }
    }

    /// `setBrowserAgentDownloadDirectory`.
    pub fn set_browser_agent_download_directory(&mut self, directory: &str) -> BrowserDataSnapshot {
        let mut preferences = self.preferences();
        preferences.agentDownloadDirectory = Some(directory.to_string());
        self.host.save_preferences(&preferences);
        self.get_browser_data()
    }

    /// `getBrowserData`.
    pub fn get_browser_data(&mut self) -> BrowserDataSnapshot {
        self.ensure_records_loaded();
        let default_user_agent = default_browser_user_agent(&self.electron_user_agent);
        BrowserDataSnapshot {
            history: self.state.history.clone(),
            preferences: self.preferences(),
            defaultUserAgent: default_user_agent,
            agentDownloads: Some(self.browser_agent_download_location()),
        }
    }

    /// `getBrowserDownloads`.
    pub fn get_browser_downloads(&mut self) -> Vec<BrowserDownloadEntry> {
        self.ensure_records_loaded();
        self.state.downloads.iter().map(public_download).collect()
    }

    /// `updateBrowserPreferences`: validate each patched field, else keep the
    /// current value; save, drop the UA cache and return the snapshot.
    pub fn update_browser_preferences(&mut self, patch: &BrowserPreferencesPatch) -> BrowserDataSnapshot {
        let current = self.preferences();
        let mut next = current.clone();
        if let Some(value) = patch.agentControl {
            next.agentControl = value;
        }
        if let Some(value) = patch.subagentControl {
            next.subagentControl = value;
        }
        if let Some(value) = patch.agentLocalFiles {
            next.agentLocalFiles = value;
        }
        if let Some(engine) = &patch.searchEngine {
            if is_browser_search_engine(engine) {
                next.searchEngine = engine.clone();
            }
        }
        if let Some(value) = &patch.autoplay {
            if is_browser_autoplay(&Value::String(value.clone())) {
                next.autoplay = value.clone();
            }
        }
        if let Some(value) = &patch.sound {
            if is_browser_sound(&Value::String(value.clone())) {
                next.sound = value.clone();
            }
        }
        if let Some(value) = patch.askWhereToSave {
            next.askWhereToSave = value;
        }
        if let Some(zoom) = patch.defaultZoomFactor {
            if zoom.is_finite() && (0.5..=2.0).contains(&zoom) {
                next.defaultZoomFactor = zoom;
            }
        }
        match &patch.customUserAgent {
            Some(None) => next.customUserAgent = None,
            Some(Some(value)) if is_browser_custom_user_agent(value) => next.customUserAgent = Some(value.clone()),
            _ => {}
        }
        if let Some(presets) = &patch.userAgentPresets {
            if is_browser_user_agent_saved_presets(presets) {
                next.userAgentPresets = presets
                    .as_array()
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(|value| {
                                let object = value.as_object()?;
                                Some(BrowserUserAgentSavedPreset {
                                    name: object.get("name")?.as_str()?.to_string(),
                                    value: object.get("value")?.as_str()?.to_string(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
            }
        }
        if let Some(Value::Null) = &patch.agentDownloadDirectory {
            next.agentDownloadDirectory = None;
        }
        if let Some(limit) = &patch.agentDownloadLimitBytes {
            next.agentDownloadLimitBytes = Some(*limit);
        }
        self.host.save_preferences(&next);
        reset_custom_browser_user_agent_cache();
        self.get_browser_data()
    }

    // -- history ------------------------------------------------------------

    /// `recordBrowserHistory`: bounded fields, favicon fallback to the last
    /// visit of the same URL, and a 5 s dedupe window that keeps the old id.
    pub fn record_browser_history(&mut self, url: &str, title: &str, favicon: Option<&str>) {
        self.ensure_records_loaded();
        let now = self.now();
        let previous_favicon = self
            .state
            .history
            .iter()
            .find(|previous| previous.url == url)
            .and_then(|previous| previous.favicon.clone());
        let mut value = json!({
            "id": format!("history-{}-{}", now, self.state.history_sequence + 1),
            "url": url,
            "title": slice_utf16(title, BROWSER_RECORD_TITLE_MAX),
            "visitedAt": js_number_value(now),
        });
        let favicon_value = match favicon {
            Some(favicon) => Value::String(favicon.to_string()),
            None => Value::Null,
        };
        if let Some(favicon) = persistable_browser_favicon(&favicon_value).or(previous_favicon) {
            value.as_object_mut().unwrap().insert("favicon".to_string(), json!(favicon));
        }
        let Some(normalized) = as_browser_history_entry(&value) else { return };
        if let Some(latest) = self.state.history.first() {
            if latest.url == normalized.url && now - latest.visited_at < HISTORY_DEDUPE_WINDOW_MS {
                let latest_id = latest.id.clone();
                let mut replaced = normalized;
                replaced.id = latest_id;
                self.state.history[0] = replaced;
                self.schedule_records();
                return;
            }
        }
        self.state.history_sequence += 1;
        self.state.history.insert(0, normalized);
        self.state.history.truncate(MAX_HISTORY);
        self.schedule_records();
    }

    /// `updateBrowserHistoryFavicon`: update every matching entry whose
    /// favicon differs, then schedule one save.
    pub fn update_browser_history_favicon(&mut self, url: &str, value: Option<&str>) {
        self.ensure_records_loaded();
        let favicon_value = match value {
            Some(value) => Value::String(value.to_string()),
            None => Value::Null,
        };
        let Some(favicon) = persistable_browser_favicon(&favicon_value) else { return };
        let mut changed = false;
        for entry in self.state.history.iter_mut() {
            if entry.url != url || entry.favicon.as_deref() == Some(favicon.as_str()) {
                continue;
            }
            changed = true;
            entry.favicon = Some(favicon.clone());
        }
        if changed {
            self.schedule_records();
        }
    }

    // -- downloads ------------------------------------------------------------

    /// `trackBrowserDownload`: snapshot the item, make it active, wire its
    /// `updated`/`done` events into the queue and return the record id.
    pub fn track_browser_download(&mut self, item: Box<dyn DownloadItemHandle>, retry_of: Option<&str>) -> String {
        self.ensure_records_loaded();
        let now = self.now();
        let retried = retry_of.and_then(|retry_of| {
            self.state
                .downloads
                .iter()
                .find(|entry| entry.id == retry_of && !self.active_downloads.contains_key(&entry.id))
                .cloned()
        });
        self.state.download_sequence += 1;
        let id = retried
            .as_ref()
            .map(|entry| entry.id.clone())
            .unwrap_or_else(|| format!("download-{}-{}", now, self.state.download_sequence));
        let started_at = retried.as_ref().map(|entry| entry.started_at).unwrap_or_else(|| {
            let rounded = js_round(item.getStartTime() * 1_000.0);
            if rounded != 0.0 { rounded } else { now }
        });
        self.started_at_by_id.insert(id.clone(), started_at);
        self.active_downloads.insert(id.clone(), item);
        self.download_file_missing.remove(&id);
        let initial = {
            let item = self.active_downloads.get(&id).unwrap();
            self.snapshot_record(item.as_ref(), &id, "progressing", None, started_at)
        };
        self.state.downloads = match &retried {
            None => {
                let active: HashSet<String> = self.active_downloads.keys().cloned().collect();
                let mut list = vec![initial];
                list.extend(self.state.downloads.iter().cloned());
                trim_downloads(&list, &active, MAX_DOWNLOADS)
            }
            Some(_) => self
                .state
                .downloads
                .iter()
                .map(|entry| if entry.id == id { initial.clone() } else { entry.clone() })
                .collect(),
        };
        let known_ids: HashSet<String> = self.state.downloads.iter().map(|entry| entry.id.clone()).collect();
        self.download_file_missing.retain(|key, _| known_ids.contains(key));
        self.persist_records();
        self.emit_downloads_changed();
        let events = self.download_events.clone();
        let updated_id = id.clone();
        self.active_downloads.get_mut(&id).unwrap().on_updated(Box::new(move |state| {
            let mut events = events.borrow_mut();
            let update = BrowserDownloadEvent::Updated { state: state.to_string() };
            if let Some((_, pending)) = events.iter_mut().find(|(id, event)| id == &updated_id && matches!(event, BrowserDownloadEvent::Updated { .. })) {
                *pending = update;
            } else {
                events.push_back((updated_id.clone(), update));
            }
        }));
        let events = self.download_events.clone();
        let done_id = id.clone();
        self.active_downloads.get_mut(&id).unwrap().once_done(Box::new(move |state| {
            events
                .borrow_mut()
                .push_back((done_id.clone(), BrowserDownloadEvent::Done { state: state.to_string() }));
        }));
        id
    }

    /// Run the `updated` / `done` handlers the items queued.
    pub fn drain_download_events(&mut self) {
        loop {
            let next = self.download_events.borrow_mut().pop_front();
            match next {
                Some((id, event)) => self.handle_download_event(&id, event),
                None => break,
            }
        }
    }

    /// One item event: `updated` refreshes the row; `done` normalizes the
    /// state, makes it final and re-checks the file when completed.
    pub fn handle_download_event(&mut self, id: &str, event: BrowserDownloadEvent) {
        match event {
            BrowserDownloadEvent::Updated { state } => {
                let state = if state == "interrupted" { "interrupted" } else { "progressing" };
                let started_at = self.started_at_by_id.get(id).copied();
                let Some(entry) = self.snapshot_active(id, state, None, started_at) else { return };
                self.replace_download(id, entry, false);
            }
            BrowserDownloadEvent::Done { state } => {
                let normalized = if state == "completed" || state == "cancelled" { state } else { "interrupted".to_string() };
                let ended = self.now();
                let started_at = self.started_at_by_id.get(id).copied();
                let entry = self.snapshot_active(id, &normalized, Some(ended), started_at);
                self.active_downloads.remove(id);
                self.started_at_by_id.remove(id);
                let Some(entry) = entry else { return };
                self.replace_download(id, entry, true);
                if normalized == "completed" {
                    self.refresh_browser_download_files(Some(&[id.to_string()]));
                }
            }
        }
    }

    fn snapshot_active(&self, id: &str, state: &str, ended_at: Option<f64>, started_at: Option<f64>) -> Option<BrowserDownloadRecord> {
        let item = self.active_downloads.get(id)?;
        let started_at = started_at.unwrap_or_else(|| {
            let rounded = js_round(item.getStartTime() * 1_000.0);
            if rounded != 0.0 { rounded } else { self.now() }
        });
        Some(self.snapshot_record(item.as_ref(), id, state, ended_at, started_at))
    }

    /// One `asBrowserDownloadEntry` snapshot, with the TS fallback record.
    fn snapshot_record(&self, item: &dyn DownloadItemHandle, id: &str, state: &str, ended_at: Option<f64>, started_at: f64) -> BrowserDownloadRecord {
        let now = self.now();
        let resume = if state == "progressing" || state == "interrupted" {
            resume_metadata(item.getURLChain(), &item.getMimeType(), &item.getETag(), &item.getLastModifiedTime())
        } else {
            None
        };
        let url = item.getURL();
        let save_path = item.getSavePath();
        let mut value = json!({
            "id": id,
            "url": slice_utf16(&url, BROWSER_RECORD_URL_MAX),
            "urlTruncated": js_utf16_len(&url) > BROWSER_RECORD_URL_MAX,
            "filename": slice_utf16(&item.getFilename(), BROWSER_RECORD_FILENAME_MAX),
            "state": state,
            "startedAt": started_at,
            "receivedBytes": item.getReceivedBytes(),
            "totalBytes": item.getTotalBytes(),
        });
        let object = value.as_object_mut().unwrap();
        if !save_path.is_empty() {
            object.insert("savePath".to_string(), json!(slice_utf16(&save_path, BROWSER_RECORD_PATH_MAX)));
            object.insert("pathTruncated".to_string(), json!(js_utf16_len(&save_path) > BROWSER_RECORD_PATH_MAX));
        }
        if let Some(ended_at) = ended_at {
            object.insert("endedAt".to_string(), json!(ended_at));
        }
        if let Some(resume) = &resume {
            object.insert("resume".to_string(), resume_to_value(resume));
        }
        as_browser_download_entry(&value).unwrap_or_else(|| BrowserDownloadRecord {
            id: id.to_string(),
            url: String::new(),
            url_truncated: None,
            filename: String::new(),
            save_path: None,
            path_truncated: None,
            state: state.to_string(),
            started_at: now,
            ended_at: None,
            received_bytes: 0.0,
            total_bytes: 0.0,
            resume: None,
        })
    }

    /// `replace`: update one row in place; persist + emit when final, else
    /// schedule both throttled writers.
    fn replace_download(&mut self, id: &str, entry: BrowserDownloadRecord, final_event: bool) {
        if !self.state.downloads.iter().any(|candidate| candidate.id == id) {
            return;
        }
        self.state.downloads = self
            .state
            .downloads
            .iter()
            .map(|candidate| if candidate.id == id { entry.clone() } else { candidate.clone() })
            .collect();
        if final_event {
            self.persist_records();
            self.emit_downloads_changed();
        } else {
            self.schedule_records();
            self.schedule_downloads_changed();
        }
    }

    /// `relocateBrowserDownload`: rewrite a finished entry's path.
    pub fn relocate_browser_download(&mut self, id: &str, save_path: &str) -> bool {
        self.ensure_records_loaded();
        if !self.state.downloads.iter().any(|candidate| candidate.id == id) || self.active_downloads.contains_key(id) {
            return false;
        }
        self.state.downloads = self
            .state
            .downloads
            .iter()
            .map(|candidate| {
                if candidate.id == id {
                    BrowserDownloadRecord {
                        save_path: Some(slice_utf16(save_path, BROWSER_RECORD_PATH_MAX)),
                        path_truncated: Some(js_utf16_len(save_path) > BROWSER_RECORD_PATH_MAX),
                        ..candidate.clone()
                    }
                } else {
                    candidate.clone()
                }
            })
            .collect();
        self.download_file_missing.remove(id);
        self.persist_records();
        self.emit_downloads_changed();
        true
    }

    pub fn complete_browser_download_publication(&mut self, id: &str, path: &str, bytes: f64) -> bool {
        self.ensure_records_loaded();
        if self.active_downloads.contains_key(id) || !bytes.is_finite() || bytes < 0.0 { return false; }
        let Some(mut entry) = self.state.downloads.iter().find(|entry| entry.id == id).cloned() else { return false; };
        if entry.save_path.as_deref() != Some(path) || entry.path_truncated == Some(true) { return false; }
        if entry.state != "completed" { entry.ended_at = Some(self.now()); }
        entry.state = "completed".to_string();
        entry.received_bytes = bytes;
        entry.total_bytes = bytes;
        entry.resume = None;
        entry.ended_at = entry.ended_at.or_else(|| Some(self.now()));
        self.download_file_missing.remove(id);
        self.replace_download(id, entry, true);
        true
    }

    pub fn persist_download_transaction(&mut self) -> Result<(), String> {
        self.host.save_records_checked(&self.state.history, &self.state.downloads)
    }

    /// `clearBrowserHistory`.
    pub fn clear_browser_history(&mut self) -> BrowserDataSnapshot {
        self.ensure_records_loaded();
        self.state.history = Vec::new();
        self.persist_records();
        self.get_browser_data()
    }

    /// `clearBrowserDownloads`: keep only entries that are still active.
    pub fn clear_browser_downloads(&mut self) -> BrowserDataSnapshot {
        self.ensure_records_loaded();
        self.state.downloads.retain(|entry| self.active_downloads.contains_key(&entry.id));
        self.download_file_missing.clear();
        self.persist_records();
        self.emit_downloads_changed();
        self.get_browser_data()
    }

    /// `removeBrowserDownload`: only a finished, inactive entry.
    pub fn remove_browser_download(&mut self, id: &str) -> bool {
        self.ensure_records_loaded();
        let Some(entry) = self.state.downloads.iter().find(|candidate| candidate.id == id).cloned() else { return false };
        if entry.state == "progressing" || self.active_downloads.contains_key(id) {
            return false;
        }
        self.state.downloads.retain(|candidate| candidate.id != entry.id);
        self.download_file_missing.remove(id);
        self.persist_records();
        self.emit_downloads_changed();
        true
    }

    /// `getBrowserDownloadItems`: public entries plus `fileMissing` for
    /// completed, untruncated paths and the live control state.
    pub fn get_browser_download_items(&mut self) -> Vec<BrowserDownloadItem> {
        self.ensure_records_loaded();
        let downloads = self.state.downloads.clone();
        downloads
            .iter()
            .map(|entry| {
                let missing = if entry.state == "completed" && entry.path_truncated != Some(true) {
                    self.download_file_missing.get(&entry.id).copied()
                } else {
                    None
                };
                let (active, resumable, speed) = match self.active_downloads.get(&entry.id) {
                    Some(item) => live_download_state(entry, item.as_ref()),
                    None => (None, None, None),
                };
                let entry = public_download(entry);
                BrowserDownloadItem {
                    id: entry.id,
                    url: entry.url,
                    url_truncated: entry.urlTruncated,
                    filename: entry.filename,
                    save_path: entry.savePath,
                    path_truncated: entry.pathTruncated,
                    state: entry.state,
                    started_at: entry.startedAt,
                    ended_at: entry.endedAt,
                    received_bytes: entry.receivedBytes,
                    total_bytes: entry.totalBytes,
                    file_missing: missing,
                    active,
                    resumable,
                    speed,
                }
            })
            .collect()
    }

    /// `controlBrowserDownload`: pause/resume/cancel the live item.
    pub fn control_browser_download(&mut self, request: &BrowserDownloadControl) -> bool {
        self.ensure_records_loaded();
        let changed = {
            let Some(item) = self.active_downloads.get_mut(&request.id) else { return false };
            match request.action.as_str() {
                "pause" => {
                    if item.getState() != "progressing" || item.isPaused() || !item.canPause() {
                        return false;
                    }
                    item.pause()
                }
                "resume" => {
                    if !item.canResume() {
                        return false;
                    }
                    item.resume()
                }
                "cancel" => item.cancel(),
                _ => false,
            }
        };
        if changed {
            self.emit_downloads_changed();
        }
        changed
    }

    pub fn stop_browser_downloads(&mut self) {
        self.pending_opens.clear();
        self.background_check_due.clear();
        self.file_jobs.shutdown();
        self.drain_download_events();
        for item in self.active_downloads.values_mut() { item.stop_for_shutdown(); }
        self.drain_download_events();
        let remaining: Vec<_> = self.active_downloads.keys().cloned().collect();
        for id in remaining { self.handle_download_event(&id, BrowserDownloadEvent::Done { state: "interrupted".to_string() }); }
        self.flush_browser_records();
    }

    // -- retry ----------------------------------------------------------------

    /// `interruptedDownloadOptions`: needs a path, resume metadata with an
    /// eTag or lastModified, an allowed chain and a partial file at least as
    /// large as the received bytes.
    pub fn interrupted_download_options(
        &mut self,
        entry: &BrowserDownloadRecord,
        path: Option<&str>,
        is_allowed_url: &dyn Fn(&str) -> bool,
    ) -> Option<InterruptedDownloadOptions> {
        let resume = entry.resume.as_ref()?;
        let path = path?;
        if resume.e_tag.is_none() && resume.last_modified.is_none() {
            return None;
        }
        if !resume.url_chain.iter().all(|url| is_allowed_url(url)) {
            return None;
        }
        if entry.received_bytes <= 0.0 || entry.total_bytes <= 0.0 || entry.received_bytes >= entry.total_bytes {
            return None;
        }
        let probe = self.interactive_file_stat(path)?;
        let FileStatResult::Probe(probe) = probe else { return None };
        if !probe.stats.isFile() || probe.stats.size < entry.received_bytes {
            return None;
        }
        Some(InterruptedDownloadOptions {
            path: path.to_string(),
            urlChain: resume.url_chain.clone(),
            mimeType: resume.mime_type.clone(),
            offset: entry.received_bytes,
            length: entry.total_bytes,
            lastModified: resume.last_modified.clone(),
            eTag: resume.e_tag.clone(),
            startTime: entry.started_at / 1_000.0,
        })
    }

    /// `retryBrowserDownload`: resume a live item, else recreate or restart
    /// the record once, claiming it for the next matching item.
    pub fn retry_browser_download(&mut self, id: &str, session: &mut dyn BrowserDownloadSession, is_allowed_url: &dyn Fn(&str) -> bool) -> bool {
        self.ensure_records_loaded();
        let resumed = match self.active_downloads.get_mut(id) {
            Some(live) => {
                if live.getState() != "interrupted" || !live.canResume() {
                    return false;
                }
                if !live.resume() { return false; }
                true
            }
            None => false,
        };
        if resumed {
            self.emit_downloads_changed();
            return true;
        }
        let Some(entry) = self.state.downloads.iter().find(|candidate| candidate.id == id).cloned() else { return false };
        if entry.state != "interrupted" || entry.url_truncated == Some(true) || !is_allowed_url(&entry.url) {
            return false;
        }
        let mut urls: HashSet<String> = HashSet::new();
        urls.insert(entry.url.clone());
        if let Some(resume) = &entry.resume {
            for url in &resume.url_chain {
                urls.insert(url.clone());
            }
        }
        if has_pending_retry(&self.pending_retries, id, &urls, self.now()) {
            return false;
        }
        let save_path = match (&entry.save_path, entry.path_truncated) {
            (Some(_), Some(true)) => None,
            (Some(path), _) => Some(path.clone()),
            (None, _) => None,
        };
        let options = if session.supports_interrupted_downloads() {
            self.interrupted_download_options(&entry, save_path.as_deref(), is_allowed_url)
        } else {
            None
        };
        // Re-check the record and the claim after the file probe. The TS compares
        // object identity; Rv records are values, so this compares by value.
        let still_current = self
            .state
            .downloads
            .iter()
            .find(|candidate| candidate.id == id)
            .map(|candidate| candidate == &entry)
            .unwrap_or(false);
        if !still_current || self.active_downloads.contains_key(id) || has_pending_retry(&self.pending_retries, id, &urls, self.now()) {
            return false;
        }
        let now = self.now();
        self.pending_retries.retain(|pending| pending.expires > now);
        self.pending_retries.push(PendingRetry {
            id: id.to_string(),
            urls,
            save_path: save_path.clone(),
            resume: options.is_some(),
            expires: now + DOWNLOAD_RETRY_CLAIM_MS as f64,
        });
        let started = match &options {
            None => session.downloadURL(&entry.url),
            Some(options) => session.createInterruptedDownload(options),
        };
        if !started {
            self.pending_retries.retain(|pending| pending.id != id);
        }
        started
    }

    /// `claimBrowserDownloadRetry`: pair a recreated item with its claim.
    pub fn claim_browser_download_retry(&mut self, item: &dyn DownloadItemHandle, from_page: bool) -> Option<BrowserDownloadRetry> {
        self.claim_browser_download_retry_for(item, from_page, None)
    }

    pub fn claim_browser_download_retry_for(&mut self, item: &dyn DownloadItemHandle, from_page: bool, expected_id: Option<&str>) -> Option<BrowserDownloadRetry> {
        let now = self.now();
        self.pending_retries.retain(|pending| pending.expires > now);
        if from_page {
            return None;
        }
        let mut urls = vec![item.getURL()];
        urls.extend(item.getURLChain());
        let path = item.getSavePath();
        let recreated = item.getState() == "interrupted";
        let index = self.pending_retries.iter().position(|pending| {
            expected_id.is_none_or(|id| pending.id == id) && pending.resume == recreated
                && (!recreated || (!path.is_empty() && pending.save_path.as_deref() == Some(path.as_str())))
                && urls.iter().any(|url| pending.urls.contains(url))
        })?;
        let pending = self.pending_retries.remove(index);
        Some(BrowserDownloadRetry { id: pending.id, savePath: pending.save_path, resume: pending.resume })
    }

    // -- file checks ---------------------------------------------------------

    /// `withTimeout`: whichever settles first wins; an elapsed timeout marks
    /// the key hung and resolves `None`.
    pub fn with_timeout(&mut self, key: &str, started: f64, result: FileStatResult) -> Option<FileStatResult> {
        let elapsed = self.now() - started;
        if elapsed >= DOWNLOAD_FILE_CHECK_TIMEOUT_MS as f64 {
            self.shared.hung.lock().unwrap().insert(key.to_string());
            return None;
        }
        self.shared.hung.lock().unwrap().remove(key);
        Some(result)
    }

    fn run_background_probe(&mut self, path: &str) -> Option<FileStatResult> {
        let result = if self.shared.is_hung(path)
            || self.shared.outstanding_background_count() + 1 > BACKGROUND_FS_CALL_LIMIT
            || self.shared.outstanding_count() + 1 > MAX_OUTSTANDING_FS_CALLS
        {
            None
        } else {
            let started = self.now();
            let probe = {
                let shared = &self.shared;
                background_stat_probe(shared, path, self.fs.as_mut())
            };
            self.with_timeout(path, started, probe)
        };
        self.shared.slots_in_use.fetch_sub(1, AtomicOrdering::SeqCst);
        self.shared.finish_task(path);
        result
    }

    /// `backgroundFileStat`: merge per-path tasks, respect the hung set and
    /// the slot/call limits. A task that must wait for a slot stays registered
    /// and runs from [`Self::pump_background_file_checks`] once one is free.
    pub fn background_file_stat(&mut self, path: &str) -> Option<FileStatResult> {
        if self.fs.uses_process_jobs() {
            let key = format!("background:{path}");
            let now = std::time::Instant::now();
            if let Some(result) = self.file_jobs.take(&key) {
                let result = super::native_file_jobs::file_job_value(result).ok().and_then(|value| super::native_file_jobs::value_to_probe(&value).ok());
                self.background_check_due.insert(path.to_string(), now + Duration::from_secs(if result.is_some() { 1 } else { 30 }));
                return result;
            }
            self.background_check_due.retain(|_, due| *due > now);
            if self.background_check_due.contains_key(path) || self.background_check_due.len() >= 256 { return None; }
            self.file_jobs.request(&key, json!({ "operation": "probe", "path": path, "identity": false }), Duration::from_millis(DOWNLOAD_FILE_CHECK_TIMEOUT_MS as u64), true);
            return None;
        }
        self.pump_background_file_checks();
        if self.shared.tasks.lock().unwrap().contains_key(path) {
            return None;
        }
        if self.shared.is_hung(path) {
            return None;
        }
        if !self.shared.register_task(path) {
            return None;
        }
        if self.shared.slots_in_use() >= BACKGROUND_FILE_CHECK_SLOTS {
            self.shared.waiters.lock().unwrap().push_back(path.to_string());
            return None;
        }
        self.shared.slots_in_use.fetch_add(1, AtomicOrdering::SeqCst);
        self.run_background_probe(path)
    }

    /// `acquireBackgroundSlot` / `releaseBackgroundSlot`: run queued probes
    /// while a slot is free.
    pub fn pump_background_file_checks(&mut self) {
        loop {
            if self.shared.slots_in_use() >= BACKGROUND_FILE_CHECK_SLOTS {
                break;
            }
            let Some(path) = self.shared.waiters.lock().unwrap().pop_front() else { break };
            self.shared.slots_in_use.fetch_add(1, AtomicOrdering::SeqCst);
            self.run_background_probe(&path);
        }
    }

    /// `interactiveFileStat`: one identity probe per path, capped by the
    /// outstanding-call budget.
    pub fn interactive_file_stat(&mut self, path: &str) -> Option<FileStatResult> {
        if self.fs.uses_process_jobs() {
            let key = identity_key(path);
            if let Some(result) = self.file_jobs.take(&key) {
                return super::native_file_jobs::file_job_value(result).ok().and_then(|value| super::native_file_jobs::value_to_probe(&value).ok());
            }
            self.file_jobs.request(&key, json!({ "operation": "probe", "path": path, "identity": true }), Duration::from_millis(DOWNLOAD_FILE_CHECK_TIMEOUT_MS as u64), false);
            return None;
        }
        let key = identity_key(path);
        if self.shared.tasks.lock().unwrap().contains_key(&key) {
            return None;
        }
        if self.shared.is_hung(path) || self.shared.outstanding_count() + IDENTITY_PROBE_CALLS > MAX_OUTSTANDING_FS_CALLS {
            return None;
        }
        if !self.shared.register_task(&key) {
            return None;
        }
        let started = self.now();
        let probe = {
            let shared = &self.shared;
            identity_probe(shared, path, self.fs.as_mut())
        };
        let result = self.with_timeout(&key, started, probe);
        self.shared.finish_task(&key);
        result
    }

    /// `refreshBrowserDownloadFiles`: stat every completed, untruncated path
    /// (optionally only the given ids), record the missing flag and report
    /// whether anything changed.
    pub fn refresh_browser_download_files(&mut self, ids: Option<&[String]>) -> bool {
        self.ensure_records_loaded();
        let targets: Vec<BrowserDownloadRecord> = self
            .state
            .downloads
            .iter()
            .filter(|entry| {
                entry.state == "completed"
                    && entry.save_path.is_some()
                    && entry.path_truncated != Some(true)
                    && ids.map(|ids| ids.contains(&entry.id)).unwrap_or(true)
            })
            .cloned()
            .collect();
        let mut changed = false;
        for entry in targets {
            let Some(save_path) = entry.save_path.clone() else { continue };
            let result = self.background_file_stat(&save_path);
            let exists = file_exists(result.as_ref());
            let still_listed = self.state.downloads.iter().any(|candidate| candidate.id == entry.id);
            let Some(exists) = exists else { continue };
            if !still_listed || self.download_file_missing.get(&entry.id) == Some(&!exists) {
                continue;
            }
            self.download_file_missing.insert(entry.id.clone(), !exists);
            changed = true;
            self.schedule_downloads_changed();
        }
        if changed {
            self.emit_downloads_changed();
        }
        changed
    }

    /// `readBrowserDownloads`: kick a refresh and return the current items.
    pub fn read_browser_downloads(&mut self) -> Vec<BrowserDownloadItem> {
        self.refresh_browser_download_files(None);
        self.get_browser_download_items()
    }

    // -- open/show dialog ------------------------------------------------------

    /// `openBrowserDownload`: validate the entry, probe the path and drive the
    /// blocked / confirm / re-check / open-or-fail dialogs.
    pub fn open_browser_download(
        &mut self,
        request: &BrowserDownloadOpenRequest,
        shell: &mut dyn BrowserDownloadShell,
        dialogs: &mut dyn BrowserDownloadDialogs,
        strings: &BrowserDownloadDialogStrings,
        platform: &str,
    ) -> bool {
        self.ensure_records_loaded();
        let Some(entry) = self.state.downloads.iter().find(|candidate| candidate.id == request.id).cloned() else { return false };
        if entry.state != "completed" || entry.save_path.is_none() || entry.path_truncated == Some(true) || !matches!(request.action.as_str(), "open" | "show") { return false; }
        if self.pending_opens.iter().any(|pending| pending.entry.id == request.id) { return true; }
        if self.pending_opens.len() >= 16 { return false; }
        self.open_sequence = self.open_sequence.wrapping_add(1);
        let mut pending = PendingDownloadOpen { entry, action: request.action.clone(), key: format!("open:{}:{}", request.id, self.open_sequence), before: None, strings: strings.clone(), platform: platform.to_string() };
        match self.advance_download_open(&mut pending, shell, dialogs) {
            Some(result) => result,
            None => { self.pending_opens.push(pending); true }
        }
    }

    pub fn pump_browser_download_opens(&mut self, shell: &mut dyn BrowserDownloadShell, dialogs: &mut dyn BrowserDownloadDialogs) {
        let pending = std::mem::take(&mut self.pending_opens);
        for mut pending in pending {
            if self.advance_download_open(&mut pending, shell, dialogs).is_none() { self.pending_opens.push(pending); }
        }
    }

    fn open_file_probe(&mut self, key: &str, path: &str) -> Option<Option<FileStatResult>> {
        if !self.fs.uses_process_jobs() { return Some(self.interactive_file_stat(path)); }
        if let Some(result) = self.file_jobs.take(key) {
            return Some(super::native_file_jobs::file_job_value(result).ok().and_then(|value| super::native_file_jobs::value_to_probe(&value).ok()));
        }
        if !self.file_jobs.request(key, json!({ "operation": "probe", "path": path, "identity": true }), Duration::from_millis(DOWNLOAD_FILE_CHECK_TIMEOUT_MS as u64), false) { return Some(None); }
        None
    }

    fn advance_download_open(&mut self, pending: &mut PendingDownloadOpen, shell: &mut dyn BrowserDownloadShell, dialogs: &mut dyn BrowserDownloadDialogs) -> Option<bool> {
        let entry = &pending.entry;
        let path = entry.save_path.clone()?;
        if !self.state.downloads.iter().any(|current| current.id == entry.id && current.save_path == entry.save_path && current.state == "completed") { return Some(false); }
        let result = self.open_file_probe(&pending.key, &path)?;
        let name = basename(&path);
        let strings = &pending.strings;
        let show_failure = |dialogs: &mut dyn BrowserDownloadDialogs, detail: &str| -> bool {
            let failed = &strings.openFailedDialog;
            let detail = match detail { "unavailable" => &failed.unavailable, "changed" => &failed.changed, _ => &failed.detail };
            dialogs.showMessageBox(&MessageBoxOptions { kind: "error".to_string(), title: failed.title.clone(), message: replace_name(&failed.message, &name), detail: detail.clone(), buttons: vec![failed.ok.clone()], defaultId: 0, cancelId: 0, noLink: true });
            true
        };
        if let Some(before) = &pending.before {
            let Some(confirmed) = result else { return Some(show_failure(dialogs, "unavailable")); };
            let FileStatResult::Probe(probe) = &confirmed else { return Some(show_failure(dialogs, "changed")); };
            if !same_file(before, Some(&confirmed)) || isExecutableTarget(&path, probe, &pending.platform) { return Some(show_failure(dialogs, "changed")); }
            let error = shell.openPath(&path);
            if error.is_empty() { return Some(true); }
            self.log_warn(&format!("[kimi-desktop] could not open download: {error}"));
            let failed = &strings.openFailedDialog;
            dialogs.showMessageBox(&MessageBoxOptions { kind: "error".to_string(), title: failed.title.clone(), message: replace_name(&failed.message, &name), detail: readable_open_error(&error).unwrap_or_else(|| failed.detail.clone()), buttons: vec![failed.ok.clone()], defaultId: 0, cancelId: 0, noLink: true });
            return Some(true);
        }
        if file_exists(result.as_ref()) == Some(false) {
            self.download_file_missing.insert(entry.id.clone(), true);
            self.emit_downloads_changed();
            return Some(false);
        }
        let probe = match result {
            Some(FileStatResult::Probe(probe)) => probe,
            Some(FileStatResult::Error(_)) => return Some(show_failure(dialogs, "detail")),
            None => return Some(show_failure(dialogs, "unavailable")),
        };
        if pending.action == "show" { shell.showItemInFolder(&path); return Some(true); }
        if isExecutableTarget(&path, &probe, &pending.platform) {
            let blocked = &strings.blockedDialog;
            let choice = dialogs.showMessageBox(&MessageBoxOptions { kind: "warning".to_string(), title: blocked.title.clone(), message: replace_name(&blocked.message, &name), detail: blocked.detail.clone(), buttons: vec![blocked.showInFolder.clone(), blocked.ok.clone()], defaultId: 1, cancelId: 1, noLink: true });
            if choice == 0 { shell.showItemInFolder(&path); }
            return Some(true);
        }
        let confirm = &strings.openDialog;
        let choice = dialogs.showMessageBox(&MessageBoxOptions { kind: "question".to_string(), title: confirm.title.clone(), message: replace_name(&confirm.message, &name), detail: confirm.detail.clone(), buttons: vec![confirm.open.clone(), confirm.cancel.clone()], defaultId: 0, cancelId: 1, noLink: true });
        if choice != 0 { return Some(true); }
        pending.before = Some(probe);
        pending.key.push_str(":confirmed");
        self.advance_download_open(pending, shell, dialogs)
    }

    // -- test hooks ------------------------------------------------------------

    /// `getBrowserFileCheckStateForTest`.
    pub fn get_browser_file_check_state_for_test(&self) -> FileCheckStateForTest {
        if self.fs.uses_process_jobs() {
            let (running, queued) = self.file_jobs.counts();
            return FileCheckStateForTest { tasks: running + queued, queued, outstanding: running, hung: 0 };
        }
        FileCheckStateForTest {
            tasks: self.shared.task_count(),
            queued: self.shared.queued_count(),
            outstanding: self.shared.outstanding_count(),
            hung: self.shared.hung_count(),
        }
    }

    /// `resetBrowserDataForTest`: drop every timer, listener and cache and
    /// mark the records loaded so the next access does not re-read them.
    pub fn reset_browser_data_for_test(&mut self) {
        if let Some(handle) = self.records_timer.take() {
            self.timers.clear_timeout(handle);
        }
        if let Some(handle) = self.downloads_timer.take() {
            self.timers.clear_timeout(handle);
        }
        self.download_listeners.clear();
        self.pending_opens.clear();
        self.file_jobs.shutdown();
        self.background_check_due.clear();
        self.download_file_missing.clear();
        self.active_downloads.clear();
        self.started_at_by_id.clear();
        self.download_events.borrow_mut().clear();
        self.pending_retries.clear();
        self.shared.reset();
        self.state.history.clear();
        self.state.downloads.clear();
        self.state.history_sequence = 0;
        self.state.download_sequence = 0;
        self.state.records_loaded = true;
    }
}

/// `getBrowserFileCheckStateForTest`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileCheckStateForTest {
    pub tasks: usize,
    pub queued: usize,
    pub outstanding: usize,
    pub hung: usize,
}

/// `hasPendingRetry`: an unexpired claim for the id or one of its URLs.
fn has_pending_retry(pending_retries: &[PendingRetry], id: &str, urls: &HashSet<String>, now: f64) -> bool {
    pending_retries
        .iter()
        .any(|pending| pending.expires > now && (pending.id == id || urls.iter().any(|url| pending.urls.contains(url))))
}

/// `resolveAgentDownloadLocation` with the TS three-value access. The existing
/// helper only knows granted/denied, so the unknown branch is applied here and
/// the denied fallback reuses it.
pub fn resolve_agent_download_location_value(
    custom: Option<&str>,
    access: BrowserDownloadsAccess,
    downloads: &str,
    kimi_code_home: Option<&str>,
    home_dir: &str,
) -> BrowserAgentDownloadLocationRecord {
    if let Some(custom) = custom.filter(|value| !value.is_empty()) {
        return BrowserAgentDownloadLocationRecord { path: custom.to_string(), custom: true, fallback: false, access };
    }
    if access == BrowserDownloadsAccess::Denied {
        let location = resolve_agent_download_location(None, AgentBrowserDownloadsAccess::Denied, downloads, kimi_code_home, home_dir);
        return BrowserAgentDownloadLocationRecord { path: location.path, custom: false, fallback: location.fallback, access };
    }
    BrowserAgentDownloadLocationRecord { path: downloads.to_string(), custom: false, fallback: false, access }
}

/// `writeProbePath`: the random write-probe file name.
pub fn write_probe_path(directory: &str) -> String {
    join_directory_path(directory, &format!(".kimi-code-write-probe-{}", uuid_v4_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    // -- fakes -------------------------------------------------------------

    struct FakeHostState {
        preferences: RefCell<BrowserPreferences>,
        history: RefCell<Vec<BrowserHistoryEntry>>,
        downloads: RefCell<Vec<BrowserDownloadRecord>>,
        access: RefCell<BrowserDownloadsAccess>,
        saved_records: Cell<usize>,
    }

    impl Default for FakeHostState {
        fn default() -> Self {
            Self {
                preferences: RefCell::new(BrowserPreferences::defaults()),
                history: RefCell::default(),
                downloads: RefCell::default(),
                access: RefCell::default(),
                saved_records: Cell::default(),
            }
        }
    }

    struct FakeHost {
        state: Rc<FakeHostState>,
    }

    impl FakeHost {
        fn new(preferences: BrowserPreferences) -> Self {
            Self { state: Rc::new(FakeHostState { preferences: RefCell::new(preferences), ..Default::default() }) }
        }
    }

    impl BrowserDataHost for FakeHost {
        fn preferences(&self) -> BrowserPreferences {
            self.state.preferences.borrow().clone()
        }
        fn save_preferences(&self, preferences: &BrowserPreferences) {
            *self.state.preferences.borrow_mut() = preferences.clone();
        }
        fn records(&self) -> (Vec<BrowserHistoryEntry>, Vec<BrowserDownloadRecord>) {
            (self.state.history.borrow().clone(), self.state.downloads.borrow().clone())
        }
        fn save_records(&self, history: &[BrowserHistoryEntry], downloads: &[BrowserDownloadRecord]) {
            self.state.saved_records.set(self.state.saved_records.get() + 1);
            *self.state.history.borrow_mut() = history.to_vec();
            *self.state.downloads.borrow_mut() = downloads.to_vec();
        }
        fn downloads_access(&self) -> BrowserDownloadsAccess {
            *self.state.access.borrow()
        }
        fn save_downloads_access(&self, access: BrowserDownloadsAccess) {
            *self.state.access.borrow_mut() = access;
        }
    }

    #[derive(Default)]
    struct FakeTimersState {
        next: Cell<u64>,
        scheduled: RefCell<Vec<(u64, i64)>>,
        cleared: RefCell<Vec<u64>>,
    }

    #[derive(Clone, Default)]
    struct FakeTimers {
        state: Rc<FakeTimersState>,
    }

    impl BrowserDataTimers for FakeTimers {
        fn set_timeout(&self, delay_ms: i64) -> u64 {
            let handle = self.state.next.get() + 1;
            self.state.next.set(handle);
            self.state.scheduled.borrow_mut().push((handle, delay_ms));
            handle
        }
        fn clear_timeout(&self, handle: u64) {
            self.state.cleared.borrow_mut().push(handle);
        }
        fn unref(&self, _handle: u64) {}
    }

    #[derive(Default)]
    struct FakeClock {
        now: Cell<f64>,
        step: Cell<f64>,
    }

    impl FakeClock {
        fn at(now: f64) -> Rc<Self> {
            Rc::new(Self { now: Cell::new(now), step: Cell::new(0.0) })
        }
    }

    #[derive(Clone)]
    struct FakeClockAdapter(Rc<FakeClock>);

    impl BrowserDataClock for FakeClockAdapter {
        fn now_ms(&self) -> f64 {
            let value = self.0.now.get();
            let step = self.0.step.get();
            if step != 0.0 {
                self.0.now.set(value + step);
            }
            value
        }
        fn sleep_ms(&self, _ms: i64) {}
    }

    #[derive(Default)]
    struct FakeFsData {
        files: HashMap<String, BrowserFileStats>,
        links: HashMap<String, BrowserFileStats>,
        reals: HashMap<String, String>,
        errors: HashMap<String, FsError>,
        directories: HashSet<String>,
        stat_calls: usize,
        /// Applied just before the Nth stat of a path (1-based), like a file
        /// changing while a dialog is open.
        scripted_stat_changes: Vec<(String, usize, BrowserFileStats)>,
        /// Per-path stat counts, used by `scripted_stat_changes`.
        stat_calls_by_path: HashMap<String, usize>,
    }

    #[derive(Clone, Default)]
    struct FakeFs {
        data: Rc<RefCell<FakeFsData>>,
    }

    impl FakeFs {
        fn present(path: &str) -> Self {
            let fs = Self::default();
            let mut data = fs.data.borrow_mut();
            data.files.insert(path.to_string(), BrowserFileStats { kind: FileStatKind::File, mode: 0o644, size: 4.0, dev: 1.0, ino: 2.0, mtimeMs: 10.0, ctimeMs: 20.0 });
            data.links.insert(path.to_string(), BrowserFileStats { kind: FileStatKind::File, dev: 1.0, ino: 2.0, ..Default::default() });
            data.reals.insert(path.to_string(), path.to_string());
            drop(data);
            fs
        }
    }

    impl BrowserFileSystem for FakeFs {
        fn stat(&mut self, path: &str) -> Result<BrowserFileStats, FsError> {
            let mut data = self.data.borrow_mut();
            data.stat_calls += 1;
            let calls = data.stat_calls_by_path.entry(path.to_string()).or_insert(0);
            *calls += 1;
            let calls = *calls;
            if let Some(index) = data.scripted_stat_changes.iter().position(|(target, at, _)| target == path && *at == calls) {
                let (_, _, next) = data.scripted_stat_changes.remove(index);
                data.files.insert(path.to_string(), next);
            }
            if let Some(error) = data.errors.get(path) {
                return Err(error.clone());
            }
            data.files.get(path).copied().ok_or_else(|| FsError::new("ENOENT"))
        }
        fn lstat(&mut self, path: &str) -> Result<BrowserFileStats, FsError> {
            let data = self.data.borrow();
            if let Some(error) = data.errors.get(path) {
                return Err(error.clone());
            }
            data.links.get(path).copied().ok_or_else(|| FsError::new("ENOENT"))
        }
        fn realpath(&mut self, path: &str) -> Result<String, FsError> {
            let data = self.data.borrow();
            if let Some(error) = data.errors.get(path) {
                return Err(error.clone());
            }
            data.reals.get(path).cloned().ok_or_else(|| FsError::new("ENOENT"))
        }
        fn readdir(&mut self, path: &str) -> Result<Vec<String>, FsError> {
            let data = self.data.borrow();
            if let Some(error) = data.errors.get(path) {
                return Err(error.clone());
            }
            if data.directories.contains(path) {
                Ok(Vec::new())
            } else {
                Err(FsError::new("ENOENT"))
            }
        }
        fn write_probe(&mut self, path: &str) -> Result<(), FsError> {
            let mut data = self.data.borrow_mut();
            if let Some(error) = data.errors.get(path) {
                return Err(error.clone());
            }
            data.files.insert(path.to_string(), BrowserFileStats::default());
            Ok(())
        }
        fn unlink(&mut self, path: &str) -> Result<(), FsError> {
            self.data.borrow_mut().files.remove(path);
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeItemData {
        url: String,
        chain: Vec<String>,
        mime: String,
        e_tag: String,
        last_modified: String,
        filename: String,
        save_path: String,
        start_time: f64,
        received: f64,
        total: f64,
        state: String,
        paused: bool,
        can_resume: Option<bool>,
        speed: f64,
        control_fails: bool,
    }

    #[derive(Default)]
    struct FakeItemHandles {
        data: RefCell<FakeItemData>,
        updated: RefCell<Option<Box<dyn FnMut(&str)>>>,
        done: RefCell<Option<Box<dyn FnOnce(&str)>>>,
        pause_calls: Cell<u32>,
        resume_calls: Cell<u32>,
        cancel_calls: Cell<u32>,
    }

    struct FakeItem {
        handles: Rc<FakeItemHandles>,
    }

    fn fake_download(url: &str, save_path: &str) -> (FakeItem, Rc<FakeItemHandles>) {
        let handles = Rc::new(FakeItemHandles::default());
        *handles.data.borrow_mut() = FakeItemData {
            url: url.to_string(),
            chain: vec![url.to_string()],
            mime: "application/zip".to_string(),
            e_tag: "\"v1\"".to_string(),
            last_modified: "Tue, 15 Sep 2026 10:00:00 GMT".to_string(),
            filename: "file.zip".to_string(),
            save_path: save_path.to_string(),
            start_time: 1_700_000_000.0,
            received: 10.0,
            total: 100.0,
            state: "progressing".to_string(),
            ..Default::default()
        };
        (FakeItem { handles: handles.clone() }, handles)
    }

    impl DownloadItemHandle for FakeItem {
        fn getURL(&self) -> String { self.handles.data.borrow().url.clone() }
        fn getURLChain(&self) -> Vec<String> { self.handles.data.borrow().chain.clone() }
        fn getMimeType(&self) -> String { self.handles.data.borrow().mime.clone() }
        fn getETag(&self) -> String { self.handles.data.borrow().e_tag.clone() }
        fn getLastModifiedTime(&self) -> String { self.handles.data.borrow().last_modified.clone() }
        fn getFilename(&self) -> String { self.handles.data.borrow().filename.clone() }
        fn getSavePath(&self) -> String { self.handles.data.borrow().save_path.clone() }
        fn getStartTime(&self) -> f64 { self.handles.data.borrow().start_time }
        fn getReceivedBytes(&self) -> f64 { self.handles.data.borrow().received }
        fn getTotalBytes(&self) -> f64 { self.handles.data.borrow().total }
        fn getState(&self) -> String { self.handles.data.borrow().state.clone() }
        fn isPaused(&self) -> bool { self.handles.data.borrow().paused }
        fn getCurrentBytesPerSecond(&self) -> f64 { self.handles.data.borrow().speed }
        fn canResume(&self) -> bool {
            let data = self.handles.data.borrow();
            data.can_resume.unwrap_or(data.paused || data.state == "interrupted")
        }
        fn pause(&mut self) -> bool {
            if self.handles.data.borrow().control_fails { return false; }
            self.handles.data.borrow_mut().paused = true;
            self.handles.pause_calls.set(self.handles.pause_calls.get() + 1);
            true
        }
        fn resume(&mut self) -> bool {
            if self.handles.data.borrow().control_fails { return false; }
            {
                let mut data = self.handles.data.borrow_mut();
                data.paused = false;
                data.state = "progressing".to_string();
            }
            self.handles.resume_calls.set(self.handles.resume_calls.get() + 1);
            true
        }
        fn cancel(&mut self) -> bool {
            if self.handles.data.borrow().control_fails { return false; }
            self.handles.data.borrow_mut().state = "cancelled".to_string();
            self.handles.cancel_calls.set(self.handles.cancel_calls.get() + 1);
            true
        }
        fn on_updated(&mut self, callback: Box<dyn FnMut(&str)>) {
            *self.handles.updated.borrow_mut() = Some(callback);
        }
        fn once_done(&mut self, callback: Box<dyn FnOnce(&str)>) {
            *self.handles.done.borrow_mut() = Some(callback);
        }
    }

    #[derive(Default)]
    struct FakeSession {
        interrupted: Vec<InterruptedDownloadOptions>,
        urls: Vec<String>,
        restart_only: bool,
        fail: bool,
    }

    impl BrowserDownloadSession for FakeSession {
        fn supports_interrupted_downloads(&self) -> bool { !self.restart_only }
        fn createInterruptedDownload(&mut self, options: &InterruptedDownloadOptions) -> bool {
            self.interrupted.push(options.clone());
            !self.fail
        }
        fn downloadURL(&mut self, url: &str) -> bool {
            self.urls.push(url.to_string());
            !self.fail
        }
    }

    #[derive(Default)]
    struct FakeShell {
        opened: Vec<String>,
        revealed: Vec<String>,
        open_result: String,
    }

    impl BrowserDownloadShell for FakeShell {
        fn openPath(&mut self, path: &str) -> String {
            self.opened.push(path.to_string());
            self.open_result.clone()
        }
        fn showItemInFolder(&mut self, path: &str) {
            self.revealed.push(path.to_string());
        }
    }

    #[derive(Default)]
    struct FakeDialogs {
        choices: VecDeque<i64>,
        options: Vec<MessageBoxOptions>,
    }

    impl BrowserDownloadDialogs for FakeDialogs {
        fn showMessageBox(&mut self, options: &MessageBoxOptions) -> i64 {
            self.options.push(options.clone());
            self.choices.pop_front().unwrap_or(0)
        }
    }

    fn strings() -> BrowserDownloadDialogStrings {
        BrowserDownloadDialogStrings {
            openDialog: OpenDialogStrings {
                title: "Open".into(),
                message: "Open “{name}”?".into(),
                detail: "open detail".into(),
                open: "Open".into(),
                cancel: "Cancel".into(),
            },
            blockedDialog: BlockedDialogStrings {
                title: "Blocked".into(),
                message: "“{name}” is a program or script".into(),
                detail: "blocked detail".into(),
                showInFolder: "Show in folder".into(),
                ok: "OK".into(),
            },
            openFailedDialog: OpenFailedDialogStrings {
                title: "Failed".into(),
                message: "“{name}” couldn’t be opened".into(),
                detail: "failed detail".into(),
                unavailable: "unavailable detail".into(),
                changed: "changed detail".into(),
                ok: "OK".into(),
            },
        }
    }

    fn store_with_clock(fs: FakeFs) -> (BrowserDataStore, Rc<FakeClock>, Rc<FakeHostState>) {
        let host = FakeHost::new(BrowserPreferences::defaults());
        let host_state = host.state.clone();
        let clock = FakeClock::at(0.0);
        let store = BrowserDataStore::new(host, FakeTimers::default(), FakeClockAdapter(clock.clone()), fs);
        (store, clock, host_state)
    }

    fn simple_store() -> BrowserDataStore {
        store_with_clock(FakeFs::default()).0
    }

    // -- history -----------------------------------------------------------

    #[core::prelude::v1::test]
    fn dedupes_history_within_five_seconds_and_keeps_the_id() {
        let (mut store, clock, _) = store_with_clock(FakeFs::default());
        clock.now.set(1_000.0);
        store.ensure_records_loaded();
        store.record_browser_history("https://example.com/", "Example", None);
        let first_id = store.state.history[0].id.clone();
        store.record_browser_history("https://example.com/", "Example Domain", Some("https://example.com/favicon.ico"));
        assert_eq!(store.state.history.len(), 1);
        assert_eq!(store.state.history[0].id, first_id);
        assert_eq!(store.state.history[0].title, "Example Domain");
        assert_eq!(store.state.history[0].favicon.as_deref(), Some("https://example.com/favicon.ico"));
    }

    #[core::prelude::v1::test]
    fn appends_a_new_visit_after_the_dedupe_window() {
        let (mut store, clock, _) = store_with_clock(FakeFs::default());
        clock.now.set(1_000.0);
        store.ensure_records_loaded();
        store.record_browser_history("https://example.com/", "First", None);
        clock.now.set(7_000.0);
        store.record_browser_history("https://example.com/", "Second", None);
        assert_eq!(store.state.history.len(), 2);
        assert_eq!(store.state.history[0].title, "Second");
        assert_eq!(store.state.history[0].id, "history-7000-2");
    }

    #[core::prelude::v1::test]
    fn bounds_history_fields_and_rejects_oversized_urls() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        let long_title = "T".repeat(2_000);
        let oversized_favicon = format!("data:image/png;base64,{}", "A".repeat(20_000));
        store.record_browser_history("https://example.com/", &long_title, Some(&oversized_favicon));
        assert_eq!(js_utf16_len(&store.state.history[0].title), 512);
        assert_eq!(store.state.history[0].favicon, None);
        let long_url = format!("https://example.com/{}", "x".repeat(5_000));
        store.record_browser_history(&long_url, "Too long", None);
        assert_eq!(store.state.history.len(), 1);
    }

    #[core::prelude::v1::test]
    fn persists_late_favicons_only_for_existing_entries() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        store.record_browser_history("https://example.com/", "Example", None);
        let visited_at = store.state.history[0].visited_at;
        store.update_browser_history_favicon("https://example.com/", Some("data:image/png;base64,AA=="));
        assert_eq!(store.state.history[0].visited_at, visited_at);
        assert_eq!(store.state.history[0].favicon.as_deref(), Some("data:image/png;base64,AA=="));
        store.clear_browser_history();
        store.update_browser_history_favicon("https://example.com/", Some("data:image/png;base64,AA=="));
        assert!(store.state.history.is_empty());
    }

    #[core::prelude::v1::test]
    fn keeps_at_most_200_history_entries() {
        let (mut store, clock, _) = store_with_clock(FakeFs::default());
        store.ensure_records_loaded();
        for index in 0..205 {
            clock.now.set(index as f64 * 10_000.0);
            store.record_browser_history(&format!("https://example.com/{index}"), "T", None);
        }
        assert_eq!(store.state.history.len(), MAX_HISTORY);
        assert_eq!(store.state.history[0].url, "https://example.com/204");
    }

    // -- records loading ---------------------------------------------------

    #[core::prelude::v1::test]
    fn marks_unfinished_downloads_interrupted_on_load() {
        let host = FakeHost::new(BrowserPreferences::defaults());
        host.state.downloads.borrow_mut().push(BrowserDownloadRecord {
            id: "old-download".into(),
            url: "https://example.com/file.zip".into(),
            url_truncated: None,
            filename: "file.zip".into(),
            save_path: Some("/tmp/file.zip".into()),
            path_truncated: None,
            state: "progressing".into(),
            started_at: 1_700_000_000_000.0,
            ended_at: None,
            received_bytes: 25.0,
            total_bytes: 100.0,
            resume: None,
        });
        let host_state = host.state.clone();
        let mut store = BrowserDataStore::new(host, FakeTimers::default(), FakeClockAdapter(FakeClock::at(0.0)), FakeFs::default());
        let restored = store.get_browser_downloads();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].state, "interrupted");
        assert_eq!(restored[0].receivedBytes, 25.0);
        assert!(restored[0].endedAt.is_some());
        assert_eq!(host_state.saved_records.get(), 1);
        assert_eq!(host_state.downloads.borrow()[0].state, "interrupted");
    }

    // -- preferences -------------------------------------------------------

    #[core::prelude::v1::test]
    fn replaces_presets_only_with_a_valid_list() {
        let mut store = simple_store();
        let presets = json!([{ "name": "Staging", "value": "Custom/1.0" }]);
        let next = store.update_browser_preferences(&BrowserPreferencesPatch { userAgentPresets: Some(presets), ..Default::default() });
        assert_eq!(
            next.preferences.userAgentPresets.iter().map(|preset| (preset.name.as_str(), preset.value.as_str())).collect::<Vec<_>>(),
            vec![("Staging", "Custom/1.0")]
        );
        let duplicate = json!([{ "name": "Staging", "value": "Custom/1.0" }, { "name": "STAGING", "value": "Other/1.0" }]);
        let next = store.update_browser_preferences(&BrowserPreferencesPatch { userAgentPresets: Some(duplicate), ..Default::default() });
        assert_eq!(next.preferences.userAgentPresets.len(), 1);
        let next = store.update_browser_preferences(&BrowserPreferencesPatch { askWhereToSave: Some(false), ..Default::default() });
        assert_eq!(next.preferences.userAgentPresets.len(), 1);
        let next = store.update_browser_preferences(&BrowserPreferencesPatch { userAgentPresets: Some(json!([])), ..Default::default() });
        assert!(next.preferences.userAgentPresets.is_empty());
    }

    #[core::prelude::v1::test]
    fn validates_patched_values_and_keeps_the_rest() {
        let mut store = simple_store();
        let patch = BrowserPreferencesPatch {
            agentControl: Some(false),
            defaultZoomFactor: Some(1.25),
            searchEngine: Some("google".into()),
            customUserAgent: Some(None),
            ..Default::default()
        };
        let next = store.update_browser_preferences(&patch);
        assert!(!next.preferences.agentControl);
        assert_eq!(next.preferences.defaultZoomFactor, 1.25);
        assert_eq!(next.preferences.autoplay, "block");
        let next = store.update_browser_preferences(&BrowserPreferencesPatch { autoplay: Some("https://example.test/media".into()), ..Default::default() });
        assert_eq!(next.preferences.autoplay, "block");
        let next = store.update_browser_preferences(&BrowserPreferencesPatch { autoplay: Some("allow".into()), ..Default::default() });
        assert_eq!(next.preferences.autoplay, "allow");
        let next = store.update_browser_preferences(&BrowserPreferencesPatch { defaultZoomFactor: Some(2.5), ..Default::default() });
        assert_eq!(next.preferences.defaultZoomFactor, 1.25);
        let next = store.update_browser_preferences(&BrowserPreferencesPatch { defaultZoomFactor: Some(0.5), ..Default::default() });
        assert_eq!(next.preferences.defaultZoomFactor, 0.5);
    }

    #[core::prelude::v1::test]
    fn updates_subagent_control_independently() {
        let (mut store, _, host_state) = store_with_clock(FakeFs::default());
        host_state.preferences.borrow_mut().subagentControl = true;
        let next = store.update_browser_preferences(&BrowserPreferencesPatch { agentControl: Some(false), ..Default::default() });
        assert!(!next.preferences.agentControl);
        assert!(next.preferences.subagentControl);
        let next = store.update_browser_preferences(&BrowserPreferencesPatch { subagentControl: Some(false), ..Default::default() });
        assert!(!next.preferences.subagentControl);
    }

    // -- agent download location ------------------------------------------

    #[core::prelude::v1::test]
    fn resolves_the_agent_download_location_and_keeps_the_directory() {
        let (mut store, _, host_state) = store_with_clock(FakeFs::default());
        store.configure_browser_downloads_directory(|| "/Users/me/Downloads".to_string());
        let location = store.get_browser_data().agentDownloads.unwrap();
        assert_eq!(location.path, "/Users/me/Downloads");
        assert!(!location.custom);
        assert!(!location.fallback);
        assert_eq!(location.access, BrowserDownloadsAccess::Unknown);
        *host_state.access.borrow_mut() = BrowserDownloadsAccess::Denied;
        let location = store.get_browser_data().agentDownloads.unwrap();
        assert!(location.fallback);
        assert_eq!(location.access, BrowserDownloadsAccess::Denied);
        store.set_browser_agent_download_directory("/Volumes/Work/agent");
        let location = store.get_browser_data().agentDownloads.unwrap();
        assert!(location.custom);
        assert_eq!(location.path, "/Volumes/Work/agent");
        let next = store.update_browser_preferences(&BrowserPreferencesPatch { agentDownloadLimitBytes: Some(Some(500 * 1_024 * 1_024)), ..Default::default() });
        assert_eq!(next.preferences.agentDownloadDirectory.as_deref(), Some("/Volumes/Work/agent"));
        assert_eq!(next.preferences.agentDownloadLimitBytes, Some(Some(500 * 1_024 * 1_024)));
        let next = store.update_browser_preferences(&BrowserPreferencesPatch {
            agentDownloadDirectory: Some(Value::Null),
            agentDownloadLimitBytes: Some(None),
            ..Default::default()
        });
        assert_eq!(next.preferences.agentDownloadDirectory, None);
        assert_eq!(next.preferences.agentDownloadLimitBytes, Some(None));
    }

    #[core::prelude::v1::test]
    fn revokes_access_only_on_denied_errors_without_a_custom_folder() {
        let (mut store, _, host_state) = store_with_clock(FakeFs::default());
        store.configure_browser_downloads_directory(|| "/Users/me/Downloads".to_string());
        *host_state.access.borrow_mut() = BrowserDownloadsAccess::Granted;
        store.note_browser_downloads_failure(Some("ENOSPC"));
        assert_eq!(*host_state.access.borrow(), BrowserDownloadsAccess::Granted);
        store.note_browser_downloads_failure(Some("EPERM"));
        assert_eq!(*host_state.access.borrow(), BrowserDownloadsAccess::Denied);
        *host_state.access.borrow_mut() = BrowserDownloadsAccess::Granted;
        store.set_browser_agent_download_directory("/Volumes/Work/agent");
        store.note_browser_downloads_failure(Some("EACCES"));
        assert_eq!(*host_state.access.borrow(), BrowserDownloadsAccess::Granted);
    }

    #[core::prelude::v1::test]
    fn ensures_unknown_access_by_probing_the_downloads_directory() {
        let fs = FakeFs::default();
        fs.data.borrow_mut().directories.insert("C:/Users/me/Downloads".into());
        let (mut store, _, host_state) = store_with_clock(fs);
        store.configure_browser_downloads_directory(|| "C:/Users/me/Downloads".to_string());
        let location = store.ensure_browser_downloads_access();
        assert_eq!(location.access, BrowserDownloadsAccess::Granted);
        assert_eq!(*host_state.access.borrow(), BrowserDownloadsAccess::Granted);
    }

    // -- downloads --------------------------------------------------------

    #[core::prelude::v1::test]
    fn tracks_progress_and_completion() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        let (item, _handles) = fake_download("https://example.com/file.zip", "");
        let id = store.track_browser_download(Box::new(item), None);
        let entry = store.get_browser_downloads().remove(0);
        assert_eq!(entry.filename, "file.zip");
        assert_eq!(entry.state, "progressing");
        assert_eq!(entry.receivedBytes, 10.0);
        assert_eq!(entry.savePath, None);
        assert_eq!(id, entry.id);
        assert_eq!(entry.startedAt, 1_700_000_000_000.0);
        store.handle_download_event(&id, BrowserDownloadEvent::Done { state: "completed".into() });
        let entry = store.get_browser_downloads().remove(0);
        assert_eq!(entry.state, "completed");
        assert!(entry.endedAt.is_some());
        store.clear_browser_downloads();
        assert!(store.get_browser_downloads().is_empty());
    }

    #[core::prelude::v1::test]
    fn keeps_running_downloads_when_the_list_is_cleared() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        let (item, _) = fake_download("https://example.com/a.zip", "");
        let id = store.track_browser_download(Box::new(item), None);
        store.clear_browser_downloads();
        assert_eq!(store.get_browser_downloads().len(), 1);
        assert_eq!(store.get_browser_downloads()[0].id, id);
        store.handle_download_event(&id, BrowserDownloadEvent::Done { state: "completed".into() });
        store.clear_browser_downloads();
        assert!(store.get_browser_downloads().is_empty());
    }

    #[core::prelude::v1::test]
    fn evicts_the_oldest_finished_download_first() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        let (item, _) = fake_download("https://example.com/run.zip", "");
        let running_id = store.track_browser_download(Box::new(item), None);
        let mut finished = Vec::new();
        for index in 0..100 {
            let (item, _) = fake_download(&format!("https://example.com/{index}.zip"), "");
            let id = store.track_browser_download(Box::new(item), None);
            finished.push(id.clone());
            store.handle_download_event(&id, BrowserDownloadEvent::Done { state: "completed".into() });
        }
        let ids: Vec<String> = store.get_browser_downloads().iter().map(|entry| entry.id.clone()).collect();
        assert_eq!(ids.len(), 100);
        assert!(ids.contains(&running_id));
        assert!(!ids.contains(&finished[0]));
    }

    #[core::prelude::v1::test]
    fn trims_active_entries_last() {
        let record = |id: &str| BrowserDownloadRecord {
            id: id.to_string(),
            url: String::new(),
            url_truncated: None,
            filename: String::new(),
            save_path: None,
            path_truncated: None,
            state: "completed".into(),
            started_at: 0.0,
            ended_at: None,
            received_bytes: 0.0,
            total_bytes: 0.0,
            resume: None,
        };
        let list = vec![record("a"), record("b"), record("c")];
        let active: HashSet<String> = ["a".to_string()].into_iter().collect();
        let trimmed = trim_downloads(&list, &active, 2);
        assert_eq!(trimmed.iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
        let all_active: HashSet<String> = ["a", "b", "c"].iter().map(|id| id.to_string()).collect();
        let trimmed = trim_downloads(&list, &all_active, 2);
        assert_eq!(trimmed.iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
    }

    #[core::prelude::v1::test]
    fn removes_only_finished_inactive_downloads() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        let (item, _) = fake_download("https://example.com/removed.zip", "");
        let removed_id = store.track_browser_download(Box::new(item), None);
        store.handle_download_event(&removed_id, BrowserDownloadEvent::Done { state: "completed".into() });
        let (item, _) = fake_download("https://example.com/running.zip", "");
        let running_id = store.track_browser_download(Box::new(item), None);
        assert!(!store.remove_browser_download("download-unknown"));
        assert!(!store.remove_browser_download(&running_id));
        assert_eq!(store.get_browser_downloads().len(), 2);
        assert!(store.remove_browser_download(&removed_id));
        assert_eq!(store.get_browser_downloads().len(), 1);
        assert!(!store.remove_browser_download(&removed_id));
    }

    #[core::prelude::v1::test]
    fn keeps_a_live_interrupted_download_but_removes_it_after_done() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        let (item, _) = fake_download("https://example.com/flaky.zip", "");
        let id = store.track_browser_download(Box::new(item), None);
        store.handle_download_event(&id, BrowserDownloadEvent::Updated { state: "interrupted".into() });
        assert_eq!(store.get_browser_downloads()[0].state, "interrupted");
        assert_eq!(store.get_browser_download_items()[0].active, Some(true));
        assert!(!store.remove_browser_download(&id));
        store.handle_download_event(&id, BrowserDownloadEvent::Done { state: "interrupted".into() });
        assert_eq!(store.get_browser_download_items()[0].active, None);
        assert!(store.remove_browser_download(&id));
    }

    #[core::prelude::v1::test]
    fn wires_item_events_into_the_store() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        let (item, handles) = fake_download("https://example.com/events.zip", "");
        let _id = store.track_browser_download(Box::new(item), None);
        (handles.updated.borrow_mut().as_mut().unwrap())("interrupted");
        store.drain_download_events();
        assert_eq!(store.get_browser_downloads()[0].state, "interrupted");
        let done = handles.done.borrow_mut().take().unwrap();
        done("completed");
        store.drain_download_events();
        assert_eq!(store.get_browser_downloads()[0].state, "completed");
    }

    #[core::prelude::v1::test]
    fn publication_recovery_validates_record_identity_and_replays_idempotently() {
        let (mut store, clock, host) = store_with_clock(FakeFs::default());
        clock.now.set(1_000.0);
        let path = "/downloads/published.bin";
        let (item, _) = fake_download("https://example.test/published.bin", path);
        let id = store.track_browser_download(Box::new(item), None);
        assert!(!store.complete_browser_download_publication(&id, path, 128.0));
        store.handle_download_event(&id, BrowserDownloadEvent::Done { state: "interrupted".into() });
        assert!(store.state.downloads[0].resume.is_some());
        assert!(!store.complete_browser_download_publication("unknown", path, 128.0));
        assert!(!store.complete_browser_download_publication(&id, "/downloads/replaced.bin", 128.0));
        for bytes in [-1.0, f64::NAN, f64::INFINITY] { assert!(!store.complete_browser_download_publication(&id, path, bytes)); }
        store.state.downloads[0].path_truncated = Some(true);
        assert!(!store.complete_browser_download_publication(&id, path, 128.0));
        store.state.downloads[0].path_truncated = None;
        assert_eq!(store.state.downloads[0].state, "interrupted");
        clock.now.set(2_000.0);
        assert!(store.complete_browser_download_publication(&id, path, 128.0));
        store.persist_download_transaction().unwrap();
        assert_eq!(store.state.downloads.len(), 1);
        assert_eq!(store.state.downloads[0].id, id);
        assert_eq!(store.state.downloads[0].state, "completed");
        assert_eq!(store.state.downloads[0].received_bytes, 128.0);
        assert_eq!(store.state.downloads[0].total_bytes, 128.0);
        assert!(store.state.downloads[0].resume.is_none());
        assert_eq!(store.state.downloads[0].ended_at, Some(2_000.0));
        assert_eq!(host.downloads.borrow()[0].state, "completed");
        clock.now.set(3_000.0);
        assert!(store.complete_browser_download_publication(&id, path, 128.0));
        assert_eq!(store.state.downloads[0].ended_at, Some(2_000.0));
        assert_eq!(store.state.downloads.len(), 1);
    }

    #[core::prelude::v1::test]
    fn resume_metadata_keeps_valid_optional_fields() {
        let resume = resume_metadata(vec!["https://a.com/x".into()], "application/zip", "\"v1\"", "").unwrap();
        assert_eq!(resume.mime_type.as_deref(), Some("application/zip"));
        assert_eq!(resume.e_tag.as_deref(), Some("\"v1\""));
        assert_eq!(resume.last_modified, None);
        assert!(resume_metadata(Vec::new(), "", "", "").is_none());
        assert!(resume_metadata(vec!["u".repeat(BROWSER_RECORD_URL_MAX + 1)], "", "", "").is_none());
        let too_many: Vec<String> = (0..=BROWSER_DOWNLOAD_URL_CHAIN_MAX).map(|index| format!("https://a.com/{index}")).collect();
        assert!(resume_metadata(too_many, "", "", "").is_none());
    }

    // -- controls ---------------------------------------------------------

    #[core::prelude::v1::test]
    fn pauses_resumes_and_cancels_live_downloads_only() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        let (item, handles) = fake_download("https://example.com/a.zip", "");
        let id = store.track_browser_download(Box::new(item), None);
        assert!(!store.control_browser_download(&BrowserDownloadControl { id: id.clone(), action: "resume".into() }));
        assert!(store.control_browser_download(&BrowserDownloadControl { id: id.clone(), action: "pause".into() }));
        assert!(!store.control_browser_download(&BrowserDownloadControl { id: id.clone(), action: "pause".into() }));
        assert!(store.control_browser_download(&BrowserDownloadControl { id: id.clone(), action: "resume".into() }));
        assert!(store.control_browser_download(&BrowserDownloadControl { id: id.clone(), action: "cancel".into() }));
        assert_eq!(handles.pause_calls.get(), 1);
        assert_eq!(handles.resume_calls.get(), 1);
        assert_eq!(handles.cancel_calls.get(), 1);
        store.handle_download_event(&id, BrowserDownloadEvent::Done { state: "cancelled".into() });
        for action in ["pause", "resume", "cancel"] {
            assert!(!store.control_browser_download(&BrowserDownloadControl { id: id.clone(), action: action.into() }));
            assert!(!store.control_browser_download(&BrowserDownloadControl { id: "download-unknown".into(), action: action.into() }));
        }
        assert_eq!(handles.cancel_calls.get(), 1);
    }

    #[core::prelude::v1::test]
    fn reports_the_live_speed_and_resumability() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        let (item, handles) = fake_download("https://example.com/a.zip", "");
        let id = store.track_browser_download(Box::new(item), None);
        assert_eq!(store.get_browser_download_items()[0].speed, None);
        handles.data.borrow_mut().speed = 5.4 * 1_048_576.0;
        let items = store.get_browser_download_items();
        assert_eq!(items[0].speed, Some(js_round(5.4 * 1_048_576.0)));
        assert_eq!(items[0].active, Some(true));
        store.handle_download_event(&id, BrowserDownloadEvent::Updated { state: "interrupted".into() });
        handles.data.borrow_mut().state = "interrupted".into();
        assert_eq!(store.get_browser_download_items()[0].resumable, Some(true));
        handles.data.borrow_mut().can_resume = Some(false);
        assert_eq!(store.get_browser_download_items()[0].resumable, None);
    }

    // -- file checks ------------------------------------------------------

    #[core::prelude::v1::test]
    fn detects_executable_downloads_by_extension_platform_and_mode() {
        let file = BrowserFileStats { kind: FileStatKind::File, mode: 0o644, ..Default::default() };
        for platform in ["darwin", "linux", "win32"] {
            for extension in EXECUTABLE_DOWNLOAD_EXTENSIONS.all {
                assert!(isExecutableDownload(&format!("/d/a{extension}"), &file, platform));
                assert!(isExecutableDownload(&format!("/d/a{}", extension.to_uppercase()), &file, platform));
            }
        }
        assert!(isExecutableDownload("/d/Installer.Pkg", &file, "darwin"));
        for name in ["tool.py", "gui.PYW", "mod.pyc", "mod.pyo", "app.pyz", "app.PyZw"] {
            for platform in ["win32", "darwin", "linux"] {
                assert!(isExecutableDownload(&format!("/d/{name}"), &file, platform));
            }
        }
        for name in ["notes.pyx.txt", "a.pyd.bak"] {
            assert!(!isExecutableDownload(&format!("/d/{name}"), &file, "win32"));
        }
        for name in ["app.deb", "app.RPM", "app.flatpak", "app.flatpakref", "repo.flatpakrepo", "app.snap", "App.AppImage", "setup.run", "app.desktop", "app.apk", "app.xbps", "app-1.0-1-x86_64.pkg.tar.zst", "app-1.0-1-x86_64.PKG.TAR.XZ"] {
            for platform in ["linux", "darwin", "win32"] {
                assert!(isExecutableDownload(&format!("/d/{name}"), &file, platform), "{name} on {platform}");
            }
        }
        for name in ["source.tar.zst", "backup.tar.xz", "notes.debug", "rerun.txt", "a.jws"] {
            for platform in ["linux", "darwin", "win32"] {
                assert!(!isExecutableDownload(&format!("/d/{name}"), &file, platform), "{name} on {platform}");
            }
        }
        for name in ["help.CHM", "setup.inf", "console.msc", "a.scf", "a.sct", "a.shb", "a.xll", "db.accde", "q.search-ms", "a.searchConnector-ms", "a.themepack", "a.ps1xml"] {
            assert!(isExecutableDownload(&format!("C:\\d\\{name}"), &file, "win32"), "{name}");
        }
        for name in ["photo.webloc", "cert.crt", "archive.cab", "report.pdf"] {
            for platform in ["darwin", "linux", "win32"] {
                assert!(!isExecutableDownload(&format!("/d/{name}"), &file, platform));
            }
        }
        let executable = BrowserFileStats { kind: FileStatKind::File, mode: 0o755, ..Default::default() };
        assert!(isExecutableDownload("/d/tool", &executable, "darwin"));
        assert!(isExecutableDownload("/d/tool", &executable, "linux"));
        assert!(!isExecutableDownload("/d/tool", &executable, "win32"));
        let directory = BrowserFileStats { kind: FileStatKind::Directory, mode: 0o755, ..Default::default() };
        assert!(isExecutableDownload("/d/Thing.bundle", &directory, "darwin"));
        for name in ["report.pdf", "photo.JPG", "archive.zip", "installer.dmg", "notes.txt", "README"] {
            for platform in ["darwin", "linux", "win32"] {
                assert!(!isExecutableDownload(&format!("/d/{name}"), &file, platform));
            }
        }
    }

    #[core::prelude::v1::test]
    fn maps_file_existence_and_identity() {
        let stats = BrowserFileStats { kind: FileStatKind::File, dev: 1.0, ino: 2.0, size: 4.0, mtimeMs: 10.0, ctimeMs: 20.0, ..Default::default() };
        let link = BrowserFileStats { kind: FileStatKind::File, dev: 1.0, ino: 2.0, ..Default::default() };
        let probe = FileProbe { stats, link: Some(link), real: Some("/tmp/a".into()) };
        let same = FileStatResult::Probe(probe.clone());
        assert!(same_file(&probe, Some(&same)));
        let mut changed = probe.clone();
        changed.stats.size = 5.0;
        assert!(!same_file(&probe, Some(&FileStatResult::Probe(changed))));
        let mut retargeted = probe.clone();
        retargeted.real = Some("/tmp/b".into());
        assert!(!same_file(&probe, Some(&FileStatResult::Probe(retargeted))));
        assert!(!same_file(&probe, None));
        assert_eq!(file_exists(Some(&FileStatResult::Probe(probe))), Some(true));
        assert_eq!(file_exists(Some(&FileStatResult::Error(FsError::new("ENOENT")))), Some(false));
        assert_eq!(file_exists(Some(&FileStatResult::Error(FsError::new("EACCES")))), None);
        assert_eq!(file_exists(None), None);
    }

    #[core::prelude::v1::test]
    fn refreshes_completed_download_paths_and_flags_missing_files() {
        let fs = FakeFs::present("/tmp/a.zip");
        let fs_data = fs.data.clone();
        let (mut store, _, _) = store_with_clock(fs);
        store.ensure_records_loaded();
        let (item, _) = fake_download("https://example.com/a.zip", "/tmp/a.zip");
        let id = store.track_browser_download(Box::new(item), None);
        store.handle_download_event(&id, BrowserDownloadEvent::Done { state: "completed".into() });
        // The completed event already re-checks the file (the TS fires `void refresh`).
        assert_eq!(store.get_browser_download_items()[0].file_missing, Some(false));
        assert!(!store.refresh_browser_download_files(None));
        fs_data.borrow_mut().files.remove("/tmp/a.zip");
        assert!(store.refresh_browser_download_files(Some(&[id.clone()])));
        assert_eq!(store.get_browser_download_items()[0].file_missing, Some(true));
        fs_data.borrow_mut().files.insert("/tmp/a.zip".to_string(), BrowserFileStats { kind: FileStatKind::File, ..Default::default() });
        assert_eq!(store.read_browser_downloads()[0].file_missing, Some(false));
    }

    #[core::prelude::v1::test]
    fn relocating_a_finished_download_persists_the_new_path_and_invalidates_missing_state() {
        let (mut store, _, host) = store_with_clock(FakeFs::present("/tmp/original.zip"));
        store.ensure_records_loaded();
        let (item, _) = fake_download("https://example.test/download.zip", "/tmp/original.zip");
        let id = store.track_browser_download(Box::new(item), None);
        assert!(!store.relocate_browser_download(&id, "/tmp/moved.zip"));
        store.handle_download_event(&id, BrowserDownloadEvent::Done { state: "completed".to_string() });
        store.download_file_missing.insert(id.clone(), true);
        assert!(store.relocate_browser_download(&id, "/tmp/moved.zip"));
        assert!(!store.download_file_missing.contains_key(&id));
        assert_eq!(store.state.downloads[0].save_path.as_deref(), Some("/tmp/moved.zip"));
        assert_eq!(host.downloads.borrow()[0].save_path.as_deref(), Some("/tmp/moved.zip"));
        assert_eq!(store.state.downloads[0].id, id);
        assert!(!store.relocate_browser_download("unknown", "/tmp/moved.zip"));
    }

    #[core::prelude::v1::test]
    fn never_checks_a_truncated_path() {
        let fs = FakeFs::default();
        let fs_data = fs.data.clone();
        let (mut store, _, _) = store_with_clock(fs);
        store.ensure_records_loaded();
        store.state.downloads.push(BrowserDownloadRecord {
            id: "cut".into(),
            url: "https://example.com/a".into(),
            url_truncated: None,
            filename: "a".into(),
            save_path: Some("/d/a".into()),
            path_truncated: Some(true),
            state: "completed".into(),
            started_at: 1.0,
            ended_at: Some(2.0),
            received_bytes: 1.0,
            total_bytes: 1.0,
            resume: None,
        });
        assert!(!store.refresh_browser_download_files(None));
        assert_eq!(store.get_browser_download_items()[0].file_missing, None);
        assert_eq!(fs_data.borrow().stat_calls, 0);
    }

    #[core::prelude::v1::test]
    fn times_out_hung_probes_and_skips_repeats() {
        let fs = FakeFs::present("/tmp/hung.zip");
        let fs_data = fs.data.clone();
        let clock = FakeClock::at(0.0);
        clock.step.set(DOWNLOAD_FILE_CHECK_TIMEOUT_MS as f64 + 1.0);
        let mut store = BrowserDataStore::new(FakeHost::new(BrowserPreferences::defaults()), FakeTimers::default(), FakeClockAdapter(clock), fs);
        assert_eq!(store.background_file_stat("/tmp/hung.zip"), None);
        assert!(store.shared.is_hung("/tmp/hung.zip"));
        assert_eq!(store.background_file_stat("/tmp/hung.zip"), None);
        assert_eq!(fs_data.borrow().stat_calls, 1);
        assert_eq!(
            store.get_browser_file_check_state_for_test(),
            FileCheckStateForTest { tasks: 0, queued: 0, outstanding: 0, hung: 1 }
        );
    }

    #[core::prelude::v1::test]
    fn queues_background_probes_when_both_slots_are_busy() {
        let fs = FakeFs::present("/tmp/a.zip");
        let fs_data = fs.data.clone();
        let (mut store, _, _) = store_with_clock(fs);
        store.shared.slots_in_use.fetch_add(2, AtomicOrdering::SeqCst);
        assert_eq!(store.background_file_stat("/tmp/a.zip"), None);
        assert_eq!(store.shared.queued_count(), 1);
        assert_eq!(store.shared.task_count(), 1);
        assert_eq!(fs_data.borrow().stat_calls, 0);
        store.shared.slots_in_use.fetch_sub(2, AtomicOrdering::SeqCst);
        store.pump_background_file_checks();
        assert_eq!(fs_data.borrow().stat_calls, 1);
        assert_eq!(store.shared.queued_count(), 0);
        assert_eq!(store.shared.task_count(), 0);
        assert_eq!(store.shared.outstanding_count(), 0);
        assert_eq!(store.shared.outstanding_background_count(), 0);
    }

    #[core::prelude::v1::test]
    fn bounds_outstanding_calls_across_background_and_interactive_checks() {
        let fs = FakeFs::present("/tmp/a.zip");
        let (mut store, _, _) = store_with_clock(fs);
        let mut generations = Vec::new();
        for _ in 0..MAX_OUTSTANDING_FS_CALLS {
            generations.push(store.shared.begin_call(false));
        }
        assert_eq!(store.background_file_stat("/tmp/a.zip"), None);
        assert_eq!(store.shared.task_count(), 0);
        assert_eq!(store.interactive_file_stat("/tmp/a.zip"), None);
        for generation in generations {
            store.shared.settle_call(generation, false);
        }
        assert_eq!(store.shared.outstanding_count(), 0);
        assert!(store.background_file_stat("/tmp/a.zip").is_some());
    }

    // -- retry ------------------------------------------------------------

    fn retry_store(overrides: Value, partial_bytes: f64) -> (BrowserDataStore, String, Rc<RefCell<FakeFsData>>) {
        let save_path = "/tmp/app.dmg".to_string();
        let mut record = json!({
            "id": "download-old", "url": "https://example.com/app.dmg", "filename": "app.dmg", "savePath": save_path,
            "state": "progressing", "startedAt": 1_758_000_000_000i64,
            "receivedBytes": 43 * 1_048_576, "totalBytes": 397 * 1_048_576,
            "resume": { "urlChain": ["https://example.com/app.dmg", "https://cdn.example.com/app.dmg"], "mimeType": "application/x-apple-diskimage", "eTag": "\"abc\"", "lastModified": "Tue, 15 Sep 2026 10:00:00 GMT" },
        });
        if let (Some(target), Some(source)) = (record.as_object_mut(), overrides.as_object()) {
            for (key, value) in source {
                if value.is_null() {
                    target.remove(key);
                } else {
                    target.insert(key.clone(), value.clone());
                }
            }
        }
        let host = FakeHost::new(BrowserPreferences::defaults());
        host.state.downloads.borrow_mut().push(as_browser_download_entry(&record).unwrap());
        let fs = FakeFs::default();
        let fs_data = fs.data.clone();
        if partial_bytes > 0.0 {
            let mut data = fs_data.borrow_mut();
            data.files.insert(save_path.clone(), BrowserFileStats { kind: FileStatKind::File, size: partial_bytes, ..Default::default() });
            data.links.insert(save_path.clone(), BrowserFileStats { kind: FileStatKind::File, ..Default::default() });
            data.reals.insert(save_path.clone(), save_path.clone());
        }
        let store = BrowserDataStore::new(host, FakeTimers::default(), FakeClockAdapter(FakeClock::at(0.0)), fs);
        (store, save_path, fs_data)
    }

    fn allow_http(value: &str) -> bool {
        value.starts_with("https://") || value.starts_with("http://")
    }

    #[core::prelude::v1::test]
    fn recreates_a_download_from_before_a_restart() {
        let (mut store, save_path, _) = retry_store(json!({}), 43.0 * 1_048_576.0);
        let mut session = FakeSession::default();
        assert!(store.retry_browser_download("download-old", &mut session, &allow_http));
        assert!(session.urls.is_empty());
        assert_eq!(session.interrupted.len(), 1);
        let options = &session.interrupted[0];
        assert_eq!(options.path, save_path);
        assert_eq!(options.offset, 43.0 * 1_048_576.0);
        assert_eq!(options.length, 397.0 * 1_048_576.0);
        assert_eq!(options.startTime, 1_758_000_000.0);
        assert_eq!(options.eTag.as_deref(), Some("\"abc\""));
        assert_eq!(options.mimeType.as_deref(), Some("application/x-apple-diskimage"));
        assert!(!store.retry_browser_download("download-old", &mut session, &allow_http));
    }

    #[core::prelude::v1::test]
    fn restarts_from_the_url_when_the_download_cannot_resume() {
        for (overrides, partial) in [
            (json!({}), 0.0),
            (json!({}), 1_024.0),
            (json!({ "resume": { "urlChain": ["https://example.com/app.dmg"] } }), 43.0 * 1_048_576.0),
            (json!({ "resume": null }), 43.0 * 1_048_576.0),
        ] {
            let (mut store, save_path, _) = retry_store(overrides, partial);
            let mut session = FakeSession::default();
            assert!(store.retry_browser_download("download-old", &mut session, &allow_http));
            assert!(session.interrupted.is_empty());
            assert_eq!(session.urls, vec!["https://example.com/app.dmg".to_string()]);
            let (item, _) = fake_download("https://example.com/app.dmg", &save_path);
            let claim = store.claim_browser_download_retry(&item, false).unwrap();
            assert_eq!(claim, BrowserDownloadRetry { id: "download-old".into(), savePath: Some(save_path.clone()), resume: false });
        }
    }

    #[core::prelude::v1::test]
    fn claims_retries_by_state_path_and_url() {
        let (mut store, save_path, _) = retry_store(json!({}), 43.0 * 1_048_576.0);
        let mut session = FakeSession::default();
        assert!(store.retry_browser_download("download-old", &mut session, &allow_http));
        let (same_page, same_page_handles) = fake_download("https://cdn.example.com/app.dmg", &save_path);
        same_page_handles.data.borrow_mut().state = "interrupted".into();
        assert!(store.claim_browser_download_retry(&same_page, true).is_none());
        let (same_url_restart, _) = fake_download("https://example.com/app.dmg", &save_path);
        assert!(store.claim_browser_download_retry(&same_url_restart, false).is_none());
        let (unrelated, _) = fake_download("https://example.com/other.dmg", "/tmp/other.dmg");
        assert!(store.claim_browser_download_retry(&unrelated, false).is_none());
        let (recreated, recreated_handles) = fake_download("https://cdn.example.com/app.dmg", &save_path);
        recreated_handles.data.borrow_mut().state = "interrupted".into();
        let claim = store.claim_browser_download_retry(&recreated, false).unwrap();
        assert_eq!(claim, BrowserDownloadRetry { id: "download-old".into(), savePath: Some(save_path), resume: true });
        assert!(store.claim_browser_download_retry(&recreated, false).is_none());
    }

    #[core::prelude::v1::test]
    fn refuses_a_second_retry_for_the_same_url_while_pending() {
        let host = FakeHost::new(BrowserPreferences::defaults());
        for (id, filename) in [("download-old", "app.dmg"), ("download-second", "app (1).dmg")] {
            host.state.downloads.borrow_mut().push(BrowserDownloadRecord {
                id: id.into(),
                url: "https://example.com/app.dmg".into(),
                url_truncated: None,
                filename: filename.into(),
                save_path: None,
                path_truncated: None,
                state: "interrupted".into(),
                started_at: 1.0,
                ended_at: None,
                received_bytes: 1.0,
                total_bytes: 2.0,
                resume: None,
            });
        }
        let mut store = BrowserDataStore::new(host, FakeTimers::default(), FakeClockAdapter(FakeClock::at(0.0)), FakeFs::default());
        let mut session = FakeSession::default();
        assert!(store.retry_browser_download("download-old", &mut session, &allow_http));
        assert!(!store.retry_browser_download("download-second", &mut session, &allow_http));
        assert_eq!(session.urls.len(), 1);
        let (item, _) = fake_download("https://example.com/app.dmg", "/tmp/app.dmg");
        let claim = store.claim_browser_download_retry(&item, false).unwrap();
        assert_eq!(claim.id, "download-old");
        assert_eq!(claim.savePath, None);
        assert!(store.retry_browser_download("download-second", &mut session, &allow_http));
    }

    #[core::prelude::v1::test]
    fn refuses_unknown_finished_unsafe_and_truncated_downloads() {
        let (mut store, _, _) = retry_store(json!({ "state": "completed" }), 43.0 * 1_048_576.0);
        let mut session = FakeSession::default();
        assert!(!store.retry_browser_download("download-old", &mut session, &allow_http));
        assert!(!store.retry_browser_download("download-unknown", &mut session, &allow_http));
        for overrides in [
            json!({ "url": "file:///etc/passwd" }),
            json!({ "url": "https://example.com/app.dmg?x", "urlTruncated": true }),
            json!({ "url": "" }),
        ] {
            let (mut store, _, _) = retry_store(overrides, 43.0 * 1_048_576.0);
            assert!(!store.retry_browser_download("download-old", &mut session, &allow_http));
        }
        let (mut store, _, _) = retry_store(json!({ "resume": { "urlChain": ["file:///tmp/app.dmg"], "eTag": "\"abc\"" } }), 43.0 * 1_048_576.0);
        assert!(store.retry_browser_download("download-old", &mut session, &allow_http));
        assert!(session.interrupted.is_empty());
    }

    #[core::prelude::v1::test]
    fn resumes_a_live_interrupted_download() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        let (item, handles) = fake_download("https://example.com/app.dmg", "");
        let id = store.track_browser_download(Box::new(item), None);
        let mut session = FakeSession::default();
        assert!(!store.retry_browser_download(&id, &mut session, &allow_http));
        // Electron updates the item itself; the fake mirrors that state change.
        handles.data.borrow_mut().state = "interrupted".to_string();
        store.handle_download_event(&id, BrowserDownloadEvent::Updated { state: "interrupted".into() });
        handles.data.borrow_mut().can_resume = Some(false);
        assert!(!store.retry_browser_download(&id, &mut session, &allow_http));
        handles.data.borrow_mut().can_resume = None;
        assert!(store.retry_browser_download(&id, &mut session, &allow_http));
        assert!(session.interrupted.is_empty());
        assert!(session.urls.is_empty());
    }

    // -- open dialog ------------------------------------------------------

    fn completed_store(path: &str, fs: FakeFs) -> (BrowserDataStore, String, Rc<RefCell<FakeFsData>>) {
        let fs_data = fs.data.clone();
        let (mut store, _, _) = store_with_clock(fs);
        store.ensure_records_loaded();
        let (item, _) = fake_download("https://example.com/file.zip", path);
        let id = store.track_browser_download(Box::new(item), None);
        store.handle_download_event(&id, BrowserDownloadEvent::Done { state: "completed".into() });
        (store, id, fs_data)
    }

    #[core::prelude::v1::test]
    fn opens_only_on_confirmation_and_reports_changed_files() {
        let (mut store, id, fs_data) = completed_store("/tmp/report.pdf", FakeFs::present("/tmp/report.pdf"));
        let mut shell = FakeShell::default();
        let mut dialogs = FakeDialogs { choices: VecDeque::from([1]), ..Default::default() };
        assert!(store.open_browser_download(&BrowserDownloadOpenRequest { id: id.clone(), action: "open".into() }, &mut shell, &mut dialogs, &strings(), "darwin"));
        assert!(shell.opened.is_empty());
        assert_eq!(dialogs.options[0].kind, "question");
        assert_eq!(dialogs.options[0].message, "Open “report.pdf”?");
        assert_eq!(dialogs.options[0].buttons, vec!["Open".to_string(), "Cancel".to_string()]);
        assert_eq!(dialogs.options[0].cancelId, 1);

        let mut dialogs = FakeDialogs { choices: VecDeque::from([0]), ..Default::default() };
        // The file is rewritten while the confirmation dialog is open, i.e.
        // between the two stats (the first call already consumed stat #1).
        {
            let mut data = fs_data.borrow_mut();
            // The path has already been stat'ed once by the first open call.
            let at = data.stat_calls_by_path.get("/tmp/report.pdf").copied().unwrap_or(0) + 2;
            let file = data.files.get("/tmp/report.pdf").unwrap().clone();
            data.scripted_stat_changes.push(("/tmp/report.pdf".to_string(), at, BrowserFileStats { size: 9.0, ctimeMs: 21.0, ..file }));
        }
        assert!(store.open_browser_download(&BrowserDownloadOpenRequest { id: id.clone(), action: "open".into() }, &mut shell, &mut dialogs, &strings(), "darwin"));
        assert!(shell.opened.is_empty());
        assert_eq!(dialogs.options.last().unwrap().kind, "error");
        assert_eq!(dialogs.options.last().unwrap().detail, "changed detail");
    }

    #[core::prelude::v1::test]
    fn opens_an_unchanged_file_and_shows_errors() {
        let (mut store, id, _) = completed_store("/tmp/same.pdf", FakeFs::present("/tmp/same.pdf"));
        let mut shell = FakeShell::default();
        let mut dialogs = FakeDialogs { choices: VecDeque::from([0]), ..Default::default() };
        assert!(store.open_browser_download(&BrowserDownloadOpenRequest { id: id.clone(), action: "open".into() }, &mut shell, &mut dialogs, &strings(), "darwin"));
        assert_eq!(shell.opened, vec!["/tmp/same.pdf".to_string()]);

        shell.open_result = "No application".to_string();
        let mut dialogs = FakeDialogs { choices: VecDeque::from([0]), ..Default::default() };
        assert!(store.open_browser_download(&BrowserDownloadOpenRequest { id: id.clone(), action: "open".into() }, &mut shell, &mut dialogs, &strings(), "darwin"));
        assert_eq!(dialogs.options.last().unwrap().detail, "No application");
        shell.open_result = "   ".to_string();
        let mut dialogs = FakeDialogs { choices: VecDeque::from([0]), ..Default::default() };
        store.open_browser_download(&BrowserDownloadOpenRequest { id, action: "open".into() }, &mut shell, &mut dialogs, &strings(), "darwin");
        assert_eq!(dialogs.options.last().unwrap().detail, "failed detail");
    }

    #[core::prelude::v1::test]
    fn blocks_programs_and_offers_the_folder() {
        let (mut store, id, _) = completed_store("/tmp/run.sh", FakeFs::present("/tmp/run.sh"));
        let mut shell = FakeShell::default();
        let mut dialogs = FakeDialogs { choices: VecDeque::from([1]), ..Default::default() };
        assert!(store.open_browser_download(&BrowserDownloadOpenRequest { id: id.clone(), action: "open".into() }, &mut shell, &mut dialogs, &strings(), "darwin"));
        assert_eq!(dialogs.options[0].kind, "warning");
        assert_eq!(dialogs.options[0].message, "“run.sh” is a program or script");
        assert_eq!(dialogs.options[0].defaultId, 1);
        assert!(shell.revealed.is_empty());
        let mut dialogs = FakeDialogs { choices: VecDeque::from([0]), ..Default::default() };
        store.open_browser_download(&BrowserDownloadOpenRequest { id, action: "open".into() }, &mut shell, &mut dialogs, &strings(), "darwin");
        assert_eq!(shell.revealed, vec!["/tmp/run.sh".to_string()]);
        assert!(shell.opened.is_empty());
    }

    #[core::prelude::v1::test]
    fn shows_only_existing_completed_untruncated_paths() {
        let (mut store, id, _) = completed_store("/tmp/present.zip", FakeFs::present("/tmp/present.zip"));
        let mut shell = FakeShell::default();
        let mut dialogs = FakeDialogs::default();
        assert!(store.open_browser_download(&BrowserDownloadOpenRequest { id: id.clone(), action: "show".into() }, &mut shell, &mut dialogs, &strings(), "darwin"));
        assert_eq!(shell.revealed, vec!["/tmp/present.zip".to_string()]);
        let (mut store, id, _) = completed_store("/tmp/gone.zip", FakeFs::default());
        let mut shell = FakeShell::default();
        let mut dialogs = FakeDialogs::default();
        assert!(!store.open_browser_download(&BrowserDownloadOpenRequest { id: id.clone(), action: "open".into() }, &mut shell, &mut dialogs, &strings(), "darwin"));
        assert!(!store.open_browser_download(&BrowserDownloadOpenRequest { id, action: "show".into() }, &mut shell, &mut dialogs, &strings(), "darwin"));
        assert_eq!(store.get_browser_download_items()[0].file_missing, Some(true));
        assert!(!store.open_browser_download(&BrowserDownloadOpenRequest { id: "download-unknown".into(), action: "open".into() }, &mut shell, &mut dialogs, &strings(), "darwin"));
    }

    #[core::prelude::v1::test]
    fn names_dialog_files_literally() {
        for name in ["$&.pdf", "a$'b.pdf", "a$`b.pdf", "$$1.pdf"] {
            let path = format!("/tmp/{name}");
            let (mut store, id, _) = completed_store(&path, FakeFs::present(&path));
            let mut shell = FakeShell::default();
            let mut dialogs = FakeDialogs { choices: VecDeque::from([1]), ..Default::default() };
            store.open_browser_download(&BrowserDownloadOpenRequest { id, action: "open".into() }, &mut shell, &mut dialogs, &strings(), "darwin");
            let message = &dialogs.options.last().unwrap().message;
            assert!(message.contains(&format!("“{name}”")), "{message}");
            assert!(!message.contains("{name}"));
        }
    }

    #[core::prelude::v1::test]
    fn shows_the_error_detail_when_the_probe_fails() {
        let fs = FakeFs::default();
        fs.data.borrow_mut().errors.insert("/tmp/broken.pdf".into(), FsError::new("EACCES"));
        let (mut store, id, _) = completed_store("/tmp/broken.pdf", fs);
        let mut shell = FakeShell::default();
        let mut dialogs = FakeDialogs::default();
        assert!(store.open_browser_download(&BrowserDownloadOpenRequest { id, action: "open".into() }, &mut shell, &mut dialogs, &strings(), "darwin"));
        assert_eq!(dialogs.options.last().unwrap().detail, "failed detail");
        assert!(shell.opened.is_empty());
    }

    #[core::prelude::v1::test]
    fn download_control_propagates_host_failures_and_rejects_unknown_actions() {
        let mut store = simple_store();
        let (item, handles) = fake_download("https://example.com/a.zip", "/tmp/a.zip");
        handles.data.borrow_mut().control_fails = true;
        handles.data.borrow_mut().can_resume = Some(true);
        let id = store.track_browser_download(Box::new(item), None);
        for action in ["pause", "resume", "cancel", "unknown"] {
            assert!(!store.control_browser_download(&BrowserDownloadControl { id: id.clone(), action: action.to_string() }));
        }
        assert_eq!(handles.pause_calls.get(), 0);
        assert_eq!(handles.resume_calls.get(), 0);
        assert_eq!(handles.cancel_calls.get(), 0);
        handles.data.borrow_mut().control_fails = false;
        assert!(store.control_browser_download(&BrowserDownloadControl { id: id.clone(), action: "pause".to_string() }));
        assert!(store.control_browser_download(&BrowserDownloadControl { id, action: "resume".to_string() }));
    }

    #[core::prelude::v1::test]
    fn download_progress_queue_coalesces_and_terminal_removes_live_state() {
        let mut store = simple_store();
        let (item, handles) = fake_download("https://example.com/a.zip", "/tmp/a.zip");
        let id = store.track_browser_download(Box::new(item), None);
        for received in 0..1000 {
            handles.data.borrow_mut().received = received as f64;
            handles.updated.borrow_mut().as_mut().unwrap()("progressing");
        }
        assert_eq!(store.download_events.borrow().len(), 1);
        store.drain_download_events();
        assert_eq!(store.state.downloads[0].received_bytes, 999.0);
        handles.data.borrow_mut().state = "completed".to_string();
        handles.done.borrow_mut().take().unwrap()("completed");
        store.drain_download_events();
        assert!(!store.active_downloads.contains_key(&id));
        assert!(!store.started_at_by_id.contains_key(&id));
        assert_eq!(store.state.downloads[0].state, "completed");
    }

    #[core::prelude::v1::test]
    fn restart_only_retry_uses_browser_url_and_releases_failed_claims() {
        let (mut store, path, _) = retry_store(json!({}), 43.0 * 1_048_576.0);
        let mut session = FakeSession { restart_only: true, fail: true, ..Default::default() };
        assert!(!store.retry_browser_download("download-old", &mut session, &allow_http));
        assert!(store.pending_retries.is_empty());
        assert!(session.interrupted.is_empty());
        session.fail = false;
        assert!(store.retry_browser_download("download-old", &mut session, &allow_http));
        let (item, _) = fake_download("https://example.com/app.dmg", &path);
        assert!(store.claim_browser_download_retry_for(&item, false, Some("other-record")).is_none());
        assert_eq!(store.pending_retries.len(), 1);
        let claim = store.claim_browser_download_retry_for(&item, false, Some("download-old")).unwrap();
        assert!(!claim.resume);
        assert_eq!(claim.savePath.as_deref(), Some(path.as_str()));
        assert!(store.pending_retries.is_empty());
    }

    #[core::prelude::v1::test]
    fn shutdown_persists_interrupted_downloads_and_reloads_retry_identity() {
        let (mut store, clock, host) = store_with_clock(FakeFs::default());
        let (item, handles) = fake_download("https://example.com/restart.zip", "/tmp/restart.zip");
        let id = store.track_browser_download(Box::new(item), None);
        store.stop_browser_downloads();
        assert_eq!(handles.cancel_calls.get(), 1);
        assert!(store.active_downloads.is_empty());
        assert!(store.started_at_by_id.is_empty());
        assert_eq!(host.downloads.borrow()[0].state, "interrupted");
        let saved = host.saved_records.get();
        store.stop_browser_downloads();
        assert_eq!(host.saved_records.get(), saved);
        let mut reloaded = BrowserDataStore::new(FakeHost { state: host.clone() }, FakeTimers::default(), FakeClockAdapter(clock), FakeFs::default());
        let mut session = FakeSession { restart_only: true, ..Default::default() };
        assert!(reloaded.retry_browser_download(&id, &mut session, &allow_http));
        assert_eq!(session.urls, vec!["https://example.com/restart.zip"]);
        let (item, _) = fake_download("https://example.com/restart.zip", "/tmp/restart.zip");
        let claim = reloaded.claim_browser_download_retry_for(&item, false, Some(&id)).unwrap();
        assert_eq!(claim.id, id);
        assert_eq!(claim.savePath.as_deref(), Some("/tmp/restart.zip"));
    }

    // -- timers -----------------------------------------------------------

    #[core::prelude::v1::test]
    fn coalesces_record_writes_and_flushes_on_demand() {
        let (mut store, _, host_state) = store_with_clock(FakeFs::default());
        store.ensure_records_loaded();
        store.record_browser_history("https://example.com/route", "0", None);
        for index in 1..50 {
            store.record_browser_history("https://example.com/route", &index.to_string(), None);
        }
        assert_eq!(store.state.history.len(), 1);
        assert_eq!(store.state.history[0].title, "49");
        assert_eq!(host_state.saved_records.get(), 0);
        store.fire_records_timer();
        assert_eq!(host_state.saved_records.get(), 1);
        store.record_browser_history("https://example.com/next", "Next", None);
        store.flush_browser_records();
        assert_eq!(host_state.saved_records.get(), 2);
    }

    #[core::prelude::v1::test]
    fn notifies_download_changes_on_start_finish_and_throttled_progress() {
        let mut store = simple_store();
        store.ensure_records_loaded();
        let calls = Rc::new(Cell::new(0));
        let seen = calls.clone();
        let id = store.on_browser_downloads_changed(Box::new(move || seen.set(seen.get() + 1)));
        let (item, _) = fake_download("https://example.com/a.zip", "");
        let download_id = store.track_browser_download(Box::new(item), None);
        assert_eq!(calls.get(), 1);
        store.handle_download_event(&download_id, BrowserDownloadEvent::Updated { state: "progressing".into() });
        assert_eq!(calls.get(), 1);
        store.fire_downloads_timer();
        assert_eq!(calls.get(), 2);
        store.handle_download_event(&download_id, BrowserDownloadEvent::Done { state: "completed".into() });
        assert_eq!(calls.get(), 3);
        store.clear_browser_downloads();
        assert_eq!(calls.get(), 4);
        store.off_browser_downloads_changed(id);
        let (item, _) = fake_download("https://example.com/b.zip", "");
        store.track_browser_download(Box::new(item), None);
        assert_eq!(calls.get(), 4);
    }
}
