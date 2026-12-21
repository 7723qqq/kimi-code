//! Port of `apps/desktop/src/main/browser/browser-control-preload.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::browser_control::{
    parse_browser_control_dialogs, parse_browser_control_download_action, parse_browser_control_pointer,
};
use crate::apps::desktop::src::shared::browser_run::is_browser_id;
use serde_json::Value;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-control-preload.ts";
pub const TS_LINES: usize = 39;
pub const BRIDGE_KEY: &str = "kimiBrowserControl";
pub const CH_READY: &str = "kimi:browser-control-ready";
pub const CH_TAKEOVER: &str = "kimi:browser-control-takeover";
pub const CH_DOWNLOAD: &str = "kimi:browser-control-download";
pub const CH_DIALOGS: &str = "kimi:browser-control-dialogs";
pub const CH_SURFACE: &str = "kimi:browser-control-surface";
pub const CH_ACTIVITY: &str = "kimi:browser-control-activity";
pub const CH_RESIZING: &str = "kimi:browser-control-resizing";
pub const CH_POINTER: &str = "kimi:browser-control-pointer";

pub trait BrowserControlIpc {
    fn send(&mut self, channel: &str, payload: Option<Value>);
    fn subscribe(&mut self, channel: &str, listener: Box<dyn Fn(&Value) + Send>) -> u64;
    fn unsubscribe(&mut self, channel: &str, id: u64);
}

pub trait BrowserControlSurfaceBridge {
    fn ready(&mut self);
    fn take_over(&mut self, browser_id: &str, revision: i64);
    fn download_action(&mut self, action: Value);
    fn on_dialogs(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64;
    fn on_surface(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64;
    fn on_activity(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64;
    fn on_resizing(&mut self, cb: Box<dyn Fn() + Send>) -> u64;
    fn on_pointer(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64;
    fn off(&mut self, channel: &str, id: u64);
}

fn revision_valid(value: Option<&Value>) -> bool {
    let Some(number) = value.and_then(Value::as_f64) else { return false; };
    number.is_finite() && number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_991.0
}

pub fn valid_takeover(value: &Value) -> bool {
    let Some(obj) = value.as_object() else { return false; };
    obj.len() == 2
        && obj.get("browserId").map(is_browser_id).unwrap_or(false)
        && revision_valid(obj.get("revision"))
}

pub fn valid_activity(value: &Value) -> bool {
    let Some(obj) = value.as_object() else { return false; };
    if !obj.get("browserId").map(is_browser_id).unwrap_or(false) || !revision_valid(obj.get("revision")) {
        return false;
    }
    match obj.get("activity") {
        Some(Value::Null) => {}
        Some(Value::String(a)) if crate::apps::desktop::src::shared::browser_control::BROWSER_CONTROL_ACTIVITIES.contains(&a.as_str()) => {}
        _ => return false,
    }
    if let Some(id) = obj.get("id") {
        let ok = id.as_f64().map(|n| n.is_finite() && n.fract() == 0.0 && n >= 1.0).unwrap_or(false);
        if !ok { return false; }
    }
    if let Some(scan) = obj.get("scan") { if !scan.is_boolean() { return false; } }
    if let Some(target) = obj.get("target") {
        if !target.as_str().map(|s| s.chars().count() <= 80).unwrap_or(false) { return false; }
    }
    if let Some(rect) = obj.get("rect") {
        let Some(rect) = rect.as_object() else { return false; };
        if !["x", "y", "width", "height"].iter().all(|k| rect.get(*k).and_then(Value::as_f64).map(f64::is_finite).unwrap_or(false)) {
            return false;
        }
    }
    true
}

pub fn valid_surface(value: &Value) -> bool {
    if value.is_null() { return true; }
    let Some(obj) = value.as_object() else { return false; };
    let radius = |v: &Value| v.as_array().map(|a| a.len() == 4 && a.iter().all(|r| r.as_f64().map(|n| (0.0..=64.0).contains(&n)).unwrap_or(false))).unwrap_or(false);
    obj.get("browserId").map(is_browser_id).unwrap_or(false)
        && revision_valid(obj.get("revision"))
        && obj.get("startedAt").and_then(Value::as_f64).map(f64::is_finite).unwrap_or(false)
        && obj.get("labels").map(Value::is_object).unwrap_or(false)
        && obj.get("controller").map(|v| v.as_str().map(|s| !s.is_empty() && s.chars().count() <= 1024).unwrap_or(false)).unwrap_or(true)
        && matches!(obj.get("colorScheme").and_then(Value::as_str), Some("light" | "dark"))
        && obj.get("reducedMotion").map(Value::is_boolean).unwrap_or(false)
        && obj.get("corners").map(radius).unwrap_or(false)
        && obj.get("insets").map(radius).unwrap_or(false)
}

pub struct BrowserControlPreload<'a, I: BrowserControlIpc> {
    ipc: &'a mut I,
}

impl<'a, I: BrowserControlIpc> BrowserControlPreload<'a, I> {
    pub fn new(ipc: &'a mut I) -> Self { Self { ipc } }
}

impl<'a, I: BrowserControlIpc> BrowserControlSurfaceBridge for BrowserControlPreload<'a, I> {
    fn ready(&mut self) { self.ipc.send(CH_READY, None); }
    fn take_over(&mut self, browser_id: &str, revision: i64) {
        let payload = serde_json::json!({"browserId": browser_id, "revision": revision});
        if valid_takeover(&payload) { self.ipc.send(CH_TAKEOVER, Some(payload)); }
    }
    fn download_action(&mut self, action: Value) {
        if parse_browser_control_download_action(&action).is_some() {
            self.ipc.send(CH_DOWNLOAD, Some(action));
        }
    }
    fn on_dialogs(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64 {
        self.ipc.subscribe(CH_DIALOGS, Box::new(move |value| {
            if parse_browser_control_dialogs(value).is_some() { cb(value); }
        }))
    }
    fn on_surface(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64 {
        self.ipc.subscribe(CH_SURFACE, Box::new(move |value| { if valid_surface(value) { cb(value); } }))
    }
    fn on_activity(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64 {
        self.ipc.subscribe(CH_ACTIVITY, Box::new(move |value| { if valid_activity(value) { cb(value); } }))
    }
    fn on_resizing(&mut self, cb: Box<dyn Fn() + Send>) -> u64 {
        self.ipc.subscribe(CH_RESIZING, Box::new(move |_| cb()))
    }
    fn on_pointer(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64 {
        self.ipc.subscribe(CH_POINTER, Box::new(move |value| {
            if parse_browser_control_pointer(value).is_some() { cb(value); }
        }))
    }
    fn off(&mut self, channel: &str, id: u64) { self.ipc.unsubscribe(channel, id); }
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct IpcInner {
        sent: Vec<(String, Option<Value>)>,
        listeners: Vec<(String, u64, Arc<Mutex<Box<dyn Fn(&Value) + Send>>>)>,
        next: u64,
    }
    #[derive(Clone, Default)]
    struct Ipc(Arc<Mutex<IpcInner>>);
    impl BrowserControlIpc for Ipc {
        fn send(&mut self, channel: &str, payload: Option<Value>) { self.0.lock().unwrap().sent.push((channel.to_string(), payload)); }
        fn subscribe(&mut self, channel: &str, listener: Box<dyn Fn(&Value) + Send>) -> u64 {
            let mut guard = self.0.lock().unwrap();
            guard.next += 1;
            let id = guard.next;
            guard.listeners.push((channel.to_string(), id, Arc::new(Mutex::new(listener))));
            id
        }
        fn unsubscribe(&mut self, channel: &str, id: u64) {
            self.0.lock().unwrap().listeners.retain(|(c, i, _)| !(c == channel && *i == id));
        }
    }

    #[core::prelude::v1::test]
    fn validates_payloads_and_filters_listeners() {
        assert!(valid_takeover(&json!({"browserId": "b1", "revision": 2})));
        assert!(!valid_takeover(&json!({"browserId": "b1", "revision": 1.5})));
        assert!(valid_activity(&json!({"browserId": "b1", "revision": 1, "activity": "clicking"})));
        assert!(!valid_activity(&json!({"browserId": "b1", "revision": 1, "activity": "dancing"})));
        assert!(valid_surface(&Value::Null));
        let ipc = Ipc::default();
        let mut handle = ipc.clone();
        let hits = Arc::new(Mutex::new(Vec::<Value>::new()));
        let h = hits.clone();
        let id;
        {
            let mut preload = BrowserControlPreload::new(&mut handle);
            preload.ready();
            preload.take_over("b1", 2);
            preload.take_over("", 2);
            id = preload.on_activity(Box::new(move |v| h.lock().unwrap().push(v.clone())));
            let listener = ipc.0.lock().unwrap().listeners[0].2.clone();
            let guard = listener.lock().unwrap();
            guard(&json!({"browserId": "b1", "revision": 1, "activity": "clicking"}));
            guard(&json!({"browserId": "b1", "revision": 1, "activity": "bad"}));
            drop(guard);
            preload.off(CH_ACTIVITY, id);
        }
        assert_eq!(hits.lock().unwrap().len(), 1);
        let inner = ipc.0.lock().unwrap();
        assert_eq!(inner.sent.len(), 2);
        assert_eq!(inner.sent[0].0, CH_READY);
        assert_eq!(inner.listeners.len(), 0);
    }
}