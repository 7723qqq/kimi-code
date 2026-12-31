//! Port of `packages/app-components/src/composer/ModelMenuOptionRow.vue` (77 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ModelMenuOptionRow.vue";
pub const TS_LINES: usize = 77;

pub const TS_FUNCTIONS: &[&str] = &["elementTag", "checkIconSize"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn element_tag(variant: &str) -> &'static str {
    if variant == "sheet" {
        "button"
    } else {
        "div"
    }
}

pub fn check_icon_size(variant: &str) -> &'static str {
    if variant == "sheet" {
        "md"
    } else {
        "sm"
    }
}

pub fn model_menu_option_row_el(label: &str, selected: bool, th: Theme) -> Div {
    div()
        .rounded(px(6.))
        .bg(if selected { th.accent_soft } else { th.bg })
        .px(px(10.))
        .py(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .text_size(px(12.))
        .child(div().flex_1().min_w_0().truncate().text_color(th.text).child(label.to_string()))
        .when(selected, |d| d.child(div().flex_none().text_color(th.accent).child("✓")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn adapts_tag_and_check_size_by_variant() {
        assert_eq!(element_tag("sheet"), "button");
        assert_eq!(element_tag("menu"), "div");
        assert_eq!(check_icon_size("sheet"), "md");
        assert_eq!(check_icon_size("menu"), "sm");
    }
}
