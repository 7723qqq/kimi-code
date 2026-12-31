//! Desktop methods ported from stores/notifications.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn maybe_notify_done(&self) {
        if self.window_focused
            || !self.notify_enabled
            || self.pending.is_some()
            || !self.pending_questions().is_empty()
        {
            return;
        }
        if let Some(turn) = self
            .view
            .get("turns")
            .and_then(Value::as_array)
            .and_then(|turns| turns.last())
        {
            if turn.get("continuation").and_then(Value::as_str) == Some("turn") {
                return;
            }
            if !matches!(conversation::turn_result(turn.clone()), Ok(r) if r == "completed") {
                return;
            }
        }
        let (title, body) =
            completion_notification_copy(self.locale(), &self.selected_session_title());
        notify_toast(&title, &body);
    }

    pub fn notify_pending_arrival(&self, info: &ApprovalInfo) {
        if info.iid.is_empty() {
            return;
        }
        static NOTIFIED: std::sync::OnceLock<
            std::sync::Mutex<std::collections::HashSet<String>>,
        > = std::sync::OnceLock::new();
        let notified =
            NOTIFIED.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
        let key = format!("{}:{}", info.kind, info.iid);
        {
            let mut seen = notified.lock().unwrap_or_else(|e| e.into_inner());
            if !seen.insert(key) {
                return;
            }
        }
        if self.window_focused || !self.notify_enabled {
            return;
        }
        let session_title = self.selected_session_title();
        let (title, body) = if info.kind == "question" {
            let preview = self
                .pending_questions()
                .first()
                .map(|item| item.question.clone())
                .unwrap_or_default();
            question_notification_copy(self.locale(), &session_title, &preview)
        } else {
            let tool_name = info
                .request
                .get("tool_name")
                .and_then(Value::as_str)
                .or_else(|| info.request.get("toolName").and_then(Value::as_str))
                .unwrap_or("");
            approval_notification_copy(self.locale(), &session_title, tool_name)
        };
        notify_toast(&title, &body);
    }
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationsStore {
    pub notify_enabled: bool,
    pub notify_sound: bool,
    pub notify_permission: String,
}

impl Default for NotificationsStore {
    fn default() -> Self {
        Self {
            notify_enabled: true,
            notify_sound: true,
            notify_permission: "denied".into(),
        }
    }
}

impl NotificationsStore {
    pub fn from_settings(notify_enabled: bool, notify_sound: bool, notify_permission: &str) -> Self {
        Self {
            notify_enabled,
            notify_sound,
            notify_permission: notify_permission.to_string(),
        }
    }

    pub fn set_notify_enabled(
        &mut self,
        on: bool,
        permission: &str,
        request_permission: impl FnOnce() -> String,
    ) -> bool {
        if !on {
            self.notify_enabled = false;
            return true;
        }
        let mut perm = permission.to_string();
        if perm == "default" {
            perm = request_permission();
        }
        self.notify_permission = perm.clone();
        if perm != "granted" {
            return false;
        }
        self.notify_enabled = true;
        true
    }

    pub fn set_notify_sound(&mut self, on: bool) {
        self.notify_sound = on;
    }

    pub fn can_fire(&self, permission: &str) -> bool {
        self.notify_enabled && permission != "denied"
    }
}

pub fn notifications_store() -> NotificationsStore {
    NotificationsStore::default()
}

pub fn notificationsStore() -> NotificationsStore {
    notifications_store()
}

pub const NOTIFICATION_ICON: &str = "/favicon.ico";

pub fn kind_from_tag(tag: &str) -> Option<&'static str> {
    if tag.starts_with("kimi-complete-") {
        Some("turn_complete")
    } else if tag.starts_with("kimi-question-") {
        Some("question")
    } else if tag.starts_with("kimi-approval-") {
        Some("approval")
    } else {
        None
    }
}

pub fn load_pref(raw: Option<&str>, default_on: bool) -> bool {
    match raw {
        None => default_on,
        Some(v) => v == "1",
    }
}

pub fn fire(
    is_user_watching: bool,
    notify_sound: bool,
    title: &str,
    body: &str,
    tag: &str,
) -> Option<serde_json::Value> {
    if is_user_watching {
        return None;
    }
    Some(serde_json::json!({
        "title": title,
        "body": body,
        "tag": tag,
        "icon": NOTIFICATION_ICON,
        "silent": !notify_sound,
        "kind": kind_from_tag(tag),
    }))
}

pub fn maybe_notify(
    store: &NotificationsStore,
    permission: &str,
    is_user_watching: bool,
    title: &str,
    body: &str,
    tag: &str,
) -> Option<serde_json::Value> {
    if !store.notify_enabled || permission == "denied" {
        return None;
    }
    if permission != "granted" {
        return None;
    }
    fire(is_user_watching, store.notify_sound, title, body, tag)
}

pub fn maybe_notify_completion(
    store: &NotificationsStore,
    permission: &str,
    is_user_watching: bool,
    sid: &str,
    prompt_id: Option<&str>,
    title: &str,
    body: &str,
) -> Option<serde_json::Value> {
    let tag = format!("kimi-complete-{sid}-{}", prompt_id.unwrap_or("latest"));
    maybe_notify(store, permission, is_user_watching, title, body, &tag)
}

pub fn maybe_notify_question(
    store: &NotificationsStore,
    permission: &str,
    is_user_watching: bool,
    question_id: &str,
    title: &str,
    body: &str,
) -> Option<serde_json::Value> {
    let tag = format!("kimi-question-{question_id}");
    maybe_notify(store, permission, is_user_watching, title, body, &tag)
}

pub fn maybe_notify_approval(
    store: &NotificationsStore,
    permission: &str,
    is_user_watching: bool,
    approval_id: &str,
    title: &str,
    body: &str,
) -> Option<serde_json::Value> {
    let tag = format!("kimi-approval-{approval_id}");
    maybe_notify(store, permission, is_user_watching, title, body, &tag)
}
