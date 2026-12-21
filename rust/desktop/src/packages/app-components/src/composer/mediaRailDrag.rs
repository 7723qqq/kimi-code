//! Port of `packages/app-components/src/composer/mediaRailDrag.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-components/src/composer/mediaRailDrag.ts";
pub const TS_LINES: usize = 47;

pub fn clamp_media_drag_translate(
    translate: f64,
    dragged_start: f64,
    dragged_size: f64,
    content_start: f64,
    content_end: f64,
) -> f64 {
    let min = content_start - dragged_start;
    let max = content_end - dragged_start - dragged_size;
    translate.max(min).min(max)
}

pub fn media_pointer_intent(pointer_type: &str, delta_x: f64, delta_y: f64) -> &'static str {
    if (delta_x * delta_x + delta_y * delta_y).sqrt() <= 4.0 {
        return "pending";
    }
    if pointer_type != "touch" {
        return "drag";
    }
    if delta_x.abs() >= delta_y.abs() { "scroll" } else { "cancel" }
}

pub fn media_keyboard_reorder_target(
    index: i64,
    length: i64,
    alt_key: bool,
    key: &str,
    prevent_default: impl FnOnce(),
) -> Option<i64> {
    if !alt_key || (key != "ArrowLeft" && key != "ArrowRight") {
        return None;
    }
    prevent_default();
    let target = if key == "ArrowLeft" { index - 1 } else { index + 1 };
    if target < 0 || target >= length { None } else { Some(target) }
}

#[derive(Clone, Copy, Debug)]
pub struct MediaSlot {
    pub start: f64,
    pub size: f64,
}

pub fn media_drop_indicator_center(target_index: usize, content_start: f64, slots: &[MediaSlot]) -> Option<f64> {
    let after = slots.get(target_index)?;
    if target_index == 0 {
        return Some((content_start + after.start) / 2.0);
    }
    let before = slots.get(target_index - 1)?;
    Some((before.start + before.size + after.start) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn clamps_and_classifies_intent() {
        assert_eq!(clamp_media_drag_translate(50.0, 0.0, 10.0, 0.0, 100.0), 50.0);
        assert_eq!(clamp_media_drag_translate(-20.0, 0.0, 10.0, 0.0, 100.0), 0.0);
        assert_eq!(clamp_media_drag_translate(200.0, 0.0, 10.0, 0.0, 100.0), 90.0);
        assert_eq!(media_pointer_intent("touch", 2.0, 2.0), "pending");
        assert_eq!(media_pointer_intent("mouse", 10.0, 0.0), "drag");
        assert_eq!(media_pointer_intent("touch", 10.0, 2.0), "scroll");
        assert_eq!(media_pointer_intent("touch", 2.0, 10.0), "cancel");
    }

    #[core::prelude::v1::test]
    fn reorder_and_indicator() {
        let prevented = std::cell::Cell::new(false);
        assert_eq!(media_keyboard_reorder_target(1, 3, true, "ArrowRight", || prevented.set(true)), Some(2));
        assert!(prevented.get());
        assert_eq!(media_keyboard_reorder_target(2, 3, true, "ArrowRight", || {}), None);
        assert_eq!(media_keyboard_reorder_target(1, 3, false, "ArrowLeft", || {}), None);
        let slots = [MediaSlot { start: 10.0, size: 20.0 }, MediaSlot { start: 40.0, size: 20.0 }];
        assert_eq!(media_drop_indicator_center(0, 0.0, &slots), Some(5.0));
        assert_eq!(media_drop_indicator_center(1, 0.0, &slots), Some(35.0));
        assert_eq!(media_drop_indicator_center(2, 0.0, &slots), None);
    }
}