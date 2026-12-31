//! Port of `packages/app-components/src/chat/GoalNotice.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/GoalNotice.vue";
pub const TS_LINES: usize = 142;

pub fn split_goal_criterion(text: &str) -> (String, Option<String>) {
    match text.find(" --done ") {
        Some(idx) => {
            let crit = text[idx + " --done ".len()..].trim().to_string();
            (
                text[..idx].trim().to_string(),
                if crit.is_empty() { None } else { Some(crit) },
            )
        }
        None => (text.to_string(), None),
    }
}

pub fn toggle_label(expanded: bool, locale: Locale) -> String {
    t(
        locale,
        if expanded {
            "conversation.goal.hidePrompt"
        } else {
            "conversation.goal.showPrompt"
        },
    )
    .to_string()
}

pub fn goal_notice_el(
    text: &str,
    expanded: bool,
    locale: Locale,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let mut bubble = div()
        .max_w_full()
        .px(px(12.))
        .py(px(8.))
        .rounded(px(12.))
        .bg(th.user_bubble)
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .when_some(toggle_btn, |d, btn| d.child(btn))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.faint)
                        .child(t(locale, "conversation.goal.bubble").to_string()),
                ),
        );
    if expanded && !text.is_empty() {
        bubble = bubble.child(
            div()
                .pl(px(12.))
                .border_l(px(2.))
                .border_color(th.line)
                .text_size(px(12.))
                .text_color(th.faint)
                .child(text.to_string()),
        );
    }
    div()
        .flex()
        .flex_col()
        .items_end()
        .gap_1()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .text_size(px(12.))
                .text_color(th.faint)
                .child("◎")
                .child(t(locale, "conversation.goal.continuation").to_string()),
        )
        .child(bubble)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn splits_goal_criterion_and_selects_toggle_key() {
        let (obj, crit) = split_goal_criterion("Ship release --done tests green");
        assert_eq!(obj, "Ship release");
        assert_eq!(crit.as_deref(), Some("tests green"));
        assert_eq!(split_goal_criterion("No criterion"), ("No criterion".into(), None));
        assert_eq!(toggle_label(false, Locale::En), t(Locale::En, "conversation.goal.showPrompt"));
        assert_eq!(toggle_label(true, Locale::En), t(Locale::En, "conversation.goal.hidePrompt"));
    }
}
