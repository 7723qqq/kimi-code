//! Port of `apps/desktop/src/renderer/components/chat/SessionInfoContext.vue` (123 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/SessionInfoContext.vue";
pub const TS_LINES: usize = 123;

pub const TS_FUNCTIONS: &[&str] = &["isLoading", "errorMessage", "toggleExpanded"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub state: Value,
    pub ctxUsed: Option<f64>,
    pub ctxMax: Option<f64>,
    pub loopControl: Value,
    pub canCompact: bool,
    pub compactPhase: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionInfoContextState {
    pub expanded: bool,
}

impl Default for SessionInfoContextState {
    fn default() -> Self {
        Self { expanded: true }
    }
}

impl SessionInfoContextState {
    pub fn toggle(&mut self) -> bool {
        self.expanded = !self.expanded;
        self.expanded
    }
}

pub fn is_loading(state: &Value) -> bool {
    state.get("status").and_then(Value::as_str) == Some("loading")
}

pub fn error_message(state: &Value) -> &str {
    if state.get("status").and_then(Value::as_str) == Some("error") {
        state.get("message").and_then(Value::as_str).unwrap_or("")
    } else {
        ""
    }
}

pub fn session_info_context_el(state: &Value, body: Option<AnyElement>, th: Theme) -> Div {
    let err = error_message(state);
    let mut root = div().flex().flex_col().gap(px(6.));
    if is_loading(state) {
        root = root.child(div().text_size(px(11.)).text_color(th.faint).child("Loading…"));
    } else if !err.is_empty() {
        root = root.child(div().text_size(px(11.)).text_color(th.danger).child(err.to_string()));
    } else if let Some(b) = body {
        root = root.child(b);
    }
    root
}

pub fn snapshot_value(state: &Value) -> Option<&Value> {
    state.get("value").filter(|v| !v.is_null())
}

pub fn toggle_expanded(expanded: &mut bool) -> bool {
    *expanded = !*expanded;
    *expanded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn projects_loading_error_and_expand_state() {
        let mut s = SessionInfoContextState::default();
        assert!(s.expanded);
        assert!(!s.toggle());
        assert!(is_loading(&json!({ "status": "loading" })));
        assert!(!is_loading(&json!({ "status": "ready" })));
        assert_eq!(error_message(&json!({ "status": "error", "message": "boom" })), "boom");
        assert_eq!(error_message(&json!({ "status": "ready", "message": "ignored" })), "");
        assert!(snapshot_value(&json!({ "value": { "used": 1 } })).is_some());
        assert!(snapshot_value(&json!({ "value": null })).is_none());
    }
}
