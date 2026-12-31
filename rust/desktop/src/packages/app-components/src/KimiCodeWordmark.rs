//! Port of `packages/app-components/src/KimiCodeWordmark.vue` (30 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/KimiCodeWordmark.vue";
pub const TS_LINES: usize = 30;

pub const TS_FUNCTIONS: &[&str] = &["ariaLabel"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const WORDMARK_VIEWBOX: &str = "0 0 304.035 64";

pub fn aria_label() -> &'static str {
    "Kimi Code"
}

pub fn kimi_code_wordmark_el(th: Theme) -> Div {
    div()
        .text_size(px(16.))
        .font_weight(FontWeight::BOLD)
        .text_color(th.text_strong)
        .child(aria_label())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn exposes_wordmark_accessibility_label() {
        assert_eq!(aria_label(), "Kimi Code");
    }
}
