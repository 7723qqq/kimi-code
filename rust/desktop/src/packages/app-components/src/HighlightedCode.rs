//! Port of `packages/app-components/src/HighlightedCode.vue` (484 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/HighlightedCode.vue";
pub const TS_LINES: usize = 484;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub code: Value,
    pub lines: Vec<Value>,
    pub path: String,
    pub lineNumbers: Value,
    pub framed: bool,
    pub fullTexts: Value,
    pub lineClass: Value,
    pub wrap: bool,
    pub boldWords: Vec<String>,
    pub virtualize: bool,
    pub targetLine: f64,
}
