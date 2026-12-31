//! Port of `packages/app-components/src/chat/tool-calls/browserReceipts.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::sync::{LazyLock, Mutex};

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browserReceipts.ts";
pub const TS_LINES: usize = 104;

pub const TS_FUNCTIONS: &[&str] = &["loadBrowserReceipt", "useBrowserReceipt"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserReceiptImage", "interface"),
    ("BrowserReceipt", "interface"),
    ("BrowserReceiptReader", "type"),
    ("BrowserReceiptReaderKey", "const"),
    ("BrowserReceiptState", "type"),
    ("loadBrowserReceipt", "function"),
    ("useBrowserReceipt", "function"),
];

pub const BROWSER_RECEIPT_READER_KEY: &str = "symbol:BrowserReceiptReader";

pub const CACHE_LIMIT: usize = 96;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserReceiptImage {
    pub id: String,
    pub mime_type: String,
    pub data: String,
    pub width: f64,
    pub height: f64,
    pub point: Option<Value>,
    pub r#box: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserReceipt {
    pub url: String,
    pub width: f64,
    pub height: f64,
    pub point: Option<Value>,
    pub r#box: Option<Value>,
}

pub type BrowserReceiptReader =
    Box<dyn Fn(&str, &str) -> Result<Option<BrowserReceiptImage>, ()> + Send + Sync>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrowserReceiptState {
    Unsupported,
    #[default]
    Idle,
    Loading,
    Ready,
    Missing,
}

impl BrowserReceiptState {
    pub fn as_str(&self) -> &'static str {
        match self {
            BrowserReceiptState::Unsupported => "unsupported",
            BrowserReceiptState::Idle => "idle",
            BrowserReceiptState::Loading => "loading",
            BrowserReceiptState::Ready => "ready",
            BrowserReceiptState::Missing => "missing",
        }
    }
}

pub const BROWSER_RECEIPT_STATE_VALUES: &[&str] = &["unsupported", "idle", "loading", "ready", "missing"];

static RECEIPT_CACHE: LazyLock<Mutex<Vec<(String, Option<BrowserReceipt>)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

pub fn clear_browser_receipt_cache_for_tests() {
    if let Ok(mut cache) = RECEIPT_CACHE.lock() {
        cache.clear();
    }
}

pub fn browser_receipt_cache_len() -> usize {
    RECEIPT_CACHE.lock().map(|cache| cache.len()).unwrap_or(0)
}

fn receipt_from_image(image: BrowserReceiptImage) -> BrowserReceipt {
    let truthy = |value: &Option<Value>| value.clone().filter(|v| !v.is_null());
    BrowserReceipt {
        url: format!("data:{};base64,{}", image.mime_type, image.data),
        width: image.width,
        height: image.height,
        point: truthy(&image.point),
        r#box: truthy(&image.r#box),
    }
}

pub fn load_browser_receipt(
    reader: &BrowserReceiptReader,
    session_id: &str,
    receipt_id: &str,
) -> Option<BrowserReceipt> {
    let key = serde_json::to_string(&Value::Array(vec![
        Value::String(session_id.to_string()),
        Value::String(receipt_id.to_string()),
    ]))
    .unwrap_or_default();
    {
        let mut cache = RECEIPT_CACHE.lock().unwrap();
        if let Some(pos) = cache.iter().position(|(k, _)| *k == key) {
            let (_, known) = cache.remove(pos);
            let result = known.clone();
            cache.push((key, known));
            return result;
        }
    }
    let loaded = match reader(session_id, receipt_id) {
        Ok(Some(image)) => Some(receipt_from_image(image)),
        Ok(None) | Err(()) => None,
    };
    let mut cache = RECEIPT_CACHE.lock().unwrap();
    if let Some(pos) = cache.iter().position(|(k, _)| *k == key) {
        cache.remove(pos);
    }
    cache.push((key, loaded.clone()));
    while cache.len() > CACHE_LIMIT {
        cache.remove(0);
    }
    loaded
}

pub type BrowserReceiptSource = (Option<String>, Option<String>);

pub struct BrowserReceiptView {
    reader: Option<BrowserReceiptReader>,
    pub state: BrowserReceiptState,
    pub receipt: Option<BrowserReceipt>,
    pub visible: bool,
    pub observing: bool,
    supports_observer: bool,
    element_present: bool,
    sequence: u64,
    last_source: BrowserReceiptSource,
}

impl BrowserReceiptView {
    pub fn new(reader: Option<BrowserReceiptReader>, supports_observer: bool) -> Self {
        let state = if reader.is_some() {
            BrowserReceiptState::Idle
        } else {
            BrowserReceiptState::Unsupported
        };
        BrowserReceiptView {
            reader,
            state,
            receipt: None,
            visible: false,
            observing: false,
            supports_observer,
            element_present: false,
            sequence: 0,
            last_source: (None, None),
        }
    }

    pub fn load(&mut self, session_id: Option<&str>, receipt_id: Option<&str>) {
        self.sequence += 1;
        let current = self.sequence;
        let Some(reader) = self.reader.as_ref() else { return; };
        let has_source = session_id.is_some_and(|s| !s.is_empty())
            && receipt_id.is_some_and(|s| !s.is_empty());
        if !has_source {
            self.receipt = None;
            self.state = BrowserReceiptState::Missing;
            return;
        }
        if !self.visible {
            return;
        }
        self.state = BrowserReceiptState::Loading;
        let session_id = session_id.unwrap();
        let receipt_id = receipt_id.unwrap();
        let next = match reader(session_id, receipt_id) {
            Ok(Some(image)) => Some(receipt_from_image(image)),
            Ok(None) | Err(()) => None,
        };
        if current != self.sequence {
            return;
        }
        self.receipt = next.clone();
        self.state = if next.is_some() {
            BrowserReceiptState::Ready
        } else {
            BrowserReceiptState::Missing
        };
    }

    pub fn watch(&mut self, session_id: Option<String>, receipt_id: Option<String>) {
        self.last_source = (session_id, receipt_id);
        let (session, receipt) = self.last_source.clone();
        self.load(session.as_deref(), receipt.as_deref());
    }

    pub fn on_mounted(&mut self, element_present: bool) {
        self.element_present = element_present;
        if !self.supports_observer || !element_present {
            self.visible = true;
            let (session, receipt) = self.last_source.clone();
            self.load(session.as_deref(), receipt.as_deref());
            return;
        }
        self.observing = true;
    }

    pub fn on_intersection(&mut self, intersects: bool) {
        if !intersects || !self.observing {
            return;
        }
        self.visible = true;
        self.observing = false;
        let (session, receipt) = self.last_source.clone();
        self.load(session.as_deref(), receipt.as_deref());
    }

    pub fn on_before_unmount(&mut self) {
        self.observing = false;
        self.sequence += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static CACHE_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn image(id: &str) -> BrowserReceiptImage {
        BrowserReceiptImage {
            id: id.into(),
            mime_type: "image/jpeg".into(),
            data: "abc".into(),
            width: 10.0,
            height: 20.0,
            point: Some(serde_json::json!({"x": 1, "y": 2})),
            r#box: None,
        }
    }

    #[test]
    fn caches_receipts_and_evicts_lru() {
        let _guard = CACHE_TEST_LOCK.lock().unwrap();
        clear_browser_receipt_cache_for_tests();
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let calls_reader = calls.clone();
        let reader: BrowserReceiptReader = Box::new(move |session, id| {
            let calls = calls_reader.clone();
            calls.fetch_add(1, Ordering::SeqCst);
            if id == "missing" {
                return Ok(None);
            }
            if id == "error" {
                return Err(());
            }
            Ok(Some(BrowserReceiptImage { id: id.into(), ..image("x") }))
        });
        let first = load_browser_receipt(&reader, "s", "r1").unwrap();
        assert_eq!(first.url, "data:image/jpeg;base64,abc");
        assert_eq!(first.point, Some(serde_json::json!({"x": 1, "y": 2})));
        let second = load_browser_receipt(&reader, "s", "r1").unwrap();
        assert_eq!(first, second);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(load_browser_receipt(&reader, "s", "missing"), None);
        assert_eq!(load_browser_receipt(&reader, "s", "missing"), None);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(load_browser_receipt(&reader, "s", "error"), None);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        for i in 0..200 {
            let _ = load_browser_receipt(&reader, "s", &format!("r{i}"));
        }
        assert_eq!(browser_receipt_cache_len(), CACHE_LIMIT);
    }

    #[test]
    fn view_follows_visibility_and_missing_source_transitions() {
        let _guard = CACHE_TEST_LOCK.lock().unwrap();
        clear_browser_receipt_cache_for_tests();
        assert_eq!(
            BrowserReceiptView::new(None, true).state,
            BrowserReceiptState::Unsupported
        );
        let reader: BrowserReceiptReader = Box::new(|_s, id| {
            Ok(Some(BrowserReceiptImage { id: id.into(), ..image("x") }))
        });
        let mut view = BrowserReceiptView::new(Some(reader), true);
        view.watch(None, None);
        assert_eq!(view.state, BrowserReceiptState::Missing);
        view.watch(Some("s".into()), Some("r".into()));
        assert_eq!(view.state, BrowserReceiptState::Missing);
        view.on_mounted(true);
        assert!(view.observing);
        assert_eq!(view.state, BrowserReceiptState::Missing);
        view.on_intersection(false);
        assert_eq!(view.state, BrowserReceiptState::Missing);
        view.on_intersection(true);
        assert_eq!(view.state, BrowserReceiptState::Ready);
        assert!(view.receipt.is_some());
        assert!(!view.observing);

        let mut direct = BrowserReceiptView::new(Some(Box::new(|_s, _id| Ok(None))), false);
        direct.watch(Some("s".into()), Some("r".into()));
        assert_eq!(direct.state, BrowserReceiptState::Idle);
        direct.on_mounted(false);
        assert!(direct.visible);
        assert_eq!(direct.state, BrowserReceiptState::Missing);
        direct.on_before_unmount();
    }
}