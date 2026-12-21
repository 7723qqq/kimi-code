//! Port of `apps/desktop/src/renderer/inspector/ContextItemDialog.vue` (242 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/inspector/ContextItemDialog.vue";
pub const TS_LINES: usize = 242;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sessionId: String,
    pub item: Value,
    pub label: String,
    pub index: f64,
    pub total: f64,
}
