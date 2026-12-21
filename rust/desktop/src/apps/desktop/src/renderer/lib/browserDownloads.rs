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
    pub speed: Option<f64>,
}

pub fn is_paused_download(entry: &BrowserDownloadItem) -> bool {
    entry.state == "progressing" && entry.resumable == Some(true)
}

pub fn can_pause_download(entry: &BrowserDownloadItem) -> bool {
    entry.active == Some(true) && entry.state == "progressing" && entry.resumable != Some(true)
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
        && can_copy_download_link(entry)
        && is_web_url(&entry.url)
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