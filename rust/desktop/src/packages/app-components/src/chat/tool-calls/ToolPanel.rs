//! Port of `packages/app-components/src/chat/tool-calls/ToolPanel.vue` (133 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/ToolPanel.vue";
pub const TS_LINES: usize = 133;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub title: String,
    pub meta: String,
    pub copyText: String,
    pub flush: bool,
    pub scroll: bool,
    pub compact: bool,
}
