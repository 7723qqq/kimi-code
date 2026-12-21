//! Port of apps/desktop/src/shared/browser-data-records.ts.

use reqwest::Url;
use serde_json::{Map, Value};

pub const BROWSER_RECORD_URL_MAX: usize = 4096;
pub const BROWSER_RECORD_TITLE_MAX: usize = 512;
pub const BROWSER_RECORD_FAVICON_MAX: usize = 2048;
pub const BROWSER_RECORD_FILENAME_MAX: usize = 512;
pub const BROWSER_RECORD_PATH_MAX: usize = 4096;
pub const BROWSER_DOWNLOAD_URL_CHAIN_MAX: usize = 8;

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn bounded_string(value: &Value, max: usize) -> Option<String> {
    let text = value.as_str()?;
    if utf16_len(text) <= max {
        Some(text.to_string())
    } else {
        None
    }
}

fn string_max(value: &Value, max: usize) -> Option<String> {
    bounded_string(value, max)
}

fn optional_string(obj: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, ()> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => string_max(value, max).map(Some).ok_or(()),
    }
}

fn optional_bool(obj: &Map<String, Value>, key: &str) -> Result<Option<bool>, ()> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => value.as_bool().map(Some).ok_or(()),
    }
}

fn number_field(obj: &Map<String, Value>, key: &str) -> Result<f64, ()> {
    let value = obj.get(key).and_then(Value::as_f64).ok_or(())?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(())
    }
}

fn optional_number(obj: &Map<String, Value>, key: &str) -> Result<Option<f64>, ()> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => {
            let number = value.as_f64().ok_or(())?;
            if number.is_finite() {
                Ok(Some(number))
            } else {
                Err(())
            }
        }
    }
}

pub fn persistable_browser_favicon(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        if text.starts_with("data:image/") && utf16_len(text) <= 16 * 1024 {
            return Some(text.to_string());
        }
    }
    let favicon = bounded_string(value, BROWSER_RECORD_FAVICON_MAX)?;
    let url = Url::parse(favicon.as_str()).ok()?;
    match url.scheme() {
        "http" | "https" => Some(favicon),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserHistoryEntry {
    pub id: String,
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
    pub visited_at: f64,
}

pub fn as_browser_history_entry(value: &Value) -> Option<BrowserHistoryEntry> {
    let obj = value.as_object()?;
    let id = string_max(obj.get("id")?, 128)?;
    let url = string_max(obj.get("url")?, BROWSER_RECORD_URL_MAX)?;
    let title = string_max(obj.get("title")?, BROWSER_RECORD_TITLE_MAX)?;
    let visited_at = number_field(obj, "visitedAt").ok()?;
    let favicon = obj.get("favicon").and_then(persistable_browser_favicon);
    Some(BrowserHistoryEntry { id, url, title, favicon, visited_at })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDownloadResume {
    pub url_chain: Vec<String>,
    pub mime_type: Option<String>,
    pub e_tag: Option<String>,
    pub last_modified: Option<String>,
}

fn as_download_resume(value: &Value) -> Option<BrowserDownloadResume> {
    let obj = value.as_object()?;
    let chain = obj.get("urlChain")?.as_array()?;
    if chain.is_empty() || chain.len() > BROWSER_DOWNLOAD_URL_CHAIN_MAX {
        return None;
    }
    let mut url_chain = Vec::with_capacity(chain.len());
    for item in chain {
        url_chain.push(string_max(item, BROWSER_RECORD_URL_MAX)?);
    }
    let mime_type = optional_string(obj, "mimeType", 256).ok()?;
    let e_tag = optional_string(obj, "eTag", 1024).ok()?;
    let last_modified = optional_string(obj, "lastModified", 256).ok()?;
    Some(BrowserDownloadResume { url_chain, mime_type, e_tag, last_modified })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDownloadRecord {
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
    pub resume: Option<BrowserDownloadResume>,
}

pub fn as_browser_download_entry(value: &Value) -> Option<BrowserDownloadRecord> {
    let obj = value.as_object()?;
    let id = string_max(obj.get("id")?, 128)?;
    let url = string_max(obj.get("url")?, BROWSER_RECORD_URL_MAX)?;
    let raw_url_truncated = optional_bool(obj, "urlTruncated").ok()?;
    let filename = string_max(obj.get("filename")?, BROWSER_RECORD_FILENAME_MAX)?;
    let save_path = optional_string(obj, "savePath", BROWSER_RECORD_PATH_MAX).ok()?;
    let raw_path_truncated = optional_bool(obj, "pathTruncated").ok()?;
    let state = obj.get("state")?.as_str()?;
    if !matches!(state, "progressing" | "completed" | "cancelled" | "interrupted") {
        return None;
    }
    let started_at = number_field(obj, "startedAt").ok()?;
    let ended_at = optional_number(obj, "endedAt").ok()?;
    let received_bytes = number_field(obj, "receivedBytes").ok()?;
    let total_bytes = number_field(obj, "totalBytes").ok()?;
    let resume = match obj.get("resume") {
        None => None,
        Some(value) => Some(as_download_resume(value)?),
    };

    let url_at_cap = utf16_len(&url) >= BROWSER_RECORD_URL_MAX;
    let path_at_cap = save_path
        .as_ref()
        .map(|path| utf16_len(path) >= BROWSER_RECORD_PATH_MAX)
        .unwrap_or(false);
    let url_cut = raw_url_truncated.unwrap_or(url_at_cap);
    let path_cut = save_path
        .as_ref()
        .map(|_| raw_path_truncated.unwrap_or(path_at_cap))
        .unwrap_or(false);
    Some(BrowserDownloadRecord {
        id,
        url,
        url_truncated: (url_cut || url_at_cap).then_some(url_cut),
        filename,
        path_truncated: (path_cut || path_at_cap).then_some(path_cut),
        save_path,
        state: state.to_string(),
        started_at,
        ended_at,
        received_bytes,
        total_bytes,
        resume,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn filters_favicons() {
        assert_eq!(
            persistable_browser_favicon(&json!("data:image/png;base64,AAAA")).as_deref(),
            Some("data:image/png;base64,AAAA")
        );
        assert_eq!(
            persistable_browser_favicon(&json!("https://a.com/favicon.ico")).as_deref(),
            Some("https://a.com/favicon.ico")
        );
        assert_eq!(persistable_browser_favicon(&json!("javascript:alert(1)")), None);
        assert_eq!(persistable_browser_favicon(&json!("not a url")), None);
        assert_eq!(
            persistable_browser_favicon(&json!(format!("data:image/png;base64,{}", "a".repeat(17000)))),
            None
        );
    }

    #[core::prelude::v1::test]
    fn parses_history_and_drops_invalid_favicon() {
        let entry = as_browser_history_entry(&json!({
            "id": "h1", "url": "https://a.com", "title": "A", "favicon": "not a url",
            "visitedAt": 12, "extra": true
        }))
        .unwrap();
        assert_eq!(entry.favicon, None);
        assert_eq!(entry.visited_at, 12.0);
        assert!(as_browser_history_entry(&json!({
            "id": "h1", "url": "https://a.com", "title": "A", "visitedAt": "12"
        }))
        .is_none());
    }

    #[core::prelude::v1::test]
    fn parses_download_entries_and_marks_truncation() {
        let long_url = "u".repeat(BROWSER_RECORD_URL_MAX);
        let record = as_browser_download_entry(&json!({
            "id": "d1",
            "url": long_url,
            "filename": "a.bin",
            "savePath": "/tmp/a.bin",
            "state": "completed",
            "startedAt": 1,
            "endedAt": 2,
            "receivedBytes": 10,
            "totalBytes": 10,
            "resume": {"urlChain": ["https://a.com/a.bin"], "eTag": "etag"},
            "unknown": 1
        }))
        .unwrap();
        assert_eq!(record.url_truncated, Some(true));
        assert_eq!(record.path_truncated, None);
        assert_eq!(record.resume.as_ref().unwrap().e_tag.as_deref(), Some("etag"));
        assert_eq!(record.resume.as_ref().unwrap().url_chain.len(), 1);
        let explicit_false = as_browser_download_entry(&json!({
            "id": "d2", "url": long_url, "urlTruncated": false, "filename": "a",
            "state": "progressing", "startedAt": 1, "receivedBytes": 0, "totalBytes": 0
        }))
        .unwrap();
        assert_eq!(explicit_false.url_truncated, Some(false));
        assert!(as_browser_download_entry(&json!({
            "id": "d3", "url": "u", "filename": "a", "state": "paused",
            "startedAt": 1, "receivedBytes": 0, "totalBytes": 0
        }))
        .is_none());
        assert!(as_browser_download_entry(&json!({
            "id": "d4", "url": "u", "filename": "a", "state": "completed",
            "startedAt": 1, "receivedBytes": 0, "totalBytes": 0,
            "resume": {"urlChain": []}
        }))
        .is_none());
    }
}