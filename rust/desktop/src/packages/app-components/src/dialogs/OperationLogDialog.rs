//! Port of `packages/app-components/src/dialogs/OperationLogDialog.vue` (156 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppOperationRecord;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/OperationLogDialog.vue";
pub const TS_LINES: usize = 156;

pub const TS_FUNCTIONS: &[&str] = &[
    "isOperationLogDisabledError",
    "actionsDisabled",
    "refresh",
    "runUndo",
    "runRedo",
    "runRestore",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const OPERATION_LOG_DISABLED_CODE: i64 = 40951;

pub fn is_operation_log_disabled_error(code: Option<i64>, message: &str) -> bool {
    code == Some(OPERATION_LOG_DISABLED_CODE) && message.contains("disabled")
}

pub fn actions_disabled(busy: bool, disabled: bool) -> bool {
    busy || disabled
}

pub fn operation_log_dialog_el(
    operations: &[AppOperationRecord],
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
    for op in operations {
        dialog = dialog.child(
            div()
                .rounded(px(8.))
                .bg(th.sunken)
                .px(px(10.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(op.id.clone()),
        );
    }
    dialog
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DialogApiError {
    pub is_daemon_api: bool,
    pub code: Option<i64>,
    pub message: String,
}

impl DialogApiError {
    pub fn other(message: &str) -> Self {
        Self { is_daemon_api: false, code: None, message: message.to_string() }
    }

    pub fn api(code: i64, message: &str) -> Self {
        Self { is_daemon_api: true, code: Some(code), message: message.to_string() }
    }
}

pub trait OperationLogDialogHost {
    fn list_session_operations(
        &mut self,
        session_id: &str,
        limit: usize,
    ) -> Result<Vec<AppOperationRecord>, DialogApiError>;
    fn undo_session_operation(&mut self, session_id: &str) -> Result<(), DialogApiError>;
    fn redo_session_operation(&mut self, session_id: &str) -> Result<(), DialogApiError>;
    fn restore_session_operation(
        &mut self,
        session_id: &str,
        operation_id: &str,
    ) -> Result<(), DialogApiError>;
}

#[derive(Default)]
pub struct DesktopOperationLogDialogHost;

impl DesktopOperationLogDialogHost {
    fn error(message: String) -> DialogApiError {
        let code = crate::packages::app_components::src::composables::desktopHost::api_code(&message);
        DialogApiError { is_daemon_api: code.is_some(), code, message }
    }
    fn action(method: &str, arguments: Value) -> Result<(), DialogApiError> {
        crate::packages::app_components::src::composables::desktopHost::call(method, arguments).map(|_| ()).map_err(Self::error)
    }
}

impl OperationLogDialogHost for DesktopOperationLogDialogHost {
    fn list_session_operations(&mut self, session_id: &str, limit: usize) -> Result<Vec<AppOperationRecord>, DialogApiError> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::call("listSessionOperations", serde_json::json!([session_id, limit])).and_then(|value| host::array(&value)?.iter().map(host::operation).collect()).map_err(Self::error)
    }
    fn undo_session_operation(&mut self, session_id: &str) -> Result<(), DialogApiError> { Self::action("undoSessionOperation", serde_json::json!([session_id])) }
    fn redo_session_operation(&mut self, session_id: &str) -> Result<(), DialogApiError> { Self::action("redoSessionOperation", serde_json::json!([session_id])) }
    fn restore_session_operation(&mut self, session_id: &str, operation_id: &str) -> Result<(), DialogApiError> {
        Self::action("restoreSessionOperation", serde_json::json!([session_id, operation_id]))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum OperationLogDialogEvent {
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OperationLogDialogState {
    pub open: bool,
    pub session_id: Option<String>,
    pub operations: Vec<AppOperationRecord>,
    pub loading: bool,
    pub busy: bool,
    pub disabled: bool,
    pub error_text: Option<String>,
    pub events: Vec<OperationLogDialogEvent>,
}

impl Default for OperationLogDialogState {
    fn default() -> Self {
        Self {
            open: false,
            session_id: None,
            operations: Vec::new(),
            loading: false,
            busy: false,
            disabled: false,
            error_text: None,
            events: Vec::new(),
        }
    }
}

impl OperationLogDialogState {
    pub fn new(open: bool, session_id: Option<&str>) -> Self {
        Self {
            open,
            session_id: session_id.map(str::to_string),
            ..Self::default()
        }
    }

    pub fn sync_props(
        &mut self,
        host: &mut dyn OperationLogDialogHost,
        open: bool,
        session_id: Option<&str>,
    ) -> bool {
        let trigger = open && (!self.open || self.session_id.as_deref() != session_id);
        self.open = open;
        self.session_id = session_id.map(str::to_string);
        if trigger {
            self.refresh(host);
            return true;
        }
        false
    }

    pub fn on_mounted(&mut self, host: &mut dyn OperationLogDialogHost) {
        if self.open {
            self.refresh(host);
        }
    }

    pub fn refresh(&mut self, host: &mut dyn OperationLogDialogHost) {
        let Some(session_id) = self.session_id.clone() else {
            return;
        };
        self.loading = true;
        self.error_text = None;
        self.disabled = false;
        match host.list_session_operations(&session_id, 50) {
            Ok(operations) => self.operations = operations,
            Err(error) => {
                if error.is_daemon_api
                    && is_operation_log_disabled_error(error.code, &error.message)
                {
                    self.disabled = true;
                } else {
                    self.error_text = Some(error.message);
                }
            }
        }
        self.loading = false;
    }

    fn run_action(
        &mut self,
        host: &mut dyn OperationLogDialogHost,
        action: impl FnOnce(&mut dyn OperationLogDialogHost, &str) -> Result<(), DialogApiError>,
    ) -> bool {
        let Some(session_id) = self.session_id.clone() else {
            return false;
        };
        self.busy = true;
        self.error_text = None;
        let result = action(host, &session_id);
        match result {
            Ok(()) => {
                self.busy = false;
                self.refresh(host);
                true
            }
            Err(error) => {
                self.error_text = Some(error.message);
                self.busy = false;
                false
            }
        }
    }

    pub fn run_undo(&mut self, host: &mut dyn OperationLogDialogHost) -> bool {
        self.run_action(host, |host, session_id| host.undo_session_operation(session_id))
    }

    pub fn run_redo(&mut self, host: &mut dyn OperationLogDialogHost) -> bool {
        self.run_action(host, |host, session_id| host.redo_session_operation(session_id))
    }

    pub fn run_restore(&mut self, host: &mut dyn OperationLogDialogHost, id: &str) -> bool {
        let id = id.to_string();
        self.run_action(host, |host, session_id| {
            host.restore_session_operation(session_id, &id)
        })
    }

    pub fn actions_disabled(&self) -> bool {
        actions_disabled(self.busy, self.disabled)
    }

    pub fn close(&mut self) {
        self.events.push(OperationLogDialogEvent::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        ops: Result<Vec<AppOperationRecord>, DialogApiError>,
        undo: Result<(), DialogApiError>,
        redo: Result<(), DialogApiError>,
        restore: Result<(), DialogApiError>,
        calls: Vec<String>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                ops: Ok(vec![AppOperationRecord { id: "op1".into(), ..Default::default() }]),
                undo: Ok(()),
                redo: Ok(()),
                restore: Ok(()),
                calls: Vec::new(),
            }
        }
    }

    impl OperationLogDialogHost for Host {
        fn list_session_operations(
            &mut self,
            session_id: &str,
            limit: usize,
        ) -> Result<Vec<AppOperationRecord>, DialogApiError> {
            self.calls.push(format!("list:{session_id}:{limit}"));
            self.ops.clone()
        }
        fn undo_session_operation(&mut self, session_id: &str) -> Result<(), DialogApiError> {
            self.calls.push(format!("undo:{session_id}"));
            self.undo.clone()
        }
        fn redo_session_operation(&mut self, session_id: &str) -> Result<(), DialogApiError> {
            self.calls.push(format!("redo:{session_id}"));
            self.redo.clone()
        }
        fn restore_session_operation(
            &mut self,
            session_id: &str,
            operation_id: &str,
        ) -> Result<(), DialogApiError> {
            self.calls.push(format!("restore:{session_id}:{operation_id}"));
            self.restore.clone()
        }
    }

    #[core::prelude::v1::test]
    fn recognizes_disabled_operation_log_daemon_error() {
        assert!(is_operation_log_disabled_error(Some(40951), "operation log is disabled"));
        assert!(!is_operation_log_disabled_error(Some(40951), "other error"));
        assert!(!is_operation_log_disabled_error(Some(500), "disabled"));
        assert!(actions_disabled(false, true));
        assert!(!actions_disabled(false, false));
    }

    #[core::prelude::v1::test]
    fn refreshes_runs_operations_and_maps_errors() {
        let mut host = Host::default();
        let mut state = OperationLogDialogState::default();
        state.on_mounted(&mut host);
        assert!(state.sync_props(&mut host, true, Some("s1")));
        assert_eq!(state.operations.len(), 1);
        assert!(state.run_undo(&mut host));
        assert!(state.run_redo(&mut host));
        assert!(state.run_restore(&mut host, "op1"));
        assert_eq!(
            host.calls,
            vec![
                "list:s1:50",
                "undo:s1",
                "list:s1:50",
                "redo:s1",
                "list:s1:50",
                "restore:s1:op1",
                "list:s1:50"
            ]
        );
        assert!(!state.actions_disabled());

        host.undo = Err(DialogApiError::other("denied"));
        assert!(!state.run_undo(&mut host));
        assert_eq!(state.error_text.as_deref(), Some("denied"));
        assert!(!state.busy);

        host.ops = Err(DialogApiError::api(40951, "operation log disabled"));
        state.refresh(&mut host);
        assert!(state.disabled);
        assert!(state.error_text.is_none());
        assert!(state.actions_disabled());
        host.ops = Err(DialogApiError::api(500, "boom"));
        state.refresh(&mut host);
        assert!(!state.disabled);
        assert_eq!(state.error_text.as_deref(), Some("boom"));
        state.close();
        assert_eq!(state.events, vec![OperationLogDialogEvent::Close]);
    }
}
