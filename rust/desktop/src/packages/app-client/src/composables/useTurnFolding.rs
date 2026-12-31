//! Port of `packages/app-client/src/composables/useTurnFolding.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useTurnFolding.ts";
pub const TS_LINES: usize = 36;
pub const KEY_TURN_FOLDING: &str = "kimi-web.turn-folding";

fn storage_get<F: Fn(&str) -> Option<String>>(read: F, key: &str) -> Option<String> {
    read(key)
}

fn storage_set<F: FnMut(&str, &str)>(mut write: F, key: &str, value: &str) {
    write(key, value);
}

pub fn use_turn_folding() -> bool {
    turn_folding()
}

pub fn load_turn_folding(stored: Option<&str>) -> bool {
    stored == Some("1")
}

static TURN_FOLDING: OnceLock<Mutex<bool>> = OnceLock::new();

pub fn turn_folding() -> bool {
    *TURN_FOLDING.get_or_init(|| Mutex::new(load_turn_folding(None))).lock().unwrap()
}

pub fn set_turn_folding(on: bool) -> String {
    *TURN_FOLDING.get_or_init(|| Mutex::new(false)).lock().unwrap() = on;
    if on { "1".to_string() } else { "0".to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defaults_off_and_only_one_enables() {
        assert!(!load_turn_folding(None));
        assert!(load_turn_folding(Some("1")));
        assert!(!load_turn_folding(Some("0")));
        assert_eq!(set_turn_folding(true), "1");
        assert!(turn_folding());
        set_turn_folding(false);
        assert!(!turn_folding());
    }
}