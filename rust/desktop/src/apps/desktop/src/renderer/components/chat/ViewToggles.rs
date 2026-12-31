//! Port of `apps/desktop/src/renderer/components/chat/ViewToggles.vue` (74 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/ViewToggles.vue";
pub const TS_LINES: usize = 74;

pub const TS_FUNCTIONS: &[&str] = &["terminalToggleLabelKey", "shouldShowPanelButton"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {}

pub fn terminal_toggle_label_key(terminal_open: bool) -> &'static str {
    if terminal_open {
        "terminal.close"
    } else {
        "terminal.open"
    }
}

pub fn should_show_terminal_button(terminal_available: bool) -> bool {
    terminal_available
}

pub fn toggle_right_panel(panel_open: bool) -> bool {
    !panel_open
}

pub fn toggle_terminal_panel(terminal_open: bool) -> bool {
    !terminal_open
}

pub fn should_show_panel_button(has_panel_api: bool, panel_open: bool) -> bool {
    has_panel_api && !panel_open
}

pub fn view_toggles_el(show_terminal: bool, show_panel: bool, th: Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .when(show_terminal, |d| {
            d.child(div().rounded(px(6.)).bg(th.hover).px(px(8.)).py(px(3.)).text_size(px(11.)).text_color(th.text).child("Terminal"))
        })
        .when(show_panel, |d| {
            d.child(div().rounded(px(6.)).bg(th.hover).px(px(8.)).py(px(3.)).text_size(px(11.)).text_color(th.text).child("Panel"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_toggle_labels_and_visibility() {
        assert_eq!(terminal_toggle_label_key(true), "terminal.close");
        assert_eq!(terminal_toggle_label_key(false), "terminal.open");
        assert!(should_show_panel_button(true, false));
        assert!(!should_show_panel_button(true, true));
        assert!(!should_show_panel_button(false, false));
    }
}
