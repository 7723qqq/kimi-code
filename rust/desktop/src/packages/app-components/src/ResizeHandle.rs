//! Port of `packages/app-components/src/ResizeHandle.vue` (95 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/ResizeHandle.vue";
pub const TS_LINES: usize = 95;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub storageKey: String,
    pub defaultWidth: f64,
    pub min: f64,
    pub max: f64,
    pub reverse: bool,
    pub ariaLabel: String,
    pub applyLive: Value,
}
