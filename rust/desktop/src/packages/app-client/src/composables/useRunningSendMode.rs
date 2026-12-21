//! Port of `packages/app-client/src/composables/useRunningSendMode.ts`.
//!
//! Runtime state is module-global in the TS source. `RunningSendModeController`
//! carries that state and persistence behind the same operations; the exported
//! free functions operate on the process-wide controller, while the controller
//! itself is constructible with an injected storage/preferences hook so the
//! watch/follow semantics can be exercised deterministically.

use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::{json, Map, Value};

use crate::prelude::*;

pub const UI_PREFERENCE_KEY_COMPOSER_RUNNING_SEND_MODE: &str = "composer.running_send_mode";
pub const UI_PREFERENCE_KEY_RUNNING_SEND_STEER_TIP_DISMISSED: &str =
    "notice.running_send_steer_tip_dismissed";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunningSendMode {
    Steer,
    Queue,
}

impl Default for RunningSendMode {
    fn default() -> Self {
        Self::Steer
    }
}

impl RunningSendMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Steer => "steer",
            Self::Queue => "queue",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "steer" => Some(Self::Steer),
            "queue" => Some(Self::Queue),
            _ => None,
        }
    }
}

pub trait RunningSendModeStorage: Send {
    fn load_mode(&self) -> Option<RunningSendMode>;
    fn save_mode(&mut self, mode: RunningSendMode);
    fn load_tip_seen_flag(&self) -> bool;
    fn mode_key_present(&self) -> bool;
    fn save_tip_seen(&mut self, seen: bool);
}

impl RunningSendModeStorage for FileRunningSendModeStorage {
    fn load_mode(&self) -> Option<RunningSendMode> {
        let value = read_prefs();
        value
            .get("runningSendMode")
            .and_then(Value::as_str)
            .and_then(RunningSendMode::parse)
    }

    fn save_mode(&mut self, mode: RunningSendMode) {
        write_prefs(&[("runningSendMode", json!(mode.as_str()))]);
    }

    fn load_tip_seen_flag(&self) -> bool {
        read_prefs()
            .get("runningSteerTipSeen")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn mode_key_present(&self) -> bool {
        read_prefs().get("runningSendMode").is_some()
    }

    fn save_tip_seen(&mut self, seen: bool) {
        write_prefs(&[("runningSteerTipSeen", json!(seen))]);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FileRunningSendModeStorage;

fn prefs_path() -> std::path::PathBuf {
    kimi_home().join("desktop-prefs.json")
}

fn read_prefs() -> Value {
    match std::fs::read_to_string(prefs_path()) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({})),
        Err(_) => json!({}),
    }
}

fn write_prefs(entries: &[(&str, Value)]) {
    let mut current = match read_prefs() {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    for (key, value) in entries {
        current.insert((*key).to_string(), value.clone());
    }
    let path = prefs_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(serialized) = serde_json::to_string_pretty(&Value::Object(current)) {
        let _ = std::fs::write(path, serialized);
    }
}

pub fn load_running_send_mode() -> RunningSendMode {
    load_running_send_mode_from(&FileRunningSendModeStorage).unwrap_or_default()
}

fn load_running_send_mode_from(storage: &dyn RunningSendModeStorage) -> Option<RunningSendMode> {
    storage.load_mode()
}

pub fn save_running_send_mode(mode: RunningSendMode) {
    save_running_send_mode_to(&mut FileRunningSendModeStorage, mode);
}

fn save_running_send_mode_to(storage: &mut dyn RunningSendModeStorage, mode: RunningSendMode) {
    storage.save_mode(mode);
}

pub fn load_running_send_steer_tip_seen() -> bool {
    load_running_send_steer_tip_seen_from(&FileRunningSendModeStorage)
}

fn load_running_send_steer_tip_seen_from(storage: &dyn RunningSendModeStorage) -> bool {
    storage.load_tip_seen_flag() || load_running_send_mode_from(storage).is_some()
}

pub fn save_running_send_steer_tip_seen(seen: bool) {
    save_running_send_steer_tip_seen_to(&mut FileRunningSendModeStorage, seen);
}

fn save_running_send_steer_tip_seen_to(storage: &mut dyn RunningSendModeStorage, seen: bool) {
    storage.save_tip_seen(seen);
}

pub struct RunningSendModeController {
    storage: Box<dyn RunningSendModeStorage>,
    running_send_mode: RunningSendMode,
    running_send_tip_visible: bool,
    running_send_tip_seen: bool,
    running_send_tip_pending: bool,
    live_synced: bool,
    sync_count: usize,
    follow_ui_preferences: bool,
}

impl RunningSendModeController {
    pub fn new(storage: Box<dyn RunningSendModeStorage>) -> Self {
        let mode = load_running_send_mode_from(storage.as_ref()).unwrap_or_default();
        let tip_seen = load_running_send_steer_tip_seen_from(storage.as_ref());
        Self {
            storage,
            running_send_mode: mode,
            running_send_tip_visible: false,
            running_send_tip_seen: tip_seen,
            running_send_tip_pending: false,
            live_synced: true,
            sync_count: 0,
            follow_ui_preferences: true,
        }
    }

    pub fn mode(&self) -> RunningSendMode {
        self.running_send_mode
    }

    pub fn tip_visible(&self) -> bool {
        self.running_send_tip_visible
    }

    pub fn tip_seen(&self) -> bool {
        self.running_send_tip_seen
    }

    pub fn tip_pending(&self) -> bool {
        self.running_send_tip_pending
    }

    pub fn live_synced(&self) -> bool {
        self.live_synced
    }

    pub fn sync_count(&self) -> usize {
        self.sync_count
    }

    pub fn sync_from_preferences(&mut self) {
        self.running_send_mode =
            load_running_send_mode_from(self.storage.as_ref()).unwrap_or_default();
        self.running_send_tip_seen = load_running_send_steer_tip_seen_from(self.storage.as_ref());
        if self.running_send_tip_seen {
            self.running_send_tip_pending = false;
        }
    }

    pub fn on_ui_preferences_changed(&mut self, keys: &[String]) {
        if !self.follow_ui_preferences {
            return;
        }
        let watched = keys.iter().any(|key| {
            key == UI_PREFERENCE_KEY_COMPOSER_RUNNING_SEND_MODE
                || key == UI_PREFERENCE_KEY_RUNNING_SEND_STEER_TIP_DISMISSED
        });
        if watched {
            self.sync_count += 1;
            self.sync_from_preferences();
        }
    }

    pub fn set_live_synced(&mut self, synced: bool) {
        if synced == self.live_synced {
            return;
        }
        self.live_synced = synced;
        if !synced {
            return;
        }
        self.sync_from_preferences();
        if self.running_send_tip_pending && !self.running_send_tip_seen {
            self.show_running_send_tip();
        }
    }

    fn show_running_send_tip(&mut self) {
        self.running_send_tip_pending = false;
        self.running_send_tip_seen = true;
        self.running_send_tip_visible = true;
        save_running_send_steer_tip_seen_to(self.storage.as_mut(), true);
    }

    pub fn set_running_send_mode(&mut self, mode: RunningSendMode) {
        self.running_send_mode = mode;
        self.running_send_tip_seen = true;
        self.running_send_tip_pending = false;
        self.running_send_tip_visible = false;
        save_running_send_mode_to(self.storage.as_mut(), mode);
        save_running_send_steer_tip_seen_to(self.storage.as_mut(), true);
    }

    pub fn note_default_running_steer_triggered(&mut self) {
        if self.running_send_tip_seen || self.running_send_tip_pending {
            return;
        }
        if !self.live_synced {
            self.running_send_tip_pending = true;
            return;
        }
        if load_running_send_steer_tip_seen_from(self.storage.as_ref()) {
            self.running_send_tip_seen = true;
            return;
        }
        self.show_running_send_tip();
    }

    pub fn dismiss_running_send_tip(&mut self) {
        self.running_send_tip_seen = true;
        self.running_send_tip_pending = false;
        self.running_send_tip_visible = false;
        save_running_send_steer_tip_seen_to(self.storage.as_mut(), true);
    }
}

fn global_controller() -> &'static Mutex<RunningSendModeController> {
    static GLOBAL: OnceLock<Mutex<RunningSendModeController>> = OnceLock::new();
    GLOBAL.get_or_init(|| {
        Mutex::new(RunningSendModeController::new(Box::new(FileRunningSendModeStorage)))
    })
}

fn global_lock() -> MutexGuard<'static, RunningSendModeController> {
    global_controller().lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunningSendModeHandle {
    pub running_send_mode: RunningSendMode,
    pub running_send_tip_visible: bool,
}

pub fn running_send_mode() -> RunningSendMode {
    global_lock().mode()
}

pub fn running_send_tip_visible() -> bool {
    global_lock().tip_visible()
}

pub fn set_running_send_mode(mode: RunningSendMode) {
    global_lock().set_running_send_mode(mode);
}

pub fn note_default_running_steer_triggered() {
    global_lock().note_default_running_steer_triggered();
}

pub fn dismiss_running_send_tip() {
    global_lock().dismiss_running_send_tip();
}

pub fn use_running_send_mode() -> RunningSendModeHandle {
    let guard = global_lock();
    RunningSendModeHandle {
        running_send_mode: guard.mode(),
        running_send_tip_visible: guard.tip_visible(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct MemoryStorage {
        mode: Option<String>,
        tip: bool,
        writes: Vec<String>,
    }

    impl RunningSendModeStorage for MemoryStorage {
        fn load_mode(&self) -> Option<RunningSendMode> {
            self.mode.as_deref().and_then(RunningSendMode::parse)
        }
        fn save_mode(&mut self, mode: RunningSendMode) {
            self.mode = Some(mode.as_str().to_string());
            self.writes.push(format!("mode:{}", mode.as_str()));
        }
        fn load_tip_seen_flag(&self) -> bool {
            self.tip
        }
        fn mode_key_present(&self) -> bool {
            self.mode.is_some()
        }
        fn save_tip_seen(&mut self, seen: bool) {
            self.tip = seen;
            self.writes.push(format!("tip:{seen}"));
        }
    }

    fn controller(mode: Option<&str>, tip: bool) -> RunningSendModeController {
        RunningSendModeController::new(Box::new(MemoryStorage {
            mode: mode.map(str::to_string),
            tip,
            writes: Vec::new(),
        }))
    }

    #[core::prelude::v1::test]
    fn initial_mode_and_tip_seen_follow_storage() {
        let defaults = controller(None, false);
        assert_eq!(defaults.mode(), RunningSendMode::Steer);
        assert!(!defaults.tip_seen());
        assert!(!defaults.tip_visible());

        let queue = controller(Some("queue"), false);
        assert_eq!(queue.mode(), RunningSendMode::Queue);
        assert!(queue.tip_seen());

        let explicit_tip = controller(None, true);
        assert_eq!(explicit_tip.mode(), RunningSendMode::Steer);
        assert!(explicit_tip.tip_seen());
    }

    #[core::prelude::v1::test]
    fn triggering_tip_while_synced_shows_and_persists() {
        let mut c = controller(None, false);
        c.note_default_running_steer_triggered();
        assert!(c.tip_visible());
        assert!(c.tip_seen());
        assert!(!c.tip_pending());
        c.dismiss_running_send_tip();
        assert!(!c.tip_visible());
        assert!(c.tip_seen());
        c.note_default_running_steer_triggered();
        assert!(!c.tip_visible());
    }

    #[core::prelude::v1::test]
    fn unsynced_trigger_waits_until_live_sync_then_shows() {
        let mut c = controller(None, false);
        c.set_live_synced(false);
        c.note_default_running_steer_triggered();
        assert!(c.tip_pending());
        assert!(!c.tip_visible());
        // Another trigger while pending is ignored.
        c.note_default_running_steer_triggered();
        assert!(c.tip_pending());
        c.set_live_synced(true);
        assert!(c.tip_visible());
        assert!(!c.tip_pending());
        assert!(c.tip_seen());
    }

    #[core::prelude::v1::test]
    fn unsynced_pending_clears_if_preferences_already_saw_tip() {
        let mut c = controller(None, false);
        c.set_live_synced(false);
        c.note_default_running_steer_triggered();
        // Simulate persisted tip seen arriving while unsynced.
        c.storage.save_tip_seen(true);
        c.set_live_synced(true);
        assert!(!c.tip_visible());
        assert!(!c.tip_pending());
        assert!(c.tip_seen());
    }

    #[core::prelude::v1::test]
    fn set_mode_updates_state_persists_and_hides_tip() {
        let mut c = controller(None, false);
        c.note_default_running_steer_triggered();
        assert!(c.tip_visible());
        c.set_running_send_mode(RunningSendMode::Queue);
        assert_eq!(c.mode(), RunningSendMode::Queue);
        assert!(!c.tip_visible());
        assert!(c.tip_seen());
        assert!(!c.tip_pending());
        let storage = c.storage.as_ref() as *const dyn RunningSendModeStorage as *const MemoryStorage;
        unsafe {
            assert_eq!((*storage).mode.as_deref(), Some("queue"));
            assert!((*storage).tip);
        }
    }

    #[core::prelude::v1::test]
    fn preference_change_event_only_reloads_for_watched_keys() {
        let mut c = controller(Some("steer"), false);
        c.storage.save_mode(RunningSendMode::Queue);
        c.on_ui_preferences_changed(&["theme".to_string()]);
        assert_eq!(c.mode(), RunningSendMode::Steer);
        assert_eq!(c.sync_count(), 0);
        c.on_ui_preferences_changed(&[UI_PREFERENCE_KEY_COMPOSER_RUNNING_SEND_MODE.to_string()]);
        assert_eq!(c.mode(), RunningSendMode::Queue);
        assert_eq!(c.sync_count(), 1);
        assert!(c.tip_seen());
    }

    #[core::prelude::v1::test]
    fn handle_reflects_global_operations() {
        set_running_send_mode(RunningSendMode::Queue);
        let handle = use_running_send_mode();
        assert_eq!(handle.running_send_mode, RunningSendMode::Queue);
        assert!(!handle.running_send_tip_visible);
        set_running_send_mode(RunningSendMode::Steer);
        assert_eq!(running_send_mode(), RunningSendMode::Steer);
        dismiss_running_send_tip();
        assert!(!running_send_tip_visible());
    }
}
