//! Desktop methods ported from stores/warnings.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn push_warning_notice(&mut self, notice: WarningNotice) {
        if let Some(existing) = self
            .warning_notices
            .iter_mut()
            .find(|w| w.key == notice.key)
        {
            *existing = notice;
            return;
        }
        self.warning_notices.push(notice);
        while self.warning_notices.len() > MAX_WARNINGS {
            self.warning_notices.remove(0);
        }
    }

    #[allow(dead_code)]
    pub fn push_warning_text(&mut self, text: &str) {
        let locale = self.locale();
        let severity = if is_error_warning_text(text, t(locale, "warnings.errorLabel")) {
            "error"
        } else {
            "warning"
        };
        let key = warning_key_for(severity, text, "", &[], &None);
        self.push_warning_notice(WarningNotice {
            severity: severity.to_string(),
            title: text.to_string(),
            message: String::new(),
            details: Vec::new(),
            copy_link: None,
            position: "bottom-right".to_string(),
            persistent: false,
            key,
        });
    }

    pub fn push_operation_failure(
        &mut self,
        operation: &str,
        err: &str,
        session_id: Option<String>,
        title: Option<String>,
        message: Option<String>,
    ) {
        let locale = self.locale();
        let sid = session_id
            .filter(|s| !s.is_empty())
            .or_else(|| self.selected.clone());
        let mut details: Vec<(String, String)> = Vec::new();
        details.push((
            t(locale, "warnings.details.operation").to_string(),
            operation.to_string(),
        ));
        if let Some(sid) = sid {
            details.push((t(locale, "warnings.details.sessionId").to_string(), sid));
        }
        details.push((
            t(locale, "warnings.details.timestamp").to_string(),
            perm_now_ms().to_string(),
        ));
        details.push((
            t(locale, "warnings.details.message").to_string(),
            err.to_string(),
        ));
        let title_text =
            title.unwrap_or_else(|| t(locale, "warnings.operationFailedTitle").to_string());
        let message_text =
            message.unwrap_or_else(|| t(locale, "warnings.operationFailedMessage").to_string());
        let key = warning_key_for("error", &title_text, &message_text, &details, &None);
        self.push_warning_notice(WarningNotice {
            severity: "error".to_string(),
            title: title_text,
            message: message_text,
            details,
            copy_link: None,
            position: "bottom-right".to_string(),
            persistent: false,
            key,
        });
    }

    pub fn dismiss_warning(&mut self, key: &str) {
        self.warning_notices.retain(|w| w.key != key);
    }

    pub fn push_config_warnings(&mut self, list: &[(Option<String>, String)]) {
        let locale = self.locale();
        let label = t(locale, "warnings.configWarningTitle").to_string();
        let notices: Vec<WarningNotice> = list
            .iter()
            .map(|(domain, message)| {
                let title = match domain {
                    Some(d) if !d.is_empty() => format!("{label} ({d})"),
                    _ => label.clone(),
                };
                let key = warning_key_for("warning", &title, message, &[], &None);
                WarningNotice {
                    severity: "warning".to_string(),
                    title,
                    message: message.clone(),
                    details: Vec::new(),
                    copy_link: None,
                    position: "top-right".to_string(),
                    persistent: true,
                    key,
                }
            })
            .collect();
        let next_keys: std::collections::HashSet<String> =
            notices.iter().map(|n| n.key.clone()).collect();
        let previous_keys = std::mem::replace(&mut self.config_warning_keys, next_keys.clone());
        let mut kept: Vec<WarningNotice> = Vec::new();
        for shown in self.warning_notices.drain(..) {
            if !previous_keys.contains(&shown.key) || next_keys.contains(&shown.key) {
                kept.push(shown);
            }
        }
        let appeared: Vec<WarningNotice> = notices
            .into_iter()
            .filter(|n| !previous_keys.contains(&n.key))
            .collect();
        kept.extend(appeared);
        self.warning_notices = kept;
    }

    pub fn mark_session_warning_shown(&mut self, session_id: &str, key: &str) {
        self.shown_session_warning_keys
            .entry(session_id.to_string())
            .or_default()
            .insert(key.to_string());
    }

    pub fn forget_session_warnings(&mut self, session_id: &str) {
        self.shown_session_warning_keys.remove(session_id);
    }
}


pub const MAX_WARNINGS: usize = 50;

pub const SESSION_TEARDOWN_GEN_CAP: usize = 200;

#[derive(Clone)]
pub struct WarningNotice {
    pub severity: String,
    pub title: String,
    pub message: String,
    pub details: Vec<(String, String)>,
    pub copy_link: Option<(String, String, String)>,
    pub position: String,
    pub persistent: bool,
    pub key: String,
}

pub fn warning_key_for(
    severity: &str,
    title: &str,
    message: &str,
    details: &[(String, String)],
    copy_link: &Option<(String, String, String)>,
) -> String {
    let details_json = serde_json::to_string(
        &details
            .iter()
            .map(|(label, value)| json!({ "label": label, "value": value }))
            .collect::<Vec<_>>(),
    )
    .unwrap_or_else(|_| "[]".to_string());
    let copy_json = match copy_link {
        Some((label, copied_label, url)) => serde_json::to_string(
            &json!({ "label": label, "copiedLabel": copied_label, "url": url }),
        )
        .unwrap_or_else(|_| "null".to_string()),
        None => "null".to_string(),
    };
    format!("notice:{severity}:{title}:{message}:{details_json}:{copy_json}")
}

pub fn is_error_warning_text(text: &str, error_label: &str) -> bool {
    if text.starts_with(&format!("{error_label}:")) {
        return true;
    }
    let lower = text.to_lowercase();
    if lower.contains("error") || lower.contains("failed") || text.contains("\u{5931}\u{8d25}") {
        return true;
    }
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'4'
            && bytes[i + 1].is_ascii_digit()
            && bytes[i + 2].is_ascii_digit()
            && (i == 0 || !bytes[i - 1].is_ascii_digit())
            && (i + 3 >= bytes.len() || !bytes[i + 3].is_ascii_digit())
        {
            return true;
        }
        i += 1;
    }
    false
}
