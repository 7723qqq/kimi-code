//! Port of `apps/desktop/src/renderer/lib/browserFavicons.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserFavicons.ts";
pub const TS_LINES: usize = 69;
const REFRESH_INTERVAL_MS: i64 = 30_000;

pub fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map(|(_, r)| r)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("");
    if host.is_empty() { None } else { Some(host.to_string()) }
}

fn digest(value: &str) -> String {
    let mut hash: u32 = 0x811c9dc5;
    for unit in value.encode_utf16() {
        hash = hash.wrapping_mul(0x01000193) ^ (unit as u32);
    }
    // JS: hash = imul(hash ^ charCodeAt, 0x01000193)
    let mut hash2: u32 = 0x811c9dc5;
    for unit in value.encode_utf16() {
        let x = (hash2 ^ (unit as u32)) as i32;
        hash2 = (x.wrapping_mul(0x01000193)) as u32;
    }
    let _ = hash;
    to_base36(hash2)
}

fn to_base36(mut n: u32) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 { return "0".to_string(); }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

pub fn browser_favicon_digest(value: &str) -> String {
    digest(value)
}

pub fn browser_favicon_signature(tabs: &[(String, Option<String>)]) -> String {
    tabs.iter()
        .map(|(id, favicon)| match favicon {
            None => format!("{id}:"),
            Some(f) => format!("{id}:{}:{}", f.len(), digest(f)),
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaviconRecord {
    pub url: String,
    pub favicon: Option<String>,
}

pub struct BrowserFaviconSource {
    state: Arc<Mutex<FaviconSourceState>>,
}

struct FaviconSourceState {
    by_host: HashMap<String, String>,
    loaded_at: i64,
}

impl BrowserFaviconSource {
    pub fn new() -> Self {
        Self { state: Arc::new(Mutex::new(FaviconSourceState { by_host: HashMap::new(), loaded_at: i64::MIN })) }
    }

    pub fn refresh(&self, force: bool, now: i64, load: &dyn Fn() -> Vec<FaviconRecord>) -> bool {
        let mut st = self.state.lock().unwrap();
        if !force && now.saturating_sub(st.loaded_at) < REFRESH_INTERVAL_MS {
            return false;
        }
        let mut next = HashMap::new();
        for entry in load() {
            if let Some(host) = host_of(&entry.url) {
                if let Some(favicon) = entry.favicon {
                    if !favicon.is_empty() && !next.contains_key(&host) {
                        next.insert(host, favicon);
                    }
                }
            }
        }
        st.by_host = next;
        st.loaded_at = now;
        true
    }

    pub fn favicon(&self, url: &str) -> Option<String> {
        let host = host_of(url)?;
        self.state.lock().unwrap().by_host.get(&host).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn hosts_and_signature() {
        assert_eq!(host_of("https://example.com:8080/a"), Some("example.com".into()));
        assert_eq!(host_of("not a url"), None);
        let sig = browser_favicon_signature(&[("a".into(), None), ("b".into(), Some("x".into()))]);
        assert!(sig.starts_with(&format!("a:,b:1:{}", digest("x"))));
    }

    #[core::prelude::v1::test]
    fn caches_by_host_and_throttles() {
        let src = BrowserFaviconSource::new();
        let records = vec![
            FaviconRecord { url: "https://a.com/1".into(), favicon: Some("A".into()) },
            FaviconRecord { url: "https://a.com/2".into(), favicon: Some("B".into()) },
            FaviconRecord { url: "https://b.com/".into(), favicon: None },
        ];
        assert!(src.refresh(false, 1000, &|| records.clone()));
        assert_eq!(src.favicon("https://a.com/x").as_deref(), Some("A"));
        assert_eq!(src.favicon("https://b.com/x"), None);
        assert!(!src.refresh(false, 2000, &|| records.clone()));
        assert!(src.refresh(true, 2000, &|| records.clone()));
    }
}