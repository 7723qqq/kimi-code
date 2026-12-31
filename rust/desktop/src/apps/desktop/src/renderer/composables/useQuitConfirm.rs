//! Port of `apps/desktop/src/renderer/composables/useQuitConfirm.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::quit_confirm::{
    update_restart_content, update_restart_message, QuitBlockReason, QuitConfirmDetails,
    QuitConfirmPurpose, UpdateRestartMessageCopy,
};
use serde_json::{json, Map, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useQuitConfirm.ts";
pub const TS_LINES: usize = 175;

pub type QuitTranslator = dyn Fn(&str, Option<&Map<String, Value>>) -> String;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitConfirmChoice { Quit, Cancel, Unavailable }

impl QuitConfirmChoice {
    pub fn as_str(self) -> &'static str { match self { Self::Quit => "quit", Self::Cancel => "cancel", Self::Unavailable => "unavailable" } }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfirmCheckbox { pub label: String, pub checked: bool }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfirmOptions {
    pub title: String,
    pub message: Option<String>,
    pub blocks: Option<Vec<Value>>,
    pub confirm_label: String,
    pub cancel_label: String,
    pub variant: String,
    pub initial_focus: String,
    pub checkbox: Option<ConfirmCheckbox>,
}

impl ConfirmOptions {
    pub fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("title".into(), json!(self.title));
        if let Some(message) = &self.message { map.insert("message".into(), json!(message)); }
        if let Some(blocks) = &self.blocks { map.insert("blocks".into(), json!(blocks)); }
        map.insert("confirmLabel".into(), json!(self.confirm_label));
        map.insert("cancelLabel".into(), json!(self.cancel_label));
        map.insert("variant".into(), json!(self.variant));
        map.insert("initialFocus".into(), json!(self.initial_focus));
        if let Some(checkbox) = &self.checkbox { map.insert("checkbox".into(), json!({ "label": checkbox.label, "checked": checkbox.checked })); }
        Value::Object(map)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConfirmCheckboxResult { pub confirmed: bool, pub checked: bool }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuitConfirmDetailsCompat { pub purpose: QuitConfirmPurpose, pub session_titles: Vec<String> }
impl From<&QuitConfirmDetails> for QuitConfirmDetailsCompat {
    fn from(value: &QuitConfirmDetails) -> Self { Self { purpose: value.purpose, session_titles: value.session_titles.clone() } }
}

pub trait QuitConfirmHost {
    fn confirm(&mut self, options: ConfirmOptions) -> bool;
    fn confirm_with_checkbox(&mut self, options: ConfirmOptions) -> ConfirmCheckboxResult;
    fn cancel_current(&mut self);
    fn is_busy(&self) -> bool;
    fn is_blocking_overlay_open(&self) -> bool;
    fn respond(&mut self, choice: QuitConfirmChoice, request_id: u64, continue_sessions: bool);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopQuitConfirmHost {
    pub busy: bool,
    pub blocking_overlay_open: bool,
    pub default_confirm: bool,
    pub default_checkbox_checked: bool,
    pub cancelled: bool,
    pub last_response: Option<(QuitConfirmChoice, u64, bool)>,
}

impl QuitConfirmHost for DesktopQuitConfirmHost {
    fn confirm(&mut self, _options: ConfirmOptions) -> bool { self.default_confirm }
    fn confirm_with_checkbox(&mut self, _options: ConfirmOptions) -> ConfirmCheckboxResult {
        ConfirmCheckboxResult { confirmed: self.default_confirm, checked: self.default_checkbox_checked }
    }
    fn cancel_current(&mut self) { self.cancelled = true; }
    fn is_busy(&self) -> bool { self.busy }
    fn is_blocking_overlay_open(&self) -> bool { self.blocking_overlay_open }
    fn respond(&mut self, choice: QuitConfirmChoice, request_id: u64, continue_sessions: bool) {
        self.last_response = Some((choice, request_id, continue_sessions));
    }
}

fn bridge(available: bool) -> bool {
    available
}

pub fn create_quit_confirm_handler() -> QuitConfirmHandler {
    QuitConfirmHandler::new()
}

pub fn use_quit_confirm() -> QuitConfirmHandler {
    create_quit_confirm_handler()
}

pub fn quit_confirm_message_key(reasons: &[QuitBlockReason]) -> &'static str {
    let busy = reasons.contains(&QuitBlockReason::Busy);
    let remote_control = reasons.contains(&QuitBlockReason::RemoteControl);
    if busy && remote_control { "app.quitConfirmMessageBusyAndRemoteControl" }
    else if remote_control { "app.quitConfirmMessageRemoteControl" }
    else { "app.quitConfirmMessage" }
}

thread_local! { static MORE_TRANSLATOR: std::cell::RefCell<Option<*const QuitTranslator>> = const { std::cell::RefCell::new(None) }; }

fn restart_copy(t: &QuitTranslator) -> UpdateRestartMessageCopy {
    fn more_copy(t: &QuitTranslator, count: usize) -> String {
        let mut params = Map::new();
        params.insert("count".into(), json!(count));
        t("app.updateRestartMoreSessions", Some(&params))
    }
    fn more_sessions_bridge(count: usize) -> String {
        MORE_TRANSLATOR.with(|slot| match *slot.borrow() {
            Some(ptr) => more_copy(unsafe { &*ptr }, count),
            None => count.to_string(),
        })
    }
    let _ = more_copy;
    UpdateRestartMessageCopy {
        busy: t("app.updateRestartMessage", None),
        sessions: t("app.updateRestartMessageSessions", None),
        remote_control: t("app.updateRestartMessageRemoteControl", None),
        more_sessions: more_sessions_bridge,
    }
}

fn with_restart_copy<R>(t: &QuitTranslator, visit: impl FnOnce(&UpdateRestartMessageCopy) -> R) -> R {
    MORE_TRANSLATOR.with(|slot| *slot.borrow_mut() = Some(t as *const QuitTranslator));
    let copy = restart_copy(t);
    let result = visit(&copy);
    MORE_TRANSLATOR.with(|slot| *slot.borrow_mut() = None);
    result
}

pub struct QuitConfirmHandler { active_request_id: Option<u64> }

impl QuitConfirmHandler {
    pub fn new() -> Self { Self { active_request_id: None } }
    pub fn is_active(&self) -> bool { self.active_request_id.is_some() }

    fn ask_quit(&mut self, host: &mut dyn QuitConfirmHost, t: &QuitTranslator, reasons: &[QuitBlockReason]) -> ConfirmCheckboxResult {
        let confirmed = host.confirm(ConfirmOptions {
            title: t("app.quitConfirmTitle", None), message: Some(t(quit_confirm_message_key(reasons), None)),
            blocks: None, confirm_label: t("app.quitConfirmQuit", None), cancel_label: t("app.quitConfirmCancel", None),
            variant: "danger".into(), initial_focus: "cancel".into(), checkbox: None,
        });
        ConfirmCheckboxResult { confirmed, checked: false }
    }

    fn ask_restart(&mut self, host: &mut dyn QuitConfirmHost, t: &QuitTranslator, purpose: QuitConfirmPurpose, reasons: &[QuitBlockReason], session_titles: &[String]) -> ConfirmCheckboxResult {
        let is_update = purpose == QuitConfirmPurpose::Update;
        let base = ConfirmOptions {
            title: t(if is_update { "app.updateRestartTitle" } else { "app.restartConfirmTitle" }, None),
            message: None, blocks: None,
            confirm_label: t(if is_update { "app.updateRestartConfirm" } else { "app.restartConfirmAction" }, None),
            cancel_label: t("app.quitConfirmCancel", None), variant: "primary".into(), initial_focus: "cancel".into(), checkbox: None,
        };
        if session_titles.is_empty() {
            return with_restart_copy(t, |copy| {
                let message = update_restart_message(copy, reasons, session_titles);
                ConfirmCheckboxResult { confirmed: host.confirm(ConfirmOptions { message: Some(message), ..base.clone() }), checked: false }
            });
        }
        let content = with_restart_copy(t, |copy| update_restart_content(copy, reasons, session_titles));
        let mut blocks: Vec<Value> = Vec::new();
        if let Some(intro) = &content.intro { blocks.push(json!({ "type": "text", "text": intro })); }
        let mut list = Map::new();
        list.insert("type".into(), json!("list"));
        list.insert("items".into(), json!(content.session_titles));
        if let Some(more) = &content.more_sessions { list.insert("more".into(), json!(more)); }
        blocks.push(Value::Object(list));
        if let Some(remote) = &content.remote_control { blocks.push(json!({ "type": "text", "text": remote })); }
        if !is_update {
            return ConfirmCheckboxResult { confirmed: host.confirm(ConfirmOptions { blocks: Some(blocks), ..base }), checked: false };
        }
        host.confirm_with_checkbox(ConfirmOptions {
            blocks: Some(blocks), checkbox: Some(ConfirmCheckbox { label: t("app.updateRestartContinueSessions", None), checked: true }), ..base
        })
    }

    pub fn prompt(&mut self, host: &mut dyn QuitConfirmHost, t: &QuitTranslator, request_id: u64, reasons: &[QuitBlockReason], details: Option<&QuitConfirmDetails>) {
        if self.active_request_id.is_some() { return; }
        if host.is_busy() || host.is_blocking_overlay_open() {
            host.respond(QuitConfirmChoice::Unavailable, request_id, false);
            return;
        }
        self.active_request_id = Some(request_id);
        let default = QuitConfirmDetails { purpose: QuitConfirmPurpose::Quit, session_titles: Vec::new() };
        let details = details.unwrap_or(&default);
        let answer = match details.purpose {
            QuitConfirmPurpose::Quit => self.ask_quit(host, t, reasons),
            QuitConfirmPurpose::Restart | QuitConfirmPurpose::Update => self.ask_restart(host, t, details.purpose, reasons, &details.session_titles),
        };
        if self.active_request_id == Some(request_id) {
            host.respond(if answer.confirmed { QuitConfirmChoice::Quit } else { QuitConfirmChoice::Cancel }, request_id, answer.confirmed && answer.checked);
            self.active_request_id = None;
        }
    }

    pub fn cancel(&mut self, host: &mut dyn QuitConfirmHost, request_id: u64) {
        if self.active_request_id != Some(request_id) { return; }
        self.active_request_id = None;
        host.cancel_current();
    }
}

impl Default for QuitConfirmHandler { fn default() -> Self { Self::new() } }

#[cfg(test)]
mod tests {
    use super::*;

    struct Host { busy: bool, checkbox_answer: ConfirmCheckboxResult, asks: Vec<ConfirmOptions>, responses: Vec<(QuitConfirmChoice, u64, bool)>, cancelled: usize }
    impl QuitConfirmHost for Host {
        fn confirm(&mut self, options: ConfirmOptions) -> bool { self.asks.push(options); true }
        fn confirm_with_checkbox(&mut self, options: ConfirmOptions) -> ConfirmCheckboxResult { self.asks.push(options); self.checkbox_answer }
        fn cancel_current(&mut self) { self.cancelled += 1; }
        fn is_busy(&self) -> bool { self.busy }
        fn is_blocking_overlay_open(&self) -> bool { false }
        fn respond(&mut self, choice: QuitConfirmChoice, request_id: u64, continue_sessions: bool) { self.responses.push((choice, request_id, continue_sessions)); }
    }
    fn translator(key: &str, params: Option<&Map<String, Value>>) -> String {
        match params.and_then(|p| p.get("count")) { Some(c) => format!("{key}:{c}"), None => key.to_string() }
    }

    #[core::prelude::v1::test]
    fn prompts_quit_restart_and_update() {
        let mut host = Host { busy: false, checkbox_answer: ConfirmCheckboxResult { confirmed: true, checked: true }, asks: vec![], responses: vec![], cancelled: 0 };
        let t: &QuitTranslator = &translator;
        let mut handler = QuitConfirmHandler::new();
        handler.prompt(&mut host, t, 1, &[QuitBlockReason::Busy, QuitBlockReason::RemoteControl], None);
        assert_eq!(host.asks[0].message.as_deref(), Some("app.quitConfirmMessageBusyAndRemoteControl"));
        assert_eq!(host.responses[0], (QuitConfirmChoice::Quit, 1, false));
        assert_eq!(handler.active_request_id, None);
        let details = QuitConfirmDetails { purpose: QuitConfirmPurpose::Restart, session_titles: (1..=5).map(|i| format!("s{i}")).collect() };
        handler.prompt(&mut host, t, 2, &[QuitBlockReason::RemoteControl], Some(&details));
        let blocks = host.asks[1].blocks.as_ref().unwrap();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[1]["more"], "app.updateRestartMoreSessions:2");
        let details = QuitConfirmDetails { purpose: QuitConfirmPurpose::Update, session_titles: vec!["a".into()] };
        handler.prompt(&mut host, t, 3, &[], Some(&details));
        assert!(host.asks[2].checkbox.is_some());
        assert_eq!(host.responses[2], (QuitConfirmChoice::Quit, 3, true));
        let details = QuitConfirmDetails { purpose: QuitConfirmPurpose::Restart, session_titles: vec![] };
        handler.prompt(&mut host, t, 4, &[QuitBlockReason::Busy], Some(&details));
        assert!(host.asks[3].message.as_ref().unwrap().starts_with("app.updateRestartMessage"));
        host.busy = true;
        handler.prompt(&mut host, t, 5, &[], None);
        assert_eq!(host.responses.last(), Some(&(QuitConfirmChoice::Unavailable, 5, false)));
        handler.active_request_id = Some(9);
        handler.cancel(&mut host, 8);
        assert_eq!(host.cancelled, 0);
        handler.cancel(&mut host, 9);
        assert_eq!(host.cancelled, 1);
    }
}