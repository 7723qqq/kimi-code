//! Port of `packages/app-components/src/dialogs/CronDialog.vue` (142 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppCronTask;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/CronDialog.vue";
pub const TS_LINES: usize = 142;

pub const TS_FUNCTIONS: &[&str] = &["refresh", "createTask", "removeTask", "canCreate"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const DEFAULT_CRON_EXPR: &str = "*/5 * * * *";

pub fn cron_dialog_el(
    tasks: &[AppCronTask],
    cron_expr: &str,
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
        .gap(px(8.))
        .child(div().text_size(px(12.)).text_color(th.muted).child(cron_expr.to_string()));
    if let Some(err) = error_text.filter(|s| !s.is_empty()) {
        dialog = dialog.child(div().text_size(px(11.)).text_color(th.danger).child(err.to_string()));
    }
    for task in tasks {
        dialog = dialog.child(
            div()
                .rounded(px(8.))
                .bg(th.sunken)
                .px(px(10.))
                .py(px(6.))
                .flex()
                .flex_row()
                .justify_between()
                .gap(px(8.))
                .text_size(px(12.))
                .child(div().text_color(th.text).truncate().child(task.prompt.clone()))
                .child(div().flex_none().text_color(th.faint).child(task.cron.clone())),
        );
    }
    dialog
}

pub fn can_create(
    session_id: Option<&str>,
    saving: bool,
    cron_expr: &str,
    prompt: &str,
) -> bool {
    session_id.is_some_and(|s| !s.is_empty())
        && !saving
        && !cron_expr.trim().is_empty()
        && !prompt.trim().is_empty()
}

pub trait CronDialogHost {
    fn list_cron_tasks(&mut self, session_id: &str) -> Result<Vec<AppCronTask>, String>;
    fn create_cron_task(
        &mut self,
        session_id: &str,
        cron: &str,
        prompt: &str,
        recurring: bool,
    ) -> Result<(), String>;
    fn delete_cron_task(&mut self, session_id: &str, id: &str) -> Result<(), String>;
}

#[derive(Default)]
pub struct DesktopCronDialogHost;

impl CronDialogHost for DesktopCronDialogHost {
    fn list_cron_tasks(&mut self, session_id: &str) -> Result<Vec<AppCronTask>, String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::array(&host::call("listCronTasks", serde_json::json!([session_id]))?)?.iter().map(|value| {
            let id = value.get("id").and_then(Value::as_str).ok_or("cron task requires id")?.to_string();
            Ok(AppCronTask { id, cron: host::string(value, "cron"), humanSchedule: host::string(value, "humanSchedule"), prompt: host::string(value, "prompt"),
                createdAt: host::number(value, "createdAt"), recurring: host::boolean(value, "recurring"), lastFiredAt: host::number(value, "lastFiredAt"), nextFireAt: value["nextFireAt"].clone() })
        }).collect()
    }
    fn create_cron_task(&mut self, session_id: &str, cron: &str, prompt: &str, recurring: bool) -> Result<(), String> {
        crate::packages::app_components::src::composables::desktopHost::call("createCronTask", serde_json::json!([session_id, { "cron": cron, "prompt": prompt, "recurring": recurring }])).map(|_| ())
    }
    fn delete_cron_task(&mut self, session_id: &str, id: &str) -> Result<(), String> {
        crate::packages::app_components::src::composables::desktopHost::call("deleteCronTask", serde_json::json!([session_id, id])).map(|_| ())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CronDialogEvent {
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CronDialogState {
    pub open: bool,
    pub session_id: Option<String>,
    pub tasks: Vec<AppCronTask>,
    pub loading: bool,
    pub saving: bool,
    pub error_text: Option<String>,
    pub cron_expr: String,
    pub prompt: String,
    pub recurring: bool,
    pub events: Vec<CronDialogEvent>,
}

impl Default for CronDialogState {
    fn default() -> Self {
        Self {
            open: false,
            session_id: None,
            tasks: Vec::new(),
            loading: false,
            saving: false,
            error_text: None,
            cron_expr: DEFAULT_CRON_EXPR.to_string(),
            prompt: String::new(),
            recurring: true,
            events: Vec::new(),
        }
    }
}

impl CronDialogState {
    pub fn new(open: bool, session_id: Option<&str>) -> Self {
        Self {
            open,
            session_id: session_id.map(str::to_string),
            ..Self::default()
        }
    }

    pub fn sync_props(
        &mut self,
        host: &mut dyn CronDialogHost,
        open: bool,
        session_id: Option<&str>,
    ) -> bool {
        let changed = self.open != open || self.session_id.as_deref() != session_id;
        self.open = open;
        self.session_id = session_id.map(str::to_string);
        if open && changed {
            self.refresh(host);
            return true;
        }
        false
    }

    pub fn on_mounted(&mut self, host: &mut dyn CronDialogHost) {
        if self.open {
            self.refresh(host);
        }
    }

    pub fn can_create(&self) -> bool {
        can_create(
            self.session_id.as_deref(),
            self.saving,
            &self.cron_expr,
            &self.prompt,
        )
    }

    pub fn refresh(&mut self, host: &mut dyn CronDialogHost) {
        let Some(session_id) = self.session_id.clone() else {
            return;
        };
        self.loading = true;
        self.error_text = None;
        match host.list_cron_tasks(&session_id) {
            Ok(tasks) => self.tasks = tasks,
            Err(error) => self.error_text = Some(error),
        }
        self.loading = false;
    }

    pub fn create_task(&mut self, host: &mut dyn CronDialogHost) -> bool {
        if !self.can_create() {
            return false;
        }
        let Some(session_id) = self.session_id.clone() else {
            return false;
        };
        self.saving = true;
        self.error_text = None;
        let result = host.create_cron_task(
            &session_id,
            self.cron_expr.trim(),
            self.prompt.trim(),
            self.recurring,
        );
        let ok = match result {
            Ok(()) => {
                self.prompt.clear();
                self.saving = false;
                self.refresh(host);
                true
            }
            Err(error) => {
                self.error_text = Some(error);
                self.saving = false;
                false
            }
        };
        ok
    }

    pub fn remove_task(&mut self, host: &mut dyn CronDialogHost, id: &str) -> bool {
        let Some(session_id) = self.session_id.clone() else {
            return false;
        };
        self.error_text = None;
        match host.delete_cron_task(&session_id, id) {
            Ok(()) => {
                self.refresh(host);
                true
            }
            Err(error) => {
                self.error_text = Some(error);
                false
            }
        }
    }

    pub fn close(&mut self) {
        self.events.push(CronDialogEvent::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        tasks: Vec<AppCronTask>,
        list_error: Option<String>,
        create_error: Option<String>,
        delete_error: Option<String>,
        created: Vec<(String, String, String, bool)>,
        deleted: Vec<(String, String)>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                tasks: vec![AppCronTask { id: "t1".into(), cron: "*/5 * * * *".into(), ..Default::default() }],
                list_error: None,
                create_error: None,
                delete_error: None,
                created: Vec::new(),
                deleted: Vec::new(),
            }
        }
    }

    impl CronDialogHost for Host {
        fn list_cron_tasks(&mut self, _session_id: &str) -> Result<Vec<AppCronTask>, String> {
            match &self.list_error {
                Some(error) => Err(error.clone()),
                None => Ok(self.tasks.clone()),
            }
        }
        fn create_cron_task(
            &mut self,
            session_id: &str,
            cron: &str,
            prompt: &str,
            recurring: bool,
        ) -> Result<(), String> {
            self.created.push((
                session_id.to_string(),
                cron.to_string(),
                prompt.to_string(),
                recurring,
            ));
            match &self.create_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
        fn delete_cron_task(&mut self, session_id: &str, id: &str) -> Result<(), String> {
            self.deleted.push((session_id.to_string(), id.to_string()));
            match &self.delete_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
    }

    #[core::prelude::v1::test]
    fn validates_cron_task_creation_fields() {
        assert!(can_create(Some("s1"), false, DEFAULT_CRON_EXPR, "check status"));
        assert!(!can_create(None, false, DEFAULT_CRON_EXPR, "check status"));
        assert!(!can_create(Some("s1"), true, DEFAULT_CRON_EXPR, "check status"));
        assert!(!can_create(Some("s1"), false, "  ", "check status"));
        assert!(!can_create(Some("s1"), false, DEFAULT_CRON_EXPR, "  "));
    }

    #[core::prelude::v1::test]
    fn refreshes_creates_deletes_and_surfaces_errors() {
        let mut host = Host::default();
        let mut state = CronDialogState::default();
        state.on_mounted(&mut host);
        state.sync_props(&mut host, true, Some("s1"));
        assert!(!state.loading);
        assert_eq!(state.tasks.len(), 1);
        assert!(!state.can_create());
        state.prompt = " check status ".into();
        assert!(state.can_create());
        assert!(state.create_task(&mut host));
        assert_eq!(
            host.created,
            vec![("s1".into(), "*/5 * * * *".into(), "check status".into(), true)]
        );
        assert_eq!(state.prompt, "");
        assert!(state.remove_task(&mut host, "t1"));
        assert_eq!(host.deleted, vec![("s1".into(), "t1".into())]);

        host.create_error = Some("denied".into());
        state.prompt = "x".into();
        assert!(!state.create_task(&mut host));
        assert_eq!(state.error_text.as_deref(), Some("denied"));
        host.delete_error = Some("gone".into());
        assert!(!state.remove_task(&mut host, "t1"));
        assert_eq!(state.error_text.as_deref(), Some("gone"));
        host.list_error = Some("offline".into());
        state.refresh(&mut host);
        assert_eq!(state.error_text.as_deref(), Some("offline"));
        state.close();
        assert_eq!(state.events, vec![CronDialogEvent::Close]);
    }
}
