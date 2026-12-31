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
        warnings_store().lock().unwrap_or_else(|error| error.into_inner()).dismiss_warning(key);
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


use crate::packages::app_core::src::api::types::AppNoticeDetail;
use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone)]
pub struct WarningsStoreState {
    pub warnings: Vec<WarningNotice>,
    pending_notices: Vec<WarningNotice>,
    shown_session_warning_keys: std::collections::HashMap<String, std::collections::HashSet<String>>,
}

impl Default for WarningsStoreState {
    fn default() -> Self {
        Self { warnings: Vec::new(), pending_notices: Vec::new(), shown_session_warning_keys: Default::default() }
    }
}

impl WarningsStoreState {
    pub fn has_session_warning_shown(&self, session_id: &str, key: &str) -> bool {
        self.shown_session_warning_keys.get(session_id).is_some_and(|keys| keys.contains(key))
    }

    pub fn mark_session_warning_shown(&mut self, session_id: &str, key: &str) {
        self.shown_session_warning_keys.entry(session_id.to_string()).or_default().insert(key.to_string());
    }

    pub fn forget_session_warnings(&mut self, session_id: &str) { self.shown_session_warning_keys.remove(session_id); }

    pub fn set_warnings(&mut self, notices: Vec<WarningNotice>) {
        self.warnings = notices;
        if self.warnings.len() > MAX_WARNINGS {
            let drain = self.warnings.len() - MAX_WARNINGS;
            self.warnings.drain(0..drain);
        }
        self.pending_notices = self.warnings.clone();
    }

    pub fn push_warning(&mut self, notice: WarningNotice) {
        if self.warnings.iter().any(|existing| existing.key == notice.key) {
            return;
        }
        self.pending_notices.push(notice.clone());
        if self.pending_notices.len() > MAX_WARNINGS {
            let overflow = self.pending_notices.len() - MAX_WARNINGS;
            self.pending_notices.drain(0..overflow);
        }
        self.warnings.push(notice);
        if self.warnings.len() > MAX_WARNINGS {
            let drain = self.warnings.len() - MAX_WARNINGS;
            self.warnings.drain(0..drain);
        }
    }

    pub fn dismiss_warning(&mut self, key: &str) {
        self.warnings.retain(|warning| warning.key != key);
        self.pending_notices.retain(|warning| warning.key != key);
    }

    pub fn dismiss_ws_error(&mut self, locale: Locale) {
        let title = t(locale, "warnings.wsTitle");
        self.warnings.retain(|warning| !(warning.severity == "error" && warning.title == title));
        self.pending_notices.retain(|warning| !(warning.severity == "error" && warning.title == title));
    }

    pub fn push_ws_error(&mut self, locale: Locale, position: &str, message: &str) {
        let title = t(locale, "warnings.wsTitle").to_string();
        if self
            .warnings
            .iter()
            .any(|warning| warning.severity == "error" && warning.title == title && warning.message == message)
        {
            return;
        }
        let key = warning_key_for("error", &title, message, &[], &None);
        self.push_warning(WarningNotice {
            severity: "error".into(),
            title,
            message: message.to_string(),
            details: Vec::new(),
            copy_link: None,
            position: position.to_string(),
            persistent: false,
            key,
        });
    }
}

pub fn warnings_store() -> std::sync::Arc<std::sync::Mutex<WarningsStoreState>> {
    static STORE: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<WarningsStoreState>>> = std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(WarningsStoreState::default()))).clone()
}

pub fn warningsStore() -> std::sync::Arc<std::sync::Mutex<WarningsStoreState>> {
    warnings_store()
}

pub fn push_shared_operation_failure(operation: &str, message: &str, session_id: Option<&str>) {
    let locale = Locale::parse(&crate::packages::app_client::src::client::deps::client_locale());
    let notice = operation_failure_notice(operation, message, None, None, session_id, "bottom-right", locale);
    warnings_store().lock().unwrap_or_else(|error| error.into_inner()).push_warning(notice);
}

pub fn take_pending_warning_notices() -> Vec<WarningNotice> {
    std::mem::take(&mut warnings_store().lock().unwrap_or_else(|error| error.into_inner()).pending_notices)
}

pub fn warning_detail(label_key: &str, value: Option<&Value>, locale: Locale) -> Option<AppNoticeDetail> {
    let value = value?;
    if value.is_null() || value.as_str() == Some("") {
        return None;
    }
    Some(AppNoticeDetail {
        label: t(locale, &format!("warnings.details.{label_key}")).to_string(),
        value: match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        },
    })
}

pub fn warningDetail(label_key: &str, value: Option<&Value>, locale: Locale) -> Option<AppNoticeDetail> {
    warning_detail(label_key, value, locale)
}

pub fn operation_failure_notice(
    operation: &str,
    error_message: &str,
    title: Option<&str>,
    message: Option<&str>,
    session_id: Option<&str>,
    position: &str,
    locale: Locale,
) -> WarningNotice {
    let mut details: Vec<(String, String)> = Vec::new();
    details.push((
        t(locale, "warnings.details.operation").to_string(),
        operation.to_string(),
    ));
    if let Some(session_id) = session_id.filter(|id| !id.is_empty()) {
        details.push((
            t(locale, "warnings.details.sessionId").to_string(),
            session_id.to_string(),
        ));
    }
    details.push((
        t(locale, "warnings.details.message").to_string(),
        error_message.to_string(),
    ));
    let title = title
        .map(str::to_string)
        .unwrap_or_else(|| t(locale, "warnings.operationFailedTitle").to_string());
    let message = message
        .map(str::to_string)
        .unwrap_or_else(|| t(locale, "warnings.operationFailedMessage").to_string());
    let key = warning_key_for("error", &title, &message, &details, &None);
    WarningNotice {
        severity: "error".into(),
        title,
        message,
        details,
        copy_link: None,
        position: position.to_string(),
        persistent: false,
        key,
    }
}

pub fn operationFailureNotice(
    operation: &str,
    error_message: &str,
    title: Option<&str>,
    message: Option<&str>,
    session_id: Option<&str>,
    position: &str,
    locale: Locale,
) -> WarningNotice {
    operation_failure_notice(operation, error_message, title, message, session_id, position, locale)
}

pub const MAX_WARNINGS_LIMIT: usize = 50;

pub fn warning_key(warning: &WarningNotice) -> String {
    warning_key_for(
        &warning.severity,
        &warning.title,
        &warning.message,
        &warning.details,
        &warning.copy_link,
    )
}

pub fn normalize_warning(warning: &str, position: Option<&str>, locale: Locale) -> WarningNotice {
    let label = format!("{}:", t(locale, "warnings.errorLabel"));
    let lower = warning.to_ascii_lowercase();
    let is_err = warning.starts_with(&label)
        || lower.contains("error")
        || lower.contains("failed")
        || warning.contains("失败");
    let severity = if is_err { "error" } else { "warning" }.to_string();
    let pos = position.unwrap_or("bottom-right").to_string();
    let details = Vec::new();
    let key = warning_key_for(&severity, warning, "", &details, &None);
    WarningNotice {
        severity,
        title: warning.to_string(),
        message: String::new(),
        details,
        copy_link: None,
        position: pos,
        persistent: false,
        key,
    }
}

pub fn with_warning_limit(mut list: Vec<WarningNotice>) -> Vec<WarningNotice> {
    if list.len() > MAX_WARNINGS_LIMIT {
        let drop = list.len() - MAX_WARNINGS_LIMIT;
        list.drain(..drop);
    }
    list
}

pub fn error_details(
    operation: &str,
    error_message: &str,
    session_id: Option<&str>,
    locale: Locale,
) -> Vec<(String, String)> {
    let mut details = vec![(
        t(locale, "warnings.details.operation").to_string(),
        operation.to_string(),
    )];
    if let Some(sid) = session_id.filter(|s| !s.is_empty()) {
        details.push((
            t(locale, "warnings.details.sessionId").to_string(),
            sid.to_string(),
        ));
    }
    details.push((
        t(locale, "warnings.details.message").to_string(),
        error_message.to_string(),
    ));
    details
}

pub fn has_session_warning_shown(
    shown: &std::collections::HashMap<String, std::collections::HashSet<String>>,
    session_id: &str,
    key: &str,
) -> bool {
    shown.get(session_id).is_some_and(|set| set.contains(key))
}

pub fn forget_config_warnings(
    warnings: &mut Vec<WarningNotice>,
    config_keys: &mut std::collections::HashSet<String>,
) {
    let forgotten = std::mem::take(config_keys);
    warnings.retain(|w| !forgotten.contains(&warning_key(w)));
}

pub fn reset_warnings(
    warnings: &mut Vec<WarningNotice>,
    config_keys: &mut std::collections::HashSet<String>,
) {
    warnings.clear();
    config_keys.clear();
}
