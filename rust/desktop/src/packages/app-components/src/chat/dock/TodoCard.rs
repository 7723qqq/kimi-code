//! Port of `packages/app-components/src/chat/dock/TodoCard.vue` (78 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/dock/TodoCard.vue";
pub const TS_LINES: usize = 78;

pub const TS_FUNCTIONS: &[&str] = &["rowClass", "glyphClass", "emptyLabel"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub todos: Vec<Value>,
}

pub fn row_class(status: &str) -> String {
    format!("s-{status}")
}

pub fn glyph_class(status: &str) -> String {
    format!("g-{status}")
}

pub fn is_spinner(status: &str) -> bool {
    status == "in_progress"
}

pub fn empty_label() -> String {
    tr_en("tasks.emptyTodo")
}

pub fn empty_label_locale(locale: i18n::Locale) -> String {
    i18n::t(locale, "tasks.emptyTodo").to_string()
}

pub fn todo_glyph(status: &str) -> &'static str {
    match status {
        "completed" | "done" => "☑",
        "in_progress" => "◐",
        _ => "○",
    }
}

pub fn todo_card_el(items: &[(String, String)], locale: i18n::Locale, th: Theme) -> Div {
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .rounded(px(10.))
        .border_1()
        .border_color(th.line)
        .bg(th.sidebar_bg)
        .px(px(10.))
        .py(px(8.));
    if items.is_empty() {
        return col.child(
            div()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(empty_label_locale(locale)),
        );
    }
    for (title, status) in items {
        let color = if status == "completed" || status == "done" {
            th.muted
        } else if is_spinner(status) {
            th.accent
        } else {
            th.text
        };
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .child(div().flex_none().text_color(color).child(todo_glyph(status)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(if status == "completed" || status == "done" {
                            th.muted
                        } else {
                            th.text
                        })
                        .child(title.clone()),
                ),
        );
    }
    col
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_todo_status_classes_and_spinner() {
        assert_eq!(row_class("in_progress"), "s-in_progress");
        assert_eq!(glyph_class("done"), "g-done");
        assert!(is_spinner("in_progress"));
        assert!(!is_spinner("pending"));
        assert_eq!(empty_label(), tr_en("tasks.emptyTodo"));
    }
}
