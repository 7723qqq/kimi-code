//! Port of `apps/desktop/src/main/browser/browser-text-read.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::backend::browser::browser_tool_output::format_browser_tool_result;
use crate::apps::desktop::src::main::browser::browser_elements_read::uuid_v4;
use crate::apps::desktop::src::main::browser::read_cache::{read_cursor, BrowserReadCache};
use crate::apps::desktop::src::shared::browser_automation::{BrowserTextSnapshot, BROWSER_LOCAL_FILE_REFUSAL};
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-text-read.ts";
pub const TS_LINES: usize = 52;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextReadError {
    pub code: &'static str,
    pub message: String,
}

impl TextReadError {
    fn new(code: &'static str, message: &str) -> Self { Self { code, message: message.to_string() } }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CollectedBrowserText {
    pub blocks: Vec<Value>,
    pub scan_truncated: bool,
}

pub trait BrowserTextPage: Clone {
    fn contents_id(&self) -> &str;
    fn generation(&self) -> f64;
    fn local_file(&self) -> bool;
    fn same_contents(&self, other: &Self) -> bool;
}

pub trait BrowserTextHost {
    type Page: BrowserTextPage;
    fn get_page(&mut self, browser_id: &str) -> Option<Self::Page>;
    fn execute_collect_text(&mut self, page: &Self::Page, scope: &Value) -> Result<CollectedBrowserText, String>;
    fn now_ms(&self) -> f64;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserTextPage {
    pub contents_id: String,
    pub generation: f64,
    pub local_file: bool,
}

impl BrowserTextPage for DesktopBrowserTextPage {
    fn contents_id(&self) -> &str { &self.contents_id }
    fn generation(&self) -> f64 { self.generation }
    fn local_file(&self) -> bool { self.local_file }
    fn same_contents(&self, other: &Self) -> bool {
        self.contents_id == other.contents_id
    }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserTextHost {
    pub pages: std::collections::BTreeMap<String, DesktopBrowserTextPage>,
}

impl BrowserTextHost for DesktopBrowserTextHost {
    type Page = DesktopBrowserTextPage;
    fn get_page(&mut self, browser_id: &str) -> Option<Self::Page> {
        self.pages.get(browser_id).cloned()
    }
    fn execute_collect_text(&mut self, page: &Self::Page, _scope: &Value) -> Result<CollectedBrowserText, String> {
        Err(format!("text collection for contents '{}' requires live page DOM", page.contents_id))
    }
    fn now_ms(&self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
}

#[derive(Clone)]
struct TextCacheEntry {
    snapshot: BrowserTextSnapshot,
    max_chars: usize,
}

fn cache() -> &'static Mutex<BrowserReadCache<TextCacheEntry>> {
    static CACHE: OnceLock<Mutex<BrowserReadCache<TextCacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BrowserReadCache::with_defaults()))
}

pub fn collected_blocks_to_value(
    collected: &crate::apps::desktop::src::main::browser::browser_text_script::CollectedBrowserText,
) -> Value {
    crate::apps::desktop::src::main::browser::browser_text_script::collected_text_to_value(collected)
}

pub fn text_snapshot_json(snapshot: &BrowserTextSnapshot) -> Value {
    json!({
        "snapshotId": snapshot.snapshotId,
        "source": snapshot.source,
        "scope": snapshot.scope,
        "capturedAt": snapshot.capturedAt,
        "blocks": snapshot.blocks,
        "scanTruncated": snapshot.scanTruncated,
        "truncated": snapshot.truncated,
        "nextCursor": snapshot.nextCursor,
        "maxChars": snapshot.maxChars,
    })
}

pub fn read_browser_text<H: BrowserTextHost>(
    host: &mut H,
    browser_id: &str,
    request: &Value,
) -> Result<BrowserTextSnapshot, TextReadError> {
    let page = host.get_page(browser_id).ok_or_else(|| TextReadError::new("PAGE_NOT_READY", "Browser page is unavailable."))?;
    if page.local_file() {
        return Err(TextReadError::new("LOCAL_FILE_PAGE", BROWSER_LOCAL_FILE_REFUSAL));
    }
    let owner = format!("{}:{}:{}", browser_id, page.contents_id(), page.generation());
    let operation = request.get("operation").and_then(Value::as_str).unwrap_or("page.text.snapshot");
    let (key, offset) = if let Some(cursor) = request.get("cursor").and_then(Value::as_str) {
        read_cursor(cursor).map(|(k, o)| (k, o as usize)).map_err(|e| TextReadError::new("INVALID_CURSOR", &e.message))?
    } else {
        let scope = request.get("scope").cloned().unwrap_or_else(|| json!({"kind": "viewport"}));
        let scope_kind = scope.get("kind").and_then(Value::as_str).unwrap_or("viewport").to_string();
        let content = match host.execute_collect_text(&page, &scope) {
            Ok(content) => content,
            Err(error) => {
                if error.contains("STALE_ELEMENT:") {
                    return Err(TextReadError::new("STALE_ELEMENT", "Text scope is no longer connected to the captured document."));
                }
                if error.contains("PAGE_NOT_READY:") {
                    return Err(TextReadError::new("PAGE_NOT_READY", "Document body is not ready for text reading."));
                }
                return Err(TextReadError::new("BROWSER_UNAVAILABLE", &error));
            }
        };
        let current = host.get_page(browser_id);
        if current.as_ref().map(|c| !c.same_contents(&page) || c.generation() != page.generation()).unwrap_or(true) {
            return Err(TextReadError::new("PAGE_NOT_READY", "Browser page changed while reading text."));
        }
        let max_chars = request.get("maxChars").and_then(Value::as_u64).unwrap_or(12000) as usize;
        let snapshot = BrowserTextSnapshot {
            snapshotId: format!("text-{}", uuid_v4()),
            source: Value::String("dom".into()),
            scope: Value::String(scope_kind),
            capturedAt: host.now_ms(),
            blocks: content.blocks.clone(),
            scanTruncated: content.scan_truncated,
            truncated: content.scan_truncated,
            nextCursor: Value::Null,
            maxChars: max_chars as f64,
        };
        let bytes = content.blocks.len() * 256 + 512;
        let key = cache().lock().unwrap().put(&owner, TextCacheEntry { snapshot, max_chars }, bytes, uuid_v4())
            .map_err(|e| TextReadError::new("OUTPUT_LIMIT", &e.message))?;
        (key, 0usize)
    };
    let entry = cache().lock().unwrap().get(&owner, &key).cloned()
        .map_err(|e| TextReadError::new("SNAPSHOT_EXPIRED", &e.message))?;
    if offset as usize > entry.snapshot.blocks.len() {
        return Err(TextReadError::new("SNAPSHOT_EXPIRED", "Invalid text snapshot offset."));
    }
    let total = entry.snapshot.blocks.len();
    let mut result = entry.snapshot.clone();
    result.blocks.clear();
    let update = |result: &mut BrowserTextSnapshot| {
        let next = offset as usize + result.blocks.len();
        result.nextCursor = if next < total { Value::String(format!("{}:{}", key, next)) } else { Value::Null };
        result.truncated = !result.nextCursor.is_null() || result.scanTruncated;
    };
    for block in entry.snapshot.blocks.iter().skip(offset as usize) {
        result.blocks.push(block.clone());
        update(&mut result);
        let envelope = json!({"ok": true, "operation": operation, "text": text_snapshot_json(&result)});
        if format_browser_tool_result(&envelope).chars().count() > entry.max_chars {
            result.blocks.pop();
            update(&mut result);
            break;
        }
    }
    update(&mut result);
    if result.blocks.is_empty() && (offset as usize) < total {
        return Err(TextReadError::new("OUTPUT_LIMIT", "Text block exceeds the output budget."));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Page { id: &'static str, generation: f64, local: bool }
    impl BrowserTextPage for Page {
        fn contents_id(&self) -> &str { self.id }
        fn generation(&self) -> f64 { self.generation }
        fn local_file(&self) -> bool { self.local }
        fn same_contents(&self, other: &Self) -> bool { self.id == other.id }
    }
    struct Host { page: Option<Page>, fail: Option<String> }
    impl BrowserTextHost for Host {
        type Page = Page;
        fn get_page(&mut self, _: &str) -> Option<Page> { self.page.clone() }
        fn execute_collect_text(&mut self, _: &Page, _: &Value) -> Result<CollectedBrowserText, String> {
            if let Some(err) = &self.fail { return Err(err.clone()); }
            Ok(CollectedBrowserText { blocks: vec![json!({"id": "b1", "text": "one"}), json!({"id": "b2", "text": "x".repeat(120)})], scan_truncated: false })
        }
        fn now_ms(&self) -> f64 { 42.0 }
    }

    #[core::prelude::v1::test]
    fn captures_paginates_and_maps_stale_error() {
        struct Json;
        impl crate::apps::desktop::src::backend::browser::browser_tool_output::ToonEncoder for Json {
            fn encode(&self, v: &Value) -> String { serde_json::to_string(v).unwrap() }
        }
        crate::apps::desktop::src::backend::browser::browser_tool_output::set_toon_encoder(Some(std::sync::Arc::new(Json)));
        let mut host = Host { page: Some(Page { id: "c1", generation: 2.0, local: false }), fail: None };
        let first = read_browser_text(&mut host, "b1", &json!({"operation": "page.text.snapshot", "maxChars": 100000})).unwrap();
        assert_eq!(first.blocks.len(), 2);
        assert!(first.snapshotId.starts_with("text-"));
        assert_eq!(first.capturedAt, 42.0);
        let second = read_browser_text(&mut host, "b1", &json!({"operation": "page.text.snapshot", "maxChars": 360})).unwrap();
        assert_eq!(second.blocks.len(), 1);
        assert!(second.truncated);
        host.fail = Some("STALE_ELEMENT: gone".into());
        assert_eq!(read_browser_text(&mut host, "b1", &json!({})).unwrap_err().code, "STALE_ELEMENT");
        host.fail = None;
        host.page = Some(Page { id: "c1", generation: 2.0, local: true });
        assert_eq!(read_browser_text(&mut host, "b1", &json!({})).unwrap_err().code, "LOCAL_FILE_PAGE");
        crate::apps::desktop::src::backend::browser::browser_tool_output::set_toon_encoder(None);
    }
}