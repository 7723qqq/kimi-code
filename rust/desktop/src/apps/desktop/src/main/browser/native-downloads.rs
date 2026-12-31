use crate::prelude::*;
use super::browser_data::{self as data, BrowserDataStore, BrowserDataTimers, BrowserDownloadControl, BrowserDownloadOpenRequest, BrowserDownloadSession, DownloadItemHandle, InterruptedDownloadOptions};
use super::browser_view::{DownloadAttribution, DownloadFacts, DownloadPreferences, plan_will_download};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::Instant;

const NATIVE_DOWNLOAD_LIMIT: usize = 64;
const NATIVE_DOWNLOAD_PROMPT_TIMEOUT: Duration = Duration::from_secs(120);

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[path = "native-download-platform.rs"]
mod platform_common;
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[path = "native-download-private.rs"]
mod private_files;
#[cfg(target_os = "macos")]
#[path = "native-download-macos.rs"]
mod platform_host;
#[cfg(target_os = "linux")]
#[path = "native-download-linux.rs"]
mod platform_host;
#[cfg(target_os = "linux")]
#[path = "native-download-spool.rs"]
mod spool;
#[cfg(target_os = "linux")]
thread_local! { static PROFILE_CONTEXT: RefCell<Option<wry::WebContext>> = const { RefCell::new(None) }; }

struct DownloadAdmission(Rc<Cell<usize>>);
impl DownloadAdmission {
    fn reserve(active: usize, preparing: &Rc<Cell<usize>>) -> Result<Self, String> {
        if active.saturating_add(preparing.get()) >= NATIVE_DOWNLOAD_LIMIT { return Err("Too many active browser downloads".to_string()); }
        preparing.set(preparing.get() + 1);
        Ok(Self(preparing.clone()))
    }
}
impl Drop for DownloadAdmission { fn drop(&mut self) { self.0.set(self.0.get().saturating_sub(1)); } }

#[derive(Clone, Default)]
struct NativeDownloadTimers {
    next: Rc<Cell<u64>>,
    due: Rc<RefCell<HashMap<u64, Instant>>>,
}

impl BrowserDataTimers for NativeDownloadTimers {
    fn set_timeout(&self, ms: i64) -> u64 {
        let id = self.next.get().wrapping_add(1);
        self.next.set(id);
        self.due.borrow_mut().insert(id, Instant::now() + Duration::from_millis(ms.max(0) as u64));
        id
    }
    fn clear_timeout(&self, id: u64) { self.due.borrow_mut().remove(&id); }
    fn unref(&self, _id: u64) {}
}

#[derive(Clone)]
pub struct NativeDownloadNotice {
    pub tab_id: String,
    pub id: Option<String>,
    pub filename: String,
    pub origin: String,
    pub outcome: String,
    pub message: String,
    pub path: Option<String>,
}

struct NativeDownloadRuntime {
    store: BrowserDataStore,
    timers: NativeDownloadTimers,
    changed: Rc<Cell<bool>>,
    attribution: DownloadAttribution,
    visible: std::collections::HashSet<String>,
    files: super::native_file_jobs::NativeFileJobs,
    directory: Rc<RefCell<Option<String>>>,
    directory_override: bool,
    moves: HashMap<String, (String, String)>,
    abandoned_preparations: std::collections::HashSet<String>,
    transaction_acks: HashMap<String, (Value, Instant)>,
    recovering_transactions: bool,
    transaction_recovery_blocked: bool,
    recovery_retry_at: Instant,
    preparing: Rc<Cell<usize>>,
    closing: bool,
}

impl NativeDownloadRuntime {
    fn new() -> Self {
        let state_path = data::UiStateBrowserDataHost::state_path();
        let state = std::fs::read_to_string(&state_path).ok().and_then(|value| serde_json::from_str::<Value>(&value).ok()).unwrap_or_else(|| json!({}));
        let legacy = std::fs::read_to_string(kimi_home().join("browser-prefs.json")).ok().and_then(|value| serde_json::from_str::<Value>(&value).ok()).unwrap_or_else(|| json!({}));
        if let Some(preferences) = native_preferences_from_legacy(&state, &legacy) {
            data::BrowserDataHost::save_preferences(&data::UiStateBrowserDataHost, &preferences);
        }
        let timers = NativeDownloadTimers::default();
        let changed = Rc::new(Cell::new(true));
        let mut store = BrowserDataStore::new(data::UiStateBrowserDataHost, timers.clone(), data::SystemBrowserDataClock, data::RealBrowserFileSystem);
        let signal = changed.clone();
        store.on_browser_downloads_changed(Box::new(move || signal.set(true)));
        store.ensure_records_loaded();
        let directory = Rc::new(RefCell::new(None::<String>));
        let resolver = directory.clone();
        store.configure_browser_downloads_directory(move || resolver.borrow().clone().unwrap_or_default());
        let mut files = super::native_file_jobs::NativeFileJobs::default();
        files.request("transactions-recover", json!({ "operation": "transaction-recover", "transactionRoot": super::native_file_transactions::transaction_root() }), Duration::from_secs(3), false);
        files.request("downloads-directory", json!({ "operation": "downloads-directory" }), Duration::from_secs(2), false);
        Self { store, timers, changed, attribution: DownloadAttribution::new(), visible: Default::default(), files, directory, directory_override: false, moves: HashMap::new(), abandoned_preparations: Default::default(), transaction_acks: HashMap::new(), recovering_transactions: true, transaction_recovery_blocked: false, recovery_retry_at: Instant::now(), preparing: Rc::new(Cell::new(0)), closing: false }
    }

    fn poll(&mut self) -> bool {
        self.files.poll();
        for key in self.abandoned_preparations.iter().cloned().collect::<Vec<_>>() {
            if let Some(result) = self.files.take(&key) {
                match super::native_file_jobs::file_job_value(result) {
                    Ok(value) => {
                        #[cfg(windows)] windows_host::discard_reservation(&value);
                        #[cfg(any(target_os = "macos", target_os = "linux"))] platform_common::discard_reservation(value);
                    },
                    Err(error) => download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: String::new(), origin: String::new(), outcome: "cleanup-failed".to_string(), message: error, path: None }),
                }
                self.abandoned_preparations.remove(&key);
            } else if !self.files.contains(&key) { self.abandoned_preparations.remove(&key); }
        }
        if let Some(result) = self.files.take("downloads-directory") {
            match super::native_file_jobs::file_job_value(result) {
                Ok(Value::String(directory)) if !self.directory_override => { *self.directory.borrow_mut() = Some(directory); self.changed.set(true); }
                Err(error) => download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: String::new(), origin: String::new(), outcome: "blocked".to_string(), message: error, path: None }),
                _ => {}
            }
        }
        if let Some(result) = self.files.take("downloads-access") {
            match super::native_file_jobs::file_job_value(result) {
                Ok(value) => self.store.host.save_downloads_access(if value == "granted" { data::BrowserDownloadsAccess::Granted } else { data::BrowserDownloadsAccess::Denied }),
                Err(error) => { self.store.host.save_downloads_access(data::BrowserDownloadsAccess::Denied); download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: String::new(), origin: String::new(), outcome: "blocked".to_string(), message: error, path: None }); }
            }
            self.changed.set(true);
        }
        self.store.drain_download_events();
        if !self.closing {
            self.store.refresh_browser_download_files(None);
            #[cfg(windows)]
            self.store.pump_browser_download_opens(&mut windows_host::NativeShell, &mut windows_host::NativeDialogs);
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            self.store.pump_browser_download_opens(&mut platform_host::NativeShell, &mut platform_host::NativeDialogs);
        }
        self.poll_transactions();
        let now = Instant::now();
        let records_due = self.store.records_timer.is_some_and(|id| self.timers.due.borrow().get(&id).is_some_and(|at| now >= *at));
        if records_due {
            if let Some(id) = self.store.records_timer { self.timers.clear_timeout(id); }
            self.store.fire_records_timer();
        }
        let downloads_due = self.store.downloads_timer.is_some_and(|id| self.timers.due.borrow().get(&id).is_some_and(|at| now >= *at));
        if downloads_due {
            if let Some(id) = self.store.downloads_timer { self.timers.clear_timeout(id); }
            self.store.fire_downloads_timer();
        }
        self.store.pending_retries.retain(|pending| pending.expires > browser_now_ms() as f64);
        if self.store.logs.len() > 64 { self.store.logs.drain(..self.store.logs.len() - 64); }
        self.changed.replace(false)
    }
}

impl NativeDownloadRuntime {
    fn queue_transaction_ack(&mut self, value: &Value) {
        if let Some(id) = value["transactionId"].as_str() {
            if self.transaction_acks.len() >= 256 && !self.transaction_acks.contains_key(&format!("transaction-ack:{id}")) {
                self.recovering_transactions = true;
                self.transaction_recovery_blocked = true;
                download_notice(NativeDownloadNotice { tab_id: String::new(), id: value["downloadId"].as_str().map(str::to_string), filename: String::new(), origin: String::new(), outcome: "cleanup-failed".to_string(), message: "Download transaction acknowledgement capacity reached; committed journal retained".to_string(), path: value["path"].as_str().map(str::to_string) });
                return;
            }
            self.transaction_acks.insert(format!("transaction-ack:{id}"), (json!({ "operation": "transaction-ack", "transactionId": id, "transactionRoot": super::native_file_transactions::transaction_root(), "downloadPublication": value["downloadPublication"], "downloadId": value["downloadId"], "path": value["path"] }), Instant::now()));
        }
    }

    fn apply_move_commit(&mut self, value: &Value) -> Result<(), String> {
        let id = value["downloadId"].as_str().ok_or("Committed download id missing")?;
        let source = value["source"].as_str().ok_or("Committed download source missing")?;
        let path = value["path"].as_str().ok_or("Committed download target missing")?;
        if let Some(record) = self.store.state.downloads.iter().find(|record| record.id == id) {
            if record.save_path.as_deref().is_none_or(|current| current != source && current != path) { return Err("Download record changed before move reconciliation".to_string()); }
            if value["downloadPublication"] == true {
                let bytes = value["identity"]["stats"]["size"].as_f64().ok_or("Published download length missing")?;
                if !self.store.complete_browser_download_publication(id, path, bytes) { return Err("Download publication record is still active or changed".to_string()); }
            } else if !self.store.relocate_browser_download(id, path) { return Err("Download move record is still active".to_string()); }
            if let Err(error) = self.store.persist_download_transaction() {
                self.recovering_transactions = true;
                self.transaction_recovery_blocked = true;
                return Err(error);
            }
            download_notice(NativeDownloadNotice { tab_id: String::new(), id: Some(id.to_string()), filename: data::basename(path), origin: String::new(), outcome: if value["downloadPublication"] == true { "saved" } else { "moved" }.to_string(), message: String::new(), path: Some(path.to_string()) });
        }
        self.queue_transaction_ack(value);
        Ok(())
    }

    fn poll_transactions(&mut self) {
        if let Some(result) = self.files.take("transactions-recover") {
            let recovered = super::native_file_jobs::file_job_value(result).and_then(|value| {
                let mut errors = Vec::new();
                if let Some(committed) = value["committed"].as_array() { for item in committed { if let Err(error) = self.apply_move_commit(item) { errors.push(error); } } }
                if value["errors"].as_array().is_some_and(|errors| !errors.is_empty()) { errors.push(format!("Download transactions require reconciliation: {}", value["errors"])); }
                if !errors.is_empty() { return Err(errors.join("; ")); }
                Ok(value["more"] == true)
            });
            match recovered {
                Ok(more) => { self.recovering_transactions = more; self.transaction_recovery_blocked = false; }
                Err(error) => { self.recovering_transactions = true; self.transaction_recovery_blocked = true; self.recovery_retry_at = Instant::now() + Duration::from_secs(30); download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: String::new(), origin: String::new(), outcome: "move-failed".to_string(), message: error, path: None }); }
            }
        }
        let moves: Vec<_> = self.moves.keys().cloned().collect();
        for key in moves {
            let Some(result) = self.files.take(&key) else { continue; };
            let (id, source) = self.moves.remove(&key).unwrap();
            if let Err(error) = super::native_file_jobs::file_job_value(result).and_then(|value| self.apply_move_commit(&value)) {
                self.recovering_transactions = true; self.transaction_recovery_blocked = true; self.recovery_retry_at = Instant::now() + Duration::from_secs(30);
                download_notice(NativeDownloadNotice { tab_id: String::new(), id: Some(id), filename: data::basename(&source), origin: String::new(), outcome: "move-failed".to_string(), message: error, path: None });
            }
        }
        let acknowledgements = self.transaction_acks.keys().cloned().collect::<Vec<_>>();
        for key in acknowledgements {
            if let Some(result) = self.files.take(&key) {
                match super::native_file_jobs::file_job_value(result) {
                    Ok(_) => { self.transaction_acks.remove(&key); continue; }
                    Err(error) => {
                        if let Some((_, at)) = self.transaction_acks.get_mut(&key) { *at = Instant::now() + Duration::from_secs(30); }
                        download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: String::new(), origin: String::new(), outcome: "cleanup-failed".to_string(), message: format!("Download transaction acknowledgement deferred; journal retained: {error}"), path: None });
                    }
                }
            }
            if !self.closing {
                if let Some((request, at)) = self.transaction_acks.get(&key) {
                    if *at <= Instant::now() {
                        if request["downloadPublication"] == true {
                            let id = request["downloadId"].as_str().unwrap_or_default();
                            if self.store.active_downloads.contains_key(id) { continue; }
                            if self.store.state.downloads.iter().any(|entry| entry.id == id && (entry.state != "completed" || entry.save_path.as_deref() != request["path"].as_str())) { continue; }
                            if let Err(error) = self.store.persist_download_transaction() {
                                download_notice(NativeDownloadNotice { tab_id: String::new(), id: Some(id.to_string()), filename: String::new(), origin: String::new(), outcome: "persist-failed".to_string(), message: format!("Download publication acknowledgement deferred; journal retained: {error}"), path: None });
                                if let Some((_, at)) = self.transaction_acks.get_mut(&key) { *at = Instant::now() + Duration::from_secs(30); }
                                continue;
                            }
                        }
                        if !self.files.request(&key, request.clone(), Duration::from_secs(3), false) {
                            if let Some((_, at)) = self.transaction_acks.get_mut(&key) { *at = Instant::now() + Duration::from_secs(30); }
                            download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: String::new(), origin: String::new(), outcome: "cleanup-failed".to_string(), message: "Download transaction acknowledgement worker capacity exceeded; journal retained".to_string(), path: None });
                        }
                    }
                }
            }
        }
        if self.recovering_transactions && (!self.transaction_recovery_blocked || self.recovery_retry_at <= Instant::now()) && self.transaction_acks.is_empty() && !self.closing && !self.files.contains("transactions-recover") {
            if self.files.request("transactions-recover", json!({ "operation": "transaction-recover", "transactionRoot": super::native_file_transactions::transaction_root() }), Duration::from_secs(3), false) { self.transaction_recovery_blocked = false; }
            else {
                self.transaction_recovery_blocked = true; self.recovery_retry_at = Instant::now() + Duration::from_secs(30);
                download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: String::new(), origin: String::new(), outcome: "cleanup-failed".to_string(), message: "Download transaction recovery worker capacity exceeded; journal retained".to_string(), path: None });
            }
        }
    }

    fn shutdown(&mut self) {
        self.closing = true;
        self.store.stop_browser_downloads();
        self.files.shutdown();
        self.poll_transactions();
        for (key, result) in self.files.take_unconsumed_writes() {
            let result = super::native_file_jobs::file_job_value(result).and_then(|value| {
                if value["downloadId"].is_string() && value["source"].is_string() && value["path"].is_string() { self.apply_move_commit(&value)?; }
                else if value["transactionId"].is_string() { download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: String::new(), origin: String::new(), outcome: "cleanup-deferred".to_string(), message: "Unclaimed download reservation retained its recovery journal at shutdown".to_string(), path: value["path"].as_str().map(str::to_string) }); }
                Ok(())
            });
            if let Err(error) = result { download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: String::new(), origin: String::new(), outcome: "write-failed".to_string(), message: format!("Browser write {key} ended during shutdown; any recovery journal was retained: {error}"), path: None }); }
        }
        self.moves.clear();
        self.abandoned_preparations.clear();
        self.store.pending_retries.clear();
        self.attribution.clear();
        self.visible.clear();
        self.timers.due.borrow_mut().clear();
    }
}

impl Drop for NativeDownloadRuntime {
    fn drop(&mut self) { self.shutdown(); }
}

thread_local! {
    static NATIVE_DOWNLOAD_RUNTIME: RefCell<NativeDownloadRuntime> = RefCell::new(NativeDownloadRuntime::new());
    static NATIVE_DOWNLOAD_NOTICES: RefCell<VecDeque<NativeDownloadNotice>> = const { RefCell::new(VecDeque::new()) };
    static NATIVE_DOWNLOAD_CONTROLS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

fn download_notice(notice: NativeDownloadNotice) {
    let _ = NATIVE_DOWNLOAD_NOTICES.try_with(|queue| {
        let mut queue = queue.borrow_mut();
        if queue.len() >= NATIVE_DOWNLOAD_LIMIT { queue.pop_front(); }
        queue.push_back(notice);
    });
}

pub fn native_download_take_notices() -> Vec<NativeDownloadNotice> {
    NATIVE_DOWNLOAD_NOTICES.with(|queue| queue.borrow_mut().drain(..).collect())
}

pub fn native_download_set_visible(tab_id: Option<&str>) {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        if let Ok(mut runtime) = runtime.try_borrow_mut() {
            runtime.visible.clear();
            if let Some(id) = tab_id { runtime.visible.insert(id.to_string()); }
        }
    });
}

pub fn native_download_attribute_user(tab_id: &str) {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        if let Ok(mut runtime) = runtime.try_borrow_mut() {
            runtime.attribution.attribute_to_user(tab_id, browser_now_ms() as f64);
        }
    });
}

pub fn native_download_set_controls(controls: Vec<(String, String)>) {
    NATIVE_DOWNLOAD_CONTROLS.with(|current| *current.borrow_mut() = controls.into_iter().collect());
}

fn native_download_control_key(tab_id: &str) -> Option<String> {
    NATIVE_DOWNLOAD_CONTROLS.with(|controls| controls.borrow().get(tab_id).cloned())
}

pub fn native_download_attribute_agent(tab_id: &str) {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        if let Ok(mut runtime) = runtime.try_borrow_mut() {
            runtime.attribution.agent_action(tab_id);
        }
    });
}

pub fn native_download_items_value() -> Vec<Value> {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let Ok(mut runtime) = runtime.try_borrow_mut() else { return Vec::new(); };
        runtime.store.read_browser_downloads().into_iter().map(|item| {
            let live = runtime.store.active_downloads.get(&item.id);
            let pausable = live.is_some_and(|live| live.canPause());
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let mode = if live.is_none() && item.state == "interrupted" { platform_host::retry_mode(&item.id, &item.url).ok() } else { None };
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            let mode = (cfg!(windows) && live.is_none() && item.state == "interrupted" && item.url_truncated != Some(true) && super::browser_view::is_allowed_browser_url(&item.url)).then_some("restart");
            json!({
                "id": item.id, "url": item.url, "urlTruncated": item.url_truncated,
                "filename": item.filename, "savePath": item.save_path, "pathTruncated": item.path_truncated,
                "state": item.state, "startedAt": item.started_at, "endedAt": item.ended_at,
                "receivedBytes": item.received_bytes, "totalBytes": item.total_bytes,
                "fileMissing": item.file_missing, "active": item.active, "resumable": item.resumable, "speed": item.speed,
                "pausable": pausable, "retryable": mode.is_some(), "retryMode": mode,
            })
        }).collect()
    })
}

pub fn native_download_poll() -> bool {
    #[cfg(target_os = "windows")]
    windows_host::poll_pending();
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    platform_common::poll();
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| runtime.try_borrow_mut().map(|mut runtime| runtime.poll()).unwrap_or(false))
}

pub fn native_download_capabilities_value() -> Value {
    let supported = cfg!(any(target_os = "windows", target_os = "macos", target_os = "linux"));
    json!({ "downloads": supported, "downloadRetry": supported, "downloadPolicy": if supported { "guarded" } else { "blocked-unsupported-platform" },
        "downloadPause": if cfg!(target_os = "linux") { "validated-get-or-cached" } else if cfg!(target_os = "macos") { "native-resume-data-dependent" } else if cfg!(windows) { "native" } else { "unavailable" },
        "downloadResume": if cfg!(target_os = "linux") { "validated-get-or-cached" } else if cfg!(target_os = "macos") { "native-resume-data-or-cached" } else if cfg!(windows) { "native" } else { "unavailable" },
        "downloadColdRetry": if cfg!(any(target_os = "macos", target_os = "linux")) { "per-record" } else if cfg!(windows) { "restart" } else { "unavailable" } })
}

pub fn native_download_snapshot_value() -> Result<Value, String> {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
        runtime.poll();
        let snapshot = runtime.store.get_browser_data();
        let history: Vec<_> = snapshot.history.iter().map(data::history_to_value).collect();
        let location = snapshot.agentDownloads.map(|location| json!({ "path": location.path, "custom": location.custom, "fallback": location.fallback, "access": location.access.as_str() }));
        Ok(json!({ "preferences": native_download_preferences_value(), "history": history, "capabilities": native_download_capabilities_value(),
            "defaultUserAgent": snapshot.defaultUserAgent, "agentDownloads": location,
            "downloadsAccess": runtime.store.host.downloads_access().as_str(),
            "historyCount": snapshot.history.len(), "downloadsCount": runtime.store.state.downloads.len() }))
    })
}

pub fn native_download_move(id: &str, source: &str, target: &str) -> Result<bool, String> {
    if source == target { return Ok(false); }
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
        let entry = runtime.store.state.downloads.iter().find(|entry| entry.id == id && entry.state == "completed" && entry.path_truncated != Some(true) && entry.save_path.as_deref() == Some(source));
        if runtime.recovering_transactions { return Err("Browser download transaction recovery is pending".to_string()); }
        if entry.is_none() || runtime.store.active_downloads.contains_key(id) || runtime.moves.values().any(|(moving, _)| moving == id) { return Ok(false); }
        if runtime.transaction_acks.values().any(|(request, _)| request["downloadId"].as_str() == Some(id)) { return Err("The previous download write is still awaiting durable acknowledgement".to_string()); }
        let key = format!("move:{id}");
        if !runtime.files.request(&key, json!({ "operation": "move", "source": source, "target": target, "downloadId": id }), Duration::from_secs(30), false) { return Err("Browser file worker capacity exceeded".to_string()); }
        runtime.moves.insert(key, (id.to_string(), source.to_string()));
        Ok(true)
    })
}

pub fn native_download_remove(id: &str) -> Result<bool, String> {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
        if runtime.moves.values().any(|(moving, _)| moving == id) { return Ok(false); }
        let removed = runtime.store.remove_browser_download(id);
        if removed { runtime.store.persist_download_transaction()?; }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if removed { platform_host::forget_record(id); }
        Ok(removed)
    })
}

pub fn native_download_clear() -> Result<(), String> {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
        if !runtime.moves.is_empty() { return Err("A browser download is still being moved".to_string()); }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        let removed = runtime.store.state.downloads.iter().filter(|entry| !runtime.store.active_downloads.contains_key(&entry.id)).map(|entry| entry.id.clone()).collect::<Vec<_>>();
        runtime.store.clear_browser_downloads();
        runtime.store.persist_download_transaction()?;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        for id in removed { platform_host::forget_record(&id); }
        Ok(())
    })
}

pub fn native_download_clear_history() -> Result<(), String> {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
        runtime.store.clear_browser_history();
        Ok(())
    })
}

pub fn native_download_check_access() -> Result<String, String> {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
        let directory = runtime.store.downloads_directory();
        if !runtime.files.request("downloads-access", json!({ "operation": "access", "directory": directory }), Duration::from_secs(1), false) { return Err("Browser file worker capacity exceeded".to_string()); }
        Ok(runtime.store.host.downloads_access().as_str().to_string())
    })
}

pub fn native_download_preferences_value() -> Value {
    NATIVE_DOWNLOAD_RUNTIME.with(|_| crate::apps::desktop::src::main::app::ui_state::get_browser_preferences(&data::UiStateBrowserDataHost::state_path()).to_value())
}

fn native_preferences_from_legacy(state: &Value, legacy: &Value) -> Option<data::BrowserPreferences> {
    let mut merged = state.as_object().cloned().unwrap_or_default();
    let mut changed = false;
    for key in ["agentControl", "subagentControl", "agentLocalFiles", "searchEngine", "autoplay", "sound", "askWhereToSave", "defaultZoomFactor", "customUserAgent", "userAgentPresets", "agentDownloadDirectory", "agentDownloadLimitBytes"] {
        let Some(value) = legacy.get(key) else { continue; };
        if key == "agentDownloadDirectory" && value.is_null() { continue; }
        let stored_key = format!("browser{}{}", key[..1].to_ascii_uppercase(), &key[1..]);
        if !merged.contains_key(&stored_key) {
            merged.insert(stored_key, value.clone());
            changed = true;
        }
    }
    changed.then(|| data::BrowserPreferences::from_ui_state(&Value::Object(merged)))
}

fn native_preferences_patch(patch: &Value) -> Result<data::BrowserPreferencesPatch, String> {
    if !patch.is_object() { return Err("Browser preferences must be an object".to_string()); }
    let agent_limit = match patch.get("agentDownloadLimitBytes") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(value) => Some(Some(value.as_i64().filter(|value| (1..=9_007_199_254_740_991).contains(value)).ok_or("Agent download limit must be null or a positive safe integer")?)),
    };
    for key in ["agentControl", "subagentControl", "agentLocalFiles", "askWhereToSave"] {
        if patch.get(key).is_some_and(|value| !value.is_boolean()) { return Err(format!("Browser preference {key} must be a boolean")); }
    }
    let custom_user_agent = match patch.get("customUserAgent") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) => Some(Some(value.clone())),
        Some(_) => return Err("Custom browser user agent must be a string or null".to_string()),
    };
    Ok(data::BrowserPreferencesPatch {
        agentControl: patch.get("agentControl").and_then(Value::as_bool),
        subagentControl: patch.get("subagentControl").and_then(Value::as_bool),
        agentLocalFiles: patch.get("agentLocalFiles").and_then(Value::as_bool),
        askWhereToSave: patch.get("askWhereToSave").and_then(Value::as_bool),
        searchEngine: patch.get("searchEngine").and_then(Value::as_str).map(str::to_string),
        autoplay: patch.get("autoplay").and_then(Value::as_str).map(str::to_string),
        sound: patch.get("sound").and_then(Value::as_str).map(str::to_string),
        defaultZoomFactor: patch.get("defaultZoomFactor").and_then(Value::as_f64),
        customUserAgent: custom_user_agent,
        userAgentPresets: patch.get("userAgentPresets").cloned(),
        agentDownloadDirectory: patch.get("agentDownloadDirectory").filter(|value| value.is_null()).cloned(),
        agentDownloadLimitBytes: agent_limit,
    })
}

pub fn native_download_update_preferences(patch: &Value) -> Result<Value, String> {
    let patch = native_preferences_patch(patch)?;
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
        runtime.store.update_browser_preferences(&patch);
        Ok(native_download_preferences_value())
    })
}

pub fn native_download_choose_directory() -> Result<Option<String>, String> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        #[cfg(target_os = "windows")] let path = windows_host::choose_folder()?;
        #[cfg(any(target_os = "macos", target_os = "linux"))] let path = platform_host::choose_folder()?;
        if let Some(path) = &path {
            if !Path::new(path).is_absolute() || path.encode_utf16().count() > 4096 { return Err("Browser download directory must be an existing absolute directory within the path limit".to_string()); }
            NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
                let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
                runtime.store.set_browser_agent_download_directory(path);
                Ok::<_, String>(())
            })?;
        }
        Ok(path)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    Err("Native folder chooser is unavailable on this platform".to_string())
}

pub fn native_download_configure_probe(directory: &Path, limit: Option<i64>) {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.borrow_mut();
        let directory = directory.to_string_lossy().to_string();
        *runtime.directory.borrow_mut() = Some(directory.clone());
        runtime.directory_override = true;
        let default_directory = directory.clone();
        runtime.store.configure_browser_downloads_directory(move || default_directory.clone());
        runtime.store.update_browser_preferences(&data::BrowserPreferencesPatch {
            askWhereToSave: Some(false), agentDownloadLimitBytes: Some(limit), ..Default::default()
        });
        runtime.store.set_browser_agent_download_directory(&directory);
    });
}

pub fn native_download_control(id: &str, action: &str, tab_id: Option<&str>) -> Result<bool, String> {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
        if action == "retry" {
            #[cfg(target_os = "windows")]
            {
                let mut session = windows_host::RetrySession::new(id, tab_id)?;
                return Ok(runtime.store.retry_browser_download(id, &mut session, &super::browser_view::is_allowed_browser_url));
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            {
                if !runtime.store.active_downloads.contains_key(id) && platform_host::retry_metadata_known(id) {
                    let entry = runtime.store.state.downloads.iter().find(|entry| entry.id == id).ok_or("Browser download record is unavailable")?;
                    platform_host::retry_mode(id, &entry.url)?;
                }
                let mut session = platform_host::RetrySession::new(id, tab_id)?;
                return Ok(runtime.store.retry_browser_download(id, &mut session, &|url| super::browser_view::is_allowed_browser_url(url) || url.strip_prefix("blob:").is_some_and(super::browser_view::is_allowed_browser_url)));
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
            return Err("Native browser download session is unavailable".to_string());
        }
        Ok(runtime.store.control_browser_download(&BrowserDownloadControl { id: id.to_string(), action: action.to_string() }))
    })
}

pub fn native_download_forget_tab(tab_id: &str) {
    #[cfg(target_os = "windows")]
    windows_host::forget_tab(tab_id);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    platform_common::forget_tab(tab_id);
    let _ = NATIVE_DOWNLOAD_RUNTIME.try_with(|runtime| {
        if let Ok(mut runtime) = runtime.try_borrow_mut() {
            runtime.attribution.close(tab_id);
            NATIVE_DOWNLOAD_CONTROLS.with(|controls| { controls.borrow_mut().remove(tab_id); });
            runtime.visible.remove(tab_id);
            runtime.store.flush_browser_records();
        }
    });
}

pub struct NativeBrowserLifecycle;

impl Drop for NativeBrowserLifecycle {
    fn drop(&mut self) {
        super::native_find::native_browser_find_shutdown();
        native_download_shutdown();
    }
}

pub fn native_download_shutdown() {
    NATIVE_DOWNLOAD_CONTROLS.with(|controls| controls.borrow_mut().clear());
    #[cfg(target_os = "windows")]
    {
        windows_host::shutdown();
        let _ = NATIVE_DOWNLOAD_RUNTIME.try_with(|runtime| {
            if let Ok(mut runtime) = runtime.try_borrow_mut() { runtime.closing = true; runtime.store.stop_browser_downloads(); }
        });
        let started = Instant::now();
        loop {
            let pending = NATIVE_DOWNLOAD_RUNTIME.try_with(|runtime| {
                runtime.try_borrow_mut().map(|mut runtime| { runtime.poll(); !runtime.abandoned_preparations.is_empty() }).unwrap_or(false)
            }).unwrap_or(false);
            windows_host::cleanup_partials();
            if (!pending && windows_host::pending_cleanup_count() == 0) || started.elapsed() >= Duration::from_secs(3) { break; }
            std::thread::sleep(Duration::from_millis(5));
        }
        windows_host::finish_cleanup();
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let _ = NATIVE_DOWNLOAD_RUNTIME.try_with(|runtime| { if let Ok(mut runtime) = runtime.try_borrow_mut() { runtime.closing = true; } });
        platform_common::shutdown();
        let _ = NATIVE_DOWNLOAD_RUNTIME.try_with(|runtime| {
            if let Ok(mut runtime) = runtime.try_borrow_mut() { runtime.closing = true; runtime.store.stop_browser_downloads(); }
        });
        #[cfg(target_os = "linux")]
        PROFILE_CONTEXT.with(|context| { context.borrow_mut().take(); });
    }
    let _ = NATIVE_DOWNLOAD_RUNTIME.try_with(|runtime| {
        if let Ok(mut runtime) = runtime.try_borrow_mut() { runtime.shutdown(); }
    });
}

fn native_download_strings(locale: Locale) -> data::BrowserDownloadDialogStrings {
    let tr = |suffix: &str| t(locale, &format!("browser.downloads.{suffix}")).to_string();
    data::BrowserDownloadDialogStrings {
        openDialog: data::OpenDialogStrings { title: tr("openDialog.title"), message: tr("openDialog.message"), detail: tr("openDialog.detail"), open: tr("openDialog.open"), cancel: t(locale, "common.cancel").to_string() },
        blockedDialog: data::BlockedDialogStrings { title: tr("blockedDialog.title"), message: tr("blockedDialog.message"), detail: tr("blockedDialog.detail"), showInFolder: tr("showInFolder"), ok: t(locale, "common.ok").to_string() },
        openFailedDialog: data::OpenFailedDialogStrings { title: tr("openFailedDialog.title"), message: tr("openFailedDialog.message"), detail: tr("openFailedDialog.detail"), unavailable: tr("openFailedDialog.unavailable"), changed: tr("openFailedDialog.changed"), ok: t(locale, "common.ok").to_string() },
    }
}

pub fn native_download_open(id: &str, action: &str, locale: Locale) -> Result<bool, String> {
    if !matches!(action, "open" | "show") { return Err("Invalid download open action".to_string()); }
    #[cfg(target_os = "windows")]
    return NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
        Ok(runtime.store.open_browser_download(&BrowserDownloadOpenRequest { id: id.to_string(), action: action.to_string() }, &mut windows_host::NativeShell, &mut windows_host::NativeDialogs, &native_download_strings(locale), data::platform::current()))
    });
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    return NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
        Ok(runtime.store.open_browser_download(&BrowserDownloadOpenRequest { id: id.to_string(), action: action.to_string() }, &mut platform_host::NativeShell, &mut platform_host::NativeDialogs, &native_download_strings(locale), data::platform::current()))
    });
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    Err("Native download open confirmation requires a platform dialog".to_string())
}

pub fn build_browser_webview(tab_id: &str, window: &mut Window, cx: &mut App) -> Result<WebView, String> {
    build_browser_webview_visibility(tab_id, window, cx, true)
}

pub fn build_hidden_browser_webview(tab_id: &str, window: &mut Window, cx: &mut App) -> Result<WebView, String> {
    build_browser_webview_visibility(tab_id, window, cx, false)
}

fn build_browser_webview_visibility(tab_id: &str, window: &mut Window, cx: &mut App, visible: bool) -> Result<WebView, String> {
    #[cfg(target_os = "windows")]
    let mut context = wry::WebContext::new(Some(kimi_home().join("browser").join("profile")));
    #[cfg(target_os = "windows")]
    let builder = windows_host::configure_builder(browser_webview_builder_with_context(tab_id, Some(&mut context)));
    #[cfg(target_os = "macos")]
    let builder = browser_webview_builder(tab_id).with_download_started_handler(|_, _| false);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let builder = browser_webview_builder(tab_id).with_download_started_handler(|_, _| false);
    #[cfg(not(target_os = "linux"))]
    let view = WebView::build(builder.with_visible(visible).with_focused(visible), window, cx).map_err(|error| error.to_string())?;
    #[cfg(target_os = "linux")]
    let view = PROFILE_CONTEXT.with(|context| {
        let mut context = context.borrow_mut();
        let context = context.get_or_insert_with(|| wry::WebContext::new(Some(kimi_home().join("browser").join("profile"))));
        WebView::build(browser_webview_builder_with_context(tab_id, Some(context)).with_visible(visible).with_focused(visible), window, cx).map_err(|error| error.to_string())
    })?;
    #[cfg(target_os = "windows")]
    windows_host::install(view.raw(), tab_id).map_err(|error| format!("Browser download initialization failed: {error}"))?;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    platform_host::install(view.raw(), tab_id).map_err(|error| format!("Browser download initialization failed: {error}"))?;
    super::native_local_pages::bind_local_page_view(tab_id, view.raw().id())?;
    if !visible { view.set_visible(false).map_err(|error| error.to_string())?; }
    Ok(view)
}

fn native_download_destination(path: &str) -> Result<String, String> {
    if !Path::new(path).is_absolute() || path.contains('\0') { return Err("Browser download destination must be absolute".to_string()); }
    #[cfg(windows)]
    return Ok(path.replace('/', "\\"));
    #[cfg(not(windows))]
    Ok(path.to_string())
}

fn download_origin(url: &str) -> String {
    url::Url::parse(url).ok().map(|url| url.origin().ascii_serialization()).unwrap_or_default()
}

fn safe_download_url(url: &str, page: &str) -> bool {
    if super::browser_view::is_allowed_browser_url(url) { return true; }
    url.starts_with("blob:") && super::browser_view::is_allowed_browser_url(&url[5..]) && download_origin(&url[5..]) == download_origin(page)
}

fn public_download_url(raw: &str) -> String {
    let (blob, value) = raw.strip_prefix("blob:").map(|value| (true, value)).unwrap_or((false, raw));
    if blob && value.starts_with("blob:") { return String::new(); }
    let Ok(mut url) = url::Url::parse(value) else { return String::new(); };
    let _ = url.set_username("");
    let _ = url.set_password(None);
    if blob { format!("blob:{url}") } else { url.to_string() }
}

#[cfg(target_os = "windows")]
mod windows_host {
    use super::*;
    use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Controls::{TaskDialogIndirect, TASKDIALOGCONFIG, TASKDIALOG_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION, TDF_SIZE_TO_CONTENT};
    use windows::Win32::UI::Shell::{FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use webview2_com::{BytesReceivedChangedEventHandler, CreateCoreWebView2ControllerCompletedHandler, DownloadStartingEventHandler, NavigationStartingEventHandler, StateChangedEventHandler};
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use wry::{WebViewBuilderExtWindows, WebViewExtWindows};

    struct TabHook {
        core: ICoreWebView2_4,
        navigation_core: ICoreWebView2,
        download_token: i64,
        navigation_token: i64,
    }

    impl Drop for TabHook {
        fn drop(&mut self) {
            unsafe {
                let _ = self.core.remove_DownloadStarting(self.download_token);
                let _ = self.navigation_core.remove_NavigationStarting(self.navigation_token);
            }
        }
    }

    #[derive(Clone)]
    struct RetryTicket {
        tab_id: String,
        owner_tab: String,
        id: String,
        url: String,
        expires: Instant,
        dispatched: bool,
    }

    const RETRY_HOST_ID: &str = "native-download-retry-host";
    struct RetryWindow(HWND);
    impl Drop for RetryWindow { fn drop(&mut self) { unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(self.0); } } }
    struct RetryHost { controller: ICoreWebView2Controller, core: ICoreWebView2, window: RetryWindow }
    impl Drop for RetryHost { fn drop(&mut self) { unsafe { let _ = self.controller.Close(); } } }

    fn create_retry_window() -> windows::core::Result<RetryWindow> {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP};
        unsafe { CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, windows::core::w!("STATIC"), windows::core::w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None) }.map(RetryWindow)
    }

    struct StartingDeferral { args: ICoreWebView2DownloadStartingEventArgs, deferral: Option<ICoreWebView2Deferral> }
    impl Drop for StartingDeferral {
        fn drop(&mut self) {
            if let Some(deferral) = self.deferral.take() { unsafe { let _ = self.args.SetCancel(true); let _ = deferral.Complete(); } }
        }
    }

    struct PendingDownload {
        tab_id: String,
        operation: ICoreWebView2DownloadOperation,
        args: ICoreWebView2DownloadStartingEventArgs,
        deferral: Option<ICoreWebView2Deferral>,
        created: Instant,
        source: String,
        chain: Vec<String>,
        control: Option<String>,
        core_key: usize,
        retry: Option<RetryTicket>,
        preparation: Option<PreparedDownload>,
        job_key: String,
        reservation: Option<Value>,
    }

    struct PreparedDownload {
        item: NativeItem,
        retry: Option<data::BrowserDownloadRetry>,
        limit: Option<i64>,
        request: Value,
        admission: DownloadAdmission,
    }

    impl Drop for PendingDownload {
        fn drop(&mut self) {
            if let Some(deferral) = self.deferral.take() {
                unsafe { let _ = self.args.SetCancel(true); let _ = deferral.Complete(); }
                if let Some(value) = self.reservation.take() { discard_reservation(&value); }
                else if self.preparation.is_some() {
                    let _ = NATIVE_DOWNLOAD_RUNTIME.try_with(|runtime| {
                        if let Ok(mut runtime) = runtime.try_borrow_mut() {
                            if !runtime.files.cancel_queued(&self.job_key) && runtime.files.contains(&self.job_key) { runtime.abandoned_preparations.insert(self.job_key.clone()); }
                        }
                    });
                }
            }
        }
    }

    struct PartialCleanup {
        path: String,
        identity: Value,
        key: String,
        empty_only: bool,
        transaction: Option<Value>,
        notice: NativeDownloadNotice,
        attempt: usize,
        due: Instant,
    }

    thread_local! {
        static PROCESSING_PENDING: Cell<bool> = const { Cell::new(false) };
        static OPERATIONS: RefCell<HashMap<usize, std::rc::Weak<OperationOwner>>> = RefCell::new(HashMap::new());
        static RESUMING: RefCell<Vec<std::rc::Weak<OperationOwner>>> = const { RefCell::new(Vec::new()) };
        static CLEANUP: RefCell<VecDeque<PartialCleanup>> = const { RefCell::new(VecDeque::new()) };
        static ENVIRONMENT: RefCell<Option<ICoreWebView2Environment>> = const { RefCell::new(None) };
        static TABS: RefCell<HashMap<String, TabHook>> = RefCell::new(HashMap::new());
        static PENDING: RefCell<VecDeque<PendingDownload>> = const { RefCell::new(VecDeque::new()) };
        static RETRIES: RefCell<Vec<RetryTicket>> = const { RefCell::new(Vec::new()) };
        static RETRY_HOST: RefCell<Option<RetryHost>> = const { RefCell::new(None) };
        static RETRY_HOST_CREATING: Cell<bool> = const { Cell::new(false) };
    }

    fn take_string(value: PWSTR) -> windows::core::Result<String> {
        if value.is_null() { return Ok(String::new()); }
        let text = unsafe { value.to_string() };
        unsafe { CoTaskMemFree(Some(value.0 as *const _)); }
        text.map_err(|_| windows::core::Error::from_hresult(windows::core::HRESULT(0x8007000du32 as i32)))
    }

    fn operation_key(operation: &ICoreWebView2DownloadOperation) -> windows::core::Result<usize> {
        let identity: windows::core::IUnknown = operation.cast()?;
        Ok(identity.as_raw() as usize)
    }

    fn operation_url(operation: &ICoreWebView2DownloadOperation) -> windows::core::Result<String> {
        let mut value = PWSTR::null();
        unsafe { operation.Uri(&mut value)?; }
        take_string(value)
    }

    pub fn configure_builder<'a>(builder: wry::WebViewBuilder<'a>) -> wry::WebViewBuilder<'a> {
        ENVIRONMENT.with(|environment| match environment.borrow().clone() {
            Some(environment) => builder.with_environment(environment),
            None => builder,
        })
    }

    pub fn install(raw: &wry::WebView, tab_id: &str) -> windows::core::Result<()> {
        ENVIRONMENT.with(|environment| { if environment.borrow().is_none() { *environment.borrow_mut() = Some(raw.environment()); } });
        install_core(raw.webview(), tab_id)
    }

    fn install_core(core: ICoreWebView2, tab_id: &str) -> windows::core::Result<()> {
        let download_core: ICoreWebView2_4 = core.cast()?;
        let mut navigation_token = 0;
        let chain = Rc::new(RefCell::new(Vec::new()));
        let navigation_chain = chain.clone();
        unsafe {
            core.add_NavigationStarting(&NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()); };
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                let uri = take_string(uri)?;
                let mut redirected = windows::core::BOOL::default();
                args.IsRedirected(&mut redirected)?;
                let mut chain = navigation_chain.borrow_mut();
                if !redirected.as_bool() { chain.clear(); }
                if chain.len() < 16 { chain.push(uri); }
                Ok(())
            })), &mut navigation_token)?;
        }
        let callback_tab = tab_id.to_string();
        let core_identity: windows::core::IUnknown = core.cast()?;
        let core_key = core_identity.as_raw() as usize;
        let mut download_token = 0;
        let installed = unsafe {
            download_core.add_DownloadStarting(&DownloadStartingEventHandler::create(Box::new(move |sender, args| {
                let Some(args) = args else { return Ok(()); };
                args.SetHandled(true)?;
                let mut deferral = StartingDeferral { args: args.clone(), deferral: Some(args.GetDeferral()?) };
                let operation = args.DownloadOperation()?;
                let key = operation_key(&operation)?;
                let existing = OPERATIONS.with(|operations| operations.borrow().get(&key).and_then(std::rc::Weak::upgrade))
                    .filter(|owner| !owner.state.borrow().terminal)
                    .or_else(|| take_resume_owner(core_key, &operation, &args));
                if std::env::var_os("KIMI_DESKTOP_SELFTEST_BROWSER_NATIVE").is_some() { eprintln!("native-download phase=starting operation={key:x} reused={}", existing.is_some()); }
                if let Some(owner) = existing {
                    let path = { let state = owner.state.borrow(); state.accepted.then(|| state.path.clone()) };
                    if let Some(path) = path { args.SetResultFilePath(&HSTRING::from(native_download_destination(&path).map_err(|_| windows::core::Error::from_hresult(windows::core::HRESULT(0x80070057u32 as i32)))?))?; }
                    bind_operation(&owner, operation.clone())?;
                    owner.resuming.set(false);
                    owner.state.borrow_mut().paused = false;
                    args.SetCancel(false)?;
                    if let Some(deferral) = deferral.deferral.take() { deferral.Complete()?; }
                    refresh(&operation, &owner.state, true)?;
                    return Ok(());
                }
                if PENDING.with(|queue| queue.borrow().len() >= NATIVE_DOWNLOAD_LIMIT) { args.SetCancel(true)?; return Ok(()); }
                if PENDING.with(|queue| queue.borrow().iter().any(|pending| operation_key(&pending.operation).ok() == Some(key))) {
                    if let Some(deferral) = deferral.deferral.take() { deferral.Complete()?; }
                    return Ok(());
                }
                let url = operation_url(&operation)?;
                let source = if let Some(sender) = sender {
                    let mut source = PWSTR::null();
                    sender.Source(&mut source)?;
                    take_string(source)?
                } else { String::new() };
                let mut urls = chain.borrow().clone();
                if !urls.contains(&url) { urls.push(url.clone()); }
                if urls.len() > 16 { urls.drain(..urls.len() - 16); }
                let retry = RETRIES.with(|requests| {
                    let mut requests = requests.borrow_mut();
                    requests.retain(|request| request.expires > Instant::now());
                    let index = requests.iter().position(|request| request.tab_id == callback_tab && (request.url == url || urls.first() == Some(&request.url)))?;
                    Some(requests.remove(index))
                });
                if callback_tab == RETRY_HOST_ID && retry.is_none() { args.SetCancel(true)?; return Ok(()); }
                let control = native_download_control_key(&callback_tab);
                let pending = PendingDownload {
                    tab_id: retry.as_ref().map(|request| request.owner_tab.clone()).unwrap_or_else(|| callback_tab.clone()), operation, args: args.clone(), deferral: deferral.deferral.take(),
                    created: Instant::now(), source, chain: urls, control, core_key, retry, preparation: None,
                    job_key: format!("download-prepare:{}", crate::apps::desktop::src::main::diagnostics::track::uuid_v4_string()), reservation: None,
                };
                PENDING.with(|queue| queue.borrow_mut().push_back(pending));
                Ok(())
            })), &mut download_token)
        };
        if let Err(error) = installed {
            unsafe { let _ = core.remove_NavigationStarting(navigation_token); }
            return Err(error);
        }
        TABS.with(|tabs| tabs.borrow_mut().insert(tab_id.to_string(), TabHook { core: download_core, navigation_core: core, download_token, navigation_token }));
        Ok(())
    }

    struct OperationState {
        tab_id: String,
        id: Option<String>,
        url: String,
        chain: Vec<String>,
        mime: String,
        filename: String,
        path: String,
        origin: String,
        started: f64,
        received: i64,
        total: i64,
        state: String,
        paused: bool,
        resumable: bool,
        cancelled: bool,
        terminal: bool,
        accepted: bool,
        speed: f64,
        sampled_at: Instant,
        sampled_bytes: i64,
        limit: Option<i64>,
        blocked: bool,
        file_identity: Option<Value>,
        updated: Option<Box<dyn FnMut(&str)>>,
        done: Vec<Box<dyn FnOnce(&str)>>,
    }

    struct OperationBinding {
        operation: ICoreWebView2DownloadOperation,
        key: usize,
        bytes_token: i64,
        state_token: i64,
    }

    impl Drop for OperationBinding {
        fn drop(&mut self) {
            let _ = OPERATIONS.try_with(|operations| operations.borrow_mut().remove(&self.key));
            unsafe {
                let _ = self.operation.remove_BytesReceivedChanged(self.bytes_token);
                let _ = self.operation.remove_StateChanged(self.state_token);
            }
        }
    }

    struct OperationOwner {
        state: Rc<RefCell<OperationState>>,
        binding: RefCell<Option<OperationBinding>>,
        core_key: usize,
        resuming: Cell<bool>,
        resume_started: Cell<Option<Instant>>,
    }

    impl OperationOwner {
        fn operation(&self) -> Option<ICoreWebView2DownloadOperation> { self.binding.borrow().as_ref().map(|binding| binding.operation.clone()) }
    }

    struct NativeItem { owner: Rc<OperationOwner>, state: Rc<RefCell<OperationState>> }

    fn take_resume_owner(core_key: usize, operation: &ICoreWebView2DownloadOperation, args: &ICoreWebView2DownloadStartingEventArgs) -> Option<Rc<OperationOwner>> {
        let url = public_download_url(&operation_url(operation).ok()?);
        let mut destination = PWSTR::null();
        let path = unsafe { args.ResultFilePath(&mut destination) }.ok().and_then(|_| take_string(destination).ok()).unwrap_or_default();
        RESUMING.with(|resuming| {
            let mut resuming = resuming.borrow_mut();
            resuming.retain(|owner| owner.upgrade().is_some_and(|owner| owner.resuming.get() && owner.resume_started.get().is_some_and(|at| at.elapsed() < Duration::from_secs(30)) && !owner.state.borrow().terminal));
            let candidates = resuming.iter().enumerate().filter_map(|(index, weak)| {
                let owner = weak.upgrade()?;
                let state = owner.state.borrow();
                (owner.core_key == core_key && state.url == url && state.accepted && !state.cancelled).then_some((index, owner.clone(), state.path.replace('/', "\\").eq_ignore_ascii_case(&path.replace('/', "\\"))))
            }).collect::<Vec<_>>();
            let exact = candidates.iter().filter(|(_, _, matches)| *matches).collect::<Vec<_>>();
            let selected = if exact.len() == 1 { exact[0] } else if exact.is_empty() && candidates.len() == 1 { &candidates[0] } else { return None; };
            let (index, owner, _) = selected;
            let owner = owner.clone();
            resuming.remove(*index);
            Some(owner)
        })
    }

    fn settle_resume(owner: &Rc<OperationOwner>, operation: &ICoreWebView2DownloadOperation) -> windows::core::Result<()> {
        if !owner.resuming.get() { return Ok(()); }
        let mut received = 0;
        let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
        unsafe { operation.BytesReceived(&mut received)?; operation.State(&mut state)?; }
        if received > owner.state.borrow().received || state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
            owner.resuming.set(false);
            owner.resume_started.set(None);
            RESUMING.with(|resuming| resuming.borrow_mut().retain(|candidate| candidate.upgrade().is_some_and(|candidate| !Rc::ptr_eq(&candidate, owner) && candidate.resuming.get())));
        }
        Ok(())
    }

    fn bind_operation(owner: &Rc<OperationOwner>, operation: ICoreWebView2DownloadOperation) -> windows::core::Result<()> {
        let key = operation_key(&operation)?;
        if owner.binding.borrow().as_ref().is_some_and(|binding| binding.key == key) { return Ok(()); }
        let weak = Rc::downgrade(owner);
        let mut bytes_token = 0;
        unsafe { operation.add_BytesReceivedChanged(&BytesReceivedChangedEventHandler::create(Box::new(move |operation, _| {
            if let (Some(operation), Some(owner)) = (operation, weak.upgrade()) {
                let current = owner.binding.borrow().as_ref().is_some_and(|binding| binding.key == key);
                if current { settle_resume(&owner, &operation)?; refresh(&operation, &owner.state, true)?; }
            }
            Ok(())
        })), &mut bytes_token)?; }
        let weak = Rc::downgrade(owner);
        let mut state_token = 0;
        let installed = unsafe { operation.add_StateChanged(&StateChangedEventHandler::create(Box::new(move |operation, _| {
            if let (Some(operation), Some(owner)) = (operation, weak.upgrade()) {
                let current = owner.binding.borrow().as_ref().is_some_and(|binding| binding.key == key);
                if current { settle_resume(&owner, &operation)?; refresh(&operation, &owner.state, true)?; }
            }
            Ok(())
        })), &mut state_token) };
        if let Err(error) = installed { unsafe { let _ = operation.remove_BytesReceivedChanged(bytes_token); } return Err(error); }
        let previous = owner.binding.replace(Some(OperationBinding { operation, key, bytes_token, state_token }));
        drop(previous);
        OPERATIONS.with(|operations| operations.borrow_mut().insert(key, Rc::downgrade(owner)));
        Ok(())
    }

    fn refresh(operation: &ICoreWebView2DownloadOperation, shared: &Rc<RefCell<OperationState>>, notify: bool) -> windows::core::Result<()> {
        if shared.borrow().terminal { return Ok(()); }
        let mut received = 0;
        let mut total = 0;
        let mut native_state = COREWEBVIEW2_DOWNLOAD_STATE::default();
        let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
        let mut resumable = windows::core::BOOL::default();
        unsafe {
            operation.BytesReceived(&mut received)?;
            operation.TotalBytesToReceive(&mut total)?;
            operation.State(&mut native_state)?;
            operation.InterruptReason(&mut reason)?;
            operation.CanResume(&mut resumable)?;
        }
        let mut state = shared.borrow_mut();
        let elapsed = state.sampled_at.elapsed().as_secs_f64();
        if elapsed >= 0.2 {
            state.speed = ((received - state.sampled_bytes).max(0) as f64 / elapsed).max(0.0);
            state.sampled_at = Instant::now();
            state.sampled_bytes = received;
        }
        state.received = received.max(0);
        state.total = total.max(0);
        if !state.accepted { return Ok(()); }
        if std::env::var_os("KIMI_DESKTOP_SELFTEST_BROWSER_NATIVE").is_some() && (received == 0 || native_state != COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS) {
            eprintln!("native-download phase=event state={} reason={} bytes={} accepted={}", native_state.0, reason.0, received, state.accepted);
        }
        state.resumable = resumable.as_bool();
        if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED { state.cancelled = true; state.paused = false; }
        if native_state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED && reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED && !state.cancelled { state.paused = true; }
        if let Some(limit) = state.limit {
            if !state.blocked && received > limit {
                state.blocked = true;
                state.cancelled = true;
                state.paused = false;
                let notice = NativeDownloadNotice {
                    tab_id: state.tab_id.clone(), id: state.id.clone(), filename: state.filename.clone(), origin: state.origin.clone(),
                    outcome: "too-large".to_string(), path: None,
                    message: super::super::agent_downloads::agent_download_limit_message(&state.filename, received, limit, true),
                };
                drop(state);
                download_notice(notice);
                unsafe { operation.Cancel()?; }
                return refresh(operation, shared, notify);
            }
        }
        let interrupted = native_state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED;
        state.state = if state.blocked { "cancelled" }
            else if native_state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED { "completed" }
            else if state.cancelled && interrupted { "cancelled" }
            else if interrupted && !state.paused { "interrupted" } else { "progressing" }.to_string();
        let terminal = native_state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED || (interrupted && (state.cancelled || !state.resumable) && !state.paused);
        let value = state.state.clone();
        if terminal {
            state.terminal = true;
            let mut notice = NativeDownloadNotice {
                tab_id: state.tab_id.clone(), id: state.id.clone(), filename: state.filename.clone(), origin: state.origin.clone(),
                outcome: if state.blocked { "too-large" } else if value == "completed" { "saved" } else { value.as_str() }.to_string(),
                message: String::new(), path: (value == "completed").then(|| state.path.clone()),
            };
            if !state.path.is_empty() && (state.blocked || (value != "completed" && state.received == 0 && state.file_identity.is_some())) {
                let queued = CLEANUP.with(|queue| {
                    let mut queue = queue.borrow_mut();
                    if queue.len() >= NATIVE_DOWNLOAD_LIMIT { return false; }
                    queue.push_back(PartialCleanup { path: state.path.clone(), identity: state.file_identity.clone().unwrap_or(Value::Null), key: format!("download-cleanup:{}", state.id.as_deref().unwrap_or_default()), empty_only: !state.blocked, transaction: None, notice: notice.clone(), attempt: 0, due: Instant::now() });
                    true
                });
                if !queued {
                    notice.message = super::super::browser_view::blocked_partial_remains_message(&notice.filename, &state.path, None);
                    notice.path = Some(state.path.clone());
                }
            }
            let callbacks = std::mem::take(&mut state.done);
            state.updated = None;
            drop(state);
            for callback in callbacks { callback(&value); }
            download_notice(notice);
        } else if notify {
            if let Some(callback) = state.updated.as_mut() { callback(&value); }
        }
        Ok(())
    }

    impl NativeItem {
        fn new(pending: &PendingDownload) -> windows::core::Result<Self> {
            let operation = pending.operation.clone();
            let url = operation_url(&operation)?;
            let mut path = PWSTR::null();
            let mut mime = PWSTR::null();
            unsafe { pending.args.ResultFilePath(&mut path)?; operation.MimeType(&mut mime)?; }
            let path = take_string(path)?;
            let state = Rc::new(RefCell::new(OperationState {
                tab_id: pending.tab_id.clone(), id: None, url: public_download_url(&url), chain: pending.chain.iter().map(|url| public_download_url(url)).collect(), mime: take_string(mime)?,
                filename: data::basename(&path), path, origin: download_origin(&pending.source), started: browser_now_ms() as f64 / 1000.0,
                received: 0, total: 0, state: "progressing".to_string(), paused: false, resumable: false, cancelled: false, terminal: false, accepted: false,
                speed: 0.0, sampled_at: Instant::now(), sampled_bytes: 0, limit: None, blocked: false, file_identity: None, updated: None, done: Vec::new(),
            }));
            refresh(&operation, &state, false)?;
            let owner = Rc::new(OperationOwner { state: state.clone(), binding: RefCell::new(None), core_key: pending.core_key, resuming: Cell::new(false), resume_started: Cell::new(None) });
            bind_operation(&owner, operation)?;
            Ok(Self { owner, state })
        }
    }

    impl Drop for NativeItem {
        fn drop(&mut self) {
            self.owner.resuming.set(false);
            let operation = self.owner.operation();
            self.owner.binding.borrow_mut().take();
            if !self.state.borrow().terminal {
                self.state.borrow_mut().terminal = true;
                if let Some(operation) = operation { unsafe { let _ = operation.Cancel(); } }
                let callbacks = std::mem::take(&mut self.state.borrow_mut().done);
                for callback in callbacks { callback("interrupted"); }
            }
        }
    }

    impl DownloadItemHandle for NativeItem {
        fn getURL(&self) -> String { self.state.borrow().url.clone() }
        fn getURLChain(&self) -> Vec<String> { self.state.borrow().chain.clone() }
        fn getMimeType(&self) -> String { self.state.borrow().mime.clone() }
        fn getETag(&self) -> String { String::new() }
        fn getLastModifiedTime(&self) -> String { String::new() }
        fn getFilename(&self) -> String { self.state.borrow().filename.clone() }
        fn getSavePath(&self) -> String { self.state.borrow().path.clone() }
        fn getStartTime(&self) -> f64 { self.state.borrow().started }
        fn getReceivedBytes(&self) -> f64 { self.state.borrow().received as f64 }
        fn getTotalBytes(&self) -> f64 { self.state.borrow().total as f64 }
        fn getState(&self) -> String { self.state.borrow().state.clone() }
        fn isPaused(&self) -> bool { self.state.borrow().paused }
        fn getCurrentBytesPerSecond(&self) -> f64 { self.state.borrow().speed }
        fn canResume(&self) -> bool { let state = self.state.borrow(); state.resumable && !state.cancelled && !state.terminal }
        fn pause(&mut self) -> bool {
            let Some(operation) = self.owner.operation() else { return false; };
            self.state.borrow_mut().paused = true;
            if unsafe { operation.Pause() }.is_err() { self.state.borrow_mut().paused = false; return false; }
            refresh(&operation, &self.state, true).is_ok()
        }
        fn resume(&mut self) -> bool {
            let Some(operation) = self.owner.operation() else { return false; };
            if self.owner.resuming.replace(true) { return false; }
            self.owner.resume_started.set(Some(Instant::now()));
            RESUMING.with(|resuming| {
                let mut resuming = resuming.borrow_mut();
                resuming.retain(|owner| owner.upgrade().is_some_and(|owner| owner.resuming.get()));
                resuming.push(Rc::downgrade(&self.owner));
            });
            if unsafe { operation.Resume() }.is_err() { self.owner.resuming.set(false); return false; }
            self.state.borrow_mut().paused = false;
            if let Some(current) = self.owner.operation() { let _ = settle_resume(&self.owner, &current); let _ = refresh(&current, &self.state, true); }
            true
        }
        fn cancel(&mut self) -> bool {
            let (cancelled, paused) = {
                let mut state = self.state.borrow_mut();
                let previous = (state.cancelled, state.paused);
                state.cancelled = true;
                state.paused = false;
                previous
            };
            self.owner.resuming.set(false);
            let Some(operation) = self.owner.operation() else { return false; };
            if unsafe { operation.Cancel() }.is_err() {
                let mut state = self.state.borrow_mut();
                state.cancelled = cancelled;
                state.paused = paused;
                return false;
            }
            refresh(&operation, &self.state, true).is_ok()
        }
        fn stop_for_shutdown(&mut self) {
            let callbacks = {
                let mut state = self.state.borrow_mut();
                if state.terminal { return; }
                state.terminal = true;
                state.state = "interrupted".to_string();
                state.paused = false;
                state.updated = None;
                std::mem::take(&mut state.done)
            };
            self.owner.resuming.set(false);
            if let Some(operation) = self.owner.operation() { unsafe { let _ = operation.Cancel(); } }
            for callback in callbacks { callback("interrupted"); }
        }
        fn on_updated(&mut self, callback: Box<dyn FnMut(&str)>) { self.state.borrow_mut().updated = Some(callback); }
        fn once_done(&mut self, callback: Box<dyn FnOnce(&str)>) { self.state.borrow_mut().done.push(callback); }
    }

    impl super::super::downloads::DownloadItem for NativeItem {
        fn filename(&self) -> String { self.getFilename() }
        fn cancel(&mut self) { DownloadItemHandle::cancel(self); }
        fn set_save_path(&mut self, path: &str) {
            let mut state = self.state.borrow_mut();
            state.path = path.to_string();
        }
        fn once_done(&mut self, callback: Box<dyn FnOnce(&str)>) { self.state.borrow_mut().done.push(callback); }
    }

    pub fn choose_folder() -> Result<Option<String>, String> {
        unsafe {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(|error| error.to_string())?;
            dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).map_err(|error| error.to_string())?;
            match dialog.Show(None) {
                Ok(()) => {
                    let value = dialog.GetResult().and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH)).map_err(|error| error.to_string())?;
                    take_string(value).map(Some).map_err(|error| error.to_string())
                }
                Err(error) if error.code().0 == 0x800704c7u32 as i32 => Ok(None),
                Err(error) => Err(error.to_string()),
            }
        }
    }

    fn save_path_dialog(path: &str) -> Result<Option<String>, String> {
        unsafe {
            let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).map_err(|error| error.to_string())?;
            dialog.SetOptions(FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT).map_err(|error| error.to_string())?;
            dialog.SetFileName(&HSTRING::from(data::basename(path))).map_err(|error| error.to_string())?;
            if let Some(parent) = Path::new(path).parent() {
                let folder: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(parent.to_string_lossy().as_ref()), None).map_err(|error| error.to_string())?;
                dialog.SetDefaultFolder(&folder).map_err(|error| error.to_string())?;
            }
            match dialog.Show(None) {
                Ok(()) => {
                    let value = dialog.GetResult().and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH)).map_err(|error| error.to_string())?;
                    take_string(value).map(Some).map_err(|error| error.to_string())
                }
                Err(error) if error.code().0 == 0x800704c7u32 as i32 => Ok(None),
                Err(error) => Err(error.to_string()),
            }
        }
    }

    fn start_pending(pending: &mut PendingDownload) -> Result<bool, String> {
        if pending.created.elapsed() >= NATIVE_DOWNLOAD_PROMPT_TIMEOUT { return Err("Download request expired".to_string()); }
        let current = native_download_control_key(&pending.tab_id);
        if pending.control.is_some() && current.is_some() && current != pending.control { return Err("Download controller changed before acceptance".to_string()); }
        if pending.preparation.is_none() {
            let ready = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
                let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
                if runtime.recovering_transactions {
                    if runtime.transaction_recovery_blocked { return Err("Browser download transactions require recovery before accepting new downloads".to_string()); }
                    return Ok(false);
                }
                if runtime.directory.borrow().is_none() {
                    if !runtime.files.contains("downloads-directory") { return Err("System downloads directory is unavailable".to_string()); }
                    return Ok(false);
                }
                let agent = pending.retry.is_none() && runtime.attribution.agent_attributed(&pending.tab_id, browser_now_ms() as f64, pending.control.is_some());
                let location = runtime.store.browser_agent_download_location();
                if agent && !location.custom && location.access == data::BrowserDownloadsAccess::Unknown {
                    let key = "downloads-access";
                    let directory = runtime.store.downloads_directory();
                    if !runtime.files.request(key, json!({ "operation": "access", "directory": directory }), Duration::from_secs(1), false) { return Err("Browser file worker capacity exceeded".to_string()); }
                    return Ok(false);
                }
                Ok(true)
            })?;
            if !ready { return Ok(false); }
            let item = NativeItem::new(pending).map_err(|error| error.to_string())?;
            if !safe_download_url(&item.getURL(), &pending.source) { return Err("Download source is not allowed".to_string()); }
            let (plan, retry, directory, limit, admission) = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
                let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
                let admission = DownloadAdmission::reserve(runtime.store.active_downloads.len(), &runtime.preparing)?;
                let retry = pending.retry.as_ref().and_then(|ticket| runtime.store.claim_browser_download_retry_for(&item, false, Some(&ticket.id)));
                if pending.retry.is_some() && retry.is_none() { return Err("Download retry expired or changed".to_string()); }
                let agent = retry.is_none() && runtime.attribution.agent_attributed(&pending.tab_id, browser_now_ms() as f64, pending.control.is_some());
                let preferences = runtime.store.preferences();
                if agent && !preferences.agentControl { return Err("Agent browser downloads are disabled".to_string()); }
                let limit = if agent { preferences.agentDownloadLimitBytes.unwrap_or(Some(super::super::agent_downloads::BROWSER_AGENT_DOWNLOAD_LIMIT_DEFAULT)) } else { None };
                let directory = if agent { runtime.store.browser_agent_download_location().path } else { runtime.store.downloads_directory() };
                let plan = plan_will_download(&DownloadFacts { url: item.getURL(), url_chain: item.getURLChain(), filename: item.getFilename(), total_bytes: item.getTotalBytes() as i64, save_path: item.getSavePath() }, runtime.visible.contains(&pending.tab_id), Some(&pending.tab_id), pending.control.is_some(), retry.as_ref(), &DownloadPreferences { ask_where_to_save: preferences.askWhereToSave, agent_download_limit_bytes: preferences.agentDownloadLimitBytes }, None, &directory, agent);
                Ok((plan, retry, directory, limit, admission))
            })?;
            if plan.prevented {
                download_notice(NativeDownloadNotice { tab_id: pending.tab_id.clone(), id: None, filename: item.getFilename(), origin: download_origin(&pending.source), outcome: "too-large".to_string(), path: None, message: super::super::agent_downloads::agent_download_limit_message(&item.getFilename(), item.getTotalBytes() as i64, limit.unwrap_or(0), false) });
                return Ok(true);
            }
            let request = if let Some(path) = plan.save_path {
                json!({ "operation": "destination", "path": path })
            } else if let Some((_, path)) = plan.save_dialog {
                let Some(path) = save_path_dialog(&path)? else { return Ok(true); };
                json!({ "operation": "destination", "path": path })
            } else { json!({ "operation": "reserve", "directory": directory, "filename": item.getFilename() }) };
            pending.preparation = Some(PreparedDownload { item, retry, limit, request, admission });
        }
        let preparation = pending.preparation.as_ref().unwrap();
        let result = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
            let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
            if let Some(result) = runtime.files.take(&pending.job_key) { return super::super::native_file_jobs::file_job_value(result).map(Some); }
            if !runtime.files.request(&pending.job_key, preparation.request.clone(), Duration::from_secs(2), false) { return Err("Browser download preparation capacity exceeded".to_string()); }
            Ok(None)
        })?;
        let Some(result) = result else { return Ok(false); };
        if result.get("identity").is_some() { pending.reservation = Some(result.clone()); }
        let path = native_download_destination(result["path"].as_str().ok_or("Browser download destination missing")?)?;
        let preparation = pending.preparation.take().unwrap();
        unsafe { pending.args.SetResultFilePath(&HSTRING::from(path.as_str())).map_err(|error| error.to_string())?; }
        preparation.item.state.borrow_mut().path = path;
        preparation.item.state.borrow_mut().limit = preparation.limit;
        preparation.item.state.borrow_mut().file_identity = result.get("identity").cloned();
        let shared = preparation.item.state.clone();
        let id = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
            let mut runtime = runtime.borrow_mut();
            if runtime.store.active_downloads.len() >= NATIVE_DOWNLOAD_LIMIT { return Err("Too many active browser downloads".to_string()); }
            let id = runtime.store.track_browser_download(Box::new(preparation.item), preparation.retry.as_ref().map(|retry| retry.id.as_str()));
            if let Err(error) = runtime.store.persist_download_transaction() {
                runtime.store.handle_download_event(&id, data::BrowserDownloadEvent::Done { state: "interrupted".to_string() });
                return Err(error);
            }
            Ok(id)
        })?;
        shared.borrow_mut().id = Some(id.clone());
        shared.borrow_mut().accepted = true;
        let started = unsafe { pending.args.SetCancel(false).and_then(|_| pending.deferral.as_ref().map(|deferral| deferral.Complete()).unwrap_or(Ok(()))) };
        if let Err(error) = started {
            NATIVE_DOWNLOAD_RUNTIME.with(|runtime| runtime.borrow_mut().store.handle_download_event(&id, data::BrowserDownloadEvent::Done { state: "interrupted".to_string() }));
            return Err(error.to_string());
        }
        pending.deferral.take();
        if let Some(reservation) = pending.reservation.take() { NATIVE_DOWNLOAD_RUNTIME.with(|runtime| runtime.borrow_mut().queue_transaction_ack(&reservation)); }
        drop(preparation.admission);
        refresh(&pending.operation, &shared, true).map_err(|error| error.to_string())?;
        Ok(true)
    }

    pub fn discard_reservation(value: &Value) {
        let (Some(path), Some(identity)) = (value["path"].as_str(), value.get("identity")) else { return; };
        CLEANUP.with(|queue| {
            let mut queue = queue.borrow_mut();
            if queue.len() >= NATIVE_DOWNLOAD_LIMIT { download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: data::basename(path), origin: String::new(), outcome: "cancelled".to_string(), message: "Browser download reservation cleanup capacity exceeded".to_string(), path: Some(path.to_string()) }); return; }
            queue.push_back(PartialCleanup { path: path.to_string(), identity: identity.clone(), key: format!("discard:{}", uuid_v4_string()), empty_only: true, transaction: Some(value.clone()),
                notice: NativeDownloadNotice { tab_id: String::new(), id: None, filename: data::basename(path), origin: String::new(), outcome: "cancelled".to_string(), message: String::new(), path: None }, attempt: 0, due: Instant::now() });
        });
    }

    pub fn pending_cleanup_count() -> usize { CLEANUP.with(|queue| queue.borrow().len()) }

    pub fn cleanup_partials() {
        let count = CLEANUP.with(|queue| queue.borrow().len());
        for _ in 0..count {
            let Some(mut cleanup) = CLEANUP.with(|queue| queue.borrow_mut().pop_front()) else { break; };
            if cleanup.due > Instant::now() { CLEANUP.with(|queue| queue.borrow_mut().push_back(cleanup)); continue; }
            let result = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
                let Ok(mut runtime) = runtime.try_borrow_mut() else { return None; };
                if let Some(result) = runtime.files.take(&cleanup.key) { return Some(super::super::native_file_jobs::file_job_value(result)); }
                if !runtime.files.request(&cleanup.key, json!({ "operation": "cleanup", "path": cleanup.path, "identity": cleanup.identity, "emptyOnly": cleanup.empty_only }), Duration::from_secs(1), false) { return Some(Err("Browser download cleanup worker capacity exceeded; recovery journal retained".to_string())); }
                None
            });
            let Some(result) = result else { CLEANUP.with(|queue| queue.borrow_mut().push_back(cleanup)); continue; };
            if result.is_ok() {
                if let Some(transaction) = cleanup.transaction.as_ref() { NATIVE_DOWNLOAD_RUNTIME.with(|runtime| { if let Ok(mut runtime) = runtime.try_borrow_mut() { runtime.queue_transaction_ack(transaction); } }); }
                continue;
            }
            if cleanup.attempt < 2 {
                cleanup.due = Instant::now() + Duration::from_millis(if cleanup.attempt == 0 { 100 } else { 500 });
                cleanup.attempt += 1;
                CLEANUP.with(|queue| queue.borrow_mut().push_back(cleanup));
            } else {
                cleanup.notice.message = super::super::browser_view::blocked_partial_remains_message(&cleanup.notice.filename, &cleanup.path, result.as_ref().err().map(String::as_str));
                cleanup.notice.path = Some(cleanup.path);
                download_notice(cleanup.notice);
            }
        }
    }

    pub fn poll_pending() {
        if PROCESSING_PENDING.with(|processing| processing.replace(true)) { return; }
        struct ProcessingGuard;
        impl Drop for ProcessingGuard { fn drop(&mut self) { PROCESSING_PENDING.with(|processing| processing.set(false)); } }
        let _processing = ProcessingGuard;
        cleanup_partials();
        let expired = RETRIES.with(|requests| {
            let mut requests = requests.borrow_mut();
            let now = Instant::now();
            let expired = requests.iter().filter(|request| request.expires <= now).cloned().collect::<Vec<_>>();
            requests.retain(|request| request.expires > now);
            expired
        });
        if expired.iter().any(|request| request.dispatched) {
            let hook = TABS.with(|tabs| tabs.borrow_mut().remove(RETRY_HOST_ID));
            drop(hook);
            let host = RETRY_HOST.with(|host| host.borrow_mut().take());
            drop(host);
        }
        for request in expired {
            NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
                if let Ok(mut runtime) = runtime.try_borrow_mut() { runtime.store.pending_retries.retain(|pending| pending.id != request.id); }
            });
            download_notice(NativeDownloadNotice { tab_id: request.tab_id, id: Some(request.id), filename: String::new(), origin: download_origin(&request.url), outcome: "cancelled".to_string(), message: "Browser download retry did not start before its deadline".to_string(), path: None });
        }
        let pending = PENDING.with(|queue| queue.borrow_mut().pop_front());
        if let Some(mut pending) = pending {
            let tab_id = pending.tab_id.clone();
            let origin = download_origin(&pending.source);
            let retry_id = pending.retry.as_ref().map(|retry| retry.id.clone());
            match start_pending(&mut pending) {
                Ok(false) => PENDING.with(|queue| queue.borrow_mut().push_back(pending)),
                Ok(true) => {}
                Err(error) => {
                    if let Some(id) = retry_id { NATIVE_DOWNLOAD_RUNTIME.with(|runtime| runtime.borrow_mut().store.pending_retries.retain(|pending| pending.id != id)); }
                    download_notice(NativeDownloadNotice { tab_id, id: None, filename: String::new(), origin, outcome: "cancelled".to_string(), message: error, path: None });
                }
            }
        }
        if let Err(error) = dispatch_retries() { download_notice(NativeDownloadNotice { tab_id: RETRY_HOST_ID.to_string(), id: None, filename: String::new(), origin: String::new(), outcome: "cancelled".to_string(), message: error.to_string(), path: None }); }
    }

    pub struct RetrySession { id: String, owner_tab: String }

    impl RetrySession {
        pub fn new(id: &str, tab_id: Option<&str>) -> Result<Self, String> {
            if !ENVIRONMENT.with(|environment| environment.borrow().is_some()) { return Err("No browser profile is available for this download".to_string()); }
            Ok(Self { id: id.to_string(), owner_tab: tab_id.unwrap_or(RETRY_HOST_ID).to_string() })
        }
    }

    fn fail_retries(message: &str) {
        let requests = RETRIES.with(|requests| std::mem::take(&mut *requests.borrow_mut()));
        for request in requests {
            NATIVE_DOWNLOAD_RUNTIME.with(|runtime| { if let Ok(mut runtime) = runtime.try_borrow_mut() { runtime.store.pending_retries.retain(|pending| pending.id != request.id); } });
            download_notice(NativeDownloadNotice { tab_id: request.owner_tab, id: Some(request.id), filename: String::new(), origin: download_origin(&request.url), outcome: "cancelled".to_string(), message: message.to_string(), path: None });
        }
    }

    fn dispatch_retries() -> windows::core::Result<()> {
        if RETRIES.with(|requests| requests.borrow().is_empty()) { return Ok(()); }
        if RETRY_HOST.with(|host| host.borrow().is_none()) {
            if RETRY_HOST_CREATING.replace(true) { return Ok(()); }
            let environment = ENVIRONMENT.with(|environment| environment.borrow().clone()).ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(0x80004005u32 as i32)))?;
            let parent = match create_retry_window() {
                Ok(window) => window,
                Err(error) => { RETRY_HOST_CREATING.set(false); fail_retries(&format!("Could not create browser download window: {error}")); return Err(error); }
            };
            let hwnd = parent.0;
            let parent = Rc::new(RefCell::new(Some(parent)));
            let callback_parent = parent.clone();
            let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |error, controller| {
                RETRY_HOST_CREATING.set(false);
                let parent = callback_parent.borrow_mut().take().ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(0x80004005u32 as i32)))?;
                let controller = match error.and_then(|_| controller.ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(0x80004005u32 as i32)))) {
                    Ok(controller) => controller,
                    Err(error) => { fail_retries(&format!("Could not create browser download host: {error}")); return Ok(()); }
                };
                if !ENVIRONMENT.with(|environment| environment.borrow().is_some()) { unsafe { controller.Close()?; } return Ok(()); }
                let initialized = (|| -> windows::core::Result<ICoreWebView2> {
                    unsafe { controller.SetIsVisible(false)?; }
                    let core = unsafe { controller.CoreWebView2()? };
                    install_core(core.clone(), RETRY_HOST_ID)?;
                    Ok(core)
                })();
                match initialized {
                    Ok(core) => RETRY_HOST.with(|host| *host.borrow_mut() = Some(RetryHost { controller, core, window: parent })),
                    Err(error) => { unsafe { let _ = controller.Close(); } fail_retries(&format!("Could not initialize browser download host: {error}")); }
                }
                Ok(())
            }));
            let result = unsafe { environment.CreateCoreWebView2Controller(hwnd, &handler) };
            if let Err(error) = &result { RETRY_HOST_CREATING.set(false); fail_retries(&format!("Could not create browser download host: {error}")); }
            return result;
        }
        let request = RETRIES.with(|requests| {
            let mut requests = requests.borrow_mut();
            if requests.iter().any(|request| request.dispatched) { return None; }
            let request = requests.first_mut()?;
            request.dispatched = true;
            Some(request.clone())
        });
        if let Some(request) = request {
            let core = RETRY_HOST.with(|host| host.borrow().as_ref().map(|host| host.core.clone())).ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(0x80004005u32 as i32)))?;
            if let Err(error) = unsafe { core.Navigate(&HSTRING::from(request.url.as_str())) } {
                fail_retries(&format!("Could not start browser download retry: {error}"));
                return Err(error);
            }
        }
        Ok(())
    }

    impl BrowserDownloadSession for RetrySession {
        fn supports_interrupted_downloads(&self) -> bool { false }
        fn createInterruptedDownload(&mut self, options: &InterruptedDownloadOptions) -> bool { options.urlChain.first().is_some_and(|url| self.downloadURL(url)) }
        fn downloadURL(&mut self, url: &str) -> bool {
            if !super::super::browser_view::is_allowed_browser_url(url) { return false; }
            RETRIES.with(|requests| {
                let mut requests = requests.borrow_mut();
                if requests.len() >= NATIVE_DOWNLOAD_LIMIT || requests.iter().any(|request| request.id == self.id) { return false; }
                requests.push(RetryTicket { tab_id: RETRY_HOST_ID.to_string(), owner_tab: self.owner_tab.clone(), id: self.id.clone(), url: url.to_string(), expires: Instant::now() + Duration::from_secs(60), dispatched: false });
                true
            })
        }
    }

    pub struct NativeShell;
    impl data::BrowserDownloadShell for NativeShell {
        fn openPath(&mut self, path: &str) -> String {
            let result = unsafe { ShellExecuteW(None, windows::core::w!("open"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
            if result.0 as isize > 32 { String::new() } else { format!("Shell open failed ({})", result.0 as isize) }
        }
        fn showItemInFolder(&mut self, path: &str) {
            let mut item = std::ptr::null_mut();
            let result = unsafe {
                SHParseDisplayName(&HSTRING::from(path), None, &mut item, 0, None)
                    .and_then(|_| SHOpenFolderAndSelectItems(item, None, 0))
            };
            if !item.is_null() { unsafe { CoTaskMemFree(Some(item as *const _)); } }
            if let Err(error) = result { crate::apps::desktop::src::main::diagnostics::log::warn(&format!("Browser download reveal failed: {error}")); }
        }
    }

    pub struct NativeDialogs;
    impl data::BrowserDownloadDialogs for NativeDialogs {
        fn showMessageBox(&mut self, options: &data::MessageBoxOptions) -> i64 {
            let wide = |value: &str| value.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
            let title = wide(&options.title);
            let message = wide(&options.message);
            let detail = wide(&options.detail);
            let labels: Vec<_> = options.buttons.iter().map(|label| wide(label)).collect();
            let buttons: Vec<_> = labels.iter().enumerate().map(|(index, label)| TASKDIALOG_BUTTON { nButtonID: index as i32 + 100, pszButtonText: PCWSTR(label.as_ptr()) }).collect();
            let config = TASKDIALOGCONFIG {
                cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
                dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT,
                pszWindowTitle: PCWSTR(title.as_ptr()), pszMainInstruction: PCWSTR(message.as_ptr()), pszContent: PCWSTR(detail.as_ptr()),
                cButtons: buttons.len() as u32, pButtons: buttons.as_ptr(), nDefaultButton: options.defaultId as i32 + 100,
                ..Default::default()
            };
            let mut selected = 0;
            let shown = unsafe { TaskDialogIndirect(&config, Some(&mut selected), None, None) };
            if shown.is_ok() && selected >= 100 { (selected - 100) as i64 } else { options.cancelId }
        }
    }

    fn take_pending(tab_id: Option<&str>) -> VecDeque<PendingDownload> {
        PENDING.with(|queue| {
            let mut queue = queue.borrow_mut();
            let (removed, retained) = queue.drain(..).partition(|pending| tab_id.is_none_or(|tab| pending.tab_id == tab));
            *queue = retained;
            removed
        })
    }

    pub fn forget_tab(tab_id: &str) {
        let hook = TABS.with(|tabs| tabs.borrow_mut().remove(tab_id));
        drop(hook);
        drop(take_pending(Some(tab_id)));
        RETRIES.with(|requests| requests.borrow_mut().retain(|request| request.tab_id != tab_id));
    }

    pub fn shutdown() {
        let hooks = TABS.with(|tabs| std::mem::take(&mut *tabs.borrow_mut()));
        drop(hooks);
        drop(take_pending(None));
        RETRIES.with(|requests| requests.borrow_mut().clear());
        RESUMING.with(|resuming| resuming.borrow_mut().clear());
        RETRY_HOST_CREATING.set(false);
        let host = RETRY_HOST.with(|host| host.borrow_mut().take());
        drop(host);
        ENVIRONMENT.with(|environment| *environment.borrow_mut() = None);
    }

    pub fn finish_cleanup() {
        let remaining = CLEANUP.with(|queue| queue.borrow_mut().drain(..).collect::<Vec<_>>());
        for mut cleanup in remaining {
            cleanup.notice.message = super::super::browser_view::blocked_partial_remains_message(&cleanup.notice.filename, &cleanup.path, None);
            cleanup.notice.path = Some(cleanup.path);
            download_notice(cleanup.notice);
        }
        ENVIRONMENT.with(|environment| *environment.borrow_mut() = None);
    }
}

#[cfg(test)]
mod native_download_tests {
    use super::*;
    use crate::apps::desktop::src::shared::browser_data_records::{BrowserDownloadRecord, BrowserHistoryEntry};

    struct CommitHost {
        downloads: Rc<RefCell<Vec<BrowserDownloadRecord>>>,
        fail: Rc<Cell<bool>>,
    }

    impl data::BrowserDataHost for CommitHost {
        fn preferences(&self) -> data::BrowserPreferences { data::BrowserPreferences::defaults() }
        fn save_preferences(&self, preferences: &data::BrowserPreferences) { assert!(!preferences.to_ui_state().is_empty()); }
        fn records(&self) -> (Vec<BrowserHistoryEntry>, Vec<BrowserDownloadRecord>) { (Vec::new(), self.downloads.borrow().clone()) }
        fn save_records(&self, history: &[BrowserHistoryEntry], downloads: &[BrowserDownloadRecord]) {
            assert!(history.is_empty());
            if !self.fail.get() { *self.downloads.borrow_mut() = downloads.to_vec(); }
        }
        fn save_records_checked(&self, history: &[BrowserHistoryEntry], downloads: &[BrowserDownloadRecord]) -> Result<(), String> {
            if self.fail.get() { return Err("fixture persistence failure".to_string()); }
            self.save_records(history, downloads);
            Ok(())
        }
        fn downloads_access(&self) -> data::BrowserDownloadsAccess { data::BrowserDownloadsAccess::Granted }
        fn save_downloads_access(&self, access: data::BrowserDownloadsAccess) { assert_eq!(access, self.downloads_access()); }
    }

    #[core::prelude::v1::test]
    fn move_commit_is_acknowledged_only_after_checked_record_persistence() {
        let downloads = Rc::new(RefCell::new(vec![BrowserDownloadRecord {
            id: "record".to_string(), url: "https://example.test/file.bin".to_string(), url_truncated: None, filename: "file.bin".to_string(),
            save_path: Some("source".to_string()), path_truncated: None, state: "completed".to_string(), started_at: 1.0, ended_at: Some(2.0),
            received_bytes: 4.0, total_bytes: 4.0, resume: None,
        }]));
        let fail = Rc::new(Cell::new(true));
        let timers = NativeDownloadTimers::default();
        let mut store = BrowserDataStore::new(CommitHost { downloads: downloads.clone(), fail: fail.clone() }, timers.clone(), data::SystemBrowserDataClock, data::RealBrowserFileSystem);
        store.ensure_records_loaded();
        let mut runtime = NativeDownloadRuntime { store, timers, changed: Rc::new(Cell::new(false)), attribution: DownloadAttribution::new(), visible: Default::default(), files: Default::default(),
            directory: Rc::new(RefCell::new(None)), directory_override: false, moves: HashMap::new(), abandoned_preparations: Default::default(), transaction_acks: HashMap::new(),
            recovering_transactions: false, transaction_recovery_blocked: false, recovery_retry_at: Instant::now(), preparing: Rc::new(Cell::new(0)), closing: true };
        let commit = json!({ "downloadId": "record", "source": "source", "path": "target", "transactionId": "fixture" });
        assert!(runtime.apply_move_commit(&commit).is_err());
        assert!(runtime.transaction_acks.is_empty());
        assert_eq!(downloads.borrow()[0].save_path.as_deref(), Some("source"));
        fail.set(false);
        runtime.apply_move_commit(&commit).unwrap();
        assert_eq!(downloads.borrow()[0].save_path.as_deref(), Some("target"));
        assert_eq!(runtime.transaction_acks.len(), 1);
    }

    #[core::prelude::v1::test]
    fn native_publication_recovery_persists_completion_before_acknowledging_the_journal() {
        let downloads = Rc::new(RefCell::new(vec![BrowserDownloadRecord {
            id: "record".to_string(), url: "https://example.test/file.bin".to_string(), url_truncated: None, filename: "file.bin".to_string(),
            save_path: Some("target".to_string()), path_truncated: None, state: "interrupted".to_string(), started_at: 1.0, ended_at: Some(2.0),
            received_bytes: 2.0, total_bytes: 4.0, resume: None,
        }]));
        let fail = Rc::new(Cell::new(true));
        let timers = NativeDownloadTimers::default();
        let mut store = BrowserDataStore::new(CommitHost { downloads: downloads.clone(), fail: fail.clone() }, timers.clone(), data::SystemBrowserDataClock, data::RealBrowserFileSystem);
        store.ensure_records_loaded();
        let mut runtime = NativeDownloadRuntime { store, timers, changed: Rc::new(Cell::new(false)), attribution: DownloadAttribution::new(), visible: Default::default(), files: Default::default(),
            directory: Rc::new(RefCell::new(None)), directory_override: false, moves: HashMap::new(), abandoned_preparations: Default::default(), transaction_acks: HashMap::new(),
            recovering_transactions: false, transaction_recovery_blocked: false, recovery_retry_at: Instant::now(), preparing: Rc::new(Cell::new(0)), closing: true };
        let committed = json!({ "downloadId": "record", "source": "private-payload", "path": "target", "downloadPublication": true, "transactionId": "fixture", "identity": { "stats": { "size": 4 } } });
        assert!(runtime.apply_move_commit(&committed).is_err());
        assert!(runtime.transaction_acks.is_empty());
        assert_eq!(downloads.borrow()[0].state, "interrupted");
        fail.set(false);
        runtime.apply_move_commit(&committed).unwrap();
        let saved = &downloads.borrow()[0];
        assert_eq!(saved.state, "completed");
        assert_eq!(saved.received_bytes, 4.0);
        assert_eq!(saved.total_bytes, 4.0);
        assert!(saved.resume.is_none());
        assert_eq!(runtime.transaction_acks.len(), 1);
    }

    #[core::prelude::v1::test]
    fn asynchronous_preparations_reserve_and_release_the_last_download_slot() {
        let preparing = Rc::new(Cell::new(0));
        let first = DownloadAdmission::reserve(63, &preparing).unwrap();
        assert_eq!(preparing.get(), 1);
        assert!(DownloadAdmission::reserve(63, &preparing).is_err());
        drop(first);
        assert_eq!(preparing.get(), 0);
        let retry = DownloadAdmission::reserve(63, &preparing).unwrap();
        assert!(DownloadAdmission::reserve(64, &preparing).is_err());
        drop(retry);
        assert_eq!(preparing.get(), 0);
    }

    #[core::prelude::v1::test]
    fn native_preferences_reject_invalid_limits_and_preserve_explicit_unlimited() {
        assert_eq!(native_preferences_patch(&json!({})).unwrap().agentDownloadLimitBytes, None);
        assert_eq!(native_preferences_patch(&json!({ "agentDownloadLimitBytes": null })).unwrap().agentDownloadLimitBytes, Some(None));
        assert_eq!(native_preferences_patch(&json!({ "agentDownloadLimitBytes": 1024 })).unwrap().agentDownloadLimitBytes, Some(Some(1024)));
        for value in [json!(false), json!("1024"), json!(0), json!(-1), json!(1.5), json!(9_007_199_254_740_992_i64)] {
            assert!(native_preferences_patch(&json!({ "agentDownloadLimitBytes": value })).is_err());
        }
        assert!(native_preferences_patch(&json!({ "agentControl": null })).is_err());
        assert!(native_preferences_patch(&json!({ "customUserAgent": 7 })).is_err());
    }

    #[core::prelude::v1::test]
    fn native_legacy_preferences_migrate_without_replacing_canonical_settings() {
        let legacy = json!({ "askWhereToSave": false, "agentDownloadLimitBytes": 1024, "agentControl": false, "agentDownloadDirectory": "D:/downloads" });
        let migrated = native_preferences_from_legacy(&json!({ "browserAgentControl": true, "browserAgentDownloadLimitBytes": 4096 }), &legacy).unwrap();
        assert!(migrated.agentControl);
        assert!(!migrated.askWhereToSave);
        assert_eq!(migrated.agentDownloadLimitBytes, Some(Some(4096)));
        assert_eq!(migrated.agentDownloadDirectory.as_deref(), Some("D:/downloads"));
        assert!(native_preferences_from_legacy(&Value::Object(migrated.to_ui_state()), &legacy).is_none());
        let invalid = native_preferences_from_legacy(&json!({}), &json!({ "agentDownloadLimitBytes": "unlimited" })).unwrap();
        assert_eq!(invalid.agentDownloadLimitBytes, None);
    }

    #[cfg(windows)]
    #[core::prelude::v1::test]
    fn webview2_destinations_normalize_mixed_windows_separators() {
        assert_eq!(native_download_destination("D:/downloads\\report.bin").unwrap(), "D:\\downloads\\report.bin");
        assert_eq!(native_download_destination(r"\\server\share/report.bin").unwrap(), r"\\server\share\report.bin");
        assert!(native_download_destination("D:report.bin").is_err());
        assert!(native_download_destination("report.bin").is_err());
        assert!(native_download_destination("D:\\bad\0path").is_err());
    }

    #[core::prelude::v1::test]
    fn native_download_sources_restrict_blob_origin_and_strip_url_credentials() {
        assert!(safe_download_url("https://example.test/file.zip", "https://example.test/page"));
        assert!(safe_download_url("blob:https://example.test/id", "https://example.test/page"));
        assert!(!safe_download_url("blob:https://other.test/id", "https://example.test/page"));
        for url in ["file:///tmp/file.zip", "javascript:alert(1)", "data:text/plain,x", "blob:null/id"] {
            assert!(!safe_download_url(url, "https://example.test/page"));
        }
        assert_eq!(public_download_url("https://user:example-password@example.test/file.zip"), "https://example.test/file.zip");
        assert_eq!(public_download_url("blob:https://user:example-password@example.test/object"), "blob:https://example.test/object");
        assert_eq!(download_origin("https://user:example-password@example.test/page?q=1"), "https://example.test");
    }

    #[core::prelude::v1::test]
    fn agent_download_attribution_survives_release_until_a_real_user_action() {
        let mut attribution = DownloadAttribution::new();
        assert!(attribution.agent_attributed("tab", 0.0, true));
        assert!(attribution.agent_attributed("tab", 120_000.0, false));
        attribution.attribute_to_user("tab", 120_001.0);
        assert!(!attribution.agent_attributed("tab", 120_002.0, false));
        assert!(!attribution.agent_attributed("tab", 180_002.0, false));
        attribution.agent_action("tab");
        assert!(attribution.agent_attributed("tab", 180_003.0, true));
        attribution.attribute_to_user("tab", 200_000.0);
        assert!(!attribution.agent_attributed("tab", 200_001.0, true));
        attribution.agent_action("tab");
        assert!(attribution.agent_attributed("tab", 200_002.0, true));
        assert!(attribution.agent_attributed("tab", 200_003.0, false));
        attribution.attribute_to_user("other-tab", 200_004.0);
        assert!(attribution.agent_attributed("tab", 200_005.0, false));
        let controls = include_str!("../../renderer/components/browser/BrowserControlBridge.rs");
        let release = controls.split("pub fn browser_control_clear_tab_control(").nth(1).unwrap().split("pub fn browser_control_forget_tabs(").next().unwrap();
        assert!(!release.contains("native_download_attribute_user("));
        assert!(controls.contains("native_download_attribute_agent(tab_id)"));
        assert!(controls.contains("BrowserControlUiAction::TakeOver"));
    }

    #[core::prelude::v1::test]
    fn native_resume_admission_reuses_the_original_operation_before_claiming_a_retry() {
        let source = include_str!("native-downloads.rs");
        let callback = source.split("download_core.add_DownloadStarting(").nth(1).unwrap().split("TABS.with(").next().unwrap();
        assert!(callback.find("OPERATIONS.with(").unwrap() < callback.find("RETRIES.with(").unwrap());
        assert!(callback.contains("native_download_destination(&path)"));
        assert!(callback.contains("refresh(&operation, &owner.state, true)"));
        assert!(callback.contains("take_resume_owner(core_key, &operation, &args)"));
        assert!(callback.contains("bind_operation(&owner, operation.clone())"));
        let binding = source.split("fn bind_operation(").nth(1).unwrap().split("fn refresh(").next().unwrap();
        assert!(binding.contains("Rc::downgrade(owner)"));
        assert!(binding.contains("owner.binding.replace("));
        assert!(binding.contains("drop(previous)"));
        assert!(binding.contains("settle_resume(&owner, &operation)"));
        let settled = source.split("fn settle_resume(").nth(1).unwrap().split("fn bind_operation(").next().unwrap();
        assert!(settled.contains("received > owner.state.borrow().received"));
        assert!(settled.contains("Rc::ptr_eq(&candidate, owner)"));
        let disposal = source.split("impl Drop for OperationBinding").nth(1).unwrap().split("struct OperationOwner").next().unwrap();
        assert!(disposal.contains("OPERATIONS.try_with("));
        assert!(disposal.contains("remove_BytesReceivedChanged"));
        assert!(disposal.contains("remove_StateChanged"));
    }

    #[core::prelude::v1::test]
    fn native_download_capabilities_publish_the_platform_policy() {
        let capabilities = native_download_capabilities_value();
        let supported = cfg!(any(target_os = "windows", target_os = "macos", target_os = "linux"));
        assert_eq!(capabilities["downloads"], supported);
        assert_eq!(capabilities["downloadRetry"], supported);
        assert_eq!(capabilities["downloadPolicy"], if supported { "guarded" } else { "blocked-unsupported-platform" });
    }

    #[core::prelude::v1::test]
    fn native_platform_backends_share_admission_and_preserve_native_request_contexts() {
        let macos = include_str!("native-download-macos.rs");
        let linux = include_str!("native-download-linux.rs");
        let common = include_str!("native-download-platform.rs");
        let spool = include_str!("native-download-spool.rs");
        for backend in [macos, linux] {
            assert!(backend.contains("platform_common::enqueue("));
            assert!(backend.contains("impl Transfer for"));
            assert!(backend.contains("fn reconcile_archives("));
            assert!(backend.contains("fn forget_record("));
        }
        assert!(macos.contains("resumeDownloadFromResumeData_completionHandler"));
        assert!(macos.contains("forwardingTargetForSelector:"));
        assert!(macos.contains("std::ptr::eq(&**operation, download)"));
        assert!(macos.contains("state.resuming = true"));
        assert!(macos.contains("download:didReceiveAuthenticationChallenge:completionHandler:"));
        assert!(macos.contains("\"expectedTarget\": current.identity"));
        assert!(linux.contains("GtkWebView::with_related_view(&profile)"));
        assert!(linux.contains("headers.replace(\"If-Range\", validator)"));
        assert!(linux.contains("request_view = Some(request.view)"));
        assert!(linux.contains("fn network_resumable("));
        assert!(linux.contains("(!state.source_complete && !network_resumable(&state))"));
        assert!(linux.contains("fn cancel_requests("));
        assert!(spool.contains("Browser download partial contents changed"));
        assert!(common.contains("persist_download_transaction()"));
        let finalizer = common.split("fn finalize_owner(").nth(1).unwrap().split("fn flush_finalizing(").next().unwrap();
        assert!(finalizer.find("persist_download_transaction()").unwrap() < finalizer.find(".finalize()").unwrap());
        assert!(common.contains("flush_finalizing(true)"));
        let pending_drop = common.split("impl Drop for Pending").nth(1).unwrap().split("struct Cleanup").next().unwrap();
        assert!(pending_drop.contains("if self.retry_id.is_some() { self.owner.transfer.borrow_mut().shutdown(); }"));
        let enqueue = common.split("pub(super) fn enqueue(").nth(1).unwrap().split("struct Item(").next().unwrap();
        assert!(enqueue.contains("if retry_id.is_some() { transfer.shutdown(); } else { transfer.cancel(); }"));
        assert!(common.contains("DownloadAdmission::reserve("));
        assert!(common.contains("platform_host::reconcile_archives(keep)"));
        assert!(spool.contains(".wkdownload"));
        assert!(spool.contains("if !complete_before_read { continue; }"));
        assert!(spool.contains("while status.writing && !status.terminal"));
        assert!(spool.contains("check_output_path(target, &output)"));
    }

    #[core::prelude::v1::test]
    fn retry_host_is_profile_scoped_and_does_not_choose_a_user_tab() {
        let source = include_str!("native-downloads.rs");
        let dispatch = source.split("fn dispatch_retries() ->").nth(1).unwrap().split("impl BrowserDownloadSession for RetrySession").next().unwrap();
        assert!(dispatch.contains("ENVIRONMENT.with("));
        assert!(dispatch.contains("CreateCoreWebView2Controller("));
        assert!(dispatch.contains("controller.SetIsVisible(false)"));
        assert!(dispatch.contains("RETRY_HOST.with("));
        assert!(!dispatch.contains("TABS.with("));
        let session = source.split("impl RetrySession {").nth(1).unwrap().split("fn fail_retries(").next().unwrap();
        assert!(!session.contains("TABS.with("));
    }

    #[core::prelude::v1::test]
    fn native_download_timer_handles_are_released_after_repeated_rearming() {
        let timers = NativeDownloadTimers::default();
        for _ in 0..1000 {
            let handle = timers.set_timeout(200);
            assert_eq!(timers.due.borrow().len(), 1);
            timers.clear_timeout(handle);
            assert!(timers.due.borrow().is_empty());
        }
        assert_eq!(timers.next.get(), 1000);
    }

    #[core::prelude::v1::test]
    fn production_browser_constructors_and_consumers_use_native_download_pipeline() {
        let app = include_str!("../../renderer/App.rs");
        let tabs = include_str!("../../renderer/components/browser/PanelBrowserTab.rs");
        let button = include_str!("../../renderer/components/browser/BrowserDownloadButton.rs");
        let settings = include_str!("../../renderer/components/browser/BrowserSettingsTab.rs");
        let bridge = include_str!("browser-host-bridge.rs");
        assert_eq!(app.matches("build_browser_webview(").count(), 1);
        assert_eq!(tabs.matches("build_browser_webview(").count(), 2);
        assert!(!app.contains("WebView::build(browser_webview_builder("));
        assert!(!tabs.contains("WebView::build(browser_webview_builder("));
        assert!(app.contains("self.browser_download_tick(cx)"));
        assert!(app.find("pub _browser_native_lifecycle: NativeBrowserLifecycle").unwrap() < app.find("pub browser_view: Option<Entity<WebView>>").unwrap());
        assert!(app.contains("_browser_native_lifecycle: NativeBrowserLifecycle,"));
        for source in [button, settings, bridge] { assert!(source.contains("native_download_items_value()")); }
        assert!(button.contains("native_download_control(id, kind,"));
        assert!(button.contains("native_download_open(id,"));
        assert!(settings.contains("native_download_open(id, action,"));
        assert!(settings.contains("native_download_control(id, action, None)"));
        assert!(settings.contains("native_download_snapshot_value()"));
        assert!(settings.contains("native_download_update_preferences(&value)"));
        let controls = include_str!("../../renderer/components/browser/BrowserControlBridge.rs");
        assert!(controls.contains("native_download_move(&download_id,"));
        assert!(!controls.contains("std::fs::rename(&source, &dest)"));
        assert!(button.contains("notice.outcome == \"moved\""));
        assert!(button.contains("record[\"files\"] = json!([path])"));
    }
}
