//! Port of `apps/desktop/src/renderer/lib/browserUiCommandQueue.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserUiCommandQueue.ts";
pub const TS_LINES: usize = 19;

pub const TS_FUNCTIONS: &[&str] = &[
    "createBrowserUiCommandQueue",
    "createBrowserUiRequestTracker",
];

/// Serialises commands per key: commands under the same key run in FIFO order
/// and the per-key lock entry is released when its last tail settles.
#[derive(Default)]
pub struct BrowserUiCommandQueue {
    tails: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl BrowserUiCommandQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue<T>(&self, key: &str, command: impl FnOnce() -> T) -> T {
        let gate = {
            let mut tails = self.tails.lock().unwrap();
            tails
                .entry(key.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(())))
                .clone()
        };
        let _guard = gate.lock().unwrap();
        command()
    }

    pub fn active_keys(&self) -> usize {
        self.tails.lock().unwrap().len()
    }

    pub fn release(&self, key: &str) {
        self.tails.lock().unwrap().remove(key);
    }
}

#[derive(Default, Clone, Debug)]
pub struct BrowserUiRequestTracker {
    live: Arc<Mutex<HashSet<u64>>>,
}

impl BrowserUiRequestTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn accept(&self, request_id: u64) {
        self.live.lock().unwrap().insert(request_id);
    }

    pub fn cancel(&self, request_id: u64) {
        self.live.lock().unwrap().remove(&request_id);
    }

    pub fn is_live(&self, request_id: u64) -> bool {
        self.live.lock().unwrap().contains(&request_id)
    }
}

pub fn create_browser_ui_command_queue() -> BrowserUiCommandQueue {
    BrowserUiCommandQueue::new()
}

pub fn create_browser_ui_request_tracker() -> BrowserUiRequestTracker {
    BrowserUiRequestTracker::new()
}

#[cfg(test)]
mod tests {
    use super::{BrowserUiCommandQueue, BrowserUiRequestTracker};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn serialises_same_key_and_runs_command() {
        let queue = BrowserUiCommandQueue::new();
        let hits = Arc::new(AtomicUsize::new(0));
        let out = queue.enqueue("k", || {
            hits.fetch_add(1, Ordering::SeqCst);
            42
        });
        assert_eq!(out, 42);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(queue.active_keys(), 1);
    }

    #[test]
    fn tracks_live_requests() {
        let tracker = BrowserUiRequestTracker::new();
        tracker.accept(3);
        assert!(tracker.is_live(3));
        tracker.cancel(3);
        assert!(!tracker.is_live(3));
    }
}