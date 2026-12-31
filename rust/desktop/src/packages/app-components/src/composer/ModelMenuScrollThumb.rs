//! Port of `packages/app-components/src/composer/ModelMenuScrollThumb.vue` (55 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ModelMenuScrollThumb.vue";
pub const TS_LINES: usize = 55;

pub const TS_FUNCTIONS: &[&str] = &["thumbStyle"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn thumb_style(top: f64, height: f64) -> (String, String) {
    (format!("{top}px"), format!("{height}px"))
}

pub fn model_menu_scroll_thumb_el(height: f64, th: Theme) -> Div {
    div()
        .w(px(4.))
        .h(px(height.max(12.0) as f32))
        .rounded_full()
        .bg(th.line_strong)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_thumb_top_and_height_px() {
        assert_eq!(thumb_style(12.0, 48.0), ("12px".into(), "48px".into()));
    }
}
