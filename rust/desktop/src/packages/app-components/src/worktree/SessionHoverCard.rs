//! Port of `packages/app-components/src/worktree/SessionHoverCard.vue` (192 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/SessionHoverCard.vue";
pub const TS_LINES: usize = 192;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HoverDirectory {
    pub path: String,
    pub displayPath: String,
    pub name: String,
    pub primary: bool,
    pub missing: bool,
    pub worktree: bool,
    pub base: Value,
    pub branch: Value,
    pub notPushed: bool,
    pub pullRequest: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub session: Value,
}
