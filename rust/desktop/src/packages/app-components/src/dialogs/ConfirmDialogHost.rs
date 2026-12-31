//! Port of `packages/app-components/src/dialogs/ConfirmDialogHost.vue` (32 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::useConfirmDialog::{
    BeginActionOutcome, ConfirmDialogState as ConfirmQueueState,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/ConfirmDialogHost.vue";
pub const TS_LINES: usize = 32;

pub const TS_FUNCTIONS: &[&str] = &["isVisible", "onConfirm"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn is_visible(has_current: bool) -> bool {
    has_current
}

pub fn confirm_dialog_host_el(content: Option<AnyElement>, th: Theme) -> Div {
    let _ = th;
    let mut host = div();
    if let Some(c) = content {
        host = host.child(c);
    }
    host
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfirmDialogHostState {
    pub queue: ConfirmQueueState,
    pub last_action_seq: Option<u64>,
    pub last_error: Option<String>,
}

impl ConfirmDialogHostState {
    pub fn new(queue: ConfirmQueueState) -> Self {
        Self { queue, last_action_seq: None, last_error: None }
    }

    pub fn visible(&self) -> bool {
        is_visible(self.queue.current().is_some())
    }

    pub fn busy(&self) -> bool {
        self.queue.busy()
    }

    pub fn on_confirm(&mut self, run_action: &mut dyn FnMut(u64) -> Result<(), String>) -> bool {
        match self.queue.begin_action() {
            BeginActionOutcome::NoRequest | BeginActionOutcome::Busy => false,
            BeginActionOutcome::NoAction(_) => true,
            BeginActionOutcome::RunAction { seq } => {
                self.last_action_seq = Some(seq);
                match run_action(seq) {
                    Ok(()) => {
                        self.queue.complete_action_success();
                        self.last_error = None;
                        true
                    }
                    Err(error) => {
                        self.queue.complete_action_error();
                        self.last_error = Some(error);
                        false
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::composables::useConfirmDialog::{
        ConfirmOptions, OpenConfirmOutcome,
    };

    #[core::prelude::v1::test]
    fn mounts_confirm_dialog_only_when_queued_request_exists() {
        assert!(is_visible(true));
        assert!(!is_visible(false));
        let mut state = ConfirmDialogHostState::default();
        assert!(!state.visible());
        let opened = state.queue.open(
            ConfirmOptions { title: "Delete".into(), has_action: true, ..Default::default() },
            None,
        );
        assert!(matches!(opened, OpenConfirmOutcome::Opened { seq: 1, .. }));
        assert!(state.visible());
        let mut calls = Vec::new();
        let mut run = |seq: u64| {
            calls.push(seq);
            Ok(())
        };
        assert!(state.on_confirm(&mut run));
        assert!(!state.visible());
        assert!(!state.busy());
        assert!(!state.on_confirm(&mut run));
        drop(run);
        assert_eq!(calls, vec![1]);

        state.queue.open(
            ConfirmOptions { title: "Again".into(), has_action: true, ..Default::default() },
            None,
        );
        let mut fail = |_seq: u64| Err("boom".to_string());
        assert!(!state.on_confirm(&mut fail));
        assert_eq!(state.last_error.as_deref(), Some("boom"));
        assert!(!state.visible());
    }
}
