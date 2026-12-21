//! Port of apps/desktop/src/backend/diagnostics/track.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::sync::Mutex;

pub const TS_SOURCE: &str = "apps/desktop/src/backend/diagnostics/track.ts";
pub const MAX_PENDING_EVENTS: usize = 200;

pub type TrackImpl = std::sync::Arc<dyn Fn(&str, Option<&Value>) + Send + Sync>;

static STATE: OnceLock<Mutex<TrackState>> = OnceLock::new();

struct TrackState {
    imp: Option<TrackImpl>,
    pending: Vec<(String, Option<Value>)>,
    runtime_locale: Option<String>,
}

fn state() -> &'static Mutex<TrackState> {
    STATE.get_or_init(|| {
        Mutex::new(TrackState {
            imp: None,
            pending: Vec::new(),
            runtime_locale: None,
        })
    })
}

pub fn set_desktop_track_impl(next: Option<TrackImpl>) {
    let replay = {
        let mut guard = state().lock().unwrap();
        guard.imp = next.clone();
        if next.is_none() {
            guard.pending.clear();
            return;
        }
        std::mem::take(&mut guard.pending)
    };
    if let Some(imp) = next {
        for (event, properties) in replay {
            imp(&event, properties.as_ref());
        }
    }
}

pub fn track_desktop_event(event: &str, properties: Option<&Value>) {
    let mut guard = state().lock().unwrap();
    if let Some(imp) = guard.imp.clone() {
        drop(guard);
        imp(event, properties);
        return;
    }
    if guard.pending.len() >= MAX_PENDING_EVENTS {
        guard.pending.remove(0);
    }
    guard.pending.push((event.to_string(), properties.cloned()));
}

pub fn try_send_desktop_event(event: &str, properties: Option<&Value>) {
    track_desktop_event(event, properties);
}

pub fn set_runtime_locale(next: Option<&str>) {
    state().lock().unwrap().runtime_locale = next.map(|s| s.to_string());
}

pub fn get_runtime_locale() -> Option<String> {
    state().lock().unwrap().runtime_locale.clone()
}

/// The shared lock for every test that touches process-wide telemetry/tracker
/// state (this suite, inbox, telemetry and app-client tracker swaps).
#[cfg(test)]
pub(crate) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    crate::packages::app_client::src::contracts::product_tracker_test_lock()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn pending_is_capped_at_max() {
        let _guard = test_lock();
        set_desktop_track_impl(None);
        for i in 0..(MAX_PENDING_EVENTS + 5) {
            track_desktop_event(&format!("e{i}"), None);
        }
        let len = state().lock().unwrap().pending.len();
        assert_eq!(len, MAX_PENDING_EVENTS);
        assert_eq!(state().lock().unwrap().pending[0].0, "e5");
        set_desktop_track_impl(None);
    }

    #[core::prelude::v1::test]
    fn runtime_locale_round_trips() {
        let _guard = test_lock();
        set_runtime_locale(Some("zh"));
        assert_eq!(get_runtime_locale().as_deref(), Some("zh"));
        set_runtime_locale(None);
        assert_eq!(get_runtime_locale(), None);
    }
}