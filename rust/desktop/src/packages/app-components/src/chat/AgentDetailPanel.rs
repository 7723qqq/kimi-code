//! Port of `packages/app-components/src/chat/AgentDetailPanel.vue` (431 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/AgentDetailPanel.vue";
pub const TS_LINES: usize = 431;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub member: Value,
    pub turns: Vec<Value>,
    pub running: bool,
    pub loading: bool,
    pub loadError: bool,
    pub hasMore: bool,
    pub loadingMore: bool,
    pub loadMoreError: bool,
    pub cwd: String,
}
