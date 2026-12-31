//! Port of `packages/app-components/src/ErrorBoundary.vue` (78 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/ErrorBoundary.vue";
pub const TS_LINES: usize = 78;

pub const TS_FUNCTIONS: &[&str] = &["captureError", "retry"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErrorBoundaryState {
    pub failed: bool,
}

impl ErrorBoundaryState {
    pub fn capture_error(&mut self) -> bool {
        self.failed = true;
        false
    }

    pub fn retry(&mut self) {
        self.failed = false;
    }
}

pub fn error_boundary_el(failed: bool, fallback_msg: &str, child: AnyElement, th: Theme) -> Div {
    if failed {
        div()
            .rounded(px(8.))
            .border(px(1.))
            .border_color(th.danger_bd)
            .bg(th.danger_soft)
            .p(px(12.))
            .text_size(px(12.))
            .text_color(th.danger)
            .child(fallback_msg.to_string())
    } else {
        div().child(child)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn captures_error_without_propagating_and_resets_on_retry() {
        let mut state = ErrorBoundaryState::default();
        assert!(!state.capture_error());
        assert!(state.failed);
        state.retry();
        assert!(!state.failed);
    }
}
