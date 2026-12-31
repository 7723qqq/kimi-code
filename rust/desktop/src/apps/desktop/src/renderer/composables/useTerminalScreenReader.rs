//! Port of `apps/desktop/src/renderer/composables/useTerminalScreenReader.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::atomic::{AtomicBool, Ordering};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useTerminalScreenReader.ts";
pub const TS_LINES: usize = 32;
pub const KEY_TERMINAL_SCREEN_READER: &str = "kimi-web.terminal-screen-reader";

static TERMINAL_SCREEN_READER: AtomicBool = AtomicBool::new(false);

pub fn load_terminal_screen_reader(stored: Option<&str>) -> bool {
    init_terminal_screen_reader(stored)
}

pub fn use_terminal_screen_reader() -> bool {
    terminal_screen_reader_value()
}

pub fn terminal_screen_reader_value() -> bool {
    TERMINAL_SCREEN_READER.load(Ordering::SeqCst)
}

pub fn init_terminal_screen_reader(stored: Option<&str>) -> bool {
    let on = stored == Some("1");
    TERMINAL_SCREEN_READER.store(on, Ordering::SeqCst);
    on
}

pub fn set_terminal_screen_reader(store: &impl Fn(&str, &str) -> bool, on: bool) {
    TERMINAL_SCREEN_READER.store(on, Ordering::SeqCst);
    let _ = store(KEY_TERMINAL_SCREEN_READER, if on { "1" } else { "0" });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[core::prelude::v1::test]
    fn tracks_and_swallows_storage_errors() {
        assert!(!init_terminal_screen_reader(None));
        assert!(!terminal_screen_reader_value());
        let stored = RefCell::new(Vec::new());
        set_terminal_screen_reader(&|k: &str, v: &str| { stored.borrow_mut().push((k.to_string(), v.to_string())); true }, true);
        assert!(terminal_screen_reader_value());
        assert_eq!(stored.borrow()[0], ("kimi-web.terminal-screen-reader".to_string(), "1".to_string()));
        set_terminal_screen_reader(&|_, _| false, false);
        assert!(!terminal_screen_reader_value());
    }
}