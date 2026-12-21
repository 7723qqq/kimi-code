//! Port of `packages/app-components/src/chat/TurnFold.vue` (437 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/TurnFold.vue";
pub const TS_LINES: usize = 437;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub mobile: bool,
    pub streamingTailIndex: Value,
    pub activityRunTailIndex: Value,
    pub live: bool,
    pub parked: bool,
    pub seedMs: f64,
    pub createdMs: f64,
    pub endedMs: f64,
    pub durationMs: f64,
    pub resolveFilePath: Value,
    pub resolveImage: Value,
}
