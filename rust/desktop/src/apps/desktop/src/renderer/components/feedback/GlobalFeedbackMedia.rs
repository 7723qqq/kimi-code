//! Port of `apps/desktop/src/renderer/components/feedback/GlobalFeedbackMedia.vue` (60 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::apps::desktop::src::renderer::components::feedback::feedbackMedia::FEEDBACK_MEDIA_LIMIT;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/feedback/GlobalFeedbackMedia.vue";
pub const TS_LINES: usize = 60;

pub const TS_FUNCTIONS: &[&str] = &["formatVideoDuration", "canAddMore"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub disabled: bool,
    pub errors: Vec<String>,
}

pub fn pick(item_count: usize) -> bool {
    can_add_more(item_count)
}

pub fn read_duration(duration_seconds: f64) -> Option<String> {
    format_video_duration(duration_seconds)
}

pub fn format_video_duration(duration_seconds: f64) -> Option<String> {
    if !duration_seconds.is_finite() || duration_seconds < 0.0 {
        return None;
    }
    let seconds = duration_seconds.floor() as u64;
    Some(format!("{:02}:{:02}", seconds / 60, seconds % 60))
}

pub fn can_add_more(item_count: usize) -> bool {
    item_count < FEEDBACK_MEDIA_LIMIT
}

pub fn global_feedback_media_el(props: &Props) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let mut root = div().flex().flex_col().gap(px(6.0));
    let mut row = div().flex().flex_wrap().gap(px(6.0));
    for _item in &props.items {
        row = row.child(
            div()
                .w(px(56.0))
                .h(px(56.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(th.line)
                .bg(th.surface),
        );
    }
    if can_add_more(props.items.len()) && !props.disabled {
        row = row.child(
            div()
                .w(px(56.0))
                .h(px(56.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(th.line)
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(th.muted)
                .child("+"),
        );
    }
    root = root.child(row);
    for err in &props.errors {
        root = root.child(div().text_xs().text_color(th.danger).child(err.clone()));
    }
    root.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_video_duration_and_caps_add_button() {
        assert_eq!(format_video_duration(0.0).as_deref(), Some("00:00"));
        assert_eq!(format_video_duration(125.9).as_deref(), Some("02:05"));
        assert_eq!(format_video_duration(f64::NAN), None);
        assert!(can_add_more(FEEDBACK_MEDIA_LIMIT - 1));
        assert!(!can_add_more(FEEDBACK_MEDIA_LIMIT));
    }
}
