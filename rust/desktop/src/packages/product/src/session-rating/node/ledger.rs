//! Port of `packages/product/src/session-rating/node/ledger.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub const TS_SOURCE: &str = "packages/product/src/session-rating/node/ledger.ts";
pub const TS_LINES: usize = 108;

pub const RATING_REPORT_RETENTION_MS: f64 = 10.0 * 60.0 * 1000.0;
pub const RATING_REPORT_CAPACITY: usize = 1024;

pub type RatingTracker = Arc<dyn Fn(&str, &Value, &Value) + Send + Sync>;

#[derive(Clone)]
pub struct RatingRegistration {
    pub mount: String,
    pub event: String,
    pub properties: Value,
    pub context: Value,
    pub track: RatingTracker,
}

#[derive(Clone)]
struct Entry {
    registration: RatingRegistration,
    shown: bool,
    expires_at: f64,
    detached_at: Option<f64>,
}

pub struct SessionRatingLedger {
    entries: Vec<(String, Entry)>,
    telemetry_disabled: Box<dyn Fn() -> bool + Send + Sync>,
    now_fn: Box<dyn Fn() -> f64 + Send + Sync>,
}

impl SessionRatingLedger {
    pub fn new(
        telemetry_disabled: impl Fn() -> bool + Send + Sync + 'static,
        now: Option<Box<dyn Fn() -> f64 + Send + Sync>>,
    ) -> Self {
        Self {
            entries: Vec::new(),
            telemetry_disabled: Box::new(telemetry_disabled),
            now_fn: now.unwrap_or_else(|| Box::new(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64() * 1000.0)
                    .unwrap_or(0.0)
            })),
        }
    }

    fn now(&self) -> f64 {
        (self.now_fn)()
    }

    fn prune(&mut self) {
        let now = self.now();
        self.entries.retain(|(_, e)| e.expires_at > now);
    }

    pub fn register(&mut self, registration: RatingRegistration) {
        self.prune();
        let appearance_id = registration
            .properties
            .get("appearance_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let expires_at = self.now() + RATING_REPORT_RETENTION_MS;
        if let Some(slot) = self.entries.iter_mut().find(|(id, _)| *id == appearance_id) {
            slot.1 = Entry { registration, shown: false, expires_at, detached_at: None };
        } else {
            self.entries.push((appearance_id, Entry { registration, shown: false, expires_at, detached_at: None }));
        }
        while self.entries.len() > RATING_REPORT_CAPACITY {
            self.entries.remove(0);
        }
    }

    pub fn report(&mut self, session_id: &str, report: &Value) {
        self.prune();
        let Some(appearance_id) = report.get("appearanceId").and_then(Value::as_str) else { return };
        let Some(pos) = self.entries.iter().position(|(id, _)| id == appearance_id) else { return };
        if self.entries[pos].1.registration.context.get("sessionId").and_then(Value::as_str) != Some(session_id) {
            return;
        }
        if (self.telemetry_disabled)() {
            self.entries.remove(pos);
            return;
        }
        let report_type = report.get("type").and_then(Value::as_str).unwrap_or("");
        let entry_before = self.entries[pos].1.clone();
        let was_shown = entry_before.shown;
        if report_type == "shown" {
            if was_shown { return; }
            let entry = &mut self.entries[pos].1;
            entry.shown = true;
            entry.expires_at = match entry.detached_at {
                None => f64::INFINITY,
                Some(t) => t + RATING_REPORT_RETENTION_MS,
            };
        } else {
            self.entries.remove(pos);
        }
        let entry = entry_before;
        if !was_shown {
            let mut props = entry.registration.properties.clone();
            if let Some(obj) = props.as_object_mut() {
                obj.insert("event_type".into(), Value::String("appeared".into()));
            }
            Self::track(&entry, &props);
        }
        if report_type == "shown" { return; }
        let mut props = entry.registration.properties.clone();
        if let Some(obj) = props.as_object_mut() {
            obj.insert("event_type".into(), Value::String(if report_type == "respond" { "responded" } else { "abandoned" }.into()));
            if report_type == "respond" {
                if let Some(resp) = report.get("response") {
                    obj.insert("response".into(), resp.clone());
                }
            }
        }
        Self::track(&entry, &props);
    }

    pub fn detach(&mut self, mount: &str) {
        self.prune();
        let now = self.now();
        for (_, entry) in self.entries.iter_mut() {
            if entry.registration.mount != mount || entry.detached_at.is_some() { continue; }
            entry.detached_at = Some(now);
            entry.expires_at = entry.expires_at.min(now + RATING_REPORT_RETENTION_MS);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn track(entry: &Entry, properties: &Value) {
        let r = &entry.registration;
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            (r.track)(&r.event, properties, &r.context);
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn reg(tracker: Arc<dyn Fn(&str, &Value, &Value) + Send + Sync>) -> RatingRegistration {
        RatingRegistration {
            mount: "m".into(),
            event: "ev".into(),
            properties: json!({"appearance_id":"a1"}),
            context: json!({"sessionId":"s1"}),
            track: tracker,
        }
    }

    #[core::prelude::v1::test]
    fn lifecycle_tracks_appeared_then_response() {
        let seen: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        let tracker: Arc<dyn Fn(&str, &Value, &Value) + Send + Sync> = Arc::new(move |_, props, _| seen2.lock().unwrap().push(props.clone()));
        let mut ledger = SessionRatingLedger::new(|| false, Some(Box::new(|| 1000.0)));
        ledger.register(reg(tracker));
        ledger.report("other", &json!({"type":"shown","appearanceId":"a1"}));
        ledger.report("s1", &json!({"type":"shown","appearanceId":"a1"}));
        assert_eq!(seen.lock().unwrap().len(), 1);
        ledger.report("s1", &json!({"type":"respond","appearanceId":"a1","response":"good"}));
        let v = seen.lock().unwrap().clone();
        assert_eq!(v.len(), 2);
        assert_eq!(v[1]["event_type"], "responded");
        assert_eq!(v[1]["response"], "good");
    }
}