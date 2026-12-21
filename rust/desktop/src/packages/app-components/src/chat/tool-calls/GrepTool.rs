//! Port of `packages/app-components/src/chat/tool-calls/GrepTool.vue` (130 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/GrepTool.vue";
pub const TS_LINES: usize = 130;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GrepMatch {
    pub path: String,
    pub line: f64,
    pub text: String,
}
