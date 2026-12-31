//! Port of `packages/app-client/src/composables/useActivityRunFolding.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useActivityRunFolding.ts";
pub const TS_LINES: usize = 36;
pub const KEY_ACTIVITY_RUN_FOLDING: &str = "kimi-web.activity-run-folding";

fn storage_get<F: Fn(&str) -> Option<String>>(read: F, key: &str) -> Option<String> {
    read(key)
}

fn storage_set<F: FnMut(&str, &str)>(mut write: F, key: &str, value: &str) {
    write(key, value);
}

pub fn use_activity_run_folding() -> bool {
    activity_run_folding()
}

pub fn load_activity_run_folding(stored: Option<&str>) -> bool {
    stored != Some("0")
}

static ACTIVITY_RUN_FOLDING: OnceLock<Mutex<bool>> = OnceLock::new();

pub fn activity_run_folding() -> bool {
    *ACTIVITY_RUN_FOLDING.get_or_init(|| Mutex::new(load_activity_run_folding(None))).lock().unwrap()
}

pub fn set_activity_run_folding(on: bool) -> String {
    *ACTIVITY_RUN_FOLDING.get_or_init(|| Mutex::new(true)).lock().unwrap() = on;
    if on { "1".to_string() } else { "0".to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defaults_on_and_only_zero_disables() {
        assert!(load_activity_run_folding(None));
        assert!(load_activity_run_folding(Some("1")));
        assert!(!load_activity_run_folding(Some("0")));
        assert_eq!(set_activity_run_folding(false), "0");
        assert!(!activity_run_folding());
        set_activity_run_folding(true);
        assert!(activity_run_folding());
    }
}