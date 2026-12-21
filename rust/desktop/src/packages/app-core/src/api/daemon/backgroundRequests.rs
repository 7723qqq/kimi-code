//! Port of packages/app-core/src/api/daemon/backgroundRequests.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::{HashSet, VecDeque};

pub const MAX_CONCURRENT_BACKGROUND_REQUESTS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundQueueError {
    Disposed,
    Aborted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundAcquire {
    Granted(u64),
    Queued(u64),
}

#[derive(Clone, Debug, Default)]
pub struct BackgroundRequestQueue {
    active: HashSet<u64>,
    pending: VecDeque<u64>,
    closed: bool,
    next_id: u64,
}

impl BackgroundRequestQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn assert_open(&self) -> Result<(), BackgroundQueueError> {
        if self.closed {
            Err(BackgroundQueueError::Disposed)
        } else {
            Ok(())
        }
    }

    /// `acquire(signal?)`: throws when the queue is disposed before checking
    /// the signal. Requests run immediately while fewer than two are active,
    /// otherwise they wait in FIFO order.
    pub fn acquire(
        &mut self,
        signal_aborted: bool,
    ) -> Result<BackgroundAcquire, BackgroundQueueError> {
        self.assert_open()?;
        if signal_aborted {
            return Err(BackgroundQueueError::Aborted);
        }
        self.next_id += 1;
        let id = self.next_id;
        if self.active.len() < MAX_CONCURRENT_BACKGROUND_REQUESTS {
            self.active.insert(id);
            Ok(BackgroundAcquire::Granted(id))
        } else {
            self.pending.push_back(id);
            Ok(BackgroundAcquire::Queued(id))
        }
    }

    /// Abort listener for a queued entry: removes it from the pending list.
    /// Active entries have already removed their abort listener in TS.
    pub fn cancel_pending(&mut self, id: u64) -> bool {
        let Some(index) = self.pending.iter().position(|pending| *pending == id) else {
            return false;
        };
        self.pending.remove(index);
        true
    }

    /// Release closure: repeated releases are ignored; freeing a slot drains
    /// queued requests in order. Returns newly granted request ids.
    pub fn release(&mut self, id: u64) -> Vec<u64> {
        if !self.active.remove(&id) {
            return Vec::new();
        }
        self.drain()
    }

    fn drain(&mut self) -> Vec<u64> {
        let mut granted = Vec::new();
        while !self.closed
            && self.active.len() < MAX_CONCURRENT_BACKGROUND_REQUESTS
            && !self.pending.is_empty()
        {
            let id = self.pending.pop_front().unwrap();
            self.active.insert(id);
            granted.push(id);
        }
        granted
    }

    /// Dispose rejects every pending request and stops future acquisition.
    pub fn dispose(&mut self) -> Vec<u64> {
        if self.closed {
            return Vec::new();
        }
        self.closed = true;
        let rejected: Vec<u64> = self.pending.drain(..).collect();
        rejected
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn grants_two_active_and_queues_the_rest_fifo() {
        let mut queue = BackgroundRequestQueue::new();
        assert_eq!(queue.acquire(false), Ok(BackgroundAcquire::Granted(1)));
        assert_eq!(queue.acquire(false), Ok(BackgroundAcquire::Granted(2)));
        assert_eq!(queue.acquire(false), Ok(BackgroundAcquire::Queued(3)));
        assert_eq!(queue.acquire(false), Ok(BackgroundAcquire::Queued(4)));
        assert_eq!(queue.active_count(), 2);
        assert_eq!(queue.pending_count(), 2);
        assert_eq!(queue.release(1), vec![3]);
        assert_eq!(queue.release(1), Vec::<u64>::new());
        assert_eq!(queue.release(2), vec![4]);
        assert_eq!(queue.active_count(), 2);
        assert_eq!(queue.pending_count(), 0);
    }

    #[core::prelude::v1::test]
    fn cancels_pending_and_rejects_aborted_before_queueing() {
        let mut queue = BackgroundRequestQueue::new();
        queue.acquire(false).unwrap();
        queue.acquire(false).unwrap();
        let BackgroundAcquire::Queued(third) = queue.acquire(false).unwrap() else {
            panic!("expected queued");
        };
        assert!(queue.cancel_pending(third));
        assert!(!queue.cancel_pending(third));
        assert_eq!(queue.pending_count(), 0);
        assert_eq!(queue.acquire(true), Err(BackgroundQueueError::Aborted));
        assert_eq!(queue.pending_count(), 0);
    }

    #[core::prelude::v1::test]
    fn dispose_rejects_pending_and_blocks_future_acquires() {
        let mut queue = BackgroundRequestQueue::new();
        queue.acquire(false).unwrap();
        queue.acquire(false).unwrap();
        let BackgroundAcquire::Queued(waiting) = queue.acquire(false).unwrap() else {
            panic!("expected queued");
        };
        assert_eq!(queue.dispose(), vec![waiting]);
        assert_eq!(queue.dispose(), Vec::<u64>::new());
        assert_eq!(queue.acquire(false), Err(BackgroundQueueError::Disposed));
        assert_eq!(queue.acquire(true), Err(BackgroundQueueError::Disposed));
        // Releasing an active slot after dispose cannot start queued work.
        assert!(queue.release(1).is_empty());
        assert_eq!(queue.active_count(), 1);
    }
}