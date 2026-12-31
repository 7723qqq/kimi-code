//! Port of packages/app-core/src/lib/snapshotSync.ts (coalescing state machine).

use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunCall {
    Start,
    Join,
}

#[derive(Clone, Debug, Default)]
pub struct CoalescedAsyncRunner {
    in_flight: HashSet<String>,
    queued: HashSet<String>,
}

impl CoalescedAsyncRunner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn run(&mut self, key: &str) -> RunCall {
        if self.in_flight.contains(key) {
            RunCall::Join
        } else {
            self.in_flight.insert(key.to_string());
            RunCall::Start
        }
    }

    pub fn request(&mut self, key: &str) -> RunCall {
        if self.in_flight.contains(key) {
            self.queued.insert(key.to_string());
            RunCall::Join
        } else {
            self.in_flight.insert(key.to_string());
            RunCall::Start
        }
    }

    pub fn finish(&mut self, key: &str) -> bool {
        if !self.in_flight.remove(key) {
            return false;
        }
        if self.queued.remove(key) {
            self.in_flight.insert(key.to_string());
            true
        } else {
            false
        }
    }

    pub fn is_in_flight(&self, key: &str) -> bool {
        self.in_flight.contains(key)
    }

    pub fn is_queued(&self, key: &str) -> bool {
        self.queued.contains(key)
    }
}

pub fn create_coalesced_async_runner() -> CoalescedAsyncRunner {
    CoalescedAsyncRunner::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn joins_in_flight_and_reruns_queued_key_once() {
        let mut runner = CoalescedAsyncRunner::new();
        assert_eq!(runner.run("a"), RunCall::Start);
        assert_eq!(runner.run("a"), RunCall::Join);
        assert!(!runner.is_queued("a"));
        assert_eq!(runner.request("a"), RunCall::Join);
        assert!(runner.is_queued("a"));
        assert_eq!(runner.request("a"), RunCall::Join);
        assert!(runner.finish("a"));
        assert!(runner.is_in_flight("a"));
        assert!(!runner.is_queued("a"));
        assert!(!runner.finish("a"));
        assert!(!runner.is_in_flight("a"));
        assert!(!runner.finish("missing"));
    }

    #[core::prelude::v1::test]
    fn request_starts_new_key_without_queueing() {
        let mut runner = CoalescedAsyncRunner::new();
        assert_eq!(runner.request("b"), RunCall::Start);
        assert!(runner.is_in_flight("b"));
        assert!(!runner.is_queued("b"));
        assert!(!runner.finish("b"));
        assert!(!runner.is_in_flight("b"));
    }
}