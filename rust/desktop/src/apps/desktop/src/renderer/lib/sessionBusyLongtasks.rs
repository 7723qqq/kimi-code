//! Port of `apps/desktop/src/renderer/lib/sessionBusyLongtasks.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/sessionBusyLongtasks.ts";
pub const TS_LINES: usize = 99;

#[derive(Clone, Debug, PartialEq)]
pub struct BusyLongtaskSample {
    pub session_id: String,
    pub longtask_count: u64,
    pub longtask_total_ms: f64,
    pub longtask_max_ms: f64,
    pub busy_duration_ms: f64,
}

fn long_task_observer_ctor(available: bool) -> bool {
    available
}

pub fn create_busy_longtask_watcher(
    emit: Box<dyn Fn(&BusyLongtaskSample)>,
    now: Box<dyn Fn() -> f64>,
    observer_available: Box<dyn Fn() -> bool>,
) -> BusyLongtaskWatcher {
    BusyLongtaskWatcher::new(emit, now, observer_available)
}

pub struct BusyLongtaskWatcher {
    emit: Box<dyn Fn(&BusyLongtaskSample)>,
    now: Box<dyn Fn() -> f64>,
    session_id: String,
    started_at_ms: f64,
    count: u64,
    total_ms: f64,
    max_ms: f64,
    observing: bool,
    observer_available: Box<dyn Fn() -> bool>,
}

impl BusyLongtaskWatcher {
    pub fn new(
        emit: Box<dyn Fn(&BusyLongtaskSample)>,
        now: Box<dyn Fn() -> f64>,
        observer_available: Box<dyn Fn() -> bool>,
    ) -> Self {
        Self {
            emit, now, session_id: String::new(), started_at_ms: 0.0, count: 0, total_ms: 0.0,
            max_ms: 0.0, observing: false, observer_available,
        }
    }

    pub fn start(&mut self, next_session_id: &str) {
        self.stop();
        if !(self.observer_available)() {
            return;
        }
        self.session_id = next_session_id.to_string();
        self.started_at_ms = (self.now)();
        self.count = 0;
        self.total_ms = 0.0;
        self.max_ms = 0.0;
        self.observing = true;
    }

    pub fn record_entries(&mut self, durations: &[f64]) {
        if !self.observing { return; }
        for duration in durations {
            self.count += 1;
            self.total_ms += duration;
            if *duration > self.max_ms {
                self.max_ms = *duration;
            }
        }
    }

    pub fn stop(&mut self) {
        if !self.observing { return; }
        self.observing = false;
        if self.session_id.is_empty() { return; }
        let sample = BusyLongtaskSample {
            session_id: std::mem::take(&mut self.session_id),
            longtask_count: self.count,
            longtask_total_ms: self.total_ms,
            longtask_max_ms: self.max_ms,
            busy_duration_ms: ((self.now)() - self.started_at_ms).max(0.0),
        };
        (self.emit)(&sample);
    }

    pub fn is_observing(&self) -> bool {
        self.observing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[core::prelude::v1::test]
    fn aggregates_and_emits_on_stop() {
        let samples: Rc<RefCell<Vec<BusyLongtaskSample>>> = Rc::new(RefCell::new(Vec::new()));
        let s2 = samples.clone();
        let mut watcher = BusyLongtaskWatcher::new(
            Box::new(move |s| s2.borrow_mut().push(s.clone())),
            Box::new(|| 1500.0),
            Box::new(|| true),
        );
        watcher.start("s1");
        watcher.record_entries(&[50.0, 120.0, 20.0]);
        watcher.stop();
        let out = samples.borrow();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].session_id, "s1");
        assert_eq!(out[0].longtask_count, 3);
        assert_eq!(out[0].longtask_total_ms, 190.0);
        assert_eq!(out[0].longtask_max_ms, 120.0);
        assert_eq!(out[0].busy_duration_ms, 0.0);
        let mut unavailable = BusyLongtaskWatcher::new(Box::new(|_| {}), Box::new(|| 0.0), Box::new(|| false));
        unavailable.start("s2");
        assert!(!unavailable.is_observing());
    }
}