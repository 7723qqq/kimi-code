//! Port of `packages/app-client/src/composables/useExternalSessionSync.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::atomic::{AtomicBool, Ordering};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useExternalSessionSync.ts";
pub const TS_LINES: usize = 45;
pub const KEY_EXTERNAL_SESSION_SYNC: &str = "kimi-web.external-session-sync";

static ENABLED: AtomicBool = AtomicBool::new(true);

fn storage_get<F: Fn(&str) -> Option<String>>(read: F, key: &str) -> Option<String> {
    read(key)
}

fn storage_set<F: FnMut(&str, &str)>(mut write: F, key: &str, value: &str) {
    write(key, value);
}

pub fn use_external_session_sync() -> bool {
    external_session_sync_enabled()
}

pub fn load_external_session_sync(stored: Option<&str>) -> bool {
    stored != Some("0")
}

pub fn external_session_sync_enabled() -> bool {
    ENABLED.load(Ordering::SeqCst)
}

pub fn set_external_session_sync_enabled(enabled: bool) -> &'static str {
    ENABLED.store(enabled, Ordering::SeqCst);
    if enabled { "1" } else { "0" }
}

pub fn toggle_external_session_sync() -> bool {
    let next = !external_session_sync_enabled();
    set_external_session_sync_enabled(next);
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defaults_enabled_and_toggles() {
        assert!(load_external_session_sync(None));
        assert!(!load_external_session_sync(Some("0")));
        assert!(external_session_sync_enabled());
        assert!(!toggle_external_session_sync());
        assert_eq!(set_external_session_sync_enabled(true), "1");
        assert!(toggle_external_session_sync() == false);
    }
}