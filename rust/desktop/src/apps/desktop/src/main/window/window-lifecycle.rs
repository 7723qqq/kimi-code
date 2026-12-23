//! Ported from apps/desktop/src/main/window/window-lifecycle.ts (33 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowLifecycleEvent {
    pub action: String,
    pub reason: Option<String>,
    pub visible_duration_ms: Option<i64>,
}

impl WindowLifecycleEvent {
    pub fn to_value(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("action".into(), json!(self.action));
        if let Some(reason) = &self.reason {
            obj.insert("reason".into(), json!(reason));
        }
        if let Some(duration) = self.visible_duration_ms {
            obj.insert("visible_duration_ms".into(), json!(duration));
        }
        Value::Object(obj)
    }
}

struct LifecycleState {
    current_action: Option<String>,
    last_shown_at: Option<i64>,
}

fn lifecycle_state() -> &'static Mutex<LifecycleState> {
    static STATE: std::sync::OnceLock<Mutex<LifecycleState>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| Mutex::new(LifecycleState { current_action: None, last_shown_at: None }))
}

/// window-lifecycle.ts: recordWindowLifecycle — repeated actions are ignored;
/// leaving the `shown` state reports the visible duration.
pub fn record_window_lifecycle(
    action: &str,
    reason: Option<&str>,
    now_ms: i64,
    mut track: impl FnMut(&Value),
) {
    let mut state = lifecycle_state().lock().unwrap();
    if state.current_action.as_deref() == Some(action) {
        return;
    }
    let previous = state.current_action.clone();
    state.current_action = Some(action.to_string());
    if action == "shown" {
        state.last_shown_at = Some(now_ms);
        drop(state);
        track(&json!({"action": action}));
        return;
    }
    let mut event = WindowLifecycleEvent {
        action: action.to_string(),
        reason: reason.map(|r| r.to_string()),
        visible_duration_ms: None,
    };
    if let Some(shown_at) = state.last_shown_at {
        if previous.as_deref() == Some("shown") {
            event.visible_duration_ms = Some((now_ms - shown_at).max(0));
        }
    }
    drop(state);
    track(&event.to_value());
}

/// window-lifecycle.ts: finalizeWindowLifecycle
pub fn finalize_window_lifecycle(now_ms: i64, track: impl FnMut(&Value)) {
    let current = lifecycle_state().lock().unwrap().current_action.clone();
    match current.as_deref() {
        None | Some("closed") => {}
        Some(_) => record_window_lifecycle("closed", Some("quit"), now_ms, track),
    }
}

pub fn window_lifecycle_self_checks() -> Result<(), String> {
    let mut events: Vec<Value> = Vec::new();
    record_window_lifecycle("shown", None, 1000, |v| events.push(v.clone()));
    record_window_lifecycle("shown", None, 2000, |v| events.push(v.clone()));
    if events.len() != 1 || events[0].get("action").and_then(|v| v.as_str()) != Some("shown") {
        return Err(format!("first shown: {events:?}"));
    }
    record_window_lifecycle("hidden", Some("minimize"), 1500, |v| events.push(v.clone()));
    if events.len() != 2 {
        return Err("hidden event".into());
    }
    if events[1].get("visible_duration_ms").and_then(|v| v.as_i64()) != Some(500) {
        return Err(format!("visible duration: {:?}", events[1]));
    }
    if events[1].get("reason").and_then(|v| v.as_str()) != Some("minimize") {
        return Err("reason".into());
    }
    record_window_lifecycle("closed", Some("quit"), 2000, |v| events.push(v.clone()));
    if events[2].get("visible_duration_ms").is_some() {
        return Err("duration only after shown".into());
    }
    finalize_window_lifecycle(2500, |v| events.push(v.clone()));
    if events.len() != 3 {
        return Err("finalize after closed".into());
    }
    Ok(())
}
