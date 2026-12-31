//! Port of `packages/app-components/src/sidebar/WorkspaceDirectory.vue` (201 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::native_path::native_path;
use crate::packages::app_components::src::sidebar::useWorkspaceRename::{
    cancel_rename_workspace, confirm_rename_workspace, workspace_rename_state,
};
use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/sidebar/WorkspaceDirectory.vue";
pub const TS_LINES: usize = 201;

pub const TS_FUNCTIONS: &[&str] = &["shouldEmitHover", "shouldConfirmRename", "subtitlePath"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub wsMenuOpenId: Option<String>,
    pub workspaceHoverEnabled: bool,
}

pub fn should_emit_hover(
    workspace_hover_enabled: bool,
    ws_menu_open_id: Option<&str>,
    renaming_id: Option<&str>,
    workspace_id: &str,
) -> bool {
    workspace_hover_enabled && ws_menu_open_id.is_none() && renaming_id != Some(workspace_id)
}

pub fn should_confirm_rename(is_ime_event: bool) -> bool {
    !is_ime_event
}

pub fn subtitle_path(root: &str) -> String {
    native_path(root)
}

pub fn workspace_directory_el(
    name: &str,
    root: &str,
    active: bool,
    th: Theme,
) -> Div {
    let sub = subtitle_path(root);
    div()
        .rounded(px(8.))
        .bg(if active { th.accent_soft } else { th.sidebar_bg })
        .px(px(10.))
        .py(px(6.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(name.to_string()))
        .child(div().text_size(px(11.)).text_color(th.faint).truncate().child(sub))
}


#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceDirectoryEvent {
    CreateInWorkspace(String),
    OpenMenu(String),
    ToggleMenu(String),
    WorkspaceHoverStart {
        workspace_id: String,
        right: f64,
        top: f64,
    },
    WorkspaceHoverEnd,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceDirectoryState {
    pub props: Props,
    pub locale: Locale,
    pub groups: Vec<String>,
    pub active_workspace_id: Option<String>,
    pub rename_input_present: bool,
    pub events: Vec<WorkspaceDirectoryEvent>,
}

impl Default for WorkspaceDirectoryState {
    fn default() -> Self {
        Self::new(Props::default(), Locale::En)
    }
}

impl WorkspaceDirectoryState {
    pub fn new(props: Props, locale: Locale) -> Self {
        Self {
            props,
            locale,
            groups: Vec::new(),
            active_workspace_id: None,
            rename_input_present: false,
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, props: Props) {
        self.props = props;
    }

    pub fn sync_store(&mut self, group_ids: Vec<String>, active_workspace_id: Option<String>) {
        self.groups = group_ids;
        self.active_workspace_id = active_workspace_id;
    }

    pub fn on_dir_rename_enter(
        &mut self,
        is_ime: bool,
        rename: &impl Fn(&str, &str),
    ) -> bool {
        if !should_confirm_rename(is_ime) {
            return false;
        }
        confirm_rename_workspace(rename);
        true
    }

    pub fn cancel_rename(&mut self) {
        cancel_rename_workspace();
    }

    pub fn set_rename_input_ref(&mut self, present: bool) {
        self.rename_input_present = present;
    }

    pub fn on_workspace_mouse_enter(
        &mut self,
        workspace_id: &str,
        right: f64,
        top: f64,
    ) -> bool {
        let renaming_id = workspace_rename_state().renaming_id;
        if !should_emit_hover(
            self.props.workspaceHoverEnabled,
            self.props.wsMenuOpenId.as_deref(),
            renaming_id.as_deref(),
            workspace_id,
        ) {
            return false;
        }
        self.events.push(WorkspaceDirectoryEvent::WorkspaceHoverStart {
            workspace_id: workspace_id.to_string(),
            right,
            top,
        });
        true
    }

    pub fn on_workspace_mouse_leave(&mut self) {
        self.events.push(WorkspaceDirectoryEvent::WorkspaceHoverEnd);
    }

    pub fn emit_create_in_workspace(&mut self, workspace_id: &str) {
        self.events
            .push(WorkspaceDirectoryEvent::CreateInWorkspace(workspace_id.to_string()));
    }

    pub fn emit_open_menu(&mut self, workspace_id: &str) {
        self.events
            .push(WorkspaceDirectoryEvent::OpenMenu(workspace_id.to_string()));
    }

    pub fn emit_toggle_menu(&mut self, workspace_id: &str) {
        self.events
            .push(WorkspaceDirectoryEvent::ToggleMenu(workspace_id.to_string()));
    }

    pub fn subtitle(&self, root: &str) -> String {
        subtitle_path(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn gates_hover_and_ime_rename_confirmation() {
        assert!(should_emit_hover(true, None, None, "w1"));
        assert!(!should_emit_hover(false, None, None, "w1"));
        assert!(!should_emit_hover(true, Some("w1"), None, "w1"));
        assert!(!should_emit_hover(true, None, Some("w1"), "w1"));
        assert!(should_confirm_rename(false));
        assert!(!should_confirm_rename(true));
        assert_eq!(subtitle_path("/tmp/proj"), native_path("/tmp/proj"));
    }
}
