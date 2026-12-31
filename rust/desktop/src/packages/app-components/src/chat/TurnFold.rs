//! Port of `packages/app-components/src/chat/TurnFold.vue` (437 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::historyState::HistoryStateStore;
use crate::packages::app_components::src::chat::useAnimatedFoldBody::AnimatedFoldBody;
use crate::packages::app_components::src::chatTurnRendering::{
    render_block_key, turn_work_ms, AssistantRenderBlock, TurnWorkInput, TurnWorkState,
};
use crate::packages::app_core::src::lib::format_duration::format_duration_default;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/TurnFold.vue";
pub const TS_LINES: usize = 437;

pub const TS_FUNCTIONS: &[&str] = &[
    "phase",
    "startMs",
    "spanMs",
    "toggle",
    "label",
    "isBlockStreaming",
    "isRunStreaming",
    "isRunLive",
    "visibleItems",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const OPEN_KEY: &str = "turn-fold";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub mobile: bool,
    pub streamingTailIndex: Value,
    pub activityRunTailIndex: Value,
    pub live: bool,
    pub parked: bool,
    pub seedMs: f64,
    pub createdMs: f64,
    pub endedMs: f64,
    pub durationMs: f64,
    pub resolveFilePath: Value,
    pub resolveImage: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnFoldPhase {
    Live,
    Parked,
    Settled,
}

pub fn turn_fold_el(label: &str, open: bool, th: Theme, body: Option<AnyElement>) -> Div {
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
    if open {
        if let Some(b) = body {
            root = root.child(div().pl(px(12.)).child(b));
        }
    }
    root
}

pub fn phase(live: bool, parked: bool) -> TurnFoldPhase {
    if !live {
        TurnFoldPhase::Settled
    } else if parked {
        TurnFoldPhase::Parked
    } else {
        TurnFoldPhase::Live
    }
}

pub fn start_ms(seed_ms: Option<f64>, created_ms: Option<f64>) -> Option<f64> {
    match (seed_ms, created_ms) {
        (None, c) => c,
        (s, None) => s,
        (Some(s), Some(c)) => Some(s.min(c)),
    }
}

pub fn visible_items(items: &[AssistantRenderBlock]) -> Vec<AssistantRenderBlock> {
    items
        .iter()
        .filter(|block| {
            let kind = block.get("kind").and_then(Value::as_str).unwrap_or("");
            if kind != "text" {
                return true;
            }
            block
                .get("text")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.is_empty())
        })
        .cloned()
        .collect()
}

pub fn item_key(block: &AssistantRenderBlock, index: usize) -> String {
    render_block_key(block, index)
}

pub fn is_block_streaming(block_source_index: i64, streaming_tail_index: Option<i64>) -> bool {
    Some(block_source_index) == streaming_tail_index
}

pub fn is_run_streaming(run_last_source_index: Option<i64>, streaming_tail_index: Option<i64>) -> bool {
    run_last_source_index.is_some() && run_last_source_index == streaming_tail_index
}

pub fn is_run_live(run_last_source_index: Option<i64>, activity_run_tail_index: Option<i64>) -> bool {
    run_last_source_index.is_some() && run_last_source_index == activity_run_tail_index
}

pub struct TurnFoldState {
    pub open: bool,
    pub phase: TurnFoldPhase,
    pub now_ms: f64,
    pub fold_body: AnimatedFoldBody,
}

impl TurnFoldState {
    pub fn new(
        live: bool,
        parked: bool,
        now_ms: f64,
        history_state: Option<&dyn HistoryStateStore>,
    ) -> Self {
        let p = phase(live, parked);
        let open = history_state
            .filter(|s| s.has(OPEN_KEY))
            .and_then(|s| s.get(OPEN_KEY).as_bool())
            .unwrap_or(false);
        let effective = live || open;
        Self {
            open,
            phase: p,
            now_ms,
            fold_body: AnimatedFoldBody::new(effective),
        }
    }

    pub fn effective_open(&self) -> bool {
        self.phase != TurnFoldPhase::Settled || self.open
    }

    pub fn set_phase(
        &mut self,
        live: bool,
        parked: bool,
        now_ms: f64,
        history_state: Option<&mut dyn HistoryStateStore>,
    ) {
        let prev = self.phase;
        let next = phase(live, parked);
        self.phase = next;
        if next != TurnFoldPhase::Settled {
            self.now_ms = now_ms;
        }
        if prev != TurnFoldPhase::Settled && next == TurnFoldPhase::Settled {
            self.open = false;
            if let Some(store) = history_state {
                store.set(OPEN_KEY, &Value::Bool(false));
            }
        }
        self.fold_body.set_effective_open(self.effective_open());
    }

    pub fn toggle(&mut self, history_state: Option<&mut dyn HistoryStateStore>) {
        self.open = !self.open;
        if let Some(store) = history_state {
            store.set(OPEN_KEY, &Value::Bool(self.open));
        }
        self.fold_body.set_effective_open(self.effective_open());
    }

    pub fn span_ms(
        &self,
        seed_ms: Option<f64>,
        created_ms: Option<f64>,
        ended_ms: Option<f64>,
        duration_ms: Option<f64>,
    ) -> Option<f64> {
        turn_work_ms(&TurnWorkInput {
            start_ms: start_ms(seed_ms, created_ms),
            ended_ms,
            duration_ms,
            state: if self.phase == TurnFoldPhase::Settled {
                TurnWorkState::Settled
            } else {
                TurnWorkState::Live { now_ms: self.now_ms }
            },
        })
    }

    pub fn label(
        &self,
        locale: &str,
        seed_ms: Option<f64>,
        created_ms: Option<f64>,
        ended_ms: Option<f64>,
        duration_ms: Option<f64>,
    ) -> String {
        let duration = self
            .span_ms(seed_ms, created_ms, ended_ms, duration_ms)
            .map(|ms| format_duration_default(ms, locale))
            .unwrap_or_default();
        if duration.is_empty() {
            tr_en("conversation.fold.workedUnknown")
        } else {
            tr_en("conversation.fold.worked").replace("{duration}", &duration)
        }
    }
}

fn stop_tick(tick: &mut Option<u64>) {
    *tick = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn filters_empty_text_tracks_phase_and_computes_label() {
        let items = vec![
            json!({"kind": "text", "text": "", "sourceIndex": 0}),
            json!({"kind": "text", "text": "hello", "sourceIndex": 1}),
            json!({"kind": "thinking", "thinking": "hmm", "sourceIndex": 2}),
        ];
        assert_eq!(visible_items(&items).len(), 2);
        assert_eq!(start_ms(Some(200.0), Some(100.0)), Some(100.0));
        assert_eq!(phase(true, true), TurnFoldPhase::Parked);

        let mut state = TurnFoldState::new(true, false, 5_000.0, None);
        assert!(state.effective_open());
        assert_eq!(state.span_ms(Some(1_000.0), None, None, None), Some(4_000.0));
        state.toggle(None);
        assert!(state.open);
        state.set_phase(false, false, 6_000.0, None);
        assert!(!state.open);
        assert!(!state.label("en", Some(1_000.0), None, Some(6_000.0), None).is_empty());
        assert!(is_run_live(Some(2), Some(2)));
        assert!(!is_run_streaming(Some(2), Some(1)));
    }
}
