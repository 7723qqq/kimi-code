//! Port of `apps/desktop/src/renderer/pin/PinnedScreenshot.vue` (164 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/pin/PinnedScreenshot.vue";
pub const TS_LINES: usize = 164;
pub const DRAG_THRESHOLD_PX: f64 = 3.0;

pub const TS_FUNCTIONS: &[&str] = &["cursorForEdge", "wheelScaleDelta", "shouldCommitDragMove"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {}

pub fn cursor_for_edge(edge: Option<&str>) -> &'static str {
    match edge {
        None => "move",
        Some("top") | Some("bottom") => "ns-resize",
        Some("left") | Some("right") => "ew-resize",
        Some("top-left") | Some("bottom-right") => "nwse-resize",
        Some("top-right") | Some("bottom-left") => "nesw-resize",
        _ => "move",
    }
}

pub fn wheel_scale_delta(delta_y: f64) -> Option<f64> {
    if delta_y == 0.0 || !delta_y.is_finite() {
        None
    } else if delta_y < 0.0 {
        Some(0.1)
    } else {
        Some(-0.1)
    }
}

pub fn should_commit_drag_move(already_moved: bool, delta_x: f64, delta_y: f64) -> bool {
    already_moved || delta_x.hypot(delta_y) >= DRAG_THRESHOLD_PX
}

pub fn pinned_screenshot_el(width: f32, height: f32, selected: bool) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    div()
        .id(crate::apps::desktop::src::main::screenshot::screenshot_pin_preload::CHANNEL_READY)
        .w(px(width.max(40.0)))
        .h(px(height.max(40.0)))
        .rounded(px(8.0))
        .border_1()
        .border_color(if selected { th.accent } else { th.line })
        .bg(th.bg)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_pin_cursors_wheel_deltas_and_drag_threshold() {
        assert_eq!(cursor_for_edge(None), "move");
        assert_eq!(cursor_for_edge(Some("top")), "ns-resize");
        assert_eq!(cursor_for_edge(Some("left")), "ew-resize");
        assert_eq!(cursor_for_edge(Some("top-left")), "nwse-resize");
        assert_eq!(cursor_for_edge(Some("top-right")), "nesw-resize");
        assert_eq!(wheel_scale_delta(-10.0), Some(0.1));
        assert_eq!(wheel_scale_delta(10.0), Some(-0.1));
        assert_eq!(wheel_scale_delta(0.0), None);
        assert!(!should_commit_drag_move(false, 1.0, 1.0));
        assert!(should_commit_drag_move(false, 3.0, 0.0));
        assert!(should_commit_drag_move(true, 0.0, 0.0));
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PinDragState {
    pub pointer_id: Option<i64>,
    pub x: f64,
    pub y: f64,
    pub edge: Option<String>,
    pub moved: bool,
    pub failed: bool,
}

pub fn edge_at(platform: &str, local_x: f64, local_y: f64, width: f64, height: f64) -> Option<String> {
    if platform != "win32" {
        return None;
    }
    crate::apps::desktop::src::shared::screenshot_pin::pin_resize_edge_at(local_x, local_y, width, height)
        .map(|e| format!("{e:?}"))
}

pub fn on_pointer_down(
    state: &mut PinDragState,
    button: i32,
    pointer_id: i64,
    screen_x: f64,
    screen_y: f64,
    edge: Option<String>,
) -> bool {
    if button != 0 {
        return false;
    }
    state.moved = false;
    state.pointer_id = Some(pointer_id);
    state.x = screen_x;
    state.y = screen_y;
    state.edge = edge;
    true
}

pub fn on_pointer_move(
    state: &mut PinDragState,
    pointer_id: i64,
    screen_x: f64,
    screen_y: f64,
) -> Option<(Option<String>, f64, f64)> {
    if state.pointer_id != Some(pointer_id) {
        return None;
    }
    let dx = screen_x - state.x;
    let dy = screen_y - state.y;
    if !should_commit_drag_move(state.moved, dx, dy) {
        return None;
    }
    state.moved = true;
    state.x = screen_x;
    state.y = screen_y;
    Some((state.edge.clone(), dx, dy))
}

pub fn end_drag(state: &mut PinDragState) {
    state.pointer_id = None;
    state.edge = None;
}

pub fn on_double_click(state: &PinDragState, button: i32) -> bool {
    button == 0 && !state.moved
}

pub fn on_wheel(delta_y: f64) -> Option<f64> {
    wheel_scale_delta(delta_y)
}

pub fn on_image_error(state: &mut PinDragState) {
    state.failed = true;
}
