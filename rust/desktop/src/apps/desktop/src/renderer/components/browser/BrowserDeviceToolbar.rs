//! Port of `apps/desktop/src/renderer/components/browser/BrowserDeviceToolbar.vue` (483 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser/BrowserDeviceToolbar.vue";
pub const TS_LINES: usize = 483;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub browserId: String,
    pub device: Value,
    pub background: String,
    pub updateDeviceMode: Value,
}
