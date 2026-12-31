//! Port of `packages/app-components/src/composer/ComposerMenuSectionLabel.vue` (19 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ComposerMenuSectionLabel.vue";
pub const TS_LINES: usize = 19;

pub const TS_FUNCTIONS: &[&str] = &["hasTopSpacing"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub afterSection: bool,
}

pub fn has_top_spacing(props: &Props) -> bool {
    props.afterSection
}

pub fn composer_menu_section_label_el(label: &str, after_section: bool, th: Theme) -> Div {
    div()
        .px(px(10.))
        .pb(px(4.))
        .pt(px(if after_section { 8. } else { 4. }))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(th.faint)
        .child(label.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn applies_spacing_when_following_another_section() {
        assert!(!has_top_spacing(&Props { afterSection: false }));
        assert!(has_top_spacing(&Props { afterSection: true }));
    }
}
