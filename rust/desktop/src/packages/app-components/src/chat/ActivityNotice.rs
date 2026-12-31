//! Port of `packages/app-components/src/chat/ActivityNotice.vue` (50 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::format_duration::format_duration_default;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/ActivityNotice.vue";
pub const TS_LINES: usize = 50;

pub const TS_FUNCTIONS: &[&str] = &["updateElapsed", "elapsedLabel"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const TICK_INTERVAL_MS: u64 = 1000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub startedAt: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActivityNoticeState {
    pub mounted_at: f64,
    pub started_at: Option<f64>,
    pub elapsed_ms: f64,
}

impl ActivityNoticeState {
    pub fn new(mounted_at: f64, started_at: Option<f64>) -> Self {
        let mut state = Self { mounted_at, started_at, elapsed_ms: 0.0 };
        state.update_elapsed(mounted_at);
        state
    }

    pub fn set_started_at(&mut self, started_at: Option<f64>, now_ms: f64) {
        self.started_at = started_at;
        self.update_elapsed(now_ms);
    }

    pub fn update_elapsed(&mut self, now_ms: f64) {
        let origin = self.started_at.unwrap_or(self.mounted_at);
        self.elapsed_ms = (now_ms - origin).max(0.0);
    }

    pub fn elapsed_label(&self, locale: &str) -> String {
        if self.elapsed_ms < 1000.0 {
            return String::new();
        }
        format_duration_default(self.elapsed_ms, locale)
    }
}

pub fn activity_notice_el(label: &str, elapsed: &str, th: Theme) -> Div {
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(th.muted)
        .child(label.to_string());
    if !elapsed.is_empty() {
        row = row.child(div().text_size(px(11.)).text_color(th.faint).child(elapsed.to_string()));
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn hides_sub_second_elapsed_and_formats_longer_durations() {
        let mut state = ActivityNoticeState::new(1_000.0, None);
        assert_eq!(state.elapsed_label("en"), "");
        state.update_elapsed(1_999.0);
        assert_eq!(state.elapsed_label("en"), "");
        state.update_elapsed(4_500.0);
        assert!(!state.elapsed_label("en").is_empty());
        state.set_started_at(Some(4_000.0), 4_500.0);
        assert_eq!(state.elapsed_ms, 500.0);
        assert_eq!(state.elapsed_label("en"), "");
    }
}
