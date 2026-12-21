//! Port of `packages/app-core/src/composables/useSessionMentions.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::atomic::{AtomicBool, Ordering};

pub const TS_SOURCE: &str = "packages/app-core/src/composables/useSessionMentions.ts";
pub const TS_LINES: usize = 15;
pub const STORAGE_KEY_SESSION_MENTIONS: &str = "kimi-web.session-mentions";

static SESSION_MENTIONS: AtomicBool = AtomicBool::new(false);

pub fn session_mentions_from_storage(value: Option<&str>) -> bool {
    value == Some("1")
}

pub fn set_session_mentions(on: bool) {
    SESSION_MENTIONS.store(on, Ordering::SeqCst);
}

pub fn session_mentions() -> bool {
    SESSION_MENTIONS.load(Ordering::SeqCst)
}

pub fn init_session_mentions(stored: Option<&str>) -> bool {
    let v = session_mentions_from_storage(stored);
    SESSION_MENTIONS.store(v, Ordering::SeqCst);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reads_flag_and_sets() {
        assert!(!session_mentions_from_storage(None));
        assert!(init_session_mentions(Some("1")));
        assert!(session_mentions());
        set_session_mentions(false);
        assert!(!session_mentions());
    }
}