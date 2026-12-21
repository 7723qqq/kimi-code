//! Ported from apps/desktop/src/main/browser/browser-read-cache.ts (39 lines).
//! Error codes from apps/desktop/src/shared/browser-automation.ts:476-491.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserErrorCode {
    SnapshotExpired,
    OutputLimit,
    BrowserUserTakeover,
    BrowserSubagentUnavailable,
    InvalidRequest,
    BrowserUnavailable,
    TabNotFound,
    TabNotActive,
    NavigationFailed,
    CannotGoBack,
    CannotGoForward,
    WaitTimeout,
    OperationAborted,
    StaleSnapshot,
    CoordinateOutOfBounds,
    PageNotReady,
    LocalFilePage,
    StaleElement,
    ElementNotFound,
    ElementNotInteractable,
    UnsupportedElement,
    DialogOpen,
    DialogNotFound,
    WaitingForUser,
    ActionUndetermined,
    InternalError,
}

impl BrowserErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SnapshotExpired => "SNAPSHOT_EXPIRED",
            Self::OutputLimit => "OUTPUT_LIMIT",
            Self::BrowserUserTakeover => "BROWSER_USER_TAKEOVER",
            Self::BrowserSubagentUnavailable => "BROWSER_SUBAGENT_UNAVAILABLE",
            Self::InvalidRequest => "INVALID_REQUEST",
            Self::BrowserUnavailable => "BROWSER_UNAVAILABLE",
            Self::TabNotFound => "TAB_NOT_FOUND",
            Self::TabNotActive => "TAB_NOT_ACTIVE",
            Self::NavigationFailed => "NAVIGATION_FAILED",
            Self::CannotGoBack => "CANNOT_GO_BACK",
            Self::CannotGoForward => "CANNOT_GO_FORWARD",
            Self::WaitTimeout => "WAIT_TIMEOUT",
            Self::OperationAborted => "OPERATION_ABORTED",
            Self::StaleSnapshot => "STALE_SNAPSHOT",
            Self::CoordinateOutOfBounds => "COORDINATE_OUT_OF_BOUNDS",
            Self::PageNotReady => "PAGE_NOT_READY",
            Self::LocalFilePage => "LOCAL_FILE_PAGE",
            Self::StaleElement => "STALE_ELEMENT",
            Self::ElementNotFound => "ELEMENT_NOT_FOUND",
            Self::ElementNotInteractable => "ELEMENT_NOT_INTERACTABLE",
            Self::UnsupportedElement => "UNSUPPORTED_ELEMENT",
            Self::DialogOpen => "DIALOG_OPEN",
            Self::DialogNotFound => "DIALOG_NOT_FOUND",
            Self::WaitingForUser => "WAITING_FOR_USER",
            Self::ActionUndetermined => "ACTION_UNDETERMINED",
            Self::InternalError => "INTERNAL_ERROR",
        }
    }

    pub fn all() -> [Self; 26] {
        [
            Self::SnapshotExpired,
            Self::OutputLimit,
            Self::BrowserUserTakeover,
            Self::BrowserSubagentUnavailable,
            Self::InvalidRequest,
            Self::BrowserUnavailable,
            Self::TabNotFound,
            Self::TabNotActive,
            Self::NavigationFailed,
            Self::CannotGoBack,
            Self::CannotGoForward,
            Self::WaitTimeout,
            Self::OperationAborted,
            Self::StaleSnapshot,
            Self::CoordinateOutOfBounds,
            Self::PageNotReady,
            Self::LocalFilePage,
            Self::StaleElement,
            Self::ElementNotFound,
            Self::ElementNotInteractable,
            Self::UnsupportedElement,
            Self::DialogOpen,
            Self::DialogNotFound,
            Self::WaitingForUser,
            Self::ActionUndetermined,
            Self::InternalError,
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserReadError {
    pub code: BrowserErrorCode,
    pub message: String,
}

impl BrowserReadError {
    pub fn new(code: BrowserErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl std::fmt::Display for BrowserReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for BrowserReadError {}

pub const BROWSER_READ_CACHE_DEFAULT_MAX_BYTES: usize = 16 * 1024 * 1024;
pub const BROWSER_READ_CACHE_DEFAULT_TTL_MS: u64 = 120_000;
pub const BROWSER_READ_CACHE_MAX_ENTRIES: usize = 32;

struct ReadCacheEntry<T> {
    owner: String,
    created_at: u64,
    value: T,
    bytes: usize,
}

/// browser-read-cache.ts: BrowserReadCache<T>
pub struct BrowserReadCache<T> {
    entries: HashMap<String, ReadCacheEntry<T>>,
    max_bytes: usize,
    ttl_ms: u64,
}

impl<T> BrowserReadCache<T> {
    pub fn new(max_bytes: usize, ttl_ms: u64) -> Self {
        Self { entries: HashMap::new(), max_bytes, ttl_ms }
    }

    pub fn with_defaults() -> Self {
        Self::new(BROWSER_READ_CACHE_DEFAULT_MAX_BYTES, BROWSER_READ_CACHE_DEFAULT_TTL_MS)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// browser-read-cache.ts: put(owner, value, bytes, key)
    pub fn put(&mut self, owner: &str, value: T, bytes: usize, key: String) -> Result<String, BrowserReadError> {
        self.prune();
        if bytes > self.max_bytes {
            return Err(BrowserReadError::new(
                BrowserErrorCode::OutputLimit,
                "Snapshot exceeds the storage budget; narrow the scope.",
            ));
        }
        self.entries.insert(
            key.clone(),
            ReadCacheEntry { owner: owner.to_string(), created_at: now_ms(), value, bytes },
        );
        while self.entries.len() > BROWSER_READ_CACHE_MAX_ENTRIES
            || self.entries.values().map(|e| e.bytes).sum::<usize>() > self.max_bytes
        {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.created_at)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(key) => {
                    self.entries.remove(&key);
                }
                None => break,
            }
        }
        Ok(key)
    }

    /// browser-read-cache.ts: get(owner, key)
    pub fn get(&mut self, owner: &str, key: &str) -> Result<&T, BrowserReadError> {
        self.prune();
        match self.entries.get(key) {
            Some(entry) if entry.owner == owner => Ok(&entry.value),
            _ => Err(BrowserReadError::new(
                BrowserErrorCode::SnapshotExpired,
                "Snapshot is unavailable for this tab; capture again.",
            )),
        }
    }

    /// browser-read-cache.ts: prune
    fn prune(&mut self) {
        let now = now_ms();
        self.entries.retain(|_, entry| now.saturating_sub(entry.created_at) < self.ttl_ms);
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// browser-read-cache.ts: readCursor — `^([a-f0-9-]{36}):(\d+)$`
pub fn read_cursor(cursor: &str) -> Result<(String, u64), BrowserReadError> {
    let (key, offset_text) = match cursor.split_once(':') {
        Some(parts) => parts,
        None => return Err(invalid_cursor()),
    };
    if key.len() != 36 || !key.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(invalid_cursor());
    }
    if key.chars().any(|c| !(c.is_ascii_digit() || (c.is_ascii_hexdigit() && c.is_ascii_lowercase()) || c == '-')) {
        return Err(invalid_cursor());
    }
    if offset_text.is_empty() || !offset_text.chars().all(|c| c.is_ascii_digit()) {
        return Err(invalid_cursor());
    }
    let offset = offset_text.parse::<u64>().map_err(|_| invalid_cursor())?;
    Ok((key.to_string(), offset))
}

fn invalid_cursor() -> BrowserReadError {
    BrowserReadError::new(BrowserErrorCode::SnapshotExpired, "Invalid snapshot cursor; capture again.")
}

pub fn read_cache_self_checks() -> Result<(), String> {
    if BrowserErrorCode::all().len() != 26 {
        return Err("error code count".into());
    }
    let key = "0123456789abcdef0123456789abcdef".to_string();
    let mut cache: BrowserReadCache<Vec<u8>> = BrowserReadCache::new(1024, 120_000);
    let stored = cache.put("tab-a", vec![1, 2, 3], 3, key.clone()).map_err(|e| e.to_string())?;
    if stored != key {
        return Err("put key".into());
    }
    if cache.get("tab-a", &key).map(|v| v.len()) != Ok(3) {
        return Err("get hit".into());
    }
    if cache.get("tab-b", &key).map_err(|e| e.code) != Err(BrowserErrorCode::SnapshotExpired) {
        return Err("owner mismatch".into());
    }
    if cache.get("tab-a", "missing").map_err(|e| e.code) != Err(BrowserErrorCode::SnapshotExpired) {
        return Err("missing key".into());
    }
    let too_big = cache.put("tab-a", vec![0u8; 1100], 1100, "k2".into());
    if too_big.map_err(|e| e.code) != Err(BrowserErrorCode::OutputLimit) {
        return Err("byte budget".into());
    }
    let mut small: BrowserReadCache<u8> = BrowserReadCache::new(10, 120_000);
    for i in 0..40u8 {
        small.put("t", i, 1, format!("key-{i}")).map_err(|e| e.to_string())?;
    }
    if small.len() > BROWSER_READ_CACHE_MAX_ENTRIES {
        return Err("entry cap".into());
    }
    let expired = BrowserReadCache::<u8>::new(1024, 0);
    let mut expired = expired;
    expired.put("t", 1, 1, "k".into()).map_err(|e| e.to_string())?;
    if expired.get("t", "k").map_err(|e| e.code) != Err(BrowserErrorCode::SnapshotExpired) {
        return Err("ttl expiry".into());
    }
    let cases: &[(&str, &str, u64)] = &[
        ("0123456789abcdef0123456789abcdef:0", "0123456789abcdef0123456789abcdef", 0),
        ("01234567-89ab-cdef-0123-456789abcdef:42", "01234567-89ab-cdef-0123-456789abcdef", 42),
    ];
    for (input, key, offset) in cases {
        let (got_key, got_offset) = read_cursor(input).map_err(|e| e.to_string())?;
        if got_key != *key || got_offset != *offset {
            return Err(format!("read_cursor({input})"));
        }
    }
    for bad in ["", "abc:1", "0123456789abcdef0123456789abcdef", "0123456789abcdef0123456789abcdef:-1", "0123456789abcdef0123456789abcdef:1.5", "0123456789ABCDEF0123456789ABCDEF:1"] {
        if read_cursor(bad).is_ok() {
            return Err(format!("read_cursor should reject {bad:?}"));
        }
    }
    Ok(())
}
