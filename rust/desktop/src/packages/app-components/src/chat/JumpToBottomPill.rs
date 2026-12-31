//! Port of `packages/app-components/src/chat/JumpToBottomPill.vue` (60 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/JumpToBottomPill.vue";
pub const TS_LINES: usize = 60;

pub const TS_FUNCTIONS: &[&str] = &["resolvedLabel"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub show: bool,
    pub label: String,
    pub ariaLabel: String,
}

pub fn resolved_label(label: Option<&str>) -> String {
    match label.filter(|s| !s.is_empty()) {
        Some(custom) => custom.to_string(),
        None => tr_en("conversation.backToBottom"),
    }
}

pub fn jump_to_bottom_pill_el(show: bool, label: Option<&str>, th: Theme) -> Div {
    if !show {
        return div();
    }
    div()
        .rounded_full()
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .shadow(vec![BoxShadow {
            color: Rgba {
                r: 11.0 / 255.0,
                g: 34.0 / 255.0,
                b: 78.0 / 255.0,
                a: 0.12,
            }
            .into(),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(14.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .px(px(11.))
        .py(px(5.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(th.accent)
        .hover(|d| d.bg(th.accent_soft).border_color(th.accent))
        .child("↓")
        .child(resolved_label(label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn uses_custom_label_or_i18n_default() {
        assert_eq!(resolved_label(Some("Latest")), "Latest");
        assert_eq!(resolved_label(None), tr_en("conversation.backToBottom"));
    }
}
