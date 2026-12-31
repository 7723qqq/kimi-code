//! Port of `packages/app-client/src/composables/useUpdateStatus.ts` (173 lines).
//!
//! Real implementation of the update status tracker, including bridge
//! subscription, skipped-version persistence, auto-download preference and
//! `settings_changed` tracking.
#![allow(
    dead_code,
    unused_imports,
    unused_variables,
    non_snake_case,
    non_upper_case_globals
)]

use crate::prelude::*;
use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;
use std::sync::Mutex;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useUpdateStatus.ts";
pub const TS_LINES: usize = 173;

pub const TS_FUNCTIONS: &[&str] = &["createUpdateTracker", "useUpdateStatus"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("UpdateStatus", "interface"),
    ("UpdateTracker", "interface"),
    ("UpdateState", "type"),
    ("UpdateCheckResult", "type"),
    ("createUpdateTracker", "function"),
    ("useUpdateStatus", "function"),
];

pub const UPDATE_SKIPPED_VERSION_KEY: &str = "kimi-web.update-skipped-version";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    Idle,
    Available,
    Downloading,
    Downloaded,
    Error,
}

impl UpdateState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Available => "available",
            Self::Downloading => "downloading",
            Self::Downloaded => "downloaded",
            Self::Error => "error",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "idle" => Some(Self::Idle),
            "available" => Some(Self::Available),
            "downloading" => Some(Self::Downloading),
            "downloaded" => Some(Self::Downloaded),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

pub const UPDATE_STATE_VALUES: &[&str] =
    &["idle", "available", "downloading", "downloaded", "error"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateReleaseNotes {
    pub zh: Option<String>,
    pub en: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateStatus {
    pub state: UpdateState,
    pub version: Option<String>,
    pub percent: Option<f64>,
    pub message: Option<String>,
    pub release_date: Option<String>,
    pub release_notes: Option<UpdateReleaseNotes>,
}

impl UpdateStatus {
    pub fn idle() -> Self {
        Self::default()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateCheckResult {
    Available { version: Option<String> },
    Latest,
    Unsupported,
    Error { message: String },
}

impl UpdateCheckResult {
    pub fn outcome(&self) -> &'static str {
        match self {
            Self::Available { .. } => "available",
            Self::Latest => "latest",
            Self::Unsupported => "unsupported",
            Self::Error { .. } => "error",
        }
    }
}

pub trait UpdateBridge: Send + Sync {
    fn get_update_status(&self) -> Result<UpdateStatus, String>;
    fn on_update_status(&self, callback: Arc<dyn Fn(UpdateStatus) + Send + Sync>);
    fn has_check_for_updates(&self) -> bool {
        false
    }
    fn check_for_updates(&self) -> Option<Result<UpdateCheckResult, String>> {
        None
    }
    fn download_update(&self) -> Result<(), String>;
    fn install_update(&self) -> Result<(), String>;
    fn has_get_update_auto_download(&self) -> bool {
        false
    }
    fn get_update_auto_download(&self) -> Option<Result<bool, String>> {
        None
    }
    fn has_set_update_auto_download(&self) -> bool {
        false
    }
    fn set_update_auto_download(&self, _enabled: bool) -> Option<Result<(), String>> {
        None
    }
}

pub struct DesktopUpdateBridge {
    pub ui_state_path: std::path::PathBuf,
}

impl Default for DesktopUpdateBridge {
    fn default() -> Self {
        Self {
            ui_state_path: crate::apps::desktop::src::main::app::ui_state::default_ui_state_file(),
        }
    }
}

impl UpdateBridge for DesktopUpdateBridge {
    fn get_update_status(&self) -> Result<UpdateStatus, String> {
        Err("auto-updater IPC bridge is not attached".to_string())
    }
    fn on_update_status(&self, _callback: Arc<dyn Fn(UpdateStatus) + Send + Sync>) {}
    fn download_update(&self) -> Result<(), String> {
        Err("auto-updater IPC bridge is not attached".to_string())
    }
    fn install_update(&self) -> Result<(), String> {
        Err("auto-updater IPC bridge is not attached".to_string())
    }
    fn has_get_update_auto_download(&self) -> bool { true }
    fn get_update_auto_download(&self) -> Option<Result<bool, String>> {
        Some(Ok(crate::apps::desktop::src::main::app::ui_state::is_update_auto_download_enabled(&self.ui_state_path)))
    }
    fn has_set_update_auto_download(&self) -> bool { true }
    fn set_update_auto_download(&self, enabled: bool) -> Option<Result<(), String>> {
        crate::apps::desktop::src::main::app::ui_state::set_update_auto_download_enabled(enabled, &self.ui_state_path);
        Some(Ok(()))
    }
}

pub trait UpdateStringStorage: StringStorage + Send {}
impl<T: StringStorage + Send> UpdateStringStorage for T {}

pub type SharedUpdateStorage = Arc<Mutex<Box<dyn UpdateStringStorage>>>;

#[derive(Default)]
pub struct MemoryUpdateStorage {
    data: HashMap<String, String>,
}

impl MemoryUpdateStorage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self) -> &HashMap<String, String> {
        &self.data
    }
}

impl StringStorage for MemoryUpdateStorage {
    fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
        Ok(self.data.get(key).cloned())
    }

    fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
        self.data.insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn remove_item(&mut self, key: &str) -> Result<(), ()> {
        self.data.remove(key);
        Ok(())
    }
}

fn global_update_storage() -> SharedUpdateStorage {
    static STORAGE: OnceLock<SharedUpdateStorage> = OnceLock::new();
    STORAGE
        .get_or_init(|| {
            Arc::new(Mutex::new(
                Box::new(MemoryUpdateStorage::new()) as Box<dyn UpdateStringStorage>
            ))
        })
        .clone()
}

pub fn set_global_update_storage(storage: Box<dyn UpdateStringStorage>) {
    *global_update_storage().lock().unwrap() = storage;
}

type Unsubscribe = Box<dyn FnOnce() + Send>;

#[derive(Clone)]
pub struct UpdateTracker {
    pub status: Arc<Mutex<UpdateStatus>>,
    pub visible: Arc<Mutex<bool>>,
    pub dialog_open: Arc<Mutex<bool>>,
    pub can_check: bool,
    pub auto_download: Arc<Mutex<bool>>,
    pub can_toggle_auto_download: bool,
    skipped_version: Arc<Mutex<Option<String>>>,
    storage: SharedUpdateStorage,
    bridge: Option<Arc<dyn UpdateBridge>>,
    unsubscribe: Arc<Mutex<Option<Unsubscribe>>>,
}

fn compute_visible(status: &UpdateStatus, skipped_version: &Option<String>) -> bool {
    match status.state {
        UpdateState::Idle => false,
        UpdateState::Available => !(status.version.is_some() && status.version == *skipped_version),
        _ => true,
    }
}

fn refresh_visible(
    status: &Arc<Mutex<UpdateStatus>>,
    skipped_version: &Arc<Mutex<Option<String>>>,
    visible: &Arc<Mutex<bool>>,
) {
    let status_guard = status.lock().unwrap();
    let skipped_guard = skipped_version.lock().unwrap();
    *visible.lock().unwrap() = compute_visible(&status_guard, &skipped_guard);
}

fn storage_get(storage: &SharedUpdateStorage, key: &str) -> Option<String> {
    let guard = storage.lock().unwrap();
    safe_get_string(&**guard, key)
}

fn storage_set(storage: &SharedUpdateStorage, key: &str, value: &str) {
    let mut guard = storage.lock().unwrap();
    safe_set_string(&mut **guard, key, value);
}

fn storage_remove(storage: &SharedUpdateStorage, key: &str) {
    let mut guard = storage.lock().unwrap();
    safe_remove(&mut **guard, key);
}

impl UpdateTracker {
    pub fn status_value(&self) -> UpdateStatus {
        self.status.lock().unwrap().clone()
    }

    pub fn visible_value(&self) -> bool {
        *self.visible.lock().unwrap()
    }

    pub fn dialog_open_value(&self) -> bool {
        *self.dialog_open.lock().unwrap()
    }

    pub fn auto_download_value(&self) -> bool {
        *self.auto_download.lock().unwrap()
    }

    pub fn skipped_version_value(&self) -> Option<String> {
        self.skipped_version.lock().unwrap().clone()
    }

    fn set_status(&self, next: UpdateStatus) {
        *self.status.lock().unwrap() = next;
        refresh_visible(&self.status, &self.skipped_version, &self.visible);
    }

    fn clear_skipped_version(&self, version: Option<&str>) {
        let Some(version) = version else {
            return;
        };
        let matches = self
            .skipped_version
            .lock()
            .unwrap()
            .as_deref()
            .map(|skipped| skipped == version)
            .unwrap_or(false);
        if !matches {
            return;
        }
        *self.skipped_version.lock().unwrap() = None;
        storage_remove(&self.storage, UPDATE_SKIPPED_VERSION_KEY);
        refresh_visible(&self.status, &self.skipped_version, &self.visible);
    }

    pub fn set_auto_download(&self, enabled: bool, source: &str) {
        *self.auto_download.lock().unwrap() = enabled;
        let Some(bridge) = &self.bridge else {
            return;
        };
        let Some(result) = bridge.set_update_auto_download(enabled) else {
            return;
        };
        if result.is_ok() {
            crate::packages::app_client::src::contracts::track(
                "settings_changed",
                Some(&serde_json::json!({
                    "key": "update-auto-download",
                    "value": if enabled { "on" } else { "off" },
                    "source_panel": source,
                })),
            );
        }
    }

    pub fn skip_version(&self) {
        let status = self.status.lock().unwrap().clone();
        let Some(version) = status.version else {
            return;
        };
        if status.state == UpdateState::Available {
            *self.skipped_version.lock().unwrap() = Some(version.clone());
            storage_set(&self.storage, UPDATE_SKIPPED_VERSION_KEY, &version);
            refresh_visible(&self.status, &self.skipped_version, &self.visible);
        }
    }

    pub fn open_dialog(&self) {
        let version = self.status.lock().unwrap().version.clone();
        self.clear_skipped_version(version.as_deref());
        *self.dialog_open.lock().unwrap() = true;
    }

    pub fn check(&self) -> UpdateCheckResult {
        let Some(bridge) = &self.bridge else {
            return UpdateCheckResult::Unsupported;
        };
        let Some(result) = bridge.check_for_updates() else {
            return UpdateCheckResult::Unsupported;
        };
        let result = match result {
            Ok(result) => result,
            Err(_) => UpdateCheckResult::Error {
                message: "bridge call failed".into(),
            },
        };
        if let UpdateCheckResult::Available { version } = &result {
            self.clear_skipped_version(version.as_deref());
        }
        result
    }

    pub fn check_and_open(&self) -> UpdateCheckResult {
        let result = self.check();
        if matches!(result, UpdateCheckResult::Available { .. }) {
            *self.dialog_open.lock().unwrap() = true;
        }
        result
    }

    pub fn download(&self) {
        if let Some(bridge) = &self.bridge {
            let _ = bridge.download_update();
        }
    }

    pub fn install(&self) -> Result<(), String> {
        match &self.bridge {
            Some(bridge) => bridge.install_update(),
            None => Ok(()),
        }
    }
}

pub fn create_update_tracker_with_storage(
    bridge: Option<Arc<dyn UpdateBridge>>,
    storage: SharedUpdateStorage,
) -> UpdateTracker {
    let initial_skipped = storage_get(&storage, UPDATE_SKIPPED_VERSION_KEY);
    let initial_status = UpdateStatus::idle();
    let status = Arc::new(Mutex::new(initial_status.clone()));
    let skipped_version = Arc::new(Mutex::new(initial_skipped));
    let visible = Arc::new(Mutex::new(compute_visible(
        &initial_status,
        &skipped_version.lock().unwrap(),
    )));
    let dialog_open = Arc::new(Mutex::new(false));
    let auto_download = Arc::new(Mutex::new(false));

    let can_check = bridge
        .as_ref()
        .map(|b| b.has_check_for_updates())
        .unwrap_or(false);
    let can_toggle_auto_download = bridge
        .as_ref()
        .map(|b| b.has_get_update_auto_download() && b.has_set_update_auto_download())
        .unwrap_or(false);

    if let Some(bridge) = &bridge {
        if let Some(Ok(enabled)) = bridge.get_update_auto_download() {
            *auto_download.lock().unwrap() = enabled;
        }

        let pushed = Arc::new(AtomicBool::new(false));
        let subscription_status = status.clone();
        let subscription_skipped = skipped_version.clone();
        let subscription_visible = visible.clone();
        let subscription_pushed = pushed.clone();
        bridge.on_update_status(Arc::new(move |next| {
            subscription_pushed.store(true, Ordering::SeqCst);
            *subscription_status.lock().unwrap() = next;
            refresh_visible(
                &subscription_status,
                &subscription_skipped,
                &subscription_visible,
            );
        }));
        if let Ok(initial) = bridge.get_update_status() {
            if !pushed.load(Ordering::SeqCst) {
                *status.lock().unwrap() = initial;
                refresh_visible(&status, &skipped_version, &visible);
            }
        }
    }

    UpdateTracker {
        status,
        visible,
        dialog_open,
        can_check,
        auto_download,
        can_toggle_auto_download,
        skipped_version,
        storage,
        bridge,
        unsubscribe: Arc::new(Mutex::new(None)),
    }
}

pub fn createUpdateTracker(bridge: Option<Arc<dyn UpdateBridge>>) -> UpdateTracker {
    create_update_tracker_with_storage(bridge, global_update_storage())
}

pub fn create_update_tracker(bridge: Option<Arc<dyn UpdateBridge>>) -> UpdateTracker {
    createUpdateTracker(bridge)
}

fn global_tracker() -> &'static Mutex<Option<UpdateTracker>> {
    static TRACKER: OnceLock<Mutex<Option<UpdateTracker>>> = OnceLock::new();
    TRACKER.get_or_init(|| Mutex::new(None))
}

pub fn useUpdateStatus() -> UpdateTracker {
    let mut guard = global_tracker().lock().unwrap();
    if guard.is_none() {
        *guard = Some(createUpdateTracker(None));
    }
    guard.as_ref().unwrap().clone()
}

pub fn use_update_status() -> UpdateTracker {
    useUpdateStatus()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::contracts::{
        noop_product_tracker, set_product_tracker, ProductTracker,
    };
    use serde_json::Value;

    struct MockBridge {
        status: Mutex<UpdateStatus>,
        get_status: Mutex<Result<UpdateStatus, String>>,
        on_status: Mutex<Option<Arc<dyn Fn(UpdateStatus) + Send + Sync>>>,
        check: Mutex<Option<Result<UpdateCheckResult, String>>>,
        has_check: AtomicBool,
        auto_download: Mutex<Option<Result<bool, String>>>,
        set_auto: Mutex<Option<Result<(), String>>>,
        has_set_auto: AtomicBool,
        downloads: AtomicUsize,
        installs: AtomicUsize,
        last_auto: Mutex<Option<bool>>,
    }

    impl MockBridge {
        fn new(status: UpdateStatus) -> Self {
            Self {
                status: Mutex::new(status.clone()),
                get_status: Mutex::new(Ok(status)),
                on_status: Mutex::new(None),
                check: Mutex::new(None),
                has_check: AtomicBool::new(false),
                auto_download: Mutex::new(None),
                set_auto: Mutex::new(None),
                has_set_auto: AtomicBool::new(false),
                downloads: AtomicUsize::new(0),
                installs: AtomicUsize::new(0),
                last_auto: Mutex::new(None),
            }
        }

        fn push(&self, status: UpdateStatus) {
            *self.status.lock().unwrap() = status.clone();
            if let Some(cb) = self.on_status.lock().unwrap().clone() {
                cb(status);
            }
        }
    }

    impl UpdateBridge for MockBridge {
        fn get_update_status(&self) -> Result<UpdateStatus, String> {
            self.get_status.lock().unwrap().clone()
        }

        fn on_update_status(&self, callback: Arc<dyn Fn(UpdateStatus) + Send + Sync>) {
            *self.on_status.lock().unwrap() = Some(callback);
        }

        fn has_check_for_updates(&self) -> bool {
            self.has_check.load(Ordering::SeqCst)
        }

        fn check_for_updates(&self) -> Option<Result<UpdateCheckResult, String>> {
            if self.has_check.load(Ordering::SeqCst) {
                self.check.lock().unwrap().clone()
            } else {
                None
            }
        }

        fn download_update(&self) -> Result<(), String> {
            self.downloads.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn install_update(&self) -> Result<(), String> {
            self.installs.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn has_get_update_auto_download(&self) -> bool {
            self.auto_download.lock().unwrap().is_some()
        }

        fn get_update_auto_download(&self) -> Option<Result<bool, String>> {
            self.auto_download.lock().unwrap().clone()
        }

        fn has_set_update_auto_download(&self) -> bool {
            self.has_set_auto.load(Ordering::SeqCst)
        }

        fn set_update_auto_download(&self, enabled: bool) -> Option<Result<(), String>> {
            *self.last_auto.lock().unwrap() = Some(enabled);
            if self.has_set_auto.load(Ordering::SeqCst) {
                self.set_auto.lock().unwrap().clone()
            } else {
                None
            }
        }
    }

    struct RecordingTracker {
        events: Mutex<Vec<(String, Option<Value>)>>,
    }

    impl ProductTracker for RecordingTracker {
        fn track(&self, event: &str, payload: Option<&Value>) {
            self.events
                .lock()
                .unwrap()
                .push((event.to_string(), payload.cloned()));
        }
    }

    fn storage_with(skipped: Option<&str>) -> SharedUpdateStorage {
        let mut memory = MemoryUpdateStorage::new();
        if let Some(version) = skipped {
            memory
                .set_item(UPDATE_SKIPPED_VERSION_KEY, version)
                .unwrap();
        }
        Arc::new(Mutex::new(Box::new(memory) as Box<dyn UpdateStringStorage>))
    }

    #[core::prelude::v1::test]
    fn subscribes_and_falls_back_to_initial_status() {
        let available = UpdateStatus {
            state: UpdateState::Available,
            version: Some("1.2.0".into()),
            ..Default::default()
        };
        let bridge = Arc::new(MockBridge::new(available.clone()));
        let storage = storage_with(Some("1.2.0"));
        let tracker = create_update_tracker_with_storage(Some(bridge.clone()), storage.clone());
        // Stored skipped version hides the initial available status.
        assert!(!tracker.visible_value());
        assert_eq!(tracker.status_value(), available);
        assert!(tracker.can_check == false);

        bridge.push(UpdateStatus {
            state: UpdateState::Downloading,
            percent: Some(40.0),
            ..Default::default()
        });
        assert!(tracker.visible_value());
        assert_eq!(tracker.status_value().state, UpdateState::Downloading);
        // Once pushed, later getUpdateStatus resolution is ignored.
        *bridge.get_status.lock().unwrap() = Ok(UpdateStatus::idle());
        assert_eq!(tracker.status_value().state, UpdateState::Downloading);

        // Skipping persists and hides; reopening clears storage and opens dialog.
        bridge.push(available.clone());
        tracker.skip_version();
        assert_eq!(tracker.skipped_version_value().as_deref(), Some("1.2.0"));
        assert!(!tracker.visible_value());
        assert_eq!(
            storage_get(&storage, UPDATE_SKIPPED_VERSION_KEY).as_deref(),
            Some("1.2.0")
        );
        tracker.open_dialog();
        assert!(tracker.dialog_open_value());
        assert_eq!(tracker.skipped_version_value(), None);
        assert_eq!(storage_get(&storage, UPDATE_SKIPPED_VERSION_KEY), None);
        assert!(tracker.visible_value());
    }

    #[core::prelude::v1::test]
    fn checks_downloads_installs_and_tracks_auto_download() {
        let _tracker_guard =
            crate::packages::app_client::src::contracts::product_tracker_test_lock();
        let bridge = Arc::new(MockBridge::new(UpdateStatus::idle()));
        bridge.has_check.store(true, Ordering::SeqCst);
        *bridge.check.lock().unwrap() = Some(Ok(UpdateCheckResult::Available {
            version: Some("2.0.0".into()),
        }));
        bridge.has_set_auto.store(true, Ordering::SeqCst);
        *bridge.auto_download.lock().unwrap() = Some(Ok(false));
        *bridge.set_auto.lock().unwrap() = Some(Ok(()));
        let storage = storage_with(Some("2.0.0"));
        let tracker = create_update_tracker_with_storage(Some(bridge.clone()), storage);

        assert!(tracker.can_check);
        assert!(tracker.can_toggle_auto_download);
        assert!(!tracker.auto_download_value());
        let result = tracker.check_and_open();
        assert_eq!(
            result,
            UpdateCheckResult::Available {
                version: Some("2.0.0".into())
            }
        );
        // Available result clears a matching skipped version and opens dialog.
        assert!(tracker.dialog_open_value());
        assert_eq!(tracker.skipped_version_value(), None);

        tracker.download();
        tracker.download();
        assert_eq!(bridge.downloads.load(Ordering::SeqCst), 2);
        assert_eq!(tracker.install(), Ok(()));
        assert_eq!(bridge.installs.load(Ordering::SeqCst), 1);

        let recorder = Arc::new(RecordingTracker {
            events: Mutex::new(vec![]),
        });
        set_product_tracker(recorder.clone());
        tracker.set_auto_download(true, "settings");
        assert!(tracker.auto_download_value());
        assert_eq!(*bridge.last_auto.lock().unwrap(), Some(true));
        let events = recorder.events.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, "settings_changed");
        assert_eq!(
            events[0].1,
            Some(serde_json::json!({
                "key": "update-auto-download",
                "value": "on",
                "source_panel": "settings",
            }))
        );
        drop(events);
        set_product_tracker(noop_product_tracker());
    }

    #[core::prelude::v1::test]
    fn maps_bridge_failures_and_unsupported_bridge() {
        let bridge = Arc::new(MockBridge::new(UpdateStatus::idle()));
        bridge.has_check.store(true, Ordering::SeqCst);
        *bridge.check.lock().unwrap() = Some(Err("offline".into()));
        let tracker = create_update_tracker_with_storage(Some(bridge), storage_with(None));
        assert_eq!(
            tracker.check(),
            UpdateCheckResult::Error {
                message: "bridge call failed".into()
            }
        );
        let none = create_update_tracker_with_storage(None, storage_with(None));
        assert_eq!(none.check(), UpdateCheckResult::Unsupported);
        assert!(!none.can_check);
        assert_eq!(none.install(), Ok(()));
        none.download();
    }
}
