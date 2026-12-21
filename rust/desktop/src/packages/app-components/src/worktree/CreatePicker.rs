//! Port of `packages/app-components/src/worktree/CreatePicker.vue` (169 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/CreatePicker.vue";
pub const TS_LINES: usize = 169;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub label: String,
    pub popup: String,
    pub panelLabel: String,
    pub chipClass: String,
    pub panelClass: String,
    pub panelWidth: f64,
    pub activeDescendant: String,
}
