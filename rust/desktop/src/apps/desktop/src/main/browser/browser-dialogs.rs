//! Ported from apps/desktop/src/main/browser/browser-dialogs.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;




pub fn browser_approval_presentation(detail: &Value, locale: Locale) -> (String, String) {
    let empty_args = Value::Null;
    let args: &Value = if detail.get("protocol").and_then(Value::as_str) == Some("kimi.browser/1.0.0") {
        detail
    } else {
        &empty_args
    };
    let operation = args.get("operation").and_then(Value::as_str).unwrap_or("");
    let mut action = match operation {
        "page.wait_for" => "waitCondition",
        "page.visual.crop" => "crop",
        "page.text.snapshot" => "readText",
        "browser.get_history" => "listHistory",
        "browser.get_downloads" => "listDownloads",
        "browser.get_device_profiles" => "listDevices",
        "tab.set_device_mode" => "setDevice",
        "browser.get_state" => "inspectBrowser",
        "browser.activate_panel" => "showBrowser",
        "browser.create_tab" => "createTab",
        "browser.activate_tab" => "activateTab",
        "browser.switch_tab" => "switchTab",
        "browser.release_tab" => "releaseTab",
        "browser.close_tab" => "closeTab",
        "tab.get_state" => "inspectPage",
        "tab.navigate" => "navigate",
        "tab.search" => "search",
        "tab.go_back" => "back",
        "tab.go_forward" => "forward",
        "tab.reload" => "reload",
        "tab.stop_loading" => "stop",
        "tab.wait_for_load" => "wait",
        "page.visual.snapshot" => "screenshot",
        "page.visual.click" => "click",
        "page.visual.click_if_interactive" => "guardedClick",
        "page.visual.hover" => "hover",
        "page.visual.scroll" => "scroll",
        "page.visual.drag" => "drag",
        "page.visual.type_text" => "type",
        "page.visual.press_key" => "press",
        "page.elements.snapshot" => "elements",
        "page.element.click" => "click",
        "page.element.hover" => "hover",
        "page.element.fill" => "fill",
        "page.element.type_text" => "type",
        "page.element.press_key" => "press",
        "page.element.select_option" => "select",
        "page.element.set_checked" => "check",
        "page.element.scroll_into_view" => "reveal",
        _ => "other",
    };
    if operation == "browser.create_tab" && args.get("query").and_then(Value::as_str).is_some() {
        action = "search";
    }
    if operation == "page.element.set_checked" && args.get("checked") == Some(&Value::Bool(false)) {
        action = "uncheck";
    }
    if operation == "page.visual.click" && args.get("clickCount").and_then(Value::as_i64) == Some(2) {
        action = "doubleClick";
    } else if operation == "page.visual.click" && args.get("button").and_then(Value::as_str) == Some("right") {
        action = "rightClick";
    }
    let target = translate_text(locale, "页面元素");
    let mut detail_text = if operation.starts_with("page.element.") {
        target.clone()
    } else {
        String::new()
    };
    if action == "search" {
        detail_text = args
            .get("query")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
    } else if action == "navigate" || action == "createTab" {
        detail_text = args.get("url").and_then(Value::as_str).unwrap_or("").to_string();
    } else if action == "type" || action == "fill" {
        let entered = browser_text_value(args.get("text"));
        detail_text = if operation.starts_with("page.element.") {
            tr_fmt_named(locale, "“{text}” · {target}", &[("text", entered), ("target", target.clone())])
        } else {
            tr_fmt_named(locale, "“{text}”", &[("text", entered)])
        };
    } else if action == "press" {
        detail_text = args
            .get("keys")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|k| k.as_str().map(|_| browser_text_value(Some(k))))
                    .filter(|s| !s.is_empty() || true)
                    .collect::<Vec<_>>()
                    .join(" + ")
            })
            .unwrap_or_default();
    } else if action == "select" {
        let mut option = browser_text_value(args.get("label"));
        if option.is_empty() {
            option = browser_text_value(args.get("value"));
        }
        if option.is_empty() {
            if let Some(ix) = args.get("index").and_then(Value::as_f64).filter(|n| n.is_finite()) {
                option = tr_fmt_named(locale, "第 {index} 项", &[("index", format!("{}", ix as i64 + 1))]);
            }
        }
        detail_text = if option.is_empty() {
            target.clone()
        } else {
            tr_fmt_named(locale, "{option} · {target}", &[("option", option), ("target", target.clone())])
        };
    } else if operation == "page.visual.click_if_interactive" {
        detail_text = browser_point_of(args, "x", "y");
    } else if operation == "page.visual.click" || operation == "page.visual.hover" {
        detail_text = browser_point_of(args, "x", "y");
    } else if action == "drag" {
        let from = args.get("from").cloned().unwrap_or(Value::Null);
        let to = args.get("to").cloned().unwrap_or(Value::Null);
        let p1 = browser_point_of(&from, "x", "y");
        let p2 = browser_point_of(&to, "x", "y");
        detail_text = [p1, p2].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" → ");
    } else if action == "scroll" {
        let dx = args.get("deltaX").and_then(Value::as_f64).unwrap_or(0.0);
        let dy = args.get("deltaY").and_then(Value::as_f64).unwrap_or(0.0);
        detail_text = if dy.abs() >= dx.abs() {
            translate_text(locale, if dy < 0.0 { "向上" } else { "向下" })
        } else {
            translate_text(locale, if dx < 0.0 { "向左" } else { "向右" })
        };
    }
    (browser_approval_label(action, locale), detail_text)
}

pub fn approval_summary(request: Option<&Value>) -> String {
    let Some(req) = request else { return String::new() };
    let pick = |obj: &Value| -> Option<String> {
        for field in ["command", "path", "title", "message"] {
            if let Some(s) = obj.get(field).and_then(Value::as_str) {
                if !s.trim().is_empty() {
                    return Some(truncate(s, 200));
                }
            }
        }
        None
    };
    if let Some(s) = pick(req) {
        return s;
    }
    if let Some(inner) = req.get("input").or_else(|| req.get("args")) {
        if let Some(s) = pick(inner) {
            return s;
        }
    }
    for field in ["summary", "description", "detail"] {
        if let Some(s) = req.get(field).and_then(Value::as_str) {
            if !s.trim().is_empty() {
                return truncate(s, 200);
            }
        }
    }
    String::new()
}

// ---------------------------------------------------------------------------
// `browser-dialogs.ts`: the dialog broker (entries, lingering agent choices,
// notices, history, reminders, download records and listeners).
// ---------------------------------------------------------------------------

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::apps::desktop::src::main::browser::browser_automation::{
    BrowserDialogAnswerer, BrowserDialogResponse, DialogRespondOutcome,
};
use crate::apps::desktop::src::shared::browser_dialogs::{
    BrowserDialogRecord, BrowserPageDialog, BrowserPendingDialog,
    BROWSER_DIALOG_HISTORY_MAX, BROWSER_PAGE_DIALOG_FILES_MAX,
    BROWSER_PAGE_DIALOG_MESSAGE_MAX, BROWSER_PAGE_DIALOG_TEXT_MAX,
};

const MAX_DIALOGS: usize = 64;
const MAX_DOWNLOAD_NOTICES: usize = 16;
const MAX_NOTICES: usize = 16;
const MAX_HISTORY_BROWSERS: usize = 64;
const NOTICE_MAX: usize = 1024;
const PENDING_MESSAGE_MAX: usize = 1024;
const PENDING_LIST_MAX: usize = 8;
const PENDING_ITEM_MAX: usize = 256;
const AGENT_CHOICE_LINGER_MS: f64 = 900.0;
const AGENT_CHOICE_KINDS: [&str; 5] = ["alert", "confirm", "prompt", "beforeunload", "file"];
pub const BROWSER_BLOCKING_DIALOG_KINDS: [&str; 3] = ["alert", "confirm", "prompt"];

/// `BrowserDialogAnswer`: the response plus who answered.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDialogStoreAnswer {
    pub accept: bool,
    pub files: Option<Vec<String>>,
    pub text: Option<String>,
    pub by: BrowserDialogAnswerer,
}

/// What `onAnswer` returned: a final answer (sync), a replacement, or a
/// pending operation the host completes later with
/// [`BrowserDialogStore::complete_browser_dialog_answer`].
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserDialogAnswerOutcome {
    Done(Option<BrowserDialogStoreAnswer>),
    Pending,
}

pub type BrowserDialogOnAnswer = Rc<
    RefCell<
        dyn FnMut(Option<&BrowserDialogStoreAnswer>) -> Result<BrowserDialogAnswerOutcome, String>,
    >,
>;

/// `BrowserDialogRespondOutcome` plus `Pending` for an asynchronous answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserDialogRespondOutcome {
    Answered,
    NotFound,
    UserOnly,
    Pending,
}

/// `BrowserDialogInput.download`: the download whose completion settles the
/// dialog record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserDialogDownload {
    pub id: String,
}

/// `BrowserDialogInput`.
pub struct BrowserDialogStoreInput {
    pub browser_id: String,
    pub kind: String,
    pub origin: String,
    pub message: Option<String>,
    pub default_value: Option<String>,
    pub accept: Option<Vec<String>>,
    pub multiple: Option<bool>,
    pub files: Option<Vec<String>>,
    pub target: Option<String>,
    pub repeat: Option<String>,
    pub owner: Option<u64>,
    pub parent_dialog_id: Option<String>,
    pub user_only: bool,
    pub timeout_ms: Option<f64>,
    pub download: Option<BrowserDialogDownload>,
    pub on_answer: BrowserDialogOnAnswer,
}

/// `BrowserDialogEvent` (browser-dialogs.ts).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserDialogStoreEvent {
    pub kind: String,
    pub origin: String,
    pub message: Option<String>,
    pub outcome: Option<String>,
    pub files: Option<Vec<String>>,
    pub download_id: Option<String>,
}

/// Options of `configureBrowserDialogs`.
#[derive(Default)]
pub struct BrowserDialogStoreOptions {
    pub is_agent_controlled: Option<Rc<dyn Fn(&str) -> bool>>,
    pub control_session: Option<Rc<dyn Fn(&str) -> Option<String>>>,
    pub is_browser_open: Option<Rc<dyn Fn(&str) -> bool>>,
    pub publish: Option<Rc<dyn Fn(Vec<BrowserPageDialog>)>>,
    pub on_user_answer: Option<Rc<dyn Fn(String)>>,
}

/// `cancelBrowserDialogs` / `discardBrowserDialogs` filter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDialogStoreFilter {
    pub browser_id: Option<String>,
    pub owner: Option<u64>,
    pub kinds: Option<Vec<String>>,
}

/// `answeringBrowserDialog` result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserDialogAnswering {
    pub dialog_id: String,
    pub kind: String,
    pub by: String,
}

/// `updateBrowserDownloadRecord` patch (`path: undefined | null | string`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDownloadRecordPatch {
    pub path: Option<Option<String>>,
    pub outcome: Option<String>,
}

/// `takeBrowserDialogReminder` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDialogReminder {
    pub pending_dialogs: Vec<BrowserPendingDialog>,
    pub handled_dialogs: Vec<(BrowserDialogRecord, String)>,
    pub more: bool,
}

#[derive(Clone)]
struct DialogEntry {
    token: u64,
    dialog: BrowserPageDialog,
    owner: Option<u64>,
    parent: Option<String>,
    user_only: bool,
    on_answer: BrowserDialogOnAnswer,
    expires_at: Option<f64>,
    opened_at: f64,
    agent_seen: bool,
    opened_controlled: bool,
    reminded: bool,
    download: Option<BrowserDialogDownload>,
    answering: Option<BrowserDialogAnswerer>,
    pending_answer: Option<BrowserDialogStoreAnswer>,
}

#[derive(Clone, Debug, PartialEq)]
struct BrowserDialogRecordDraft {
    kind: String,
    origin: String,
    message: Option<String>,
    text: Option<String>,
    outcome: String,
    answerer: String,
    opened_at: f64,
    settled_at: f64,
    files: Option<Vec<String>>,
    download_id: Option<String>,
}

impl BrowserDialogRecordDraft {
    fn into_record(self, id: String) -> BrowserDialogRecord {
        BrowserDialogRecord {
            id,
            kind: self.kind,
            origin: self.origin,
            message: self.message,
            text: self.text,
            outcome: self.outcome,
            answerer: self.answerer,
            opened_at: self.opened_at,
            settled_at: self.settled_at,
            files: self.files,
            download_id: self.download_id,
        }
    }
}

fn draft_of(record: &BrowserDialogRecord) -> BrowserDialogRecordDraft {
    BrowserDialogRecordDraft {
        kind: record.kind.clone(),
        origin: record.origin.clone(),
        message: record.message.clone(),
        text: record.text.clone(),
        outcome: record.outcome.clone(),
        answerer: record.answerer.clone(),
        opened_at: record.opened_at,
        settled_at: record.settled_at,
        files: record.files.clone(),
        download_id: record.download_id.clone(),
    }
}

fn copy_record(record: &BrowserDialogRecord) -> BrowserDialogRecord {
    let mut copy = record.clone();
    if let Some(files) = &record.files {
        copy.files = Some(files.clone());
    }
    copy
}

#[derive(Clone)]
struct HistoryItem {
    seq: u64,
    record: BrowserDialogRecord,
    reminded: bool,
}

struct History {
    session: Option<String>,
    records: Vec<HistoryItem>,
    delivered: u64,
}

#[derive(Clone)]
struct Lingering {
    dialog: BrowserPageDialog,
    expires_at: f64,
}

#[derive(Clone)]
struct DeferredRecord {
    draft: BrowserDialogRecordDraft,
    reminded: bool,
}

struct PendingDownload {
    browser_id: String,
    draft_template: BrowserDialogRecordDraft,
    answer_files: Option<Vec<String>>,
    dialog_files: Option<Vec<String>>,
}

/// `clip(value, max)`: JS UTF-16 string length with an ellipsis replacement.
fn clip(value: &str, max: usize) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    if units.len() > max && max > 0 {
        let mut out = String::from_utf16_lossy(&units[..max - 1]);
        out.push('…');
        out
    } else {
        value.to_string()
    }
}

fn record_files(files: Option<&Vec<String>>) -> Option<Vec<String>> {
    let files = files?;
    if files.is_empty() {
        return None;
    }
    Some(
        files
            .iter()
            .take(BROWSER_PAGE_DIALOG_FILES_MAX)
            .map(|item| clip(item, BROWSER_PAGE_DIALOG_MESSAGE_MAX))
            .collect(),
    )
}

fn delivered_record(draft: &BrowserDialogRecordDraft) -> BrowserDialogRecordDraft {
    delivered_draft(draft)
}

fn delivered_draft(draft: &BrowserDialogRecordDraft) -> BrowserDialogRecordDraft {
    let mut delivered = draft.clone();
    if let Some(files) = &draft.files {
        delivered.files = Some(
            files
                .iter()
                .take(PENDING_LIST_MAX)
                .map(|file| clip(file, PENDING_ITEM_MAX * 2))
                .collect(),
        );
    }
    delivered
}

fn answered_outcome(dialog: &BrowserPageDialog, answer: &BrowserDialogStoreAnswer) -> &'static str {
    match dialog.kind.as_str() {
        "alert" => "accepted",
        "beforeunload" => {
            if !answer.accept {
                "stayed"
            } else if dialog.repeat.is_none() {
                "left"
            } else {
                "accepted"
            }
        }
        "file" => {
            if !answer.accept {
                "dismissed"
            } else if answer.files.as_ref().map(|files| !files.is_empty()).unwrap_or(false) {
                "uploaded"
            } else {
                "accepted"
            }
        }
        "upload" => {
            if answer.accept {
                "accepted"
            } else {
                "denied"
            }
        }
        "download" => "saved",
        _ => {
            if answer.accept {
                "accepted"
            } else {
                "dismissed"
            }
        }
    }
}

fn map_vec_get<'a, T>(map: &'a [(String, Vec<T>)], key: &str) -> Option<&'a Vec<T>> {
    map.iter().find(|(id, _)| id == key).map(|(_, list)| list)
}

fn map_vec_entry_mut<'a, T>(map: &'a mut Vec<(String, Vec<T>)>, key: &str) -> &'a mut Vec<T> {
    if let Some(ix) = map.iter().position(|(id, _)| id == key) {
        return &mut map[ix].1;
    }
    map.push((key.to_string(), Vec::new()));
    &mut map.last_mut().unwrap().1
}

fn map_vec_remove<T>(map: &mut Vec<(String, Vec<T>)>, key: &str) -> Option<Vec<T>> {
    map.iter().position(|(id, _)| id == key).map(|ix| map.remove(ix).1)
}

pub struct BrowserDialogStore {
    entries: Vec<DialogEntry>,
    lingering: Vec<(String, Lingering)>,
    notices: Vec<(String, Vec<String>)>,
    histories: Vec<(String, History)>,
    deferred_events: Vec<(String, Vec<DeferredRecord>)>,
    carried_records: Vec<(String, Vec<BrowserDialogRecordDraft>)>,
    history_listeners: Vec<(u64, Rc<dyn Fn(&str)>)>,
    open_listeners: Vec<(String, Vec<(u64, Rc<dyn Fn(&BrowserPageDialog)>)>)>,
    agent_controls: Rc<dyn Fn(&str) -> bool>,
    control_session: Rc<dyn Fn(&str) -> Option<String>>,
    browser_open: Rc<dyn Fn(&str) -> bool>,
    publisher: Rc<dyn Fn(Vec<BrowserPageDialog>)>,
    user_answered: Rc<dyn Fn(String)>,
    record_sequence: u64,
    next_token: u64,
    next_listener_id: u64,
    pending_downloads: Vec<(String, PendingDownload)>,
    completed_downloads: Vec<(String, bool)>,
}

impl Default for BrowserDialogStore {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserDialogStore {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            lingering: Vec::new(),
            notices: Vec::new(),
            histories: Vec::new(),
            deferred_events: Vec::new(),
            carried_records: Vec::new(),
            history_listeners: Vec::new(),
            open_listeners: Vec::new(),
            agent_controls: Rc::new(|_| false),
            control_session: Rc::new(|_| None),
            browser_open: Rc::new(|_| true),
            publisher: Rc::new(|_| {}),
            user_answered: Rc::new(|_| {}),
            record_sequence: 0,
            next_token: 1,
            next_listener_id: 1,
            pending_downloads: Vec::new(),
            completed_downloads: Vec::new(),
        }
    }

    /// `configureBrowserDialogs`.
    pub fn configure_browser_dialogs(&mut self, options: BrowserDialogStoreOptions) {
        if let Some(user_answered) = options.on_user_answer {
            self.user_answered = user_answered;
        }
        if let Some(agent_controls) = options.is_agent_controlled {
            self.agent_controls = agent_controls;
        }
        if let Some(control_session) = options.control_session {
            self.control_session = control_session;
        }
        if let Some(browser_open) = options.is_browser_open {
            self.browser_open = browser_open;
        }
        if let Some(publish) = options.publish {
            self.publisher = publish;
        }
    }

    fn project(&self, entry: &DialogEntry) -> BrowserPageDialog {
        let mut dialog = entry.dialog.clone();
        dialog.answerer = if entry.user_only || !(self.agent_controls)(&dialog.browser_id) {
            "user".to_string()
        } else {
            "agent".to_string()
        };
        dialog.agent_choice = None;
        dialog
    }

    fn entry_index(&self, dialog_id: &str) -> Option<usize> {
        self.entries.iter().position(|entry| entry.dialog.dialog_id == dialog_id)
    }

    fn history_index(&self, browser_id: &str) -> Option<usize> {
        self.histories.iter().position(|(id, _)| id == browser_id)
    }

    fn result_dialog(&self, entries: &[DialogEntry], browser_id: Option<&str>) -> Vec<BrowserPageDialog> {
        entries
            .iter()
            .filter(|entry| {
                entry.answering.is_none()
                    && browser_id.map(|id| entry.dialog.browser_id == id).unwrap_or(true)
            })
            .map(|entry| self.project(entry))
            .collect()
    }

    pub fn list_browser_dialogs(&self, browser_id: Option<&str>) -> Vec<BrowserPageDialog> {
        self.result_dialog(&self.entries, browser_id)
    }

    pub fn has_pending_child_upload_dialog(&self, parent_dialog_id: &str) -> bool {
        self.entries.iter().any(|entry| {
            entry.parent.as_deref() == Some(parent_dialog_id)
                && entry.dialog.kind == "upload"
                && entry.answering.is_none()
        })
    }

    pub fn answering_browser_dialog(&self, browser_id: &str) -> Option<BrowserDialogAnswering> {
        self.entries
            .iter()
            .find(|entry| {
                entry.dialog.browser_id == browser_id
                    && entry.answering.is_some()
                    && entry.dialog.kind != "download"
            })
            .map(|entry| BrowserDialogAnswering {
                dialog_id: entry.dialog.dialog_id.clone(),
                kind: entry.dialog.kind.clone(),
                by: entry.answering.unwrap().as_str().to_string(),
            })
    }

    fn answerer_for(&self, entry: &DialogEntry) -> String {
        if entry.user_only || !(self.agent_controls)(&entry.dialog.browser_id) {
            "user".to_string()
        } else {
            "agent".to_string()
        }
    }

    pub fn list_pending_browser_dialogs(
        &self,
        tabs: &BTreeMap<String, String>,
        now: f64,
    ) -> Vec<BrowserPendingDialog> {
        let mut pending = Vec::new();
        for entry in &self.entries {
            let Some(tab_id) = tabs.get(&entry.dialog.browser_id) else {
                continue;
            };
            if entry.dialog.kind == "download" || entry.answering.is_some() {
                continue;
            }
            let dialog = &entry.dialog;
            pending.push(BrowserPendingDialog {
                dialog_id: dialog.dialog_id.clone(),
                tab_id: tab_id.clone(),
                kind: dialog.kind.clone(),
                origin: clip(&dialog.origin, PENDING_ITEM_MAX),
                message: clip(&dialog.message, PENDING_MESSAGE_MAX),
                answerer: self.answerer_for(entry),
                default_value: dialog
                    .default_value
                    .as_ref()
                    .map(|value| clip(value, PENDING_MESSAGE_MAX)),
                accept: dialog.accept.as_ref().map(|accept| {
                    accept
                        .iter()
                        .take(PENDING_LIST_MAX)
                        .map(|item| clip(item, PENDING_ITEM_MAX))
                        .collect()
                }),
                multiple: dialog.multiple,
                files: dialog.files.as_ref().map(|files| {
                    files
                        .iter()
                        .take(PENDING_LIST_MAX)
                        .map(|item| clip(item, PENDING_ITEM_MAX))
                        .collect()
                }),
                target: dialog
                    .target
                    .as_ref()
                    .map(|target| clip(target, PENDING_ITEM_MAX)),
                retry_after_accept: dialog.repeat.is_some(),
                age_ms: (now - entry.opened_at).max(0.0),
            });
        }
        pending
    }

    pub fn get_browser_dialog(&self, dialog_id: &str) -> Option<BrowserPageDialog> {
        self.entries
            .iter()
            .find(|entry| entry.dialog.dialog_id == dialog_id && entry.answering.is_none())
            .map(|entry| self.project(entry))
    }

    pub fn blocking_browser_dialogs(&self, browser_id: &str) -> Vec<BrowserPageDialog> {
        self.entries
            .iter()
            .filter(|entry| {
                entry.dialog.browser_id == browser_id
                    && !entry.user_only
                    && BROWSER_BLOCKING_DIALOG_KINDS.contains(&entry.dialog.kind.as_str())
            })
            .map(|entry| self.project(entry))
            .collect()
    }

    pub fn has_blocking_browser_dialog(&self, browser_id: &str) -> bool {
        !self.blocking_browser_dialogs(browser_id).is_empty()
    }

    pub fn publish_browser_dialogs(&self) {
        let mut dialogs = self.list_browser_dialogs(None);
        dialogs.extend(self.lingering.iter().map(|(_, item)| item.dialog.clone()));
        dialogs.truncate(MAX_DIALOGS);
        (self.publisher)(dialogs);
    }

    fn notify_history(&self, browser_id: &str) {
        let listeners: Vec<Rc<dyn Fn(&str)>> =
            self.history_listeners.iter().map(|(_, listener)| listener.clone()).collect();
        for listener in listeners {
            listener(browser_id);
        }
    }

    fn history_for(&mut self, browser_id: &str, create: bool) -> Option<usize> {
        let session = if (self.agent_controls)(browser_id) {
            (self.control_session)(browser_id)
        } else {
            None
        };
        if let Some(ix) = self.history_index(browser_id) {
            let mismatch = session.is_some() && self.histories[ix].1.session != session;
            if mismatch {
                let (had, undelivered) = {
                    let history = &self.histories[ix].1;
                    let had = !history.records.is_empty();
                    let mut fresh: Vec<&HistoryItem> = history
                        .records
                        .iter()
                        .filter(|item| item.seq > history.delivered && !item.reminded)
                        .collect();
                    fresh.sort_by_key(|item| item.seq);
                    let undelivered: Vec<BrowserDialogRecordDraft> =
                        fresh.iter().map(|item| draft_of(&item.record)).collect();
                    (had, undelivered)
                };
                if !undelivered.is_empty() {
                    let carried = map_vec_entry_mut(&mut self.carried_records, browser_id);
                    carried.extend(undelivered);
                    if carried.len() > BROWSER_DIALOG_HISTORY_MAX {
                        let excess = carried.len() - BROWSER_DIALOG_HISTORY_MAX;
                        carried.drain(0..excess);
                    }
                }
                let delivered = self.record_sequence;
                let history = &mut self.histories[ix].1;
                history.session = session;
                history.records.clear();
                history.delivered = delivered;
                if had {
                    self.notify_history(browser_id);
                }
            }
            return Some(ix);
        }
        if create {
            let delivered = self.record_sequence;
            self.histories.push((
                browser_id.to_string(),
                History { session, records: Vec::new(), delivered },
            ));
            while self.histories.len() > MAX_HISTORY_BROWSERS {
                self.histories.remove(0);
            }
            return Some(self.histories.len() - 1);
        }
        None
    }

    fn append_record(&mut self, browser_id: &str, draft: &BrowserDialogRecordDraft, reminded: bool) {
        let Some(ix) = self.history_for(browser_id, true) else {
            return;
        };
        self.record_sequence += 1;
        let seq = self.record_sequence;
        let record = draft.clone().into_record(format!("record-{}", uuid_v4_string()));
        let history = &mut self.histories[ix].1;
        history.records.push(HistoryItem { seq, record, reminded });
        if history.records.len() > BROWSER_DIALOG_HISTORY_MAX {
            let excess = history.records.len() - BROWSER_DIALOG_HISTORY_MAX;
            history.records.drain(0..excess);
        }
        self.notify_history(browser_id);
    }

    fn record_settled(
        &mut self,
        entry: &DialogEntry,
        reason: &str,
        answer: Option<&BrowserDialogStoreAnswer>,
        now: f64,
    ) {
        if !entry.agent_seen {
            return;
        }
        let dialog = &entry.dialog;
        let share_text = entry.opened_controlled
            || answer.map(|answer| answer.by == BrowserDialogAnswerer::Agent).unwrap_or(false);
        let text = if share_text
            && dialog.kind == "prompt"
            && answer.map(|answer| answer.accept).unwrap_or(false)
        {
            answer
                .and_then(|answer| answer.text.as_ref())
                .map(|text| clip(text, BROWSER_DIALOG_RECORD_MESSAGE_MAX))
        } else {
            None
        };
        let base = |outcome: &str, files: Option<&Vec<String>>| BrowserDialogRecordDraft {
            kind: dialog.kind.clone(),
            origin: clip(&dialog.origin, 2048),
            message: if dialog.message.is_empty() {
                None
            } else {
                Some(clip(&dialog.message, BROWSER_DIALOG_RECORD_MESSAGE_MAX))
            },
            text: text.clone(),
            outcome: outcome.to_string(),
            answerer: answer
                .map(|answer| answer.by.as_str())
                .unwrap_or("auto")
                .to_string(),
            opened_at: entry.opened_at,
            settled_at: now,
            files: record_files(files),
            download_id: entry.download.as_ref().map(|download| download.id.clone()),
        };
        if let Some(download) = &entry.download {
            if answer.is_some() || reason == "timeout" {
                if let Some(ix) = self
                    .completed_downloads
                    .iter()
                    .position(|(id, _)| id == &download.id)
                {
                    let (download_id, completed) = self.completed_downloads.remove(ix);
                    let mut record = base("saved", None);
                    if completed {
                        let files = answer
                            .and_then(|answer| answer.files.clone())
                            .or_else(|| dialog.files.clone());
                        record.outcome = "saved".to_string();
                        record.files = record_files(files.as_ref());
                    } else {
                        record.outcome = "cancelled".to_string();
                        record.files = None;
                    }
                    record.download_id = Some(download_id);
                    self.deliver_record(&dialog.browser_id, &record);
                } else {
                    let mut template = base("saved", None);
                    template.outcome.clear();
                    template.files = None;
                    self.pending_downloads.push((
                        download.id.clone(),
                        PendingDownload {
                            browser_id: dialog.browser_id.clone(),
                            draft_template: template,
                            answer_files: answer.and_then(|answer| answer.files.clone()),
                            dialog_files: dialog.files.clone(),
                        },
                    ));
                }
                return;
            }
        }
        let outcome = if reason == "timeout" {
            "timed-out"
        } else if let Some(answer) = answer {
            answered_outcome(dialog, answer)
        } else {
            "cancelled"
        };
        let files = if dialog.kind == "file" {
            answer.and_then(|answer| answer.files.clone())
        } else {
            dialog.files.clone()
        };
        let draft = base(outcome, files.as_ref());
        self.deliver_record(&dialog.browser_id, &draft);
    }

    /// The host reports that a download finished (`download.done` resolved with
    /// `completed`) or failed (`completed = false`).
    pub fn complete_browser_download(&mut self, download_id: &str, completed: bool, now: f64) {
        if let Some(ix) = self
            .pending_downloads
            .iter()
            .position(|(id, _)| id == download_id)
        {
            let (_, pending) = self.pending_downloads.remove(ix);
            let mut record = pending.draft_template;
            if completed {
                record.outcome = "saved".to_string();
                let files = pending.answer_files.or(pending.dialog_files);
                record.files = record_files(files.as_ref());
            } else {
                record.outcome = "cancelled".to_string();
                record.files = None;
            }
            record.settled_at = now;
            self.deliver_record(&pending.browser_id, &record);
        } else {
            self.completed_downloads.retain(|(id, _)| id != download_id);
            self.completed_downloads.push((download_id.to_string(), completed));
        }
    }

    fn linger(&mut self, entry: &DialogEntry, accepted: bool, now: f64) {
        let dialog_id = entry.dialog.dialog_id.clone();
        let mut dialog = self.project(entry);
        dialog.answerer = "agent".to_string();
        dialog.agent_choice = Some(if accepted { "accepted".to_string() } else { "dismissed".to_string() });
        let item = Lingering { dialog, expires_at: now + AGENT_CHOICE_LINGER_MS };
        if let Some(existing) = self.lingering.iter_mut().find(|(id, _)| id == &dialog_id) {
            existing.1 = item;
        } else {
            self.lingering.push((dialog_id, item));
        }
    }

    fn drop_lingering(&mut self, filter: impl Fn(&BrowserPageDialog) -> bool) {
        self.lingering.retain(|(_, item)| !filter(&item.dialog));
    }

    fn cancel_children(&mut self, dialog_id: &str, now: f64) {
        let ids: Vec<String> = self
            .entries
            .iter()
            .filter(|entry| {
                entry.parent.as_deref() == Some(dialog_id) && entry.answering.is_none()
            })
            .map(|entry| entry.dialog.dialog_id.clone())
            .collect();
        for id in ids {
            self.cancel_browser_dialog(&id, now);
        }
    }

    fn settle(&mut self, dialog_id: &str, reason: &str, now: f64) -> Option<DialogEntry> {
        let ix = self.entry_index(dialog_id)?;
        let entry = self.entries.remove(ix);
        self.publish_browser_dialogs();
        self.record_settled(&entry, reason, None, now);
        self.cancel_children(dialog_id, now);
        Some(entry)
    }

    fn finish_answer(&mut self, dialog_id: &str, token: u64, now: f64) -> bool {
        let Some(ix) = self.entry_index(dialog_id) else {
            return false;
        };
        if self.entries[ix].token != token {
            return false;
        }
        self.entries.remove(ix);
        self.cancel_children(dialog_id, now);
        true
    }

    pub fn open_browser_dialog(&mut self, input: BrowserDialogStoreInput, now: f64) -> Option<String> {
        let parent = input
            .parent_dialog_id
            .as_deref()
            .and_then(|id| self.entries.iter().find(|entry| entry.dialog.dialog_id == id));
        let parent_owner = parent.map(|entry| entry.owner);
        let parent_bad = match &input.parent_dialog_id {
            None => false,
            Some(_) => match parent {
                None => true,
                Some(entry) => entry.answering.is_some(),
            },
        };
        let download_notices = |entries: &[DialogEntry]| {
            entries
                .iter()
                .filter(|entry| entry.dialog.kind == "download")
                .count()
        };
        let downloads_full = |entries: &[DialogEntry]| {
            input.kind == "download" && download_notices(entries) >= MAX_DOWNLOAD_NOTICES
        };
        if self.entries.len() >= MAX_DIALOGS || downloads_full(&self.entries) {
            if let Some(oldest_id) = self
                .entries
                .iter()
                .find(|entry| entry.dialog.kind == "download" && entry.answering.is_none())
                .map(|entry| entry.dialog.dialog_id.clone())
            {
                self.expire(&oldest_id, now);
            }
        }
        if self.entries.len() >= MAX_DIALOGS || downloads_full(&self.entries) || parent_bad {
            let callback = input.on_answer.clone();
            let _ = (callback.borrow_mut())(None);
            return None;
        }
        let dialog_id = format!("dialog-{}", uuid_v4_string());
        let controlled = (self.agent_controls)(&input.browser_id);
        let dialog = BrowserPageDialog {
            dialog_id: dialog_id.clone(),
            browser_id: input.browser_id.clone(),
            kind: input.kind.clone(),
            origin: clip(&input.origin, 32768),
            message: clip(input.message.as_deref().unwrap_or(""), BROWSER_PAGE_DIALOG_MESSAGE_MAX),
            default_value: input
                .default_value
                .as_deref()
                .map(|value| clip(value, BROWSER_PAGE_DIALOG_TEXT_MAX)),
            answerer: String::new(),
            accept: input
                .accept
                .as_ref()
                .map(|accept| accept.iter().take(64).map(|item| clip(item, 256)).collect()),
            multiple: input.multiple,
            files: input.files.as_ref().map(|files| {
                files
                    .iter()
                    .take(BROWSER_PAGE_DIALOG_FILES_MAX)
                    .map(|item| clip(item, BROWSER_PAGE_DIALOG_MESSAGE_MAX))
                    .collect()
            }),
            target: input.target.as_deref().map(|target| clip(target, 32768)),
            repeat: input.repeat.clone(),
            agent_choice: None,
        };
        let token = self.next_token;
        self.next_token += 1;
        let entry = DialogEntry {
            token,
            dialog,
            owner: match parent_owner {
                Some(owner) if owner.is_some() => owner,
                _ => input.owner,
            },
            parent: input.parent_dialog_id.clone(),
            user_only: input.user_only,
            on_answer: input.on_answer.clone(),
            expires_at: input.timeout_ms.map(|timeout| now + timeout),
            opened_at: now,
            agent_seen: controlled,
            opened_controlled: controlled,
            reminded: false,
            download: input.download.clone(),
            answering: None,
            pending_answer: None,
        };
        let projected = self.project(&entry);
        self.entries.push(entry);
        self.publish_browser_dialogs();
        let listeners: Vec<Rc<dyn Fn(&BrowserPageDialog)>> = self
            .open_listeners
            .iter()
            .find(|(id, _)| id == &input.browser_id)
            .map(|(_, listeners)| listeners.iter().map(|(_, listener)| listener.clone()).collect())
            .unwrap_or_default();
        for listener in listeners {
            listener(&projected);
        }
        Some(dialog_id)
    }

    fn expire(&mut self, dialog_id: &str, now: f64) {
        if let Some(entry) = self.settle(dialog_id, "timeout", now) {
            let callback = entry.on_answer.clone();
            let _ = (callback.borrow_mut())(None);
        }
    }

    /// Drive the store's timers to `now`: expire timed-out dialogs and drop
    /// finished agent-choice lingering cards.
    pub fn tick(&mut self, now: f64) {
        let due: Vec<String> = self
            .entries
            .iter()
            .filter(|entry| entry.expires_at.map(|at| at <= now).unwrap_or(false))
            .map(|entry| entry.dialog.dialog_id.clone())
            .collect();
        for id in due {
            if self.entry_index(&id).is_some() {
                self.expire(&id, now);
            }
        }
        let before = self.lingering.len();
        self.lingering.retain(|(_, item)| item.expires_at > now);
        if self.lingering.len() != before {
            self.publish_browser_dialogs();
        }
    }

    /// The earliest pending timer deadline (dialog timeout or lingering card).
    pub fn next_deadline_ms(&self) -> Option<f64> {
        let deadlines = self
            .entries
            .iter()
            .filter_map(|entry| entry.expires_at);
        let lingering = self.lingering.iter().map(|(_, item)| item.expires_at);
        deadlines.chain(lingering).fold(None, |min, value| match min {
            Some(current) if current <= value => Some(current),
            _ => Some(value),
        })
    }

    pub fn respond_browser_dialog(
        &mut self,
        dialog_id: &str,
        response: &BrowserDialogResponse,
        by: BrowserDialogAnswerer,
        now: f64,
    ) -> Result<BrowserDialogRespondOutcome, String> {
        let Some(ix) = self.entry_index(dialog_id) else {
            return Ok(BrowserDialogRespondOutcome::NotFound);
        };
        if self.entries[ix].answering.is_some() {
            return Ok(BrowserDialogRespondOutcome::NotFound);
        }
        if self.entries[ix].user_only && by != BrowserDialogAnswerer::User {
            return Ok(BrowserDialogRespondOutcome::UserOnly);
        }
        let answer = BrowserDialogStoreAnswer {
            accept: response.accept,
            files: response.files.clone(),
            text: response.text.clone(),
            by,
        };
        if by == BrowserDialogAnswerer::User && self.entries[ix].dialog.kind != "download" {
            let browser_id = self.entries[ix].dialog.browser_id.clone();
            (self.user_answered)(browser_id);
        }
        let snapshot = self.entries[ix].clone();
        self.entries[ix].answering = Some(by);
        self.entries[ix].expires_at = None;
        self.entries[ix].pending_answer = Some(answer.clone());
        if by == BrowserDialogAnswerer::Agent
            && AGENT_CHOICE_KINDS.contains(&snapshot.dialog.kind.as_str())
        {
            let accepted = answer.accept || snapshot.dialog.kind == "alert";
            self.linger(&snapshot, accepted, now);
        }
        self.publish_browser_dialogs();
        self.cancel_children(dialog_id, now);
        let callback = snapshot.on_answer.clone();
        let outcome = (callback.borrow_mut())(Some(&answer));
        match outcome {
            Err(error) => self.fail_browser_dialog_answer(dialog_id, snapshot.token, &error, now),
            Ok(BrowserDialogAnswerOutcome::Pending) => Ok(BrowserDialogRespondOutcome::Pending),
            Ok(BrowserDialogAnswerOutcome::Done(returned)) => {
                let final_answer = returned.unwrap_or(answer);
                if self.finish_answer(dialog_id, snapshot.token, now) {
                    self.publish_browser_dialogs();
                    self.record_settled(&snapshot, "answered", Some(&final_answer), now);
                }
                Ok(BrowserDialogRespondOutcome::Answered)
            }
        }
    }

    /// Resolve an answer that `onAnswer` left `Pending`. Late completions for a
    /// dialog that already closed are ignored.
    pub fn complete_browser_dialog_answer(
        &mut self,
        dialog_id: &str,
        returned: Option<BrowserDialogStoreAnswer>,
        now: f64,
    ) -> bool {
        let Some(ix) = self.entry_index(dialog_id) else {
            return false;
        };
        if self.entries[ix].answering.is_none() {
            return false;
        }
        let snapshot = self.entries[ix].clone();
        let answer = returned.or_else(|| snapshot.pending_answer.clone()).unwrap_or_else(|| {
            BrowserDialogStoreAnswer { accept: false, files: None, text: None, by: BrowserDialogAnswerer::User }
        });
        if !self.finish_answer(dialog_id, snapshot.token, now) {
            return false;
        }
        self.publish_browser_dialogs();
        self.record_settled(&snapshot, "answered", Some(&answer), now);
        true
    }

    /// Reject a `Pending` answer; mirrors the TS `catch` path (cancelled record
    /// plus a notice for file/upload dialogs).
    pub fn fail_browser_dialog_answer(
        &mut self,
        dialog_id: &str,
        token: u64,
        error: &str,
        now: f64,
    ) -> Result<BrowserDialogRespondOutcome, String> {
        let snapshot = self
            .entry_index(dialog_id)
            .map(|ix| self.entries[ix].clone());
        if let Some(snapshot) = snapshot {
            if snapshot.token != token {
                return Err(error.to_string());
            }
            if self.finish_answer(dialog_id, token, now) {
                self.drop_lingering(|dialog| dialog.dialog_id == dialog_id);
                self.publish_browser_dialogs();
                self.record_settled(&snapshot, "cancelled", None, now);
                if snapshot.dialog.kind == "file" || snapshot.dialog.kind == "upload" {
                    let origin = if snapshot.dialog.origin.is_empty() {
                        "the page".to_string()
                    } else {
                        snapshot.dialog.origin.clone()
                    };
                    let message = format!(
                        "The files for the file input on {origin} could not be attached, so nothing was uploaded: {error}"
                    );
                    self.push_agent_browser_notice(
                        Some(&snapshot.dialog.browser_id),
                        &message,
                        None,
                        now,
                    );
                }
            }
        }
        Err(error.to_string())
    }

    /// Fail the currently pending answer of `dialog_id`.
    pub fn fail_pending_browser_dialog_answer(
        &mut self,
        dialog_id: &str,
        error: &str,
        now: f64,
    ) -> Result<BrowserDialogRespondOutcome, String> {
        let Some(ix) = self.entry_index(dialog_id) else {
            return Err(error.to_string());
        };
        let token = self.entries[ix].token;
        self.fail_browser_dialog_answer(dialog_id, token, error, now)
    }

    pub fn cancel_browser_dialog(&mut self, dialog_id: &str, now: f64) -> bool {
        let answering = self
            .entries
            .iter()
            .find(|entry| entry.dialog.dialog_id == dialog_id)
            .map(|entry| entry.answering.is_some())
            .unwrap_or(false);
        let Some(entry) = self.settle(dialog_id, "cancelled", now) else {
            return false;
        };
        if !answering {
            let callback = entry.on_answer.clone();
            let _ = (callback.borrow_mut())(None);
        }
        true
    }

    pub fn cancel_browser_dialogs(&mut self, filter: &BrowserDialogStoreFilter, now: f64) -> usize {
        let matching: Vec<String> = self
            .entries
            .iter()
            .filter(|entry| Self::matches(entry, filter))
            .map(|entry| entry.dialog.dialog_id.clone())
            .collect();
        for dialog_id in &matching {
            self.cancel_browser_dialog(dialog_id, now);
        }
        matching.len()
    }

    fn matches(entry: &DialogEntry, filter: &BrowserDialogStoreFilter) -> bool {
        let browser_ok = filter
            .browser_id
            .as_deref()
            .map(|id| entry.dialog.browser_id == id)
            .unwrap_or(true);
        let owner_ok = filter.owner.map(|owner| entry.owner == Some(owner)).unwrap_or(true);
        let kinds_ok = filter
            .kinds
            .as_ref()
            .map(|kinds| kinds.contains(&entry.dialog.kind))
            .unwrap_or(true);
        browser_ok && owner_ok && kinds_ok
    }

    pub fn discard_browser_dialogs(&mut self, filter: &BrowserDialogStoreFilter, now: f64) {
        let matching: Vec<String> = self
            .entries
            .iter()
            .filter(|entry| Self::matches(entry, filter))
            .map(|entry| entry.dialog.dialog_id.clone())
            .collect();
        for dialog_id in matching {
            self.settle(&dialog_id, "cancelled", now);
        }
    }

    pub fn sync_browser_dialog_control(&mut self, now: f64) {
        let controls = self.agent_controls.clone();
        for entry in &mut self.entries {
            if !entry.agent_seen && controls(&entry.dialog.browser_id) {
                entry.agent_seen = true;
            }
        }
        self.drop_lingering(|dialog| !controls(&dialog.browser_id));
        let browser_ids: Vec<String> = self.histories.iter().map(|(id, _)| id.clone()).collect();
        for browser_id in browser_ids {
            self.history_for(&browser_id, false);
        }
        let deferred_ids: Vec<String> = self
            .deferred_events
            .iter()
            .map(|(id, _)| id.clone())
            .collect();
        for browser_id in deferred_ids {
            self.flush_deferred_events(&browser_id);
        }
    }

    fn flush_deferred_events(&mut self, browser_id: &str) {
        if !(self.agent_controls)(browser_id) {
            return;
        }
        let Some(records) = map_vec_remove(&mut self.deferred_events, browser_id) else {
            return;
        };
        for record in records {
            self.append_record(browser_id, &record.draft, record.reminded);
        }
    }

    pub fn record_browser_dialog_event(
        &mut self,
        browser_id: &str,
        event: &BrowserDialogStoreEvent,
        deferred: bool,
        now: f64,
    ) {
        let controlled = (self.agent_controls)(browser_id);
        if !controlled && !deferred {
            return;
        }
        let record = BrowserDialogRecordDraft {
            kind: event.kind.clone(),
            origin: clip(&event.origin, 2048),
            message: event
                .message
                .as_ref()
                .filter(|message| !message.is_empty())
                .map(|message| clip(message, BROWSER_DIALOG_RECORD_MESSAGE_MAX)),
            text: None,
            outcome: event.outcome.clone().unwrap_or_else(|| "blocked".to_string()),
            answerer: "auto".to_string(),
            opened_at: now,
            settled_at: now,
            files: record_files(event.files.as_ref()),
            download_id: event.download_id.clone(),
        };
        self.deliver_record(browser_id, &record);
    }

    fn deliver_record(&mut self, browser_id: &str, record: &BrowserDialogRecordDraft) {
        if !(self.browser_open)(browser_id) {
            return;
        }
        if (self.agent_controls)(browser_id) {
            self.append_record(browser_id, record, false);
            return;
        }
        let list = map_vec_entry_mut(&mut self.deferred_events, browser_id);
        list.push(DeferredRecord { draft: record.clone(), reminded: false });
        if list.len() > BROWSER_DIALOG_HISTORY_MAX {
            let excess = list.len() - BROWSER_DIALOG_HISTORY_MAX;
            list.drain(0..excess);
        }
        while self.deferred_events.len() > MAX_HISTORY_BROWSERS {
            self.deferred_events.remove(0);
        }
    }

    pub fn list_browser_dialog_history(&self, browser_id: &str) -> Vec<BrowserDialogRecord> {
        map_vec_get(&self.histories.iter().map(|(id, h)| (id.clone(), h.records.iter().map(|i| i.record.clone()).collect::<Vec<_>>())).collect::<Vec<_>>(), browser_id)
            .map(|records| records.iter().map(copy_record).collect())
            .unwrap_or_default()
    }

    pub fn get_browser_dialog_record(&self, browser_id: &str, record_id: &str) -> Option<BrowserDialogRecord> {
        let history = &self.histories.iter().find(|(id, _)| id == browser_id)?.1;
        history
            .records
            .iter()
            .find(|item| item.record.id == record_id)
            .map(|item| copy_record(&item.record))
    }

    pub fn take_browser_dialog_records(
        &mut self,
        browser_id: &str,
        fits: &mut dyn FnMut(&BrowserDialogRecord) -> bool,
        now: f64,
    ) -> Vec<BrowserDialogRecord> {
        self.flush_deferred_events(browser_id);
        let mut taken = Vec::new();
        loop {
            let next = self
                .carried_records
                .iter()
                .find(|(id, _)| id == browser_id)
                .and_then(|(_, list)| list.first().cloned());
            let Some(draft) = next else {
                break;
            };
            let record = delivered_draft(&draft).into_record(format!("carried-{}", uuid_v4_string()));
            if !fits(&record) {
                return taken;
            }
            if let Some(carried) = self
                .carried_records
                .iter_mut()
                .find(|(id, _)| id == browser_id)
                .map(|(_, list)| list)
            {
                carried.remove(0);
            }
            taken.push(record);
        }
        self.carried_records.retain(|(id, list)| !(id == browser_id && list.is_empty()));
        let Some(ix) = self.history_index(browser_id) else {
            return taken;
        };
        let fresh: Vec<HistoryItem> = {
            let history = &self.histories[ix].1;
            let mut fresh: Vec<HistoryItem> = history
                .records
                .iter()
                .filter(|item| item.seq > history.delivered)
                .cloned()
                .collect();
            fresh.sort_by_key(|item| item.seq);
            fresh
        };
        for item in fresh {
            if item.reminded {
                self.histories[ix].1.delivered = item.seq;
                continue;
            }
            let record = delivered_draft(&draft_of(&item.record)).into_record(item.record.id.clone());
            if !fits(&record) {
                return taken;
            }
            taken.push(record);
            self.histories[ix].1.delivered = item.seq;
        }
        let delivered = self.record_sequence;
        self.histories[ix].1.delivered = delivered;
        let _ = now;
        taken
    }

    fn has_fresh_records(history: &History) -> bool {
        history
            .records
            .iter()
            .any(|item| item.seq > history.delivered && !item.reminded)
    }

    fn has_fresh_deferred(&self, browser_id: Option<&str>) -> bool {
        let lists = match browser_id {
            Some(id) => vec![
                self.deferred_events
                    .iter()
                    .find(|(key, _)| key == id)
                    .map(|(_, list)| list.iter().any(|record| !record.reminded))
                    .unwrap_or(false),
            ],
            None => self
                .deferred_events
                .iter()
                .map(|(_, list)| list.iter().any(|record| !record.reminded))
                .collect(),
        };
        let carried = match browser_id {
            Some(id) => self.carried_records.iter().any(|(key, _)| key == id),
            None => self.carried_records.iter().any(|(_, list)| !list.is_empty()),
        };
        lists.into_iter().any(|value| value) || carried
    }

    fn remindable(entry: &DialogEntry) -> bool {
        entry.agent_seen
            && !entry.reminded
            && entry.dialog.kind != "download"
            && entry.answering.is_none()
    }

    pub fn has_browser_dialog_reminder(&self) -> bool {
        self.entries.iter().any(Self::remindable)
            || self.has_fresh_deferred(None)
            || self.histories.iter().any(|(_, history)| Self::has_fresh_records(history))
    }

    pub fn take_browser_dialog_reminder(
        &mut self,
        tabs: &BTreeMap<String, String>,
        pending_fits: &mut dyn FnMut(&BrowserPendingDialog) -> Option<BrowserPendingDialog>,
        handled_fits: &mut dyn FnMut(&BrowserDialogRecord) -> bool,
        now: f64,
    ) -> BrowserDialogReminder {
        let mut pending_dialogs = Vec::new();
        let mut handled_dialogs: Vec<(BrowserDialogRecord, String)> = Vec::new();
        let mut more = false;
        let pending = self.list_pending_browser_dialogs(tabs, now);
        for dialog in pending {
            let Some(ix) = self.entry_index(&dialog.dialog_id) else {
                continue;
            };
            if !Self::remindable(&self.entries[ix]) {
                continue;
            }
            let shown = if more { None } else { pending_fits(&dialog) };
            let Some(shown) = shown else {
                more = true;
                continue;
            };
            self.entries[ix].reminded = true;
            pending_dialogs.push(shown);
        }
        for (browser_id, tab_id) in tabs.iter() {
            if more {
                break;
            }
            let records = self.take_browser_dialog_records(
                browser_id,
                &mut |record| handled_fits(record),
                now,
            );
            for record in records {
                handled_dialogs.push((record, tab_id.clone()));
            }
            if self
                .histories
                .iter()
                .find(|(id, _)| id == browser_id)
                .map(|(_, history)| Self::has_fresh_records(history))
                .unwrap_or(false)
            {
                more = true;
                break;
            }
            let deferred: Vec<DeferredRecord> = self
                .deferred_events
                .iter()
                .find(|(id, _)| id == browser_id)
                .map(|(_, list)| list.clone())
                .unwrap_or_default();
            for (index, source) in deferred.iter().enumerate() {
                if source.reminded {
                    continue;
                }
                let record = delivered_draft(&source.draft).into_record(format!("deferred-{index}"));
                if !handled_fits(&record) {
                    more = true;
                    break;
                }
                if let Some(list) = self
                    .deferred_events
                    .iter_mut()
                    .find(|(id, _)| id == browser_id)
                    .map(|(_, list)| list)
                {
                    if let Some(item) = list.get_mut(index) {
                        item.reminded = true;
                    }
                }
                handled_dialogs.push((record, tab_id.clone()));
            }
        }
        handled_dialogs.sort_by(|a, b| {
            a.0.settled_at
                .partial_cmp(&b.0.settled_at)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        BrowserDialogReminder { pending_dialogs, handled_dialogs, more }
    }

    pub fn forget_browser_dialog_session(&mut self, browser_ids: &[String], now: f64) {
        let forgotten: Vec<&str> = browser_ids.iter().map(String::as_str).collect();
        for entry in &mut self.entries {
            if forgotten.contains(&entry.dialog.browser_id.as_str()) {
                entry.agent_seen = false;
                entry.reminded = false;
            }
        }
        self.drop_lingering(|dialog| forgotten.contains(&dialog.browser_id.as_str()));
        for browser_id in browser_ids {
            self.notices.retain(|(id, _)| id != browser_id);
            self.deferred_events.retain(|(id, _)| id != browser_id);
            self.carried_records.retain(|(id, _)| id != browser_id);
            let existed = self.history_index(browser_id).map(|ix| self.histories.remove(ix)).is_some();
            if existed {
                self.notify_history(browser_id);
            }
        }
        self.publish_browser_dialogs();
        let _ = now;
    }

    fn patched_draft(
        draft: &BrowserDialogRecordDraft,
        patch: &BrowserDownloadRecordPatch,
        now: f64,
    ) -> BrowserDialogRecordDraft {
        let files = match &patch.path {
            None => draft.files.clone(),
            Some(None) => None,
            Some(Some(path)) => Some(vec![clip(path, BROWSER_PAGE_DIALOG_MESSAGE_MAX)]),
        };
        let mut out = draft.clone();
        out.files = files;
        if let Some(outcome) = &patch.outcome {
            out.outcome = outcome.clone();
        }
        out.settled_at = now;
        out
    }

    pub fn update_browser_download_record(
        &mut self,
        download_id: &str,
        patch: &BrowserDownloadRecordPatch,
        now: f64,
    ) -> bool {
        let mut found = false;
        for (_, records) in self.deferred_events.iter_mut() {
            for record in records.iter_mut() {
                if record.draft.download_id.as_deref() == Some(download_id) {
                    record.draft = Self::patched_draft(&record.draft, patch, now);
                    found = true;
                }
            }
        }
        for (_, records) in self.carried_records.iter_mut() {
            for record in records.iter_mut() {
                if record.download_id.as_deref() == Some(download_id) {
                    *record = Self::patched_draft(record, patch, now);
                    found = true;
                }
            }
        }
        for ix in 0..self.histories.len() {
            let browser_id = self.histories[ix].0.clone();
            let mut changed = false;
            let mut sequence = self.record_sequence;
            let history = &mut self.histories[ix].1;
            for item in history.records.iter_mut() {
                if item.record.download_id.as_deref() != Some(download_id) {
                    continue;
                }
                let base = draft_of(&item.record);
                let patched = Self::patched_draft(&base, patch, now);
                let id = item.record.id.clone();
                item.record = patched.into_record(id);
                sequence += 1;
                item.seq = sequence;
                item.reminded = false;
                changed = true;
            }
            self.record_sequence = sequence;
            if changed {
                self.notify_history(&browser_id);
                found = true;
            }
        }
        found
    }

    pub fn on_browser_dialog_history(&mut self, listener: Rc<dyn Fn(&str)>) -> u64 {
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        self.history_listeners.push((id, listener));
        id
    }

    pub fn remove_browser_dialog_history_listener(&mut self, id: u64) -> bool {
        let before = self.history_listeners.len();
        self.history_listeners.retain(|(listener_id, _)| *listener_id != id);
        self.history_listeners.len() != before
    }

    pub fn on_browser_dialog_opened(
        &mut self,
        browser_id: &str,
        listener: Rc<dyn Fn(&BrowserPageDialog)>,
    ) -> u64 {
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        let entry = if let Some(existing) = self.open_listeners.iter_mut().find(|(key, _)| key == browser_id) {
            &mut existing.1
        } else {
            self.open_listeners.push((browser_id.to_string(), Vec::new()));
            &mut self.open_listeners.last_mut().unwrap().1
        };
        entry.push((id, listener));
        id
    }

    pub fn remove_browser_dialog_opened_listener(&mut self, browser_id: &str, id: u64) -> bool {
        let Some(ix) = self.open_listeners.iter().position(|(key, _)| key == browser_id) else {
            return false;
        };
        let before = self.open_listeners[ix].1.len();
        self.open_listeners[ix].1.retain(|(listener_id, _)| *listener_id != id);
        let removed = self.open_listeners[ix].1.len() != before;
        if self.open_listeners[ix].1.is_empty() {
            self.open_listeners.remove(ix);
        }
        removed
    }

    pub fn push_browser_notice(&mut self, browser_id: &str, message: &str) {
        if !(self.browser_open)(browser_id) {
            return;
        }
        let text = clip(message, NOTICE_MAX);
        if let Some((_, queue)) = self.notices.iter_mut().find(|(id, _)| id == browser_id) {
            if queue.last() == Some(&text) {
                return;
            }
            queue.push(text);
            if queue.len() > MAX_NOTICES {
                let excess = queue.len() - MAX_NOTICES;
                queue.drain(0..excess);
            }
        } else {
            self.notices.push((browser_id.to_string(), vec![text]));
        }
    }

    pub fn push_agent_browser_notice(
        &mut self,
        browser_id: Option<&str>,
        message: &str,
        event: Option<&BrowserDialogStoreEvent>,
        now: f64,
    ) {
        let Some(browser_id) = browser_id else {
            return;
        };
        if !(self.agent_controls)(browser_id) {
            return;
        }
        self.push_browser_notice(browser_id, message);
        if let Some(event) = event {
            self.record_browser_dialog_event(browser_id, event, false, now);
        }
    }

    pub fn has_pending_browser_events(&self) -> bool {
        if !self.notices.is_empty()
            || self.has_fresh_deferred(None)
            || self.entries.iter().any(|entry| entry.dialog.kind != "download")
        {
            return true;
        }
        self.histories.iter().any(|(_, history)| Self::has_fresh_records(history))
    }

    pub fn take_browser_notices(
        &mut self,
        browser_id: &str,
        fits: &mut dyn FnMut(&str) -> bool,
    ) -> Vec<String> {
        let Some(ix) = self.notices.iter().position(|(id, _)| id == browser_id) else {
            return Vec::new();
        };
        let queue = self.notices[ix].1.clone();
        let mut count = 0;
        while count < queue.len() && fits(&queue[count]) {
            count += 1;
        }
        if count == queue.len() {
            self.notices.remove(ix);
        } else {
            self.notices[ix].1 = queue[count..].to_vec();
        }
        queue[..count].to_vec()
    }

    pub fn has_queued_browser_events(&self, browser_id: &str) -> bool {
        let has_history = self
            .histories
            .iter()
            .find(|(id, _)| id == browser_id)
            .map(|(_, history)| Self::has_fresh_records(history))
            .unwrap_or(false);
        self.notices.iter().any(|(id, _)| id == browser_id)
            || self.carried_records.iter().any(|(id, _)| id == browser_id)
            || has_history
    }

    pub fn forget_browser_events(&mut self, browser_id: &str, now: f64) {
        let filter = BrowserDialogStoreFilter { browser_id: Some(browser_id.to_string()), ..Default::default() };
        self.discard_browser_dialogs(&filter, now);
        self.drop_lingering(|dialog| dialog.browser_id == browser_id);
        self.publish_browser_dialogs();
        self.notices.retain(|(id, _)| id != browser_id);
        self.histories.retain(|(id, _)| id != browser_id);
        self.deferred_events.retain(|(id, _)| id != browser_id);
        self.carried_records.retain(|(id, _)| id != browser_id);
    }

    pub fn reset_browser_dialogs_for_test(&mut self) {
        self.entries.clear();
        self.lingering.clear();
        self.notices.clear();
        self.histories.clear();
        self.deferred_events.clear();
        self.carried_records.clear();
        self.open_listeners.clear();
        self.pending_downloads.clear();
        self.completed_downloads.clear();
    }
}

#[cfg(test)]
mod store_tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::{BTreeMap, HashSet};

    struct Harness {
        store: BrowserDialogStore,
        controlled: Rc<RefCell<HashSet<String>>>,
        published: Rc<RefCell<Vec<Vec<BrowserPageDialog>>>>,
        session: Rc<RefCell<Option<String>>>,
        user_answered: Rc<RefCell<Vec<String>>>,
        browser_open: Rc<RefCell<HashSet<String>>>,
    }

    impl Harness {
        fn new() -> Self {
            let controlled = Rc::new(RefCell::new(HashSet::new()));
            let published = Rc::new(RefCell::new(Vec::new()));
            let session = Rc::new(RefCell::new(None));
            let user_answered = Rc::new(RefCell::new(Vec::new()));
            let browser_open = Rc::new(RefCell::new(HashSet::from(["browser-1".to_string(), "browser-2".to_string()])));
            let mut store = BrowserDialogStore::new();
            let c = controlled.clone();
            let p = published.clone();
            let s = session.clone();
            let u = user_answered.clone();
            let o = browser_open.clone();
            store.configure_browser_dialogs(BrowserDialogStoreOptions {
                is_agent_controlled: Some(Rc::new(move |id| c.borrow().contains(id))),
                control_session: Some(Rc::new(move |_| s.borrow().clone())),
                is_browser_open: Some(Rc::new(move |id| o.borrow().contains(id))),
                publish: Some(Rc::new(move |dialogs| p.borrow_mut().push(dialogs))),
                on_user_answer: Some(Rc::new(move |id| u.borrow_mut().push(id))),
            });
            Self { store, controlled, published, session, user_answered, browser_open }
        }

        fn set_controlled(&self, browser_id: &str, on: bool) {
            if on {
                self.controlled.borrow_mut().insert(browser_id.to_string());
            } else {
                self.controlled.borrow_mut().remove(browser_id);
            }
        }

        fn set_session(&self, session: Option<&str>) {
            *self.session.borrow_mut() = session.map(str::to_string);
        }

        fn last_published(&self) -> Vec<BrowserPageDialog> {
            self.published.borrow().last().cloned().unwrap_or_default()
        }
    }

    fn silent_answer() -> BrowserDialogOnAnswer {
        Rc::new(RefCell::new(
            |_: Option<&BrowserDialogStoreAnswer>| Ok(BrowserDialogAnswerOutcome::Done(None)),
        ))
    }

    fn pending_answer() -> BrowserDialogOnAnswer {
        Rc::new(RefCell::new(
            |_: Option<&BrowserDialogStoreAnswer>| Ok(BrowserDialogAnswerOutcome::Pending),
        ))
    }

    fn failing_answer(message: &str) -> BrowserDialogOnAnswer {
        let message = message.to_string();
        Rc::new(RefCell::new(
            move |_: Option<&BrowserDialogStoreAnswer>| Err(message.clone()),
        ))
    }

    fn recording_answer() -> (Rc<RefCell<Vec<Option<BrowserDialogStoreAnswer>>>>, BrowserDialogOnAnswer) {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_clone = seen.clone();
        let callback: BrowserDialogOnAnswer = Rc::new(RefCell::new(
            move |answer: Option<&BrowserDialogStoreAnswer>| {
                seen_clone.borrow_mut().push(answer.cloned());
                Ok(BrowserDialogAnswerOutcome::Done(None))
            },
        ));
        (seen, callback)
    }

    fn input(browser_id: &str, kind: &str) -> BrowserDialogStoreInput {
        BrowserDialogStoreInput {
            browser_id: browser_id.to_string(),
            kind: kind.to_string(),
            origin: "https://example.test".to_string(),
            message: None,
            default_value: None,
            accept: None,
            multiple: None,
            files: None,
            target: None,
            repeat: None,
            owner: None,
            parent_dialog_id: None,
            user_only: false,
            timeout_ms: None,
            download: None,
            on_answer: silent_answer(),
        }
    }

    fn response(accept: bool) -> BrowserDialogResponse {
        BrowserDialogResponse { accept, files: None, text: None }
    }

    #[core::prelude::v1::test]
    fn lists_an_open_dialog_publishes_it_and_settles_it_once() {
        let mut h = Harness::new();
        let (seen, on_answer) = recording_answer();
        let mut dialog = input("browser-1", "confirm");
        dialog.message = Some("Delete?".to_string());
        dialog.on_answer = on_answer;
        let dialog_id = h.store.open_browser_dialog(dialog, 0.0).unwrap();
        let listed = h.store.list_browser_dialogs(Some("browser-1"));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].dialog_id, dialog_id);
        assert_eq!(listed[0].message, "Delete?");
        assert_eq!(listed[0].answerer, "user");
        assert!(h.store.list_browser_dialogs(Some("browser-2")).is_empty());
        assert_eq!(h.last_published().len(), 1);
        assert!(h.store.has_blocking_browser_dialog("browser-1"));

        assert_eq!(
            h.store.respond_browser_dialog(&dialog_id, &response(true), BrowserDialogAnswerer::User, 1.0).unwrap(),
            BrowserDialogRespondOutcome::Answered
        );
        assert_eq!(seen.borrow().len(), 1);
        assert_eq!(seen.borrow()[0].as_ref().unwrap().by, BrowserDialogAnswerer::User);
        assert!(h.store.list_browser_dialogs(None).is_empty());
        assert!(h.last_published().is_empty());
        assert_eq!(
            h.store.respond_browser_dialog(&dialog_id, &response(false), BrowserDialogAnswerer::User, 2.0).unwrap(),
            BrowserDialogRespondOutcome::NotFound
        );
        assert_eq!(seen.borrow().len(), 1);
    }

    #[core::prelude::v1::test]
    fn marks_who_is_answering_from_the_current_control() {
        let mut h = Harness::new();
        h.store.open_browser_dialog(input("browser-1", "alert"), 0.0).unwrap();
        assert_eq!(h.store.list_browser_dialogs(Some("browser-1"))[0].answerer, "user");
        h.set_controlled("browser-1", true);
        assert_eq!(h.store.list_browser_dialogs(Some("browser-1"))[0].answerer, "agent");
        let mut upload = input("browser-1", "upload");
        upload.files = Some(vec!["/tmp/a.txt".to_string()]);
        upload.user_only = true;
        h.store.open_browser_dialog(upload, 0.0).unwrap();
        let answerers: Vec<String> = h.store.list_browser_dialogs(Some("browser-1")).into_iter().map(|dialog| dialog.answerer).collect();
        assert_eq!(answerers, vec!["agent".to_string(), "user".to_string()]);
    }

    #[core::prelude::v1::test]
    fn keeps_user_only_dialogs_away_from_the_agent() {
        let mut h = Harness::new();
        let (seen, on_answer) = recording_answer();
        let mut dialog = input("browser-1", "upload");
        dialog.user_only = true;
        dialog.on_answer = on_answer;
        let dialog_id = h.store.open_browser_dialog(dialog, 0.0).unwrap();
        assert_eq!(
            h.store.respond_browser_dialog(&dialog_id, &response(true), BrowserDialogAnswerer::Agent, 1.0).unwrap(),
            BrowserDialogRespondOutcome::UserOnly
        );
        assert!(seen.borrow().is_empty());
        assert_eq!(
            h.store.respond_browser_dialog(&dialog_id, &response(false), BrowserDialogAnswerer::User, 2.0).unwrap(),
            BrowserDialogRespondOutcome::Answered
        );
        assert_eq!(seen.borrow()[0].as_ref().unwrap().by, BrowserDialogAnswerer::User);
    }

    #[core::prelude::v1::test]
    fn cancels_with_a_null_answer_and_discards_silently() {
        let mut h = Harness::new();
        let (first, first_cb) = recording_answer();
        let (second, second_cb) = recording_answer();
        let (third, third_cb) = recording_answer();
        let mut a = input("browser-1", "file");
        a.owner = Some(7);
        a.on_answer = first_cb;
        let first_id = h.store.open_browser_dialog(a, 0.0).unwrap();
        let mut b = input("browser-1", "beforeunload");
        b.owner = Some(7);
        b.on_answer = second_cb;
        h.store.open_browser_dialog(b, 0.0).unwrap();
        let mut c = input("browser-2", "alert");
        c.on_answer = third_cb;
        h.store.open_browser_dialog(c, 0.0).unwrap();

        assert!(h.store.cancel_browser_dialog(&first_id, 1.0));
        assert!(!h.store.cancel_browser_dialog(&first_id, 1.0));
        assert_eq!(first.borrow().len(), 1);
        assert!(first.borrow()[0].is_none());
        let filter = BrowserDialogStoreFilter {
            owner: Some(7),
            kinds: Some(vec!["beforeunload".to_string()]),
            ..Default::default()
        };
        assert_eq!(h.store.cancel_browser_dialogs(&filter, 2.0), 1);
        assert_eq!(second.borrow().len(), 1);
        h.store.discard_browser_dialogs(
            &BrowserDialogStoreFilter { browser_id: Some("browser-2".to_string()), ..Default::default() },
            3.0,
        );
        assert!(third.borrow().is_empty());
        assert!(h.store.list_browser_dialogs(None).is_empty());
    }

    #[core::prelude::v1::test]
    fn times_out_a_dialog_as_a_cancellation() {
        let mut h = Harness::new();
        let (seen, on_answer) = recording_answer();
        let mut dialog = input("browser-1", "file");
        dialog.timeout_ms = Some(1000.0);
        dialog.on_answer = on_answer;
        h.store.open_browser_dialog(dialog, 0.0).unwrap();
        h.store.tick(999.0);
        assert_eq!(h.store.list_browser_dialogs(None).len(), 1);
        h.store.tick(1000.0);
        assert_eq!(seen.borrow().len(), 1);
        assert!(seen.borrow()[0].is_none());
        assert!(h.store.list_browser_dialogs(None).is_empty());
    }

    #[core::prelude::v1::test]
    fn notifies_open_listeners_until_they_unsubscribe() {
        let mut h = Harness::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_clone = seen.clone();
        let listener_id = h.store.on_browser_dialog_opened(
            "browser-1",
            Rc::new(move |dialog| seen_clone.borrow_mut().push(dialog.clone())),
        );
        h.store.open_browser_dialog(input("browser-2", "alert"), 0.0).unwrap();
        let mut dialog = input("browser-1", "alert");
        dialog.message = Some("Hi".to_string());
        h.store.open_browser_dialog(dialog, 0.0).unwrap();
        assert_eq!(seen.borrow().len(), 1);
        assert_eq!(seen.borrow()[0].message, "Hi");
        assert!(h.store.remove_browser_dialog_opened_listener("browser-1", listener_id));
        h.store.open_browser_dialog(input("browser-1", "alert"), 0.0).unwrap();
        assert_eq!(seen.borrow().len(), 1);
    }

    #[core::prelude::v1::test]
    fn bounds_long_page_messages() {
        let mut h = Harness::new();
        let mut dialog = input("browser-1", "alert");
        dialog.message = Some("x".repeat(10_000));
        h.store.open_browser_dialog(dialog, 0.0).unwrap();
        let message = &h.store.list_browser_dialogs(None)[0].message;
        assert!(message.encode_utf16().count() <= BROWSER_PAGE_DIALOG_MESSAGE_MAX);
        assert!(message.ends_with('…'));
    }

    #[core::prelude::v1::test]
    fn queues_notices_per_tab_drops_repeats_and_gates_agent_notices() {
        let mut h = Harness::new();
        h.store.push_browser_notice("browser-1", "one");
        h.store.push_browser_notice("browser-1", "one");
        h.store.push_agent_browser_notice(Some("browser-1"), "ignored", None, 0.0);
        h.set_controlled("browser-1", true);
        h.store.push_agent_browser_notice(Some("browser-1"), "two", None, 0.0);
        h.store.push_agent_browser_notice(None, "lost", None, 0.0);
        assert_eq!(
            h.store.take_browser_notices("browser-1", &mut |_| true),
            vec!["one".to_string(), "two".to_string()]
        );
        assert!(h.store.take_browser_notices("browser-1", &mut |_| true).is_empty());
    }

    #[core::prelude::v1::test]
    fn records_agent_controlled_dialogs_with_outcomes_answerers_and_files() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let confirm = h.store.open_browser_dialog({
            let mut d = input("browser-1", "confirm");
            d.message = Some("Delete?".to_string());
            d
        }, 0.0).unwrap();
        let leave = h.store.open_browser_dialog(input("browser-1", "beforeunload"), 0.0).unwrap();
        let file = h.store.open_browser_dialog(input("browser-1", "file"), 0.0).unwrap();
        h.store.respond_browser_dialog(&confirm, &response(false), BrowserDialogAnswerer::Agent, 1.0).unwrap();
        h.store.respond_browser_dialog(&leave, &response(true), BrowserDialogAnswerer::User, 2.0).unwrap();
        h.store.respond_browser_dialog(
            &file,
            &BrowserDialogResponse { accept: true, files: Some(vec!["/tmp/a.pdf".to_string()]), text: None },
            BrowserDialogAnswerer::Agent,
            3.0,
        )
        .unwrap();
        let history = h.store.list_browser_dialog_history("browser-1");
        assert_eq!(history.len(), 3);
        assert_eq!(history[0].kind, "confirm");
        assert_eq!(history[0].outcome, "dismissed");
        assert_eq!(history[0].answerer, "agent");
        assert_eq!(history[1].kind, "beforeunload");
        assert_eq!(history[1].outcome, "left");
        assert_eq!(history[1].answerer, "user");
        assert_eq!(history[2].kind, "file");
        assert_eq!(history[2].outcome, "uploaded");
        assert_eq!(history[2].files, Some(vec!["/tmp/a.pdf".to_string()]));
        assert!(history[0].settled_at >= history[0].opened_at);
    }

    #[core::prelude::v1::test]
    fn records_leaves_the_app_cannot_replay_as_accepted() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let form = h.store.open_browser_dialog({
            let mut d = input("browser-1", "beforeunload");
            d.target = Some("https://a.test/submit".to_string());
            d.repeat = Some("form".to_string());
            d
        }, 0.0).unwrap();
        h.store.respond_browser_dialog(&form, &response(true), BrowserDialogAnswerer::Agent, 1.0).unwrap();
        let action = h.store.open_browser_dialog({
            let mut d = input("browser-1", "beforeunload");
            d.repeat = Some("action".to_string());
            d
        }, 0.0).unwrap();
        h.store.respond_browser_dialog(&action, &response(true), BrowserDialogAnswerer::User, 2.0).unwrap();
        let replayed = h.store.open_browser_dialog({
            let mut d = input("browser-1", "beforeunload");
            d.target = Some("https://a.test/next".to_string());
            d
        }, 0.0).unwrap();
        h.store.respond_browser_dialog(&replayed, &response(true), BrowserDialogAnswerer::Agent, 3.0).unwrap();
        let outcomes: Vec<String> = h.store.list_browser_dialog_history("browser-1").into_iter().map(|r| r.outcome).collect();
        assert_eq!(outcomes, vec!["accepted".to_string(), "accepted".to_string(), "left".to_string()]);
    }

    #[core::prelude::v1::test]
    fn app_only_notices_do_not_block_the_page() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let mut notice = input("browser-1", "alert");
        notice.user_only = true;
        notice.message = Some("Picker cancelled".to_string());
        h.store.open_browser_dialog(notice, 0.0).unwrap();
        assert!(!h.store.has_blocking_browser_dialog("browser-1"));
        assert!(h.store.blocking_browser_dialogs("browser-1").is_empty());
        h.store.open_browser_dialog({
            let mut d = input("browser-1", "alert");
            d.message = Some("Hi".to_string());
            d
        }, 0.0).unwrap();
        assert_eq!(h.store.blocking_browser_dialogs("browser-1").len(), 1);
    }

    #[core::prelude::v1::test]
    fn pending_answers_keep_dialogs_gated_until_completed() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let mut dialog = input("browser-1", "file");
        dialog.timeout_ms = Some(1000.0);
        dialog.on_answer = pending_answer();
        let dialog_id = h.store.open_browser_dialog(dialog, 0.0).unwrap();
        let answer = BrowserDialogResponse { accept: true, files: Some(vec!["/x/a.txt".to_string()]), text: None };
        assert_eq!(
            h.store.respond_browser_dialog(&dialog_id, &answer, BrowserDialogAnswerer::User, 10.0).unwrap(),
            BrowserDialogRespondOutcome::Pending
        );
        assert_eq!(
            h.store.answering_browser_dialog("browser-1").unwrap(),
            BrowserDialogAnswering { dialog_id: dialog_id.clone(), kind: "file".to_string(), by: "user".to_string() }
        );
        assert!(h.store.list_browser_dialogs(Some("browser-1")).is_empty());
        let tabs = BTreeMap::from([("browser-1".to_string(), "tab-1".to_string())]);
        assert!(h.store.list_pending_browser_dialogs(&tabs, 20.0).is_empty());
        assert_eq!(
            h.store.respond_browser_dialog(&dialog_id, &response(false), BrowserDialogAnswerer::Agent, 30.0).unwrap(),
            BrowserDialogRespondOutcome::NotFound
        );
        h.store.tick(2000.0);
        assert!(h.store.answering_browser_dialog("browser-1").is_some());
        assert!(h.store.list_browser_dialog_history("browser-1").is_empty());
        assert!(h.store.complete_browser_dialog_answer(&dialog_id, None, 40.0));
        assert!(h.store.answering_browser_dialog("browser-1").is_none());
        let history = h.store.list_browser_dialog_history("browser-1");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].outcome, "uploaded");
        assert_eq!(history[0].files, Some(vec!["/x/a.txt".to_string()]));
    }

    #[core::prelude::v1::test]
    fn a_failed_answer_records_cancelled_and_pushes_a_notice() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let mut dialog = input("browser-1", "file");
        dialog.origin = "https://a.test".to_string();
        dialog.on_answer = failing_answer("node detached");
        let dialog_id = h.store.open_browser_dialog(dialog, 0.0).unwrap();
        let error = h
            .store
            .respond_browser_dialog(&dialog_id, &response(true), BrowserDialogAnswerer::User, 1.0)
            .unwrap_err();
        assert_eq!(error, "node detached");
        assert!(h.store.answering_browser_dialog("browser-1").is_none());
        let history = h.store.list_browser_dialog_history("browser-1");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].outcome, "cancelled");
        let notices = h.store.take_browser_notices("browser-1", &mut |_| true);
        assert_eq!(notices.len(), 1);
        assert!(notices[0].contains("node detached"));
    }

    #[core::prelude::v1::test]
    fn records_timeouts_page_cancellations_and_blocked_actions_as_automatic() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let mut file = input("browser-1", "file");
        file.timeout_ms = Some(1000.0);
        h.store.open_browser_dialog(file, 0.0).unwrap();
        let mut alert = input("browser-1", "alert");
        alert.origin = "https://a.test".to_string();
        alert.message = Some("x".repeat(5000));
        alert.owner = Some(3);
        h.store.open_browser_dialog(alert, 0.0).unwrap();
        h.store.tick(1000.0);
        h.store.discard_browser_dialogs(
            &BrowserDialogStoreFilter { owner: Some(3), ..Default::default() },
            1000.0,
        );
        h.store.push_agent_browser_notice(
            Some("browser-1"),
            "mailto blocked",
            Some(&BrowserDialogStoreEvent {
                kind: "external-app".to_string(),
                origin: "https://a.test".to_string(),
                message: Some("mailto:a@b.test".to_string()),
                ..Default::default()
            }),
            1000.0,
        );
        let history = h.store.list_browser_dialog_history("browser-1");
        let summary: Vec<(String, String, String)> = history
            .iter()
            .map(|record| (record.kind.clone(), record.outcome.clone(), record.answerer.clone()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("file".to_string(), "timed-out".to_string(), "auto".to_string()),
                ("alert".to_string(), "cancelled".to_string(), "auto".to_string()),
                ("external-app".to_string(), "blocked".to_string(), "auto".to_string()),
            ]
        );
        assert!(history[1].message.as_ref().unwrap().encode_utf16().count() <= 512);
    }

    #[core::prelude::v1::test]
    fn download_timeout_waits_for_the_download_outcome() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let mut dialog = input("browser-1", "download");
        dialog.origin = "https://a.test".to_string();
        dialog.message = Some("a.zip".to_string());
        dialog.files = Some(vec!["/d/a.zip".to_string()]);
        dialog.user_only = true;
        dialog.timeout_ms = Some(1000.0);
        dialog.download = Some(BrowserDialogDownload { id: "download-1".to_string() });
        let (seen, on_answer) = recording_answer();
        dialog.on_answer = on_answer;
        h.store.open_browser_dialog(dialog, 0.0).unwrap();
        h.store.tick(1000.0);
        assert_eq!(seen.borrow().len(), 1);
        assert!(seen.borrow()[0].is_none());
        assert!(h.store.list_browser_dialogs(None).is_empty());
        assert!(h.store.list_browser_dialog_history("browser-1").is_empty());
        h.store.complete_browser_download("download-1", false, 1100.0);
        let history = h.store.list_browser_dialog_history("browser-1");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].kind, "download");
        assert_eq!(history[0].outcome, "cancelled");
        assert_eq!(history[0].answerer, "auto");
        assert_eq!(history[0].download_id.as_deref(), Some("download-1"));
        assert_eq!(history[0].files, None);

        let mut completed = input("browser-1", "download");
        completed.files = Some(vec!["/d/b.zip".to_string()]);
        completed.user_only = true;
        completed.timeout_ms = Some(1000.0);
        completed.download = Some(BrowserDialogDownload { id: "download-2".to_string() });
        h.store.open_browser_dialog(completed, 2000.0).unwrap();
        h.store.tick(3000.0);
        h.store.complete_browser_download("download-2", true, 3100.0);
        let history = h.store.list_browser_dialog_history("browser-1");
        assert_eq!(history[1].outcome, "saved");
        assert_eq!(history[1].files, Some(vec!["/d/b.zip".to_string()]));
    }

    #[core::prelude::v1::test]
    fn dialogs_the_agent_never_saw_stay_out_of_history() {
        let mut h = Harness::new();
        let dialog_id = h.store.open_browser_dialog(input("browser-1", "alert"), 0.0).unwrap();
        h.store.respond_browser_dialog(&dialog_id, &response(true), BrowserDialogAnswerer::User, 1.0).unwrap();
        h.store.record_browser_dialog_event(
            "browser-1",
            &BrowserDialogStoreEvent { kind: "print".to_string(), origin: String::new(), ..Default::default() },
            false,
            1.0,
        );
        assert!(h.store.list_browser_dialog_history("browser-1").is_empty());
    }

    #[core::prelude::v1::test]
    fn a_dialog_answered_after_control_ended_is_queued_for_the_next_session() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let dialog_id = h.store.open_browser_dialog(input("browser-1", "confirm"), 0.0).unwrap();
        h.set_controlled("browser-1", false);
        h.set_session(None);
        h.store.sync_browser_dialog_control(1.0);
        h.store.respond_browser_dialog(&dialog_id, &response(true), BrowserDialogAnswerer::User, 2.0).unwrap();
        assert!(h.store.list_browser_dialog_history("browser-1").is_empty());
        h.set_controlled("browser-1", true);
        h.set_session(Some("session-1:turn-2"));
        h.store.sync_browser_dialog_control(3.0);
        let history = h.store.list_browser_dialog_history("browser-1");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].outcome, "accepted");
        assert_eq!(history[0].answerer, "user");
    }

    #[core::prelude::v1::test]
    fn shares_prompt_text_only_for_dialogs_opened_under_control() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let prompt = h.store.open_browser_dialog({
            let mut d = input("browser-1", "prompt");
            d.message = Some("Name?".to_string());
            d.default_value = Some("Ada".to_string());
            d
        }, 0.0).unwrap();
        h.store
            .respond_browser_dialog(
                &prompt,
                &BrowserDialogResponse { accept: true, files: None, text: Some("Grace".to_string()) },
                BrowserDialogAnswerer::User,
                1.0,
            )
            .unwrap();
        let taken = h.store.take_browser_dialog_records("browser-1", &mut |_| true, 1.0);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].text.as_deref(), Some("Grace"));

        let user_prompt = h.store.open_browser_dialog({
            let mut d = input("browser-1", "prompt");
            d.message = Some("Name?".to_string());
            d
        }, 2.0).unwrap();
        // While control is on, the prompt is still recorded; the text-sharing flag is
        // `openedControlled || answer.by === 'agent'`.
        h.store
            .respond_browser_dialog(
                &user_prompt,
                &BrowserDialogResponse { accept: true, files: None, text: Some("secret".to_string()) },
                BrowserDialogAnswerer::User,
                3.0,
            )
            .unwrap();
        let taken = h.store.take_browser_dialog_records("browser-1", &mut |_| true, 3.0);
        assert_eq!(taken[0].text.as_deref(), Some("secret"));

        h.set_controlled("browser-1", false);
        h.set_session(None);
        h.store.sync_browser_dialog_control(4.0);
        let untracked = h.store.open_browser_dialog({
            let mut d = input("browser-1", "prompt");
            d.message = Some("Name?".to_string());
            d
        }, 5.0).unwrap();
        h.store
            .respond_browser_dialog(
                &untracked,
                &BrowserDialogResponse { accept: true, files: None, text: Some("hidden".to_string()) },
                BrowserDialogAnswerer::User,
                6.0,
            )
            .unwrap();
        h.set_controlled("browser-1", true);
        h.set_session(Some("session-2"));
        h.store.sync_browser_dialog_control(7.0);
        let history = h.store.list_browser_dialog_history("browser-1");
        assert!(history.iter().all(|record| record.text.is_none() || record.kind == "prompt"));
        assert!(!history.iter().any(|record| record.text.as_deref() == Some("hidden")));
    }

    #[core::prelude::v1::test]
    fn caps_history_and_keeps_the_newest_records() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        for index in 0..60 {
            h.store.record_browser_dialog_event(
                "browser-1",
                &BrowserDialogStoreEvent {
                    kind: "print".to_string(),
                    origin: format!("https://{index}.test"),
                    ..Default::default()
                },
                false,
                index as f64,
            );
        }
        let history = h.store.list_browser_dialog_history("browser-1");
        assert_eq!(history.len(), 50);
        assert_eq!(history[0].origin, "https://10.test");
        assert_eq!(history[49].origin, "https://59.test");
    }

    #[core::prelude::v1::test]
    fn session_change_clears_history_and_notifies_listeners() {
        let mut h = Harness::new();
        let changed = Rc::new(RefCell::new(Vec::new()));
        let changed_clone = changed.clone();
        let listener_id = h
            .store
            .on_browser_dialog_history(Rc::new(move |browser| changed_clone.borrow_mut().push(browser.to_string())));
        h.set_session(Some("session-1:turn-1"));
        h.set_controlled("browser-1", true);
        h.store.record_browser_dialog_event(
            "browser-1",
            &BrowserDialogStoreEvent { kind: "print".to_string(), origin: String::new(), ..Default::default() },
            false,
            0.0,
        );
        h.set_controlled("browser-1", false);
        h.set_session(None);
        h.store.sync_browser_dialog_control(1.0);
        assert_eq!(h.store.list_browser_dialog_history("browser-1").len(), 1);
        h.set_controlled("browser-1", true);
        h.set_session(Some("session-1:turn-1"));
        h.store.sync_browser_dialog_control(2.0);
        assert_eq!(h.store.list_browser_dialog_history("browser-1").len(), 1);
        h.set_session(Some("session-1:turn-2"));
        h.store.sync_browser_dialog_control(3.0);
        assert!(h.store.list_browser_dialog_history("browser-1").is_empty());
        assert_eq!(changed.borrow().last().unwrap(), "browser-1");
        assert!(h.store.remove_browser_dialog_history_listener(listener_id));
    }

    #[core::prelude::v1::test]
    fn keeps_records_that_do_not_fit_the_budget_queued_in_order() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        for name in ["a", "b", "c"] {
            h.store.record_browser_dialog_event(
                "browser-1",
                &BrowserDialogStoreEvent {
                    kind: "download".to_string(),
                    origin: "https://a.test".to_string(),
                    message: Some(format!("{name}.zip")),
                    outcome: Some("saved".to_string()),
                    files: Some((0..20).map(|index| format!("/d/{name}{index}.zip")).collect()),
                    download_id: Some(format!("download-{name}")),
                },
                false,
                0.0,
            );
        }
        let mut budget = 1;
        let first = h.store.take_browser_dialog_records("browser-1", &mut |_| {
            budget -= 1;
            budget >= 0
        }, 0.0);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].message.as_deref(), Some("a.zip"));
        assert_eq!(first[0].files.as_ref().unwrap().len(), 8);
        assert!(h.store.has_queued_browser_events("browser-1"));
        let rest = h.store.take_browser_dialog_records("browser-1", &mut |_| true, 0.0);
        let messages: Vec<Option<String>> = rest.into_iter().map(|record| record.message).collect();
        assert_eq!(messages, vec![Some("b.zip".to_string()), Some("c.zip".to_string())]);
        assert!(!h.store.has_queued_browser_events("browser-1"));
    }

    #[core::prelude::v1::test]
    fn delivers_each_record_once_and_again_after_an_update() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        h.store.record_browser_dialog_event(
            "browser-1",
            &BrowserDialogStoreEvent {
                kind: "download".to_string(),
                origin: "https://a.test".to_string(),
                message: Some("a.zip".to_string()),
                outcome: Some("saved".to_string()),
                files: Some(vec!["/d/a.zip".to_string()]),
                download_id: Some("download-1".to_string()),
            },
            false,
            0.0,
        );
        assert!(h.store.has_pending_browser_events());
        let first = h.store.take_browser_dialog_records("browser-1", &mut |_| true, 0.0);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].files, Some(vec!["/d/a.zip".to_string()]));
        assert!(h.store.take_browser_dialog_records("browser-1", &mut |_| true, 0.0).is_empty());
        assert!(!h.store.has_pending_browser_events());
        assert!(h.store.update_browser_download_record(
            "download-1",
            &BrowserDownloadRecordPatch { path: Some(None), outcome: Some("too-large".to_string()) },
            1.0,
        ));
        let updated = h.store.take_browser_dialog_records("browser-1", &mut |_| true, 2.0);
        assert_eq!(updated.len(), 1);
        assert_eq!(updated[0].outcome, "too-large");
        assert_eq!(updated[0].files, None);
        assert_eq!(h.store.list_browser_dialog_history("browser-1").len(), 1);
    }

    #[core::prelude::v1::test]
    fn defers_events_from_an_uncontrolled_tab_for_the_next_control_session() {
        let mut h = Harness::new();
        h.set_session(Some("session-1:turn-1"));
        h.set_controlled("browser-1", true);
        h.store.sync_browser_dialog_control(0.0);
        h.set_controlled("browser-1", false);
        h.store.record_browser_dialog_event(
            "browser-1",
            &BrowserDialogStoreEvent { kind: "print".to_string(), origin: String::new(), ..Default::default() },
            false,
            1.0,
        );
        h.store.record_browser_dialog_event(
            "browser-1",
            &BrowserDialogStoreEvent {
                kind: "download".to_string(),
                origin: "https://a.test".to_string(),
                message: Some("a.zip".to_string()),
                outcome: Some("saved".to_string()),
                files: Some(vec!["/d/a.zip".to_string()]),
                download_id: Some("download-1".to_string()),
            },
            true,
            1.0,
        );
        assert!(h.store.list_browser_dialog_history("browser-1").is_empty());
        assert!(h.store.has_pending_browser_events());
        h.set_controlled("browser-1", true);
        h.set_session(Some("session-1:turn-2"));
        let taken = h.store.take_browser_dialog_records("browser-1", &mut |_| true, 2.0);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].download_id.as_deref(), Some("download-1"));
        assert_eq!(h.store.list_browser_dialog_history("browser-1").len(), 1);
        assert!(!h.store.has_pending_browser_events());
    }

    #[core::prelude::v1::test]
    fn moves_deferred_and_carried_download_records_before_the_next_session_takes_them() {
        let mut h = Harness::new();
        h.set_session(Some("session-1:turn-1"));
        h.set_controlled("browser-1", false);
        h.store.record_browser_dialog_event(
            "browser-1",
            &BrowserDialogStoreEvent {
                kind: "download".to_string(),
                origin: "https://a.test".to_string(),
                message: Some("a.zip".to_string()),
                outcome: Some("saved".to_string()),
                files: Some(vec!["/d/a.zip".to_string()]),
                download_id: Some("download-1".to_string()),
            },
            true,
            0.0,
        );
        assert!(h.store.update_browser_download_record(
            "download-1",
            &BrowserDownloadRecordPatch { path: Some(Some("/moved/a.zip".to_string())), outcome: None },
            1.0,
        ));
        h.set_controlled("browser-1", true);
        h.set_session(Some("session-1:turn-2"));
        let taken = h.store.take_browser_dialog_records("browser-1", &mut |_| true, 2.0);
        assert_eq!(taken[0].files, Some(vec!["/moved/a.zip".to_string()]));
        assert_eq!(
            h.store.list_browser_dialog_history("browser-1")[0].files,
            Some(vec!["/moved/a.zip".to_string()])
        );

        let mut h = Harness::new();
        h.set_session(Some("session-1:turn-1"));
        h.set_controlled("browser-1", true);
        h.store.record_browser_dialog_event(
            "browser-1",
            &BrowserDialogStoreEvent {
                kind: "download".to_string(),
                origin: "https://a.test".to_string(),
                message: Some("a.zip".to_string()),
                outcome: Some("saved".to_string()),
                files: Some(vec!["/d/a.zip".to_string()]),
                download_id: Some("download-1".to_string()),
            },
            false,
            0.0,
        );
        h.set_session(Some("session-2:turn-1"));
        h.store.sync_browser_dialog_control(1.0);
        assert!(h.store.list_browser_dialog_history("browser-1").is_empty());
        assert!(h.store.update_browser_download_record(
            "download-1",
            &BrowserDownloadRecordPatch { path: Some(Some("/moved/a.zip".to_string())), outcome: None },
            2.0,
        ));
        let taken = h.store.take_browser_dialog_records("browser-1", &mut |_| true, 3.0);
        assert_eq!(taken[0].files, Some(vec!["/moved/a.zip".to_string()]));
    }

    #[core::prelude::v1::test]
    fn queues_an_upload_the_user_settles_between_control_sessions() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        h.store.sync_browser_dialog_control(0.0);
        let mut upload = input("browser-1", "upload");
        upload.files = Some(vec!["/x/a.txt".to_string()]);
        upload.user_only = true;
        let upload_id = h.store.open_browser_dialog(upload, 0.0).unwrap();
        assert!(h.store.take_browser_dialog_records("browser-1", &mut |_| true, 0.0).is_empty());
        h.set_controlled("browser-1", false);
        h.set_session(None);
        h.store.sync_browser_dialog_control(1.0);
        h.store.respond_browser_dialog(&upload_id, &response(true), BrowserDialogAnswerer::User, 2.0).unwrap();
        assert!(h.store.has_pending_browser_events());
        h.set_controlled("browser-1", true);
        h.set_session(Some("session-1:turn-2"));
        h.store.sync_browser_dialog_control(3.0);
        let taken = h.store.take_browser_dialog_records("browser-1", &mut |_| true, 3.0);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].kind, "upload");
        assert_eq!(taken[0].outcome, "accepted");
        assert_eq!(taken[0].answerer, "user");
        assert_eq!(taken[0].files, Some(vec!["/x/a.txt".to_string()]));
        assert!(!h.store.has_pending_browser_events());
    }

    #[core::prelude::v1::test]
    fn drops_events_and_notices_for_a_tab_that_is_no_longer_open() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let confirm = h.store.open_browser_dialog(input("browser-1", "confirm"), 0.0).unwrap();
        h.set_controlled("browser-1", false);
        h.browser_open.borrow_mut().remove("browser-1");
        h.store.forget_browser_events("browser-1", 1.0);
        h.store.respond_browser_dialog(&confirm, &response(true), BrowserDialogAnswerer::User, 2.0).unwrap();
        h.store.record_browser_dialog_event(
            "browser-1",
            &BrowserDialogStoreEvent {
                kind: "download".to_string(),
                origin: "https://a.test".to_string(),
                message: Some("a.zip".to_string()),
                outcome: Some("saved".to_string()),
                download_id: Some("download-1".to_string()),
                ..Default::default()
            },
            true,
            2.0,
        );
        h.store.push_browser_notice("browser-1", "Download finished.");
        assert!(!h.store.has_pending_browser_events());
    }

    #[core::prelude::v1::test]
    fn cancels_children_with_the_parent_and_rejects_orphans() {
        let mut h = Harness::new();
        let (parent_seen, parent_cb) = recording_answer();
        let (child_seen, child_cb) = recording_answer();
        let mut parent = input("browser-1", "file");
        parent.owner = Some(9);
        parent.on_answer = parent_cb;
        let parent_id = h.store.open_browser_dialog(parent, 0.0).unwrap();
        let child = |cb: BrowserDialogOnAnswer| {
            let mut d = input("browser-1", "upload");
            d.files = Some(vec!["/x/a.txt".to_string()]);
            d.parent_dialog_id = Some(parent_id.clone());
            d.user_only = true;
            d.on_answer = cb;
            d
        };
        h.store.open_browser_dialog(child(child_cb), 0.0).unwrap();
        let kinds: Vec<String> = h.store.list_browser_dialogs(Some("browser-1")).into_iter().map(|d| d.kind).collect();
        assert_eq!(kinds, vec!["file".to_string(), "upload".to_string()]);
        h.store.discard_browser_dialogs(
            &BrowserDialogStoreFilter {
                owner: Some(9),
                kinds: Some(vec!["upload".to_string()]),
                ..Default::default()
            },
            1.0,
        );
        assert_eq!(h.store.list_browser_dialogs(Some("browser-1")).len(), 1);
        h.store.open_browser_dialog(child(silent_answer()), 1.0).unwrap();
        assert!(h.store.cancel_browser_dialog(&parent_id, 2.0));
        assert!(h.store.list_browser_dialogs(None).is_empty());
        assert_eq!(child_seen.borrow().len(), 0);
        assert_eq!(parent_seen.borrow().len(), 1);
        let (orphan_seen, orphan_cb) = recording_answer();
        let mut orphan = child(orphan_cb);
        orphan.parent_dialog_id = Some(parent_id.clone());
        assert!(h.store.open_browser_dialog(orphan, 3.0).is_none());
        assert_eq!(orphan_seen.borrow().len(), 1);
        assert!(orphan_seen.borrow()[0].is_none());
    }

    #[core::prelude::v1::test]
    fn finishing_a_child_does_not_cancel_the_parent_answering_it() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let mut parent = input("browser-1", "file");
        parent.on_answer = pending_answer();
        let parent_id = h.store.open_browser_dialog(parent, 0.0).unwrap();
        let mut child = input("browser-1", "upload");
        child.files = Some(vec!["/x/a.txt".to_string()]);
        child.parent_dialog_id = Some(parent_id.clone());
        child.user_only = true;
        child.on_answer = pending_answer();
        let child_id = h.store.open_browser_dialog(child, 0.0).unwrap();
        assert_eq!(
            h.store.respond_browser_dialog(&child_id, &response(true), BrowserDialogAnswerer::User, 1.0).unwrap(),
            BrowserDialogRespondOutcome::Pending
        );
        assert!(h.store.answering_browser_dialog("browser-1").is_some());
        assert_eq!(
            h.store.respond_browser_dialog(&parent_id, &BrowserDialogResponse { accept: true, files: Some(vec!["/x/a.txt".to_string()]), text: None }, BrowserDialogAnswerer::Agent, 2.0).unwrap(),
            BrowserDialogRespondOutcome::Pending
        );
        assert!(h.store.complete_browser_dialog_answer(&parent_id, None, 3.0));
        assert!(h.store.complete_browser_dialog_answer(&child_id, None, 4.0));
        assert!(h.store.answering_browser_dialog("browser-1").is_none());
        let history: Vec<(String, String)> = h
            .store
            .list_browser_dialog_history("browser-1")
            .into_iter()
            .map(|record| (record.kind, record.outcome))
            .collect();
        assert_eq!(
            history,
            vec![("file".to_string(), "uploaded".to_string()), ("upload".to_string(), "accepted".to_string())]
        );
    }

    #[core::prelude::v1::test]
    fn forget_events_clears_notices_and_history_of_a_closed_tab() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        h.store.push_agent_browser_notice(
            Some("browser-1"),
            "Blocked.",
            Some(&BrowserDialogStoreEvent {
                kind: "print".to_string(),
                origin: "https://a.test".to_string(),
                ..Default::default()
            }),
            0.0,
        );
        assert!(h.store.has_pending_browser_events());
        h.store.forget_browser_events("browser-1", 1.0);
        assert!(!h.store.has_pending_browser_events());
        assert!(h.store.take_browser_notices("browser-1", &mut |_| true).is_empty());
        assert!(h.store.list_browser_dialog_history("browser-1").is_empty());
    }

    #[core::prelude::v1::test]
    fn recomputes_the_answerer_when_control_changes() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        h.store.open_browser_dialog(input("browser-1", "confirm"), 0.0).unwrap();
        assert_eq!(h.last_published()[0].answerer, "agent");
        h.set_controlled("browser-1", false);
        h.store.sync_browser_dialog_control(1.0);
        h.store.publish_browser_dialogs();
        assert_eq!(h.last_published()[0].answerer, "user");
        let tabs = BTreeMap::from([("browser-1".to_string(), "tab-1".to_string())]);
        let pending = h.store.list_pending_browser_dialogs(&tabs, 500.0);
        assert_eq!(pending[0].answerer, "user");
        assert_eq!(pending[0].age_ms, 500.0);
    }

    #[core::prelude::v1::test]
    fn briefly_republishes_the_agent_choice_and_never_auto_answers() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let (seen, on_answer) = recording_answer();
        let mut dialog = input("browser-1", "alert");
        dialog.message = Some("Hi".to_string());
        dialog.on_answer = on_answer;
        let dialog_id = h.store.open_browser_dialog(dialog, 0.0).unwrap();
        h.store.tick(60_000.0);
        assert!(seen.borrow().is_empty());
        h.store.respond_browser_dialog(&dialog_id, &response(true), BrowserDialogAnswerer::Agent, 10.0).unwrap();
        let published = h.last_published();
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].dialog_id, dialog_id);
        assert_eq!(published[0].agent_choice.as_deref(), Some("accepted"));
        assert!(h.store.list_browser_dialogs(None).is_empty());
        h.store.tick(10.0 + 900.0);
        assert!(h.last_published().is_empty());
        // A dismissed alert still shows as accepted.
        let alert = h.store.open_browser_dialog(input("browser-1", "alert"), 1000.0).unwrap();
        h.store.respond_browser_dialog(&alert, &response(false), BrowserDialogAnswerer::Agent, 1000.0).unwrap();
        assert_eq!(h.last_published()[0].agent_choice.as_deref(), Some("accepted"));
    }

    #[core::prelude::v1::test]
    fn keeps_the_published_list_within_the_ipc_limit_while_choices_linger() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let ids: Vec<String> = (0..64)
            .map(|_| {
                let mut dialog = input("browser-1", "alert");
                dialog.message = Some("Hi".to_string());
                h.store.open_browser_dialog(dialog, 0.0).unwrap()
            })
            .collect();
        h.store.respond_browser_dialog(&ids[0], &response(true), BrowserDialogAnswerer::Agent, 1.0).unwrap();
        let mut fresh = input("browser-1", "alert");
        fresh.message = Some("New".to_string());
        let fresh_id = h.store.open_browser_dialog(fresh, 1.0).unwrap();
        let published = h.last_published();
        assert_eq!(published.len(), 64);
        assert!(published.iter().any(|dialog| dialog.dialog_id == fresh_id));
        assert!(!published.iter().any(|dialog| dialog.dialog_id == ids[0]));
    }

    #[core::prelude::v1::test]
    fn download_notice_cap_and_dialog_limits() {
        let mut h = Harness::new();
        let mut callbacks = Vec::new();
        for index in 0..64 {
            let (seen, callback) = recording_answer();
            callbacks.push(seen);
            let mut dialog = input("browser-1", "download");
            dialog.message = Some(format!("{index}.zip"));
            dialog.user_only = true;
            dialog.on_answer = callback;
            assert!(h.store.open_browser_dialog(dialog, 0.0).is_some());
        }
        let downloads: Vec<BrowserPageDialog> = h
            .store
            .list_browser_dialogs(None)
            .into_iter()
            .filter(|dialog| dialog.kind == "download")
            .collect();
        assert_eq!(downloads.len(), 16);
        for seen in callbacks.iter().take(48) {
            assert_eq!(seen.borrow().len(), 1);
            assert!(seen.borrow()[0].is_none());
        }
        for seen in callbacks.iter().skip(48) {
            assert!(seen.borrow().is_empty());
        }
        let (kept, kept_cb) = recording_answer();
        let mut opened = 0;
        for _ in 0..64 {
            let mut dialog = input("browser-2", "confirm");
            dialog.message = Some("Sure?".to_string());
            dialog.on_answer = kept_cb.clone();
            if h.store.open_browser_dialog(dialog, 0.0).is_some() {
                opened += 1;
            }
        }
        assert_eq!(opened, 64);
        assert!(kept.borrow().is_empty());
        assert_eq!(h.store.list_browser_dialogs(None).len(), 64);
        let mut over = input("browser-2", "confirm");
        over.message = Some("Over".to_string());
        over.on_answer = kept_cb;
        assert!(h.store.open_browser_dialog(over, 0.0).is_none());
        assert_eq!(kept.borrow().len(), 1);
        assert!(kept.borrow()[0].is_none());
    }

    #[core::prelude::v1::test]
    fn counts_downloads_still_being_moved_against_the_cap() {
        let mut h = Harness::new();
        let mut ids = Vec::new();
        for index in 0..64 {
            let mut dialog = input("browser-1", "download");
            dialog.message = Some(format!("{index}.zip"));
            dialog.user_only = true;
            dialog.on_answer = pending_answer();
            let id = h.store.open_browser_dialog(dialog, 0.0);
            if let Some(id) = &id {
                h.store.respond_browser_dialog(id, &response(true), BrowserDialogAnswerer::User, 1.0).unwrap();
            }
            ids.push(id);
        }
        assert!(ids.iter().take(16).all(Option::is_some));
        assert!(ids.iter().skip(16).all(Option::is_none));
        let mut kept = 0;
        for _ in 0..48 {
            let mut dialog = input("browser-2", "confirm");
            dialog.message = Some("Sure?".to_string());
            if h.store.open_browser_dialog(dialog, 0.0).is_some() {
                kept += 1;
            }
        }
        assert_eq!(kept, 48);
        for id in ids.iter().flatten() {
            assert!(h.store.complete_browser_dialog_answer(id, None, 2.0));
        }
        let mut next_download = input("browser-1", "download");
        next_download.message = Some("next.zip".to_string());
        next_download.user_only = true;
        assert!(h.store.open_browser_dialog(next_download, 3.0).is_some());
    }

    #[core::prelude::v1::test]
    fn pending_dialogs_mark_beforeunload_retry_and_carry_details() {
        let mut h = Harness::new();
        let mut form = input("browser-1", "beforeunload");
        form.target = Some("https://a.test/submit".to_string());
        form.repeat = Some("form".to_string());
        h.store.open_browser_dialog(form, 0.0).unwrap();
        h.store.open_browser_dialog(input("browser-2", "beforeunload"), 0.0).unwrap();
        let tabs = BTreeMap::from([
            ("browser-1".to_string(), "tab-1".to_string()),
            ("browser-2".to_string(), "tab-2".to_string()),
        ]);
        let pending = h.store.list_pending_browser_dialogs(&tabs, 0.0);
        assert!(pending[0].retry_after_accept);
        assert!(!pending[1].retry_after_accept);

        let mut h = Harness::new();
        let mut file = input("browser-1", "file");
        file.origin = "https://a.test".to_string();
        file.accept = Some(vec![".pdf".to_string()]);
        file.multiple = Some(true);
        h.store.open_browser_dialog(file, 1000.0).unwrap();
        let mut alert = input("browser-2", "alert");
        alert.origin = String::new();
        h.store.open_browser_dialog(alert, 1000.0).unwrap();
        let mut download = input("browser-1", "download");
        download.origin = String::new();
        download.user_only = true;
        h.store.open_browser_dialog(download, 1000.0).unwrap();
        let tabs = BTreeMap::from([("browser-1".to_string(), "tab-1".to_string())]);
        let pending = h.store.list_pending_browser_dialogs(&tabs, 3500.0);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].kind, "file");
        assert_eq!(pending[0].origin, "https://a.test");
        assert_eq!(pending[0].answerer, "user");
        assert_eq!(pending[0].accept, Some(vec![".pdf".to_string()]));
        assert_eq!(pending[0].multiple, Some(true));
        assert_eq!(pending[0].age_ms, 2500.0);
    }

    #[core::prelude::v1::test]
    fn reports_user_answers_only_for_non_download_dialogs() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let confirm = h.store.open_browser_dialog(input("browser-1", "confirm"), 0.0).unwrap();
        h.store.respond_browser_dialog(&confirm, &response(true), BrowserDialogAnswerer::User, 1.0).unwrap();
        assert_eq!(h.user_answered.borrow().as_slice(), ["browser-1"]);
        let download = h.store.open_browser_dialog({
            let mut d = input("browser-1", "download");
            d.user_only = true;
            d
        }, 2.0).unwrap();
        h.store.respond_browser_dialog(&download, &response(true), BrowserDialogAnswerer::User, 3.0).unwrap();
        assert_eq!(h.user_answered.borrow().len(), 1);
    }

    #[core::prelude::v1::test]
    fn reminder_delivers_pending_and_handled_dialogs_once() {
        let mut h = Harness::new();
        h.set_session(Some("session-1:turn-1"));
        h.set_controlled("browser-1", true);
        h.store.sync_browser_dialog_control(0.0);
        let confirm = h.store.open_browser_dialog({
            let mut d = input("browser-1", "confirm");
            d.message = Some("Delete?".to_string());
            d
        }, 1.0).unwrap();
        assert!(h.store.take_browser_dialog_records("browser-1", &mut |_| true, 1.0).is_empty());
        h.store.respond_browser_dialog(&confirm, &response(true), BrowserDialogAnswerer::User, 2.0).unwrap();
        h.set_controlled("browser-1", false);
        h.set_session(None);
        h.store.sync_browser_dialog_control(3.0);
        assert!(h.store.has_browser_dialog_reminder());
        let tabs = BTreeMap::from([("browser-1".to_string(), "tab-1".to_string())]);
        let mut pending_fit = |dialog: &BrowserPendingDialog| Some(dialog.clone());
        let mut handled_fit = |_record: &BrowserDialogRecord| true;
        h.set_controlled("browser-1", true);
        h.set_session(Some("session-1:turn-2"));
        h.store.sync_browser_dialog_control(5.0);
        let reminder = h.store.take_browser_dialog_reminder(&tabs, &mut pending_fit, &mut handled_fit, 6.0);
        let handled: Vec<(String, String, String)> = reminder
            .handled_dialogs
            .iter()
            .map(|(record, tab)| (tab.clone(), record.kind.clone(), record.outcome.clone()))
            .collect();
        assert_eq!(handled, vec![("tab-1".to_string(), "confirm".to_string(), "accepted".to_string())]);
        assert!(!reminder.more);
        let again = h.store.take_browser_dialog_reminder(&tabs, &mut pending_fit, &mut handled_fit, 7.0);
        assert!(again.handled_dialogs.is_empty());
    }

    #[core::prelude::v1::test]
    fn session_moves_undelivered_records_to_carried_and_delivers_them_once() {
        let mut h = Harness::new();
        h.set_session(Some("session-1:turn-1"));
        h.set_controlled("browser-1", true);
        h.store.sync_browser_dialog_control(0.0);
        h.store.record_browser_dialog_event(
            "browser-1",
            &BrowserDialogStoreEvent {
                kind: "print".to_string(),
                origin: "https://a.test".to_string(),
                ..Default::default()
            },
            false,
            1.0,
        );
        h.set_session(Some("session-2:turn-1"));
        h.store.sync_browser_dialog_control(2.0);
        assert!(h.store.list_browser_dialog_history("browser-1").is_empty());
        let carried = h.store.take_browser_dialog_records("browser-1", &mut |_| true, 3.0);
        assert_eq!(carried.len(), 1);
        assert!(carried[0].id.starts_with("carried-"));
        assert_eq!(carried[0].origin, "https://a.test");
        assert!(h.store.take_browser_dialog_records("browser-1", &mut |_| true, 4.0).is_empty());
    }

    #[core::prelude::v1::test]
    fn download_answered_by_user_waits_for_download_completion() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        let mut dialog = input("browser-1", "download");
        dialog.files = Some(vec!["/d/a.zip".to_string()]);
        dialog.user_only = true;
        dialog.download = Some(BrowserDialogDownload { id: "download-9".to_string() });
        let dialog_id = h.store.open_browser_dialog(dialog, 0.0).unwrap();
        h.store
            .respond_browser_dialog(
                &dialog_id,
                &BrowserDialogResponse { accept: true, files: Some(vec!["/m/a.zip".to_string()]), text: None },
                BrowserDialogAnswerer::User,
                1.0,
            )
            .unwrap();
        assert!(h.store.list_browser_dialog_history("browser-1").is_empty());
        h.store.complete_browser_download("download-9", true, 2.0);
        let history = h.store.list_browser_dialog_history("browser-1");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].outcome, "saved");
        assert_eq!(history[0].files, Some(vec!["/m/a.zip".to_string()]));
        assert_eq!(history[0].download_id.as_deref(), Some("download-9"));
    }

    #[core::prelude::v1::test]
    fn forget_session_resets_dialog_flags_and_clears_queues() {
        let mut h = Harness::new();
        h.set_session(Some("session-1:turn-1"));
        h.set_controlled("browser-1", true);
        let dialog_id = h.store.open_browser_dialog(input("browser-1", "confirm"), 0.0).unwrap();
        h.store.push_browser_notice("browser-1", "note");
        h.store.record_browser_dialog_event(
            "browser-1",
            &BrowserDialogStoreEvent { kind: "print".to_string(), origin: String::new(), ..Default::default() },
            false,
            1.0,
        );
        h.store.forget_browser_dialog_session(&["browser-1".to_string()], 2.0);
        assert!(!h.store.has_browser_dialog_reminder());
        assert!(h.store.list_browser_dialog_history("browser-1").is_empty());
        assert!(h.store.take_browser_notices("browser-1", &mut |_| true).is_empty());
        assert_eq!(h.store.list_browser_dialogs(Some("browser-1"))[0].dialog_id, dialog_id);
    }

    #[core::prelude::v1::test]
    fn clips_record_files_and_uses_ellipsis_at_bounds() {
        let mut h = Harness::new();
        h.set_controlled("browser-1", true);
        h.store.record_browser_dialog_event(
            "browser-1",
            &BrowserDialogStoreEvent {
                kind: "file-picker".to_string(),
                origin: "o".repeat(5000),
                message: Some("m".repeat(5000)),
                files: Some(vec!["f".repeat(5000)]),
                ..Default::default()
            },
            false,
            0.0,
        );
        let taken = h.store.take_browser_dialog_records("browser-1", &mut |_| true, 0.0);
        assert_eq!(taken[0].origin.encode_utf16().count(), 2048);
        assert_eq!(taken[0].message.as_ref().unwrap().encode_utf16().count(), 512);
        assert_eq!(taken[0].files.as_ref().unwrap()[0].encode_utf16().count(), 512);
    }
}
