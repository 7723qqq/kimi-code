//! Port of `packages/app-components/src/ResizeHandle.vue` (95 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::renderer::lib::resizeSteps::resize_handle_step;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/ResizeHandle.vue";
pub const TS_LINES: usize = 95;

pub const TS_FUNCTIONS: &[&str] = &["nextWidthForKey"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn next_width_for_key(
    current: f64,
    min: f64,
    max: f64,
    reverse: bool,
    key: &str,
    shift_key: bool,
) -> Option<f64> {
    let dir = match key {
        "ArrowRight" => 1.0,
        "ArrowLeft" => -1.0,
        _ => return None,
    };
    let sign = if reverse { -dir } else { dir };
    let step = resize_handle_step(shift_key, None, None);
    Some((current + sign * step).clamp(min, max))
}

pub fn resize_handle_el(dragging: bool, th: Theme) -> Div {
    div()
        .w(px(4.))
        .h_full()
        .flex_none()
        .bg(if dragging { th.accent } else { th.line })
}


use crate::packages::app_client::src::composables::useResizable::{
    ResizablePointerEvent, UseResizable,
};

#[derive(Clone, Debug, PartialEq)]
pub enum ResizeHandleEvent {
    UpdateWidth(f64),
    UpdateDragging(bool),
}

pub struct ResizeHandleState {
    pub resizable: UseResizable,
    pub min: f64,
    pub max: f64,
    pub reverse: bool,
    pub events: Vec<ResizeHandleEvent>,
    pub last_width: f64,
    pub last_dragging: bool,
}

impl ResizeHandleState {
    pub fn new(resizable: UseResizable, min: f64, max: f64, reverse: bool) -> Self {
        let width = resizable.width();
        let dragging = resizable.dragging();
        Self {
            resizable,
            min,
            max,
            reverse,
            events: vec![ResizeHandleEvent::UpdateWidth(width)],
            last_width: width,
            last_dragging: dragging,
        }
    }

    pub fn width(&self) -> f64 {
        self.resizable.width()
    }

    pub fn dragging(&self) -> bool {
        self.resizable.dragging()
    }

    pub fn cursor(&self) -> String {
        self.resizable.cursor()
    }

    pub fn sync(&mut self) -> bool {
        let width = self.resizable.width();
        let dragging = self.resizable.dragging();
        let mut changed = false;
        if width != self.last_width {
            self.last_width = width;
            self.events.push(ResizeHandleEvent::UpdateWidth(width));
            changed = true;
        }
        if dragging != self.last_dragging {
            self.last_dragging = dragging;
            self.events.push(ResizeHandleEvent::UpdateDragging(dragging));
            changed = true;
        }
        changed
    }

    pub fn set_width(&mut self, width: f64) {
        self.resizable.set_width(width);
        self.sync();
    }

    pub fn on_pointer_down(&mut self, event: &mut ResizablePointerEvent) {
        self.resizable.on_pointer_down(event);
        self.sync();
    }

    pub fn on_pointer_up(&mut self) {
        self.resizable.on_pointer_up();
        self.sync();
    }

    pub fn on_keydown(&mut self, key: &str, shift_key: bool) -> Option<f64> {
        let next = next_width_for_key(
            self.width(),
            self.min,
            self.max,
            self.reverse,
            key,
            shift_key,
        )?;
        self.set_width(next);
        Some(self.width())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn steps_width_respecting_reverse_and_shift_key() {
        assert_eq!(next_width_for_key(200.0, 100.0, 400.0, false, "ArrowRight", false), Some(216.0));
        assert_eq!(next_width_for_key(200.0, 100.0, 400.0, true, "ArrowRight", false), Some(184.0));
        assert_eq!(next_width_for_key(200.0, 100.0, 400.0, false, "ArrowLeft", true), Some(152.0));
        assert_eq!(next_width_for_key(200.0, 100.0, 400.0, false, "ArrowUp", false), None);
    }
}
