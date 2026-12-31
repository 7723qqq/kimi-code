//! Port of `apps/desktop/src/renderer/lib/browserPermissions.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::browser_sites::{BrowserPermissionDecision, BrowserPermissionRequest, BrowserSitePermission};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use crate::apps::desktop::src::renderer::lib::browserOverlayDialog::{
    adjust_open_browser_overlay_dialog_count as shared_adjust_open_dialog_count,
    open_browser_overlay_dialog_count as shared_open_dialog_count,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserPermissions.ts";
pub const TS_LINES: usize = 83;

pub struct PermissionsBridge {
    pub get_requests: Box<dyn Fn() -> Result<Vec<BrowserPermissionRequest>, String> + Send>,
    pub resolve_request: Box<dyn Fn(&str, BrowserPermissionDecision) -> Result<bool, String> + Send>,
    pub on_requests: Box<dyn Fn(Box<dyn Fn(Vec<BrowserPermissionRequest>) + Send>) -> Box<dyn Fn()> + Send>,
    pub open_dialog: Box<dyn Fn(Value) + Send>,
    pub close_dialog: Box<dyn Fn(&str) + Send>,
    pub on_overlay_closed: Box<dyn Fn(Box<dyn Fn() + Send>) -> Box<dyn Fn()> + Send>,
    pub on_dialog_closed: Box<dyn Fn(Box<dyn Fn(&str, &str) + Send>) -> Box<dyn Fn()> + Send>,
    pub on_dialog_action: Box<dyn Fn(Box<dyn Fn(&str, &str) + Send>) -> Box<dyn Fn()> + Send>,
}

fn bridge_slot() -> &'static Mutex<Option<PermissionsBridge>> {
    static BRIDGE: OnceLock<Mutex<Option<PermissionsBridge>>> = OnceLock::new();
    BRIDGE.get_or_init(|| Mutex::new(None))
}

pub fn set_browser_permissions_bridge(bridge: Option<PermissionsBridge>) {
    *bridge_slot().lock().unwrap() = bridge;
}

fn requests_slot() -> &'static Mutex<Vec<BrowserPermissionRequest>> {
    static REQUESTS: OnceLock<Mutex<Vec<BrowserPermissionRequest>>> = OnceLock::new();
    REQUESTS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn browser_permission_requests() -> Vec<BrowserPermissionRequest> {
    requests_slot().lock().unwrap().clone()
}

pub fn set_browser_permission_requests(requests: Vec<BrowserPermissionRequest>) {
    *requests_slot().lock().unwrap() = requests;
}

pub fn open_browser_overlay_dialog_count() -> i64 { shared_open_dialog_count() }
pub fn adjust_open_browser_overlay_dialog_count(delta: i64) { shared_adjust_open_dialog_count(delta); }

pub fn observe_browser_permissions() -> Box<dyn Fn()> {
    let Some(bridge) = bridge_slot().lock().unwrap().take() else {
        return Box::new(|| {});
    };
    let revision = Arc::new(AtomicI64::new(0));
    let rev_cb = revision.clone();
    let off = (bridge.on_requests)(Box::new(move |requests| {
        rev_cb.fetch_add(1, Ordering::SeqCst);
        set_browser_permission_requests(requests);
    }));
    // Put the bridge back for other users of the bridge after the one-shot observation.
    let get_result = (bridge.get_requests)();
    if revision.load(Ordering::SeqCst) == 0 {
        if let Ok(requests) = get_result {
            set_browser_permission_requests(requests);
        }
    }
    *bridge_slot().lock().unwrap() = Some(bridge);
    Box::new(move || {
        off();
        set_browser_permission_requests(Vec::new());
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayRect { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }

fn bridge(available: bool) -> bool {
    available
}

pub fn use_browser_permission_dialog(browser_id: &str) -> PermissionDialogController {
    PermissionDialogController::new(browser_id)
}

pub struct PermissionDialogController {
    browser_id: String,
    open_id: Arc<Mutex<Option<String>>>,
    disposed: bool,
    off_menu: Option<Box<dyn Fn()>>,
    off_dialog: Option<Box<dyn Fn()>>,
    off_action: Option<Box<dyn Fn()>>,
}

impl PermissionDialogController {
    pub fn new(browser_id: &str) -> Self {
        Self { browser_id: browser_id.to_string(), open_id: Arc::new(Mutex::new(None)), disposed: false, off_menu: None, off_dialog: None, off_action: None }
    }

    pub fn open_id(&self) -> Option<String> {
        self.open_id.lock().unwrap().clone()
    }

    fn set_open_id(&mut self, next: Option<String>) {
        let prev_none = self.open_id.lock().unwrap().is_none();
        if prev_none != next.is_none() {
            adjust_open_browser_overlay_dialog_count(if next.is_none() { -1 } else { 1 });
        }
        *self.open_id.lock().unwrap() = next;
    }

    pub fn sync(&mut self, visible: bool, preempted: bool, app_dialog_open: bool, app_has_focus: bool,
        viewport: Option<OverlayRect>, locale: &str,
        translate: &dyn Fn(&str, Option<&serde_json::Map<String, Value>>) -> String)
    {
        if self.disposed { return; }
        let mut guard = bridge_slot().lock().unwrap();
        let bridge = guard.as_mut();
        let request = requests_slot().lock().unwrap().iter().find(|item| item.browser_id == self.browser_id).cloned();
        let rect = viewport.filter(|rect| rect.width > 0.0 && rect.height > 0.0);
        let show = bridge.is_some() && request.is_some() && !preempted && !app_dialog_open && visible && rect.is_some();
        if !show {
            let current = self.open_id();
            if let Some(open_id) = &current {
                if let Some(bridge) = bridge { (bridge.close_dialog)(open_id); }
            }
            self.set_open_id(None);
            return;
        }
        let Some(request) = request else { return; };
        let Some(rect) = rect else { return; };
        let Some(bridge) = bridge else { return; };
        let current = self.open_id();
        if let Some(open_id) = &current {
            if open_id != &request.request_id { (bridge.close_dialog)(open_id); }
        }
        self.set_open_id(Some(request.request_id.clone()));
        let separator = if locale.starts_with("zh") { "、" } else { ", " };
        let permissions = request.permissions.iter().map(|permission| translate(&format!("browser.sites.permissions.{}", permission.as_str()), None)).collect::<Vec<_>>().join(separator);
        let params = json!({ "origin": request.origin, "permissions": permissions });
        let message = translate("browser.sites.permissionRequest", params.as_object());
        let payload = json!({
            "dialogId": request.request_id,
            "title": translate("browser.sites.permissionTitle", None),
            "message": message,
            "confirmLabel": translate("browser.sites.allowOnce", None),
            "cancelLabel": translate("browser.sites.block", None),
            "closeLabel": translate("browser.sites.block", None),
            "auxiliary": { "label": translate("browser.sites.allowAlways", None) },
            "variant": "primary",
            "preserveFocus": app_has_focus,
            "dismissible": false,
            "boundary": { "x": rect.x.round() as i64, "y": rect.y.round() as i64, "width": rect.width.round() as i64, "height": rect.height.round() as i64 },
        });
        (bridge.open_dialog)(payload);
    }

    pub fn mount(&mut self) {
        let mut guard = bridge_slot().lock().unwrap();
        let Some(bridge) = guard.as_mut() else { return; };
        let open_for_close = self.open_id.clone();
        self.off_menu = Some((bridge.on_overlay_closed)(Box::new(move || {
            let _ = &open_for_close;
        })));
        let open_for_dialog = self.open_id.clone();
        self.off_dialog = Some((bridge.on_dialog_closed)(Box::new(move |dialog_id, reason| {
            let mut current = open_for_dialog.lock().unwrap();
            if current.as_deref() == Some(dialog_id) {
                *current = None;
                if reason == "replaced" || reason == "window-blur" { return; }
            }
        })));
        let open_for_action = self.open_id.clone();
        self.off_action = Some((bridge.on_dialog_action)(Box::new(move |dialog_id, action| {
            if open_for_action.lock().unwrap().as_deref() != Some(dialog_id) { return; }
            let decision = match action { "confirm" => BrowserPermissionDecision::AllowOnce, "auxiliary" => BrowserPermissionDecision::AllowAlways, _ => BrowserPermissionDecision::Block };
            if let Some(bridge) = bridge_slot().lock().unwrap().as_ref() { let _ = (bridge.resolve_request)(dialog_id, decision); }
        })));
    }

    pub fn unmount(&mut self) {
        self.disposed = true;
        self.off_menu = None;
        self.off_dialog = None;
        let current = self.open_id();
        if let Some(open_id) = &current {
            if let Some(bridge) = bridge_slot().lock().unwrap().as_ref() { (bridge.close_dialog)(open_id); }
        }
        self.set_open_id(None);
        self.off_action = None;
    }
}

impl Drop for PermissionDialogController {
    fn drop(&mut self) {
        if !self.disposed { self.unmount(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn observes_requests_and_formats_dialog() {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let opened = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(Mutex::new(Vec::new()));
        let reqs = requests.clone();
        let ops = opened.clone();
        let cls = closed.clone();
        let callback_slot: Arc<Mutex<Option<Box<dyn Fn(Vec<BrowserPermissionRequest>) + Send>>>> = Arc::new(Mutex::new(None));
        let cb = callback_slot.clone();
        set_browser_permissions_bridge(Some(PermissionsBridge {
            get_requests: Box::new(move || Ok(reqs.lock().unwrap().clone())),
            resolve_request: Box::new(|_, _| Ok(true)),
            on_requests: Box::new(move |handler| { *cb.lock().unwrap() = Some(handler); Box::new(|| {}) }),
            open_dialog: Box::new(move |value| ops.lock().unwrap().push(value)),
            close_dialog: Box::new(move |id| cls.lock().unwrap().push(id.to_string())),
            on_overlay_closed: Box::new(|_| Box::new(|| {})),
            on_dialog_closed: Box::new(|_| Box::new(|| {})),
            on_dialog_action: Box::new(|_| Box::new(|| {})),
        }));
        let dispose = observe_browser_permissions();
        let request = BrowserPermissionRequest { request_id: "r1".into(), browser_id: "b1".into(), origin: "https://a.test".into(), permissions: vec![BrowserSitePermission::Camera, BrowserSitePermission::Microphone] };
        requests.lock().unwrap().push(request);
        callback_slot.lock().unwrap().as_ref().unwrap()(requests.lock().unwrap().clone());
        let mut controller = PermissionDialogController::new("b1");
        controller.sync(true, false, false, true, Some(OverlayRect { x: 1.2, y: 2.6, width: 100.4, height: 50.0 }), "zh-CN", &|key, _| key.to_string());
        assert_eq!(open_browser_overlay_dialog_count(), 1);
        let payload = opened.lock().unwrap()[0].clone();
        assert_eq!(payload["dialogId"], "r1");
        assert_eq!(payload["message"], "browser.sites.permissionRequest");
        assert_eq!(payload["boundary"]["y"], 3);
        controller.sync(false, false, false, true, Some(OverlayRect { x: 0.0, y: 0.0, width: 10.0, height: 10.0 }), "en", &|key, _| key.to_string());
        assert_eq!(open_browser_overlay_dialog_count(), 0);
        assert_eq!(*closed.lock().unwrap(), vec!["r1".to_string()]);
        dispose();
        set_browser_permissions_bridge(None);
    }
}