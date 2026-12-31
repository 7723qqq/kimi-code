//! Port of `packages/app-client/src/client/turnFileHistory.ts`.
//!
//! The TS module memoizes turn file-change/content requests with abort-aware
//! promise caches. Rust keeps the cache machinery: in-flight ownership by
//! signal generation, settlement callbacks, entry caps and the content byte
//! budget.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

pub const TS_SOURCE: &str = "packages/app-client/src/client/turnFileHistory.ts";
pub const TS_LINES: usize = 174;

pub const TS_FUNCTIONS: &[&str] = &["clearTurnFileHistorySession", "turnFileChangesFetcher", "turnFileContentFetcher"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("clearTurnFileHistorySession", "function"),
    ("turnFileChangesFetcher", "function"),
    ("turnFileContentFetcher", "function"),
];

pub const CACHE_CAP: usize = 500;
pub const CONTENT_CACHE_ENTRY_CAP: usize = 500;
pub const CONTENT_CACHE_BYTE_BUDGET: usize = 32 * 1024 * 1024;

/// `MAX_TURN_DIFF_CHARS` from app-core; content entries over twice that are dropped.
pub const CONTENT_ENTRY_BYTE_CAP: usize = crate::packages::app_core::src::client::diff_lines::MAX_TURN_DIFF_CHARS * 2;

/// `sessionId:turnId`-style key; the session prefix drives `clearTurnFileHistorySession`.
pub fn cache_key(parts: &[&str]) -> String {
    parts.join(":")
}

pub fn session_prefix(session_id: &str) -> String {
    format!("{session_id}:")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signal {
    pub generation: u64,
    pub aborted: bool,
}

/// The in-flight entry of a memoized request.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingEntry<V> {
    pub request: u64,
    pub owner: Option<Signal>,
    pub value: Option<V>,
    pub settled: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoFetch {
    /// True when a new request must be started.
    pub start: bool,
    pub request: u64,
}

/// `memoPromise` bookkeeping: reuse an unowned or same-signal pending request,
/// otherwise evict and start one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromiseMemo<V> {
    entries: Vec<(String, PendingEntry<V>)>,
    next_request: u64,
}

impl<V: Clone + Default> PromiseMemo<V> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn get(&self, key: &str) -> Option<&PendingEntry<V>> {
        self.entries.iter().find(|(existing, _)| existing == key).map(|(_, entry)| entry)
    }

    pub fn settled_value(&self, key: &str) -> Option<&V>
    where
        V: Default,
    {
        self.get(key).and_then(|entry| entry.value.as_ref())
    }

    /// Decides whether `key` reuses a pending request or needs a fresh load.
    pub fn begin(&mut self, key: &str, signal: Option<&Signal>) -> MemoFetch {
        let stale = match self.get(key) {
            Some(entry) => match (&entry.owner, signal) {
                (Some(owner), Some(signal)) => {
                    owner.aborted || signal.aborted || owner.generation != signal.generation
                }
                (Some(owner), None) => owner.aborted || true,
                _ => false,
            },
            None => true,
        };
        if stale {
            self.entries.retain(|(existing, _)| existing != key);
        }
        if let Some(entry) = self.get(key) {
            return MemoFetch { start: false, request: entry.request };
        }
        self.next_request += 1;
        let request = self.next_request;
        self.entries.push((
            key.to_string(),
            PendingEntry { request, owner: signal.cloned(), value: None, settled: false },
        ));
        MemoFetch { start: true, request }
    }

    /// The signal aborted: the entry is evicted if it is still the same request.
    pub fn on_abort(&mut self, key: &str, request: u64) {
        if self.get(key).map(|entry| entry.request) == Some(request) {
            self.entries.retain(|(existing, _)| existing != key);
        }
    }

    /// The request settled with `value`; returns true when `after_settle`
    /// should run (same request still cached and not aborted).
    pub fn on_settled(&mut self, key: &str, request: u64, value: Option<V>, aborted: bool) -> bool {
        let Some(index) = self.entries.iter().position(|(existing, entry)| existing == key && entry.request == request) else {
            return false;
        };
        self.entries[index].1.value = value;
        self.entries[index].1.settled = true;
        !aborted
    }

    /// The request failed: it is evicted.
    pub fn on_rejected(&mut self, key: &str, request: u64) {
        if self.get(key).map(|entry| entry.request) == Some(request) {
            self.entries.retain(|(existing, _)| existing != key);
        }
    }

    /// Evicts the oldest entries beyond `cap` (insertion order, refreshed by
    /// re-insertion in `after_settle` for the settled store).
    pub fn trim(&mut self, cap: usize) {
        while self.entries.len() > cap {
            self.entries.remove(0);
        }
    }

    /// `afterSettle` for changes: an `unrecorded` result evicts, a real value
    /// moves to the settled store (modeled as a re-insert at the end).
    pub fn settle_changes(&mut self, key: &str, request: u64, unrecorded: bool, has_value: bool, settled: &mut PromiseMemo<V>) {
        if unrecorded {
            if self.get(key).map(|entry| entry.request) == Some(request) {
                self.entries.retain(|(existing, _)| existing != key);
            }
            return;
        }
        if has_value {
            if let Some(entry) = self.get(key).cloned() {
                settled.entries.retain(|(existing, _)| existing != key);
                settled.entries.push((key.to_string(), entry));
            }
        }
        self.trim(CACHE_CAP);
        settled.trim(CACHE_CAP);
    }

    /// `clearTurnFileHistorySession`: drop every key under `sessionId:`.
    pub fn clear_session(&mut self, session_id: &str) -> usize {
        let prefix = session_prefix(session_id);
        let before = self.entries.len();
        self.entries.retain(|(key, _)| !key.starts_with(&prefix));
        before - self.entries.len()
    }
}

/// `peek`: the settled value for a session/turn, if any.
pub fn peek_settled<V: Clone + Default>(settled: &PromiseMemo<V>, session_id: Option<&str>, turn_id: u64, unrecorded_as_none: bool) -> Option<V> {
    let session_id = session_id?;
    let _ = unrecorded_as_none;
    settled.settled_value(&cache_key(&[session_id, &turn_id.to_string()])).cloned()
}

/// The content cache's byte accounting (`contentBytes` + `contentBudget`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContentBudget {
    bytes: Vec<(String, usize)>,
    total: usize,
}

impl ContentBudget {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn total(&self) -> usize {
        self.total
    }

    pub fn bytes_of(&self, key: &str) -> Option<usize> {
        self.bytes.iter().find(|(existing, _)| existing == key).map(|(_, bytes)| *bytes)
    }

    /// `afterSettle` for content: a missing entry or one over the per-entry cap
    /// is dropped; otherwise account its UTF-16 bytes and evict oldest while
    /// over the byte or entry budget.
    pub fn settle(&mut self, key: &str, content_chars: Option<usize>, cache: &mut PromiseMemo<Vec<u8>>, request: u64) -> bool {
        let bytes = content_chars.unwrap_or(0) * 2;
        if content_chars.is_none() || bytes > CONTENT_ENTRY_BYTE_CAP {
            cache.entries.retain(|(existing, _)| existing != key);
            return false;
        }
        if cache.get(key).map(|entry| entry.request) != Some(request) {
            return false;
        }
        self.bytes.retain(|(existing, _)| existing != key);
        self.bytes.push((key.to_string(), bytes));
        self.total += bytes;
        while self.total > CONTENT_CACHE_BYTE_BUDGET || self.bytes.len() > CONTENT_CACHE_ENTRY_CAP {
            if self.bytes.is_empty() {
                break;
            }
            let (oldest, oldest_bytes) = self.bytes.remove(0);
            self.total -= oldest_bytes;
            cache.entries.retain(|(existing, _)| *existing != oldest);
        }
        true
    }

    /// `clearTurnFileHistorySession` content half: drop the session's entries.
    pub fn clear_session(&mut self, session_id: &str, cache: &mut PromiseMemo<Vec<u8>>) -> usize {
        let prefix = session_prefix(session_id);
        let removed: Vec<(String, usize)> = self.bytes.iter().filter(|(key, _)| key.starts_with(&prefix)).cloned().collect();
        for (key, bytes) in &removed {
            self.total -= bytes;
            self.bytes.retain(|(existing, _)| existing != key);
        }
        cache.clear_session(session_id);
        removed.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn memo_reuses_and_evicts_by_signal() {
        let mut memo: PromiseMemo<Vec<u8>> = PromiseMemo::new();
        let signal = Signal { generation: 1, aborted: false };
        let first = memo.begin("s:1", Some(&signal));
        assert!(first.start);
        // Same signal reuses the in-flight request.
        assert_eq!(memo.begin("s:1", Some(&signal)), MemoFetch { start: false, request: first.request });
        // A different generation evicts and starts anew.
        let other = Signal { generation: 2, aborted: false };
        let second = memo.begin("s:1", Some(&other));
        assert!(second.start);
        assert_ne!(first.request, second.request);
        // An aborted signal also evicts.
        let aborted = Signal { generation: 2, aborted: true };
        assert!(memo.begin("s:1", Some(&aborted)).start);
    }

    #[core::prelude::v1::test]
    fn memo_settlement_and_rejection() {
        let mut memo: PromiseMemo<Vec<u8>> = PromiseMemo::new();
        let fetch = memo.begin("k", None);
        assert!(memo.on_settled("k", fetch.request, Some(vec![1]), false));
        assert_eq!(memo.settled_value("k"), Some(&vec![1]));
        // A stale request cannot settle.
        assert!(!memo.on_settled("k", fetch.request + 1, Some(vec![2]), false));
        assert_eq!(memo.settled_value("k"), Some(&vec![1]));
        // Aborted settlement still records but reports false.
        let next = memo.begin("k2", None);
        assert!(!memo.on_settled("k2", next.request, None, true));
        memo.on_rejected("k2", next.request);
        assert!(memo.get("k2").is_none());
    }

    #[core::prelude::v1::test]
    fn memo_trims_and_clears_sessions() {
        let mut memo: PromiseMemo<Vec<u8>> = PromiseMemo::new();
        for index in 0..(CACHE_CAP + 5) {
            let key = format!("s{}:{}", index % 3, index);
            memo.begin(&key, None);
        }
        memo.trim(CACHE_CAP);
        assert_eq!(memo.len(), CACHE_CAP);
        // TS evicts the oldest insertions first, so the first five keys are gone.
        assert!(memo.get("s1:1").is_none());
        assert!(memo.get("s2:5").is_some());
        let cleared = memo.clear_session("s0");
        assert!(cleared > 0);
        assert!(memo.get("s0:0").is_none());
        assert!(memo.get("s1:7").is_some());
    }

    #[core::prelude::v1::test]
    fn content_budget_accounts_and_evicts() {
        let mut cache: PromiseMemo<Vec<u8>> = PromiseMemo::new();
        let mut budget = ContentBudget::new();
        let fetch = cache.begin("a:1:start:/x", None);
        assert!(budget.settle("a:1:start:/x", Some(100), &mut cache, fetch.request));
        assert_eq!(budget.total(), 200);
        assert_eq!(budget.bytes_of("a:1:start:/x"), Some(200));
        // Missing content drops the cache entry.
        let fetch = cache.begin("a:2:start:/y", None);
        assert!(!budget.settle("a:2:start:/y", None, &mut cache, fetch.request));
        assert!(cache.get("a:2:start:/y").is_none());
        // Oversized entries are dropped.
        let fetch = cache.begin("a:3:start:/z", None);
        assert!(!budget.settle("a:3:start:/z", Some(CONTENT_ENTRY_BYTE_CAP), &mut cache, fetch.request));
        // A stale request cannot settle.
        let fetch = cache.begin("a:4:start:/w", None);
        assert!(!budget.settle("a:4:start:/w", Some(1), &mut cache, fetch.request + 9));
        // Clearing a session removes its entries.
        assert_eq!(budget.clear_session("a", &mut cache), 1);
        assert_eq!(budget.total(), 0);
    }

    #[core::prelude::v1::test]
    fn peeks_settled_values() {
        let mut settled: PromiseMemo<Vec<u8>> = PromiseMemo::new();
        let key = cache_key(&["s1", "7"]);
        let request = settled.begin(&key, None).request;
        settled.on_settled(&key, request, Some(vec![9]), false);
        assert_eq!(peek_settled(&settled, Some("s1"), 7, false), Some(vec![9]));
        assert_eq!(peek_settled(&settled, Some("s1"), 8, false), None);
        assert_eq!(peek_settled(&settled, None, 7, false), None);
        assert_eq!(session_prefix("s1"), "s1:");
    }
}

pub fn cleanup(aborted: &mut bool) {
    *aborted = true;
}

pub fn clear_turn_file_history_session<V: Clone + Default>(
    cache: &mut PromiseMemo<V>,
    settled: &mut PromiseMemo<V>,
    content_cache: &mut PromiseMemo<Vec<u8>>,
    budget: &mut ContentBudget,
    session_id: &str,
) -> usize {
    cache.clear_session(session_id)
        + settled.clear_session(session_id)
        + budget.clear_session(session_id, content_cache)
}

pub fn evict<V: Clone + Default>(memo: &mut PromiseMemo<V>, key: &str, request: u64) {
    memo.on_rejected(key, request);
}

pub fn memo_promise<V: Clone + Default>(
    memo: &mut PromiseMemo<V>,
    key: &str,
    signal: Option<&Signal>,
) -> MemoFetch {
    memo.begin(key, signal)
}

pub fn turn_file_changes_fetcher<V: Clone + Default>(
    settled: &PromiseMemo<V>,
    session_id: Option<&str>,
    turn_id: u64,
) -> Option<V> {
    peek_settled(settled, session_id, turn_id, true)
}

pub fn turn_file_content_fetcher(
    cache: &mut PromiseMemo<Vec<u8>>,
    session_id: &str,
    turn_id: u64,
    phase: &str,
    path: &str,
) -> MemoFetch {
    let key = cache_key(&[session_id, &turn_id.to_string(), phase, path]);
    cache.begin(&key, None)
}
