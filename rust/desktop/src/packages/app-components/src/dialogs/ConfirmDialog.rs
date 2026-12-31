//! Port of `packages/app-components/src/dialogs/ConfirmDialog.vue` (234 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::useConfirmDialog::ConfirmMessageBlock;
use crate::packages::app_components::src::dialogs::confirm_dialog_row::{
    ConfirmDialogCancelSource, ConfirmDialogRow,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/ConfirmDialog.vue";
pub const TS_LINES: usize = 234;

pub const TS_FUNCTIONS: &[&str] = &[
    "shouldConfirmOnEnter",
    "initialFocusSelector",
    "cancel",
    "onKeydown",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn initial_focus_selector(initial_focus: &str, hide_cancel: bool) -> &'static str {
    if initial_focus == "cancel" && !hide_cancel {
        ".confirm-dialog__cancel"
    } else {
        ".confirm-dialog__confirm"
    }
}

pub fn confirm_dialog_el(
    props: &ConfirmDialogProps,
    th: Theme,
    footer_actions: Vec<AnyElement>,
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
        .gap(px(10.))
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(props.title.clone()));
    if let Some(msg) = props.message.as_deref().filter(|s| !s.is_empty()) {
        dialog = dialog.child(div().text_size(px(12.)).text_color(th.muted).child(msg.to_string()));
    }
    if !footer_actions.is_empty() {
        let mut foot = div().flex().flex_row().justify_end().gap(px(8.));
        for act in footer_actions {
            foot = foot.child(act);
        }
        dialog = dialog.child(foot);
    }
    dialog
}

pub fn should_confirm_on_enter(
    key: &str,
    open: bool,
    loading: bool,
    default_prevented: bool,
    is_top: bool,
    is_interactive_target: bool,
) -> bool {
    key == "Enter"
        && open
        && !loading
        && !default_prevented
        && is_top
        && !is_interactive_target
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfirmDialogProps {
    pub open: bool,
    pub title: String,
    pub message: Option<String>,
    pub blocks: Option<Vec<ConfirmMessageBlock>>,
    pub rows: Option<Vec<ConfirmDialogRow>>,
    pub confirm_label: Option<String>,
    pub cancel_label: Option<String>,
    pub variant: String,
    pub loading: bool,
    pub hide_cancel: bool,
    pub initial_focus: String,
    pub checkbox_label: Option<String>,
    pub checked: bool,
    pub size: Option<String>,
    pub panel_class: Option<String>,
}

impl Default for ConfirmDialogProps {
    fn default() -> Self {
        Self {
            open: false,
            title: String::new(),
            message: None,
            blocks: None,
            rows: None,
            confirm_label: None,
            cancel_label: None,
            variant: "danger".to_string(),
            loading: false,
            hide_cancel: false,
            initial_focus: "confirm".to_string(),
            checkbox_label: None,
            checked: false,
            size: None,
            panel_class: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmDialogEvent {
    UpdateOpen(bool),
    UpdateChecked(bool),
    Confirm,
    Cancel(ConfirmDialogCancelSource),
}

pub trait ConfirmDialogHost {
    fn dialog_is_top(&self) -> bool;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopConfirmDialogHost {
    pub is_top: bool,
}

impl ConfirmDialogHost for DesktopConfirmDialogHost {
    fn dialog_is_top(&self) -> bool { self.is_top }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfirmDialogState {
    pub props: ConfirmDialogProps,
    pub dialog_ref_connected: bool,
    pub disposed: bool,
    pub events: Vec<ConfirmDialogEvent>,
}

impl Default for ConfirmDialogState {
    fn default() -> Self {
        Self::new(ConfirmDialogProps::default())
    }
}

impl ConfirmDialogState {
    pub fn new(props: ConfirmDialogProps) -> Self {
        Self {
            props,
            dialog_ref_connected: true,
            disposed: false,
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, props: ConfirmDialogProps) {
        self.props = props;
    }

    pub fn initial_focus_selector(&self) -> &'static str {
        initial_focus_selector(&self.props.initial_focus, self.props.hide_cancel)
    }

    pub fn cancel(&mut self, source: ConfirmDialogCancelSource) -> bool {
        if self.props.loading {
            return false;
        }
        self.props.open = false;
        self.events.push(ConfirmDialogEvent::UpdateOpen(false));
        self.events.push(ConfirmDialogEvent::Cancel(source));
        true
    }

    pub fn dismiss(&mut self) -> bool {
        self.cancel(ConfirmDialogCancelSource::Dismiss)
    }

    pub fn cancel_button(&mut self) -> bool {
        self.cancel(ConfirmDialogCancelSource::Button)
    }

    pub fn confirm(&mut self) -> bool {
        if self.props.loading {
            return false;
        }
        self.events.push(ConfirmDialogEvent::Confirm);
        true
    }

    pub fn set_open(&mut self, open: bool) {
        self.props.open = open;
        self.events.push(ConfirmDialogEvent::UpdateOpen(open));
    }

    pub fn set_checked(&mut self, checked: bool) {
        self.props.checked = checked;
        self.events.push(ConfirmDialogEvent::UpdateChecked(checked));
    }

    pub fn on_keydown(
        &mut self,
        host: &dyn ConfirmDialogHost,
        key: &str,
        default_prevented: bool,
        is_interactive_target: bool,
    ) -> bool {
        let is_top = if self.dialog_ref_connected {
            host.dialog_is_top()
        } else {
            true
        };
        if !should_confirm_on_enter(
            key,
            self.props.open,
            self.props.loading,
            default_prevented,
            is_top,
            is_interactive_target,
        ) {
            return false;
        }
        self.events.push(ConfirmDialogEvent::Confirm);
        true
    }

    pub fn on_before_unmount(&mut self) {
        self.disposed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        top: bool,
    }

    impl ConfirmDialogHost for Host {
        fn dialog_is_top(&self) -> bool {
            self.top
        }
    }

    #[core::prelude::v1::test]
    fn resolves_initial_focus_and_enter_confirmation_gate() {
        assert_eq!(initial_focus_selector("cancel", false), ".confirm-dialog__cancel");
        assert_eq!(initial_focus_selector("cancel", true), ".confirm-dialog__confirm");
        assert!(should_confirm_on_enter("Enter", true, false, false, true, false));
        assert!(!should_confirm_on_enter("Enter", true, true, false, true, false));
        assert!(!should_confirm_on_enter("Enter", true, false, false, false, false));
        assert!(!should_confirm_on_enter("Enter", true, false, false, true, true));
    }

    #[core::prelude::v1::test]
    fn cancels_guards_loading_and_handles_enter_focus_and_checkbox() {
        let host = Host { top: true };
        let mut state = ConfirmDialogState::new(ConfirmDialogProps {
            open: true,
            initial_focus: "cancel".into(),
            ..Default::default()
        });
        assert_eq!(state.initial_focus_selector(), ".confirm-dialog__cancel");
        assert!(state.cancel_button());
        assert_eq!(
            state.events,
            vec![
                ConfirmDialogEvent::UpdateOpen(false),
                ConfirmDialogEvent::Cancel(ConfirmDialogCancelSource::Button)
            ]
        );
        assert!(!state.props.open);
        state.events.clear();
        state.props.open = true;
        assert!(state.on_keydown(&host, "Enter", false, false));
        assert_eq!(state.events, vec![ConfirmDialogEvent::Confirm]);
        state.events.clear();
        assert!(!state.on_keydown(&host, "Enter", false, true));

        state.props.loading = true;
        assert!(!state.cancel(ConfirmDialogCancelSource::Dismiss));
        assert!(!state.confirm());
        assert!(!state.on_keydown(&host, "Enter", false, false));
        state.set_checked(true);
        assert_eq!(state.events, vec![ConfirmDialogEvent::UpdateChecked(true)]);
        state.props.loading = false;
        state.props.open = true;
        state.dialog_ref_connected = false;
        let not_top = Host { top: false };
        assert!(state.on_keydown(&not_top, "Enter", false, false));
        state.on_before_unmount();
        assert!(state.disposed);
    }
}
