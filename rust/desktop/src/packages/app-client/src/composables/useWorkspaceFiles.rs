//! Port of `packages/app-client/src/composables/useWorkspaceFiles.ts`.
//!
//! The TS composable reads Pinia stores and the daemon API. Rust keeps the pure
//! helpers: pull-request normalization/equality, the image-too-large check, the
//! bounded image-blob LRU and the suggest-fallback policy.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceFiles.ts";
pub const TS_LINES: usize = 460;

pub const TS_FUNCTIONS: &[&str] = &["useWorkspaceFiles"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("useWorkspaceFiles", "function")];

pub const IMAGE_STREAM_MAX_BYTES: usize = 50 * 1024 * 1024;
pub const IMAGE_BLOB_CACHE_MAX_ENTRIES: usize = 8;
pub const IMAGE_BLOB_CACHE_MAX_BYTES: usize = 64 * 1024 * 1024;
pub const FS_TOO_LARGE_CODE: i64 = 41302;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub state: String,
    pub url: String,
}

/// `toSessionPullRequest`: null for missing input or an unknown state.
pub fn to_session_pull_request(pr: Option<&Value>) -> Option<PullRequest> {
    let pr = pr?;
    if pr.is_null() {
        return None;
    }
    let state = pr.get("state").and_then(Value::as_str)?;
    if !matches!(state, "open" | "closed" | "merged") {
        return None;
    }
    Some(PullRequest {
        number: pr.get("number").and_then(Value::as_u64)?,
        state: state.to_string(),
        url: pr.get("url").and_then(Value::as_str)?.to_string(),
    })
}

/// `samePullRequest`: both missing is equal; otherwise all three fields match.
pub fn same_pull_request(a: Option<&PullRequest>, b: Option<&PullRequest>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.number == b.number && a.state == b.state && a.url == b.url,
        _ => false,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileReadError {
    pub is_file_too_large: bool,
    pub api_code: Option<i64>,
}

/// `isImageTooLargeError`: the file-too-large error or the 41302 daemon code.
pub fn is_image_too_large_error(error: &FileReadError) -> bool {
    error.is_file_too_large || error.api_code == Some(FS_TOO_LARGE_CODE)
}

/// LRU of object URLs keyed by file, bounded by entry count and total bytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImageBlobCache {
    entries: Vec<(String, (String, usize))>,
    bytes: usize,
    pub revoked: Vec<String>,
}

impl ImageBlobCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn url(&self, key: &str) -> Option<&str> {
        self.entries.iter().find(|(existing, _)| existing == key).map(|(_, (url, _))| url.as_str())
    }

    /// A hit refreshes recency; a miss loads (null when the blob is too large)
    /// and evicts down to both limits, keeping at least one entry.
    pub fn get_or_insert(&mut self, key: &str, load: impl FnOnce() -> Option<(String, usize)>) -> Option<String> {
        if let Some(index) = self.entries.iter().position(|(existing, _)| existing == key) {
            let entry = self.entries.remove(index);
            let url = entry.1 .0.clone();
            self.entries.push(entry);
            return Some(url);
        }
        let (url, size) = load()?;
        if size > IMAGE_STREAM_MAX_BYTES {
            return None;
        }
        self.entries.push((key.to_string(), (url.clone(), size)));
        self.bytes += size;
        while self.entries.len() > IMAGE_BLOB_CACHE_MAX_ENTRIES
            || (self.bytes > IMAGE_BLOB_CACHE_MAX_BYTES && self.entries.len() > 1)
        {
            let (_, (oldest_url, oldest_bytes)) = self.entries.remove(0);
            self.bytes -= oldest_bytes;
            self.revoked.push(oldest_url);
        }
        Some(url)
    }
}

/// Suggest endpoint fallback state: after one 404 the daemon is known to lack
/// `suggestFiles` and `searchFiles` is used instead.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SuggestFallback {
    pub unavailable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestRoute {
    Suggest,
    Search,
    Rethrow,
}

/// `suggestInWorkspace` branch: use suggest until a 404 flips to search.
pub fn suggest_route(unavailable: bool, error_code: Option<i64>) -> SuggestRoute {
    if unavailable {
        return SuggestRoute::Search;
    }
    match error_code {
        None => SuggestRoute::Suggest,
        Some(404) => SuggestRoute::Search,
        Some(_) => SuggestRoute::Rethrow,
    }
}

/// After a roots-suggest failure with several roots, only the roots that still
/// answer are retried together with the work dir (single roots rethrow).
pub fn reachable_roots_retry(root_count: usize, reachable: &[bool]) -> Option<Vec<bool>> {
    if root_count <= 1 {
        return None;
    }
    Some(reachable.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn normalizes_and_compares_pull_requests() {
        let open = json!({ "number": 1, "state": "open", "url": "u" });
        let normalized = to_session_pull_request(Some(&open)).unwrap();
        assert_eq!(normalized, PullRequest { number: 1, state: "open".into(), url: "u".into() });
        assert!(to_session_pull_request(None).is_none());
        assert!(to_session_pull_request(Some(&Value::Null)).is_none());
        assert!(to_session_pull_request(Some(&json!({ "number": 1, "state": "weird", "url": "u" }))).is_none());
        assert!(to_session_pull_request(Some(&json!({ "state": "open", "url": "u" }))).is_none());
        assert!(same_pull_request(None, None));
        assert!(!same_pull_request(None, Some(&normalized)));
        assert!(same_pull_request(Some(&normalized), Some(&normalized.clone())));
        assert!(!same_pull_request(Some(&normalized), Some(&PullRequest { state: "closed".into(), ..PullRequest { number: 1, state: "open".into(), url: "u".into() } })));
    }

    #[core::prelude::v1::test]
    fn classifies_too_large_errors() {
        assert!(is_image_too_large_error(&FileReadError { is_file_too_large: true, api_code: None }));
        assert!(is_image_too_large_error(&FileReadError { is_file_too_large: false, api_code: Some(FS_TOO_LARGE_CODE) }));
        assert!(!is_image_too_large_error(&FileReadError { is_file_too_large: false, api_code: Some(404) }));
    }

    #[core::prelude::v1::test]
    fn caches_images_with_lru_and_limits() {
        let mut cache = ImageBlobCache::new();
        assert_eq!(cache.get_or_insert("a", || Some(("blob:a".into(), 10))), Some("blob:a".into()));
        assert_eq!(cache.get_or_insert("b", || Some(("blob:b".into(), 10))), Some("blob:b".into()));
        // A hit refreshes recency.
        assert_eq!(cache.get_or_insert("a", || None), Some("blob:a".into()));
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.bytes(), 20);
        // Oversized blobs are dropped.
        assert_eq!(cache.get_or_insert("huge", || Some(("blob:h".into(), IMAGE_STREAM_MAX_BYTES + 1))), None);
        // The entry cap evicts the least recently used.
        for index in 0..IMAGE_BLOB_CACHE_MAX_ENTRIES {
            cache.get_or_insert(&format!("k{index}"), || Some((format!("blob:{index}"), 1)));
        }
        assert!(cache.len() <= IMAGE_BLOB_CACHE_MAX_ENTRIES);
        assert!(!cache.revoked.is_empty());
        // The byte cap keeps at least one entry.
        let mut heavy = ImageBlobCache::new();
        heavy.get_or_insert("one", || Some(("blob:1".into(), IMAGE_BLOB_CACHE_MAX_BYTES)));
        assert_eq!(heavy.len(), 1);
        heavy.get_or_insert("two", || Some(("blob:2".into(), IMAGE_BLOB_CACHE_MAX_BYTES)));
        assert_eq!(heavy.len(), 1);
        assert_eq!(heavy.url("two"), Some("blob:2"));
    }

    #[core::prelude::v1::test]
    fn routes_suggest_fallbacks() {
        assert_eq!(suggest_route(false, None), SuggestRoute::Suggest);
        assert_eq!(suggest_route(false, Some(404)), SuggestRoute::Search);
        assert_eq!(suggest_route(false, Some(500)), SuggestRoute::Rethrow);
        assert_eq!(suggest_route(true, Some(500)), SuggestRoute::Search);
        assert_eq!(reachable_roots_retry(1, &[false]), None);
        assert_eq!(reachable_roots_retry(3, &[true, false, true]), Some(vec![true, false, true]));
    }
}
