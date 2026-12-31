//! Port of `packages/app-components/src/chat/AskAnswerReceipt.vue` (50 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/AskAnswerReceipt.vue";
pub const TS_LINES: usize = 50;

pub const TS_FUNCTIONS: &[&str] = &["title", "toggle"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnswerReceiptRow {
    pub question: String,
    pub answer: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub rows: Vec<Value>,
    pub open: bool,
}

pub fn title() -> String {
    tr_en("tools.ask.collected")
}

pub fn toggle(open: bool) -> bool {
    !open
}

pub fn ask_answer_receipt_el(rows: &[AnswerReceiptRow], open: bool, th: Theme) -> Div {
    let mut root = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .p(px(8.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .text_size(px(12.))
                .child(div().font_weight(FontWeight::MEDIUM).text_color(th.text).child(title()))
                .child(div().text_color(th.faint).child(if open { "▾" } else { "▸" })),
        );
    if open {
        for row in rows {
            root = root.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .text_size(px(11.))
                    .child(div().text_color(th.faint).child(row.question.clone()))
                    .child(div().text_color(th.text).child(row.answer.clone())),
            );
        }
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn toggles_receipt_open_state() {
        assert!(toggle(false));
        assert!(!toggle(true));
        assert_eq!(title(), tr_en("tools.ask.collected"));
    }
}
