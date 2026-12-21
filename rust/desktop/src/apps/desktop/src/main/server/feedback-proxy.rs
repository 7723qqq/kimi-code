//! Ported from apps/desktop/src/main/server/feedback-proxy.ts (67 lines).
//! PAC chain parsing and the per-PAC dispatcher cache; the dispatcher itself
//! is the agent-core proxy utility.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub const MAX_CACHED_PAC_DISPATCHERS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackProxyResolutionError {
    pub message: String,
}

impl FeedbackProxyResolutionError {
    pub fn new() -> Self {
        Self { message: "System proxy resolution failed; refusing to connect directly.".into() }
    }
}

impl Default for FeedbackProxyResolutionError {
    fn default() -> Self {
        Self::new()
    }
}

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
            "SOCKS5" | "SOCKS" => "socks5",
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
                return Err(FeedbackProxyResolutionError { message: error });
            }
            return Err(FeedbackProxyResolutionError::new());
        }
    };
    let mut cache = dispatchers().lock().unwrap();
    if !cache.contains_key(&pac) {
        let chain = proxy_chain_from_pac_result(&pac);
        if chain.is_empty() {
            return Err(FeedbackProxyResolutionError::new());
        }
        if cache.len() >= MAX_CACHED_PAC_DISPATCHERS {
            cache.clear();
        }
        cache.insert(pac.clone(), chain.len());
    }
    Ok(cache.get(&pac).copied().map(|count| count.to_string()))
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
        .map_err(|e| e.message)?
        .is_none()
    {
        return Err("resolver ok".into());
    }
    if resolve_feedback_proxy_delegate("x", || Err("boom".into())).is_ok() {
        return Err("resolver error".into());
    }
    if resolve_feedback_proxy_delegate("x", || Err("TimeoutError".to_string()))
        .map_err(|e| e.message)
        .ok()
        .flatten()
        .as_deref()
        != Some("TimeoutError")
    {
        return Err("timeout passthrough".into());
    }
    if resolve_feedback_proxy_delegate("x", || Ok("".into())).is_ok() {
        return Err("empty chain must fail".into());
    }
    Ok(())
}
