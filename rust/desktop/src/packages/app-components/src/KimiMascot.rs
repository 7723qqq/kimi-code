//! Port of `packages/app-components/src/KimiMascot.vue` (179 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/KimiMascot.vue";
pub const TS_LINES: usize = 179;

pub const TS_FUNCTIONS: &[&str] = &["themeInputValue"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const THEME_INPUT: &str = "light/dark";
pub const CLICK_TRIGGER: &str = "click_avator";
pub const HOVER_INPUT: &str = "hoverspace";

pub fn theme_input_value(is_dark: bool) -> i32 {
    i32::from(is_dark)
}

pub fn kimi_mascot_el(size: f32, th: Theme) -> Div {
    div()
        .w(px(size))
        .h(px(size))
        .rounded_full()
        .bg(th.accent_soft)
        .flex()
        .items_center()
        .justify_center()
        .text_color(th.accent)
        .child("K")
}


use crate::packages::app_core::src::lib::rive_inputs::{
    fire_trigger, set_input_value, RiveInputValue, RiveLike,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KimiMascotState {
    pub ready: bool,
    pub reduced_motion: bool,
    pub is_dark: bool,
    pub device_pixel_ratio: f64,
    pub rive: Option<RiveLike>,
    pub bound_playback: bool,
    pub unmounted: bool,
}

impl KimiMascotState {
    pub fn on_mounted(
        &mut self,
        reduced_motion: bool,
        canvas_present: bool,
        rive: Option<RiveLike>,
    ) -> bool {
        self.reduced_motion = reduced_motion;
        if reduced_motion || !canvas_present {
            return false;
        }
        let Some(rive) = rive else {
            return false;
        };
        self.rive = Some(rive);
        self.apply_theme();
        self.bound_playback = true;
        self.ready = true;
        true
    }

    pub fn apply_theme(&mut self) -> bool {
        let is_dark = self.is_dark;
        match self.rive.as_mut() {
            Some(rive) => set_input_value(
                rive,
                THEME_INPUT,
                RiveInputValue::Number(theme_input_value(is_dark) as f64),
            ),
            None => false,
        }
    }

    pub fn on_resize(&mut self, device_pixel_ratio: f64) {
        self.device_pixel_ratio = device_pixel_ratio;
    }

    pub fn on_hover(&mut self, hovering: bool) -> bool {
        match self.rive.as_mut() {
            Some(rive) => set_input_value(rive, HOVER_INPUT, RiveInputValue::Bool(hovering)),
            None => false,
        }
    }

    pub fn on_click(&mut self) -> bool {
        match self.rive.as_mut() {
            Some(rive) => fire_trigger(rive, CLICK_TRIGGER),
            None => false,
        }
    }

    pub fn on_before_unmount(&mut self) {
        self.bound_playback = false;
        self.ready = false;
        self.rive = None;
        self.unmounted = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn encodes_theme_input_value_for_rive() {
        assert_eq!(theme_input_value(true), 1);
        assert_eq!(theme_input_value(false), 0);
    }
}
