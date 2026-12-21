//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserTable.vue` (92 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserTable.vue";
pub const TS_LINES: usize = 92;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserTableCell", "type"),
];

pub type BrowserTableCell = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub columns: Vec<Vec<Value>>,
}
