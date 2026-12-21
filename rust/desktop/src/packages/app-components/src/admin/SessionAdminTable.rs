//! Port of `packages/app-components/src/admin/SessionAdminTable.vue` (555 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/admin/SessionAdminTable.vue";
pub const TS_LINES: usize = 555;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub total: f64,
    pub loading: bool,
    pub workspaces: Vec<Value>,
    pub batchRunning: Value,
}
