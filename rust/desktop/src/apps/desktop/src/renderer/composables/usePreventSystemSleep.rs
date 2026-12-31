//! Port of `apps/desktop/src/renderer/composables/usePreventSystemSleep.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::prevent_sleep::{PreventSleepState, SleepPreventionMode};
use std::sync::Arc;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/usePreventSystemSleep.ts";
pub const TS_LINES: usize = 91;

pub trait PreventSleepBridge {
    fn get_prevent_sleep_state(&mut self) -> Result<PreventSleepState, String>;
    fn set_prevent_system_sleep(&mut self, mode: SleepPreventionMode) -> Result<PreventSleepState, String>;
    fn set_prevent_lid_sleep(&mut self, enabled: bool) -> Result<PreventSleepState, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreventSystemSleepModel {
    pub prevent_sleep_state: PreventSleepState,
    pub lid_sleep_stopped: bool,
}

fn bridge(available: bool) -> bool {
    available
}

pub fn use_prevent_system_sleep(
    b: Option<Arc<std::sync::Mutex<dyn PreventSleepBridge + Send + Sync>>>,
) -> PreventSystemSleepController {
    PreventSystemSleepController::new(b)
}

pub struct DesktopPreventSleepBridge {
    blocker: crate::apps::desktop::src::main::system::power_save_blocker::PowerSaveBlocker,
    pub state_file: std::path::PathBuf,
}

impl Default for DesktopPreventSleepBridge {
    fn default() -> Self {
        use crate::apps::desktop::src::main::app::ui_state;
        use crate::apps::desktop::src::main::system::power_save_blocker::{PowerSaveBlocker, SleepPreventionMode as BlockerMode};
        let state_file = ui_state::default_ui_state_file();
        let mut blocker = PowerSaveBlocker::new();
        let stored_mode = match ui_state::get_prevent_system_sleep(&state_file) {
            SleepPreventionMode::AllowSleep => BlockerMode::AllowSleep,
            SleepPreventionMode::PreventDisplaySleep => BlockerMode::PreventDisplaySleep,
            SleepPreventionMode::PreventAppSuspension => BlockerMode::PreventAppSuspension,
        };
        blocker.set_mode(stored_mode);
        Self { blocker, state_file }
    }
}

impl DesktopPreventSleepBridge {
    fn snapshot(&self) -> PreventSleepState {
        use crate::apps::desktop::src::main::app::ui_state;
        use crate::apps::desktop::src::main::system::power_save_blocker::SleepPreventionMode as BlockerMode;
        let mode = match self.blocker.get_mode() {
            BlockerMode::AllowSleep => SleepPreventionMode::AllowSleep,
            BlockerMode::PreventDisplaySleep => SleepPreventionMode::PreventDisplaySleep,
            BlockerMode::PreventAppSuspension => SleepPreventionMode::PreventAppSuspension,
        };
        let lid_supported =
            crate::apps::desktop::src::main::system::prevent_lid_sleep::detect_lid_supported();
        let prevent_lid_sleep = ui_state::get_prevent_lid_sleep(&self.state_file);
        PreventSleepState {
            system: mode,
            lid: prevent_lid_sleep,
            lid_supported,
            lid_needs_repair: None,
        }
    }
}

impl PreventSleepBridge for DesktopPreventSleepBridge {
    fn get_prevent_sleep_state(&mut self) -> Result<PreventSleepState, String> {
        Ok(self.snapshot())
    }

    fn set_prevent_system_sleep(&mut self, mode: SleepPreventionMode) -> Result<PreventSleepState, String> {
        use crate::apps::desktop::src::main::app::ui_state;
        use crate::apps::desktop::src::main::system::power_save_blocker::SleepPreventionMode as BlockerMode;
        let next = match mode {
            SleepPreventionMode::AllowSleep => BlockerMode::AllowSleep,
            SleepPreventionMode::PreventDisplaySleep => BlockerMode::PreventDisplaySleep,
            SleepPreventionMode::PreventAppSuspension => BlockerMode::PreventAppSuspension,
        };
        self.blocker.set_mode(next);
        ui_state::set_prevent_system_sleep(mode, &self.state_file);
        Ok(self.snapshot())
    }

    fn set_prevent_lid_sleep(&mut self, enabled: bool) -> Result<PreventSleepState, String> {
        crate::apps::desktop::src::main::app::ui_state::set_prevent_lid_sleep(enabled, &self.state_file);
        Ok(self.snapshot())
    }
}

pub struct PreventSystemSleepController {
    bridge: Option<Arc<std::sync::Mutex<dyn PreventSleepBridge + Send + Sync>>>,
    state: PreventSleepState,
    lid_sleep_stopped: bool,
    revision: u64,
    disposed: bool,
    querying: bool,
    mutations: u32,
    mounted: bool,
    timer_active: bool,
}

impl Default for PreventSleepState {
    fn default() -> Self {
        Self { system: SleepPreventionMode::AllowSleep, lid: false, lid_supported: false, lid_needs_repair: None }
    }
}

impl PreventSystemSleepController {
    pub fn new(bridge: Option<Arc<std::sync::Mutex<dyn PreventSleepBridge + Send + Sync>>>) -> Self {
        Self { bridge, state: PreventSleepState::default(), lid_sleep_stopped: false, revision: 0, disposed: false, querying: false, mutations: 0, mounted: false, timer_active: false }
    }

    pub fn model(&self) -> PreventSystemSleepModel {
        PreventSystemSleepModel { prevent_sleep_state: self.state.clone(), lid_sleep_stopped: self.lid_sleep_stopped }
    }

    pub fn mounted(&mut self) {
        if self.bridge.is_none() { return; }
        self.mounted = true;
        self.refresh();
        self.timer_active = true;
    }

    pub fn tick(&mut self) {
        if self.timer_active && self.mounted && !self.disposed {
            self.refresh();
        }
    }

    pub fn unmounted(&mut self) {
        self.disposed = true;
        self.timer_active = false;
    }

    pub fn refresh(&mut self) {
        let Some(bridge) = self.bridge.clone() else { return; };
        if self.querying || self.mutations > 0 { return; }
        let requested_revision = self.revision;
        self.querying = true;
        let result = bridge.lock().unwrap().get_prevent_sleep_state();
        self.querying = false;
        if let Ok(next) = result {
            if !self.disposed && requested_revision == self.revision {
                if self.state.lid && !next.lid {
                    self.lid_sleep_stopped = true;
                }
                self.state = next;
            }
        }
    }

    pub fn set_prevent_system_sleep(&mut self, mode: SleepPreventionMode) {
        let Some(bridge) = self.bridge.clone() else {
            self.state.system = mode;
            if mode == SleepPreventionMode::AllowSleep { self.state.lid = false; }
            return;
        };
        self.revision += 1;
        self.mutations += 1;
        let result = bridge.lock().unwrap().set_prevent_system_sleep(mode);
        self.mutations -= 1;
        if let Ok(next) = result { self.state = next; }
    }

    pub fn set_prevent_lid_sleep(&mut self, on: bool) {
        self.lid_sleep_stopped = false;
        let Some(bridge) = self.bridge.clone() else {
            self.state.lid = on;
            return;
        };
        self.revision += 1;
        self.mutations += 1;
        let result = bridge.lock().unwrap().set_prevent_lid_sleep(on);
        self.mutations -= 1;
        if let Ok(next) = result { self.state = next; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bridge { state: PreventSleepState, calls: usize, fail: bool }
    impl PreventSleepBridge for Bridge {
        fn get_prevent_sleep_state(&mut self) -> Result<PreventSleepState, String> {
            self.calls += 1;
            if self.fail { return Err("down".into()); }
            Ok(self.state.clone())
        }
        fn set_prevent_system_sleep(&mut self, mode: SleepPreventionMode) -> Result<PreventSleepState, String> {
            self.state.system = mode;
            if mode == SleepPreventionMode::AllowSleep { self.state.lid = false; }
            Ok(self.state.clone())
        }
        fn set_prevent_lid_sleep(&mut self, enabled: bool) -> Result<PreventSleepState, String> {
            self.state.lid = enabled;
            Ok(self.state.clone())
        }
    }

    #[core::prelude::v1::test]
    fn refreshes_repairs_and_falls_back_without_bridge() {
        let bridge = Arc::new(std::sync::Mutex::new(Bridge { state: PreventSleepState { system: SleepPreventionMode::PreventAppSuspension, lid: true, lid_supported: true, lid_needs_repair: Some(true) }, calls: 0, fail: false }));
        let mut ctrl = PreventSystemSleepController::new(Some(bridge.clone()));
        ctrl.mounted();
        assert_eq!(ctrl.model().prevent_sleep_state.system, SleepPreventionMode::PreventAppSuspension);
        assert_eq!(ctrl.model().prevent_sleep_state.lid_needs_repair, Some(true));
        bridge.lock().unwrap().state.lid = false;
        ctrl.tick();
        assert!(ctrl.model().lid_sleep_stopped);
        ctrl.set_prevent_lid_sleep(true);
        assert!(!ctrl.model().lid_sleep_stopped);
        assert!(ctrl.model().prevent_sleep_state.lid);
        ctrl.set_prevent_system_sleep(SleepPreventionMode::AllowSleep);
        assert!(!ctrl.model().prevent_sleep_state.lid);
        ctrl.unmounted();
        let before = bridge.lock().unwrap().calls;
        ctrl.tick();
        assert_eq!(bridge.lock().unwrap().calls, before);
        let mut fallback = PreventSystemSleepController::new(None);
        fallback.set_prevent_system_sleep(SleepPreventionMode::PreventDisplaySleep);
        assert_eq!(fallback.model().prevent_sleep_state.system, SleepPreventionMode::PreventDisplaySleep);
        let mut fail_bridge = Bridge { state: PreventSleepState::default(), calls: 0, fail: true };
        assert!(fail_bridge.get_prevent_sleep_state().is_err());
    }
}