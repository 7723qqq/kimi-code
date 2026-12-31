//! Port of `apps/desktop/src/renderer/components/feedback/TurnFeedbackStatus.vue` (33 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/feedback/TurnFeedbackStatus.vue";
pub const TS_LINES: usize = 33;

pub const TS_FUNCTIONS: &[&str] = &["recordedStatus"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub target: Value,
}

pub fn recorded_status<'a>(state_kind: Option<&str>, record_status: Option<&'a str>) -> Option<&'a str> {
    if state_kind == Some("recorded") {
        record_status
    } else {
        None
    }
}

pub fn turn_feedback_status_el(state_kind: Option<&str>, record_status: Option<&str>) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    match recorded_status(state_kind, record_status) {
        Some(status) => div()
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(6.0))
            .text_xs()
            .text_color(th.muted)
            .child(status.to_string())
            .into_any_element(),
        None => div().into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn shows_status_only_when_recorded() {
        assert_eq!(recorded_status(Some("recorded"), Some("submitted")), Some("submitted"));
        assert_eq!(recorded_status(Some("saving"), Some("submitted")), None);
        assert_eq!(recorded_status(None, Some("submitted")), None);
    }
}
