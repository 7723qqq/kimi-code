//! Port of `apps/desktop/src/backend/browser/browser-dialog-reminder.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "apps/desktop/src/backend/browser/browser-dialog-reminder.ts";
pub const TS_LINES: usize = 39;

pub fn answerer_label(answerer: &str) -> Option<&'static str> {
    match answerer {
        "agent" => Some("you"),
        "user" => Some("the user"),
        "auto" => Some("the app automatically"),
        _ => None,
    }
}

fn quoted(value: Option<&str>) -> String {
    match value {
        Some(text) if !text.is_empty() => format!(" {}", Value::String(text.to_string())),
        _ => String::new(),
    }
}

fn json_text(value: &Value) -> String {
    match value {
        Value::String(s) => Value::String(s.clone()).to_string(),
        other => other.to_string(),
    }
}

fn files_text(files: Option<&Value>) -> String {
    files
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().map(json_text).collect::<Vec<_>>().join(", "))
        .unwrap_or_default()
}

pub fn pending_line(dialog: &Value) -> String {
    let get_str = |k: &str| dialog.get(k).and_then(Value::as_str);
    let target = get_str("target")
        .filter(|s| !s.is_empty())
        .map(|s| format!(" for {}", Value::String(s.to_string())))
        .unwrap_or_default();
    let files_list = files_text(dialog.get("files"));
    let files = if files_list.is_empty() { String::new() } else { format!(" with files {files_list}") };
    let answer = if get_str("answerer") == Some("user") {
        "the user can answer it in the browser panel"
    } else {
        "answer it with page.dialog.respond or let the user answer it in the browser panel"
    };
    let default_value = get_str("defaultValue")
        .filter(|s| !s.is_empty())
        .map(|s| format!(" with default text {}", Value::String(s.to_string())))
        .unwrap_or_default();
    format!(
        "- {}{} from {}{}{}{} (dialogId {}) is still waiting for an answer; {}.",
        get_str("kind").unwrap_or(""),
        quoted(get_str("message")),
        get_str("origin").filter(|s| !s.is_empty()).unwrap_or("the page"),
        target,
        files,
        default_value,
        get_str("dialogId").unwrap_or(""),
        answer
    )
}

pub fn handled_line(record: &Value) -> String {
    let get_str = |k: &str| record.get(k).and_then(Value::as_str);
    let files_list = files_text(record.get("files"));
    let files = if files_list.is_empty() { String::new() } else { format!(" (files: {files_list})") };
    let text = match record.get("text") {
        None | Some(Value::Null) => String::new(),
        Some(v) => format!(" (text: {})", json_text(v)),
    };
    let answerer = get_str("answerer")
        .and_then(answerer_label)
        .map(str::to_string)
        .unwrap_or_else(|| get_str("answerer").unwrap_or("").to_string());
    format!(
        "- {}{} from {}: {} by {}{}{}.",
        get_str("kind").unwrap_or(""),
        quoted(get_str("message")),
        get_str("origin").filter(|s| !s.is_empty()).unwrap_or("the page"),
        get_str("outcome").unwrap_or(""),
        answerer,
        files,
        text
    )
}

pub fn format_browser_dialog_reminder(reminder: &Value) -> String {
    let mut lines = vec!["The built-in browser had page dialogs you have not seen since your last browser result. Pages may have changed while a dialog was open; check the page before relying on earlier results.".to_string()];
    let tabs = reminder.get("tabs").and_then(Value::as_array).cloned().unwrap_or_default();
    let pending = reminder.get("pendingDialogs").and_then(Value::as_array).cloned().unwrap_or_default();
    let handled = reminder.get("handledDialogs").and_then(Value::as_array).cloned().unwrap_or_default();
    for tab in &tabs {
        let tab_id = tab.get("tabId").and_then(Value::as_str).unwrap_or("");
        let pending_for_tab: Vec<&Value> = pending.iter().filter(|d| d.get("tabId").and_then(Value::as_str) == Some(tab_id)).collect();
        let handled_for_tab: Vec<&Value> = handled.iter().filter(|d| d.get("tabId").and_then(Value::as_str) == Some(tab_id)).collect();
        let title = tab.get("title").and_then(Value::as_str);
        let url = tab.get("url").and_then(Value::as_str).filter(|s| !s.is_empty())
            .map(|u| format!(" ({})", Value::String(u.to_string())))
            .unwrap_or_default();
        lines.push(format!("Tab {tab_id}{}{}:", quoted(title), url));
        for record in handled_for_tab {
            lines.push(handled_line(record));
        }
        for dialog in pending_for_tab {
            lines.push(pending_line(dialog));
        }
    }
    if reminder.get("more").and_then(Value::as_bool).unwrap_or(false) {
        lines.push("More browser dialog events are queued and will be reported with the next browser result.".to_string());
    }
    lines.join("\n")
}

pub trait SessionDeleteSource {
    fn on_will_delete_session(&self, callback: Box<dyn Fn(&str)>) -> Option<Box<dyn Fn()>>;
}

pub fn register_browser_dialog_cleanup(
    sessions: &impl SessionDeleteSource,
    forget_session: impl Fn(&str) + 'static,
) -> Box<dyn Fn()> {
    sessions
        .on_will_delete_session(Box::new(forget_session))
        .unwrap_or_else(|| Box::new(|| {}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn formats_pending_and_handled_lines() {
        assert_eq!(answerer_label("agent"), Some("you"));
        assert_eq!(answerer_label("user"), Some("the user"));
        assert_eq!(answerer_label("auto"), Some("the app automatically"));
        assert_eq!(answerer_label("x"), None);
        assert_eq!(quoted(Some("Hi \"x\"")), " \"Hi \\\"x\\\"\"");
        assert_eq!(quoted(None), "");
        let reminder = json!({
            "tabs": [{"tabId": "t1", "title": "Page", "url": "https://example.com"}],
            "pendingDialogs": [{"tabId": "t1", "kind": "alert", "message": "Hello", "origin": "site", "target": "frame", "files": ["a.txt"], "defaultValue": "def", "dialogId": "d1", "answerer": "agent"}],
            "handledDialogs": [{"tabId": "t1", "kind": "confirm", "message": "Sure?", "origin": "site", "outcome": "accepted", "answerer": "user", "files": ["b.txt"], "text": "ok"}],
            "more": true
        });
        let out = format_browser_dialog_reminder(&reminder);
        let lines: Vec<&str> = out.split('\n').collect();
        assert_eq!(lines[0], "The built-in browser had page dialogs you have not seen since your last browser result. Pages may have changed while a dialog was open; check the page before relying on earlier results.");
        assert_eq!(lines[1], "Tab t1 \"Page\" (\"https://example.com\"):");
        assert_eq!(lines[2], "- confirm \"Sure?\" from site: accepted by the user (files: \"b.txt\") (text: \"ok\").");
        assert_eq!(lines[3], "- alert \"Hello\" from site for \"frame\" with files \"a.txt\" with default text \"def\" (dialogId d1) is still waiting for an answer; answer it with page.dialog.respond or let the user answer it in the browser panel.");
        assert_eq!(lines[4], "More browser dialog events are queued and will be reported with the next browser result.");
        let forgot = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        struct S(std::sync::Arc<std::sync::Mutex<Vec<String>>>);
        impl SessionDeleteSource for S {
            fn on_will_delete_session(&self, callback: Box<dyn Fn(&str)>) -> Option<Box<dyn Fn()>> {
                callback("s1");
                let f = self.0.clone();
                let _ = f;
                Some(Box::new(|| {}))
            }
        }
        let source = S(forgot.clone());
        let dispose = register_browser_dialog_cleanup(&source, {
            let forgot = forgot.clone();
            move |id| forgot.lock().unwrap().push(id.to_string())
        });
        assert_eq!(&*forgot.lock().unwrap(), &["s1"]);
        dispose();
    }
}