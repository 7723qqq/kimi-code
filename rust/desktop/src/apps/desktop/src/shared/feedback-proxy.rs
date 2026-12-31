//! Port of `apps/desktop/src/shared/feedback-proxy.ts` (77 lines).
//!
//! PAC chain parsing and cached per-PAC proxy resolver shared by desktop
//! main/backend feedback upload paths.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub const TS_SOURCE: &str = "apps/desktop/src/shared/feedback-proxy.ts";
pub const TS_LINES: usize = 77;

pub const TS_FUNCTIONS: &[&str] = &[
    "proxyChainFromPacResult",
    "createPacFeedbackProxyResolver",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("FeedbackProxyResolutionError", "class"),
    ("proxyChainFromPacResult", "function"),
    ("FeedbackProxyResolver", "type"),
    ("PacResolvingFeedbackProxyResolver", "type"),
    ("createPacFeedbackProxyResolver", "function"),
];

pub const MAX_CACHED_PAC_DISPATCHERS: usize = 16;
pub const ERR_FEEDBACK_PROXY_RESOLUTION: &str = "ERR_FEEDBACK_PROXY_RESOLUTION";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedbackProxyResolutionError {
    pub code: &'static str,
    pub name: &'static str,
    pub message: String,
    pub cause: Option<String>,
}

impl FeedbackProxyResolutionError {
    pub fn new(cause: Option<String>) -> Self {
        Self {
            code: ERR_FEEDBACK_PROXY_RESOLUTION,
            name: "FeedbackProxyResolutionError",
            message: "System proxy resolution failed; refusing to connect directly.".to_string(),
            cause,
        }
    }

    pub fn with_message(message: impl Into<String>) -> Self {
        Self {
            code: ERR_FEEDBACK_PROXY_RESOLUTION,
            name: "FeedbackProxyResolutionError",
            message: message.into(),
            cause: None,
        }
    }
}

impl Default for FeedbackProxyResolutionError {
    fn default() -> Self {
        Self::new(None)
    }
}

impl std::fmt::Display for FeedbackProxyResolutionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FeedbackProxyResolutionError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeedbackProxyError {
    Resolution(FeedbackProxyResolutionError),
    Abort(String),
    Timeout(String),
}

impl std::fmt::Display for FeedbackProxyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Resolution(err) => err.fmt(f),
            Self::Abort(msg) | Self::Timeout(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for FeedbackProxyError {}

/// Parsed PAC proxy chain dispatcher descriptor (mirrors `createPacProxyDispatcher(chain)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PacProxyDispatcher {
    pub chain: Vec<Option<String>>,
}

/// `proxyChainFromPacResult`: parses a PAC result string (`;`-delimited) into
/// a deduplicated chain of `Some("scheme://authority")` or `None` (`DIRECT`).
pub fn proxy_chain_from_pac_result(pac: &str) -> Vec<Option<String>> {
    let mut chain: Vec<Option<String>> = Vec::new();
    for raw_entry in pac.split(';') {
        let entry = raw_entry.trim();
        if entry.is_empty() {
            continue;
        }
        let (raw_kind, raw_authority) = match entry.split_once(char::is_whitespace) {
            Some((kind, rest)) => (kind.trim(), Some(rest.trim())),
            None => (entry, None),
        };
        let kind = raw_kind.to_ascii_uppercase();
        if !matches!(
            kind.as_str(),
            "DIRECT" | "PROXY" | "HTTPS" | "SOCKS" | "SOCKS5" | "SOCKS4" | "QUIC"
        ) {
            continue;
        }
        if kind == "DIRECT" {
            if raw_authority.is_none() && !chain.contains(&None) {
                chain.push(None);
            }
            continue;
        }
        let Some(authority) = raw_authority.filter(|value| !value.is_empty()) else {
            continue;
        };
        if kind == "QUIC"
            || authority.contains(['/', '?', '#'])
            || authority.chars().any(char::is_whitespace)
        {
            continue;
        }
        let scheme = match kind.as_str() {
            "PROXY" => "http",
            "HTTPS" => "https",
            "SOCKS5" => "socks5",
            _ => "socks4",
        };
        let candidate = format!("{scheme}://{authority}");
        // Validate authority: non-empty hostname and no userinfo (`@`).
        if let Some((_, rest)) = candidate.split_once("://") {
            if rest.contains('@') {
                continue;
            }
            let host = if rest.starts_with('[') {
                match rest.find(']') {
                    Some(end) => &rest[1..end],
                    None => "",
                }
            } else {
                rest.split(':').next().unwrap_or("")
            };
            if host.is_empty() {
                continue;
            }
        }
        if !chain.iter().any(|item| item.as_deref() == Some(candidate.as_str())) {
            chain.push(Some(candidate));
        }
    }
    chain
}

pub fn proxyChainFromPacResult(pac: &str) -> Vec<Option<String>> {
    proxy_chain_from_pac_result(pac)
}

pub type RawPacResolver = Arc<dyn Fn(&str) -> Result<String, FeedbackProxyError> + Send + Sync>;

/// Mirrors `PacResolvingFeedbackProxyResolver`: resolves PAC strings and caches
/// up to `MAX_CACHED_PAC_DISPATCHERS` parsed dispatchers.
#[derive(Clone)]
pub struct PacResolvingFeedbackProxyResolver {
    resolve_pac_raw: RawPacResolver,
    dispatchers: Arc<Mutex<HashMap<String, PacProxyDispatcher>>>,
}

impl PacResolvingFeedbackProxyResolver {
    pub fn resolve_pac(&self, url: &str) -> Result<String, FeedbackProxyError> {
        match (self.resolve_pac_raw)(url) {
            Ok(pac) => Ok(pac),
            Err(err @ FeedbackProxyError::Resolution(_)) => Err(err),
            Err(err @ FeedbackProxyError::Abort(_)) => Err(err),
            Err(err @ FeedbackProxyError::Timeout(_)) => Err(err),
        }
    }

    pub fn resolve(&self, url: &str) -> Result<PacProxyDispatcher, FeedbackProxyError> {
        let pac = self.resolve_pac(url)?;
        let mut cache = self.dispatchers.lock().unwrap();
        if !cache.contains_key(&pac) {
            let chain = proxy_chain_from_pac_result(&pac);
            if chain.is_empty() {
                return Err(FeedbackProxyError::Resolution(
                    FeedbackProxyResolutionError::default(),
                ));
            }
            if cache.len() >= MAX_CACHED_PAC_DISPATCHERS {
                cache.clear();
            }
            cache.insert(pac.clone(), PacProxyDispatcher { chain });
        }
        Ok(cache.get(&pac).cloned().unwrap())
    }

    pub fn cache_len(&self) -> usize {
        self.dispatchers.lock().unwrap().len()
    }
}

pub fn create_pac_feedback_proxy_resolver(
    resolve_pac_raw: RawPacResolver,
) -> PacResolvingFeedbackProxyResolver {
    PacResolvingFeedbackProxyResolver {
        resolve_pac_raw,
        dispatchers: Arc::new(Mutex::new(HashMap::new())),
    }
}

pub fn createPacFeedbackProxyResolver(
    resolve_pac_raw: RawPacResolver,
) -> PacResolvingFeedbackProxyResolver {
    create_pac_feedback_proxy_resolver(resolve_pac_raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[core::prelude::v1::test]
    fn parses_and_deduplicates_pac_proxy_chains() {
        let chain = proxy_chain_from_pac_result(
            "PROXY 127.0.0.1:8080; SOCKS5 10.0.0.1:1080; DIRECT; HTTPS secure.test:443; QUIC quic.test:443; SOCKS4 s4.test:1080; SOCKS legacy.test:1080; PROXY 127.0.0.1:8080; DIRECT; PROXY ; PROXY bad/path:1; PROXY user:pass@host:1; DIRECT extra",
        );
        assert_eq!(
            chain,
            vec![
                Some("http://127.0.0.1:8080".to_string()),
                Some("socks5://10.0.0.1:1080".to_string()),
                None,
                Some("https://secure.test:443".to_string()),
                Some("socks4://s4.test:1080".to_string()),
                Some("socks4://legacy.test:1080".to_string()),
            ]
        );
    }

    #[core::prelude::v1::test]
    fn caches_dispatchers_and_evicts_at_limit() {
        let counter = Arc::new(AtomicUsize::new(0));
        let counter_clone = counter.clone();
        let resolver = create_pac_feedback_proxy_resolver(Arc::new(move |url| {
            let n = counter_clone.fetch_add(1, Ordering::SeqCst);
            Ok(format!("PROXY {url}:{}", 8000 + n))
        }));

        let first = resolver.resolve("proxy.local").unwrap();
        assert_eq!(first.chain, vec![Some("http://proxy.local:8000".to_string())]);
        assert_eq!(resolver.cache_len(), 1);

        // Fill cache past MAX_CACHED_PAC_DISPATCHERS to verify reset behavior.
        for i in 0..MAX_CACHED_PAC_DISPATCHERS {
            let _ = resolver.resolve(&format!("p{i}.local")).unwrap();
        }
        assert_eq!(resolver.cache_len(), 1);
    }

    #[core::prelude::v1::test]
    fn rejects_empty_pac_and_preserves_abort_errors() {
        let empty = create_pac_feedback_proxy_resolver(Arc::new(|_| Ok("QUIC only.test:443".into())));
        assert!(matches!(
            empty.resolve("https://example.com"),
            Err(FeedbackProxyError::Resolution(err)) if err.code == ERR_FEEDBACK_PROXY_RESOLUTION
        ));

        let aborted = create_pac_feedback_proxy_resolver(Arc::new(|_| {
            Err(FeedbackProxyError::Abort("aborted".into()))
        }));
        assert!(matches!(
            aborted.resolve("https://example.com"),
            Err(FeedbackProxyError::Abort(_))
        ));
    }
}
