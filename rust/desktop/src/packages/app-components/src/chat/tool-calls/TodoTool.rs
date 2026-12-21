//! Port of `packages/app-components/src/chat/tool-calls/TodoTool.vue` (138 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/TodoTool.vue";
pub const TS_LINES: usize = 138;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TodoItem {
    pub title: String,
    pub status: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
}
