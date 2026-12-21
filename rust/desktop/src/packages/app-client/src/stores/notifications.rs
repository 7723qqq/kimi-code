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
