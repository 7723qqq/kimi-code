//! Port of `packages/app-components/src/chat/tool-calls/AgentTool.vue` (204 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/AgentTool.vue";
pub const TS_LINES: usize = 204;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentInput {
    pub description: String,
    pub subagentType: String,
    pub runInBackground: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
}
