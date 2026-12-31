//! Port of `apps/desktop/src/renderer/components/browser-overlay/AnnotationScroll.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser-overlay/AnnotationScroll.vue";
pub const TS_LINES: usize = 35;

pub const TS_FUNCTIONS: &[&str] = &["update"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnnotationScrollState {
    pub above: bool,
    pub below: bool,
}

impl AnnotationScrollState {
    pub fn update(&mut self, scroll_top: f64, scroll_height: f64, client_height: f64) {
        self.above = scroll_top > 1.0;
        self.below = scroll_height - client_height - scroll_top > 1.0;
    }

    pub fn classes(&self) -> &'static str {
        match (self.above, self.below) {
            (true, true) => "annotation-scroll above below",
            (true, false) => "annotation-scroll above",
            (false, true) => "annotation-scroll below",
            (false, false) => "annotation-scroll",
        }
    }
}

pub fn annotation_scroll_el(
    state: &AnnotationScrollState,
    content: impl IntoElement,
) -> AnyElement {
    div()
        .id("annotation-scroll")
        .flex()
        .flex_col()
        .min_h_0()
        .overflow_y_scroll()
        .child(content)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_overflow_above_and_below() {
        let mut state = AnnotationScrollState::default();
        state.update(0.0, 100.0, 100.0);
        assert!(!state.above && !state.below);
        state.update(10.0, 300.0, 100.0);
        assert!(state.above && state.below);
        assert_eq!(state.classes(), "annotation-scroll above below");
        state.update(200.0, 300.0, 100.0);
        assert!(state.above && !state.below);
        state.update(0.5, 300.0, 100.0);
        assert!(!state.above && state.below);
    }
}
