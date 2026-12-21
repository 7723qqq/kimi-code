//! Port of `packages/app-components/src/FileTreeSidebar.vue` (279 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/FileTreeSidebar.vue";
pub const TS_LINES: usize = 279;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sessionId: Value,
    pub workspaceId: String,
    pub cwd: String,
    pub root: String,
    pub selectedPath: Value,
}
