//! Port of `apps/desktop/src/renderer/screenshot/ScreenshotLoupe.vue` (227 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/screenshot/ScreenshotLoupe.vue";
pub const TS_LINES: usize = 227;
pub const COPIED_RESET_MS: u64 = 1_200;

pub const TS_FUNCTIONS: &[&str] = &[
    "displayColor",
    "nearPanel",
    "toggleFormat",
    "updatePinnedForPointer",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub context: Value,
    pub pointer: Value,
    pub allowFormatToggle: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoupeColorFormat {
    Hex,
    Rgba,
}

impl LoupeColorFormat {
    pub fn toggle(self) -> Self {
        match self {
            Self::Hex => Self::Rgba,
            Self::Rgba => Self::Hex,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::Rgba => "RGBA",
        }
    }
}

pub fn display_color(format: LoupeColorFormat, color_text: &str) -> &str {
    match format {
        LoupeColorFormat::Rgba => color_text
            .strip_prefix("rgba(")
            .and_then(|s| s.strip_suffix(')'))
            .unwrap_or(color_text),
        LoupeColorFormat::Hex => color_text,
    }
}

pub fn near_panel(
    point: (f64, f64),
    panel_pos: (f64, f64),
    panel_size: (f64, f64),
    scale: f64,
    margin: f64,
) -> bool {
    point.0 >= panel_pos.0 - margin
        && point.0 <= panel_pos.0 + panel_size.0 * scale + margin
        && point.1 >= panel_pos.1 - margin
        && point.1 <= panel_pos.1 + panel_size.1 * scale + margin
}

pub fn update_pinned_for_pointer(
    currently_pinned: bool,
    point: (f64, f64),
    panel_pos: (f64, f64),
    panel_size: (f64, f64),
    scale: f64,
) -> (bool, bool) {
    if currently_pinned {
        if !near_panel(point, panel_pos, panel_size, scale, 24.0) {
            (false, true)
        } else {
            (true, false)
        }
    } else if near_panel(point, panel_pos, panel_size, scale, 12.0) {
        (true, false)
    } else {
        (false, true)
    }
}

pub fn screenshot_loupe_el(format: LoupeColorFormat, color_text: &str, pinned: bool) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    div()
        .w(px(136.0))
        .p(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(if pinned { th.accent } else { th.line })
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(div().text_xs().text_color(th.muted).child(format.label()))
        .child(
            div()
                .text_xs()
                .text_color(th.text_strong)
                .child(display_color(format, color_text).to_string()),
        )
        .into_any_element()
}

pub fn toggle_format(current: LoupeColorFormat) -> LoupeColorFormat {
    current.toggle()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoupeTileState {
    pub width: u32,
    pub height: u32,
}

pub fn release_tile(tile: &mut Option<LoupeTileState>) {
    if let Some(t) = tile.as_mut() {
        t.width = 1;
        t.height = 1;
    }
    *tile = None;
}

pub fn ensure_tile(tile: &mut Option<LoupeTileState>, pixels: u32) -> &mut LoupeTileState {
    tile.get_or_insert(LoupeTileState {
        width: pixels,
        height: pixels,
    })
}

pub fn render(
    tile: &mut Option<LoupeTileState>,
    copied: &mut bool,
    pixels: u32,
    sample: Option<[u8; 4]>,
) -> Option<[u8; 4]> {
    *copied = false;
    let _current_tile = ensure_tile(tile, pixels);
    sample
}

pub fn copy_color(
    capture_id: &str,
    value: &str,
    current_capture_id: &str,
    current_value: &str,
    copy_ok: bool,
) -> bool {
    if value.is_empty() || !copy_ok {
        return false;
    }
    current_capture_id == capture_id && current_value == value
}

pub fn on_keydown(
    key: &str,
    meta: bool,
    ctrl: bool,
    alt: bool,
    is_composing: bool,
    repeat: bool,
    allow_format_toggle: bool,
    shift_armed: &mut bool,
) -> bool {
    if is_composing || repeat {
        return false;
    }
    if key == "Shift" {
        *shift_armed = !meta && !ctrl && !alt && allow_format_toggle;
        return false;
    }
    *shift_armed = false;
    !meta && !ctrl && !alt && key.eq_ignore_ascii_case("c")
}

pub fn on_keyup(
    key: &str,
    allow_format_toggle: bool,
    shift_armed: &mut bool,
    format: &mut LoupeColorFormat,
) -> bool {
    if key != "Shift" {
        return false;
    }
    let toggled = *shift_armed && allow_format_toggle;
    if toggled {
        *format = toggle_format(*format);
    }
    *shift_armed = false;
    toggled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn toggles_color_format_and_hysteresis_pins_loupe() {
        assert_eq!(LoupeColorFormat::Hex.toggle(), LoupeColorFormat::Rgba);
        assert_eq!(LoupeColorFormat::Rgba.label(), "RGBA");
        assert_eq!(display_color(LoupeColorFormat::Hex, "#FF00AA"), "#FF00AA");
        assert_eq!(display_color(LoupeColorFormat::Rgba, "rgba(255,0,170,1)"), "255,0,170,1");

        let pos = (100.0, 100.0);
        let size = (136.0, 216.0);
        assert_eq!(update_pinned_for_pointer(false, (95.0, 150.0), pos, size, 1.0), (true, false));
        assert_eq!(update_pinned_for_pointer(true, (80.0, 150.0), pos, size, 1.0), (true, false));
        assert_eq!(update_pinned_for_pointer(true, (70.0, 150.0), pos, size, 1.0), (false, true));
        assert_eq!(update_pinned_for_pointer(false, (10.0, 10.0), pos, size, 1.0), (false, true));
    }
}
