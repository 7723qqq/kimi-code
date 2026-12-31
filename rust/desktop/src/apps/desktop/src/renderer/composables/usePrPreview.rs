//! Port of `apps/desktop/src/renderer/composables/usePrPreview.ts`.
//!
//! The TS controller wraps Vue refs around the PR-preview bridge. Rust keeps
//! the controller state machine over an injectable bridge.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::pr_preview::{
    PrPreviewActiveInfo, PrPreviewExitResult, PrPreviewExitStatus, PrPreviewProgress,
    PrPreviewRollbackNotice, PrPreviewRollbackReason, PrPreviewStartFailureCode,
    PrPreviewStartResult, PrPreviewState, PrPreviewUpdateInfo,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/usePrPreview.ts";
pub const TS_LINES: usize = 218;
pub const FOCUS_UPDATE_CHECK_COOLDOWN_MS: f64 = 10_000.0;

pub const TS_FUNCTIONS: &[&str] = &["createPrPreviewController", "usePrPreview"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PrPreviewController", "interface"),
    ("createPrPreviewController", "function"),
    ("usePrPreview", "function"),
];

pub trait PrPreviewBridge {
    fn get_pr_preview_state(&mut self) -> Result<PrPreviewState, String>;
    fn check_pr_preview_update(&mut self) -> Result<PrPreviewState, String> {
        self.get_pr_preview_state()
    }
    fn start_pr_preview(&mut self, input: &str) -> Result<PrPreviewStartResult, String>;
    fn cancel_pr_preview_download(&mut self) -> Result<(), String>;
    fn exit_pr_preview(&mut self) -> Result<PrPreviewExitResult, String>;
    fn dismiss_pr_preview_rollback(&mut self) -> Result<(), String>;
    fn on_pr_preview_progress(&mut self, callback: Box<dyn Fn(PrPreviewProgress)>);
    fn on_pr_preview_state(&mut self, _callback: Box<dyn Fn(PrPreviewState)>) {}
}

use crate::release::pr_preview::{self as service, PrPreviewHostIssue, PrPreviewServiceDeps};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

#[derive(Clone, Debug, PartialEq)]
pub enum DesktopPrPreviewEvent {
    Progress(PrPreviewProgress),
    State(PrPreviewState),
    Started(PrPreviewStartResult),
    Exited(PrPreviewExitResult),
    Complete,
    Error(String),
}

#[derive(Default)]
struct PreviewMailbox {
    progress: Option<PrPreviewProgress>,
    state: Option<PrPreviewState>,
    completion: Option<DesktopPrPreviewEvent>,
}

enum PreviewOperation {
    Refresh,
    CheckUpdate,
    Start(String),
    Exit,
    DismissRollback,
}

pub struct DesktopPrPreviewBridge {
    pub state: PrPreviewState,
    deps: PrPreviewServiceDeps,
    mailbox: Arc<Mutex<PreviewMailbox>>,
    worker: Option<JoinHandle<()>>,
    cancel: Option<Arc<AtomicBool>>,
    initial_error: Option<String>,
    progress_listeners: Vec<Box<dyn Fn(PrPreviewProgress)>>,
    state_listeners: Vec<Box<dyn Fn(PrPreviewState)>>,
}

impl Default for DesktopPrPreviewBridge {
    fn default() -> Self {
        let mut bridge = Self::with_service(service::native_pr_preview_service_deps());
        bridge.initial_error = crate::release::pr_preview_boot::native_pr_preview_boot_error();
        bridge
    }
}

impl DesktopPrPreviewBridge {
    pub fn with_service(deps: PrPreviewServiceDeps) -> Self {
        Self {
            state: PrPreviewState::default(),
            deps,
            mailbox: Arc::new(Mutex::new(PreviewMailbox::default())),
            worker: None,
            cancel: None,
            initial_error: None,
            progress_listeners: Vec::new(),
            state_listeners: Vec::new(),
        }
    }

    pub fn host_issue(&self) -> Option<PrPreviewHostIssue> {
        self.deps.host_issue()
    }

    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }

    pub fn refresh_async(&mut self) -> Result<(), String> {
        self.begin(PreviewOperation::Refresh)
    }

    pub fn check_update_async(&mut self) -> Result<(), String> {
        self.begin(PreviewOperation::CheckUpdate)
    }

    pub fn start_async(&mut self, input: String) -> Result<(), String> {
        self.begin(PreviewOperation::Start(input))
    }

    pub fn exit_async(&mut self) -> Result<(), String> {
        self.begin(PreviewOperation::Exit)
    }

    pub fn dismiss_rollback_async(&mut self) -> Result<(), String> {
        self.begin(PreviewOperation::DismissRollback)
    }

    fn begin(&mut self, operation: PreviewOperation) -> Result<(), String> {
        if self.busy() {
            return Err("A PR preview operation is already in progress".into());
        }
        let signal = Arc::new(AtomicBool::new(false));
        let mut deps = self.deps.clone();
        deps.cancelSignal = Some(signal.clone());
        let mailbox = self.mailbox.clone();
        let progress_mailbox = mailbox.clone();
        let previous_progress = deps.onProgress.clone();
        deps.onProgress = Some(Arc::new(move |progress| {
            progress_mailbox.lock().unwrap_or_else(|p| p.into_inner()).progress = Some(progress.clone());
            if let Some(callback) = &previous_progress { callback(progress); }
        }));
        let state_mailbox = mailbox.clone();
        let previous_state = deps.onStateChanged.clone();
        deps.onStateChanged = Some(Arc::new(move |state| {
            state_mailbox.lock().unwrap_or_else(|p| p.into_inner()).state = Some(state.clone());
            if let Some(callback) = &previous_state { callback(state); }
        }));
        let worker = std::thread::Builder::new().name("desktop-pr-preview".into()).spawn(move || {
            let completion = match operation {
                PreviewOperation::Refresh => DesktopPrPreviewEvent::Complete,
                PreviewOperation::CheckUpdate => {
                    service::checkPrPreviewUpdate(&deps);
                    DesktopPrPreviewEvent::Complete
                }
                PreviewOperation::Start(input) => DesktopPrPreviewEvent::Started(service::startPrPreview(&input, &deps)),
                PreviewOperation::Exit => DesktopPrPreviewEvent::Exited(service::exitPrPreview(&deps)),
                PreviewOperation::DismissRollback => match service::dismissPrPreviewRollbackNotice(&deps) {
                    Ok(()) => DesktopPrPreviewEvent::Complete,
                    Err(error) => DesktopPrPreviewEvent::Error(error),
                },
            };
            let state = service::getPrPreviewState(&deps);
            let mut mailbox = mailbox.lock().unwrap_or_else(|p| p.into_inner());
            mailbox.state = Some(state);
            mailbox.completion = Some(completion);
        }).map_err(|error| error.to_string())?;
        self.cancel = Some(signal);
        self.worker = Some(worker);
        Ok(())
    }

    pub fn poll(&mut self) -> Vec<DesktopPrPreviewEvent> {
        let mut events = Vec::new();
        if let Some(error) = self.initial_error.take() {
            events.push(DesktopPrPreviewEvent::Error(error));
        }
        let finished = self.worker.as_ref().is_some_and(JoinHandle::is_finished);
        if finished {
            if self.worker.take().is_some_and(|worker| worker.join().is_err()) {
                events.push(DesktopPrPreviewEvent::Error("The PR preview worker terminated unexpectedly".into()));
            }
            self.cancel = None;
        }
        let (progress, state, completion) = {
            let mut mailbox = self.mailbox.lock().unwrap_or_else(|p| p.into_inner());
            (mailbox.progress.take(), mailbox.state.take(), mailbox.completion.take())
        };
        if let Some(progress) = progress {
            for listener in &self.progress_listeners { listener(progress.clone()); }
            events.push(DesktopPrPreviewEvent::Progress(progress));
        }
        if let Some(state) = state {
            self.state = state.clone();
            for listener in &self.state_listeners { listener(state.clone()); }
            events.push(DesktopPrPreviewEvent::State(state));
        }
        if let Some(completion) = completion {
            if let Some(worker) = self.worker.take() {
                if worker.join().is_err() {
                    events.push(DesktopPrPreviewEvent::Error("The PR preview worker terminated unexpectedly".into()));
                }
            }
            self.cancel = None;
            events.push(completion);
        }
        events
    }
}

impl Drop for DesktopPrPreviewBridge {
    fn drop(&mut self) {
        if let Some(signal) = &self.cancel { signal.store(true, Ordering::SeqCst); }
        if let Some(worker) = self.worker.take() {
            if worker.join().is_err() {
                crate::diagnostics::log::warn("PR preview worker failed during shutdown");
            }
        }
    }
}

impl PrPreviewBridge for DesktopPrPreviewBridge {
    fn get_pr_preview_state(&mut self) -> Result<PrPreviewState, String> {
        self.state = service::getPrPreviewState(&self.deps);
        Ok(self.state.clone())
    }
    fn check_pr_preview_update(&mut self) -> Result<PrPreviewState, String> {
        self.state = service::checkPrPreviewUpdate(&self.deps);
        Ok(self.state.clone())
    }
    fn start_pr_preview(&mut self, input: &str) -> Result<PrPreviewStartResult, String> {
        Ok(service::startPrPreview(input, &self.deps))
    }
    fn cancel_pr_preview_download(&mut self) -> Result<(), String> {
        if let Some(signal) = &self.cancel { signal.store(true, Ordering::SeqCst); }
        Ok(())
    }
    fn exit_pr_preview(&mut self) -> Result<PrPreviewExitResult, String> {
        Ok(service::exitPrPreview(&self.deps))
    }
    fn dismiss_pr_preview_rollback(&mut self) -> Result<(), String> {
        service::dismissPrPreviewRollbackNotice(&self.deps)?;
        self.state = service::getPrPreviewState(&self.deps);
        Ok(())
    }
    fn on_pr_preview_progress(&mut self, callback: Box<dyn Fn(PrPreviewProgress)>) {
        self.progress_listeners.push(callback);
    }
    fn on_pr_preview_state(&mut self, callback: Box<dyn Fn(PrPreviewState)>) {
        self.state_listeners.push(callback);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrPreviewController {
    pub available: bool,
    pub hostVersion: String,
    pub active: Option<PrPreviewActiveInfo>,
    pub lastRollback: Option<PrPreviewRollbackNotice>,
    pub update: Option<PrPreviewUpdateInfo>,
    pub busy: bool,
    pub progress: Option<PrPreviewProgress>,
    pub modalOpen: bool,
    pub requestedPrInput: Option<String>,
    progress_subscribed: bool,
    state_subscribed: bool,
    last_update_check_at: f64,
}

pub fn create_pr_preview_controller() -> PrPreviewController {
    PrPreviewController::new()
}

pub fn use_pr_preview() -> PrPreviewController {
    create_pr_preview_controller()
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

    pub fn subscribe_state(&mut self, bridge: Option<&mut dyn PrPreviewBridge>) -> bool {
        let Some(bridge) = bridge else {
            return false;
        };
        bridge.on_pr_preview_state(Box::new(|_| {}));
        self.state_subscribed = true;
        true
    }

    pub fn apply_state(&mut self, state: PrPreviewState) {
        self.available = state.available;
        self.hostVersion = state.host_version;
        self.active = state.active;
        self.lastRollback = state.last_rollback;
        self.update = state.update;
    }

    pub fn refresh_state(&mut self, bridge: Option<&mut dyn PrPreviewBridge>) {
        let Some(bridge) = bridge else {
            return;
        };
        if let Ok(state) = bridge.get_pr_preview_state() {
            self.apply_state(state);
        }
    }

    pub fn check_update(&mut self, bridge: Option<&mut dyn PrPreviewBridge>, now_ms: f64) {
        let Some(bridge) = bridge else {
            return;
        };
        if self.active.is_none() || self.busy {
            return;
        }
        self.last_update_check_at = now_ms;
        if let Ok(state) = bridge.check_pr_preview_update() {
            self.apply_state(state);
        }
    }

    pub fn on_window_focus(&mut self, bridge: Option<&mut dyn PrPreviewBridge>, now_ms: f64) {
        if self.active.is_none() || self.busy {
            return;
        }
        if now_ms - self.last_update_check_at < FOCUS_UPDATE_CHECK_COOLDOWN_MS {
            return;
        }
        self.check_update(bridge, now_ms);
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
        self.state_subscribed = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::shared::pr_preview::{HostCompatFingerprint, PrPreviewProgressPhase, PrPreviewUpdatePhase};
    use crate::release::pr_preview_runtime::PrPreviewHostRuntime;
    use crate::packages::product::src::client_configs::node::client_configs::{ConfigFetch, FetchInit, FetchResponse};

    struct PreviewFixture(std::path::PathBuf);

    impl PreviewFixture {
        fn new() -> Self {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp")
                .join(format!("native-pr-preview-{}-{}", std::process::id(), crate::prelude::uuid_v4_string()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn deps(&self) -> PrPreviewServiceDeps {
            PrPreviewServiceDeps {
                userDataDir: Some(self.0.to_string_lossy().into_owned()),
                appVersion: Some(env!("CARGO_PKG_VERSION").into()),
                appIsPackaged: Some(false),
                hostRuntime: Some(PrPreviewHostRuntime::Gpui),
                runtimeContext: Some(Arc::new(|| None)),
                triggerRelaunch: Some(Arc::new(|| panic!("native host must remain running"))),
                ..Default::default()
            }
        }
    }

    impl Drop for PreviewFixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[derive(Default)]
    struct OfflineFetch(std::sync::atomic::AtomicUsize);

    impl ConfigFetch for OfflineFetch {
        fn fetch(&self, _url: &str, _init: &FetchInit) -> Result<FetchResponse, String> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err("preview fixture offline".into())
        }
    }

    fn finish_job(bridge: &mut DesktopPrPreviewBridge) -> Vec<DesktopPrPreviewEvent> {
        bridge.worker.take().unwrap().join().unwrap();
        bridge.poll()
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_bridge_admits_native_host_and_reports_network_failure_before_activation() {
        let fixture = PreviewFixture::new();
        let fetch = Arc::new(OfflineFetch::default());
        let mut deps = fixture.deps();
        deps.fetchImpl = Some(fetch.clone());
        let mut bridge = DesktopPrPreviewBridge::with_service(deps);
        bridge.start_async("42".into()).unwrap();
        assert!(bridge.start_async("43".into()).is_err());
        let events = finish_job(&mut bridge);
        assert!(events.iter().any(|event| matches!(event, DesktopPrPreviewEvent::Started(PrPreviewStartResult::Error {
            code: PrPreviewStartFailureCode::NetworkError, detail: Some(detail), ..
        }) if detail == "preview fixture offline")));
        assert_eq!(bridge.state.host_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(bridge.state.active, None);
        assert_eq!(fetch.0.load(Ordering::SeqCst), 1);
        assert!(!fixture.0.join("pr-preview/state.json").exists());
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_bridge_rejects_unsupported_target_and_stable_host_before_network() {
        let fixture = PreviewFixture::new();
        for stable in [false, true] {
            let fetch = Arc::new(OfflineFetch::default());
            let mut deps = fixture.deps();
            deps.fetchImpl = Some(fetch.clone());
            let expected = if stable {
                deps.appVersion = Some("1.0.0".into());
                deps.appIsPackaged = Some(true);
                PrPreviewStartFailureCode::Unavailable
            } else {
                deps.processPlatform = Some("linux".into());
                deps.processArch = Some("arm64".into());
                PrPreviewStartFailureCode::IncompatibleAbi
            };
            let mut bridge = DesktopPrPreviewBridge::with_service(deps);
            bridge.start_async("42".into()).unwrap();
            let events = finish_job(&mut bridge);
            assert!(events.iter().any(|event| matches!(event, DesktopPrPreviewEvent::Started(PrPreviewStartResult::Error { code, .. }) if *code == expected)));
            assert_eq!(fetch.0.load(Ordering::SeqCst), 0);
            assert!(bridge.state.active.is_none());
        }
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_bridge_cancels_owned_operation_and_retries_with_progress_and_state() {
        let fixture = PreviewFixture::new();
        let fetch = Arc::new(OfflineFetch::default());
        let mut deps = fixture.deps();
        deps.hostRuntime = Some(PrPreviewHostRuntime::Electron);
        deps.hostCompat = Some(HostCompatFingerprint {
            desktop_version: "1.0.0".into(), electron_version: "30.0.0".into(), electron_major: 30,
            node_pty_version: "1.0.0".into(), native_source_hash: "native".into(),
            windows_bash_lock_hash: "bash".into(), backend_source_hash: "backend".into(),
        });
        deps.fetchImpl = Some(fetch.clone());
        let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel(1);
        let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
        let release_rx = Mutex::new(release_rx);
        let pause_once = AtomicBool::new(true);
        deps.onProgress = Some(Arc::new(move |progress| {
            if progress.phase == PrPreviewProgressPhase::Resolving && pause_once.swap(false, Ordering::SeqCst) {
                entered_tx.send(()).unwrap();
                release_rx.lock().unwrap().recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            }
        }));
        let observed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let observed_progress = observed.clone();
        let state_versions = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let observed_versions = state_versions.clone();
        let mut bridge = DesktopPrPreviewBridge::with_service(deps);
        bridge.on_pr_preview_progress(Box::new(move |progress| observed_progress.borrow_mut().push(progress.phase)));
        bridge.on_pr_preview_state(Box::new(move |state| observed_versions.borrow_mut().push(state.host_version)));
        bridge.start_async("42".into()).unwrap();
        entered_rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        bridge.cancel_pr_preview_download().unwrap();
        assert!(bridge.busy());
        release_tx.send(()).unwrap();
        let events = finish_job(&mut bridge);
        assert!(events.contains(&DesktopPrPreviewEvent::Started(PrPreviewStartResult::Cancelled)));
        assert_eq!(fetch.0.load(Ordering::SeqCst), 0);
        assert_eq!(*observed.borrow(), vec![PrPreviewProgressPhase::Resolving]);
        bridge.start_async("43".into()).unwrap();
        let events = finish_job(&mut bridge);
        assert!(events.iter().any(|event| matches!(event, DesktopPrPreviewEvent::Started(PrPreviewStartResult::Error {
            code: PrPreviewStartFailureCode::NetworkError, detail: Some(detail), ..
        }) if detail == "preview fixture offline")));
        assert_eq!(fetch.0.load(Ordering::SeqCst), 1);
        assert_eq!(state_versions.borrow().len(), 2);
        assert!(!bridge.busy());
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_bridge_exits_selected_state_and_dismisses_persisted_rollback() {
        let fixture = PreviewFixture::new();
        let deps = fixture.deps();
        let user_data = fixture.0.to_string_lossy().into_owned();
        let active = PrPreviewActiveInfo {
            pr: 42, commit_sha: "a".repeat(40), short_sha: "aaaaaaa".into(), branch: "fixture".into(),
            title: None, author: None, built_at: "t".into(), activated_at: "t".into(), native_included: false, native_fallback: false,
        };
        let active_value = crate::release::pr_preview_boot::pr_preview_active_info_to_value(&active);
        let rollback = crate::release::pr_preview_state::build_rollback_notice(&active_value, "incompatible-host", Some("GPUI"), "t");
        crate::release::pr_preview_state::write_persisted_pr_preview_state(&user_data, &serde_json::json!({
            "schemaVersion": 1, "active": active_value, "bootFailures": 0, "lastRollback": rollback,
        })).unwrap();
        let mut bridge = DesktopPrPreviewBridge::with_service(deps);
        bridge.refresh_async().unwrap();
        finish_job(&mut bridge);
        assert_eq!(bridge.state.active.as_ref().unwrap().pr, 42);
        bridge.exit_async().unwrap();
        assert!(finish_job(&mut bridge).contains(&DesktopPrPreviewEvent::Exited(PrPreviewExitResult { status: PrPreviewExitStatus::Noop, error: None })));
        assert_eq!(bridge.state.active, None);
        crate::release::pr_preview_state::write_persisted_pr_preview_state(&user_data, &serde_json::json!({
            "schemaVersion": 1, "active": null, "bootFailures": 1, "lastRollback": rollback,
        })).unwrap();
        bridge.dismiss_rollback_async().unwrap();
        finish_job(&mut bridge);
        assert_eq!(bridge.state.last_rollback, None);
        assert_eq!(crate::release::pr_preview_state::read_persisted_pr_preview_state(&user_data)["bootFailures"], 1);
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_bridge_bounds_progress_mailbox() {
        let fixture = PreviewFixture::new();
        let mut bridge = DesktopPrPreviewBridge::with_service(fixture.deps());
        for downloaded in 0..10_000 {
            bridge.mailbox.lock().unwrap().progress = Some(PrPreviewProgress {
                pr: 42, phase: PrPreviewProgressPhase::Downloading,
                downloaded_bytes: Some(downloaded as f64), total_bytes: Some(10_000.0),
            });
        }
        let events = bridge.poll();
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], DesktopPrPreviewEvent::Progress(progress) if progress.downloaded_bytes == Some(9_999.0)));
        assert!(bridge.poll().is_empty());
    }

    struct Bridge {
        state: Result<PrPreviewState, String>,
        started: Vec<String>,
        start_result: Result<PrPreviewStartResult, String>,
        exited: Result<PrPreviewExitResult, String>,
        cancelled: usize,
        dismissed: usize,
        update_checks: usize,
    }

    impl Default for Bridge {
        fn default() -> Self {
            Self {
                state: Ok(PrPreviewState {
                    available: false,
                    host_version: String::new(),
                    active: None,
                    last_rollback: None,
                    update: None,
                }),
                started: Vec::new(),
                start_result: Ok(PrPreviewStartResult::Unavailable),
                exited: Ok(PrPreviewExitResult { status: PrPreviewExitStatus::Unavailable, error: None }),
                cancelled: 0,
                dismissed: 0,
                update_checks: 0,
            }
        }
    }

    impl PrPreviewBridge for Bridge {
        fn get_pr_preview_state(&mut self) -> Result<PrPreviewState, String> {
            self.state.clone()
        }
        fn check_pr_preview_update(&mut self) -> Result<PrPreviewState, String> {
            self.update_checks += 1;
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
                update: Some(PrPreviewUpdateInfo {
                    latest_commit_sha: "b".repeat(40),
                    latest_short_sha: "bbbbbbb".to_string(),
                    phase: PrPreviewUpdatePhase::Ready,
                }),
            }),
            ..Default::default()
        };
        controller.refresh_state(Some(&mut bridge));
        assert!(controller.available);
        assert_eq!(controller.hostVersion, "2.0.0");
        assert!(controller.active.is_some());
        assert_eq!(controller.update.as_ref().map(|u| u.phase), Some(PrPreviewUpdatePhase::Ready));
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
        assert!(controller.subscribe_state(Some(&mut bridge)));
        controller.dispose();
        assert!(!controller.subscribe_progress(None));
        assert!(!controller.subscribe_state(None));
    }

    #[core::prelude::v1::test]
    fn focus_update_check_respects_cooldown_and_active_state() {
        let mut controller = PrPreviewController::new();
        let active = PrPreviewActiveInfo {
            pr: 42,
            commit_sha: "a".repeat(40),
            short_sha: "aaaaaaa".to_string(),
            branch: "feat".to_string(),
            title: None,
            author: None,
            built_at: String::new(),
            activated_at: String::new(),
            native_included: false,
            native_fallback: false,
        };
        let mut bridge = Bridge {
            state: Ok(PrPreviewState {
                available: true,
                host_version: "2.0.0".to_string(),
                active: Some(active.clone()),
                last_rollback: None,
                update: None,
            }),
            ..Default::default()
        };
        controller.on_window_focus(Some(&mut bridge), 20_000.0);
        assert_eq!(bridge.update_checks, 0);

        controller.active = Some(active);
        controller.on_window_focus(Some(&mut bridge), 20_000.0);
        assert_eq!(bridge.update_checks, 1);
        controller.on_window_focus(Some(&mut bridge), 25_000.0);
        assert_eq!(bridge.update_checks, 1);
        controller.on_window_focus(Some(&mut bridge), 30_000.0);
        assert_eq!(bridge.update_checks, 2);
    }
}
