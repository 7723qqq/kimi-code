//! Port of `packages/app-components/src/FileTreeSidebarFrame.vue` (83 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/FileTreeSidebarFrame.vue";
pub const TS_LINES: usize = 83;

pub const TS_FUNCTIONS: &[&str] = &["isReversedResize"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const TREE_WIDTH_KEY: &str = "kimi-web.file-tree-width";
pub const DEFAULT_WIDTH: f64 = 224.0;
pub const MIN_WIDTH: f64 = 160.0;
pub const MAX_WIDTH: f64 = 400.0;

pub fn is_reversed_resize(position: &str) -> bool {
    position == "right"
}

pub fn file_tree_sidebar_frame_el(width: f64, child: AnyElement, th: Theme) -> Div {
    let position = crate::packages::app_components::src::composables::useFileTreePosition::current_file_tree_position();
    div()
        .relative()
        .w(px(width.clamp(MIN_WIDTH, MAX_WIDTH) as f32))
        .h_full()
        .min_h_0()
        .flex_none()
        .flex()
        .flex_col()
        .when(position == "right", |frame| frame.border_l(px(1.)))
        .when(position == "left", |frame| frame.border_r(px(1.)))
        .border_color(th.line)
        .bg(th.sidebar_bg)
        .child(div().flex_1().min_h_0().flex().flex_col().overflow_hidden().child(child))
}


use crate::packages::app_components::src::composables::useFileTreePosition::FileTreePosition;

pub fn parse_css_width_token(raw: &str, fallback: f64) -> f64 {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return fallback;
    }
    match trimmed
        .trim_end_matches("px")
        .trim()
        .parse::<f64>()
    {
        Ok(value) if value.is_finite() => value,
        _ => fallback,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileTreeSidebarFrameState {
    pub position: FileTreePosition,
    pub default_width: f64,
    pub min_width: f64,
    pub max_width: f64,
    pub width: f64,
}

impl Default for FileTreeSidebarFrameState {
    fn default() -> Self {
        Self {
            position: "right".into(),
            default_width: DEFAULT_WIDTH,
            min_width: MIN_WIDTH,
            max_width: MAX_WIDTH,
            width: DEFAULT_WIDTH,
        }
    }
}

impl FileTreeSidebarFrameState {
    pub fn from_tokens(
        position: FileTreePosition,
        panel_raw: &str,
        min_raw: &str,
        max_raw: &str,
    ) -> Self {
        let default_width = parse_css_width_token(panel_raw, DEFAULT_WIDTH);
        let min_width = parse_css_width_token(min_raw, MIN_WIDTH);
        let max_width = parse_css_width_token(max_raw, MAX_WIDTH);
        Self {
            position,
            default_width,
            min_width,
            max_width,
            width: default_width,
        }
    }

    pub fn set_width(&mut self, width: f64) {
        self.width = width.clamp(self.min_width, self.max_width);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reverses_resize_handle_when_docked_on_right() {
        assert!(is_reversed_resize("right"));
        assert!(!is_reversed_resize("left"));
    }
}
