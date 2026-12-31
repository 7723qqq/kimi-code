//! Port of `packages/app-client/src/composables/useWarningActions.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWarningActions.ts";
pub const TS_LINES: usize = 44;

#[derive(Clone, Debug, PartialEq)]
pub struct SessionWarning {
    pub code: String,
    pub message: String,
    pub severity: String,
}

pub trait WarningStore {
    fn has_session_warning_shown(&self, session_id: &str, key: &str) -> bool;
    fn mark_session_warning_shown(&mut self, session_id: &str, key: &str);
    fn push_warning(&mut self, severity: &str, title: &str);
    fn push_operation_failure_context(&mut self, active_session_id: Option<&str>, connection: &Value);
    fn push_operation_failure(&mut self, operation: &str, err: &str, opts: Option<&Value>);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopWarningStore {
    pub shown: std::collections::BTreeSet<(String, String)>,
    pub warnings: Vec<(String, String)>,
    pub failures: Vec<(String, String)>,
    pub active_session_id: Option<String>,
    pub connection: Value,
}

impl WarningStore for DesktopWarningStore {
    fn has_session_warning_shown(&self, session_id: &str, key: &str) -> bool {
        self.shown.contains(&(session_id.to_string(), key.to_string()))
            || crate::packages::app_client::src::stores::warnings::warnings_store().lock().unwrap_or_else(|error| error.into_inner()).has_session_warning_shown(session_id, key)
    }
    fn mark_session_warning_shown(&mut self, session_id: &str, key: &str) {
        self.shown.insert((session_id.to_string(), key.to_string()));
        crate::packages::app_client::src::stores::warnings::warnings_store().lock().unwrap_or_else(|error| error.into_inner()).mark_session_warning_shown(session_id, key);
    }
    fn push_warning(&mut self, severity: &str, title: &str) {
        use crate::packages::app_client::src::stores::warnings::{WarningNotice, warning_key_for, warnings_store};
        let key = warning_key_for(severity, title, "", &[], &None);
        warnings_store().lock().unwrap_or_else(|error| error.into_inner()).push_warning(WarningNotice {
            severity: severity.into(), title: title.into(), message: String::new(), details: Vec::new(), copy_link: None,
            position: "bottom-right".into(), persistent: false, key,
        });
        self.warnings.push((severity.to_string(), title.to_string()));
    }
    fn push_operation_failure_context(&mut self, active_session_id: Option<&str>, connection: &Value) {
        self.active_session_id = active_session_id.map(str::to_string);
        self.connection = connection.clone();
    }
    fn push_operation_failure(&mut self, operation: &str, err: &str, opts: Option<&Value>) {
        use crate::packages::app_client::src::stores::warnings::{operation_failure_notice, warnings_store};
        let session = opts.and_then(|opts| opts.get("sessionId")).and_then(Value::as_str).or(self.active_session_id.as_deref());
        let locale = crate::i18n::Locale::parse(&crate::packages::app_client::src::client::deps::client_locale());
        let mut notice = operation_failure_notice(operation, err,
            opts.and_then(|opts| opts.get("title")).and_then(Value::as_str), opts.and_then(|opts| opts.get("message")).and_then(Value::as_str),
            session, "bottom-right", locale);
        if !self.connection.is_null() {
            notice.details.push((crate::packages::app_client::src::client::deps::t("warnings.details.connection", None), self.connection.to_string()));
        }
        warnings_store().lock().unwrap_or_else(|error| error.into_inner()).push_warning(notice);
        self.failures.push((operation.to_string(), err.to_string()));
    }
}

pub trait SessionLookup {
    fn active_session_id(&self) -> Option<String>;
    fn connection(&self) -> Value;
    fn has_session(&self, session_id: &str) -> bool;
}

pub trait WarningApi {
    fn get_session_warnings(&mut self, session_id: &str, aborted: bool) -> Result<Vec<SessionWarning>, ()>;
}

#[derive(Default)]
pub struct DesktopWarningApi;

impl WarningApi for DesktopWarningApi {
    fn get_session_warnings(&mut self, session_id: &str, aborted: bool) -> Result<Vec<SessionWarning>, ()> {
        if aborted { return Err(()); }
        let data = crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| api.call("getSessionWarnings", &serde_json::json!([session_id]))).map_err(|_| ())?;
        data.as_array().ok_or(())?.iter().map(|warning| Ok(SessionWarning {
            code: warning.get("code").and_then(Value::as_str).ok_or(())?.to_string(),
            message: warning.get("message").and_then(Value::as_str).ok_or(())?.to_string(),
            severity: warning.get("severity").and_then(Value::as_str).ok_or(())?.to_string(),
        })).collect()
    }
}

pub fn push_operation_failure(
    warnings: &mut impl WarningStore,
    sessions: &impl SessionLookup,
    operation: &str,
    err: &str,
    opts: Option<&Value>,
) {
    let active = sessions.active_session_id();
    let connection = sessions.connection();
    warnings.push_operation_failure_context(active.as_deref(), &connection);
    warnings.push_operation_failure(operation, err, opts);
}

pub fn refresh_session_warnings(
    warnings: &mut impl WarningStore,
    sessions: &impl SessionLookup,
    api: &mut impl WarningApi,
    translate: &impl Fn(&str) -> String,
    session_id: &str,
    aborted: bool,
) {
    if aborted {
        return;
    }
    let Ok(list) = api.get_session_warnings(session_id, false) else {
        return;
    };
    if aborted || !sessions.has_session(session_id) {
        return;
    }
    let label = translate("warnings.noteLabel");
    for warning in list {
        let key = format!("{} {}", warning.code, warning.message);
        if warnings.has_session_warning_shown(session_id, &key) {
            continue;
        }
        warnings.mark_session_warning_shown(session_id, &key);
        warnings.push_warning(&warning.severity, &format!("{label}: {}", warning.message));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Warnings {
        context: Option<Vec<String>>,
        pushed: Vec<(String, String)>,
        shown: Vec<String>,
    }
    impl WarningStore for Warnings {
        fn has_session_warning_shown(&self, session_id: &str, key: &str) -> bool {
            self.shown.contains(&format!("{session_id}:{key}"))
        }
        fn mark_session_warning_shown(&mut self, session_id: &str, key: &str) {
            self.shown.push(format!("{session_id}:{key}"));
        }
        fn push_warning(&mut self, severity: &str, title: &str) {
            self.pushed.push((severity.to_string(), title.to_string()));
        }
        fn push_operation_failure_context(&mut self, active: Option<&str>, _connection: &Value) {
            self.context = Some(vec![active.unwrap_or("").to_string()]);
        }
        fn push_operation_failure(&mut self, operation: &str, err: &str, _opts: Option<&Value>) {
            self.pushed.push(("op".to_string(), format!("{operation}:{err}")));
        }
    }
    struct Sessions;
    impl SessionLookup for Sessions {
        fn active_session_id(&self) -> Option<String> { Some("s1".into()) }
        fn connection(&self) -> Value { Value::Null }
        fn has_session(&self, id: &str) -> bool { id == "s1" }
    }
    struct Api;
    impl WarningApi for Api {
        fn get_session_warnings(&mut self, _: &str, _: bool) -> Result<Vec<SessionWarning>, ()> {
            Ok(vec![SessionWarning { code: "c1".into(), message: "m1".into(), severity: "warn".into() }])
        }
    }

    #[core::prelude::v1::test]
    fn pushes_failures_and_dedupes_warnings() {
        let mut w = Warnings::default();
        push_operation_failure(&mut w, &Sessions, "save", "boom", None);
        assert_eq!(w.context.as_ref().unwrap()[0], "s1");
        assert_eq!(w.pushed[0].1, "save:boom");
        let t = |k: &str| if k == "warnings.noteLabel" { "Note".to_string() } else { k.to_string() };
        refresh_session_warnings(&mut w, &Sessions, &mut Api, &t, "s1", false);
        assert_eq!(w.pushed[1], ("warn".to_string(), "Note: m1".to_string()));
        refresh_session_warnings(&mut w, &Sessions, &mut Api, &t, "s1", false);
        assert_eq!(w.pushed.len(), 2);
        refresh_session_warnings(&mut w, &Sessions, &mut Api, &t, "s1", true);
    }
}