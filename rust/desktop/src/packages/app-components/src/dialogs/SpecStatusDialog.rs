//! Port of `packages/app-components/src/dialogs/SpecStatusDialog.vue` (167 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppSpecStatus;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/SpecStatusDialog.vue";
pub const TS_LINES: usize = 167;

pub const TS_FUNCTIONS: &[&str] = &["missingText", "canResume", "refresh", "resume"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn missing_text(missing: &[String]) -> String {
    if missing.is_empty() {
        "—".to_string()
    } else {
        missing.join(", ")
    }
}

pub fn can_resume(phase: Option<&str>, loading: bool) -> bool {
    phase == Some("blocked") && !loading
}

pub fn spec_status_dialog_el(
    phase: Option<&str>,
    missing: &[String],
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
        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(phase.unwrap_or("—").to_string()))
        .child(div().text_size(px(11.)).text_color(th.muted).child(missing_text(missing)));
    if let Some(err) = error_text.filter(|s| !s.is_empty()) {
        dialog = dialog.child(div().text_size(px(11.)).text_color(th.danger).child(err.to_string()));
    }
    dialog
}

pub trait SpecStatusDialogHost {
    fn get_session_spec(&mut self, session_id: &str) -> Result<AppSpecStatus, String>;
    fn resume_session_spec(&mut self, session_id: &str) -> Result<AppSpecStatus, String>;
}

#[derive(Default)]
pub struct DesktopSpecStatusDialogHost;

impl SpecStatusDialogHost for DesktopSpecStatusDialogHost {
    fn get_session_spec(&mut self, session_id: &str) -> Result<AppSpecStatus, String> { native_spec_status("getSessionSpec", session_id) }
    fn resume_session_spec(&mut self, session_id: &str) -> Result<AppSpecStatus, String> { native_spec_status("resumeSessionSpec", session_id) }
}

fn native_spec_status(method: &str, session: &str) -> Result<AppSpecStatus, String> {
    let value = crate::packages::app_components::src::composables::desktopHost::call(method, serde_json::json!([session]))?;
    let active = value.get("active").and_then(Value::as_bool).ok_or("spec status requires active")?;
    Ok(AppSpecStatus { active, spec: value["spec"].clone(), run: value["run"].clone() })
}

#[derive(Clone, Debug, PartialEq)]
pub enum SpecStatusDialogEvent {
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpecStatusDialogState {
    pub open: bool,
    pub session_id: Option<String>,
    pub loading: bool,
    pub error_text: Option<String>,
    pub status: Option<AppSpecStatus>,
    pub events: Vec<SpecStatusDialogEvent>,
}

impl Default for SpecStatusDialogState {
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

impl SpecStatusDialogState {
    pub fn new(open: bool, session_id: Option<&str>) -> Self {
        Self {
            open,
            session_id: session_id.map(str::to_string),
            ..Self::default()
        }
    }

    pub fn sync_props(
        &mut self,
        host: &mut dyn SpecStatusDialogHost,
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

    pub fn on_mounted(&mut self, host: &mut dyn SpecStatusDialogHost) {
        if self.open {
            self.refresh(host);
        }
    }

    pub fn refresh(&mut self, host: &mut dyn SpecStatusDialogHost) {
        let Some(session_id) = self.session_id.clone() else {
            return;
        };
        self.loading = true;
        self.error_text = None;
        match host.get_session_spec(&session_id) {
            Ok(status) => self.status = Some(status),
            Err(error) => self.error_text = Some(error),
        }
        self.loading = false;
    }

    pub fn refresh_result(&mut self, result: Result<AppSpecStatus, String>) -> bool {
        self.loading = true;
        self.error_text = None;
        let ok = match result {
            Ok(status) => {
                self.status = Some(status);
                true
            }
            Err(error) => {
                self.error_text = Some(error);
                false
            }
        };
        self.loading = false;
        ok
    }

    pub fn resume(&mut self, host: &mut dyn SpecStatusDialogHost) -> bool {
        let Some(session_id) = self.session_id.clone() else {
            return false;
        };
        self.loading = true;
        self.error_text = None;
        let result = host.resume_session_spec(&session_id);
        self.refresh_result(result)
    }

    fn spec_field(&self, key: &str) -> Option<String> {
        let status = self.status.as_ref()?;
        status
            .spec
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    }

    pub fn phase(&self) -> Option<String> {
        self.spec_field("phase")
    }

    pub fn missing(&self) -> Vec<String> {
        self.status
            .as_ref()
            .and_then(|status| status.spec.get("missing"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn missing_text(&self) -> String {
        missing_text(&self.missing())
    }

    pub fn can_resume(&self) -> bool {
        can_resume(self.phase().as_deref(), self.loading)
    }

    pub fn close(&mut self) {
        self.events.push(SpecStatusDialogEvent::Close);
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
        spec: Result<AppSpecStatus, String>,
        resumed: Result<AppSpecStatus, String>,
        resume_calls: usize,
    }

    impl SpecStatusDialogHost for Host {
        fn get_session_spec(&mut self, _session_id: &str) -> Result<AppSpecStatus, String> {
            self.spec.clone()
        }
        fn resume_session_spec(&mut self, _session_id: &str) -> Result<AppSpecStatus, String> {
            self.resume_calls += 1;
            self.resumed.clone()
        }
    }

    fn spec(phase: &str, missing: Vec<&str>) -> AppSpecStatus {
        AppSpecStatus {
            active: true,
            spec: json!({"phase": phase, "missing": missing}),
            run: Value::Null,
        }
    }

    #[core::prelude::v1::test]
    fn formats_missing_items_and_gates_resume() {
        assert_eq!(missing_text(&[]), "—");
        assert_eq!(missing_text(&["a".into(), "b".into()]), "a, b");
        assert!(can_resume(Some("blocked"), false));
        assert!(!can_resume(Some("blocked"), true));
        assert!(!can_resume(Some("running"), false));
    }

    #[core::prelude::v1::test]
    fn refreshes_resumes_and_exposes_spec_summary() {
        let mut host = Host {
            spec: Ok(spec("blocked", vec!["design.md", "tasks.md"])),
            resumed: Ok(spec("implement", Vec::new())),
            resume_calls: 0,
        };
        let mut state = SpecStatusDialogState::default();
        state.on_mounted(&mut host);
        assert!(state.sync_props(&mut host, true, Some("s1")));
        assert_eq!(state.phase().as_deref(), Some("blocked"));
        assert_eq!(state.missing().len(), 2);
        assert_eq!(state.missing_text(), "design.md, tasks.md");
        assert!(state.can_resume());
        assert!(state.resume(&mut host));
        assert_eq!(host.resume_calls, 1);
        assert_eq!(state.phase().as_deref(), Some("implement"));
        assert_eq!(state.missing_text(), "—");
        assert!(!state.can_resume());

        host.resumed = Err("failed".into());
        assert!(!state.resume(&mut host));
        assert_eq!(state.error_text.as_deref(), Some("failed"));
        host.spec = Err("offline".into());
        state.refresh(&mut host);
        assert_eq!(state.error_text.as_deref(), Some("offline"));
        state.close();
        assert_eq!(state.events, vec![SpecStatusDialogEvent::Close]);
    }
}
