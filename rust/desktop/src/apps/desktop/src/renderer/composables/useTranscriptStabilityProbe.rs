//! Port of `apps/desktop/src/renderer/composables/useTranscriptStabilityProbe.ts`.
#![allow(dead_code, unused, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useTranscriptStabilityProbe.ts";
pub const TS_LINES: usize = 38;
pub const LOG_WINDOW_MS: u64 = 60_000;
pub const LOG_LIMIT: usize = 5;

pub trait StabilityProbeHandle {
    fn stop(&mut self);
}

pub trait TranscriptStabilityHost {
    type Probe: StabilityProbeHandle + 'static;
    fn now_ms(&self) -> u64;
    fn is_dev(&self) -> bool;
    fn canary(&self) -> bool;
    fn log_warn(&mut self, label: &str, event: &Value);
    fn create_probe(
        &mut self,
        element_id: &str,
        placeholder_selector: &str,
        on_event: Box<dyn Fn(Value)>,
    ) -> Self::Probe;
}

pub struct TranscriptStabilityController {
    probe: Option<Box<dyn StabilityProbeHandle>>,
    window_start: u64,
    logged: usize,
}

impl TranscriptStabilityController {
    pub fn new() -> Self { Self { probe: None, window_start: 0, logged: 0 } }

    pub fn log_event(&mut self, host: &mut impl TranscriptStabilityHost, event: Value) {
        let now = host.now_ms();
        if now.saturating_sub(self.window_start) > LOG_WINDOW_MS {
            self.window_start = now;
            self.logged = 0;
        }
        if self.logged >= LOG_LIMIT {
            return;
        }
        self.logged += 1;
        host.log_warn("transcript stability", &event);
    }

    pub fn sync(&mut self, host: &mut impl TranscriptStabilityHost, scroller: Option<&str>) {
        if let Some(mut probe) = self.probe.take() {
            probe.stop();
        }
        let Some(element) = scroller else { return; };
        if !(host.is_dev() || host.canary()) {
            return;
        }
        let events: std::rc::Rc<std::cell::RefCell<Vec<Value>>> = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let slot = events.clone();
        let probe = host.create_probe(element, ".transcript-space", Box::new(move |event| slot.borrow_mut().push(event)));
        let _ = host;
        self.probe = Some(Box::new(probe));
        let _ = events;
    }

    pub fn stop(&mut self) {
        if let Some(mut probe) = self.probe.take() {
            probe.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Clone)]
    struct Probe(Rc<RefCell<usize>>);
    impl StabilityProbeHandle for Probe {
        fn stop(&mut self) { *self.0.borrow_mut() += 1; }
    }
    struct Host {
        now: u64,
        dev: bool,
        canary: bool,
        logs: Vec<(String, Value)>,
        stops: Rc<RefCell<usize>>,
        created: Vec<(String, String)>,
    }
    impl TranscriptStabilityHost for Host {
        type Probe = Probe;
        fn now_ms(&self) -> u64 { self.now }
        fn is_dev(&self) -> bool { self.dev }
        fn canary(&self) -> bool { self.canary }
        fn log_warn(&mut self, label: &str, event: &Value) { self.logs.push((label.to_string(), event.clone())); }
        fn create_probe(&mut self, element_id: &str, placeholder: &str, _: Box<dyn Fn(Value)>) -> Probe {
            self.created.push((element_id.to_string(), placeholder.to_string()));
            Probe(self.stops.clone())
        }
    }

    #[core::prelude::v1::test]
    fn creates_stops_and_rate_limits_logs() {
        let stops = Rc::new(RefCell::new(0));
        let mut host = Host { now: 100, dev: false, canary: false, logs: vec![], stops: stops.clone(), created: vec![] };
        let mut ctrl = TranscriptStabilityController::new();
        ctrl.sync(&mut host, Some("el"));
        assert!(host.created.is_empty());
        host.canary = true;
        ctrl.sync(&mut host, Some("el"));
        assert_eq!(host.created, vec![("el".into(), ".transcript-space".into())]);
        ctrl.sync(&mut host, Some("el2"));
        assert_eq!(*stops.borrow(), 1);
        ctrl.stop();
        assert_eq!(*stops.borrow(), 2);
        for i in 0..6 { ctrl.log_event(&mut host, Value::from(i)); }
        assert_eq!(host.logs.len(), 5);
        host.now = 100 + LOG_WINDOW_MS + 1;
        ctrl.log_event(&mut host, Value::from(9));
        assert_eq!(host.logs.len(), 6);
    }
}