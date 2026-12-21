//! Port of `packages/app-components/src/worktree/CreateProgressBlock.vue` (225 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/CreateProgressBlock.vue";
pub const TS_LINES: usize = 225;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub worktree: Value,
    pub sessionId: Value,
}
