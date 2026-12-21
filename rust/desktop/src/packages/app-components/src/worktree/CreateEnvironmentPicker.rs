//! Port of `packages/app-components/src/worktree/CreateEnvironmentPicker.vue` (254 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/CreateEnvironmentPicker.vue";
pub const TS_LINES: usize = 254;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnvironmentOption {
    pub id: Value,
    pub icon: String,
    pub label: String,
    pub description: String,
    pub disabled: bool,
    pub loading: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub workspaceId: Value,
}
