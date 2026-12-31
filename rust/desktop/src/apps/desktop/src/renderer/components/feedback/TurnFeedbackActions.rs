//! Port of `apps/desktop/src/renderer/components/feedback/TurnFeedbackActions.vue` (102 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/feedback/TurnFeedbackActions.vue";
pub const TS_LINES: usize = 102;

pub const TS_FUNCTIONS: &[&str] = &["activeRating", "isPending", "showUp", "showDown"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub target: Value,
}

pub fn active_rating<'a>(state_kind: &str, saving_rating: Option<&'a str>, record_rating: Option<&'a str>) -> Option<&'a str> {
    if state_kind == "saving" {
        saving_rating
    } else {
        record_rating
    }
}

pub fn is_pending(state_kind: Option<&str>) -> bool {
    matches!(state_kind, Some(kind) if kind != "recorded")
}

pub fn show_up_button(active_rating: Option<&str>) -> bool {
    active_rating != Some("down")
}

pub fn show_down_button(active_rating: Option<&str>) -> bool {
    active_rating != Some("up")
}

pub fn turn_feedback_actions_el(state_kind: Option<&str>, saving_rating: Option<&str>, record_rating: Option<&str>) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let rating = active_rating(state_kind.unwrap_or(""), saving_rating, record_rating);
    let pending = is_pending(state_kind);
    let mut row = div().flex().items_center().gap(px(4.0));
    if show_up_button(rating) {
        row = row.child(
            div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(6.0))
                .text_xs()
                .text_color(if rating == Some("up") { th.success } else { th.muted })
                .child(if pending && rating == Some("up") { "👍…" } else { "👍" }),
        );
    }
    if show_down_button(rating) {
        row = row.child(
            div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(6.0))
                .text_xs()
                .text_color(if rating == Some("down") { th.danger } else { th.muted })
                .child(if pending && rating == Some("down") { "👎…" } else { "👎" }),
        );
    }
    row.into_any_element()
}

fn prefetch_form(session_id: Option<&str>, prefetch: &mut dyn FnMut(&str)) {
    if let Some(sid) = session_id {
        prefetch(sid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_rating_button_visibility() {
        assert_eq!(active_rating("saving", Some("up"), Some("down")), Some("up"));
        assert_eq!(active_rating("recorded", Some("up"), Some("down")), Some("down"));
        assert!(!is_pending(None));
        assert!(!is_pending(Some("recorded")));
        assert!(is_pending(Some("saving")));
        assert!(show_up_button(None));
        assert!(!show_up_button(Some("down")));
        assert!(show_down_button(Some("down")));
        assert!(!show_down_button(Some("up")));
    }
}
