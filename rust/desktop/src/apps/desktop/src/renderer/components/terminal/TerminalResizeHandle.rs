//! Port of `apps/desktop/src/renderer/components/terminal/TerminalResizeHandle.vue` (97 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/terminal/TerminalResizeHandle.vue";
pub const TS_LINES: usize = 97;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub storageKey: String,
    pub defaultHeight: f64,
    pub min: f64,
    pub max: f64,
    pub ariaLabel: String,
    pub applyLive: Value,
}
