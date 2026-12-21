//! Port of `packages/app-components/src/chat/tool-calls/browserPages.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browserPages.ts";
pub const TS_LINES: usize = 86;
const QUERY_LIMIT: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedBrowserUrl {
    pub protocol: String,
    pub host: String,
    pub pathname: String,
    pub search: String,
}

pub fn parse_browser_url(value: &str) -> Option<ParsedBrowserUrl> {
    let colon = value.find(':')?;
    let scheme = value[..colon].to_ascii_lowercase();
    if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        return None;
    }
    let rest = &value[colon + 1..];
    let (host, path_and_query) = if let Some(after) = rest.strip_prefix("//") {
        match after.find('/') {
            Some(index) => (after[..index].to_ascii_lowercase(), &after[index..]),
            None => (after.to_ascii_lowercase(), "/"),
        }
    } else {
        (String::new(), if rest.starts_with('/') { rest } else { return None })
    };
    let hashless = &path_and_query[..path_and_query.find('#').unwrap_or(path_and_query.len())];
    let (path, search) = match hashless.find('?') {
        Some(index) => (&hashless[..index], hashless[index..].to_string()),
        None => (hashless, String::new()),
    };
    Some(ParsedBrowserUrl { protocol: format!("{scheme}:"), host, pathname: path.to_string(), search })
}

pub fn browser_page_key(value: &serde_json::Value) -> Option<String> {
    let text = value.as_str()?;
    if text.is_empty() { return None; }
    let parsed = parse_browser_url(text)?;
    if !matches!(parsed.protocol.as_str(), "http:" | "https:" | "file:") { return None; }
    let mut path = parsed.pathname;
    if path.len() > 1 && path.ends_with('/') {
        let trimmed = path.trim_end_matches('/');
        path = if trimmed.is_empty() { "/".into() } else { trimmed.to_string() };
    }
    Some(format!("{}//{}{}{}", parsed.protocol, parsed.host, path, parsed.search))
}

fn decoded(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&value[i + 1..i + 3], 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| value.to_string())
}

pub fn readable_browser_url(key: &str) -> String {
    let Some(parsed) = parse_browser_url(key) else { return key.to_string(); };
    let path = if parsed.pathname == "/" { String::new() } else { decoded(&parsed.pathname) };
    let query = decoded(&parsed.search);
    let host = if parsed.protocol == "file:" { "" } else { &parsed.host };
    format!("{host}{path}{}", if query.len() <= QUERY_LIMIT { query.as_str() } else { "" })
}

pub fn browser_page_host(key: &str) -> String {
    parse_browser_url(key).map(|p| p.host).unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct TabPage {
    url: String,
    title: Option<String>,
    stale_title: Option<String>,
    lagging: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BrowserPageTracker {
    tabs: HashMap<String, TabPage>,
    titles: HashMap<String, String>,
    names: HashMap<String, String>,
}

fn trimmed_opt(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

impl BrowserPageTracker {
    pub fn new() -> Self { Self::default() }

    pub fn observe(&mut self, tab_id: &str, url: &str, title: Option<&str>, via: Option<&str>) {
        let previous = self.tabs.get(tab_id).cloned();
        let moved = previous.as_ref().is_some_and(|p| p.url != url);
        let stale_title = if moved {
            previous.as_ref().and_then(|p| p.title.clone().or_else(|| p.stale_title.clone()))
        } else {
            previous.as_ref().and_then(|p| p.stale_title.clone())
        };
        let shown = trimmed_opt(title);
        let carried = shown.is_some() && shown == stale_title;
        let trusted = if shown.is_some() && !carried && !(moved && previous.as_ref().is_some_and(|p| p.lagging)) { shown.clone() } else { None };
        if let Some(trusted) = &trusted {
            self.titles.insert(url.to_string(), trusted.clone());
        }
        if moved {
            if let Some(name) = trimmed_opt(via) {
                self.names.entry(url.to_string()).or_insert(name);
            }
        }
        let shown_is_none = shown.is_none();
        let trusted_is_none = trusted.is_none();
        let tab = TabPage {
            url: url.to_string(),
            title: trusted.clone().or_else(|| if moved { None } else { previous.as_ref().and_then(|p| p.title.clone()) }),
            stale_title: if trusted_is_none { shown } else { stale_title },
            lagging: if shown_is_none { previous.as_ref().map(|p| p.lagging).unwrap_or(false) } else { trusted_is_none },
        };
        self.tabs.insert(tab_id.to_string(), tab);
    }

    pub fn seed(&mut self, tab_id: &str, url: &str, title: Option<&str>) {
        if !self.tabs.contains_key(tab_id) {
            self.tabs.insert(tab_id.to_string(), TabPage { url: url.to_string(), title: trimmed_opt(title), stale_title: None, lagging: false });
        }
    }

    pub fn current(&self, tab_id: &str) -> Option<&str> {
        self.tabs.get(tab_id).map(|p| p.url.as_str())
    }

    pub fn label(&self, url: &str) -> Option<&str> {
        self.titles.get(url).or_else(|| self.names.get(url)).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn parses_keys_and_tracks_titles() {
        assert_eq!(browser_page_key(&json!("https://Example.com/a/?x=1#h")).as_deref(), Some("https://example.com/a?x=1"));
        assert_eq!(browser_page_key(&json!("about:blank")), None);
        assert_eq!(browser_page_key(&json!("")), None);
        assert_eq!(readable_browser_url("https://example.com/a%20b?q=1"), "example.com/a b?q=1");
        assert_eq!(browser_page_host("https://example.com/a"), "example.com");
        assert_eq!(browser_page_host("bad"), "");
        let mut tracker = BrowserPageTracker::new();
        tracker.observe("t1", "https://a.test/", Some("A"), None);
        assert_eq!(tracker.label("https://a.test/"), Some("A"));
        tracker.observe("t1", "https://b.test/", Some("A"), Some("Docs"));
        assert_eq!(tracker.current("t1"), Some("https://b.test/"));
        assert_eq!(tracker.label("https://b.test/"), Some("Docs"));
        tracker.observe("t1", "https://b.test/", None, None);
        assert_eq!(tracker.current("t1"), Some("https://b.test/"));
        tracker.seed("t2", "https://c.test/", Some("C"));
        tracker.seed("t2", "https://d.test/", Some("D"));
        assert_eq!(tracker.current("t2"), Some("https://c.test/"));
    }
}