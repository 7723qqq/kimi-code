//! Port of `packages/app-components/src/admin/SessionAdminView.vue` (276 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/admin/SessionAdminView.vue";
pub const TS_LINES: usize = 276;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("TimePreset", "type"),
];

pub type TimePreset = String;
pub const TIME_PRESET_VALUES: &[&str] = &["all", "3d", "7d", "30d"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub batchRunning: Value,
}
