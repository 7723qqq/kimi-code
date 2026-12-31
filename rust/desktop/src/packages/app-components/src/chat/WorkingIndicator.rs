//! Port of `packages/app-components/src/chat/WorkingIndicator.vue` (96 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/WorkingIndicator.vue";
pub const TS_LINES: usize = 96;

pub const TS_FUNCTIONS: &[&str] = &["formattedLabel", "animatesEyes", "animatesLabel"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub label: String,
    pub labelDetail: Value,
    pub idle: bool,
    pub staticLabel: bool,
}

pub fn formatted_label(label: Option<&str>, label_detail: Option<&str>) -> Option<String> {
    let base = label.unwrap_or("");
    let detail = label_detail.filter(|s| !s.is_empty());
    if base.is_empty() && detail.is_none() {
        return None;
    }
    match detail {
        Some(d) => Some(format!("{base} · {d}")),
        None => Some(base.to_string()),
    }
}

pub fn animates_eyes(idle: bool) -> bool {
    !idle
}

pub fn animates_label(static_label: bool) -> bool {
    !static_label
}

pub fn working_indicator_el(label: Option<&str>, detail: Option<&str>, idle: bool, th: Theme) -> Div {
    let text = formatted_label(label, detail).unwrap_or_default();
    let face_bg = if idle { th.faint } else { th.accent };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(24.))
                .h(px(16.))
                .flex_none()
                .rounded(px(2.))
                .bg(face_bg)
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .child(div().w(px(3.)).h(px(4.5)).bg(hsla(0.0, 0.0, 1.0, 1.0)))
                .child(div().w(px(3.)).h(px(4.5)).bg(hsla(0.0, 0.0, 1.0, 1.0))),
        )
        .when(!text.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .text_color(if idle { th.faint } else { th.muted })
                    .child(text),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_label_and_animation_flags() {
        assert_eq!(formatted_label(None, None), None);
        assert_eq!(formatted_label(Some("Working"), None), Some("Working".into()));
        assert_eq!(
            formatted_label(Some("Working"), Some("3s")),
            Some("Working · 3s".into())
        );
        assert!(animates_eyes(false));
        assert!(!animates_eyes(true));
        assert!(!animates_label(true));
    }
}
