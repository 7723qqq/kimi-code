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

/// Stateful drag session mirroring `usePanelTabDrag()`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelTabDragSession {
    pub dragging_id: Option<String>,
    pub pointer_x: f64,
    pub pointer_y: f64,
    pub start_x: f64,
    pub translate_x: f64,
    pub ghost_visible: bool,
    pub frame_scheduled: bool,
    pub last_frame_time: Option<f64>,
}

impl PanelTabDragSession {
    pub fn show_ghost(&mut self) {
        self.ghost_visible = true;
    }

    pub fn hide_ghost(&mut self) {
        self.ghost_visible = false;
    }

    pub fn schedule_frame(&mut self) -> bool {
        if self.frame_scheduled {
            return false;
        }
        self.frame_scheduled = true;
        true
    }

    pub fn begin(&mut self, id: &str, pointer_x: f64, pointer_y: f64) {
        self.dragging_id = Some(id.to_string());
        self.start_x = pointer_x;
        self.pointer_x = pointer_x;
        self.pointer_y = pointer_y;
        self.translate_x = 0.0;
        self.last_frame_time = None;
        self.show_ghost();
    }

    pub fn on_pointer_down(&mut self, id: &str, pointer_x: f64, pointer_y: f64) {
        self.begin(id, pointer_x, pointer_y);
    }

    pub fn cleanup(&mut self) {
        self.dragging_id = None;
        self.translate_x = 0.0;
        self.frame_scheduled = false;
        self.last_frame_time = None;
        self.hide_ghost();
    }

    pub fn style_for(
        &self,
        id: &str,
        index: usize,
        source_index: usize,
        to: usize,
        source_size: f64,
        gap: f64,
        slots: &[PanelTabSlot],
    ) -> Option<f64> {
        style_offset(
            id,
            self.dragging_id.as_deref(),
            self.translate_x,
            index,
            source_index,
            to,
            source_size,
            gap,
            slots,
        )
    }

    pub fn update_preview(
        &mut self,
        container_rect: &BarRect,
        scroll_left: f64,
        grab_offset: f64,
        grab_y: f64,
        pointer_x: f64,
        pointer_y: f64,
        source: &PanelTabSlot,
        first: &PanelTabSlot,
        last: &PanelTabSlot,
        external_index: Option<usize>,
    ) -> bool {
        self.pointer_x = pointer_x;
        self.pointer_y = pointer_y;
        if self.dragging_id.is_none() {
            return false;
        }
        let inside = within_bar(container_rect, pointer_y);
        if !inside || external_index.is_some() {
            self.translate_x = 0.0;
            let _ = grab_y;
            self.show_ghost();
            return false;
        }
        self.hide_ghost();
        let point_x = pointer_x.max(container_rect.left).min(container_rect.right);
        let desired = point_x - container_rect.left + scroll_left - grab_offset - source.start;
        self.translate_x = clamp_translate(desired, source, first, last);
        true
    }

    pub fn update_frame(
        &mut self,
        time: f64,
        scroll_left: f64,
        speed: f64,
        scroll_width: f64,
        client_width: f64,
    ) -> (f64, bool) {
        self.frame_scheduled = false;
        if self.dragging_id.is_none() {
            return (scroll_left, false);
        }
        let elapsed = frame_elapsed(self.last_frame_time, time);
        self.last_frame_time = Some(time);
        let next = next_scroll_left(scroll_left, speed, elapsed, scroll_width, client_width);
        let moved = (next - scroll_left).abs() > f64::EPSILON;
        let cont = keep_scrolling(speed, moved);
        if cont {
            self.schedule_frame();
        } else {
            self.last_frame_time = None;
        }
        (next, cont)
    }

    pub fn end(&mut self, dropped: bool, external_index: Option<usize>, inside: bool) -> bool {
        let commit = commits_drop(dropped, external_index, inside);
        self.cleanup();
        commit
    }

    pub fn cancel(&mut self) {
        self.cleanup();
    }
}

pub fn use_panel_tab_drag() -> PanelTabDragSession {
    PanelTabDragSession::default()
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
