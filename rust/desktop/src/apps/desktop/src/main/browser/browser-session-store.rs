//! Port of `apps/desktop/src/main/browser/browser-session-store.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::path::Path;

use serde_json::{json, Map, Value};

use crate::apps::desktop::src::main::diagnostics::log;
use crate::apps::desktop::src::shared::browser::as_browser_favicon;
use crate::apps::desktop::src::shared::browser_panel_state::as_browser_panel_sessions;
use crate::apps::desktop::src::shared::browser_zoom::is_browser_zoom_factor;
use crate::packages::app_core::src::client::browser_panel_state::{BrowserPanelSession, BrowserPanelTab};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-session-store.ts";
pub const TS_LINES: usize = 147;

pub const TS_FUNCTIONS: &[&str] = &["isRestorableBrowserUrl"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SavedBrowserPage", "interface"),
    ("BrowserPagePersistence", "interface"),
    ("isRestorableBrowserUrl", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedBrowserPage {
    pub url: String,
    pub title: String,
    pub zoom_factor: f64,
    pub muted: Option<bool>,
    pub favicon: Option<String>,
}

impl SavedBrowserPage {
    pub fn zoom_factor(&self) -> f64 { self.zoom_factor }
    pub fn set_zoom_factor(&mut self, factor: f64) { self.zoom_factor = factor; }
}

/// BrowserPagePersistence interface (implemented by [`BrowserSessionStore`]).
pub trait BrowserPagePersistence {
    fn flush(&mut self);
    fn set_default_zoom(&mut self, factor: f64);
    fn get_page(&self, browser_id: &str) -> Option<SavedBrowserPage>;
    fn save_page(&mut self, browser_id: &str, page: SavedBrowserPage);
    fn delete_page(&mut self, browser_id: &str);
}

/// `isRestorableBrowserUrl(value)`: empty string is restorable, otherwise
/// only absolute http/https/file URLs within 1 MiB (UTF-16 units).
pub fn is_restorable_browser_url(value: &Value) -> bool {
    let Some(text) = value.as_str() else { return false; };
    if text.encode_utf16().count() > 1024 * 1024 {
        return false;
    }
    if text.is_empty() {
        return true;
    }
    let Ok(url) = reqwest::Url::parse(text) else { return false; };
    matches!(url.scheme(), "http" | "https" | "file")
}

fn truncate_utf16(text: &str, max: usize) -> String {
    if text.encode_utf16().count() <= max {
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

fn session_to_value(session: &BrowserPanelSession) -> Value {
    let tabs: Vec<Value> = session
        .tabs
        .iter()
        .map(|tab| {
            let mut object = Map::new();
            object.insert("browserId".into(), Value::String(tab.browser_id.clone()));
            if let Some(title) = &tab.title {
                object.insert("title".into(), Value::String(title.clone()));
            }
            if let Some(custom_title) = &tab.custom_title {
                object.insert("customTitle".into(), Value::String(custom_title.clone()));
            }
            Value::Object(object)
        })
        .collect();
    let mut object = Map::new();
    object.insert("sessionId".into(), Value::String(session.session_id.clone()));
    object.insert("tabs".into(), Value::Array(tabs));
    object.insert(
        "activeBrowserId".into(),
        match &session.active_browser_id {
            Some(id) => Value::String(id.clone()),
            None => Value::Null,
        },
    );
    object.insert("visible".into(), Value::Bool(session.visible));
    Value::Object(object)
}

pub fn sessions_to_value(sessions: &[BrowserPanelSession]) -> Value {
    Value::Array(sessions.iter().map(session_to_value).collect())
}

fn parse_saved_page(value: &Value) -> Option<SavedBrowserPage> {
    let object = value.as_object()?;
    let url = object.get("url")?.as_str()?.to_string();
    let favicon = match object.get("favicon") {
        None | Some(Value::Null) => None,
        Some(value) => Some(as_browser_favicon(value)?),
    };
    let muted = match object.get("muted") {
        Some(Value::Bool(flag)) => Some(*flag),
        _ => None,
    };
    let title = match object.get("title").and_then(Value::as_str) {
        Some(title) => truncate_utf16(title, 512),
        None => String::new(),
    };
    let zoom_factor = match object.get("zoomFactor") {
        Some(value) if is_browser_zoom_factor(value) => value.as_f64().unwrap_or(1.0),
        _ => 1.0,
    };
    Some(SavedBrowserPage { url, title, zoom_factor, muted, favicon })
}

fn page_to_value(page: &SavedBrowserPage, saved_order: bool) -> Value {
    let mut object = Map::new();
    if saved_order {
        if let Some(favicon) = &page.favicon {
            object.insert("favicon".into(), Value::String(favicon.clone()));
        }
        object.insert("url".into(), Value::String(page.url.clone()));
        object.insert("title".into(), Value::String(truncate_utf16(&page.title, 512)));
        object.insert("zoomFactor".into(), json!(page.zoom_factor));
        if let Some(muted) = page.muted {
            object.insert("muted".into(), Value::Bool(muted));
        }
    } else {
        object.insert("url".into(), Value::String(page.url.clone()));
        if let Some(favicon) = &page.favicon {
            object.insert("favicon".into(), Value::String(favicon.clone()));
        }
        if let Some(muted) = page.muted {
            object.insert("muted".into(), Value::Bool(muted));
        }
        object.insert("title".into(), Value::String(truncate_utf16(&page.title, 512)));
        object.insert("zoomFactor".into(), json!(page.zoom_factor));
    }
    Value::Object(object)
}

fn random_uuid() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = |slice: &[u8]| slice.iter().map(|b| format!("{b:02x}")).collect::<String>();
    format!(
        "{}-{}-{}-{}-{}",
        hex(&bytes[0..4]),
        hex(&bytes[4..6]),
        hex(&bytes[6..8]),
        hex(&bytes[8..10]),
        hex(&bytes[10..16])
    )
}

pub struct BrowserSessionStore {
    file: String,
    layouts: Vec<BrowserPanelSession>,
    pages: Vec<(String, Value)>,
    write_timer: bool,
}

impl BrowserSessionStore {
    pub fn new(file: impl Into<String>) -> Self {
        let file = file.into();
        match Self::try_new(file.clone()) {
            Ok(store) => store,
            Err(error) => panic!("{error}"),
        }
    }

    pub fn try_new(file: String) -> Result<Self, String> {
        let mut store = Self { file, layouts: Vec::new(), pages: Vec::new(), write_timer: false };
        match store.load() {
            Ok(()) => Ok(store),
            Err(LoadError::Missing) => Ok(store),
            Err(LoadError::Invalid(message)) => {
                let invalid = format!("{}.invalid-{}", store.file, random_uuid());
                let _ = std::fs::rename(&store.file, &invalid);
                store.layouts.clear();
                store.pages.clear();
                log::warn("[kimi-desktop] invalid browser session state was preserved separately");
                let _ = message;
                Ok(store)
            }
            Err(LoadError::Io(message)) => Err(message),
        }
    }

    fn load(&mut self) -> Result<(), LoadError> {
        let contents = match std::fs::read_to_string(&self.file) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(LoadError::Missing),
            Err(error) => return Err(LoadError::Io(error.to_string())),
        };
        let parsed: Value = serde_json::from_str(&contents)
            .map_err(|_| LoadError::Invalid("Invalid browser session state".into()))?;
        let Some(state) = parsed.as_object() else {
            return Err(LoadError::Invalid("Invalid browser session state".into()));
        };
        let Some(layouts) = state.get("sessions").and_then(as_browser_panel_sessions) else {
            return Err(LoadError::Invalid("Invalid browser session state".into()));
        };
        if state.get("version").and_then(Value::as_i64) != Some(1) {
            return Err(LoadError::Invalid("Invalid browser session state".into()));
        }
        self.layouts = layouts;
        self.pages.clear();
        let Some(pages) = state.get("pages") else { return Ok(()); };
        let Some(pages) = pages.as_object() else { return Ok(()); };
        let browser_ids: Vec<String> = self
            .layouts
            .iter()
            .flat_map(|session| session.tabs.iter().map(|tab| tab.browser_id.clone()))
            .collect();
        for browser_id in browser_ids {
            let Some(page) = pages.get(&browser_id) else { continue; };
            if page.is_null() || !page.is_object() {
                continue;
            }
            let Some(url) = page.get("url") else { continue; };
            if !is_restorable_browser_url(url) {
                continue;
            }
            let Some(parsed_page) = parse_saved_page(page) else { continue; };
            let value = page_to_value(&parsed_page, false);
            if let Some(existing) = self.pages.iter_mut().find(|(id, _)| id == &browser_id) {
                existing.1 = value;
            } else {
                self.pages.push((browser_id, value));
            }
        }
        Ok(())
    }

    pub fn get_sessions(&self) -> Vec<BrowserPanelSession> {
        self.layouts.clone()
    }

    pub fn save_sessions(&mut self, sessions: Vec<BrowserPanelSession>) {
        let Ok(value) = serde_json::to_value(sessions_to_value(&sessions)) else {
            panic!("Invalid browser panel sessions");
        };
        let parsed = as_browser_panel_sessions(&value).expect("serialized sessions validate");
        if serde_json::to_string(&sessions_to_value(&parsed)).ok()
            == serde_json::to_string(&sessions_to_value(&self.layouts)).ok()
        {
            return;
        }
        self.layouts = parsed;
        self.schedule_write();
    }

    pub fn get_page(&self, browser_id: &str) -> Option<SavedBrowserPage> {
        if let Some((_, value)) = self.pages.iter().find(|(id, _)| id == browser_id) {
            if let Some(page) = parse_saved_page_lenient(value) {
                return Some(page);
            }
        }
        let tab = self
            .layouts
            .iter()
            .flat_map(|session| session.tabs.iter())
            .find(|tab| tab.browser_id == browser_id)?;
        Some(SavedBrowserPage {
            url: String::new(),
            title: tab.title.clone().unwrap_or_default(),
            zoom_factor: 1.0,
            muted: None,
            favicon: None,
        })
    }

    pub fn save_page(&mut self, browser_id: &str, page: SavedBrowserPage) {
        if !is_restorable_browser_url(&Value::String(page.url.clone())) {
            return;
        }
        let next = page_to_value(&page, true);
        if let Some((_, existing)) = self.pages.iter().find(|(id, _)| id == browser_id) {
            if serde_json::to_string(existing).ok() == serde_json::to_string(&next).ok() {
                return;
            }
        }
        if let Some((_, existing)) = self.pages.iter_mut().find(|(id, _)| id == browser_id) {
            *existing = next;
        } else {
            self.pages.push((browser_id.to_string(), next));
        }
        self.schedule_write();
    }

    pub fn delete_page(&mut self, browser_id: &str) {
        let next_layouts: Vec<BrowserPanelSession> = self
            .layouts
            .iter()
            .filter_map(|session| {
                let tabs: Vec<BrowserPanelTab> = session
                    .tabs
                    .iter()
                    .filter(|tab| tab.browser_id != browser_id)
                    .cloned()
                    .collect();
                if tabs.is_empty() {
                    return None;
                }
                let active_browser_id = if session.active_browser_id.as_deref() == Some(browser_id) {
                    None
                } else {
                    session.active_browser_id.clone()
                };
                Some(BrowserPanelSession {
                    session_id: session.session_id.clone(),
                    tabs,
                    active_browser_id,
                    visible: session.visible,
                })
            })
            .collect();
        let had_page = self.pages.iter().any(|(id, _)| id == browser_id);
        if !had_page
            && serde_json::to_string(&sessions_to_value(&next_layouts)).ok()
                == serde_json::to_string(&sessions_to_value(&self.layouts)).ok()
        {
            return;
        }
        self.pages.retain(|(id, _)| id != browser_id);
        self.layouts = next_layouts;
        BrowserPagePersistence::flush(self);
    }

    pub fn set_default_zoom(&mut self, factor: f64) {
        let mut ids: Vec<String> = self.pages.iter().map(|(id, _)| id.clone()).collect();
        for session in &self.layouts {
            for tab in &session.tabs {
                if !ids.iter().any(|id| id == &tab.browser_id) {
                    ids.push(tab.browser_id.clone());
                }
            }
        }
        for id in ids {
            if let Some(page) = self.get_page(&id) {
                let mut next = page;
                next.zoom_factor = factor;
                self.save_page(&id, next);
            }
        }
    }

    fn schedule_write(&mut self) {
        if self.write_timer {
            return;
        }
        self.write_timer = true;
    }

    pub fn has_pending_write(&self) -> bool {
        self.write_timer
    }

    /// Simulates the 250 ms timer callback (`writeTimer = setTimeout(...)`).
    pub fn fire_write_timer(&mut self) {
        if !self.write_timer {
            return;
        }
        self.write_timer = false;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.flush_inner()));
        if result.is_err() {
            log::error("[kimi-desktop] failed to persist browser sessions", None);
        }
    }

    fn flush_inner(&mut self) -> Result<(), String> {
        let path = Path::new(&self.file);
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
                }
            }
        }
        let temporary = format!("{}.tmp", self.file);
        let mut pages_map = Map::new();
        for (id, value) in &self.pages {
            pages_map.insert(id.clone(), value.clone());
        }
        let payload = json!({
            "version": 1,
            "sessions": sessions_to_value(&self.layouts),
            "pages": Value::Object(pages_map),
        });
        let serialized = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
        std::fs::write(&temporary, serialized).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&temporary, &self.file).map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn parse_saved_page_lenient(value: &Value) -> Option<SavedBrowserPage> {
    let object = value.as_object()?;
    let url = object.get("url")?.as_str()?.to_string();
    let favicon = object.get("favicon").and_then(Value::as_str).map(str::to_string);
    let muted = object.get("muted").and_then(Value::as_bool);
    let title = object.get("title").and_then(Value::as_str).unwrap_or("").to_string();
    let zoom_factor = object.get("zoomFactor").and_then(Value::as_f64).unwrap_or(1.0);
    Some(SavedBrowserPage { url, title, zoom_factor, muted, favicon })
}

impl BrowserPagePersistence for BrowserSessionStore {
    fn flush(&mut self) {
        self.write_timer = false;
        self.flush_inner().expect("persist browser session state");
    }
    fn set_default_zoom(&mut self, factor: f64) {
        BrowserSessionStore::set_default_zoom(self, factor);
    }
    fn get_page(&self, browser_id: &str) -> Option<SavedBrowserPage> {
        BrowserSessionStore::get_page(self, browser_id)
    }
    fn save_page(&mut self, browser_id: &str, page: SavedBrowserPage) {
        BrowserSessionStore::save_page(self, browser_id, page);
    }
    fn delete_page(&mut self, browser_id: &str) {
        BrowserSessionStore::delete_page(self, browser_id);
    }
}

enum LoadError {
    Missing,
    Invalid(String),
    Io(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("kimi-browser-session-{}-{}", name, random_uuid()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("state.json").to_string_lossy().into_owned()
    }

    #[test]
    fn restorable_urls_match_js_url_rules() {
        assert!(is_restorable_browser_url(&json!("")));
        assert!(is_restorable_browser_url(&json!("https://example.com/x")));
        assert!(is_restorable_browser_url(&json!("http://localhost:3000")));
        assert!(is_restorable_browser_url(&json!("file:///tmp/a.txt")));
        assert!(!is_restorable_browser_url(&json!("javascript:alert(1)")));
        assert!(!is_restorable_browser_url(&json!("not a url")));
        assert!(!is_restorable_browser_url(&json!(42)));
        let long = "a".repeat(1024 * 1024 + 1);
        assert!(!is_restorable_browser_url(&Value::String(long)));
    }

    #[test]
    fn persists_sessions_pages_and_survives_invalid_state() {
        let file = temp_file("persist");
        let mut store = BrowserSessionStore::new(file.clone());
        assert!(store.get_sessions().is_empty());
        let sessions = vec![BrowserPanelSession {
            session_id: "s1".into(),
            tabs: vec![BrowserPanelTab { browser_id: "b1".into(), title: Some("One".into()), custom_title: None }],
            active_browser_id: Some("b1".into()),
            visible: true,
        }];
        store.save_sessions(sessions.clone());
        assert!(store.has_pending_write());
        store.fire_write_timer();
        assert!(!store.has_pending_write());
        let reloaded = BrowserSessionStore::new(file.clone());
        assert_eq!(reloaded.get_sessions(), sessions);
        assert_eq!(reloaded.get_page("b1").unwrap().title, "One");

        let mut store = reloaded;
        let page = SavedBrowserPage {
            url: "https://example.com".into(),
            title: "x".repeat(600),
            zoom_factor: 1.25,
            muted: Some(true),
            favicon: Some("https://example.com/favicon.ico".into()),
        };
        store.save_page("b1", page.clone());
        assert!(store.has_pending_write());
        BrowserPagePersistence::flush(&mut store);
        let reloaded = BrowserSessionStore::new(file.clone());
        let stored = reloaded.get_page("b1").unwrap();
        assert_eq!(stored.url, "https://example.com");
        assert_eq!(stored.title.encode_utf16().count(), 512);
        assert_eq!(stored.zoom_factor, 1.25);
        assert_eq!(stored.muted, Some(true));
        assert_eq!(stored.favicon.as_deref(), Some("https://example.com/favicon.ico"));

        let mut store = reloaded;
        store.delete_page("b1");
        assert!(store.get_sessions().is_empty());
        assert!(store.get_page("b1").is_none());
        drop(store);

        // Invalid JSON is preserved separately and state resets.
        std::fs::write(&file, "{not json").unwrap();
        let store = BrowserSessionStore::new(file.clone());
        assert!(store.get_sessions().is_empty());
        let dir = Path::new(&file).parent().unwrap();
        let invalid: Vec<_> = std::fs::read_dir(dir).unwrap().filter_map(Result::ok).filter(|e| e.file_name().to_string_lossy().contains(".invalid-")).collect();
        assert_eq!(invalid.len(), 1);
    }

    #[test]
    fn default_zoom_applies_to_layout_tabs_and_pages() {
        let file = temp_file("zoom");
        let mut store = BrowserSessionStore::new(file);
        store.save_sessions(vec![BrowserPanelSession {
            session_id: "s1".into(),
            tabs: vec![BrowserPanelTab { browser_id: "b1".into(), title: None, custom_title: None }],
            active_browser_id: None,
            visible: false,
        }]);
        store.save_page("b1", SavedBrowserPage {
            url: "https://a.test".into(), title: "A".into(), zoom_factor: 1.0, muted: None, favicon: None,
        });
        store.set_default_zoom(1.5);
        assert_eq!(store.get_page("b1").unwrap().zoom_factor, 1.5);
    }
}
