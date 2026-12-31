//! Port of `apps/desktop/src/main/browser/browser-main-turn.ts` (24 lines).
//!
//! `BrowserMainTurns` tracks the active main-agent turn and binds tool runs to
//! its lifetime: a run bound to the active turn gets `mainTurnNumber` and an
//! abort signal that also aborts when the turn ends; a run for any other turn
//! (or with no active turn) gets a pre-aborted signal and no turn number.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::sync::Arc;

use crate::apps::desktop::src::backend::browser::host_client::BrowserAbortSignal;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-main-turn.ts";
pub const TS_LINES: usize = 24;

/// `AbortSignal.any([signal, ...])`: aborted once any source aborts.
fn abort_any(signals: &[Arc<BrowserAbortSignal>]) -> Arc<BrowserAbortSignal> {
    let combined = BrowserAbortSignal::new();
    for signal in signals {
        if signal.aborted() {
            combined.abort();
            return combined;
        }
        let target = combined.clone();
        signal.add_abort_listener(Arc::new(move || target.abort()));
    }
    combined
}

/// One `bind()` result: `{ mainTurnNumber?, signal }`.
pub struct BrowserMainTurnBinding {
    pub main_turn_number: Option<u64>,
    pub signal: Arc<BrowserAbortSignal>,
}

/// `BrowserMainTurns`.
pub struct BrowserMainTurns {
    active: Option<(u64, Arc<BrowserAbortSignal>)>,
}

impl Default for BrowserMainTurns {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserMainTurns {
    pub fn new() -> Self {
        Self { active: None }
    }

    pub fn start(&mut self, number: u64) {
        self.finish(None);
        self.active = Some((number, BrowserAbortSignal::new()));
    }

    pub fn finish(&mut self, number: Option<u64>) {
        if let Some(number) = number {
            if self.active.as_ref().map(|(active, _)| *active) != Some(number) {
                return;
            }
        }
        if let Some((_, lifetime)) = self.active.take() {
            lifetime.abort();
        }
    }

    pub fn bind(&mut self, number: u64, signal: &Arc<BrowserAbortSignal>) -> BrowserMainTurnBinding {
        match &self.active {
            Some((active, lifetime)) if *active == number => BrowserMainTurnBinding {
                main_turn_number: Some(number),
                signal: abort_any(&[signal.clone(), lifetime.clone()]),
            },
            _ => {
                let aborted = BrowserAbortSignal::new();
                aborted.abort();
                BrowserMainTurnBinding { main_turn_number: None, signal: aborted }
            }
        }
    }

    pub fn is_active(&self, number: u64) -> bool {
        self.active.as_ref().map(|(active, _)| *active == number).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn binds_the_active_turn_and_aborts_when_it_ends() {
        let mut turns = BrowserMainTurns::new();
        let parent = BrowserAbortSignal::new();
        let before = turns.bind(1, &parent);
        assert_eq!(before.main_turn_number, None);
        assert!(before.signal.aborted());

        turns.start(1);
        let bound = turns.bind(1, &parent);
        assert_eq!(bound.main_turn_number, Some(1));
        assert!(!bound.signal.aborted());

        let wrong_number = turns.bind(2, &parent);
        assert_eq!(wrong_number.main_turn_number, None);
        assert!(wrong_number.signal.aborted());

        parent.abort();
        assert!(bound.signal.aborted());

        let other_parent = BrowserAbortSignal::new();
        let second = turns.bind(1, &other_parent);
        assert!(!second.signal.aborted());
        turns.finish(Some(2));
        assert!(!second.signal.aborted());
        turns.finish(Some(1));
        assert!(second.signal.aborted());
        assert!(!turns.is_active(1));
    }

    #[core::prelude::v1::test]
    fn start_replaces_and_aborts_the_previous_turn() {
        let mut turns = BrowserMainTurns::new();
        turns.start(1);
        let first = turns.bind(1, &BrowserAbortSignal::new());
        assert!(!first.signal.aborted());
        turns.start(2);
        assert!(first.signal.aborted());
        assert!(!turns.is_active(1));
        assert!(turns.is_active(2));
        turns.finish(None);
        assert!(!turns.is_active(2));
    }
}
