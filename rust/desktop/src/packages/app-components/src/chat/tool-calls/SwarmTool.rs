//! Port of `packages/app-components/src/chat/tool-calls/SwarmTool.vue` (561 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/SwarmTool.vue";
pub const TS_LINES: usize = 561;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("RowStatus", "type"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwarmInput {
    pub description: String,
    pub itemCount: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhaseCounts {
    pub completed: f64,
    pub working: f64,
    pub suspended: f64,
    pub queued: f64,
    pub failed: f64,
    pub cancelled: f64,
}
pub type RowStatus = String;
pub const ROW_STATUS_VALUES: &[&str] = &["running", "queued", "suspended", "error", "cancelled", "finished"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
}
