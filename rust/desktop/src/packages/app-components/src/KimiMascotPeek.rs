//! Port of `packages/app-components/src/KimiMascotPeek.vue` (87 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/KimiMascotPeek.vue";
pub const TS_LINES: usize = 87;

pub const TS_FUNCTIONS: &[&str] = &["blinkOnce", "playEntrance"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const BLINK_DURATION_MS: u64 = 300;
pub const ENTRANCE_DURATION_MS: u64 = 700;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MascotPeekState {
    pub blinking: bool,
    pub entering: bool,
}

impl MascotPeekState {
    pub fn blink_once(&mut self) {
        self.blinking = true;
    }

    pub fn end_blink(&mut self) {
        self.blinking = false;
    }

    pub fn play_entrance(&mut self) {
        self.entering = true;
    }

    pub fn end_entrance(&mut self) {
        self.entering = false;
    }
}

pub fn kimi_mascot_peek_el(blinking: bool, th: Theme) -> Div {
    div()
        .w(px(28.))
        .h(px(20.))
        .rounded_t(px(10.))
        .bg(th.accent_soft)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.))
        .text_color(th.accent)
        .child(if blinking { "– –" } else { "• •" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_blink_and_entrance_animation_flags() {
        let mut s = MascotPeekState::default();
        s.blink_once();
        assert!(s.blinking);
        s.end_blink();
        assert!(!s.blinking);
        s.play_entrance();
        assert!(s.entering);
        s.end_entrance();
        assert!(!s.entering);
    }
}
