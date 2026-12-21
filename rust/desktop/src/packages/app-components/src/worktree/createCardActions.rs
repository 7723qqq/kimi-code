//! Port of `packages/app-components/src/worktree/createCardActions.ts` (67 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/createCardActions.ts";
pub const TS_LINES: usize = 67;

pub const TS_FUNCTIONS: &[&str] = &["useCreateCardActions"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CreateCardActions", "interface"),
    ("useCreateCardActions", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreateCardActions {
    pub card: Value,
    pub busyAction: Value,
    pub run: Value,
}
