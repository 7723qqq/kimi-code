//! Port of `packages/app-components/src/composer/ComposerMenuHints.vue` (35 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n::{self, Locale};
use crate::prelude::*;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ComposerMenuHints.vue";
pub const TS_LINES: usize = 35;

pub const TS_FUNCTIONS: &[&str] = &["hints"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuHint {
    pub keys: &'static [&'static str],
    pub label: String,
}

pub fn hints_for(locale: Locale) -> Vec<MenuHint> {
    vec![
        MenuHint { keys: &["arrowup", "arrowdown"], label: i18n::t(locale, "composer.menuHintNavigate").to_string() },
        MenuHint { keys: &["enter"], label: i18n::t(locale, "composer.menuHintSelect").to_string() },
        MenuHint { keys: &["tab"], label: i18n::t(locale, "composer.menuHintComplete").to_string() },
        MenuHint { keys: &["escape"], label: i18n::t(locale, "composer.menuHintClose").to_string() },
    ]
}

pub fn hints() -> Vec<MenuHint> {
    hints_for(Locale::En)
}

pub fn composer_menu_hints_el(locale: Locale, th: Theme) -> Div {
    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(12.))
        .px(px(10.))
        .py(px(6.))
        .border_t(px(1.))
        .border_color(th.line)
        .text_size(px(11.))
        .text_color(th.faint);
    for hint in hints_for(locale) {
        row = row.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .child(div().rounded(px(4.)).bg(th.hover).px(px(4.)).text_color(th.muted).child(hint.keys.join("/")))
                .child(hint.label),
        );
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn returns_four_keyboard_hints() {
        let h = hints();
        assert_eq!(h.len(), 4);
        assert_eq!(h[1].keys, &["enter"]);
    }
}
