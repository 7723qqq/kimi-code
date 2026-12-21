//! Port of `packages/app-core/src/composables/useSidebarTabs.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::atomic::{AtomicBool, Ordering};

pub const TS_SOURCE: &str = "packages/app-core/src/composables/useSidebarTabs.ts";
pub const TS_LINES: usize = 15;
pub const STORAGE_KEY_SIDEBAR_MULTI_TAB: &str = "kimi-web.sidebar-multi-tab";

static SIDEBAR_TABS: AtomicBool = AtomicBool::new(false);

pub fn sidebar_tabs_from_storage(value: Option<&str>) -> bool {
    value == Some("1")
}

pub fn set_sidebar_tabs(on: bool) {
    SIDEBAR_TABS.store(on, Ordering::SeqCst);
}

pub fn sidebar_tabs() -> bool {
    SIDEBAR_TABS.load(Ordering::SeqCst)
}

pub fn init_sidebar_tabs(stored: Option<&str>) -> bool {
    let v = sidebar_tabs_from_storage(stored);
    SIDEBAR_TABS.store(v, Ordering::SeqCst);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reads_flag_and_sets() {
        assert!(!sidebar_tabs_from_storage(None));
        assert!(init_sidebar_tabs(Some("1")));
        set_sidebar_tabs(false);
        assert!(!sidebar_tabs());
    }
}