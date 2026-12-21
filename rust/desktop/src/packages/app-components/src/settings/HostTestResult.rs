//! Port of `packages/app-components/src/settings/HostTestResult.vue` (113 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/HostTestResult.vue";
pub const TS_LINES: usize = 113;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub state: String,
    pub endpoint: String,
    pub failure: Value,
    pub reason: String,
    pub hint: String,
    pub detail: String,
}
