//! Port of apps/desktop/src/renderer/lib/browserDownloads.ts (pure helpers).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::apps::desktop::src::shared::browser_download_status::{
    download_time_left_ms, download_time_left_parts, format_download_bytes, DownloadTimeUnit,
};
use crate::packages::app_core::src::lib::format_zoned_date_time::local_civil_from_unix_secs;

pub const BROWSER_DOWNLOAD_RETENTION_MS: f64 = 60.0 * 60_000.0;
pub const BROWSER_DOWNLOAD_BUBBLE_LIMIT: usize = 8;
pub const BROWSER_DOWNLOAD_AUTO_CLOSE_MS: f64 = 5_000.0;

pub type BrowserDownloadTranslate<'a> =
    dyn Fn(&str, &[(&str, String)], Option<f64>) -> String + 'a;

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
    pub pausable: Option<bool>,
    pub retryable: Option<bool>,
    pub retry_mode: Option<String>,
    pub speed: Option<f64>,
}

pub fn is_paused_download(entry: &BrowserDownloadItem) -> bool {
    entry.state == "progressing" && entry.resumable == Some(true)
}

pub fn can_pause_download(entry: &BrowserDownloadItem) -> bool {
    entry.active == Some(true) && entry.state == "progressing" && entry.resumable != Some(true) && entry.pausable != Some(false)
}

pub fn can_resume_download(entry: &BrowserDownloadItem) -> bool {
    entry.active == Some(true) && entry.resumable == Some(true)
}

pub fn can_cancel_download(entry: &BrowserDownloadItem) -> bool {
    entry.active == Some(true)
}

fn is_web_url(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let rest = if let Some(rest) = lower.strip_prefix("https://") {
        rest
    } else if let Some(rest) = lower.strip_prefix("http://") {
        rest
    } else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !host.chars().any(char::is_whitespace)
}

pub fn can_copy_download_link(entry: &BrowserDownloadItem) -> bool {
    !entry.url.is_empty() && entry.url_truncated != Some(true)
}

pub fn can_retry_download(entry: &BrowserDownloadItem) -> bool {
    entry.state == "interrupted"
        && entry.active != Some(true)
        && entry.retryable != Some(false)
        && (entry.retry_mode.as_deref() == Some("resume") || can_copy_download_link(entry) && is_web_url(&entry.url))
}

pub fn can_open_download(entry: &BrowserDownloadItem) -> bool {
    entry.state == "completed"
        && entry.save_path.is_some()
        && entry.path_truncated != Some(true)
        && entry.file_missing != Some(true)
}

pub fn can_remove_download(entry: &BrowserDownloadItem) -> bool {
    entry.state != "progressing" && entry.active != Some(true)
}

pub fn is_deleted_download(entry: &BrowserDownloadItem) -> bool {
    entry.state == "completed"
        && entry.path_truncated != Some(true)
        && entry.file_missing == Some(true)
}

pub fn download_progress(entry: &BrowserDownloadItem) -> Option<f64> {
    if entry.total_bytes > 0.0 {
        Some((entry.received_bytes / entry.total_bytes).min(1.0))
    } else {
        None
    }
}

pub fn format_download_time(value: f64, _locale: &str) -> String {
    if !value.is_finite() || value.abs() > 8.64e15 {
        return "—".to_string();
    }
    let secs = (value / 1000.0).floor() as i64;
    let (_, _, _, hour, minute) = local_civil_from_unix_secs(secs);
    format!("{hour:02}:{minute:02}")
}

fn time_left_unit_key(unit: DownloadTimeUnit) -> &'static str {
    match unit {
        DownloadTimeUnit::Seconds => "seconds",
        DownloadTimeUnit::Minutes => "minutes",
        DownloadTimeUnit::Hours => "hours",
        DownloadTimeUnit::Days => "days",
    }
}

fn js_num(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

fn format_time_left(t: &BrowserDownloadTranslate, ms: f64) -> String {
    let parts = download_time_left_parts(ms);
    let count = parts.count;
    t(
        &format!("browser.downloads.timeLeft.{}", time_left_unit_key(parts.unit)),
        &[("n", js_num(count))],
        Some(count),
    )
}

pub fn download_progress_status(
    t: &BrowserDownloadTranslate,
    entry: &BrowserDownloadItem,
) -> String {
    let progress = if entry.total_bytes > 0.0 {
        t(
            "browser.downloads.status.size",
            &[
                ("received", format_download_bytes(entry.received_bytes)),
                ("total", format_download_bytes(entry.total_bytes)),
            ],
            None,
        )
    } else {
        format_download_bytes(entry.received_bytes)
    };
    if is_paused_download(entry) {
        return t("browser.downloads.status.paused", &[("progress", progress)], None);
    }
    let left = download_time_left_ms(entry.received_bytes, entry.total_bytes, entry.speed);
    let status = match left {
        None => progress,
        Some(ms) => t(
            "browser.downloads.status.timeLeft",
            &[("progress", progress), ("time", format_time_left(t, ms))],
            None,
        ),
    };
    if entry.speed.map(|speed| speed > 0.0).unwrap_or(false) {
        t(
            "browser.downloads.status.speed",
            &[
                ("speed", format!("{}/s", format_download_bytes(entry.speed.unwrap_or(0.0)))),
                ("status", status),
            ],
            None,
        )
    } else {
        status
    }
}

pub fn download_state_label(t: &BrowserDownloadTranslate, entry: &BrowserDownloadItem) -> String {
    if is_deleted_download(entry) {
        t("browser.downloads.fileMissing", &[], None)
    } else {
        t(&format!("browser.downloads.{}", entry.state), &[], None)
    }
}

pub fn download_status(
    t: &BrowserDownloadTranslate,
    entry: &BrowserDownloadItem,
    locale: &str,
) -> String {
    if entry.state == "progressing" {
        return download_progress_status(t, entry);
    }
    let size = if entry.state == "completed" && entry.total_bytes > 0.0 {
        format!(" · {}", format_download_bytes(entry.total_bytes))
    } else {
        String::new()
    };
    format!(
        "{}{} · {}",
        download_state_label(t, entry),
        size,
        format_download_time(entry.started_at, locale)
    )
}

pub fn download_bubble_status(
    t: &BrowserDownloadTranslate,
    entry: &BrowserDownloadItem,
) -> String {
    if entry.state == "progressing" {
        return download_progress_status(t, entry);
    }
    if entry.state == "completed" && !is_deleted_download(entry) {
        return format_download_bytes(if entry.total_bytes > 0.0 {
            entry.total_bytes
        } else {
            entry.received_bytes
        });
    }
    download_state_label(t, entry)
}

pub fn is_download_in_progress(entry: &BrowserDownloadItem) -> bool {
    entry.state == "progressing"
}

pub fn download_activity_at(entry: &BrowserDownloadItem, ended_at: &HashMap<String, f64>) -> f64 {
    entry
        .started_at
        .max(entry.ended_at.unwrap_or(0.0))
        .max(ended_at.get(&entry.id).copied().unwrap_or(0.0))
}

pub fn recent_browser_downloads(
    items: &[BrowserDownloadItem],
    ended_at: &HashMap<String, f64>,
    now: f64,
    retention_ms: Option<f64>,
) -> Vec<BrowserDownloadItem> {
    let retention_ms = retention_ms.unwrap_or(BROWSER_DOWNLOAD_RETENTION_MS);
    let mut recent: Vec<BrowserDownloadItem> = items
        .iter()
        .filter(|entry| {
            is_download_in_progress(entry)
                || entry.active == Some(true)
                || now - download_activity_at(entry, ended_at) < retention_ms
        })
        .cloned()
        .collect();
    recent.sort_by(|a, b| {
        download_activity_at(b, ended_at)
            .partial_cmp(&download_activity_at(a, ended_at))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.started_at.partial_cmp(&a.started_at).unwrap_or(std::cmp::Ordering::Equal))
    });
    recent
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrowserDownloadAggregate {
    pub active: bool,
    pub value: Option<f64>,
}

pub fn aggregate_browser_download_progress(
    items: &[BrowserDownloadItem],
) -> BrowserDownloadAggregate {
    let running: Vec<&BrowserDownloadItem> = items
        .iter()
        .filter(|entry| is_download_in_progress(entry))
        .collect();
    if running.is_empty() {
        return BrowserDownloadAggregate { active: false, value: None };
    }
    if running
        .iter()
        .any(|entry| entry.total_bytes <= 0.0 && !is_paused_download(entry))
    {
        return BrowserDownloadAggregate { active: true, value: None };
    }
    let total: f64 = running.iter().map(|entry| entry.total_bytes).sum();
    let received: f64 = running
        .iter()
        .map(|entry| entry.received_bytes.min(entry.total_bytes))
        .sum();
    BrowserDownloadAggregate {
        active: true,
        value: Some(if total > 0.0 { received / total } else { 0.0 }),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrowserDownloadIndicator {
    pub ring: bool,
    pub indeterminate: bool,
    pub pct: f64,
}

pub fn browser_download_indicator(progress: BrowserDownloadAggregate) -> BrowserDownloadIndicator {
    if !progress.active {
        return BrowserDownloadIndicator { ring: false, indeterminate: false, pct: 0.0 };
    }
    match progress.value {
        None => BrowserDownloadIndicator { ring: true, indeterminate: true, pct: 0.0 },
        Some(value) => BrowserDownloadIndicator {
            ring: true,
            indeterminate: false,
            pct: value.min(1.0).max(0.0) * 100.0,
        },
    }
}

pub fn has_unseen_browser_downloads(
    items: &[BrowserDownloadItem],
    ended_at: &HashMap<String, f64>,
    seen_at: f64,
) -> bool {
    items
        .iter()
        .any(|entry| download_activity_at(entry, ended_at) > seen_at)
}

pub fn next_browser_download_expiry(
    items: &[BrowserDownloadItem],
    ended_at: &HashMap<String, f64>,
    now: f64,
    retention_ms: Option<f64>,
) -> Option<f64> {
    let retention_ms = retention_ms.unwrap_or(BROWSER_DOWNLOAD_RETENTION_MS);
    let mut next: Option<f64> = None;
    for entry in items {
        if is_download_in_progress(entry) || entry.active == Some(true) {
            continue;
        }
        let expiry = download_activity_at(entry, ended_at) + retention_ms;
        if expiry > now && next.map(|value| expiry < value).unwrap_or(true) {
            next = Some(expiry);
        }
    }
    next
}

pub fn finished_browser_downloads(
    previous: &[BrowserDownloadItem],
    next: &[BrowserDownloadItem],
) -> Vec<BrowserDownloadItem> {
    let live: BTreeMap<String, String> = previous
        .iter()
        .filter(|entry| is_download_in_progress(entry) || entry.active == Some(true))
        .map(|entry| (entry.id.clone(), entry.state.clone()))
        .collect();
    next.iter()
        .filter(|entry| {
            live.get(&entry.id)
                .map(|state| !is_download_in_progress(entry) && state != &entry.state)
                .unwrap_or(false)
        })
        .cloned()
        .collect()
}

pub fn started_browser_downloads(
    previous: &[BrowserDownloadItem],
    next: &[BrowserDownloadItem],
) -> Vec<BrowserDownloadItem> {
    let running: BTreeSet<String> = previous
        .iter()
        .filter(|entry| is_download_in_progress(entry))
        .map(|entry| entry.id.clone())
        .collect();
    next.iter()
        .filter(|entry| is_download_in_progress(entry) && !running.contains(&entry.id))
        .cloned()
        .collect()
}

#[derive(Default, Debug, Clone)]
pub struct BrowserDownloadsWatch {
    owners: BTreeSet<u64>,
}

impl BrowserDownloadsWatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, owner: u64, watch: bool) -> bool {
        if watch {
            self.owners.insert(owner);
        } else {
            self.owners.remove(&owner);
        }
        !self.owners.is_empty()
    }

    pub fn watcher_count(&self) -> usize {
        self.owners.len()
    }
}

pub trait BrowserDownloadsBridge: Send {
    fn browser_watch_downloads(&mut self, watch: bool);
    fn browser_get_downloads(&mut self) -> Result<Vec<BrowserDownloadItem>, String>;
    fn on_browser_downloads(
        &mut self,
        callback: Box<dyn Fn(Vec<BrowserDownloadItem>) + Send>,
    ) -> Box<dyn Fn() + Send>;
}

pub struct DesktopBrowserDownloadsBridge {
    items: std::sync::Arc<std::sync::Mutex<Vec<BrowserDownloadItem>>>,
    listeners: std::sync::Arc<std::sync::Mutex<Vec<(u64, Box<dyn Fn(Vec<BrowserDownloadItem>) + Send>)>>>,
    next_id: std::sync::atomic::AtomicU64,
    pub watching: bool,
}

impl Default for DesktopBrowserDownloadsBridge {
    fn default() -> Self {
        Self {
            items: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            listeners: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            next_id: std::sync::atomic::AtomicU64::new(1),
            watching: false,
        }
    }
}

impl DesktopBrowserDownloadsBridge {
    pub fn set_items(&self, next: Vec<BrowserDownloadItem>) {
        if let Ok(mut items) = self.items.lock() {
            *items = next.clone();
        }
        if let Ok(list) = self.listeners.lock() {
            for (_, cb) in list.iter() {
                cb(next.clone());
            }
        }
    }
}

impl BrowserDownloadsBridge for DesktopBrowserDownloadsBridge {
    fn browser_watch_downloads(&mut self, watch: bool) {
        self.watching = watch;
    }

    fn browser_get_downloads(&mut self) -> Result<Vec<BrowserDownloadItem>, String> {
        Ok(self.items.lock().map(|g| g.clone()).unwrap_or_default())
    }

    fn on_browser_downloads(
        &mut self,
        callback: Box<dyn Fn(Vec<BrowserDownloadItem>) + Send>,
    ) -> Box<dyn Fn() + Send> {
        let id = self.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut list) = self.listeners.lock() {
            list.push((id, callback));
        }
        let listeners = self.listeners.clone();
        Box::new(move || {
            if let Ok(mut list) = listeners.lock() {
                list.retain(|(existing, _)| *existing != id);
            }
        })
    }
}

fn bridge_slot() -> &'static std::sync::Mutex<Option<Box<dyn BrowserDownloadsBridge + Send>>> {
    static BRIDGE: std::sync::OnceLock<std::sync::Mutex<Option<Box<dyn BrowserDownloadsBridge + Send>>>> =
        std::sync::OnceLock::new();
    BRIDGE.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn set_browser_downloads_bridge(bridge: Option<Box<dyn BrowserDownloadsBridge + Send>>) {
    *bridge_slot().lock().unwrap() = bridge;
}

fn watch_owners() -> &'static std::sync::Mutex<BTreeSet<u64>> {
    static OWNERS: std::sync::OnceLock<std::sync::Mutex<BTreeSet<u64>>> = std::sync::OnceLock::new();
    OWNERS.get_or_init(|| std::sync::Mutex::new(BTreeSet::new()))
}

pub fn browser_downloads_watch_active() -> bool {
    !watch_owners().lock().unwrap().is_empty()
}

pub fn set_browser_downloads_watch(owner: u64, watch: bool) -> bool {
    {
        let mut owners = watch_owners().lock().unwrap();
        if watch {
            owners.insert(owner);
        } else {
            owners.remove(&owner);
        }
    }
    let active = browser_downloads_watch_active();
    if let Some(bridge) = bridge_slot().lock().unwrap().as_mut() {
        bridge.browser_watch_downloads(active);
    }
    active
}

fn downloads_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

#[derive(Default)]
pub struct SharedDownloads {
    pub items: Vec<BrowserDownloadItem>,
    pub ended_at: HashMap<String, f64>,
    pub seen_at: f64,
    pub now: f64,
    pub completion: u64,
    pub users: i64,
    pub owner: u64,
    pub revision: u64,
    pub off: Option<Box<dyn Fn() + Send>>,
    pub timer_due: Option<f64>,
}

impl SharedDownloads {
    pub fn new(now: f64) -> Self {
        Self { seen_at: now, now, ..Default::default() }
    }

    pub fn adopt(&mut self, next: Vec<BrowserDownloadItem>, now: f64) {
        let finished = finished_browser_downloads(&self.items, &next);
        let known: BTreeSet<String> = next.iter().map(|entry| entry.id.clone()).collect();
        let mut ended_at: HashMap<String, f64> = self
            .ended_at
            .iter()
            .filter(|(id, _)| known.contains(*id))
            .map(|(id, at)| (id.clone(), *at))
            .collect();
        for entry in &finished {
            ended_at.insert(entry.id.clone(), now);
        }
        let previous: BTreeSet<String> = self.items.iter().map(|entry| entry.id.clone()).collect();
        for entry in started_browser_downloads(&self.items, &next) {
            if previous.contains(&entry.id) {
                ended_at.insert(entry.id.clone(), now);
            } else {
                ended_at.remove(&entry.id);
            }
        }
        self.ended_at = ended_at;
        self.items = next;
        if finished.iter().any(|entry| entry.state == "completed") {
            self.completion += 1;
        }
        self.schedule_expiry(now);
    }

    pub fn schedule_expiry(&mut self, now: f64) {
        self.now = now;
        let next = next_browser_download_expiry(&self.items, &self.ended_at, now, None);
        self.timer_due = next.map(|next| now + 1_000.0_f64.max(next - now + 50.0));
    }

    pub fn recent(&self) -> Vec<BrowserDownloadItem> {
        recent_browser_downloads(&self.items, &self.ended_at, self.now, None)
    }

    pub fn progress(&self) -> BrowserDownloadAggregate {
        aggregate_browser_download_progress(&self.items)
    }

    pub fn unseen(&self) -> bool {
        has_unseen_browser_downloads(&self.recent(), &self.ended_at, self.seen_at)
    }

    pub fn visible(&self) -> bool {
        !self.recent().is_empty()
    }

    pub fn mark_seen(&mut self, now: f64) {
        self.seen_at = now;
    }

    pub fn refresh_done(&mut self, revision: u64, next: Option<Vec<BrowserDownloadItem>>, now: f64) -> bool {
        if self.revision == revision {
            if let Some(next) = next {
                self.adopt(next, now);
                return true;
            }
        }
        false
    }
}

fn shared_slot() -> &'static std::sync::Mutex<Option<std::sync::Arc<std::sync::Mutex<SharedDownloads>>>> {
    static SHARED: std::sync::OnceLock<std::sync::Mutex<Option<std::sync::Arc<std::sync::Mutex<SharedDownloads>>>>> =
        std::sync::OnceLock::new();
    SHARED.get_or_init(|| std::sync::Mutex::new(None))
}

fn shared_state() -> Option<std::sync::Arc<std::sync::Mutex<SharedDownloads>>> {
    shared_slot().lock().unwrap().clone()
}

static NEXT_DOWNLOADS_OWNER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub struct BrowserDownloadsLease {
    owner: u64,
    released: bool,
}

impl BrowserDownloadsLease {
    pub fn items(&self) -> Vec<BrowserDownloadItem> {
        shared_state().map(|s| s.lock().unwrap().items.clone()).unwrap_or_default()
    }

    pub fn recent(&self) -> Vec<BrowserDownloadItem> {
        shared_state().map(|s| s.lock().unwrap().recent()).unwrap_or_default()
    }

    pub fn progress(&self) -> BrowserDownloadAggregate {
        shared_state()
            .map(|s| s.lock().unwrap().progress())
            .unwrap_or(BrowserDownloadAggregate { active: false, value: None })
    }

    pub fn unseen(&self) -> bool {
        shared_state().map(|s| s.lock().unwrap().unseen()).unwrap_or(false)
    }

    pub fn visible(&self) -> bool {
        shared_state().map(|s| s.lock().unwrap().visible()).unwrap_or(false)
    }

    pub fn completion(&self) -> u64 {
        shared_state().map(|s| s.lock().unwrap().completion).unwrap_or(0)
    }

    pub fn mark_seen(&self) {
        if let Some(state) = shared_state() {
            let mut guard = state.lock().unwrap();
            guard.mark_seen(downloads_now());
        }
    }

    pub fn refresh(&self) -> bool {
        let Some(state) = shared_state() else { return false; };
        let revision = state.lock().unwrap().revision;
        let next = {
            let mut guard = bridge_slot().lock().unwrap();
            guard.as_mut().and_then(|bridge| bridge.browser_get_downloads().ok())
        };
        let changed = {
            let mut guard = state.lock().unwrap();
            guard.refresh_done(revision, next, downloads_now())
        };
        changed
    }

    pub fn release(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        let mut slot = shared_slot().lock().unwrap();
        let Some(state) = slot.clone() else { return; };
        let teardown = {
            let mut shared = state.lock().unwrap();
            shared.users -= 1;
            if shared.users > 0 {
                return;
            }
            let off = shared.off.take();
            let owner = shared.owner;
            shared.timer_due = None;
            Some((off, owner))
        };
        if let Some((off, owner)) = teardown {
            *slot = None;
            drop(slot);
            if let Some(off) = off {
                off();
            }
            set_browser_downloads_watch(owner, false);
        }
    }
}

impl Drop for BrowserDownloadsLease {
    fn drop(&mut self) {
        self.release();
    }
}

pub fn use_browser_downloads() -> BrowserDownloadsLease {
    let (state, created) = {
        let mut slot = shared_slot().lock().unwrap();
        match slot.clone() {
            Some(state) => (state, false),
            None => {
                let owner = NEXT_DOWNLOADS_OWNER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut shared = SharedDownloads::new(downloads_now());
                shared.owner = owner;
                shared.users = 1;
                let state = std::sync::Arc::new(std::sync::Mutex::new(shared));
                *slot = Some(state.clone());
                (state, true)
            }
        }
    };
    if created {
        let owner = state.lock().unwrap().owner;
        let mut registered = false;
        {
            let mut guard = bridge_slot().lock().unwrap();
            if let Some(bridge) = guard.as_mut() {
                let callback_state = state.clone();
                let off = bridge.on_browser_downloads(Box::new(move |next| {
                    let mut shared = callback_state.lock().unwrap();
                    shared.revision += 1;
                    shared.adopt(next, downloads_now());
                }));
                state.lock().unwrap().off = Some(off);
                registered = true;
            }
        }
        if registered {
            set_browser_downloads_watch(owner, true);
        }
    } else {
        state.lock().unwrap().users += 1;
    }
    let owner = state.lock().unwrap().owner;
    BrowserDownloadsLease { owner, released: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn entry(id: &str, state: &str) -> BrowserDownloadItem {
        BrowserDownloadItem {
            id: id.to_string(),
            url: "https://example.com/file.zip".to_string(),
            url_truncated: None,
            filename: "file.zip".to_string(),
            save_path: Some("/tmp/file.zip".to_string()),
            path_truncated: None,
            state: state.to_string(),
            started_at: 1000.0,
            ended_at: None,
            received_bytes: 500.0,
            total_bytes: 1000.0,
            file_missing: None,
            active: None,
            resumable: None,
            pausable: None,
            retryable: None,
            retry_mode: None,
            speed: Some(100.0),
        }
    }

    fn translate(key: &str, params: &[(&str, String)], plural: Option<f64>) -> String {
        let mut out = key.to_string();
        if !params.is_empty() {
            out.push('(');
            out.push_str(
                &params
                    .iter()
                    .map(|(name, value)| format!("{name}={value}"))
                    .collect::<Vec<_>>()
                    .join(","),
            );
            out.push(')');
        }
        if let Some(count) = plural {
            out.push_str(&format!("[{count}]"));
        }
        out
    }

    #[core::prelude::v1::test]
    fn gates_download_actions() {
        let mut item = entry("a", "interrupted");
        assert!(can_retry_download(&item));
        item.url = "ftp://example.com/a".to_string();
        assert!(!can_retry_download(&item));
        let mut completed = entry("b", "completed");
        assert!(can_open_download(&completed));
        completed.file_missing = Some(true);
        assert!(!can_open_download(&completed));
        let mut paused = entry("c", "progressing");
        paused.resumable = Some(true);
        paused.active = Some(true);
        assert!(is_paused_download(&paused));
        assert!(super::can_resume_download(&paused));
        assert!(!super::can_pause_download(&paused));
        assert!(super::can_cancel_download(&paused));
    }

    #[core::prelude::v1::test]
    fn formats_progress_and_statuses() {
        let item = entry("a", "progressing");
        let status = download_status(&translate, &item, "zh-CN");
        assert!(status.contains("browser.downloads.status.speed"));
        assert!(status.contains("speed=100 B/s"));
        let paused = BrowserDownloadItem { resumable: Some(true), ..item.clone() };
        assert!(download_status(&translate, &paused, "zh-CN").starts_with("browser.downloads.status.paused"));
        let completed = entry("b", "completed");
        let bubble = download_bubble_status(&translate, &completed);
        assert_eq!(bubble, "1000 B");
        assert!(download_status(&translate, &completed, "zh-CN").contains("browser.downloads.completed"));
        assert_eq!(format_download_time(f64::NAN, "zh-CN"), "—");
        assert_eq!(format_download_time(0.0, "zh-CN").len(), 5);
    }

    #[core::prelude::v1::test]
    fn aggregates_and_tracks_recent_downloads() {
        let running = entry("a", "progressing");
        let mut active = entry("b", "progressing");
        active.received_bytes = 0.0;
        active.total_bytes = 0.0;
        let aggregate = aggregate_browser_download_progress(&[running.clone(), active.clone()]);
        assert!(aggregate.active);
        assert_eq!(aggregate.value, None);
        assert_eq!(browser_download_indicator(aggregate), super::BrowserDownloadIndicator { ring: true, indeterminate: true, pct: 0.0 });
        let aggregate = aggregate_browser_download_progress(&[running.clone()]);
        assert_eq!(aggregate.value, Some(0.5));
        assert_eq!(browser_download_indicator(aggregate).pct, 50.0);

        let ended_at: HashMap<String, f64> = HashMap::new();
        let old = BrowserDownloadItem { id: "old".to_string(), started_at: 0.0, ..entry("old", "completed") };
        let recent = recent_browser_downloads(&[old.clone(), running.clone()], &ended_at, super::BROWSER_DOWNLOAD_RETENTION_MS, None);
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].id, "a");
        assert_eq!(download_activity_at(&old, &ended_at), 0.0);
        assert_eq!(next_browser_download_expiry(&[old.clone(), running.clone()], &ended_at, 0.0, None), Some(super::BROWSER_DOWNLOAD_RETENTION_MS));
        assert!(!super::has_unseen_browser_downloads(&[old.clone()], &ended_at, 500.0));
        assert!(super::has_unseen_browser_downloads(&[old.clone()], &ended_at, -1.0));
        let finished = finished_browser_downloads(&[running.clone()], &[entry("a", "completed")]);
        assert_eq!(finished.len(), 1);
        assert_eq!(started_browser_downloads(&[], &[running.clone()]).len(), 1);
        let mut watch = BrowserDownloadsWatch::new();
        assert!(!watch.set(1, false));
        assert!(watch.set(1, true));
        assert_eq!(watch.watcher_count(), 1);
        assert!(!watch.set(1, false));
    }
}

#[cfg(test)]
mod store_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    static SERIAL: Mutex<()> = Mutex::new(());

    fn entry(id: &str, state: &str) -> BrowserDownloadItem {
        BrowserDownloadItem {
            id: id.to_string(),
            url: "https://example.com/file.zip".to_string(),
            url_truncated: None,
            filename: "file.zip".to_string(),
            save_path: Some("/tmp/file.zip".to_string()),
            path_truncated: None,
            state: state.to_string(),
            started_at: 1000.0,
            ended_at: None,
            received_bytes: 500.0,
            total_bytes: 1000.0,
            file_missing: None,
            active: None,
            resumable: None,
            pausable: None,
            retryable: None,
            retry_mode: None,
            speed: Some(100.0),
        }
    }

    #[core::prelude::v1::test]
    fn shared_store_adopts_tracks_completion_and_expiry() {
        let now = 1_000_000.0;
        let mut shared = SharedDownloads::new(now);
        shared.mark_seen(now - 10.0);
        assert!(!shared.visible());
        let mut running = entry("a", "progressing");
        running.started_at = now;
        shared.adopt(vec![running.clone()], now);
        assert!(shared.visible());
        assert!(shared.progress().active);
        assert!(shared.unseen());
        shared.mark_seen(now + 10.0);
        assert!(!shared.unseen());
        let completed = entry("a", "completed");
        shared.adopt(vec![completed], now + 100.0);
        assert_eq!(shared.completion, 1);
        assert_eq!(shared.ended_at.get("a"), Some(&(now + 100.0)));
        let due = shared.timer_due.unwrap();
        assert_eq!(due, now + 100.0 + BROWSER_DOWNLOAD_RETENTION_MS + 50.0);
        shared.schedule_expiry(now + 100.0 + BROWSER_DOWNLOAD_RETENTION_MS + 1.0);
        assert!(!shared.visible());
        assert!(shared.timer_due.is_none());

        let mut shared2 = SharedDownloads::new(now);
        let mut active = entry("b", "progressing");
        active.active = Some(true);
        shared2.adopt(vec![active], now);
        shared2.adopt(vec![entry("b", "progressing")], now + 5.0);
        assert!(!shared2.ended_at.contains_key("b"));
        assert!(shared2.timer_due.is_none());
        let revision = shared2.revision;
        assert!(shared2.refresh_done(revision, Some(vec![entry("b", "completed")]), now + 10.0));
        assert_eq!(shared2.completion, 1);
        assert!(!shared2.refresh_done(revision + 1, Some(vec![]), now + 10.0));
        assert!(!shared2.refresh_done(shared2.revision, None, now + 10.0));
    }

    struct MockBridge {
        items: Arc<Mutex<Vec<BrowserDownloadItem>>>,
        watch_calls: Arc<Mutex<Vec<bool>>>,
        get_calls: Arc<AtomicU64>,
        callback: Arc<Mutex<Option<Box<dyn Fn(Vec<BrowserDownloadItem>) + Send>>>>,
        off_called: Arc<AtomicBool>,
    }

    impl BrowserDownloadsBridge for MockBridge {
        fn browser_watch_downloads(&mut self, watch: bool) {
            self.watch_calls.lock().unwrap().push(watch);
        }
        fn browser_get_downloads(&mut self) -> Result<Vec<BrowserDownloadItem>, String> {
            self.get_calls.fetch_add(1, Ordering::SeqCst);
            Ok(self.items.lock().unwrap().clone())
        }
        fn on_browser_downloads(
            &mut self,
            callback: Box<dyn Fn(Vec<BrowserDownloadItem>) + Send>,
        ) -> Box<dyn Fn() + Send> {
            *self.callback.lock().unwrap() = Some(callback);
            let off = self.off_called.clone();
            Box::new(move || {
                off.store(true, Ordering::SeqCst);
            })
        }
    }

    #[core::prelude::v1::test]
    fn lease_shares_state_watches_and_releases() {
        let _serial = SERIAL.lock().unwrap();
        let items = Arc::new(Mutex::new(Vec::new()));
        let watch_calls = Arc::new(Mutex::new(Vec::new()));
        let get_calls = Arc::new(AtomicU64::new(0));
        let callback: Arc<Mutex<Option<Box<dyn Fn(Vec<BrowserDownloadItem>) + Send>>>> =
            Arc::new(Mutex::new(None));
        let off_called = Arc::new(AtomicBool::new(false));
        set_browser_downloads_bridge(Some(Box::new(MockBridge {
            items: items.clone(),
            watch_calls: watch_calls.clone(),
            get_calls: get_calls.clone(),
            callback: callback.clone(),
            off_called: off_called.clone(),
        })));

        let first = use_browser_downloads();
        assert!(browser_downloads_watch_active());
        assert_eq!(*watch_calls.lock().unwrap(), vec![true]);
        let second = use_browser_downloads();
        assert_eq!(*watch_calls.lock().unwrap(), vec![true]);

        let mut live = entry("a", "progressing");
        live.started_at = super::downloads_now() - 1_000.0;
        items.lock().unwrap().push(live.clone());
        shared_state().unwrap().lock().unwrap().seen_at = 0.0;
        callback.lock().unwrap().as_ref().unwrap()(vec![live]);
        assert_eq!(first.items().len(), 1);
        assert!(first.visible());
        assert!(first.unseen());
        first.mark_seen();
        assert!(!second.unseen());
        assert!(first.refresh());
        assert_eq!(get_calls.load(Ordering::SeqCst), 1);

        drop(first);
        assert!(browser_downloads_watch_active());
        drop(second);
        assert!(!browser_downloads_watch_active());
        assert!(off_called.load(Ordering::SeqCst));
        assert_eq!(*watch_calls.lock().unwrap(), vec![true, false]);
        set_browser_downloads_bridge(None);
    }

    #[core::prelude::v1::test]
    fn watch_without_bridge_still_tracks_owners() {
        let _serial = SERIAL.lock().unwrap();
        set_browser_downloads_bridge(None);
        assert!(!set_browser_downloads_watch(99, false));
        assert!(set_browser_downloads_watch(99, true));
        assert!(!set_browser_downloads_watch(99, false));
    }
}
