//! Port of `packages/app-client/src/composables/useCacheHintPreference.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::atomic::{AtomicBool, Ordering};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useCacheHintPreference.ts";
pub const TS_LINES: usize = 26;
pub const KEY_CACHE_HINT: &str = "kimi-web.cache-expiry-hint";

static CACHE_HINT_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn cache_hint_from_storage(value: Option<&str>) -> bool {
    value != Some("0")
}

pub fn init_cache_hint(stored: Option<&str>) -> bool {
    let v = cache_hint_from_storage(stored);
    CACHE_HINT_ENABLED.store(v, Ordering::SeqCst);
    v
}

pub fn set_cache_hint_enabled(on: bool, store: &impl Fn(&str, &str)) -> bool {
    CACHE_HINT_ENABLED.store(on, Ordering::SeqCst);
    store(KEY_CACHE_HINT, if on { "1" } else { "0" });
    on
}

pub fn handle_cache_hint_storage(key: Option<&str>, new_value: Option<&str>) -> bool {
    if key != Some(KEY_CACHE_HINT) {
        return false;
    }
    let v = cache_hint_from_storage(new_value);
    CACHE_HINT_ENABLED.store(v, Ordering::SeqCst);
    true
}

pub fn cache_hint_enabled() -> bool {
    CACHE_HINT_ENABLED.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defaults_enabled_and_persists() {
        assert!(init_cache_hint(None));
        let stored = std::cell::RefCell::new(Vec::<(String, String)>::new());
        set_cache_hint_enabled(false, &|k, v| stored.borrow_mut().push((k.into(), v.into())));
        assert!(!cache_hint_enabled());
        assert_eq!(stored.borrow()[0], ("kimi-web.cache-expiry-hint".to_string(), "0".to_string()));
        assert!(handle_cache_hint_storage(Some(KEY_CACHE_HINT), Some("1")));
        assert!(cache_hint_enabled());
        assert!(!handle_cache_hint_storage(Some("other"), Some("1")));
    }
}