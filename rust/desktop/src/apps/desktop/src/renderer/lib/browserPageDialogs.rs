//! Port of `apps/desktop/src/renderer/lib/browserPageDialogs.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::browser_dialogs::BrowserPageDialog;
use crate::apps::desktop::src::shared::browser_sites::BrowserPermissionRequest;
use serde_json::{json, Map, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserPageDialogs.ts";
pub const TS_LINES: usize = 160;

pub type Translate = dyn Fn(&str, Option<&Map<String, Value>>) -> String;

fn tr(t: &Translate, key: &str, params: Option<&Map<String, Value>>) -> String { t(key, params) }

pub fn browser_approval_browser_ids(permissions: &[BrowserPermissionRequest], dialogs: &[BrowserPageDialog]) -> Vec<String> {
    let mut ids: Vec<String> = permissions.iter().map(|request| request.browser_id.clone()).collect();
    for dialog in dialogs {
        if dialog.kind != "download" && (dialog.kind == "upload" || (dialog.answerer == "user" && dialog.agent_choice.is_none())) {
            ids.push(dialog.browser_id.clone());
        }
    }
    ids
}

fn clip_utf16(text: &str, max: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= max { return text.to_string(); }
    if max == 0 { return String::new(); }
    let cut = String::from_utf16_lossy(&units[..max - 1]);
    format!("{cut}…")
}

fn file_name(path: &str) -> String {
    path.split(['\\', '/']).filter(|part| !part.is_empty()).last().unwrap_or(path).to_string()
}

fn agent_mark(dialog: &BrowserPageDialog, t: &Translate, confirm: &str, cancel: &str) -> Option<Value> {
    if let Some(choice) = &dialog.agent_choice {
        let mut params = Map::new();
        params.insert("choice".into(), json!(if choice == "accepted" { confirm } else { cancel }));
        return Some(json!({
            "label": tr(t, "browser.pageDialogs.agentChose", Some(&params)),
            "hint": tr(t, "browser.pageDialogs.agentTabHint", None),
            "chosen": true,
        }));
    }
    if dialog.kind == "upload" {
        return Some(json!({ "label": tr(t, "browser.pageDialogs.agentTab", None), "hint": tr(t, "browser.pageDialogs.agentRequestHint", None) }));
    }
    if dialog.answerer == "agent" {
        return Some(json!({ "label": tr(t, "browser.pageDialogs.agentTab", None), "hint": tr(t, "browser.pageDialogs.agentTabHint", None) }));
    }
    None
}

fn with_agent(dialog: &BrowserPageDialog, t: &Translate, mut content: Map<String, Value>) -> Value {
    let confirm = content.get("confirmLabel").and_then(Value::as_str).unwrap_or("").to_string();
    let cancel = content.get("cancelLabel").and_then(Value::as_str).unwrap_or("").to_string();
    if let Some(agent) = agent_mark(dialog, t, &confirm, &cancel) { content.insert("agent".into(), agent); }
    Value::Object(content)
}

fn param1(key: &str, value: impl Into<Value>) -> Map<String, Value> {
    let mut m = Map::new(); m.insert(key.to_string(), value.into()); m
}

pub fn browser_page_dialog_content(dialog: &BrowserPageDialog, t: &Translate) -> Value {
    let says = if !dialog.origin.is_empty() {
        tr(t, "browser.pageDialogs.says", Some(&param1("origin", dialog.origin.clone())))
    } else { tr(t, "browser.pageDialogs.pageSays", None) };
    let cancel = tr(t, "browser.pageDialogs.cancel", None);
    match dialog.kind.as_str() {
        "alert" => {
            let ok = tr(t, "browser.pageDialogs.ok", None);
            let content = json!({ "title": says, "message": dialog.message, "confirmLabel": ok, "cancelLabel": ok, "closeLabel": ok, "variant": "primary", "dismissible": false, "singleAction": true });
            with_agent(dialog, t, content.as_object().unwrap().clone())
        }
        "confirm" => {
            let ok = tr(t, "browser.pageDialogs.ok", None);
            let content = json!({ "title": says, "message": dialog.message, "confirmLabel": ok, "cancelLabel": cancel, "closeLabel": cancel, "variant": "primary", "dismissible": false });
            with_agent(dialog, t, content.as_object().unwrap().clone())
        }
        "prompt" => {
            let ok = tr(t, "browser.pageDialogs.ok", None);
            let input = json!({ "label": tr(t, "browser.pageDialogs.promptLabel", None), "value": dialog.default_value.clone().unwrap_or_default(), "singleLine": true });
            let content = json!({ "title": says, "message": dialog.message, "input": input, "confirmLabel": ok, "cancelLabel": cancel, "closeLabel": cancel, "variant": "primary", "dismissible": false });
            with_agent(dialog, t, content.as_object().unwrap().clone())
        }
        "beforeunload" => {
            let target = dialog.target.as_ref().map(|target| format!("\n{}", tr(t, "browser.pageDialogs.leaveTarget", Some(&param1("target", target.clone()))))).unwrap_or_default();
            let repeat = match dialog.repeat.as_deref() {
                Some("form") => format!("\n{}", tr(t, "browser.pageDialogs.leaveRepeatForm", None)),
                Some("action") => format!("\n{}", tr(t, "browser.pageDialogs.leaveRepeatAction", None)),
                _ => String::new(),
            };
            let message = format!("{}\n{}{}{}", dialog.origin, tr(t, "browser.beforeUnload.message", None), target, repeat);
            let content = json!({ "title": tr(t, "browser.beforeUnload.title", None), "message": message,
                "confirmLabel": tr(t, "browser.beforeUnload.leave", None), "cancelLabel": tr(t, "browser.beforeUnload.stay", None), "closeLabel": tr(t, "browser.beforeUnload.stay", None), "variant": "danger", "dismissible": false });
            with_agent(dialog, t, content.as_object().unwrap().clone())
        }
        "file" => {
            let types = match dialog.accept.as_ref().filter(|accept| !accept.is_empty()) {
                Some(accept) => tr(t, "browser.pageDialogs.fileMessage", Some(&param1("types", accept.join(", ")))),
                None => tr(t, "browser.pageDialogs.fileAny", None),
            };
            let content = json!({ "title": tr(t, "browser.pageDialogs.fileTitle", Some(&param1("origin", dialog.origin.clone()))), "message": types,
                "confirmLabel": tr(t, "browser.pageDialogs.chooseFiles", None), "cancelLabel": cancel, "closeLabel": cancel, "variant": "primary", "dismissible": false });
            with_agent(dialog, t, content.as_object().unwrap().clone())
        }
        "upload" => {
            let files = dialog.files.clone().unwrap_or_default();
            let mut params = Map::new();
            params.insert("count".into(), json!(files.len().to_string()));
            params.insert("origin".into(), json!(dialog.origin));
            let content = json!({ "title": tr(t, "browser.pageDialogs.uploadTitle", None), "message": tr(t, "browser.pageDialogs.uploadMessage", Some(&params)),
                "files": files, "confirmLabel": tr(t, "browser.pageDialogs.allowOnce", None), "cancelLabel": tr(t, "browser.pageDialogs.deny", None), "closeLabel": tr(t, "browser.pageDialogs.deny", None), "variant": "primary", "dismissible": false });
            with_agent(dialog, t, content.as_object().unwrap().clone())
        }
        "download" => {
            let path = dialog.files.as_ref().and_then(|files| files.first()).cloned().unwrap_or_default();
            let file = if dialog.message.is_empty() { file_name(&path) } else { dialog.message.clone() };
            let mut params = Map::new();
            params.insert("file".into(), json!(file));
            params.insert("path".into(), json!(path));
            json!({ "title": tr(t, "browser.pageDialogs.downloadTitle", None), "message": tr(t, "browser.pageDialogs.downloadMessage", Some(&params)),
                "confirmLabel": tr(t, "browser.pageDialogs.move", None), "cancelLabel": tr(t, "browser.pageDialogs.keep", None), "closeLabel": tr(t, "browser.pageDialogs.keep", None), "variant": "primary", "dismissible": true })
        }
        _ => Value::Null,
    }
}

pub fn active_browser_page_dialog<'a>(dialogs: &'a [BrowserPageDialog], browser_id: &str) -> Option<&'a BrowserPageDialog> {
    let own: Vec<&BrowserPageDialog> = dialogs.iter().filter(|item| item.browser_id == browser_id).collect();
    for kind in [["alert", "confirm", "prompt"].as_slice(), &["beforeunload"], &["upload"], &["file"]] {
        if let Some(found) = own.iter().find(|item| kind.contains(&item.kind.as_str())) { return Some(*found); }
    }
    own.first().copied()
}

pub fn browser_page_dialog_preempts_permission(dialogs: &[BrowserPageDialog], browser_id: &str) -> bool {
    dialogs.iter().any(|item| item.browser_id == browser_id && matches!(item.kind.as_str(), "alert" | "confirm" | "prompt"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportRect { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }

pub trait PageDialogBridge: Send {
    fn get_page_dialogs(&self) -> Result<Vec<BrowserPageDialog>, String>;
    fn answer_page_dialog(&self, dialog_id: &str, accept: bool, text: Option<&str>) -> Result<bool, String>;
    fn open_dialog(&self, request: Value);
    fn close_dialog(&self, id: &str);
    fn on_page_dialogs(&self, callback: Box<dyn Fn(Vec<BrowserPageDialog>) + Send>) -> Box<dyn Fn() + Send>;
    fn on_overlay_closed(&self, _callback: Box<dyn Fn() + Send>) -> Box<dyn Fn() + Send> {
        Box::new(|| {})
    }
    fn on_dialog_closed(&self, _callback: Box<dyn Fn(&str, &str) + Send>) -> Box<dyn Fn() + Send> {
        Box::new(|| {})
    }
    fn on_dialog_action(&self, _callback: Box<dyn Fn(&str, &str, Option<&str>) + Send>) -> Box<dyn Fn() + Send> {
        Box::new(|| {})
    }
}

pub struct DesktopPageDialogBridge {
    open_requests: std::sync::Mutex<std::collections::BTreeMap<String, Value>>,
    listeners: std::sync::Arc<std::sync::Mutex<Vec<(u64, Box<dyn Fn(Vec<BrowserPageDialog>) + Send>)>>>,
    next_id: std::sync::atomic::AtomicU64,
}

impl Default for DesktopPageDialogBridge {
    fn default() -> Self {
        Self {
            open_requests: std::sync::Mutex::new(std::collections::BTreeMap::new()),
            listeners: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            next_id: std::sync::atomic::AtomicU64::new(1),
        }
    }
}

impl PageDialogBridge for DesktopPageDialogBridge {
    fn get_page_dialogs(&self) -> Result<Vec<BrowserPageDialog>, String> {
        Ok(browser_page_dialogs())
    }

    fn answer_page_dialog(&self, dialog_id: &str, _accept: bool, _text: Option<&str>) -> Result<bool, String> {
        let mut list = page_dialogs_slot().lock().unwrap();
        let before = list.len();
        list.retain(|d| d.dialog_id != dialog_id);
        let answered = list.len() != before;
        let snapshot = list.clone();
        drop(list);
        if answered {
            if let Ok(cbs) = self.listeners.lock() {
                for (_, cb) in cbs.iter() {
                    cb(snapshot.clone());
                }
            }
        }
        Ok(answered)
    }

    fn open_dialog(&self, request: Value) {
        if let Some(id) = request.get("id").and_then(Value::as_str) {
            if let Ok(mut map) = self.open_requests.lock() {
                map.insert(id.to_string(), request);
            }
        }
    }

    fn close_dialog(&self, id: &str) {
        if let Ok(mut map) = self.open_requests.lock() {
            map.remove(id);
        }
    }

    fn on_page_dialogs(&self, callback: Box<dyn Fn(Vec<BrowserPageDialog>) + Send>) -> Box<dyn Fn() + Send> {
        let id = self.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut list) = self.listeners.lock() {
            list.push((id, callback));
        }
        let listeners = self.listeners.clone();
        Box::new(move || {
            if let Ok(mut list) = listeners.lock() {
                list.retain(|(existing, _)| *existing != id);
            }
        })
    }
}

fn page_dialog_bridge_slot() -> &'static std::sync::Mutex<Option<Box<dyn PageDialogBridge>>> {
    static BRIDGE: std::sync::OnceLock<std::sync::Mutex<Option<Box<dyn PageDialogBridge>>>> =
        std::sync::OnceLock::new();
    BRIDGE.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn set_browser_page_dialogs_bridge(bridge: Option<Box<dyn PageDialogBridge>>) {
    *page_dialog_bridge_slot().lock().unwrap() = bridge;
}

fn page_dialogs_slot() -> &'static std::sync::Mutex<Vec<BrowserPageDialog>> {
    static DIALOGS: std::sync::OnceLock<std::sync::Mutex<Vec<BrowserPageDialog>>> = std::sync::OnceLock::new();
    DIALOGS.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

pub fn browser_page_dialogs() -> Vec<BrowserPageDialog> {
    page_dialogs_slot().lock().unwrap().clone()
}

pub fn set_browser_page_dialogs(dialogs: Vec<BrowserPageDialog>) {
    *page_dialogs_slot().lock().unwrap() = dialogs;
}

pub fn observe_browser_page_dialogs() -> Box<dyn Fn()> {
    let bridge_present = page_dialog_bridge_slot().lock().unwrap().is_some();
    if !bridge_present {
        return Box::new(|| {});
    }
    let revision = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
    let rev_cb = revision.clone();
    let off = {
        let guard = page_dialog_bridge_slot().lock().unwrap();
        guard.as_ref().unwrap().on_page_dialogs(Box::new(move |dialogs| {
            rev_cb.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            set_browser_page_dialogs(dialogs);
        }))
    };
    let initial = page_dialog_bridge_slot().lock().unwrap().as_ref().unwrap().get_page_dialogs();
    if revision.load(std::sync::atomic::Ordering::SeqCst) == 0 {
        if let Ok(dialogs) = initial {
            set_browser_page_dialogs(dialogs);
        }
    }
    Box::new(move || {
        off();
        set_browser_page_dialogs(Vec::new());
    })
}

pub struct BrowserPageDialogController {
    browser_id: String,
    open_id: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    disposed: bool,
    off_dialog: Option<Box<dyn Fn() + Send>>,
    off_action: Option<Box<dyn Fn() + Send>>,
}

impl BrowserPageDialogController {
    pub fn new(browser_id: &str) -> Self {
        Self {
            browser_id: browser_id.to_string(),
            open_id: std::sync::Arc::new(std::sync::Mutex::new(None)),
            disposed: false,
            off_dialog: None,
            off_action: None,
        }
    }

    pub fn open_id(&self) -> Option<String> {
        self.open_id.lock().unwrap().clone()
    }

    fn set_open_id(&self, next: Option<String>) {
        *self.open_id.lock().unwrap() = next;
    }

    pub fn sync(
        &mut self,
        visible: bool,
        app_has_focus: bool,
        viewport: Option<ViewportRect>,
        t: &Translate,
    ) {
        if self.disposed {
            return;
        }
        let dialogs = browser_page_dialogs();
        let bridge_guard = page_dialog_bridge_slot().lock().unwrap();
        let Some(bridge) = bridge_guard.as_ref() else {
            self.set_open_id(None);
            return;
        };
        let dialog = active_browser_page_dialog(&dialogs, &self.browser_id).cloned();
        let blocked = !browser_page_dialog_preempts_permission(&dialogs, &self.browser_id)
            && crate::apps::desktop::src::renderer::lib::browserPermissions::browser_permission_requests()
                .iter()
                .any(|item| item.browser_id == self.browser_id);
        let show = dialog.is_some()
            && !blocked
            && !crate::apps::desktop::src::renderer::lib::browserOverlayDialog::browser_overlay_app_dialog_open()
            && visible
            && viewport.is_some_and(|rect| rect.width > 0.0 && rect.height > 0.0);
        if !show {
            let current = self.open_id();
            if let Some(open_id) = &current {
                bridge.close_dialog(open_id);
            }
            self.set_open_id(None);
            return;
        }
        let (Some(dialog), Some(rect)) = (dialog, viewport) else { return; };
        let current = self.open_id();
        if let Some(open_id) = &current {
            if open_id != &dialog.dialog_id {
                bridge.close_dialog(open_id);
            }
        }
        self.set_open_id(Some(dialog.dialog_id.clone()));
        let content = browser_page_dialog_content(&dialog, t);
        let preserve_focus = dialog.answerer == "agent" || app_has_focus;
        let request = build_page_dialog_overlay_request(&dialog, &content, preserve_focus, rect);
        bridge.open_dialog(request);
    }

    pub fn mount(&mut self) {
        let Some(bridge) = page_dialog_bridge_slot().lock().unwrap().take() else {
            return;
        };
        let open_id = self.open_id.clone();
        self.off_dialog = Some(bridge.on_dialog_closed(Box::new(move |dialog_id, reason| {
            let matched = {
                let mut current = open_id.lock().unwrap();
                if current.as_deref() == Some(dialog_id) {
                    *current = None;
                    true
                } else {
                    false
                }
            };
            if !matched {
                return;
            }
            if reason == "replaced" || reason == "window-blur" {
                return;
            }
            let kind = browser_page_dialogs()
                .into_iter()
                .find(|dialog| dialog.dialog_id == dialog_id)
                .map(|dialog| dialog.kind)
                .unwrap_or_default();
            if dialog_answer_on_overlay_dismiss(Some(kind.as_str()), reason) {
                if let Some(guard) = page_dialog_bridge_slot().lock().unwrap().as_ref() {
                    let _ = guard.answer_page_dialog(dialog_id, false, None);
                }
            }
        })));
        *page_dialog_bridge_slot().lock().unwrap() = Some(bridge);
        let open_id_action = self.open_id.clone();
        let guard = page_dialog_bridge_slot().lock().unwrap();
        let bridge = guard.as_ref().unwrap();
        self.off_action = Some(bridge.on_dialog_action(Box::new(move |dialog_id, action, value| {
            if open_id_action.lock().unwrap().as_deref() != Some(dialog_id) {
                return;
            }
            let accept = action == "confirm";
            let prompt = browser_page_dialogs()
                .iter()
                .find(|dialog| dialog.dialog_id == dialog_id)
                .map(|dialog| dialog.kind == "prompt")
                .unwrap_or(false);
            let text = if prompt && accept { value } else { None };
            if let Some(guard) = page_dialog_bridge_slot().lock().unwrap().as_ref() {
                let _ = guard.answer_page_dialog(dialog_id, accept, text);
            }
        })));
    }

    pub fn unmount(&mut self) {
        self.disposed = true;
        self.off_dialog = None;
        let current = self.open_id();
        if let Some(open_id) = &current {
            if let Some(bridge) = page_dialog_bridge_slot().lock().unwrap().as_ref() {
                bridge.close_dialog(open_id);
            }
        }
        self.set_open_id(None);
        self.off_action = None;
    }
}

impl Drop for BrowserPageDialogController {
    fn drop(&mut self) {
        if !self.disposed {
            self.unmount();
        }
    }
}

pub fn dialog_clip_title(title: &str) -> String { clip_utf16(title, 256) }
pub fn dialog_clip_message(message: &str) -> String { clip_utf16(message, 4096) }

fn clip(text: &str, max: usize) -> String {
    clip_utf16(text, max)
}

fn bridge() -> bool {
    page_dialog_bridge_slot().lock().unwrap().is_some()
}

pub fn answer(dialog_id: &str, accept: bool, text: Option<&str>) -> Result<bool, String> {
    let guard = page_dialog_bridge_slot().lock().unwrap();
    let Some(b) = guard.as_ref() else {
        return Ok(false);
    };
    b.answer_page_dialog(dialog_id, accept, text)
}

pub fn use_browser_page_dialog(browser_id: &str) -> BrowserPageDialogController {
    BrowserPageDialogController::new(browser_id)
}

pub fn build_page_dialog_overlay_request(dialog: &BrowserPageDialog, content: &Value, preserve_focus: bool, viewport: ViewportRect) -> Value {
    let mut out = content.as_object().cloned().unwrap_or_default();
    out.insert("dialogId".into(), json!(dialog.dialog_id));
    out.insert("title".into(), json!(clip_utf16(content.get("title").and_then(Value::as_str).unwrap_or(""), 256)));
    out.insert("message".into(), json!(clip_utf16(content.get("message").and_then(Value::as_str).unwrap_or(""), 4096)));
    out.insert("preserveFocus".into(), json!(preserve_focus));
    out.insert("boundary".into(), json!({ "x": viewport.x.round() as i64, "y": viewport.y.round() as i64, "width": viewport.width.round() as i64, "height": viewport.height.round() as i64 }));
    Value::Object(out)
}

pub fn should_show_page_dialog(bridge_available: bool, has_dialog: bool, preempts_permission: bool, permission_pending: bool, app_dialog_open: bool, visible: bool, viewport: Option<ViewportRect>) -> bool {
    bridge_available && has_dialog && !(!preempts_permission && permission_pending) && !app_dialog_open && visible && viewport.is_some_and(|r| r.width > 0.0 && r.height > 0.0)
}

pub fn dialog_answer_on_overlay_dismiss(kind: Option<&str>, reason: &str) -> bool {
    (reason == "dismiss" || reason == "escape") && kind == Some("download")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog(kind: &str) -> BrowserPageDialog {
        BrowserPageDialog { dialog_id: "d1".into(), browser_id: "b1".into(), kind: kind.into(), origin: "https://a.test".into(), message: "hello".into(), default_value: Some("v".into()), answerer: "user".into(), accept: Some(vec!["image/png".into()]), multiple: None, files: Some(vec!["/tmp/a.txt".into()]), target: Some("/next".into()), repeat: Some("form".into()), agent_choice: None }
    }

    #[core::prelude::v1::test]
    fn builds_dialog_contents_and_selects_active() {
        let t = |key: &str, params: Option<&Map<String, Value>>| match params {
            Some(p) => format!("{key}:{}", p.values().map(|v| v.to_string().trim_matches('"').to_string()).collect::<Vec<_>>().join(",")),
            None => key.to_string(),
        };
        let alert = browser_page_dialog_content(&dialog("alert"), &t);
        assert_eq!(alert["title"], "browser.pageDialogs.says:https://a.test");
        assert_eq!(alert["singleAction"], true);
        let prompt = browser_page_dialog_content(&dialog("prompt"), &t);
        assert_eq!(prompt["input"]["value"], "v");
        let unload = browser_page_dialog_content(&dialog("beforeunload"), &t);
        assert_eq!(unload["variant"], "danger");
        assert!(unload["message"].as_str().unwrap().contains("leaveRepeatForm"));
        let download = browser_page_dialog_content(&dialog("download"), &t);
        assert_eq!(download["dismissible"], true);
        let upload = browser_page_dialog_content(&dialog("upload"), &t);
        assert_eq!(upload["agent"]["hint"], "browser.pageDialogs.agentRequestHint");
        let mut agent_choice = dialog("confirm"); agent_choice.agent_choice = Some("accepted".into());
        let chosen = browser_page_dialog_content(&agent_choice, &t);
        assert_eq!(chosen["agent"]["chosen"], true);
        let mut a = dialog("alert"); a.dialog_id = "a".into();
        let mut d = dialog("download"); d.dialog_id = "dl".into();
        let dialogs = vec![d, a.clone()];
        assert_eq!(active_browser_page_dialog(&dialogs, "b1").unwrap().dialog_id, "a");
        assert!(browser_page_dialog_preempts_permission(&dialogs, "b1"));
        assert!(!browser_page_dialog_preempts_permission(&dialogs[..1], "b1"));
        assert!(dialog_answer_on_overlay_dismiss(Some("download"), "escape"));
        assert!(!dialog_answer_on_overlay_dismiss(Some("alert"), "escape"));
        assert_eq!(clip_utf16("abcdef", 4), "abc…");
        let request = build_page_dialog_overlay_request(&a, &alert, true, ViewportRect { x: 1.6, y: 2.2, width: 10.0, height: 20.0 });
        assert_eq!(request["boundary"]["x"], 2);
        assert!(should_show_page_dialog(true, true, false, false, false, true, Some(ViewportRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 })));
        assert!(!should_show_page_dialog(true, true, false, true, false, true, Some(ViewportRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 })));
        let permission = BrowserPermissionRequest { request_id: "r".into(), browser_id: "b1".into(), origin: "https://a.test".into(), permissions: vec![] };
        assert_eq!(browser_approval_browser_ids(&[permission], &dialogs), vec!["b1", "b1"]);
    }
}

#[cfg(test)]
mod controller_tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct MockState {
        dialogs: Vec<BrowserPageDialog>,
        opened: Vec<Value>,
        closed: Vec<String>,
        answers: Vec<(String, bool, Option<String>)>,
        on_dialogs: Option<Box<dyn Fn(Vec<BrowserPageDialog>) + Send>>,
        on_closed: Option<Box<dyn Fn(&str, &str) + Send>>,
        on_action: Option<Box<dyn Fn(&str, &str, Option<&str>) + Send>>,
    }

    struct MockBridge {
        state: Arc<Mutex<MockState>>,
    }

    impl PageDialogBridge for MockBridge {
        fn get_page_dialogs(&self) -> Result<Vec<BrowserPageDialog>, String> {
            Ok(self.state.lock().unwrap().dialogs.clone())
        }
        fn answer_page_dialog(&self, dialog_id: &str, accept: bool, text: Option<&str>) -> Result<bool, String> {
            self.state
                .lock()
                .unwrap()
                .answers
                .push((dialog_id.to_string(), accept, text.map(str::to_string)));
            Ok(true)
        }
        fn open_dialog(&self, request: Value) {
            self.state.lock().unwrap().opened.push(request);
        }
        fn close_dialog(&self, id: &str) {
            self.state.lock().unwrap().closed.push(id.to_string());
        }
        fn on_page_dialogs(&self, callback: Box<dyn Fn(Vec<BrowserPageDialog>) + Send>) -> Box<dyn Fn() + Send> {
            self.state.lock().unwrap().on_dialogs = Some(callback);
            Box::new(|| {})
        }
        fn on_dialog_closed(&self, callback: Box<dyn Fn(&str, &str) + Send>) -> Box<dyn Fn() + Send> {
            self.state.lock().unwrap().on_closed = Some(callback);
            Box::new(|| {})
        }
        fn on_dialog_action(&self, callback: Box<dyn Fn(&str, &str, Option<&str>) + Send>) -> Box<dyn Fn() + Send> {
            self.state.lock().unwrap().on_action = Some(callback);
            Box::new(|| {})
        }
    }

    fn dialog(kind: &str, id: &str, browser_id: &str) -> BrowserPageDialog {
        BrowserPageDialog {
            dialog_id: id.into(),
            browser_id: browser_id.into(),
            kind: kind.into(),
            origin: "https://a.test".into(),
            message: "hello".into(),
            default_value: None,
            answerer: "user".into(),
            accept: None,
            multiple: None,
            files: None,
            target: None,
            repeat: None,
            agent_choice: None,
        }
    }

    fn translate(key: &str, _params: Option<&Map<String, Value>>) -> String {
        key.to_string()
    }

    #[core::prelude::v1::test]
    fn observes_dialogs_and_controls_overlay_requests() {
        let state = Arc::new(Mutex::new(MockState {
            dialogs: vec![dialog("alert", "d1", "page-b1")],
            opened: Vec::new(),
            closed: Vec::new(),
            answers: Vec::new(),
            on_dialogs: None,
            on_closed: None,
            on_action: None,
        }));
        set_browser_page_dialogs_bridge(Some(Box::new(MockBridge { state: state.clone() })));
        let dispose = observe_browser_page_dialogs();
        assert_eq!(browser_page_dialogs().len(), 1);
        {
            let cb = state.lock().unwrap().on_dialogs.take().unwrap();
            cb(vec![dialog("prompt", "d2", "page-b1"), dialog("alert", "d1", "other")]);
            state.lock().unwrap().on_dialogs = Some(cb);
        }
        assert_eq!(browser_page_dialogs()[0].dialog_id, "d2");

        let mut controller = BrowserPageDialogController::new("page-b1");
        controller.mount();
        let viewport = ViewportRect { x: 1.0, y: 2.0, width: 100.0, height: 50.0 };
        controller.sync(true, true, Some(viewport), &translate);
        assert_eq!(controller.open_id().as_deref(), Some("d2"));
        {
            let guard = state.lock().unwrap();
            assert_eq!(guard.opened.len(), 1);
            assert_eq!(guard.opened[0]["dialogId"], "d2");
            assert_eq!(guard.opened[0]["preserveFocus"], true);
            assert_eq!(guard.opened[0]["boundary"]["width"], 100);
        }
        {
            let cb = state.lock().unwrap().on_action.take().unwrap();
            cb("d2", "confirm", Some("yes"));
            state.lock().unwrap().on_action = Some(cb);
        }
        assert_eq!(
            state.lock().unwrap().answers,
            vec![("d2".to_string(), true, Some("yes".to_string()))]
        );
        controller.sync(false, true, Some(viewport), &translate);
        assert_eq!(controller.open_id().as_deref(), None);
        assert_eq!(state.lock().unwrap().closed, vec!["d2".to_string()]);

        controller.sync(true, true, Some(viewport), &translate);
        assert_eq!(controller.open_id().as_deref(), Some("d2"));
        {
            let cb = state.lock().unwrap().on_closed.take().unwrap();
            cb("d2", "dismiss");
            state.lock().unwrap().on_closed = Some(cb);
        }
        controller.unmount();
        dispose();
        set_browser_page_dialogs_bridge(None);
        assert!(browser_page_dialogs().is_empty());
    }
}
