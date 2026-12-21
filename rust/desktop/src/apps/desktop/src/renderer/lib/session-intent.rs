//! Port of `apps/desktop/src/renderer/lib/session-intent.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::sync::Mutex;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/session-intent.ts";
pub const TS_LINES: usize = 14;

pub const TS_FUNCTIONS: &[&str] = &["setSessionIntent", "consumeSessionIntent"];

static PENDING_SOURCE: Mutex<Option<String>> = Mutex::new(None);

pub fn set_session_intent(source: &str) {
    *PENDING_SOURCE.lock().unwrap() = Some(source.to_string());
}

pub fn consume_session_intent(fallback: &str) -> String {
    let pending = PENDING_SOURCE.lock().unwrap().take();
    pending.unwrap_or_else(|| fallback.to_string())
}

#[cfg(test)]
mod tests {
    use super::{consume_session_intent, set_session_intent};

    #[test]
    fn consumes_once_then_uses_fallback() {
        let _ = consume_session_intent("x");
        assert_eq!(consume_session_intent("fallback"), "fallback");
        set_session_intent("manual");
        assert_eq!(consume_session_intent("fallback"), "manual");
        assert_eq!(consume_session_intent("fallback"), "fallback");
    }
}