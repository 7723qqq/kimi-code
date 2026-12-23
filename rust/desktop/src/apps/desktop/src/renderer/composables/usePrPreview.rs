//! Port of `apps/desktop/src/renderer/composables/usePrPreview.ts`.
//!
//! The TS controller wraps Vue refs around the PR-preview bridge. Rust keeps
//! the controller state machine over an injectable bridge.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::pr_preview::{
    PrPreviewRollbackReason,
    PrPreviewActiveInfo, PrPreviewExitResult, PrPreviewExitStatus, PrPreviewProgress,
    PrPreviewRollbackNotice, PrPreviewStartFailureCode, PrPreviewStartResult, PrPreviewState,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/usePrPreview.ts";
pub const TS_LINES: usize = 218;

pub const TS_FUNCTIONS: &[&str] = &["createPrPreviewController", "usePrPreview"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PrPreviewController", "interface"),
    ("createPrPreviewController", "function"),
    ("usePrPreview", "function"),
];

pub trait PrPreviewBridge {
    fn get_pr_preview_state(&mut self) -> Result<PrPreviewState, String>;
    fn start_pr_preview(&mut self, input: &str) -> Result<PrPreviewStartResult, String>;
    fn cancel_pr_preview_download(&mut self) -> Result<(), String>;
    fn exit_pr_preview(&mut self) -> Result<PrPreviewExitResult, String>;
    fn dismiss_pr_preview_rollback(&mut self) -> Result<(), String>;
    fn on_pr_preview_progress(&mut self, callback: Box<dyn Fn(PrPreviewProgress)>);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrPreviewController {
    pub available: bool,
    pub hostVersion: String,
    pub active: Option<PrPreviewActiveInfo>,
    pub lastRollback: Option<PrPreviewRollbackNotice>,
    pub busy: bool,
    pub progress: Option<PrPreviewProgress>,
    pub modalOpen: bool,
    pub requestedPrInput: Option<String>,
    progress_subscribed: bool,
}

impl PrPreviewController {
    pub fn new() -> Self {
        Self::default()
    }

    /// TS `hasBridge`: the three mandatory bridge methods.
    pub fn has_bridge(has: impl Fn(&str) -> bool) -> bool {
        has("getPrPreviewState") && has("startPrPreview") && has("exitPrPreview")
    }

    pub fn subscribe_progress(&mut self, bridge: Option<&mut dyn PrPreviewBridge>) -> bool {
        let Some(bridge) = bridge else {
            return false;
        };
        bridge.on_pr_preview_progress(Box::new(|_| {}));
        self.progress_subscribed = true;
        true
    }

    pub fn refresh_state(&mut self, bridge: Option<&mut dyn PrPreviewBridge>) {
        let Some(bridge) = bridge else {
            return;
        };
        if let Ok(state) = bridge.get_pr_preview_state() {
            self.available = state.available;
            self.hostVersion = state.host_version;
            self.active = state.active;
            self.lastRollback = state.last_rollback;
        }
    }

    pub fn open_modal(&mut self, prefill: Option<&str>) {
        if let Some(prefill) = prefill {
            self.requestedPrInput = Some(prefill.to_string());
        }
        self.modalOpen = true;
    }

    pub fn clear_requested_pr_input(&mut self) {
        self.requestedPrInput = None;
    }

    pub fn start(&mut self, bridge: Option<&mut dyn PrPreviewBridge>, input: &str) -> PrPreviewStartResult {
        let Some(bridge) = bridge else {
            return PrPreviewStartResult::Unavailable;
        };
        self.busy = true;
        self.progress = None;
        let result = match bridge.start_pr_preview(input) {
            Ok(result) => result,
            Err(message) => PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::NetworkError,
                message,
                detail: None,
            },
        };
        self.refresh_state(Some(bridge));
        self.busy = false;
        self.progress = None;
        result
    }

    pub fn cancel(&mut self, bridge: Option<&mut dyn PrPreviewBridge>) {
        if let Some(bridge) = bridge {
            let _ = bridge.cancel_pr_preview_download();
        }
    }

    pub fn exit(&mut self, bridge: Option<&mut dyn PrPreviewBridge>) -> PrPreviewExitResult {
        let Some(bridge) = bridge else {
            return PrPreviewExitResult { status: PrPreviewExitStatus::Unavailable, error: None };
        };
        match bridge.exit_pr_preview() {
            Ok(result) => result,
            Err(error) => PrPreviewExitResult { status: PrPreviewExitStatus::Error, error: Some(error) },
        }
    }

    pub fn dismiss_rollback(&mut self, bridge: Option<&mut dyn PrPreviewBridge>) {
        self.lastRollback = None;
        if let Some(bridge) = bridge {
            let _ = bridge.dismiss_pr_preview_rollback();
        }
    }

    pub fn dispose(&mut self) {
        self.progress_subscribed = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bridge {
        state: Result<PrPreviewState, String>,
        started: Vec<String>,
        start_result: Result<PrPreviewStartResult, String>,
        exited: Result<PrPreviewExitResult, String>,
        cancelled: usize,
        dismissed: usize,
    }

    impl Default for Bridge {
        fn default() -> Self {
            Self {
                state: Ok(PrPreviewState { available: false, host_version: String::new(), active: None, last_rollback: None }),
                started: Vec::new(),
                start_result: Ok(PrPreviewStartResult::Unavailable),
                exited: Ok(PrPreviewExitResult { status: PrPreviewExitStatus::Unavailable, error: None }),
                cancelled: 0,
                dismissed: 0,
            }
        }
    }

    impl PrPreviewBridge for Bridge {
        fn get_pr_preview_state(&mut self) -> Result<PrPreviewState, String> {
            self.state.clone()
        }
        fn start_pr_preview(&mut self, input: &str) -> Result<PrPreviewStartResult, String> {
            self.started.push(input.to_string());
            self.start_result.clone()
        }
        fn cancel_pr_preview_download(&mut self) -> Result<(), String> {
            self.cancelled += 1;
            Ok(())
        }
        fn exit_pr_preview(&mut self) -> Result<PrPreviewExitResult, String> {
            self.exited.clone()
        }
        fn dismiss_pr_preview_rollback(&mut self) -> Result<(), String> {
            self.dismissed += 1;
            Ok(())
        }
        fn on_pr_preview_progress(&mut self, _: Box<dyn Fn(PrPreviewProgress)>) {}
    }

    #[core::prelude::v1::test]
    fn refreshes_state_and_opens_modal_with_prefill() {
        let mut controller = PrPreviewController::new();
        let mut bridge = Bridge {
            state: Ok(PrPreviewState {
                available: true,
                host_version: "2.0.0".to_string(),
                active: Some(PrPreviewActiveInfo {
                    pr: 1,
                    commit_sha: "abc".to_string(),
                    short_sha: "abc".to_string(),
                    branch: "main".to_string(),
                    title: None,
                    author: None,
                    built_at: String::new(),
                    activated_at: String::new(),
                    native_included: false,
                    native_fallback: false,
                }),
                last_rollback: Some(PrPreviewRollbackNotice {
                    pr: 1,
                    commit_sha: "abc".to_string(),
                    short_sha: "abc".to_string(),
                    branch: "main".to_string(),
                    title: None,
                    reason: PrPreviewRollbackReason::CrashLoop,
                    detail: None,
                    rolled_back_at: String::new(),
                }),
            }),
            ..Default::default()
        };
        controller.refresh_state(Some(&mut bridge));
        assert!(controller.available);
        assert_eq!(controller.hostVersion, "2.0.0");
        assert!(controller.active.is_some());
        controller.open_modal(None);
        assert!(controller.modalOpen);
        assert_eq!(controller.requestedPrInput, None);
        controller.open_modal(Some("https://github.com/o/r/pull/1"));
        assert_eq!(controller.requestedPrInput.as_deref(), Some("https://github.com/o/r/pull/1"));
        controller.clear_requested_pr_input();
        assert_eq!(controller.requestedPrInput, None);
    }

    #[core::prelude::v1::test]
    fn start_wraps_errors_and_toggles_busy() {
        let mut controller = PrPreviewController::new();
        let mut bridge = Bridge {
            start_result: Err("boom".to_string()),
            ..Default::default()
        };
        let result = controller.start(Some(&mut bridge), "https://github.com/o/r/pull/2");
        assert_eq!(
            result,
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::NetworkError,
                message: "boom".to_string(),
                detail: None,
            }
        );
        assert!(!controller.busy);
        assert_eq!(bridge.started, vec!["https://github.com/o/r/pull/2".to_string()]);
        let mut none = PrPreviewController::new();
        assert_eq!(none.start(None, "x"), PrPreviewStartResult::Unavailable);
    }

    #[core::prelude::v1::test]
    fn cancel_exit_and_dismiss_forward_to_the_bridge() {
        let mut controller = PrPreviewController::new();
        let mut bridge = Bridge {
            exited: Ok(PrPreviewExitResult { status: PrPreviewExitStatus::Relaunching, error: None }),
            ..Default::default()
        };
        controller.cancel(Some(&mut bridge));
        assert_eq!(bridge.cancelled, 1);
        let exited = controller.exit(Some(&mut bridge));
        assert_eq!(exited.status, PrPreviewExitStatus::Relaunching);
        bridge.exited = Err("nope".to_string());
        assert_eq!(
            controller.exit(Some(&mut bridge)),
            PrPreviewExitResult { status: PrPreviewExitStatus::Error, error: Some("nope".to_string()) }
        );
        controller.lastRollback = Some(PrPreviewRollbackNotice {
            pr: 2,
            commit_sha: String::new(),
            short_sha: String::new(),
            branch: String::new(),
            title: None,
            reason: PrPreviewRollbackReason::BootError,
            detail: None,
            rolled_back_at: String::new(),
        });
        controller.dismiss_rollback(Some(&mut bridge));
        assert_eq!(controller.lastRollback, None);
        assert_eq!(bridge.dismissed, 1);
        assert_eq!(controller.exit(None).status, PrPreviewExitStatus::Unavailable);
    }

    #[core::prelude::v1::test]
    fn checks_bridge_capability_and_subscription() {
        let required = |method: &str| matches!(method, "getPrPreviewState" | "startPrPreview" | "exitPrPreview");
        assert!(PrPreviewController::has_bridge(required));
        assert!(!PrPreviewController::has_bridge(|method| method == "getPrPreviewState"));
        let mut controller = PrPreviewController::new();
        let mut bridge = Bridge::default();
        assert!(controller.subscribe_progress(Some(&mut bridge)));
        controller.dispose();
        assert!(!controller.subscribe_progress(None));
    }
}
