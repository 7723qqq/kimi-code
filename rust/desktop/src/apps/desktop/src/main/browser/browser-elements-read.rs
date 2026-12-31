//! Port of `apps/desktop/src/main/browser/browser-elements-read.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::backend::browser::browser_tool_output::format_browser_tool_result;
use crate::apps::desktop::src::main::browser::read_cache::{read_cursor, BrowserReadCache};
use crate::apps::desktop::src::shared::browser_automation::{
    BrowserElementBounds, BrowserElementSnapshotItem, BrowserElementsSnapshot, BROWSER_LOCAL_FILE_REFUSAL,
};
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-elements-read.ts";
pub const TS_LINES: usize = 44;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElementsReadError {
    pub code: &'static str,
    pub message: String,
}

impl ElementsReadError {
    fn new(code: &'static str, message: &str) -> Self { Self { code, message: message.to_string() } }
}

pub trait BrowserElementsPage: Clone {
    fn contents_id(&self) -> &str;
    fn generation(&self) -> f64;
    fn local_file(&self) -> bool;
}

pub trait BrowserElementsHost {
    type Page: BrowserElementsPage;
    fn get_page(&mut self, browser_id: &str) -> Option<Self::Page>;
    fn capture_browser_elements(&mut self, browser_id: &str, scope: &Value, filter: &Value) -> Result<BrowserElementsSnapshot, String>;
    fn current_browser_element_snapshot(&mut self, browser_id: &str) -> Result<Option<String>, String>;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserElementsPage {
    pub contents_id: String,
    pub generation: f64,
    pub local_file: bool,
}

impl BrowserElementsPage for DesktopBrowserElementsPage {
    fn contents_id(&self) -> &str { &self.contents_id }
    fn generation(&self) -> f64 { self.generation }
    fn local_file(&self) -> bool { self.local_file }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserElementsHost {
    pub pages: std::collections::BTreeMap<String, DesktopBrowserElementsPage>,
    pub snapshots: std::collections::BTreeMap<String, String>,
}

impl BrowserElementsHost for DesktopBrowserElementsHost {
    type Page = DesktopBrowserElementsPage;
    fn get_page(&mut self, browser_id: &str) -> Option<Self::Page> {
        self.pages.get(browser_id).cloned()
    }
    fn capture_browser_elements(&mut self, browser_id: &str, _scope: &Value, _filter: &Value) -> Result<BrowserElementsSnapshot, String> {
        Err(format!("browser elements capture for '{}' requires live page DOM", browser_id))
    }
    fn current_browser_element_snapshot(&mut self, browser_id: &str) -> Result<Option<String>, String> {
        Ok(self.snapshots.get(browser_id).cloned())
    }
}

#[derive(Clone)]
struct ElementsCacheEntry {
    snapshot: BrowserElementsSnapshot,
    limit: usize,
    max_chars: usize,
}

fn cache() -> &'static Mutex<BrowserReadCache<ElementsCacheEntry>> {
    static CACHE: OnceLock<Mutex<BrowserReadCache<ElementsCacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BrowserReadCache::with_defaults()))
}

fn item_to_json(item: &BrowserElementSnapshotItem) -> Value {
    json!({
        "ref": item.r#ref,
        "role": item.role,
        "name": item.name,
        "text": item.text,
        "value": item.value,
        "disabled": item.disabled,
        "checked": item.checked,
        "selected": item.selected,
        "expanded": item.expanded,
        "inViewport": item.inViewport,
        "bounds": {"x": item.bounds.x, "y": item.bounds.y, "width": item.bounds.width, "height": item.bounds.height},
    })
}

pub fn elements_snapshot_json(snapshot: &BrowserElementsSnapshot) -> Value {
    json!({
        "snapshotId": snapshot.snapshotId,
        "elements": snapshot.elements.iter().map(item_to_json).collect::<Vec<_>>(),
        "truncated": snapshot.truncated,
        "scanTruncated": snapshot.scanTruncated,
        "scope": snapshot.scope,
        "total": snapshot.total,
        "nextCursor": snapshot.nextCursor,
        "maxChars": snapshot.maxChars,
    })
}

pub fn read_browser_elements<H: BrowserElementsHost>(
    host: &mut H,
    browser_id: &str,
    request: &Value,
) -> Result<BrowserElementsSnapshot, ElementsReadError> {
    let page = host.get_page(browser_id).ok_or_else(|| ElementsReadError::new("PAGE_NOT_READY", "Browser page is unavailable."))?;
    if page.local_file() {
        return Err(ElementsReadError::new("LOCAL_FILE_PAGE", BROWSER_LOCAL_FILE_REFUSAL));
    }
    let owner = format!("{}:{}:{}", browser_id, page.contents_id(), page.generation());
    let operation = request.get("operation").and_then(Value::as_str).unwrap_or("page.elements.snapshot");
    let (key, offset) = if let Some(cursor) = request.get("cursor").and_then(Value::as_str) {
        read_cursor(cursor).map(|(k, o)| (k, o as usize)).map_err(|e| ElementsReadError::new("INVALID_CURSOR", &e.message))?
    } else {
        let scope = request.get("scope").cloned().unwrap_or(Value::Null);
        let scope_kind = scope.get("kind").and_then(Value::as_str).unwrap_or("viewport").to_string();
        let filter = request.get("filter").cloned().unwrap_or(Value::Null);
        let mut snapshot = host.capture_browser_elements(browser_id, &Value::String(scope_kind.clone()), &filter)
            .map_err(|e| ElementsReadError::new("BROWSER_UNAVAILABLE", &e))?;
        snapshot.scope = scope_kind;
        let limit = request.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
        let max_chars = request.get("maxChars").and_then(Value::as_u64).unwrap_or(8000) as usize;
        let bytes = snapshot.elements.len() * 256 + 1024;
        let key = cache().lock().unwrap().put(&owner, ElementsCacheEntry { snapshot, limit, max_chars }, bytes, uuid_v4())
            .map_err(|e| ElementsReadError::new("OUTPUT_LIMIT", &e.message))?;
        (key, 0usize)
    };
    let entry = cache().lock().unwrap().get(&owner, &key).cloned()
        .map_err(|e| ElementsReadError::new("SNAPSHOT_EXPIRED", &e.message))?;
    if offset as usize > entry.snapshot.elements.len() {
        return Err(ElementsReadError::new("SNAPSHOT_EXPIRED", "Invalid snapshot offset."));
    }
    if request.get("cursor").is_some() {
        let current = host.current_browser_element_snapshot(browser_id).map_err(|e| ElementsReadError::new("BROWSER_UNAVAILABLE", &e))?;
        if current.as_deref() != Some(entry.snapshot.snapshotId.as_str()) {
            return Err(ElementsReadError::new("SNAPSHOT_EXPIRED", "Element references were replaced; capture again."));
        }
    }
    let total = entry.snapshot.elements.len();
    let mut result = BrowserElementsSnapshot {
        snapshotId: entry.snapshot.snapshotId.clone(),
        elements: vec![],
        truncated: false,
        scanTruncated: entry.snapshot.scanTruncated,
        scope: entry.snapshot.scope.clone(),
        total: total as f64,
        nextCursor: Value::Null,
        maxChars: entry.max_chars as f64,
    };
    let update = |result: &mut BrowserElementsSnapshot| {
        let next = offset as usize + result.elements.len();
        result.nextCursor = if next < total { Value::String(format!("{}:{}", key, next)) } else { Value::Null };
        result.truncated = !result.nextCursor.is_null() || result.scanTruncated;
    };
    let end = (offset as usize + entry.limit).min(total);
    for element in entry.snapshot.elements[offset as usize..end].iter() {
        result.elements.push(element.clone());
        update(&mut result);
        let envelope = json!({"ok": true, "operation": operation, "elements": elements_snapshot_json(&result)});
        if format_browser_tool_result(&envelope).chars().count() > entry.max_chars {
            result.elements.pop();
            update(&mut result);
            break;
        }
    }
    update(&mut result);
    if result.elements.is_empty() && (offset as usize) < total {
        return Err(ElementsReadError::new("OUTPUT_LIMIT", "An element exceeds maxChars; increase the output budget."));
    }
    Ok(result)
}

pub fn uuid_v4() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Page { local: bool }
    impl BrowserElementsPage for Page {
        fn contents_id(&self) -> &str { "c1" }
        fn generation(&self) -> f64 { 1.0 }
        fn local_file(&self) -> bool { self.local }
    }
    struct Host { page: Option<Page>, snapshot: Option<BrowserElementsSnapshot>, current: Option<String> }
    impl BrowserElementsHost for Host {
        type Page = Page;
        fn get_page(&mut self, _: &str) -> Option<Page> { self.page.clone() }
        fn capture_browser_elements(&mut self, _: &str, _: &Value, _: &Value) -> Result<BrowserElementsSnapshot, String> {
            Ok(self.snapshot.clone().unwrap())
        }
        fn current_browser_element_snapshot(&mut self, _: &str) -> Result<Option<String>, String> { Ok(self.current.clone()) }
    }
    fn item(n: usize) -> BrowserElementSnapshotItem {
        BrowserElementSnapshotItem { r#ref: format!("e{n}"), role: "button".into(), name: format!("Button {n}"), text: String::new(), value: String::new(), disabled: false, checked: false, selected: false, expanded: false, inViewport: true, bounds: BrowserElementBounds::default() }
    }

    #[core::prelude::v1::test]
    fn paginates_and_rejects_stale_cursor() {
        struct Json;
        impl crate::apps::desktop::src::backend::browser::browser_tool_output::ToonEncoder for Json {
            fn encode(&self, v: &Value) -> String { serde_json::to_string(v).unwrap() }
        }
        crate::apps::desktop::src::backend::browser::browser_tool_output::set_toon_encoder(Some(std::sync::Arc::new(Json)));
        let snapshot = BrowserElementsSnapshot { snapshotId: "s1".into(), elements: vec![item(1), item(2), item(3)], scope: "viewport".into(), ..Default::default() };
        let mut host = Host { page: Some(Page { local: false }), snapshot: Some(snapshot), current: Some("s1".into()) };
        let first = read_browser_elements(&mut host, "b1", &json!({"operation": "page.elements.snapshot", "limit": 2, "maxChars": 100000})).unwrap();
        assert_eq!(first.elements.len(), 2);
        assert_eq!(first.total, 3.0);
        let cursor = first.nextCursor.as_str().unwrap().to_string();
        let second = read_browser_elements(&mut host, "b1", &json!({"operation": "page.elements.snapshot", "cursor": cursor})).unwrap();
        assert_eq!(second.elements.len(), 1);
        assert!(second.nextCursor.is_null());
        host.current = Some("s2".into());
        let err = read_browser_elements(&mut host, "b1", &json!({"operation": "page.elements.snapshot", "cursor": first.nextCursor})).unwrap_err();
        assert_eq!(err.code, "SNAPSHOT_EXPIRED");
        host.page = Some(Page { local: true });
        assert_eq!(read_browser_elements(&mut host, "b1", &json!({})).unwrap_err().code, "LOCAL_FILE_PAGE");
        crate::apps::desktop::src::backend::browser::browser_tool_output::set_toon_encoder(None);
    }
}