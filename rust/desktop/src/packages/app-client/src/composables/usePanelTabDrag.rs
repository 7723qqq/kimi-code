//! Port of `packages/app-client/src/composables/usePanelTabDrag.ts`.
//!
//! The TS composable wires pointer sessions and animation frames to DOM
//! elements. Rust keeps the placement math: bar hit tolerance, the clamped drag
//! translation, the drop commit decision and the frame delta.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::lib::panel_tab_drag::PanelTabSlot;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePanelTabDrag.ts";
pub const TS_LINES: usize = 248;

pub const TS_FUNCTIONS: &[&str] = &["usePanelTabDrag"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("usePanelTabDrag", "function")];

pub const DEFAULT_FRAME_MS: f64 = 1000.0 / 60.0;
pub const MAX_FRAME_MS: f64 = 32.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BarRect {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub height: f64,
}

/// `withinBar`: half a bar height of vertical tolerance.
pub fn within_bar(rect: &BarRect, pointer_y: f64) -> bool {
    let tolerance = rect.height / 2.0;
    pointer_y >= rect.top - tolerance && pointer_y <= rect.bottom + tolerance
}

/// `updatePreview` translate clamp: keep the dragged slot between the first
/// and last slots while following the pointer.
pub fn clamp_translate(desired: f64, source: &PanelTabSlot, first: &PanelTabSlot, last: &PanelTabSlot) -> f64 {
    let lower = first.start - source.start;
    let upper = last.start + last.size - source.start - source.size;
    desired.max(lower).min(upper)
}

/// Indicator position: never left of half the gap.
pub fn indicator_left(slot_start: f64, gap: f64) -> f64 {
    (gap / 2.0).max(slot_start - gap / 2.0)
}

/// `updateFrame` elapsed time: 60fps before the first frame, capped afterward.
pub fn frame_elapsed(last_frame_time: Option<f64>, time: f64) -> f64 {
    match last_frame_time {
        None => DEFAULT_FRAME_MS,
        Some(last) => (time - last).min(MAX_FRAME_MS),
    }
}

/// `updateFrame` next scroll position: clamped to the scrollable range.
pub fn next_scroll_left(scroll_left: f64, speed: f64, elapsed: f64, scroll_width: f64, client_width: f64) -> f64 {
    let max = (scroll_width - client_width).max(0.0);
    (scroll_left + speed * elapsed / 1000.0).max(0.0).min(max)
}

/// `updateFrame` continue condition: a nonzero speed that actually moved.
pub fn keep_scrolling(speed: f64, moved: bool) -> bool {
    speed != 0.0 && moved
}

/// `end`: whether the drop is committed into the bar at the computed index.
pub fn commits_drop(dropped: bool, external_index: Option<usize>, inside: bool) -> bool {
    dropped && external_index.is_none() && inside
}

/// `end`: visual left edge of the dragged tab in content coordinates.
pub fn visual_left(container_left: f64, scroll_left: f64, source_start: f64, translate_x: f64) -> f64 {
    container_left - scroll_left + source_start + translate_x
}

/// `end`: settle offset for the dragged element after the move.
pub fn settle_offset(visual_left_value: f64, tab_left: f64) -> f64 {
    visual_left_value - tab_left
}

/// `styleFor` transform offset for one tab.
pub fn style_offset(
    id: &str,
    dragging_id: Option<&str>,
    translate_x: f64,
    index: usize,
    source_index: usize,
    to: usize,
    source_size: f64,
    gap: f64,
    slots: &[PanelTabSlot],
) -> Option<f64> {
    let dragging_id = dragging_id?;
    slots.get(index)?;
    slots.get(source_index)?;
    Some(if id == dragging_id {
        translate_x
    } else {
        crate::packages::app_client::src::lib::panel_tab_drag::panel_tab_preview_offset(
            index,
            source_index,
            to,
            source_size,
            gap,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(id: &str, start: f64, size: f64) -> PanelTabSlot {
        PanelTabSlot { id: id.to_string(), start, size }
    }

    #[core::prelude::v1::test]
    fn checks_bar_hit_and_clamps_translate() {
        let rect = BarRect { left: 0.0, right: 200.0, top: 10.0, bottom: 40.0, height: 30.0 };
        assert!(within_bar(&rect, 10.0));
        assert!(within_bar(&rect, -4.0));
        assert!(within_bar(&rect, 54.0));
        assert!(!within_bar(&rect, -6.0));
        assert!(!within_bar(&rect, 56.0));

        let source = slot("b", 100.0, 50.0);
        let first = slot("a", 0.0, 50.0);
        let last = slot("c", 200.0, 50.0);
        assert_eq!(clamp_translate(-500.0, &source, &first, &last), -100.0);
        assert_eq!(clamp_translate(500.0, &source, &first, &last), 100.0);
        assert_eq!(clamp_translate(20.0, &source, &first, &last), 20.0);
        assert_eq!(indicator_left(150.0, 8.0), 146.0);
        assert_eq!(indicator_left(2.0, 8.0), 4.0);
    }

    #[core::prelude::v1::test]
    fn computes_frame_deltas_and_scrolling() {
        assert!((frame_elapsed(None, 0.0) - 1000.0 / 60.0).abs() < 1e-9);
        assert_eq!(frame_elapsed(Some(100.0), 120.0), 20.0);
        assert_eq!(frame_elapsed(Some(100.0), 200.0), 32.0);
        assert_eq!(next_scroll_left(50.0, 100.0, 16.0, 500.0, 200.0), 51.6);
        assert_eq!(next_scroll_left(295.0, 100.0, 100.0, 500.0, 200.0), 300.0);
        assert_eq!(next_scroll_left(10.0, -100.0, 1000.0, 500.0, 200.0), 0.0);
        assert!(keep_scrolling(10.0, true));
        assert!(!keep_scrolling(0.0, true));
        assert!(!keep_scrolling(10.0, false));
    }

    #[core::prelude::v1::test]
    fn decides_drop_commit_and_settle() {
        assert!(commits_drop(true, None, true));
        assert!(!commits_drop(false, None, true));
        assert!(!commits_drop(true, Some(3), true));
        assert!(!commits_drop(true, None, false));
        assert_eq!(visual_left(10.0, 5.0, 30.0, 3.0), 38.0);
        assert_eq!(settle_offset(38.0, 20.0), 18.0);
        let slots = vec![slot("a", 0.0, 50.0), slot("b", 50.0, 50.0), slot("c", 100.0, 50.0)];
        assert_eq!(style_offset("b", Some("b"), 7.0, 1, 1, 2, 50.0, 0.0, &slots), Some(7.0));
        assert!(style_offset("b", None, 7.0, 1, 1, 2, 50.0, 0.0, &slots).is_none());
        assert_eq!(style_offset("a", Some("b"), 7.0, 0, 1, 2, 50.0, 0.0, &slots), Some(crate::packages::app_client::src::lib::panel_tab_drag::panel_tab_preview_offset(0, 1, 2, 50.0, 0.0)));
        assert!(style_offset("a", Some("b"), 7.0, 9, 1, 2, 50.0, 0.0, &slots).is_none());
    }
}
