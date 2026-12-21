//! Port of `apps/desktop/src/renderer/debug/rendererErrors.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::error_signature::{error_signature, signature_of, ErrorSignature, SignatureValue};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/debug/rendererErrors.ts";
pub const TS_LINES: usize = 60;
pub const RENDERER_ERROR_WINDOW_MS: u64 = 60_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RendererErrorSource {
    Vue,
    Window,
    Rejection,
}

impl RendererErrorSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Vue => "vue",
            Self::Window => "window",
            Self::Rejection => "rejection",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TraceRendererError {
    Vue { error_class: String, error: SignatureValue },
    Window { error_class: String, message: String, stack: Option<String> },
    Rejection { reason: SignatureValue },
}

struct ErrorReporterState {
    phase: &'static str,
    last_sent: HashMap<String, u64>,
}

fn reporter_state() -> &'static Mutex<ErrorReporterState> {
    static STATE: OnceLock<Mutex<ErrorReporterState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(ErrorReporterState { phase: "boot", last_sent: HashMap::new() }))
}

pub fn mark_renderer_running() {
    reporter_state().lock().unwrap().phase = "running";
}

pub fn reset_renderer_error_state() {
    let mut state = reporter_state().lock().unwrap();
    state.phase = "boot";
    state.last_sent.clear();
}

pub fn renderer_phase() -> &'static str {
    reporter_state().lock().unwrap().phase
}

pub fn is_benign_window_error(message: &str, error_is_error_object: bool) -> bool {
    if error_is_error_object {
        return false;
    }
    message.starts_with("ResizeObserver loop completed with undelivered notifications")
        || message.starts_with("ResizeObserver loop limit exceeded")
}

pub fn rejection_error_class(reason: &SignatureValue) -> String {
    match reason {
        SignatureValue::Error { name, .. } => name.clone(),
        SignatureValue::Other { type_name, .. } => {
            if type_name.is_empty() { "Unknown".to_string() } else { type_name.clone() }
        }
    }
}

fn track_renderer_error(
    track: &mut impl FnMut(&str, &Value),
    error_class: &str,
    source: RendererErrorSource,
    signature: &ErrorSignature,
    now: u64,
) {
    let mut state = reporter_state().lock().unwrap();
    if let Some(last) = state.last_sent.get(&signature.fingerprint).copied() {
        if now.saturating_sub(last) < RENDERER_ERROR_WINDOW_MS {
            return;
        }
    }
    state.last_sent.insert(signature.fingerprint.clone(), now);
    let phase = state.phase;
    drop(state);
    let mut props = serde_json::Map::new();
    props.insert("error_class".to_string(), json!(error_class));
    props.insert("source".to_string(), json!(source.as_str()));
    props.insert("fingerprint".to_string(), json!(signature.fingerprint));
    if let Some(top) = &signature.top_frame {
        props.insert("top_frame".to_string(), json!(top));
    }
    props.insert("phase".to_string(), json!(phase));
    track("renderer_error", &Value::Object(props));
}

pub fn report_renderer_error(
    error: &TraceRendererError,
    now: u64,
    track: &mut impl FnMut(&str, &Value),
) {
    match error {
        TraceRendererError::Vue { error_class, error: value } => {
            let signed = signature_of(value);
            let sig = ErrorSignature { fingerprint: signed.fingerprint, top_frame: signed.top_frame };
            track_renderer_error(track, error_class, RendererErrorSource::Vue, &sig, now);
        }
        TraceRendererError::Window { error_class, message, stack } => {
            let sig = error_signature(error_class, message, stack.as_deref());
            track_renderer_error(track, error_class, RendererErrorSource::Window, &sig, now);
        }
        TraceRendererError::Rejection { reason } => {
            let class = rejection_error_class(reason);
            let signed = signature_of(reason);
            let sig = ErrorSignature { fingerprint: signed.fingerprint, top_frame: signed.top_frame };
            track_renderer_error(track, &class, RendererErrorSource::Rejection, &sig, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn dedupes_within_window_and_tracks_phase() {
        reset_renderer_error_state();
        assert_eq!(renderer_phase(), "boot");
        assert!(is_benign_window_error("ResizeObserver loop limit exceeded", false));
        assert!(!is_benign_window_error("ResizeObserver loop limit exceeded", true));
        assert!(!is_benign_window_error("Boom", false));
        assert_eq!(rejection_error_class(&SignatureValue::Error { name: "TypeError".into(), message: "x".into(), stack: None }), "TypeError");
        assert_eq!(rejection_error_class(&SignatureValue::Other { type_name: String::new(), message: "x".into() }), "Unknown");
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, Value)>::new())); let ev = events.clone();
        let mut track = move |name: &str, props: &Value| ev.lock().unwrap().push((name.to_string(), props.clone()));
        let err = TraceRendererError::Window { error_class: "Error".into(), message: "boom".into(), stack: Some("at f (a.js:1:1)".into()) };
        report_renderer_error(&err, 1_000, &mut track);
        report_renderer_error(&err, 1_500, &mut track);
        assert_eq!(events.lock().unwrap().len(), 1);
        assert_eq!(events.lock().unwrap()[0].0, "renderer_error");
        assert_eq!(events.lock().unwrap()[0].1["source"], "window");
        assert_eq!(events.lock().unwrap()[0].1["phase"], "boot");
        mark_renderer_running();
        report_renderer_error(&err, 70_000, &mut track);
        assert_eq!(events.lock().unwrap().len(), 2);
        assert_eq!(events.lock().unwrap()[1].1["phase"], "running");
        let vue = TraceRendererError::Vue {
            error_class: "VueError".into(),
            error: SignatureValue::Error { name: "TypeError".into(), message: "bad".into(), stack: None },
        };
        report_renderer_error(&vue, 70_000, &mut track);
        assert_eq!(events.lock().unwrap().len(), 3);
        let rej = TraceRendererError::Rejection { reason: SignatureValue::Other { type_name: "Custom".into(), message: "oops".into() } };
        report_renderer_error(&rej, 70_000, &mut track);
        assert_eq!(events.lock().unwrap()[3].1["error_class"], "Custom");
        reset_renderer_error_state();
    }
}