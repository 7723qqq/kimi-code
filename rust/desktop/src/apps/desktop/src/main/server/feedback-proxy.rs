//! Ported from apps/desktop/src/main/server/feedback-proxy.ts (67 lines).
//! PAC chain parsing and the per-PAC dispatcher cache; the dispatcher itself
//! is the agent-core proxy utility.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub use crate::apps::desktop::src::shared::feedback_proxy::{
    proxyChainFromPacResult, FeedbackProxyResolutionError,
    MAX_CACHED_PAC_DISPATCHERS,
};

pub const TS_LINES: usize = 67;
pub const TS_FUNCTIONS: &[&str] = &["createDesktopFeedbackProxyResolver"];

/// server/feedback-proxy.ts: proxyChainFromPacResult
/// `PROXY`/`HTTPS`/`SOCKS5`/`SOCKS4` entries become `scheme://authority`
/// candidates; `DIRECT` becomes `None`; QUIC, empty authorities, authorities
/// with `/ ? #` or whitespace, and userinfo are dropped.
pub fn proxy_chain_from_pac_result(pac: &str) -> Vec<Option<String>> {
    let mut chain: Vec<Option<String>> = Vec::new();
    for raw_entry in pac.split(';') {
        let entry = raw_entry.trim();
        if entry.is_empty() {
            continue;
        }
        let (kind, authority) = match entry.split_once(char::is_whitespace) {
            Some((kind, rest)) => (kind.trim(), Some(rest.trim())),
            None => (entry, None),
        };
        let kind = kind.to_ascii_uppercase();
        if !matches!(kind.as_str(), "DIRECT" | "PROXY" | "HTTPS" | "SOCKS" | "SOCKS5" | "SOCKS4" | "QUIC") {
            continue;
        }
        if kind == "DIRECT" {
            if authority.is_none() && !chain.contains(&None) {
                chain.push(None);
            }
            continue;
        }
        let Some(authority) = authority.filter(|value| !value.is_empty()) else {
            continue;
        };
        if kind == "QUIC" || authority.contains(['/', '?', '#']) || authority.chars().any(|c| c.is_whitespace()) {
            continue;
        }
        let scheme = match kind.as_str() {
            "PROXY" => "http",
            "HTTPS" => "https",
            "SOCKS5" => "socks5",
            _ => "socks4",
        };
        let candidate = format!("{scheme}://{authority}");
        if let Some((_, rest)) = candidate.split_once("://") {
            let host = rest.split([':', '/', '?', '#']).next().unwrap_or("");
            if host.is_empty() || rest.contains('@') {
                continue;
            }
        }
        if !chain.iter().any(|entry| entry.as_deref() == Some(candidate.as_str())) {
            chain.push(Some(candidate));
        }
    }
    chain
}

fn dispatchers() -> &'static Mutex<HashMap<String, usize>> {
    static CACHE: std::sync::OnceLock<Mutex<HashMap<String, usize>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// server/feedback-proxy.ts: createDesktopFeedbackProxyResolver — one cached
/// dispatcher per PAC string, capped at 16 entries (cleared when full).
pub fn resolve_feedback_proxy_delegate(
    pac: &str,
    resolve_proxy: impl FnOnce() -> Result<String, String>,
) -> Result<Option<String>, FeedbackProxyResolutionError> {
    let pac = match resolve_proxy() {
        Ok(pac) => pac,
        Err(error) => {
            if error == "AbortError" || error == "TimeoutError" {
                return Err(FeedbackProxyResolutionError::with_message(error));
            }
            return Err(FeedbackProxyResolutionError::default());
        }
    };
    let mut cache = dispatchers().lock().unwrap();
    if !cache.contains_key(&pac) {
        let chain = proxy_chain_from_pac_result(&pac);
        if chain.is_empty() {
            return Err(FeedbackProxyResolutionError::default());
        }
        if cache.len() >= MAX_CACHED_PAC_DISPATCHERS {
            cache.clear();
        }
        cache.insert(pac.clone(), chain.len());
    }
    Ok(cache.get(&pac).copied().map(|count| count.to_string()))
}

pub fn create_desktop_feedback_proxy_resolver(
    resolve_proxy: impl FnMut() -> Result<String, String>,
) -> impl FnMut(&str) -> Result<Option<String>, FeedbackProxyResolutionError> {
    let mut resolve_proxy = resolve_proxy;
    move |pac: &str| {
        resolve_feedback_proxy_delegate(pac, || resolve_proxy())
    }
}

pub fn createDesktopFeedbackProxyResolver(
    resolve_proxy: impl FnMut() -> Result<String, String>,
) -> impl FnMut(&str) -> Result<Option<String>, FeedbackProxyResolutionError> {
    create_desktop_feedback_proxy_resolver(resolve_proxy)
}

pub fn feedback_proxy_self_checks() -> Result<(), String> {
    let chain = proxy_chain_from_pac_result(
        "PROXY 127.0.0.1:8080; SOCKS5 10.0.0.1:1080; DIRECT; HTTPS secure.test:443; QUIC quic.test:443; SOCKS4 s4.test:1080; PROXY ; PROXY bad/path:1; PROXY user:pass@host:1; FOO x:1",
    );
    let want = vec![
        Some("http://127.0.0.1:8080".to_string()),
        Some("socks5://10.0.0.1:1080".to_string()),
        None,
        Some("https://secure.test:443".to_string()),
        Some("socks4://s4.test:1080".to_string()),
    ];
    if chain != want {
        return Err(format!("chain: {chain:?}"));
    }
    if !proxy_chain_from_pac_result("DIRECT").iter().any(|entry| entry.is_none()) {
        return Err("direct".into());
    }
    if proxy_chain_from_pac_result("PROXY host:1; PROXY host:1").len() != 1 {
        return Err("dedupe".into());
    }
    if !proxy_chain_from_pac_result("").is_empty() {
        return Err("empty pac".into());
    }
    if resolve_feedback_proxy_delegate("PROXY h:1", || Ok("PROXY h:1".into()))
        .map_err(|e| e.message.clone())?
        .is_none()
    {
        return Err("resolver ok".into());
    }
    if resolve_feedback_proxy_delegate("x", || Err("boom".into())).is_ok() {
        return Err("resolver error".into());
    }
    if !matches!(
        resolve_feedback_proxy_delegate("x", || Err("TimeoutError".to_string())),
        Err(ref e) if e.message == "TimeoutError"
    ) {
        return Err("timeout passthrough".into());
    }
    if resolve_feedback_proxy_delegate("x", || Ok("".into())).is_ok() {
        return Err("empty chain must fail".into());
    }
    Ok(())
}
