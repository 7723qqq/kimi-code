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

pub trait SessionLookup {
    fn active_session_id(&self) -> Option<String>;
    fn connection(&self) -> Value;
    fn has_session(&self, session_id: &str) -> bool;
}

pub trait WarningApi {
    fn get_session_warnings(&mut self, session_id: &str, aborted: bool) -> Result<Vec<SessionWarning>, ()>;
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