//! Port of packages/app-client/src/lib/perfTracking.ts (busy window + timing state).

fn js_round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

#[derive(Clone, Debug, PartialEq)]
pub struct BusyReport {
    pub session_id: String,
    pub longtask_count: u64,
    pub longtask_total_ms: i64,
    pub longtask_max_ms: i64,
    pub busy_duration_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionOpenTimingReport {
    pub session_id: String,
    pub duration_ms: i64,
    pub cached: bool,
}

#[derive(Clone, Debug)]
struct BusyWindow {
    session_id: String,
    t0: f64,
    ended_at: Option<f64>,
    count: u64,
    total_ms: f64,
    max_ms: f64,
}

#[derive(Clone, Debug, Default)]
pub struct BusyWindowTracker {
    observer_running: Option<bool>,
    window: Option<BusyWindow>,
    pending_busy_report: Option<u64>,
}

impl BusyWindowTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_longtask(&mut self, duration_ms: f64) -> bool {
        let Some(window) = self.window.as_mut() else {
            return false;
        };
        if window.ended_at.is_some() {
            return false;
        }
        window.count += 1;
        window.total_ms += duration_ms;
        window.max_ms = window.max_ms.max(duration_ms);
        true
    }

    fn report_window(&mut self, now: f64) -> Option<BusyReport> {
        let window = self.window.take()?;
        let end = window.ended_at.unwrap_or(now);
        Some(BusyReport {
            session_id: window.session_id,
            longtask_count: window.count,
            longtask_total_ms: js_round(window.total_ms),
            longtask_max_ms: js_round(window.max_ms),
            busy_duration_ms: js_round(end - window.t0),
        })
    }

    pub fn cancel_pending_busy_report(&mut self) -> bool {
        self.pending_busy_report.take().is_some()
    }

    pub fn report_busy_window(&mut self, now: f64) -> Option<BusyReport> {
        self.cancel_pending_busy_report();
        self.report_window(now)
    }

    pub fn open_session_busy_window(
        &mut self,
        session_id: &str,
        now: f64,
        can_start_observer: bool,
    ) -> Option<BusyReport> {
        if let Some(window) = self.window.as_mut() {
            if window.session_id == session_id {
                self.pending_busy_report = None;
                window.ended_at = None;
                return None;
            }
        }
        let previous = self.report_busy_window(now);
        if self.observer_running.is_none() {
            self.observer_running = Some(can_start_observer);
        }
        if self.observer_running != Some(true) {
            return previous;
        }
        self.window = Some(BusyWindow {
            session_id: session_id.to_string(),
            t0: now,
            ended_at: None,
            count: 0,
            total_ms: 0.0,
            max_ms: 0.0,
        });
        previous
    }

    pub fn close_session_busy_window(&mut self, now: f64) -> bool {
        let Some(window) = self.window.as_mut() else {
            return false;
        };
        if window.ended_at.is_some() {
            return false;
        }
        window.ended_at = Some(now);
        self.pending_busy_report = Some(1);
        true
    }

    pub fn flush_busy_window(&mut self, now: f64) -> Option<BusyReport> {
        self.report_busy_window(now)
    }

    pub fn active_session(&self) -> Option<&str> {
        self.window.as_ref().map(|window| window.session_id.as_str())
    }
}

pub fn start_longtask_observer(supported_entry_types: &[&str]) -> bool {
    supported_entry_types.contains(&"longtask")
}

pub fn next_frame(callback: impl FnOnce()) {
    callback();
}

pub fn report(
    session_id: &str,
    cached: bool,
    t0: f64,
    now: f64,
    is_current: bool,
) -> Option<SessionOpenTimingReport> {
    session_open_timing_report(session_id, cached, t0, now, is_current)
}

pub fn start_session_open_timing(
    session_id: String,
    t0: f64,
) -> impl FnOnce(bool, bool, bool, f64) -> Option<SessionOpenTimingReport> {
    move |cached, is_loaded, is_current, now| {
        if !should_report_after_baseline(is_current, is_loaded) {
            return None;
        }
        report(&session_id, cached, t0, now, is_current)
    }
}

pub fn session_open_timing_report(
    session_id: &str,
    cached: bool,
    t0: f64,
    now: f64,
    is_current: bool,
) -> Option<SessionOpenTimingReport> {
    if !is_current {
        return None;
    }
    Some(SessionOpenTimingReport {
        session_id: session_id.to_string(),
        duration_ms: js_round(now - t0),
        cached,
    })
}

pub fn should_report_after_baseline(is_current: bool, is_loaded: bool) -> bool {
    is_current && is_loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn aggregates_longtasks_and_flushes_after_close() {
        let mut tracker = BusyWindowTracker::new();
        assert!(tracker.open_session_busy_window("s1", 100.0, true).is_none());
        assert!(tracker.record_longtask(80.2));
        assert!(tracker.record_longtask(20.1));
        assert!(tracker.close_session_busy_window(300.4));
        assert!(!tracker.record_longtask(10.0));
        let report = tracker.flush_busy_window(999.0).unwrap();
        assert_eq!(report.session_id, "s1");
        assert_eq!(report.longtask_count, 2);
        assert_eq!(report.longtask_total_ms, 100);
        assert_eq!(report.longtask_max_ms, 80);
        assert_eq!(report.busy_duration_ms, 200);
        assert!(tracker.flush_busy_window(999.0).is_none());
    }

    #[core::prelude::v1::test]
    fn reopens_same_session_and_reports_replaced_session() {
        let mut tracker = BusyWindowTracker::new();
        tracker.open_session_busy_window("s1", 10.0, true);
        tracker.record_longtask(5.0);
        tracker.close_session_busy_window(20.0);
        assert!(tracker.open_session_busy_window("s1", 25.0, true).is_none());
        assert_eq!(tracker.active_session(), Some("s1"));
        tracker.record_longtask(7.0);
        let replaced = tracker.open_session_busy_window("s2", 50.0, true).unwrap();
        assert_eq!(replaced.busy_duration_ms, 40);
        assert_eq!(replaced.longtask_count, 2);
        assert_eq!(tracker.active_session(), Some("s2"));
    }

    #[core::prelude::v1::test]
    fn skips_windows_when_observer_unsupported() {
        let mut tracker = BusyWindowTracker::new();
        tracker.open_session_busy_window("s1", 0.0, false);
        assert_eq!(tracker.active_session(), None);
        assert!(!tracker.record_longtask(5.0));
        tracker.open_session_busy_window("s1", 10.0, true);
        assert_eq!(tracker.active_session(), None);
    }

    #[core::prelude::v1::test]
    fn reports_open_timing_only_when_current() {
        assert!(session_open_timing_report("s1", true, 10.0, 12.6, false).is_none());
        let report = session_open_timing_report("s1", true, 10.0, 12.6, true).unwrap();
        assert_eq!(report.duration_ms, 3);
        assert!(report.cached);
        assert!(should_report_after_baseline(true, true));
        assert!(!should_report_after_baseline(true, false));
    }
}