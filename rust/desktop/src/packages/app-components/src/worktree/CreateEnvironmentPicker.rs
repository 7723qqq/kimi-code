//! Port of `packages/app-components/src/worktree/CreateEnvironmentPicker.vue` (254 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::lib::worktree_manage::format_worktree_size;
use crate::packages::app_client::src::stores::newSessionEnvironment::NewSessionEnvironmentView;
use crate::packages::app_core::src::lib::session_worktree::NewSessionEnvironment;
use crate::packages::app_ui::src::composables::menu_navigation::menu_navigation_index;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/CreateEnvironmentPicker.vue";
pub const TS_LINES: usize = 254;

pub const TS_FUNCTIONS: &[&str] = &["explanationKey", "isWorktreeDisabled"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn explanation_key(availability: &str) -> &'static str {
    match availability {
        "notGitRepo" => "worktreeCreate.environment.notGitRepo",
        "remoteHost" => "worktreeCreate.environment.remoteHost",
        "failed" => "worktreeCreate.environment.failed",
        _ => "worktreeCreate.environment.worktreeDescription",
    }
}

pub fn is_worktree_disabled(availability: &str) -> bool {
    availability != "available"
}

pub fn create_environment_picker_el(
    options: &[EnvironmentOption],
    selected_id: &str,
    open: bool,
    th: Theme,
) -> Div {
    let active_label = options
        .iter()
        .find(|o| o.id == selected_id)
        .map(|o| o.label.clone())
        .unwrap_or_else(|| selected_id.to_string());
    let mut root = div().flex().flex_col().gap(px(4.)).child(
        div()
            .rounded(px(8.))
            .border(px(1.))
            .border_color(if open { th.accent } else { th.line })
            .bg(th.surface)
            .px(px(10.))
            .py(px(5.))
            .text_size(px(12.))
            .text_color(th.text)
            .child(active_label),
    );
    if open {
        let mut menu = div()
            .rounded(px(12.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.bg)
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.));
        for opt in options {
            let selected = opt.id == selected_id;
            menu = menu.child(
                div()
                    .rounded(px(8.))
                    .bg(if selected { th.selected } else { th.bg })
                    .px(px(8.))
                    .py(px(6.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(12.)).text_color(if opt.disabled { th.faint } else { th.text }).child(opt.label.clone()))
                    .child(div().text_size(px(11.)).text_color(th.faint).child(opt.description.clone())),
            );
        }
        root = root.child(menu);
    }
    root
}

fn availability_camel(value: &str) -> &str {
    match value {
        "not_git_repo" => "notGitRepo",
        "remote_host" => "remoteHost",
        "check_failed" => "failed",
        other => other,
    }
}

fn availability_id(value: &str) -> &'static str {
    match availability_camel(value) {
        "available" => "available",
        "loading" => "loading",
        "notGitRepo" => "not_git_repo",
        "remoteHost" => "remote_host",
        _ => "check_failed",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentOption {
    pub id: String,
    pub icon: String,
    pub label: String,
    pub description: String,
    pub disabled: bool,
    pub loading: bool,
}

pub trait CreateEnvironmentPickerHost {
    fn view(&self, workspace_id: Option<&str>) -> NewSessionEnvironmentView;
    fn refresh_branches(&mut self, workspace_id: Option<&str>);
    fn select_environment(&mut self, environment: NewSessionEnvironment);
    fn worktrees_total_size_bytes(&self) -> Option<f64>;
    fn check_disk_usage_reminder(&mut self) -> Result<Option<f64>, String>;
    fn mark_disk_usage_reminded(&mut self);
    fn toast_with_manage(&mut self, title: String);
    fn track(&mut self, event: &str, payload: Value);
}

pub struct DesktopCreateEnvironmentPickerHost<'a> {
    pub store: crate::packages::app_client::src::stores::newSessionEnvironment::NewSessionEnvironmentStore,
    pub worktrees: &'a mut crate::packages::app_client::src::stores::worktrees::WorktreesStore,
    pub toast: &'a mut dyn FnMut(String),
}

impl CreateEnvironmentPickerHost for DesktopCreateEnvironmentPickerHost<'_> {
    fn view(&self, workspace_id: Option<&str>) -> NewSessionEnvironmentView { self.store.view(workspace_id) }
    fn refresh_branches(&mut self, workspace_id: Option<&str>) { self.store.refresh_branches(workspace_id); }
    fn select_environment(&mut self, environment: NewSessionEnvironment) { self.store.select_environment(environment); }
    fn worktrees_total_size_bytes(&self) -> Option<f64> { self.worktrees.total_size_bytes }
    fn check_disk_usage_reminder(&mut self) -> Result<Option<f64>, String> {
        let reminder = self.worktrees.check_disk_usage_reminder();
        self.worktrees.load_error.clone().map_or(Ok(reminder), Err)
    }
    fn mark_disk_usage_reminded(&mut self) { self.worktrees.mark_disk_usage_reminded(); }
    fn toast_with_manage(&mut self, title: String) { (self.toast)(title); }
    fn track(&mut self, event: &str, payload: Value) { crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, payload); }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateEnvironmentPickerState {
    pub workspace_id: Option<String>,
    pub locale: Locale,
    pub open: bool,
    pub active_index: usize,
    pub awaiting_disk_usage: bool,
    pub pending_focus_panel: bool,
    pub pending_focus_trigger: bool,
}

impl Default for CreateEnvironmentPickerState {
    fn default() -> Self {
        Self {
            workspace_id: None,
            locale: Locale::En,
            open: false,
            active_index: 0,
            awaiting_disk_usage: false,
            pending_focus_panel: false,
            pending_focus_trigger: false,
        }
    }
}

impl CreateEnvironmentPickerState {
    pub fn new(workspace_id: Option<&str>, locale: Locale) -> Self {
        Self {
            workspace_id: workspace_id.map(str::to_string),
            locale,
            ..Self::default()
        }
    }

    pub fn options(&self, host: &dyn CreateEnvironmentPickerHost) -> Vec<EnvironmentOption> {
        let view = host.view(self.workspace_id.as_deref());
        let availability = availability_camel(&view.availability);
        let explanation = explanation_key(availability);
        vec![
            EnvironmentOption {
                id: "local".into(),
                icon: "device-desktop".into(),
                label: t(self.locale, "worktreeCreate.environment.local").to_string(),
                description: t(self.locale, "worktreeCreate.environment.localDescription")
                    .to_string(),
                disabled: false,
                loading: false,
            },
            EnvironmentOption {
                id: "worktree".into(),
                icon: "git-fork".into(),
                label: t(self.locale, "worktreeCreate.environment.worktree").to_string(),
                description: t(self.locale, explanation).to_string(),
                disabled: is_worktree_disabled(availability),
                loading: availability == "loading",
            },
        ]
    }

    pub fn current(&self, host: &dyn CreateEnvironmentPickerHost) -> EnvironmentOption {
        let view = host.view(self.workspace_id.as_deref());
        let options = self.options(host);
        options
            .iter()
            .find(|option| option.id == view.effective)
            .cloned()
            .unwrap_or_else(|| options[0].clone())
    }

    pub fn on_open_changed(
        &mut self,
        host: &mut dyn CreateEnvironmentPickerHost,
        is_open: bool,
    ) {
        self.open = is_open;
        if !is_open {
            return;
        }
        let view = host.view(self.workspace_id.as_deref());
        let reason = view.unavailableReason.clone();
        let mut payload = json!({
            "current_environment": view.effective,
            "worktree_available": availability_camel(&view.availability) == "available",
            "availability": availability_id(&view.availability),
            "has_cached_check": view.hasCachedCheck,
        });
        if let Some(reason) = reason {
            payload["unavailable_reason"] = json!(reason);
        }
        host.track("worktree_entry_selector_opened", payload);
        host.refresh_branches(self.workspace_id.as_deref());
        let options = self.options(host);
        self.active_index = options
            .iter()
            .position(|option| option.id == view.effective)
            .unwrap_or(0);
        self.pending_focus_panel = true;
    }

    pub fn await_disk_usage(&mut self, host: &mut dyn CreateEnvironmentPickerHost) -> bool {
        if self.awaiting_disk_usage || host.worktrees_total_size_bytes().is_some() {
            return false;
        }
        self.awaiting_disk_usage = true;
        true
    }

    pub fn on_worktrees_total_size(
        &mut self,
        host: &mut dyn CreateEnvironmentPickerHost,
        total: Option<f64>,
    ) -> bool {
        if !self.awaiting_disk_usage || total.is_none() {
            return false;
        }
        self.awaiting_disk_usage = false;
        let view = host.view(self.workspace_id.as_deref());
        if view.preferred == "worktree" {
            self.remind_disk_usage(host);
        }
        true
    }

    pub fn remind_disk_usage(&mut self, host: &mut dyn CreateEnvironmentPickerHost) -> bool {
        let bytes = match host.check_disk_usage_reminder() {
            Ok(bytes) => bytes,
            Err(_) => return false,
        };
        let Some(bytes) = bytes else {
            self.await_disk_usage(host);
            return false;
        };
        self.awaiting_disk_usage = false;
        host.mark_disk_usage_reminded();
        let title = t(self.locale, "worktreeCreate.disk.reminder")
            .replace("{size}", &format_worktree_size(Some(bytes)));
        host.toast_with_manage(title);
        true
    }

    pub fn track_selected(
        &self,
        host: &mut dyn CreateEnvironmentPickerHost,
        available: bool,
    ) {
        let view = host.view(self.workspace_id.as_deref());
        let mut payload = json!({
            "source": "new_session_picker",
            "available": available,
            "availability": availability_id(&view.availability),
        });
        if !available {
            if let Some(reason) = view.unavailableReason {
                payload["unavailable_reason"] = json!(reason);
            }
        }
        host.track("worktree_entry_selected", payload);
    }

    pub fn select(
        &mut self,
        host: &mut dyn CreateEnvironmentPickerHost,
        option: &EnvironmentOption,
    ) -> bool {
        if option.id == "worktree" {
            self.track_selected(host, !option.disabled && !option.loading);
        }
        if option.disabled {
            return false;
        }
        host.select_environment(if option.id == "worktree" {
            NewSessionEnvironment::Worktree
        } else {
            NewSessionEnvironment::Local
        });
        self.open = false;
        self.pending_focus_trigger = true;
        if option.id == "worktree" {
            self.remind_disk_usage(host);
        }
        true
    }

    pub fn on_option_pointer_capture(
        &self,
        host: &mut dyn CreateEnvironmentPickerHost,
        option: &EnvironmentOption,
    ) {
        if option.id == "worktree" && option.disabled {
            self.track_selected(host, false);
        }
    }

    pub fn hover(&mut self, option: &EnvironmentOption, index: usize) -> bool {
        if option.disabled {
            return false;
        }
        self.active_index = index;
        true
    }

    pub fn on_panel_keydown(
        &mut self,
        host: &mut dyn CreateEnvironmentPickerHost,
        key: &str,
        shift_key: bool,
    ) -> bool {
        if key == "Enter" || key == " " {
            let options = self.options(host);
            if let Some(option) = options.get(self.active_index).cloned() {
                self.select(host, &option);
            }
            return true;
        }
        let options = self.options(host);
        let enabled: Vec<usize> = options
            .iter()
            .enumerate()
            .filter(|(_, option)| !option.disabled)
            .map(|(index, _)| index)
            .collect();
        let position = enabled
            .iter()
            .position(|index| *index == self.active_index)
            .map(|index| index as isize)
            .unwrap_or(-1);
        match menu_navigation_index(key, shift_key, position, enabled.len() as isize) {
            None => false,
            Some(next) => {
                if next >= 0 {
                    if let Some(index) = enabled.get(next as usize) {
                        self.active_index = *index;
                    }
                }
                true
            }
        }
    }

    pub fn take_pending_focus_panel(&mut self) -> bool {
        let value = self.pending_focus_panel;
        self.pending_focus_panel = false;
        value
    }

    pub fn take_pending_focus_trigger(&mut self) -> bool {
        let value = self.pending_focus_trigger;
        self.pending_focus_trigger = false;
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_worktree_availability_to_explanation_key_and_disabled_flag() {
        assert_eq!(explanation_key("notGitRepo"), "worktreeCreate.environment.notGitRepo");
        assert_eq!(explanation_key("remoteHost"), "worktreeCreate.environment.remoteHost");
        assert!(is_worktree_disabled("loading"));
        assert!(!is_worktree_disabled("available"));
    }
}
