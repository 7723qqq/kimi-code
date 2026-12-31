//! Port of apps/desktop/src/shared/browser-dialogs.ts.

use serde_json::{json, Map, Value};

pub const BROWSER_PAGE_DIALOG_KINDS: [&str; 7] = [
    "alert",
    "confirm",
    "prompt",
    "beforeunload",
    "file",
    "upload",
    "download",
];
pub const BROWSER_PAGE_DIALOG_MESSAGE_MAX: usize = 4096;
pub const BROWSER_PAGE_DIALOG_FILES_MAX: usize = 32;
pub const BROWSER_PAGE_DIALOG_TEXT_MAX: usize = 10000;

pub const BROWSER_DIALOG_RECORD_KINDS: [&str; 12] = [
    "alert",
    "confirm",
    "prompt",
    "beforeunload",
    "file",
    "upload",
    "download",
    "external-app",
    "print",
    "screen-capture",
    "bluetooth",
    "file-picker",
];
pub const BROWSER_DIALOG_RECORD_OUTCOMES: [&str; 11] = [
    "accepted",
    "dismissed",
    "left",
    "stayed",
    "uploaded",
    "saved",
    "denied",
    "timed-out",
    "cancelled",
    "blocked",
    "too-large",
];
pub const BROWSER_DIALOG_RECORD_ANSWERERS: [&str; 3] = ["agent", "user", "auto"];
pub const BROWSER_DIALOG_RECORD_MESSAGE_MAX: usize = 512;
pub const BROWSER_DIALOG_HISTORY_MAX: usize = 50;

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn is_browser_id(value: &Value) -> bool {
    let Some(text) = value.as_str() else {
        return false;
    };
    let units = utf16_len(text);
    (1..=128).contains(&units)
        && text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '-'))
}

fn check_keys(obj: &Map<String, Value>, required: &[&str], allowed: &[&str]) -> bool {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return false;
        }
    }
    required.iter().all(|key| obj.contains_key(*key))
}

fn string_max(value: &Value, max_units: usize) -> Option<String> {
    let text = value.as_str()?;
    if utf16_len(text) > max_units {
        return None;
    }
    Some(text.to_string())
}

fn optional_string_max(
    obj: &Map<String, Value>,
    key: &str,
    max_units: usize,
) -> Result<Option<String>, ()> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => string_max(value, max_units).map(Some).ok_or(()),
    }
}

fn string_array_max(value: &Value, max_items: usize, max_units: usize) -> Option<Vec<String>> {
    let items = value.as_array()?;
    if items.len() > max_items {
        return None;
    }
    let mut result = Vec::with_capacity(items.len());
    for item in items {
        result.push(string_max(item, max_units)?);
    }
    Some(result)
}

fn optional_string_array(
    obj: &Map<String, Value>,
    key: &str,
    max_items: usize,
    max_units: usize,
) -> Result<Option<Vec<String>>, ()> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => string_array_max(value, max_items, max_units).map(Some).ok_or(()),
    }
}

fn optional_bool(obj: &Map<String, Value>, key: &str) -> Result<Option<bool>, ()> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => value.as_bool().map(Some).ok_or(()),
    }
}

pub const PAGE_DIALOG_ALLOWED: [&str; 13] = [
    "dialogId",
    "browserId",
    "kind",
    "origin",
    "message",
    "defaultValue",
    "answerer",
    "accept",
    "multiple",
    "files",
    "target",
    "repeat",
    "agentChoice",
];

pub const PAGE_DIALOG_REQUIRED: [&str; 6] =
    ["dialogId", "browserId", "kind", "origin", "message", "answerer"];

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserPageDialog {
    pub dialog_id: String,
    pub browser_id: String,
    pub kind: String,
    pub origin: String,
    pub message: String,
    pub default_value: Option<String>,
    pub answerer: String,
    pub accept: Option<Vec<String>>,
    pub multiple: Option<bool>,
    pub files: Option<Vec<String>>,
    pub target: Option<String>,
    pub repeat: Option<String>,
    pub agent_choice: Option<String>,
}

pub fn as_browser_page_dialog(value: &Value) -> Option<BrowserPageDialog> {
    let obj = value.as_object()?;
    if !check_keys(obj, &PAGE_DIALOG_REQUIRED, &PAGE_DIALOG_ALLOWED) {
        return None;
    }
    let dialog_id_value = obj.get("dialogId")?;
    let browser_id_value = obj.get("browserId")?;
    if !is_browser_id(dialog_id_value) || !is_browser_id(browser_id_value) {
        return None;
    }
    let kind = obj.get("kind")?.as_str()?;
    if !BROWSER_PAGE_DIALOG_KINDS.contains(&kind) {
        return None;
    }
    let origin = string_max(obj.get("origin")?, 32768)?;
    let message = string_max(obj.get("message")?, BROWSER_PAGE_DIALOG_MESSAGE_MAX)?;
    let answerer = obj.get("answerer")?.as_str()?;
    if answerer != "agent" && answerer != "user" {
        return None;
    }
    let default_value = optional_string_max(obj, "defaultValue", BROWSER_PAGE_DIALOG_TEXT_MAX).ok()?;
    let accept = optional_string_array(obj, "accept", 64, 256).ok()?;
    let multiple = optional_bool(obj, "multiple").ok()?;
    let files = optional_string_array(obj, "files", BROWSER_PAGE_DIALOG_FILES_MAX, 4096).ok()?;
    let target = optional_string_max(obj, "target", 32768).ok()?;
    let repeat = match obj.get("repeat") {
        None => None,
        Some(value) => {
            let text = value.as_str()?;
            if text != "form" && text != "action" {
                return None;
            }
            Some(text.to_string())
        }
    };
    let agent_choice = match obj.get("agentChoice") {
        None => None,
        Some(value) => {
            let text = value.as_str()?;
            if text != "accepted" && text != "dismissed" {
                return None;
            }
            Some(text.to_string())
        }
    };
    Some(BrowserPageDialog {
        dialog_id: dialog_id_value.as_str()?.to_string(),
        browser_id: browser_id_value.as_str()?.to_string(),
        kind: kind.to_string(),
        origin,
        message,
        default_value,
        answerer: answerer.to_string(),
        accept,
        multiple,
        files,
        target,
        repeat,
        agent_choice,
    })
}

pub fn as_browser_page_dialogs(value: &Value) -> Option<Vec<BrowserPageDialog>> {
    let items = value.as_array()?;
    if items.len() > 64 {
        return None;
    }
    items.iter().map(as_browser_page_dialog).collect()
}

/// The wire shape of a projected [`BrowserPageDialog`].
pub fn browser_page_dialog_to_value(dialog: &BrowserPageDialog) -> Value {
    let mut out = Map::new();
    out.insert("dialogId".into(), json!(dialog.dialog_id));
    out.insert("browserId".into(), json!(dialog.browser_id));
    out.insert("kind".into(), json!(dialog.kind));
    out.insert("origin".into(), json!(dialog.origin));
    out.insert("message".into(), json!(dialog.message));
    if let Some(value) = &dialog.default_value {
        out.insert("defaultValue".into(), json!(value));
    }
    out.insert("answerer".into(), json!(dialog.answerer));
    if let Some(accept) = &dialog.accept {
        out.insert("accept".into(), json!(accept));
    }
    if let Some(multiple) = dialog.multiple {
        out.insert("multiple".into(), json!(multiple));
    }
    if let Some(files) = &dialog.files {
        out.insert("files".into(), json!(files));
    }
    if let Some(target) = &dialog.target {
        out.insert("target".into(), json!(target));
    }
    if let Some(repeat) = &dialog.repeat {
        out.insert("repeat".into(), json!(repeat));
    }
    if let Some(choice) = &dialog.agent_choice {
        out.insert("agentChoice".into(), json!(choice));
    }
    Value::Object(out)
}

/// The wire shape of a [`BrowserDialogRecord`].
pub fn browser_dialog_record_to_value(record: &BrowserDialogRecord) -> Value {
    let mut out = Map::new();
    out.insert("id".into(), json!(record.id));
    out.insert("kind".into(), json!(record.kind));
    out.insert("origin".into(), json!(record.origin));
    if let Some(message) = &record.message {
        out.insert("message".into(), json!(message));
    }
    if let Some(text) = &record.text {
        out.insert("text".into(), json!(text));
    }
    out.insert("outcome".into(), json!(record.outcome));
    out.insert("answerer".into(), json!(record.answerer));
    out.insert("openedAt".into(), json!(record.opened_at));
    out.insert("settledAt".into(), json!(record.settled_at));
    if let Some(files) = &record.files {
        out.insert("files".into(), json!(files));
    }
    if let Some(download_id) = &record.download_id {
        out.insert("downloadId".into(), json!(download_id));
    }
    Value::Object(out)
}

/// `BrowserPendingDialog` (shared/browser-dialogs.ts).
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserPendingDialog {
    pub dialog_id: String,
    pub tab_id: String,
    pub kind: String,
    pub origin: String,
    pub message: String,
    pub default_value: Option<String>,
    pub answerer: String,
    pub accept: Option<Vec<String>>,
    pub multiple: Option<bool>,
    pub files: Option<Vec<String>>,
    pub target: Option<String>,
    pub retry_after_accept: bool,
    pub age_ms: f64,
}

pub fn browser_pending_dialog_to_value(dialog: &BrowserPendingDialog) -> Value {
    let mut out = Map::new();
    out.insert("dialogId".into(), json!(dialog.dialog_id));
    out.insert("tabId".into(), json!(dialog.tab_id));
    out.insert("kind".into(), json!(dialog.kind));
    out.insert("origin".into(), json!(dialog.origin));
    out.insert("message".into(), json!(dialog.message));
    if let Some(value) = &dialog.default_value {
        out.insert("defaultValue".into(), json!(value));
    }
    out.insert("answerer".into(), json!(dialog.answerer));
    if let Some(accept) = &dialog.accept {
        out.insert("accept".into(), json!(accept));
    }
    if let Some(multiple) = dialog.multiple {
        out.insert("multiple".into(), json!(multiple));
    }
    if let Some(files) = &dialog.files {
        out.insert("files".into(), json!(files));
    }
    if let Some(target) = &dialog.target {
        out.insert("target".into(), json!(target));
    }
    if dialog.retry_after_accept {
        out.insert("retryAfterAccept".into(), json!(true));
    }
    out.insert("ageMs".into(), json!(dialog.age_ms));
    Value::Object(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserPageDialogAnswer {
    pub dialog_id: String,
    pub accept: bool,
    pub text: Option<String>,
}

pub fn as_browser_page_dialog_answer(value: &Value) -> Option<BrowserPageDialogAnswer> {
    let obj = value.as_object()?;
    if !check_keys(
        obj,
        &["dialogId", "accept"],
        &["dialogId", "accept", "text"],
    ) {
        return None;
    }
    let dialog_id_value = obj.get("dialogId")?;
    if !is_browser_id(dialog_id_value) {
        return None;
    }
    let accept = obj.get("accept")?.as_bool()?;
    let text = optional_string_max(obj, "text", BROWSER_PAGE_DIALOG_TEXT_MAX).ok()?;
    Some(BrowserPageDialogAnswer {
        dialog_id: dialog_id_value.as_str()?.to_string(),
        accept,
        text,
    })
}

pub const DIALOG_RECORD_ALLOWED: [&str; 11] = [
    "id",
    "kind",
    "origin",
    "message",
    "text",
    "outcome",
    "answerer",
    "openedAt",
    "settledAt",
    "files",
    "downloadId",
];

pub const DIALOG_RECORD_REQUIRED: [&str; 7] =
    ["id", "kind", "origin", "outcome", "answerer", "openedAt", "settledAt"];

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDialogRecord {
    pub id: String,
    pub kind: String,
    pub origin: String,
    pub message: Option<String>,
    pub text: Option<String>,
    pub outcome: String,
    pub answerer: String,
    pub opened_at: f64,
    pub settled_at: f64,
    pub files: Option<Vec<String>>,
    pub download_id: Option<String>,
}

pub fn as_browser_dialog_record(value: &Value) -> Option<BrowserDialogRecord> {
    let obj = value.as_object()?;
    if !check_keys(obj, &DIALOG_RECORD_REQUIRED, &DIALOG_RECORD_ALLOWED) {
        return None;
    }
    let id_value = obj.get("id")?;
    if !is_browser_id(id_value) {
        return None;
    }
    let kind = obj.get("kind")?.as_str()?;
    if !BROWSER_DIALOG_RECORD_KINDS.contains(&kind) {
        return None;
    }
    let origin = string_max(obj.get("origin")?, 2048)?;
    let message = optional_string_max(obj, "message", BROWSER_DIALOG_RECORD_MESSAGE_MAX).ok()?;
    let text = optional_string_max(obj, "text", BROWSER_DIALOG_RECORD_MESSAGE_MAX).ok()?;
    let outcome = obj.get("outcome")?.as_str()?;
    if !BROWSER_DIALOG_RECORD_OUTCOMES.contains(&outcome) {
        return None;
    }
    let answerer = obj.get("answerer")?.as_str()?;
    if !BROWSER_DIALOG_RECORD_ANSWERERS.contains(&answerer) {
        return None;
    }
    let opened_at = obj.get("openedAt")?.as_f64()?;
    let settled_at = obj.get("settledAt")?.as_f64()?;
    if !opened_at.is_finite() || !settled_at.is_finite() {
        return None;
    }
    let files = optional_string_array(obj, "files", BROWSER_PAGE_DIALOG_FILES_MAX, 4096).ok()?;
    let download_id = match obj.get("downloadId") {
        None => None,
        Some(value) => {
            if !is_browser_id(value) {
                return None;
            }
            Some(value.as_str()?.to_string())
        }
    };
    Some(BrowserDialogRecord {
        id: id_value.as_str()?.to_string(),
        kind: kind.to_string(),
        origin,
        message,
        text,
        outcome: outcome.to_string(),
        answerer: answerer.to_string(),
        opened_at,
        settled_at,
        files,
        download_id,
    })
}

pub fn as_browser_dialog_records(value: &Value) -> Option<Vec<BrowserDialogRecord>> {
    let items = value.as_array()?;
    if items.len() > BROWSER_DIALOG_HISTORY_MAX {
        return None;
    }
    items.iter().map(as_browser_dialog_record).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn validates_page_dialogs() {
        let dialog = json!({
            "dialogId": "d1",
            "browserId": "b1",
            "kind": "prompt",
            "origin": "https://a.com",
            "message": "enter",
            "defaultValue": "x",
            "answerer": "user",
            "accept": ["ok"],
            "multiple": false,
            "files": ["/a"],
            "target": "t",
            "repeat": "form",
            "agentChoice": "accepted"
        });
        let parsed = as_browser_page_dialog(&dialog).unwrap();
        assert_eq!(parsed.kind, "prompt");
        assert_eq!(parsed.default_value.as_deref(), Some("x"));
        assert_eq!(parsed.repeat.as_deref(), Some("form"));
        let mut extra = dialog.clone();
        extra.as_object_mut().unwrap().insert("extra".to_string(), json!(1));
        assert!(as_browser_page_dialog(&extra).is_none());
        let mut bad_kind = dialog;
        bad_kind.as_object_mut().unwrap().insert("kind".to_string(), json!("weird"));
        assert!(as_browser_page_dialog(&bad_kind).is_none());
        assert!(as_browser_page_dialogs(&json!([{
            "dialogId": "d1", "browserId": "b1", "kind": "alert",
            "origin": "o", "message": "x".repeat(BROWSER_PAGE_DIALOG_MESSAGE_MAX + 1), "answerer": "agent"
        }]))
        .is_none());
    }

    #[core::prelude::v1::test]
    fn validates_answers_records_and_limits() {
        assert_eq!(
            as_browser_page_dialog_answer(&json!({"dialogId": "d1", "accept": true, "text": "ok"}))
                .unwrap()
                .text
                .as_deref(),
            Some("ok")
        );
        assert!(as_browser_page_dialog_answer(&json!({"dialogId": "d1", "accept": "yes"})).is_none());
        let record = json!({
            "id": "r1", "kind": "download", "origin": "https://a.com", "outcome": "saved",
            "answerer": "auto", "openedAt": 1, "settledAt": 2, "downloadId": "dl-1"
        });
        let parsed = as_browser_dialog_records(&json!([record.clone()])).unwrap();
        assert_eq!(parsed.len(), 1);
        let mut bad = record.clone();
        bad.as_object_mut().unwrap().insert("extra".to_string(), json!(0));
        assert!(as_browser_dialog_records(&json!([bad])).is_none());
        let too_many: Vec<_> = (0..51).map(|_| record.clone()).collect();
        assert!(as_browser_dialog_records(&json!(too_many)).is_none());
    }
}