//! Port of `apps/desktop/src/renderer/components/terminal/TerminalResizeHandle.vue` (97 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::apps::desktop::src::renderer::lib::resizeSteps::resize_handle_step;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/terminal/TerminalResizeHandle.vue";
pub const TS_LINES: usize = 97;

pub const TS_FUNCTIONS: &[&str] = &["onKeydown"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub storageKey: String,
    pub defaultHeight: f64,
    pub min: f64,
    pub max: f64,
    pub ariaLabel: Option<String>,
}

pub fn next_height_for_key(
    current: f64,
    min: f64,
    max: f64,
    key: &str,
    shift_key: bool,
) -> Option<f64> {
    next_height_for_key_with_css(current, min, max, key, shift_key, None, None)
}

pub fn next_height_for_key_with_css(
    current: f64,
    min: f64,
    max: f64,
    key: &str,
    shift_key: bool,
    css_large: Option<&str>,
    css_regular: Option<&str>,
) -> Option<f64> {
    let dir = match key {
        "ArrowUp" => 1.0,
        "ArrowDown" => -1.0,
        _ => return None,
    };
    let step = dir * resize_handle_step(shift_key, css_large, css_regular);
    Some((current + step).clamp(min, max))
}

pub fn terminal_resize_handle_el(props: &Props, dragging: bool) -> gpui::Div {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    div()
        .h(px(2.0))
        .w_full()
        .bg(if dragging { th.accent } else { th.line })
        .when(props.ariaLabel.is_some(), |el| el)
}

pub fn on_keydown(
    current: f64,
    min: f64,
    max: f64,
    key: &str,
    shift_key: bool,
) -> Option<f64> {
    next_height_for_key(current, min, max, key, shift_key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn steps_and_clamps_terminal_height_on_arrows() {
        let up = next_height_for_key(200.0, 100.0, 400.0, "ArrowUp", false).unwrap();
        assert!(up > 200.0);
        let down = next_height_for_key(105.0, 100.0, 400.0, "ArrowDown", true).unwrap();
        assert_eq!(down, 100.0);
        assert_eq!(next_height_for_key(200.0, 100.0, 400.0, "ArrowLeft", false), None);
    }
}
