//! Port of `apps/desktop/src/renderer/lib/browserOverlayDialog.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserOverlayDialog.ts";
pub const TS_LINES: usize = 175;

struct GlobalOverlayState {
    open_app_dialogs: HashSet<String>,
    open_count: i64,
    app_dialog_open: bool,
    host_confirm_request: Option<u64>,
    host_confirm_open: bool,
    host_confirm_listeners: BTreeMap<u64, Arc<dyn Fn(bool) + Send + Sync>>,
}

impl Default for GlobalOverlayState {
    fn default() -> Self {
        Self {
            open_app_dialogs: HashSet::new(),
            open_count: 0,
            app_dialog_open: false,
            host_confirm_request: None,
            host_confirm_open: false,
            host_confirm_listeners: BTreeMap::new(),
        }
    }
}

fn global_state() -> &'static Mutex<GlobalOverlayState> {
    static STATE: OnceLock<Mutex<GlobalOverlayState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(GlobalOverlayState::default()))
}

pub fn browser_overlay_app_dialog_open() -> bool { global_state().lock().unwrap().app_dialog_open }
pub fn open_browser_overlay_dialog_count() -> i64 { global_state().lock().unwrap().open_count }
pub fn browser_overlay_host_confirm_open() -> bool { global_state().lock().unwrap().host_confirm_open }

fn mark_app_dialog(token: &str, is_open: bool) {
    let mut state = global_state().lock().unwrap();
    if is_open { state.open_app_dialogs.insert(token.to_string()); } else { state.open_app_dialogs.remove(token); }
    state.app_dialog_open = !state.open_app_dialogs.is_empty();
}

fn change_open_count(delta: i64) { global_state().lock().unwrap().open_count += delta; }

pub fn adjust_open_browser_overlay_dialog_count(delta: i64) { change_open_count(delta); }

pub fn app_ui_has_focus(focus_probe: &dyn Fn() -> bool) -> bool { focus_probe() }

pub fn bridge_candidate(available: bool) -> Option<bool> {
    available.then_some(true)
}

pub fn bridge(available: bool) -> bool {
    can_use_browser_overlay_dialog(available)
}

pub fn register_browser_overlay_dialog(
    id: &str,
    available: bool,
    callbacks: OverlayDialogCallbacks,
) -> BrowserOverlayDialogHandle {
    BrowserOverlayDialogHandle::register(id, available, callbacks)
}

pub fn can_use_browser_overlay_dialog(bridge_available: bool) -> bool { bridge_available }

static NEXT_HOST_CONFIRM_LISTENER: AtomicU64 = AtomicU64::new(1);

pub fn observe_browser_overlay_host_confirm(
    callback: impl Fn(bool) + Send + Sync + 'static,
) -> Box<dyn Fn()> {
    let id = NEXT_HOST_CONFIRM_LISTENER.fetch_add(1, Ordering::SeqCst);
    global_state()
        .lock()
        .unwrap()
        .host_confirm_listeners
        .insert(id, Arc::new(callback));
    Box::new(move || {
        let mut state = global_state().lock().unwrap();
        state.host_confirm_listeners.remove(&id);
        state.host_confirm_request = None;
        state.host_confirm_open = false;
    })
}

fn notify_host_confirm(listeners: Vec<Arc<dyn Fn(bool) + Send + Sync>>, open: bool) {
    for listener in listeners {
        listener(open);
    }
}

pub trait BrowserOverlayDialogBridge {
    fn open_dialog(&mut self, request: Value);
    fn close_dialog(&mut self, dialog_id: &str);
    fn dismiss_dialog(&mut self, _dialog_id: &str) -> bool { false }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserOverlayDialogBridge {
    pub open_dialogs: std::collections::BTreeMap<String, Value>,
    pub dismissed: Vec<String>,
}

impl BrowserOverlayDialogBridge for DesktopBrowserOverlayDialogBridge {
    fn open_dialog(&mut self, request: Value) {
        let id = request
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if !id.is_empty() {
            self.open_dialogs.insert(id, request);
        }
    }

    fn close_dialog(&mut self, dialog_id: &str) {
        self.open_dialogs.remove(dialog_id);
    }

    fn dismiss_dialog(&mut self, dialog_id: &str) -> bool {
        let existed = self.open_dialogs.remove(dialog_id).is_some();
        if existed {
            self.dismissed.push(dialog_id.to_string());
        }
        existed
    }
}

pub struct OverlayDialogCallbacks {
    pub on_confirm: Box<dyn FnMut(Option<String>, Option<bool>)>,
    pub on_auxiliary: Option<Box<dyn FnMut(Option<String>, Option<bool>)>>,
    pub on_cancel: Box<dyn FnMut()>,
}

pub struct BrowserOverlayDialogHandle {
    id: String,
    active_id: String,
    available: bool,
    open: bool,
    disposed: bool,
    current_request: Option<Value>,
    pub callbacks: OverlayDialogCallbacks,
}

impl BrowserOverlayDialogHandle {
    pub fn register(id: &str, available: bool, callbacks: OverlayDialogCallbacks) -> Self {
        Self { id: id.to_string(), active_id: id.to_string(), available, open: false, disposed: false, current_request: None, callbacks }
    }

    fn set_open(&mut self, next: bool) {
        if self.open != next { change_open_count(if next { 1 } else { -1 }); }
        self.open = next;
    }

    fn send_current(&mut self, bridge: &mut dyn BrowserOverlayDialogBridge, viewport: (f64, f64)) {
        if self.disposed || !self.open || !self.available { return; }
        let Some(current) = &self.current_request else { return; };
        let mut request = current.as_object().cloned().unwrap_or_default();
        request.insert("dialogId".into(), json!(self.active_id));
        request.insert("viewport".into(), json!({ "width": 1.0_f64.max(viewport.0.round()), "height": 1.0_f64.max(viewport.1.round()) }));
        bridge.open_dialog(Value::Object(request));
    }

    pub fn show(&mut self, request: Value, generation: Option<&str>, bridge: &mut dyn BrowserOverlayDialogBridge, viewport: (f64, f64)) {
        if self.disposed || !self.available { return; }
        self.active_id = match generation { Some(gen) => format!("{}:{gen}", self.id), None => self.id.clone() };
        self.set_open(true);
        self.current_request = Some(request);
        mark_app_dialog(&self.id, true);
        self.send_current(bridge, viewport);
    }

    pub fn on_resize(&mut self, bridge: &mut dyn BrowserOverlayDialogBridge, viewport: (f64, f64)) { self.send_current(bridge, viewport); }

    pub fn handle_action(&mut self, dialog_id: &str, action: &str, value: Option<String>, checked: Option<bool>) {
        if self.disposed || dialog_id != self.active_id { return; }
        match action {
            "confirm" => (self.callbacks.on_confirm)(value, checked),
            "auxiliary" => { if let Some(callback) = self.callbacks.on_auxiliary.as_mut() { callback(value, checked); } }
            _ => (self.callbacks.on_cancel)(),
        }
    }

    pub fn handle_closed(&mut self, dialog_id: &str) {
        if self.disposed || dialog_id != self.active_id { return; }
        self.set_open(false);
        self.current_request = None;
        mark_app_dialog(&self.id, false);
        (self.callbacks.on_cancel)();
    }

    pub fn close(&mut self, bridge: &mut dyn BrowserOverlayDialogBridge) {
        if !self.open { return; }
        self.set_open(false);
        self.current_request = None;
        mark_app_dialog(&self.id, false);
        if self.available { bridge.close_dialog(&self.active_id); }
    }

    pub fn on_outside_pointer(&mut self, bridge: &mut dyn BrowserOverlayDialogBridge) {
        if !self.open { return; }
        let anchored = self.current_request.as_ref().and_then(|r| r.get("anchor")).is_some_and(|a| !a.is_null());
        if !anchored { return; }
        if self.available && bridge.dismiss_dialog(&self.active_id) { return; }
        (self.callbacks.on_cancel)();
    }

    pub fn dispose(&mut self, bridge: &mut dyn BrowserOverlayDialogBridge) {
        if self.disposed { return; }
        self.disposed = true;
        if self.open && self.available { bridge.close_dialog(&self.active_id); }
        self.set_open(false);
        self.current_request = None;
        mark_app_dialog(&self.id, false);
    }

    pub fn is_open(&self) -> bool { self.open }
    pub fn is_disposed(&self) -> bool { self.disposed }
}

pub fn handle_host_confirm_payload(payload: Value) {
    let open = payload.get("open").and_then(Value::as_bool).unwrap_or(false);
    let listeners = {
        let mut state = global_state().lock().unwrap();
        let request_id = payload.get("requestId").and_then(Value::as_u64);
        if !open {
            if state.host_confirm_request != request_id { return; }
            state.host_confirm_request = None;
            state.host_confirm_open = false;
        } else {
            state.host_confirm_request = request_id;
            state.host_confirm_open = true;
        }
        state.host_confirm_listeners.values().cloned().collect::<Vec<_>>()
    };
    notify_host_confirm(listeners, open);
}

pub fn reset_host_confirm() {
    let listeners = {
        let mut state = global_state().lock().unwrap();
        state.host_confirm_request = None;
        state.host_confirm_open = false;
        state.host_confirm_listeners.values().cloned().collect::<Vec<_>>()
    };
    notify_host_confirm(listeners, false);
}

pub fn resolve_browser_overlay_host_confirm(confirmed: bool) -> Option<(u64, bool)> {
    let mut state = global_state().lock().unwrap();
    let request_id = state.host_confirm_request.take()?;
    state.host_confirm_open = false;
    Some((request_id, confirmed))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bridge { opened: Vec<Value>, closed: Vec<String>, dismiss: bool }
    impl BrowserOverlayDialogBridge for Bridge {
        fn open_dialog(&mut self, request: Value) { self.opened.push(request); }
        fn close_dialog(&mut self, dialog_id: &str) { self.closed.push(dialog_id.to_string()); }
        fn dismiss_dialog(&mut self, _: &str) -> bool { self.dismiss }
    }
    struct Log(std::rc::Rc<std::cell::RefCell<Vec<String>>>);
    impl Log {
        fn push(&self, s: &str) { self.0.borrow_mut().push(s.to_string()); }
    }

    #[core::prelude::v1::test]
    fn registers_shows_closes_and_handles_actions() {
        let log = Log(std::rc::Rc::new(std::cell::RefCell::new(Vec::new())));
        let (c1, c2, c3) = (log.0.clone(), log.0.clone(), log.0.clone());
        let callbacks = OverlayDialogCallbacks {
            on_confirm: Box::new(move |v, b| c1.borrow_mut().push(format!("confirm:{v:?}:{b:?}"))),
            on_auxiliary: Some(Box::new(move |v, _| c2.borrow_mut().push(format!("aux:{v:?}")))),
            on_cancel: Box::new(move || c3.borrow_mut().push("cancel".into())),
        };
        let mut handle = BrowserOverlayDialogHandle::register("dlg", true, callbacks);
        let mut bridge = Bridge { opened: vec![], closed: vec![], dismiss: false };
        handle.show(json!({"title": "T", "anchor": {"x": 1}}), Some("gen2"), &mut bridge, (800.4, 0.0));
        assert_eq!(open_browser_overlay_dialog_count(), 1);
        assert!(browser_overlay_app_dialog_open());
        assert_eq!(bridge.opened[0]["dialogId"], "dlg:gen2");
        assert_eq!(bridge.opened[0]["viewport"]["height"], 1.0);
        handle.handle_action("dlg:gen2", "confirm", Some("v".into()), Some(true));
        handle.handle_action("dlg:gen2", "auxiliary", None, None);
        handle.handle_action("dlg:other", "cancel", None, None);
        handle.on_outside_pointer(&mut bridge);
        assert_eq!(log.0.borrow().as_slice(), &["confirm:Some(\"v\"):Some(true)", "aux:None", "cancel"]);
        bridge.dismiss = true;
        handle.on_resize(&mut bridge, (100.0, 100.0));
        assert_eq!(bridge.opened.len(), 2);
        handle.handle_closed("dlg:gen2");
        assert_eq!(open_browser_overlay_dialog_count(), 0);
        assert!(!browser_overlay_app_dialog_open());
        handle.close(&mut bridge);
        assert!(bridge.closed.is_empty());
        handle.show(json!({"title": "T"}), None, &mut bridge, (100.0, 100.0));
        handle.close(&mut bridge);
        assert_eq!(bridge.closed, vec!["dlg"]);
        handle.show(json!({"title": "T"}), None, &mut bridge, (100.0, 100.0));
        handle.dispose(&mut bridge);
        assert!(handle.is_disposed());
        assert_eq!(open_browser_overlay_dialog_count(), 0);
        assert!(can_use_browser_overlay_dialog(true));
        assert!(!can_use_browser_overlay_dialog(false));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_cb = seen.clone();
        let off = observe_browser_overlay_host_confirm(move |open| seen_cb.lock().unwrap().push(open));
        handle_host_confirm_payload(json!({"open": true, "requestId": 5}));
        assert!(browser_overlay_host_confirm_open());
        assert_eq!(seen.lock().unwrap().as_slice(), &[true]);
        handle_host_confirm_payload(json!({"open": false, "requestId": 4}));
        assert!(browser_overlay_host_confirm_open());
        assert_eq!(seen.lock().unwrap().as_slice(), &[true]);
        assert_eq!(resolve_browser_overlay_host_confirm(true), Some((5, true)));
        assert_eq!(resolve_browser_overlay_host_confirm(false), None);
        handle_host_confirm_payload(json!({"open": true, "requestId": 6}));
        off();
        assert!(!browser_overlay_host_confirm_open());
        assert_eq!(seen.lock().unwrap().as_slice(), &[true, true]);
    }
}