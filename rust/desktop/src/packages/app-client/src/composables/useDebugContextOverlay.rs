//! Port of `packages/app-client/src/composables/useDebugContextOverlay.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::safe_storage::{
    safe_get_string, safe_remove, safe_set_string, StringStorage,
};
use crate::packages::app_core::src::lib::storage::STORAGE_KEY_DEBUG_CONTEXT_HIDDEN;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useDebugContextOverlay.ts";
pub const TS_LINES: usize = 31;

pub const TS_FUNCTIONS: &[&str] = &["useDebugContextOverlay"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugContextOverlay {
    context_visible: bool,
}

impl Default for DebugContextOverlay {
    fn default() -> Self {
        Self::new(None)
    }
}

impl DebugContextOverlay {
    pub fn new(storage: Option<&dyn StringStorage>) -> Self {
        let visible = match storage {
            Some(storage) => safe_get_string(storage, STORAGE_KEY_DEBUG_CONTEXT_HIDDEN).as_deref() != Some("1"),
            None => true,
        };
        Self { context_visible: visible }
    }

    pub fn debug_context_visible(&self) -> bool {
        self.context_visible
    }

    pub fn show_debug_context(&self, debug_mode_enabled: bool) -> bool {
        debug_mode_enabled && self.context_visible
    }

    pub fn set_debug_context_visible(&mut self, storage: &mut dyn StringStorage, visible: bool) -> bool {
        if self.context_visible == visible {
            return false;
        }
        if visible {
            safe_remove(storage, STORAGE_KEY_DEBUG_CONTEXT_HIDDEN);
        } else {
            safe_set_string(storage, STORAGE_KEY_DEBUG_CONTEXT_HIDDEN, "1");
        }
        self.context_visible = visible;
        true
    }

    pub fn toggle_debug_context(&mut self, storage: &mut dyn StringStorage) -> bool {
        self.set_debug_context_visible(storage, !self.context_visible)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[core::prelude::v1::test]
    fn persists_hidden_flag_and_computes_visibility() {
        let mut storage = Mem::default();
        let mut overlay = DebugContextOverlay::new(Some(&storage));
        assert!(overlay.debug_context_visible());
        assert!(overlay.show_debug_context(true));
        assert!(!overlay.show_debug_context(false));
        assert!(overlay.toggle_debug_context(&mut storage));
        assert_eq!(storage.0.get(STORAGE_KEY_DEBUG_CONTEXT_HIDDEN).map(String::as_str), Some("1"));
        assert!(!overlay.set_debug_context_visible(&mut storage, false));
        let reloaded = DebugContextOverlay::new(Some(&storage));
        assert!(!reloaded.debug_context_visible());
        assert!(!reloaded.show_debug_context(true));
        let mut overlay = reloaded;
        assert!(overlay.toggle_debug_context(&mut storage));
        assert!(!storage.0.contains_key(STORAGE_KEY_DEBUG_CONTEXT_HIDDEN));
    }
}
