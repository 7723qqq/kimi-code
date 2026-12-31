//! Port of `packages/app-components/src/dialogs/HelloWorldStatusDialog.vue` (174 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppHelloWorldStatus;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/HelloWorldStatusDialog.vue";
pub const TS_LINES: usize = 174;

pub const TS_FUNCTIONS: &[&str] = &["canAdvance", "itemMark", "refresh", "advance"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn can_advance(loading: bool, has_run: bool) -> bool {
    !loading && has_run
}

pub fn item_mark(done: bool) -> &'static str {
    if done {
        "✓"
    } else {
        "·"
    }
}

pub fn hello_world_status_dialog_el(
    items: &[(String, bool)],
    error_text: Option<&str>,
    th: Theme,
) -> Div {
    let mut dialog = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(6.));
    if let Some(err) = error_text.filter(|s| !s.is_empty()) {
        dialog = dialog.child(div().text_size(px(11.)).text_color(th.danger).child(err.to_string()));
    }
    for (label, done) in items {
        dialog = dialog.child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.))
                .text_size(px(12.))
                .child(div().text_color(if *done { th.success } else { th.faint }).child(item_mark(*done)))
                .child(div().text_color(th.text).child(label.clone())),
        );
    }
    dialog
}

pub trait HelloWorldStatusDialogHost {
    fn get_session_hello_world(&mut self, session_id: &str) -> Result<AppHelloWorldStatus, String>;
    fn advance_session_hello_world(
        &mut self,
        session_id: &str,
        action: &str,
    ) -> Result<AppHelloWorldStatus, String>;
}

#[derive(Default)]
pub struct DesktopHelloWorldStatusDialogHost;

impl HelloWorldStatusDialogHost for DesktopHelloWorldStatusDialogHost {
    fn get_session_hello_world(&mut self, session_id: &str) -> Result<AppHelloWorldStatus, String> {
        native_hello_world_status("getSessionHelloWorld", serde_json::json!([session_id]))
    }
    fn advance_session_hello_world(&mut self, session_id: &str, action: &str) -> Result<AppHelloWorldStatus, String> {
        native_hello_world_status("advanceSessionHelloWorld", serde_json::json!([session_id, action]))
    }
}

fn native_hello_world_status(method: &str, arguments: Value) -> Result<AppHelloWorldStatus, String> {
    let value = crate::packages::app_components::src::composables::desktopHost::call(method, arguments)?;
    let active = value.get("active").and_then(Value::as_bool).ok_or("hello world status requires active")?;
    Ok(AppHelloWorldStatus { active, run: value["run"].clone() })
}

#[derive(Clone, Debug, PartialEq)]
pub enum HelloWorldStatusDialogEvent {
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HelloWorldStatusDialogState {
    pub open: bool,
    pub session_id: Option<String>,
    pub loading: bool,
    pub error_text: Option<String>,
    pub status: Option<AppHelloWorldStatus>,
    pub events: Vec<HelloWorldStatusDialogEvent>,
}

impl Default for HelloWorldStatusDialogState {
    fn default() -> Self {
        Self {
            open: false,
            session_id: None,
            loading: false,
            error_text: None,
            status: None,
            events: Vec::new(),
        }
    }
}

impl HelloWorldStatusDialogState {
    pub fn new(open: bool, session_id: Option<&str>) -> Self {
        Self {
            open,
            session_id: session_id.map(str::to_string),
            ..Self::default()
        }
    }

    pub fn sync_props(
        &mut self,
        host: &mut dyn HelloWorldStatusDialogHost,
        open: bool,
        session_id: Option<&str>,
    ) -> bool {
        let opened = open && (!self.open || self.session_id.as_deref() != session_id);
        self.open = open;
        self.session_id = session_id.map(str::to_string);
        if opened {
            self.refresh(host);
            return true;
        }
        false
    }

    pub fn on_mounted(&mut self, host: &mut dyn HelloWorldStatusDialogHost) {
        if self.open {
            self.refresh(host);
        }
    }

    pub fn refresh(&mut self, host: &mut dyn HelloWorldStatusDialogHost) {
        let Some(session_id) = self.session_id.clone() else {
            return;
        };
        self.loading = true;
        self.error_text = None;
        match host.get_session_hello_world(&session_id) {
            Ok(status) => self.status = Some(status),
            Err(error) => self.error_text = Some(error),
        }
        self.loading = false;
    }

    pub fn has_run(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|status| !status.run.is_null())
    }

    pub fn can_advance(&self) -> bool {
        can_advance(self.loading, self.has_run())
    }

    pub fn advance(&mut self, host: &mut dyn HelloWorldStatusDialogHost) -> bool {
        let Some(session_id) = self.session_id.clone() else {
            return false;
        };
        if !self.can_advance() {
            return false;
        }
        self.loading = true;
        self.error_text = None;
        match host.advance_session_hello_world(&session_id, "next") {
            Ok(status) => self.status = Some(status),
            Err(error) => self.error_text = Some(error),
        }
        self.loading = false;
        self.error_text.is_none()
    }

    pub fn run_items(&self) -> Vec<Value> {
        self.status
            .as_ref()
            .and_then(|status| status.run.get("items"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    pub fn stage(&self) -> Option<String> {
        self.status
            .as_ref()
            .and_then(|status| status.run.get("stage").and_then(Value::as_str))
            .map(str::to_string)
    }

    pub fn close(&mut self) {
        self.events.push(HelloWorldStatusDialogEvent::Close);
    }
}

fn error_message(error: &str) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Host {
        current: Result<AppHelloWorldStatus, String>,
        advanced: Result<AppHelloWorldStatus, String>,
        advance_calls: Vec<(String, String)>,
    }

    impl HelloWorldStatusDialogHost for Host {
        fn get_session_hello_world(&mut self, _session_id: &str) -> Result<AppHelloWorldStatus, String> {
            self.current.clone()
        }
        fn advance_session_hello_world(
            &mut self,
            session_id: &str,
            action: &str,
        ) -> Result<AppHelloWorldStatus, String> {
            self.advance_calls.push((session_id.to_string(), action.to_string()));
            self.advanced.clone()
        }
    }

    fn status(stage: &str) -> AppHelloWorldStatus {
        AppHelloWorldStatus {
            active: true,
            run: json!({"stage": stage, "items": [{"id": "a", "done": true}]}),
        }
    }

    #[core::prelude::v1::test]
    fn gates_advance_action_and_formats_item_marks() {
        assert!(can_advance(false, true));
        assert!(!can_advance(true, true));
        assert!(!can_advance(false, false));
        assert_eq!(item_mark(true), "✓");
        assert_eq!(item_mark(false), "·");
    }

    #[core::prelude::v1::test]
    fn refreshes_advances_and_reports_errors() {
        let mut host = Host {
            current: Ok(status("first")),
            advanced: Ok(status("second")),
            advance_calls: Vec::new(),
        };
        let mut state = HelloWorldStatusDialogState::default();
        state.on_mounted(&mut host);
        let changed = state.sync_props(&mut host, true, Some("s1"));
        assert!(changed);
        assert!(!state.loading);
        assert_eq!(state.stage().as_deref(), Some("first"));
        assert_eq!(state.run_items().len(), 1);
        assert!(state.can_advance());
        assert!(state.advance(&mut host));
        assert_eq!(host.advance_calls, vec![("s1".into(), "next".into())]);
        assert_eq!(state.stage().as_deref(), Some("second"));

        host.current = Err("gone".into());
        state.refresh(&mut host);
        assert_eq!(state.error_text.as_deref(), Some("gone"));
        host.advanced = Err("denied".into());
        state.status = Some(status("again"));
        assert!(!state.advance(&mut host));
        assert_eq!(state.error_text.as_deref(), Some("denied"));
        state.status = Some(AppHelloWorldStatus { active: false, run: Value::Null });
        assert!(!state.can_advance());
        assert!(!state.advance(&mut host));
        state.close();
        assert_eq!(state.events, vec![HelloWorldStatusDialogEvent::Close]);
    }
}
