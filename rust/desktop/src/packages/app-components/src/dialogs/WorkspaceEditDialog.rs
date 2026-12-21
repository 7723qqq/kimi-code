//! Port of `packages/app-components/src/dialogs/WorkspaceEditDialog.vue` (609 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/WorkspaceEditDialog.vue";
pub const TS_LINES: usize = 609;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub mode: String,
    pub initialName: String,
    pub initialDirs: Vec<String>,
    pub initialHostId: String,
    pub pick: Value,
    pub pickRemote: Value,
    pub hosts: Vec<Value>,
    pub manageHosts: Value,
    pub importProjectConfig: Value,
    pub enclosingRepoRoot: Value,
    pub busy: bool,
}
