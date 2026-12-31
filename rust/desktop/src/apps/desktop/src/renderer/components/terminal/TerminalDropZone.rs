//! Port of `apps/desktop/src/renderer/components/terminal/TerminalDropZone.vue` (62 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/terminal/TerminalDropZone.vue";
pub const TS_LINES: usize = 62;

pub const TS_FUNCTIONS: &[&str] = &["hover", "clear"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalDropZoneState {
    pub revealed: bool,
    pub over: bool,
}

impl TerminalDropZoneState {
    pub fn hover(&mut self, store_open: bool, point_inside: bool, tab_count: usize) -> Option<usize> {
        self.revealed = !store_open;
        self.over = self.revealed && point_inside;
        self.over.then_some(tab_count)
    }

    pub fn clear(&mut self) {
        self.revealed = false;
        self.over = false;
    }
}

pub fn terminal_drop_zone_el(state: &TerminalDropZoneState) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    if !state.revealed {
        return div().into_any_element();
    }
    let th = crate::packages::app_ui::src::theme::theme();
    div()
        .h(px(40.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(if state.over { th.accent } else { th.line })
        .bg(if state.over { th.accent_soft } else { th.bg })
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(if state.over { th.accent } else { th.muted })
        .child("Drop terminal here")
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_drop_zone_hover_and_clear() {
        let mut s = TerminalDropZoneState::default();
        assert_eq!(s.hover(true, true, 3), None);
        assert!(!s.revealed);
        assert_eq!(s.hover(false, false, 3), None);
        assert!(s.revealed);
        assert!(!s.over);
        assert_eq!(s.hover(false, true, 3), Some(3));
        assert!(s.over);
        s.clear();
        assert!(!s.revealed);
        assert!(!s.over);
    }
}
