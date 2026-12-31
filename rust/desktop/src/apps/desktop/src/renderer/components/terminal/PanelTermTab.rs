//! Port of `apps/desktop/src/renderer/components/terminal/PanelTermTab.vue` (49 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/terminal/PanelTermTab.vue";
pub const TS_LINES: usize = 49;

pub const TS_FUNCTIONS: &[&str] = &["showsTerminal"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub ptyId: Option<String>,
    pub error: Option<String>,
    pub active: bool,
}

pub fn shows_terminal(props: &Props) -> bool {
    props.ptyId.is_some()
}

pub fn display_error(props: &Props) -> Option<&str> {
    if props.ptyId.is_none() {
        props.error.as_deref()
    } else {
        None
    }
}

pub fn panel_term_tab_el(props: &Props) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    if shows_terminal(props) {
        div()
            .flex_1()
            .bg(th.sidebar_bg)
            .text_xs()
            .text_color(th.text)
            .p(px(8.0))
            .child(format!("pty:{}", props.ptyId.as_deref().unwrap_or("")))
            .into_any_element()
    } else {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .p(px(16.0))
            .text_xs()
            .text_color(th.danger)
            .child(display_error(props).unwrap_or("Terminal unavailable").to_string())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn switches_between_terminal_and_error() {
        let ok = Props { ptyId: Some("p1".into()), error: Some("ignored".into()), active: true };
        assert!(shows_terminal(&ok));
        assert_eq!(display_error(&ok), None);
        let err = Props { ptyId: None, error: Some("spawn failed".into()), active: false };
        assert!(!shows_terminal(&err));
        assert_eq!(display_error(&err), Some("spawn failed"));
    }
}
