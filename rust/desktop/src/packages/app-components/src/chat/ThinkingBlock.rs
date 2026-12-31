//! Port of `packages/app-components/src/chat/ThinkingBlock.vue` (231 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::historyState::{
    HistoryStateSlot, HistoryStateStore,
};
use crate::packages::app_core::src::lib::format_duration::format_duration_default;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/ThinkingBlock.vue";
pub const TS_LINES: usize = 231;

pub const TS_FUNCTIONS: &[&str] = &["elapsedLabel", "markdownStateKey", "onHeadClick"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const HISTORY_OPEN_KEY: &str = "thinking:open";
pub const TICK_INTERVAL_MS: u64 = 1000;

pub fn thinking_block_el(label: &str, text: &str, open: bool, th: Theme) -> Div {
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(th.faint)
                .child(if open { "▾" } else { "▸" })
                .child(label.to_string()),
        );
    if open && !text.is_empty() {
        root = root.child(
            div()
                .pl(px(12.))
                .border_l(px(2.))
                .border_color(th.line)
                .text_size(px(12.))
                .text_color(th.muted)
                .child(text.to_string()),
        );
    }
    root
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub text: String,
    pub mobile: bool,
    pub streaming: bool,
    pub startedAt: String,
    pub durationMs: f64,
    pub instantReveal: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThinkingBlockState {
    pub open: bool,
    pub instant: bool,
    pub streaming: bool,
    pub started_at: Option<String>,
    pub duration_ms: Option<f64>,
    pub instant_reveal: bool,
    pub now_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadClickOutcome {
    pub open: bool,
    pub instant: bool,
    pub should_pin_scroll: bool,
    pub track_element: &'static str,
}

impl ThinkingBlockState {
    pub fn new(
        streaming: bool,
        started_at: Option<String>,
        duration_ms: Option<f64>,
        instant_reveal: bool,
        now_ms: f64,
        history_state: Option<&dyn HistoryStateStore>,
    ) -> Self {
        let open = history_state
            .map(|store| {
                HistoryStateSlot::new(HISTORY_OPEN_KEY, Value::Bool(false), store)
                    .value()
                    .as_bool()
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        Self {
            open,
            instant: false,
            streaming,
            started_at,
            duration_ms,
            instant_reveal,
            now_ms,
        }
    }

    pub fn set_streaming(&mut self, now: bool, history_state: Option<&mut dyn HistoryStateStore>) {
        let prev = self.streaming;
        self.streaming = now;
        if prev && !now {
            self.open = false;
            if let Some(store) = history_state {
                store.set(HISTORY_OPEN_KEY, &Value::Bool(false));
            }
        }
    }

    pub fn should_tick(&self) -> bool {
        self.streaming && self.started_at.as_deref().is_some_and(|s| !s.is_empty())
    }

    pub fn tick(&mut self, now_ms: f64) {
        self.now_ms = now_ms;
    }

    pub fn elapsed_label(&self, locale: &str) -> String {
        if self.streaming {
            if let Some(ref started_at) = self.started_at {
                if let Some(start_ms) =
                    crate::packages::app_components::src::chatTurnRendering::iso_ms(Some(
                        started_at.as_str(),
                    ))
                {
                    if start_ms.is_finite() {
                        return format_duration_default(self.now_ms - start_ms, locale);
                    }
                }
                return String::new();
            }
        }
        if let Some(duration_ms) = self.duration_ms {
            let span = format_duration_default(duration_ms, locale);
            return if span.is_empty() {
                String::new()
            } else {
                format!("· {span}")
            };
        }
        String::new()
    }

    pub fn title(&self) -> String {
        if self.streaming {
            tr_en("thinking.streaming")
        } else {
            tr_en("thinking.panelTitle")
        }
    }

    pub fn markdown_state_key(&self) -> String {
        match self.started_at.as_deref().filter(|s| !s.is_empty()) {
            Some(ts) => format!("thinking:{ts}"),
            None => "thinking:replay".to_string(),
        }
    }

    pub fn on_head_click(
        &mut self,
        body_scroll_height: f64,
        window_inner_height: f64,
        history_state: Option<&mut dyn HistoryStateStore>,
    ) -> HeadClickOutcome {
        if !self.open {
            let tall = body_scroll_height > window_inner_height;
            self.instant = self.instant_reveal || (self.streaming && tall);
        }
        self.open = !self.open;
        if let Some(store) = history_state {
            store.set(HISTORY_OPEN_KEY, &Value::Bool(self.open));
        }
        HeadClickOutcome {
            open: self.open,
            instant: self.instant,
            should_pin_scroll: !self.streaming,
            track_element: "thinking_block",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct MemStore(HashMap<String, Value>);

    impl HistoryStateStore for MemStore {
        fn has(&self, key: &str) -> bool {
            self.0.contains_key(key)
        }
        fn get(&self, key: &str) -> Value {
            self.0.get(key).cloned().unwrap_or(Value::Null)
        }
        fn set(&mut self, key: &str, next: &Value) {
            self.0.insert(key.to_string(), next.clone());
        }
    }

    #[core::prelude::v1::test]
    fn tracks_open_state_instant_reveal_and_streaming_close() {
        let mut store = MemStore::default();
        let mut state = ThinkingBlockState::new(
            true,
            Some("2026-01-01T00:00:00.000Z".into()),
            None,
            false,
            1_767_225_605_000.0,
            Some(&store),
        );
        assert!(state.should_tick());
        assert_eq!(state.markdown_state_key(), "thinking:2026-01-01T00:00:00.000Z");
        assert!(!state.elapsed_label("en").is_empty());

        let click = state.on_head_click(1200.0, 800.0, Some(&mut store));
        assert!(click.open);
        assert!(click.instant);
        assert!(!click.should_pin_scroll);
        assert_eq!(store.get(HISTORY_OPEN_KEY), Value::Bool(true));

        state.set_streaming(false, Some(&mut store));
        assert!(!state.open);
        assert_eq!(store.get(HISTORY_OPEN_KEY), Value::Bool(false));
        assert_eq!(state.title(), tr_en("thinking.panelTitle"));
    }

    #[core::prelude::v1::test]
    fn formats_settled_duration_with_dot_prefix() {
        let state = ThinkingBlockState::new(false, None, Some(4000.0), false, 0.0, None);
        assert!(!state.should_tick());
        assert_eq!(state.markdown_state_key(), "thinking:replay");
        assert!(state.elapsed_label("en").starts_with("· "));
    }
}
