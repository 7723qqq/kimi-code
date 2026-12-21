//! Port of `apps/desktop/src/renderer/uiPreferencesBoot.ts`.
#![allow(dead_code, unused_imports)]
use crate::prelude::*;
pub const TS_SOURCE: &str = "apps/desktop/src/renderer/uiPreferencesBoot.ts";
pub const TS_LINES: usize = 4;
pub fn boot_ui_preferences(server_key: &str, bind: &mut dyn FnMut(&str)) {
    bind(server_key);
}