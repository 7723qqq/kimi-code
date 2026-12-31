//! Port of `packages/app-client/src/composables/useOnboarding.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::safe_storage::StringStorage;
use crate::packages::app_core::src::lib::storage::{load_onboarded, save_onboarded};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useOnboarding.ts";
pub const TS_LINES: usize = 39;

pub const TS_FUNCTIONS: &[&str] = &["useOnboarding"];

pub const ONBOARDED_QUERY_KEY: &str = "kimi_onboarded";

pub fn read_injected_onboarded(search: Option<&str>) -> bool {
    let Some(search) = search else { return false };
    let raw = search.strip_prefix('?').unwrap_or(search);
    raw.split('&')
        .any(|pair| pair == "kimi_onboarded=1")
        && raw
            .split('&')
            .any(|pair| pair.split_once('=') == Some((ONBOARDED_QUERY_KEY, "1")))
}

pub trait OnboardingDesktopBridge {
    fn set_onboarded(&mut self);
}

#[derive(Clone, Debug)]
pub struct DesktopOnboardingBridge {
    pub ui_state_path: std::path::PathBuf,
}

impl Default for DesktopOnboardingBridge {
    fn default() -> Self {
        Self {
            ui_state_path: crate::apps::desktop::src::main::app::ui_state::default_ui_state_file(),
        }
    }
}

impl OnboardingDesktopBridge for DesktopOnboardingBridge {
    fn set_onboarded(&mut self) {
        crate::apps::desktop::src::main::app::ui_state::mark_onboarded(&self.ui_state_path);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnboardingController {
    injected_onboarded: bool,
    onboarded: bool,
}

impl OnboardingController {
    pub fn new(storage: &dyn StringStorage, search: Option<&str>) -> Self {
        let injected_onboarded = read_injected_onboarded(search);
        let onboarded = injected_onboarded || load_onboarded(storage, None);
        Self { injected_onboarded, onboarded }
    }

    pub fn injected_onboarded(&self) -> bool {
        self.injected_onboarded
    }

    pub fn onboarded(&self) -> bool {
        self.onboarded
    }

    pub fn reload_onboarded(&mut self, storage: &dyn StringStorage) {
        self.onboarded = self.injected_onboarded || load_onboarded(storage, None);
    }

    pub fn set_onboarded(
        &mut self,
        storage: &mut dyn StringStorage,
        done: bool,
        bridge: Option<&mut dyn OnboardingDesktopBridge>,
    ) {
        self.onboarded = done;
        save_onboarded(storage, None, done);
        if done {
            if let Some(bridge) = bridge {
                bridge.set_onboarded();
            }
        }
    }

    /// Mirrors `followOnboarding`: writes `onboarded=1` when the injected
    /// state is not persisted yet, and returns a reload callback driven by
    /// `uiPreferences.onChange` for the onboarding key.
    pub fn prepare_follow_onboarding(&mut self, storage: &mut dyn StringStorage) {
        if self.injected_onboarded && !load_onboarded(storage, None) {
            save_onboarded(storage, None, true);
        }
    }

    pub fn on_ui_preferences_changed(
        &mut self,
        changed_keys: &[String],
        storage: &dyn StringStorage,
    ) -> bool {
        let watching = crate::packages::app_core::src::lib::ui_preferences::UI_PREF_KEY_ONBOARDING_COMPLETED;
        if changed_keys.iter().any(|key| key == watching) {
            self.reload_onboarded(storage);
            true
        } else {
            false
        }
    }
}

pub fn create_onboarding(storage: &dyn StringStorage, search: Option<&str>) -> OnboardingController {
    OnboardingController::new(storage, search)
}

pub fn use_onboarding(storage: &dyn StringStorage, search: Option<&str>) -> OnboardingController {
    create_onboarding(storage, search)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::storage::STORAGE_KEY_ONBOARDED;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Mem(HashMap<String, String>);
    impl StringStorage for Mem {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.0.get(key).cloned())
        }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            self.0.insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            self.0.remove(key);
            Ok(())
        }
    }

    #[derive(Default)]
    struct Bridge {
        calls: usize,
    }
    impl OnboardingDesktopBridge for Bridge {
        fn set_onboarded(&mut self) {
            self.calls += 1;
        }
    }

    #[core::prelude::v1::test]
    fn reads_query_and_persists_onboarding() {
        assert!(!read_injected_onboarded(None));
        assert!(!read_injected_onboarded(Some("?kimi_onboarded=0")));
        assert!(read_injected_onboarded(Some("?a=1&kimi_onboarded=1")));
        assert!(!read_injected_onboarded(Some("?kimi_onboarded=10")));

        let mut storage = Mem::default();
        let mut bridge = Bridge::default();
        let mut controller = OnboardingController::new(&storage, Some("?kimi_onboarded=1"));
        assert!(controller.onboarded());
        controller.prepare_follow_onboarding(&mut storage);
        assert_eq!(storage.0.get(STORAGE_KEY_ONBOARDED).map(String::as_str), Some("1"));
        controller.set_onboarded(&mut storage, false, Some(&mut bridge));
        assert!(!controller.onboarded());
        assert_eq!(storage.0.get(STORAGE_KEY_ONBOARDED).map(String::as_str), Some("0"));
        assert_eq!(bridge.calls, 0);
        controller.set_onboarded(&mut storage, true, Some(&mut bridge));
        assert!(controller.onboarded());
        assert_eq!(bridge.calls, 1);

        let mut controller = OnboardingController::new(&storage, None);
        assert!(controller.onboarded());
        let changed = vec![crate::packages::app_core::src::lib::ui_preferences::UI_PREF_KEY_ONBOARDING_COMPLETED.to_string()];
        storage.0.insert(STORAGE_KEY_ONBOARDED.into(), "0".into());
        assert!(controller.on_ui_preferences_changed(&changed, &storage));
        assert!(!controller.onboarded());
        assert!(!controller.on_ui_preferences_changed(&["other".to_string()], &storage));
    }
}
