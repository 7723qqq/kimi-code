//! Port of `apps/desktop/src/main/app/ui-state.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;


pub fn initial_locale() -> Locale {
    for path in [default_ui_state_file(), kimi_home().join("desktop-ui-state.json")] {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                if let Some(l) = v.get("locale").and_then(|x| x.as_str()) {
                    if l == "en" || l == "zh" { return Locale::parse(l); }
                }
            }
        }
    }
    if std::env::var("KIMI_LANG")
        .map(|v| v.trim().to_lowercase().starts_with("zh"))
        .unwrap_or(false)
        || std::env::var("LANG")
            .map(|v| v.to_lowercase().contains("zh"))
            .unwrap_or(false)
        || std::env::var("LANGUAGE")
            .map(|v| v.to_lowercase().contains("zh"))
            .unwrap_or(false)
    {
        Locale::Zh
    } else {
        Locale::En
    }
}

pub fn read_ui_state_value() -> Value {
    let path = kimi_home().join("desktop-ui-state.json");
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text).unwrap_or(Value::Null),
        Err(_) => Value::Null,
    }
}

pub fn initial_locale_with(snapshot: &Value) -> Locale {
    if let Some(l) = snapshot.get("locale").and_then(|x| x.as_str()) {
        if l == "en" || l == "zh" {
            return Locale::parse(l);
        }
    }
    initial_locale()
}

pub fn load_ui_state(value: &Value) -> (
    Vec<String>,
    std::collections::HashMap<String, bool>,
    std::collections::HashMap<String, String>,
    String,
    String,
) {
    let pinned = value
        .get("pinned")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();
    let unread = value
        .get("unread")
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_bool().map(|b| (k.clone(), b)))
                .collect()
        })
        .unwrap_or_default();
    let last_seen = value
        .get("last_seen")
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let color_scheme = value
        .get("color_scheme")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let locale = value
        .get("locale")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    (pinned, unread, last_seen, color_scheme, locale)
}

// ---------------------------------------------------------------------------
// UI preferences server sync.
// Port of packages/app-core/src/lib/uiPreferences.ts (UiPreferencesState)
// and packages/app-client/src/stores/uiPreferences.ts (load/flush/send),
// against the kap-server routes GET/PATCH /api/v1/ui-preferences and
// POST /api/v1/ui-preferences:import, plus the `ui_preferences` global WS
// event (envelope payload {revision, changed, client_id}).
// Persistence mirrors the TS localStorage triple (cache / outbox /
// imported flag, keyed by server key) in one file, desktop-ui-pref-sync.json.
//
// Key ownership rule: only PREF keys with a Rust field are written from
// here (see ui_pref_legacy_values / ui_pref_apply_keys). Server keys the
// Rust UI does not own (sidebar.pinned_workspaces, sidebar.workspace_order,
// sidebar.workspace_sort, sidebar.workspace_recency_floor,
// sidebar.hidden_workspace_ids, sidebar.pinned_collapsed,
// sidebar.pinned_session_display_mode) round-trip through `values`
// untouched and are never written with `set`, so other clients' choices
// survive. Rust-only local keys (unread, last_seen, color_scheme, locale,
// collapsed/expanded groups are translated, side_tab, perm_*) never sync.


pub fn read_local_json_for_init() -> Value {
    let path = kimi_home().join("desktop-prefs.json");
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({})),
        Err(_) => json!({}),
    }
}

// ---------------------------------------------------------------------------
// Exact port of `apps/desktop/src/main/app/ui-state.ts` (395 lines).
// ---------------------------------------------------------------------------

use std::collections::HashMap;
use std::io::Write as _;

use crate::apps::desktop::src::shared::browser_autoplay::is_browser_autoplay;
use crate::apps::desktop::src::shared::browser_data_records::{
    as_browser_download_entry, as_browser_history_entry, BrowserDownloadRecord,
    BrowserHistoryEntry,
};
use crate::apps::desktop::src::shared::browser_search::is_browser_search_engine;
use crate::apps::desktop::src::shared::browser_sound::is_browser_sound;
use crate::apps::desktop::src::shared::browser_user_agent::{
    browser_user_agent_saved_presets_from, is_browser_custom_user_agent,
    BrowserUserAgentSavedPreset,
};
use crate::apps::desktop::src::shared::prevent_sleep::{
    is_sleep_prevention_mode, SleepPreventionMode,
};

pub const UI_STATE_TS_SOURCE: &str = "apps/desktop/src/main/app/ui-state.ts";
pub const UI_STATE_TS_LINES: usize = 395;
pub const BROWSER_HISTORY_BYTES_MAX: usize = 384 * 1_024;
pub const BROWSER_DOWNLOAD_BYTES_MAX: usize = 128 * 1_024;
pub const BROWSER_HISTORY_LIMIT: usize = 200;
pub const BROWSER_DOWNLOAD_LIMIT: usize = 100;
pub const MAX_SAFE_INTEGER_F64: f64 = 9_007_199_254_740_991.0;

#[derive(Clone, Debug, PartialEq)]
pub struct PendingSessionContinue {
    pub session_ids: Vec<String>,
    pub armed_at: f64,
    pub from_version: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteControlRestoreState {
    pub restore_enabled: bool,
    pub previous_enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowsLidBackup {
    pub ac: i64,
    pub dc: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserPreferencesRecord {
    pub agent_control: bool,
    pub subagent_control: bool,
    pub agent_local_files: bool,
    pub search_engine: String,
    pub autoplay: String,
    pub sound: String,
    pub ask_where_to_save: bool,
    pub default_zoom_factor_bits: u64,
    pub custom_user_agent: Option<String>,
    pub user_agent_presets: Vec<BrowserUserAgentSavedPreset>,
    pub agent_download_directory: Option<String>,
    pub agent_download_limit_bytes: Option<i64>,
    pub has_agent_download_limit_bytes: bool,
}

impl BrowserPreferencesRecord {
    pub fn default_zoom_factor(&self) -> f64 {
        f64::from_bits(self.default_zoom_factor_bits)
    }

    pub fn from_zoom(mut self, zoom: f64) -> Self {
        self.default_zoom_factor_bits = zoom.to_bits();
        self
    }

    pub fn to_value(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("agentControl".into(), json!(self.agent_control));
        obj.insert("subagentControl".into(), json!(self.subagent_control));
        obj.insert("agentLocalFiles".into(), json!(self.agent_local_files));
        obj.insert("searchEngine".into(), json!(self.search_engine));
        obj.insert("autoplay".into(), json!(self.autoplay));
        obj.insert("sound".into(), json!(self.sound));
        obj.insert("askWhereToSave".into(), json!(self.ask_where_to_save));
        obj.insert("defaultZoomFactor".into(), json!(self.default_zoom_factor()));
        obj.insert(
            "customUserAgent".into(),
            match &self.custom_user_agent {
                Some(ua) => json!(ua),
                None => Value::Null,
            },
        );
        obj.insert(
            "userAgentPresets".into(),
            Value::Array(
                self.user_agent_presets
                    .iter()
                    .map(|p| json!({ "name": p.name, "value": p.value }))
                    .collect(),
            ),
        );
        if let Some(dir) = &self.agent_download_directory {
            obj.insert("agentDownloadDirectory".into(), json!(dir));
        }
        if self.has_agent_download_limit_bytes {
            obj.insert(
                "agentDownloadLimitBytes".into(),
                match self.agent_download_limit_bytes {
                    Some(n) => json!(n),
                    None => Value::Null,
                },
            );
        }
        Value::Object(obj)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserRecords {
    pub history: Vec<BrowserHistoryEntry>,
    pub downloads: Vec<BrowserDownloadRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiStateError {
    InvalidUiState(String),
    Io(String),
    Guard(String),
}

impl std::fmt::Display for UiStateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUiState(msg) | Self::Io(msg) | Self::Guard(msg) => f.write_str(msg),
        }
    }
}

pub fn default_state_file() -> PathBuf {
    default_ui_state_file()
}

pub fn default_ui_state_file() -> PathBuf {
    kimi_home().join("ui-state.json")
}

fn is_uuid_scheme(scheme: &str) -> bool {
    let bytes = scheme.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (i, &b) in bytes.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn is_safe_integer_in_range(value: &Value, min: f64, max: f64) -> Option<i64> {
    let n = value.as_f64()?;
    if n.is_finite() && n.fract() == 0.0 && n >= min && n <= max {
        Some(n as i64)
    } else {
        None
    }
}

fn history_entry_to_value(entry: &BrowserHistoryEntry) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("id".into(), json!(entry.id));
    obj.insert("url".into(), json!(entry.url));
    obj.insert("title".into(), json!(entry.title));
    if let Some(favicon) = &entry.favicon {
        obj.insert("favicon".into(), json!(favicon));
    }
    obj.insert("visitedAt".into(), json!(entry.visited_at));
    Value::Object(obj)
}

fn download_record_to_value(record: &BrowserDownloadRecord) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("id".into(), json!(record.id));
    obj.insert("url".into(), json!(record.url));
    if let Some(v) = record.url_truncated {
        obj.insert("urlTruncated".into(), json!(v));
    }
    obj.insert("filename".into(), json!(record.filename));
    if let Some(v) = &record.save_path {
        obj.insert("savePath".into(), json!(v));
    }
    if let Some(v) = record.path_truncated {
        obj.insert("pathTruncated".into(), json!(v));
    }
    obj.insert("state".into(), json!(record.state));
    obj.insert("startedAt".into(), json!(record.started_at));
    if let Some(v) = record.ended_at {
        obj.insert("endedAt".into(), json!(v));
    }
    obj.insert("receivedBytes".into(), json!(record.received_bytes));
    obj.insert("totalBytes".into(), json!(record.total_bytes));
    if let Some(resume) = &record.resume {
        let mut r = serde_json::Map::new();
        r.insert("urlChain".into(), json!(resume.url_chain));
        if let Some(v) = &resume.mime_type {
            r.insert("mimeType".into(), json!(v));
        }
        if let Some(v) = &resume.e_tag {
            r.insert("eTag".into(), json!(v));
        }
        if let Some(v) = &resume.last_modified {
            r.insert("lastModified".into(), json!(v));
        }
        obj.insert("resume".into(), Value::Object(r));
    }
    Value::Object(obj)
}

fn bounded_browser_records<T, F, S>(
    values: &[Value],
    limit: usize,
    max_bytes: usize,
    parse: F,
    serialize: S,
) -> Vec<T>
where
    F: Fn(&Value) -> Option<T>,
    S: Fn(&T) -> Value,
{
    let mut records = Vec::new();
    let mut bytes = 2usize;
    for value in values {
        if records.len() >= limit {
            break;
        }
        let Some(record) = parse(value) else {
            continue;
        };
        let encoded = serde_json::to_string(&serialize(&record)).unwrap_or_default();
        let record_bytes = encoded.len() + 1;
        if bytes + record_bytes > max_bytes {
            break;
        }
        records.push(record);
        bytes += record_bytes;
    }
    records
}

pub fn load_ui_state_file(file: &Path) -> serde_json::Map<String, Value> {
    let Ok(content) = std::fs::read_to_string(file) else {
        return serde_json::Map::new();
    };
    match serde_json::from_str::<Value>(&content) {
        Ok(Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    }
}

pub fn load_ui_state_strict(file: &Path) -> Result<serde_json::Map<String, Value>, UiStateError> {
    let content = match std::fs::read_to_string(file) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(serde_json::Map::new()),
        Err(e) => return Err(UiStateError::Io(e.to_string())),
    };
    let parsed: Value = serde_json::from_str(&content)
        .map_err(|_| UiStateError::InvalidUiState("Invalid UI state".into()))?;
    match parsed {
        Value::Object(map) => Ok(map),
        _ => Err(UiStateError::InvalidUiState("Invalid UI state".into())),
    }
}

fn write_ui_state_value(next: &serde_json::Map<String, Value>, file: &Path) -> Result<(), UiStateError> {
    crate::app::atomic_json::write_atomic_json_sync(file, &Value::Object(next.clone())).map_err(|error| UiStateError::Io(error.to_string()))
}

static UI_STATE_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn write_ui_state_strict_unlocked(patch: &[(String, Option<Value>)], file: &Path) -> Result<(), UiStateError> {
    let mut next = load_ui_state_strict(file)?;
    apply_patch(&mut next, patch);
    write_ui_state_value(&next, file)
}

fn apply_patch(
    base: &mut serde_json::Map<String, Value>,
    patch: &[(String, Option<Value>)],
) {
    for (k, v) in patch {
        match v {
            Some(val) => {
                base.insert(k.clone(), val.clone());
            }
            None => {
                base.remove(k);
            }
        }
    }
}

pub fn write_ui_state_strict(
    patch: &[(String, Option<Value>)],
    file: &Path,
) -> Result<(), UiStateError> {
    let _guard = UI_STATE_WRITE.lock().map_err(|_| UiStateError::Io("UI state writer poisoned".into()))?;
    write_ui_state_strict_unlocked(patch, file)
}

pub fn write_ui_state_recovering(
    patch: &[(String, Option<Value>)],
    file: &Path,
) -> Result<(), UiStateError> {
    let _guard = UI_STATE_WRITE.lock().map_err(|_| UiStateError::Io("UI state writer poisoned".into()))?;
    match write_ui_state_strict_unlocked(patch, file) {
        Ok(()) => Ok(()),
        Err(UiStateError::InvalidUiState(_)) => {
            let backup = PathBuf::from(format!("{}.corrupt-{}", file.to_string_lossy(), uuid_v4_string()));
            std::fs::copy(file, &backup).map_err(|e| UiStateError::Io(e.to_string()))?;
            let mut next = serde_json::Map::new();
            apply_patch(&mut next, patch);
            next.insert("windowsLidBackupRecoveryRequired".into(), Value::Bool(true));
            write_ui_state_value(&next, file)
        }
        Err(other) => Err(other),
    }
}

fn write_ui_state(patch: &[(String, Option<Value>)], file: &Path) {
    write_ui_state_patch(patch, file);
}

pub fn write_ui_state_patch(patch: &[(String, Option<Value>)], file: &Path) {
    if let Err(error) = write_ui_state_recovering(patch, file) { crate::diagnostics::log::warn(&format!("Could not persist desktop UI settings: {error:?}")); }
}

pub fn get_browser_preferences(file: &Path) -> BrowserPreferencesRecord {
    let state = load_ui_state_file(file);
    let zoom = state
        .get("browserDefaultZoomFactor")
        .and_then(Value::as_f64)
        .filter(|z| z.is_finite() && *z >= 0.5 && *z <= 2.0)
        .unwrap_or(1.0);
    let search_engine = state
        .get("browserSearchEngine")
        .and_then(Value::as_str)
        .filter(|s| is_browser_search_engine(s))
        .unwrap_or("google")
        .to_string();
    let autoplay = state
        .get("browserAutoplay")
        .filter(|v| is_browser_autoplay(v))
        .and_then(Value::as_str)
        .unwrap_or("block")
        .to_string();
    let sound = state
        .get("browserSound")
        .filter(|v| is_browser_sound(v))
        .and_then(Value::as_str)
        .unwrap_or("muted")
        .to_string();
    let custom_user_agent = state
        .get("browserCustomUserAgent")
        .and_then(Value::as_str)
        .filter(|s| is_browser_custom_user_agent(s))
        .map(str::to_string);
    let user_agent_presets = state
        .get("browserUserAgentPresets")
        .map(browser_user_agent_saved_presets_from)
        .unwrap_or_default();
    let agent_download_directory = state
        .get("browserAgentDownloadDirectory")
        .and_then(Value::as_str)
        .filter(|s| {
            let len = s.encode_utf16().count();
            len > 0 && len <= 4096
        })
        .map(str::to_string);
    let (has_agent_download_limit_bytes, agent_download_limit_bytes) =
        match state.get("browserAgentDownloadLimitBytes") {
            Some(Value::Null) => (true, None),
            Some(v) => match is_safe_integer_in_range(v, 1.0, MAX_SAFE_INTEGER_F64) {
                Some(n) => (true, Some(n)),
                None => (false, None),
            },
            None => (false, None),
        };
    BrowserPreferencesRecord {
        agent_control: state.get("browserAgentControl") != Some(&Value::Bool(false)),
        subagent_control: state.get("browserSubagentControl") == Some(&Value::Bool(true)),
        agent_local_files: state.get("browserAgentLocalFiles") == Some(&Value::Bool(true)),
        search_engine,
        autoplay,
        sound,
        ask_where_to_save: state.get("browserAskWhereToSave") != Some(&Value::Bool(false)),
        default_zoom_factor_bits: zoom.to_bits(),
        custom_user_agent,
        user_agent_presets,
        agent_download_directory,
        agent_download_limit_bytes,
        has_agent_download_limit_bytes,
    }
}

pub fn save_browser_preferences(preferences: &BrowserPreferencesRecord, file: &Path) {
    let presets = Value::Array(
        preferences
            .user_agent_presets
            .iter()
            .map(|p| json!({ "name": p.name, "value": p.value }))
            .collect(),
    );
    let limit = if preferences.has_agent_download_limit_bytes {
        Some(match preferences.agent_download_limit_bytes {
            Some(n) => json!(n),
            None => Value::Null,
        })
    } else {
        None
    };
    let patch = vec![
        ("browserAgentControl".into(), Some(json!(preferences.agent_control))),
        ("browserSubagentControl".into(), Some(json!(preferences.subagent_control))),
        ("browserAgentLocalFiles".into(), Some(json!(preferences.agent_local_files))),
        ("browserSearchEngine".into(), Some(json!(preferences.search_engine))),
        ("browserAutoplay".into(), Some(json!(preferences.autoplay))),
        ("browserSound".into(), Some(json!(preferences.sound))),
        ("browserAskWhereToSave".into(), Some(json!(preferences.ask_where_to_save))),
        ("browserDefaultZoomFactor".into(), Some(json!(preferences.default_zoom_factor()))),
        (
            "browserCustomUserAgent".into(),
            Some(match &preferences.custom_user_agent {
                Some(ua) => json!(ua),
                None => Value::Null,
            }),
        ),
        ("browserUserAgentPresets".into(), Some(presets)),
        (
            "browserAgentDownloadDirectory".into(),
            preferences.agent_download_directory.as_ref().map(|d| json!(d)),
        ),
        ("browserAgentDownloadLimitBytes".into(), limit),
    ];
    write_ui_state_patch(&patch, file);
}

pub fn get_browser_downloads_access(file: &Path) -> &'static str {
    match load_ui_state_file(file)
        .get("browserDownloadsAccess")
        .and_then(Value::as_str)
    {
        Some("granted") => "granted",
        Some("denied") => "denied",
        _ => "unknown",
    }
}

pub fn save_browser_downloads_access(access: &str, file: &Path) {
    if matches!(access, "granted" | "denied") {
        write_ui_state_patch(&[("browserDownloadsAccess".into(), Some(json!(access)))], file);
    }
}

pub fn get_browser_records(file: &Path) -> BrowserRecords {
    let state = load_ui_state_file(file);
    let history = state
        .get("browserHistory")
        .and_then(Value::as_array)
        .map(|arr| {
            bounded_browser_records(
                arr,
                BROWSER_HISTORY_LIMIT,
                BROWSER_HISTORY_BYTES_MAX,
                as_browser_history_entry,
                history_entry_to_value,
            )
        })
        .unwrap_or_default();
    let downloads = state
        .get("browserDownloads")
        .and_then(Value::as_array)
        .map(|arr| {
            bounded_browser_records(
                arr,
                BROWSER_DOWNLOAD_LIMIT,
                BROWSER_DOWNLOAD_BYTES_MAX,
                as_browser_download_entry,
                download_record_to_value,
            )
        })
        .unwrap_or_default();
    BrowserRecords { history, downloads }
}

pub fn save_browser_records(records: &BrowserRecords, file: &Path) {
    let raw_history: Vec<Value> = records.history.iter().map(history_entry_to_value).collect();
    let raw_downloads: Vec<Value> = records.downloads.iter().map(download_record_to_value).collect();
    let bounded_history: Vec<Value> = bounded_browser_records(
        &raw_history,
        BROWSER_HISTORY_LIMIT,
        BROWSER_HISTORY_BYTES_MAX,
        as_browser_history_entry,
        history_entry_to_value,
    )
    .iter()
    .map(history_entry_to_value)
    .collect();
    let bounded_downloads: Vec<Value> = bounded_browser_records(
        &raw_downloads,
        BROWSER_DOWNLOAD_LIMIT,
        BROWSER_DOWNLOAD_BYTES_MAX,
        as_browser_download_entry,
        download_record_to_value,
    )
    .iter()
    .map(download_record_to_value)
    .collect();
    write_ui_state_patch(
        &[
            ("browserHistory".into(), Some(Value::Array(bounded_history))),
            ("browserDownloads".into(), Some(Value::Array(bounded_downloads))),
        ],
        file,
    );
}

pub fn is_onboarded(file: &Path) -> bool {
    load_ui_state_file(file).get("onboarded") == Some(&Value::Bool(true))
}

pub fn mark_onboarded(file: &Path) {
    write_ui_state_patch(&[("onboarded".into(), Some(Value::Bool(true)))], file);
}

pub fn is_update_auto_download_enabled(file: &Path) -> bool {
    load_ui_state_file(file).get("updateAutoDownload") == Some(&Value::Bool(true))
}

pub fn set_update_auto_download_enabled(enabled: bool, file: &Path) {
    write_ui_state_patch(&[("updateAutoDownload".into(), Some(Value::Bool(enabled)))], file);
}

pub fn get_remote_control_restore_state(file: &Path) -> RemoteControlRestoreState {
    let state = load_ui_state_file(file);
    RemoteControlRestoreState {
        restore_enabled: state.get("remoteControlRestoreEnabled") == Some(&Value::Bool(true)),
        previous_enabled: state.get("remoteControlPreviousEnabled") == Some(&Value::Bool(true)),
    }
}

pub fn set_remote_control_restore_enabled(enabled: bool, file: &Path) {
    write_ui_state_patch(&[("remoteControlRestoreEnabled".into(), Some(Value::Bool(enabled)))], file);
}

pub fn set_remote_control_previous_enabled(enabled: bool, file: &Path) {
    write_ui_state_patch(&[("remoteControlPreviousEnabled".into(), Some(Value::Bool(enabled)))], file);
}

pub fn is_vibrancy_enabled(file: &Path) -> bool {
    load_ui_state_file(file).get("vibrancy") != Some(&Value::Bool(false))
}

pub fn set_vibrancy_enabled(enabled: bool, file: &Path) {
    write_ui_state_patch(&[("vibrancy".into(), Some(Value::Bool(enabled)))], file);
}

pub fn get_color_scheme(file: &Path) -> &'static str {
    match load_ui_state_file(file).get("colorScheme").and_then(Value::as_str) {
        Some("light") => "light",
        Some("dark") => "dark",
        _ => "system",
    }
}

pub fn set_color_scheme(scheme: &str, file: &Path) {
    if get_color_scheme(file) == scheme {
        return;
    }
    write_ui_state_patch(&[("colorScheme".into(), Some(json!(scheme)))], file);
}

pub fn get_prevent_system_sleep(file: &Path) -> SleepPreventionMode {
    match load_ui_state_file(file).get("preventSystemSleep") {
        Some(v) if is_sleep_prevention_mode(v) => v
            .as_str()
            .and_then(SleepPreventionMode::from_str)
            .unwrap_or(SleepPreventionMode::AllowSleep),
        Some(Value::Bool(true)) => SleepPreventionMode::PreventAppSuspension,
        _ => SleepPreventionMode::AllowSleep,
    }
}

pub fn set_prevent_system_sleep(mode: SleepPreventionMode, file: &Path) {
    write_ui_state_patch(&[("preventSystemSleep".into(), Some(json!(mode.as_str())))], file);
}

pub fn get_prevent_lid_sleep(file: &Path) -> bool {
    load_ui_state_file(file).get("preventLidSleep") == Some(&Value::Bool(true))
}

pub fn set_prevent_lid_sleep(enabled: bool, file: &Path) {
    write_ui_state_patch(&[("preventLidSleep".into(), Some(Value::Bool(enabled)))], file);
}

pub fn save_prevent_lid_sleep(enabled: bool, file: &Path) -> Result<(), UiStateError> {
    write_ui_state_strict(&[("preventLidSleep".into(), Some(Value::Bool(enabled)))], file)?;
    if load_ui_state_strict(file)?.get("preventLidSleep") != Some(&Value::Bool(enabled)) {
        return Err(UiStateError::Guard("Lid sleep preference was not saved".into()));
    }
    Ok(())
}

pub fn get_windows_lid_action_ac_original(file: &Path) -> Option<i64> {
    load_ui_state_file(file)
        .get("windowsLidActionAcOriginal")
        .and_then(|v| is_safe_integer_in_range(v, 0.0, 3.0))
}

pub fn set_windows_lid_action_ac_original(value: Option<i64>, file: &Path) {
    write_ui_state_patch(&[("windowsLidActionAcOriginal".into(), value.map(|n| json!(n)))], file);
}

pub fn get_windows_lid_action_dc_original(file: &Path) -> Option<i64> {
    load_ui_state_file(file)
        .get("windowsLidActionDcOriginal")
        .and_then(|v| is_safe_integer_in_range(v, 0.0, 3.0))
}

pub fn set_windows_lid_action_dc_original(value: Option<i64>, file: &Path) {
    write_ui_state_patch(&[("windowsLidActionDcOriginal".into(), value.map(|n| json!(n)))], file);
}

pub fn get_windows_lid_backups(file: &Path) -> Result<HashMap<String, WindowsLidBackup>, UiStateError> {
    let state = load_ui_state_strict(file)?;
    if state
        .get("windowsLidBackupRecoveryRequired")
        .map(|v| match v {
            Value::Bool(b) => *b,
            Value::Null => false,
            Value::Number(n) => n.as_f64().unwrap_or(0.0) != 0.0,
            Value::String(s) => !s.is_empty(),
            _ => true,
        })
        .unwrap_or(false)
    {
        return Err(UiStateError::Guard(
            "Power scheme backups require recovery from the saved corrupt state file".into(),
        ));
    }
    let Some(raw) = state.get("windowsLidBackups") else {
        return Ok(HashMap::new());
    };
    let Some(obj) = raw.as_object() else {
        return Err(UiStateError::Guard("Invalid power scheme backups".into()));
    };
    let mut out = HashMap::new();
    for (scheme, val) in obj {
        if !is_uuid_scheme(scheme) {
            return Err(UiStateError::Guard("Invalid power scheme backups".into()));
        }
        let Some(entry) = val.as_object() else {
            return Err(UiStateError::Guard("Invalid power scheme backups".into()));
        };
        let Some(ac) = entry.get("ac").and_then(|v| is_safe_integer_in_range(v, 0.0, 3.0)) else {
            return Err(UiStateError::Guard("Invalid power scheme backups".into()));
        };
        let Some(dc) = entry.get("dc").and_then(|v| is_safe_integer_in_range(v, 0.0, 3.0)) else {
            return Err(UiStateError::Guard("Invalid power scheme backups".into()));
        };
        out.insert(scheme.clone(), WindowsLidBackup { ac, dc });
    }
    Ok(out)
}

pub fn save_windows_lid_backups(
    backups: &HashMap<String, WindowsLidBackup>,
    file: &Path,
) -> Result<(), UiStateError> {
    let _ = get_windows_lid_backups(file)?;
    let mut map = serde_json::Map::new();
    for (scheme, val) in backups {
        map.insert(scheme.clone(), json!({ "ac": val.ac, "dc": val.dc }));
    }
    write_ui_state_strict(
        &[
            ("windowsLidBackups".into(), Some(Value::Object(map))),
            ("windowsLidActionAcOriginal".into(), None),
            ("windowsLidActionDcOriginal".into(), None),
        ],
        file,
    )
}

pub fn is_linux_native_title_bar(file: &Path) -> bool {
    load_ui_state_file(file).get("linuxNativeTitleBar") == Some(&Value::Bool(true))
}

pub fn set_linux_native_title_bar(enabled: bool, file: &Path) {
    write_ui_state_patch(&[("linuxNativeTitleBar".into(), Some(Value::Bool(enabled)))], file);
}

pub fn get_dock_icon_choice(file: &Path) -> Option<&'static str> {
    match load_ui_state_file(file).get("dockIconChoice").and_then(Value::as_str) {
        Some("light") => Some("light"),
        Some("dark") => Some("dark"),
        _ => None,
    }
}

pub fn save_dock_icon_choice(choice: &str, file: &Path) {
    if matches!(choice, "light" | "dark") {
        write_ui_state_patch(&[("dockIconChoice".into(), Some(json!(choice)))], file);
    }
}

pub fn should_report_first_launch(file: &Path) -> bool {
    load_ui_state_file(file).get("firstLaunchReported") != Some(&Value::Bool(true))
}

pub fn mark_first_launch_reported(file: &Path) {
    write_ui_state_patch(&[("firstLaunchReported".into(), Some(Value::Bool(true)))], file);
}

pub fn save_pending_session_continue(
    pending: Option<&PendingSessionContinue>,
    file: &Path,
) -> Result<(), UiStateError> {
    let val = pending.map(|p| {
        json!({
            "sessionIds": p.session_ids,
            "armedAt": p.armed_at,
            "fromVersion": p.from_version,
        })
    });
    write_ui_state_recovering(&[("pendingSessionContinue".into(), val)], file)
}

pub fn take_pending_session_continue(file: &Path) -> Option<PendingSessionContinue> {
    let value = load_ui_state_file(file).get("pendingSessionContinue").cloned()?;
    write_ui_state_patch(&[("pendingSessionContinue".into(), None)], file);
    let obj = value.as_object()?;
    let session_ids_raw = obj.get("sessionIds")?.as_array()?;
    let from_version = obj.get("fromVersion")?.as_str()?.to_string();
    let armed_at = obj.get("armedAt")?.as_f64()?;
    if !armed_at.is_finite() {
        return None;
    }
    let session_ids = session_ids_raw
        .iter()
        .filter_map(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect();
    Some(PendingSessionContinue {
        session_ids,
        armed_at,
        from_version,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_state_file(label: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!("kimi-ui-state-{label}-{}", uuid_v4_string()))
            .join("ui-state.json")
    }

    #[core::prelude::v1::test]
    fn round_trips_preferences_and_flags() {
        let file = temp_state_file("prefs");
        let defaults = get_browser_preferences(&file);
        assert!(defaults.agent_control);
        assert!(!defaults.subagent_control);
        assert_eq!(defaults.search_engine, "google");
        assert_eq!(defaults.autoplay, "block");
        assert_eq!(defaults.sound, "muted");
        assert!(defaults.ask_where_to_save);
        assert_eq!(defaults.default_zoom_factor(), 1.0);
        assert_eq!(get_browser_downloads_access(&file), "unknown");
        assert_eq!(get_color_scheme(&file), "system");
        assert!(is_vibrancy_enabled(&file));
        assert!(should_report_first_launch(&file));

        let mut prefs = defaults.from_zoom(1.25);
        prefs.agent_control = false;
        prefs.subagent_control = true;
        prefs.search_engine = "bing".into();
        prefs.agent_download_directory = Some("C:\\Downloads".into());
        prefs.has_agent_download_limit_bytes = true;
        prefs.agent_download_limit_bytes = Some(1024);
        save_browser_preferences(&prefs, &file);
        save_browser_downloads_access("granted", &file);
        set_color_scheme("dark", &file);
        mark_onboarded(&file);
        mark_first_launch_reported(&file);
        set_prevent_system_sleep(SleepPreventionMode::PreventDisplaySleep, &file);
        save_prevent_lid_sleep(true, &file).unwrap();
        save_dock_icon_choice("dark", &file);

        let loaded = get_browser_preferences(&file);
        assert!(!loaded.agent_control);
        assert!(loaded.subagent_control);
        assert_eq!(loaded.search_engine, "bing");
        assert_eq!(loaded.default_zoom_factor(), 1.25);
        assert_eq!(loaded.agent_download_directory.as_deref(), Some("C:\\Downloads"));
        assert_eq!(loaded.agent_download_limit_bytes, Some(1024));
        assert_eq!(get_browser_downloads_access(&file), "granted");
        assert_eq!(get_color_scheme(&file), "dark");
        assert!(is_onboarded(&file));
        assert!(!should_report_first_launch(&file));
        assert_eq!(get_prevent_system_sleep(&file), SleepPreventionMode::PreventDisplaySleep);
        assert!(get_prevent_lid_sleep(&file));
        assert_eq!(get_dock_icon_choice(&file), Some("dark"));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[core::prelude::v1::test]
    fn recovers_corrupt_state_and_blocks_lid_backups_until_recovered() {
        let file = temp_state_file("corrupt");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{not-valid-json").unwrap();
        assert!(load_ui_state_strict(&file).is_err());

        let pending = PendingSessionContinue {
            session_ids: vec!["s1".into(), "".into(), "s2".into()],
            armed_at: 42.5,
            from_version: "2.11.0".into(),
        };
        save_pending_session_continue(Some(&pending), &file).unwrap();
        let corrupt_backups: Vec<_> = std::fs::read_dir(file.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
            .collect();
        assert_eq!(corrupt_backups.len(), 1);
        assert!(get_windows_lid_backups(&file).is_err());

        let taken = take_pending_session_continue(&file).unwrap();
        assert_eq!(taken.session_ids, vec!["s1".to_string(), "s2".to_string()]);
        assert_eq!(taken.armed_at, 42.5);
        assert_eq!(taken.from_version, "2.11.0");
        assert!(take_pending_session_continue(&file).is_none());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[core::prelude::v1::test]
    fn validates_and_persists_windows_lid_backups() {
        let file = temp_state_file("lid");
        let scheme = "381b4222-f694-41f0-9685-ff5bb260df2e";
        set_windows_lid_action_ac_original(Some(1), &file);
        set_windows_lid_action_dc_original(Some(2), &file);
        let mut map = HashMap::new();
        map.insert(scheme.to_string(), WindowsLidBackup { ac: 0, dc: 3 });
        save_windows_lid_backups(&map, &file).unwrap();
        assert_eq!(get_windows_lid_action_ac_original(&file), None);
        assert_eq!(get_windows_lid_action_dc_original(&file), None);
        assert_eq!(get_windows_lid_backups(&file).unwrap().get(scheme), Some(&WindowsLidBackup { ac: 0, dc: 3 }));

        std::fs::write(&file, r#"{"windowsLidBackups":{"bad-id":{"ac":0,"dc":1}}}"#).unwrap();
        assert!(get_windows_lid_backups(&file).is_err());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[core::prelude::v1::test]
    fn native_ui_state_concurrent_patches_preserve_independent_settings() {
        let file = temp_state_file("parallel-patches");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let workers = (0..8).map(|index| {
            let file = file.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                write_ui_state_strict(&[(format!("setting-{index}"), Some(json!(index)))], &file).unwrap();
            })
        }).collect::<Vec<_>>();
        for worker in workers { worker.join().unwrap(); }
        let state = load_ui_state_strict(&file).unwrap();
        assert_eq!(state.len(), 8);
        for index in 0..8 { assert_eq!(state[&format!("setting-{index}")], json!(index)); }
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    #[core::prelude::v1::test]
    fn bounds_browser_records_by_count_and_bytes() {
        let file = temp_state_file("records");
        let records = BrowserRecords {
            history: (0..220)
                .map(|i| BrowserHistoryEntry {
                    id: format!("h{i}"),
                    url: format!("https://example.com/{i}"),
                    title: format!("Title {i}"),
                    favicon: Some("javascript:bad".into()),
                    visited_at: i as f64,
                })
                .collect(),
            downloads: vec![BrowserDownloadRecord {
                id: "d1".into(),
                url: "https://example.com/a.bin".into(),
                url_truncated: None,
                filename: "a.bin".into(),
                save_path: Some("/tmp/a.bin".into()),
                path_truncated: None,
                state: "completed".into(),
                started_at: 1.0,
                ended_at: Some(2.0),
                received_bytes: 10.0,
                total_bytes: 10.0,
                resume: None,
            }],
        };
        save_browser_records(&records, &file);
        let loaded = get_browser_records(&file);
        assert_eq!(loaded.history.len(), 200);
        assert!(loaded.history[0].favicon.is_none());
        assert_eq!(loaded.downloads.len(), 1);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}

