//! Port of `apps/desktop/src/renderer/screenshot/latest-frame.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/screenshot/latest-frame.ts";
pub const TS_LINES: usize = 35;

pub struct LatestFrameScheduler<T> {
    pending: Option<T>,
    frame: Option<u64>,
    next_handle: u64,
    commit: Box<dyn FnMut(T)>,
    request_frame: Box<dyn FnMut(u64) -> u64>,
    cancel_frame: Box<dyn FnMut(u64)>,
}

impl<T> LatestFrameScheduler<T> {
    pub fn new(
        commit: impl FnMut(T) + 'static,
        request_frame: impl FnMut(u64) -> u64 + 'static,
        cancel_frame: impl FnMut(u64) + 'static,
    ) -> Self {
        Self {
            pending: None,
            frame: None,
            next_handle: 1,
            commit: Box::new(commit),
            request_frame: Box::new(request_frame),
            cancel_frame: Box::new(cancel_frame),
        }
    }

    pub fn schedule(&mut self, value: T) {
        self.pending = Some(value);
        if self.frame.is_some() {
            return;
        }
        let candidate = self.next_handle;
        self.next_handle += 1;
        let handle = (self.request_frame)(candidate);
        self.frame = Some(handle);
    }

    pub fn flush_pending(&mut self) {
        if let Some(handle) = self.frame.take() {
            (self.cancel_frame)(handle);
        }
        self.run();
    }

    pub fn cancel(&mut self) {
        if let Some(handle) = self.frame.take() {
            (self.cancel_frame)(handle);
        }
        self.pending = None;
    }

    pub fn run(&mut self) {
        self.frame = None;
        if let Some(value) = self.pending.take() {
            (self.commit)(value);
        }
    }

    pub fn has_scheduled_frame(&self) -> bool {
        self.frame.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[core::prelude::v1::test]
    fn coalesces_values_until_flush_and_cancels() {
        let committed = Rc::new(RefCell::new(Vec::<i32>::new()));
        let cancelled = Rc::new(RefCell::new(Vec::<u64>::new()));
        let c = committed.clone();
        let x = cancelled.clone();
        let mut sched = LatestFrameScheduler::new(
            move |v: i32| c.borrow_mut().push(v),
            |id: u64| id * 10,
            move |h: u64| x.borrow_mut().push(h),
        );
        sched.schedule(1);
        sched.schedule(2);
        assert!(sched.has_scheduled_frame());
        sched.flush_pending();
        assert_eq!(&*committed.borrow(), &[2]);
        assert_eq!(&*cancelled.borrow(), &[10]);
        sched.schedule(3);
        sched.cancel();
        assert_eq!(&*committed.borrow(), &[2]);
        assert!(!sched.has_scheduled_frame());
        sched.schedule(4);
        sched.run();
        assert_eq!(&*committed.borrow(), &[2, 4]);
    }
}