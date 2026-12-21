//! Port of `packages/app-client/src/composables/useInlineSlashTrigger.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::atomic::{AtomicBool, Ordering};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useInlineSlashTrigger.ts";
pub const TS_LINES: usize = 30;
pub const KEY_INLINE_SLASH_TRIGGER: &str = "kimi-web.inline-slash-trigger";

static INLINE_SLASH_TRIGGER: AtomicBool = AtomicBool::new(true);

pub fn parse_inline_slash_trigger(raw: Option<&str>) -> bool {
    raw != Some("0")
}

pub fn init_inline_slash_trigger(stored: Option<&str>) -> bool {
    let v = parse_inline_slash_trigger(stored);
    INLINE_SLASH_TRIGGER.store(v, Ordering::SeqCst);
    v
}

pub fn set_inline_slash_trigger(on: bool, store: &impl Fn(&str, &str)) -> bool {
    INLINE_SLASH_TRIGGER.store(on, Ordering::SeqCst);
    store(KEY_INLINE_SLASH_TRIGGER, if on { "1" } else { "0" });
    on
}

pub fn handle_inline_slash_storage(key: Option<&str>, new_value: Option<&str>) -> bool {
    if key != Some(KEY_INLINE_SLASH_TRIGGER) {
        return false;
    }
    INLINE_SLASH_TRIGGER.store(parse_inline_slash_trigger(new_value), Ordering::SeqCst);
    true
}

pub fn inline_slash_trigger() -> bool {
    INLINE_SLASH_TRIGGER.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_defaults_and_updates() {
        assert!(parse_inline_slash_trigger(None));
        assert!(!parse_inline_slash_trigger(Some("0")));
        assert!(init_inline_slash_trigger(Some("0")) == false);
        let stored = std::cell::RefCell::new(Vec::<(String, String)>::new());
        set_inline_slash_trigger(true, &|k, v| stored.borrow_mut().push((k.into(), v.into())));
        assert!(inline_slash_trigger());
        assert_eq!(stored.borrow()[0].1, "1");
        assert!(handle_inline_slash_storage(Some(KEY_INLINE_SLASH_TRIGGER), Some("0")));
        assert!(!inline_slash_trigger());
    }
}