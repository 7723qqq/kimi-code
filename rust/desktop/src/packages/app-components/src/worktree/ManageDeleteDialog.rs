//! Port of `packages/app-components/src/worktree/ManageDeleteDialog.vue` (165 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/ManageDeleteDialog.vue";
pub const TS_LINES: usize = 165;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("View", "type"),
];

pub type View = String;
pub const VIEW_VALUES: &[&str] = &["confirm", "progress", "result", "session"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub state: Value,
    pub progress: Value,
}
