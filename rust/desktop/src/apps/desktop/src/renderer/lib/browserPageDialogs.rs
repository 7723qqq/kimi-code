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

pub trait PageDialogBridge {
    fn get_page_dialogs(&self) -> Result<Vec<BrowserPageDialog>, String>;
    fn answer_page_dialog(&self, dialog_id: &str, accept: bool, text: Option<&str>) -> Result<bool, String>;
    fn open_dialog(&self, request: Value);
    fn close_dialog(&self, id: &str);
    fn on_page_dialogs(&self, callback: Box<dyn Fn(Vec<BrowserPageDialog>) + Send>) -> Box<dyn Fn() + Send>;
}

pub fn dialog_clip_title(title: &str) -> String { clip_utf16(title, 256) }
pub fn dialog_clip_message(message: &str) -> String { clip_utf16(message, 4096) }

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