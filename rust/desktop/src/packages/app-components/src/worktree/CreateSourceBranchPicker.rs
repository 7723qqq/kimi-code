//! Port of `packages/app-components/src/worktree/CreateSourceBranchPicker.vue` (469 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/CreateSourceBranchPicker.vue";
pub const TS_LINES: usize = 469;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BranchRow {
    pub key: String,
    pub branch: String,
    pub includeLocalChanges: bool,
    pub selected: bool,
    pub remote: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BranchGroup {
    pub key: String,
    pub label: String,
    pub rows: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub workspaceId: Value,
}
