//! Port of `packages/app-components/src/sidebar/SidebarSectionHeader.vue` (132 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/sidebar/SidebarSectionHeader.vue";
pub const TS_LINES: usize = 132;

pub const TS_FUNCTIONS: &[&str] = &["ariaExpanded"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub title: String,
    pub collapsed: bool,
    pub toggleLabel: String,
}

pub fn aria_expanded(props: &Props) -> bool {
    !props.collapsed
}

pub fn sidebar_section_header_el(props: &Props, th: Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(6.))
        .px(px(8.))
        .py(px(4.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(th.faint)
        .child(props.title.clone())
        .child(if props.collapsed { "▸" } else { "▾" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn inverts_collapsed_state_for_aria_expanded() {
        assert!(aria_expanded(&Props { collapsed: false, ..Default::default() }));
        assert!(!aria_expanded(&Props { collapsed: true, ..Default::default() }));
    }
}
