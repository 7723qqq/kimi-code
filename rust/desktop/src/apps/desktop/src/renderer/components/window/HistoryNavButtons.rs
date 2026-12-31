//! Port of `apps/desktop/src/renderer/components/window/HistoryNavButtons.vue` (57 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/window/HistoryNavButtons.vue";
pub const TS_LINES: usize = 57;

pub const TS_FUNCTIONS: &[&str] = &["syncHistoryState", "canNavigate"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HistoryNavState {
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

impl HistoryNavState {
    pub fn sync(&mut self, can_go_back: bool, can_go_forward: bool) {
        self.can_go_back = can_go_back;
        self.can_go_forward = can_go_forward;
    }

    pub fn can_navigate(&self, direction: &str) -> bool {
        match direction {
            "back" => self.can_go_back,
            "forward" => self.can_go_forward,
            _ => false,
        }
    }
}

pub fn history_nav_buttons_el(state: &HistoryNavState) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(
            div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .text_xs()
                .text_color(if state.can_navigate("back") { th.text } else { th.faint })
                .child("←"),
        )
        .child(
            div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .text_xs()
                .text_color(if state.can_navigate("forward") { th.text } else { th.faint })
                .child("→"),
        )
        .into_any_element()
}

pub fn sync_history_state(can_back: bool, can_forward: bool) -> (bool, bool) {
    (can_back, can_forward)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn syncs_back_and_forward_availability() {
        let mut state = HistoryNavState::default();
        assert!(!state.can_navigate("back"));
        state.sync(true, false);
        assert!(state.can_navigate("back"));
        assert!(!state.can_navigate("forward"));
        assert!(!state.can_navigate("up"));
    }
}
