//! Port of `packages/app-components/src/chat/useTurnFileStats.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::TurnFileHistoryChange;
use std::collections::{HashMap, HashSet};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/useTurnFileStats.ts";
pub const TS_LINES: usize = 119;

#[derive(Clone, Debug, PartialEq)]
pub enum FileStats {
    Ready(Vec<TurnFileHistoryChange>),
    Pending,
    Cancelled,
    Failed,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnFileFetchError { Aborted, Other }

pub trait TurnFileChangesFetcher {
    fn signal(&self) -> Option<u64>;
    fn is_aborted(&self, signal: u64) -> bool;
    fn peek(&self, _turn_id: i64) -> Option<Vec<TurnFileHistoryChange>> { None }
    fn fetch(&mut self, turn_id: i64) -> Result<Option<Vec<TurnFileHistoryChange>>, TurnFileFetchError>;
}

#[derive(Clone, Debug, Default, PartialEq)]
struct StatsGeneration {
    gen: u64,
    signal: Option<u64>,
    queue: Vec<i64>,
    draining: bool,
}

pub struct TurnFileStatsController {
    fetched: HashMap<i64, FileStats>,
    failures: HashMap<i64, u32>,
    current: Option<StatsGeneration>,
    stopped: bool,
    next_gen: u64,
}

impl Default for TurnFileStatsController {
    fn default() -> Self { Self::new() }
}

impl TurnFileStatsController {
    pub fn new() -> Self {
        Self { fetched: HashMap::new(), failures: HashMap::new(), current: None, stopped: false, next_gen: 0 }
    }

    pub fn stats(&self) -> &HashMap<i64, FileStats> { &self.fetched }

    fn is_current(&self, run: &StatsGeneration, enabled: bool, fetcher: &dyn TurnFileChangesFetcher) -> bool {
        match (&self.current, run.signal) {
            (Some(current), Some(signal)) => !self.stopped && enabled
                && current.gen == run.gen
                && !fetcher.is_aborted(signal)
                && fetcher.signal() == Some(signal),
            _ => false,
        }
    }

    fn retire(&mut self, run: Option<StatsGeneration>) {
        let Some(run) = run else { return; };
        if self.current.as_ref() != Some(&run) { return; }
        self.current = None;
        for state in self.fetched.values_mut() {
            if *state == FileStats::Pending { *state = FileStats::Cancelled; }
        }
    }

    fn drain(&mut self, enabled: bool, fetcher: &mut dyn TurnFileChangesFetcher) {
        if self.current.as_ref().is_none_or(|run| run.draining) { return; }
        let run = self.current.as_ref().unwrap();
        if !self.is_current(run, enabled, fetcher) { return; }
        self.current.as_mut().unwrap().draining = true;
        loop {
            let Some(run) = self.current.clone() else { break; };
            if !self.is_current(&run, enabled, fetcher) || run.queue.is_empty() { break; }
            let turn_id = run.queue[0];
            self.current.as_mut().unwrap().queue.remove(0);
            match fetcher.fetch(turn_id) {
                Ok(Some(rows)) => { self.fetched.insert(turn_id, FileStats::Ready(rows)); }
                Ok(None) => { self.fetched.insert(turn_id, FileStats::Hidden); }
                Err(TurnFileFetchError::Aborted) => { self.fetched.insert(turn_id, FileStats::Cancelled); }
                Err(TurnFileFetchError::Other) => {
                    *self.failures.entry(turn_id).or_insert(0) += 1;
                    self.fetched.insert(turn_id, FileStats::Failed);
                }
            }
        }
        if let Some(current) = self.current.as_mut() { current.draining = false; }
    }

    fn enqueue(&mut self, turn_ids: &[i64], retry_failures: bool, enabled: bool, fetcher: &mut dyn TurnFileChangesFetcher) {
        let Some(run) = self.current.clone() else { return; };
        if !self.is_current(&run, enabled, fetcher) { return; }
        let mut incoming = Vec::new();
        for &turn_id in turn_ids {
            match self.fetched.get(&turn_id) {
                Some(FileStats::Failed) => {
                    if !retry_failures || self.failures.get(&turn_id).copied().unwrap_or(0) >= 2 { continue; }
                }
                Some(FileStats::Cancelled) | None => {}
                Some(_) => continue,
            }
            if let Some(cached) = fetcher.peek(turn_id) {
                self.fetched.insert(turn_id, FileStats::Ready(cached));
                continue;
            }
            self.fetched.insert(turn_id, FileStats::Pending);
            incoming.push(turn_id);
        }
        incoming.extend(run.queue);
        self.current.as_mut().unwrap().queue = incoming;
        self.drain(enabled, fetcher);
    }

    pub fn refresh(&mut self, turn_ids: &[i64], retry_failures: bool, enabled: bool, fetcher: &mut dyn TurnFileChangesFetcher) {
        self.enqueue(turn_ids, retry_failures, enabled, fetcher);
    }

    pub fn set_owner(&mut self, enabled: bool, fetcher: &mut dyn TurnFileChangesFetcher, turn_ids: &[i64]) {
        let previous = self.current.take();
        let _ = previous;
        for state in self.fetched.values_mut() {
            if *state == FileStats::Pending { *state = FileStats::Cancelled; }
        }
        if self.stopped || !enabled || fetcher.is_aborted(fetcher.signal().unwrap_or(u64::MAX)) { return; }
        let Some(signal) = fetcher.signal() else { return; };
        if fetcher.is_aborted(signal) { return; }
        self.next_gen += 1;
        self.current = Some(StatsGeneration { gen: self.next_gen, signal: Some(signal), queue: Vec::new(), draining: false });
        self.enqueue(turn_ids, false, enabled, fetcher);
    }

    pub fn notify_signal_aborted(&mut self) {
        let _ = self.current.take();
        for state in self.fetched.values_mut() {
            if *state == FileStats::Pending { *state = FileStats::Cancelled; }
        }
    }

    pub fn dispose(&mut self) {
        self.stopped = true;
        self.notify_signal_aborted();
    }
}

pub fn use_turn_file_stats() -> TurnFileStatsController { TurnFileStatsController::new() }

#[cfg(test)]
mod tests {
    use super::*;

    struct Fetcher { signal: Option<u64>, aborted: HashSet<u64>, rows: HashMap<i64, Option<Vec<TurnFileHistoryChange>>>, fail: HashMap<i64, u32>, cache: HashMap<i64, Vec<TurnFileHistoryChange>> }
    impl TurnFileChangesFetcher for Fetcher {
        fn signal(&self) -> Option<u64> { self.signal }
        fn is_aborted(&self, signal: u64) -> bool { self.aborted.contains(&signal) }
        fn peek(&self, turn_id: i64) -> Option<Vec<TurnFileHistoryChange>> { self.cache.get(&turn_id).cloned() }
        fn fetch(&mut self, turn_id: i64) -> Result<Option<Vec<TurnFileHistoryChange>>, TurnFileFetchError> {
            if self.aborted.contains(&self.signal.unwrap_or(0)) { return Err(TurnFileFetchError::Aborted); }
            if let Some(left) = self.fail.get_mut(&turn_id) { if *left > 0 { *left -= 1; return Err(TurnFileFetchError::Other); } }
            Ok(self.rows.get(&turn_id).cloned().flatten())
        }
    }

    #[core::prelude::v1::test]
    fn queues_drains_retries_and_cancels_pending() {
        let mut fetcher = Fetcher { signal: Some(1), aborted: HashSet::new(), rows: HashMap::from([(1, Some(vec![])), (2, None)]), fail: HashMap::from([(3, 1)]), cache: HashMap::from([(4, vec![])]) };
        let mut controller = use_turn_file_stats();
        controller.set_owner(true, &mut fetcher, &[1, 2, 3, 4]);
        assert_eq!(controller.stats().get(&1), Some(&FileStats::Ready(vec![])));
        assert_eq!(controller.stats().get(&2), Some(&FileStats::Hidden));
        assert_eq!(controller.stats().get(&3), Some(&FileStats::Failed));
        assert_eq!(controller.stats().get(&4), Some(&FileStats::Ready(vec![])));
        controller.refresh(&[3], true, true, &mut fetcher);
        assert_eq!(controller.stats().get(&3), Some(&FileStats::Hidden));
        controller.refresh(&[3, 5], true, true, &mut fetcher);
        assert_eq!(controller.stats().get(&3), Some(&FileStats::Hidden));
        assert_eq!(controller.stats().get(&5), Some(&FileStats::Hidden));
        fetcher.aborted.insert(1);
        controller.notify_signal_aborted();
        assert_eq!(controller.stats().get(&5), Some(&FileStats::Hidden));
        controller.dispose();
    }
}