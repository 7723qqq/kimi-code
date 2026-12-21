//! Port of `packages/app-components/src/dialogs/AddWorkspaceDialog.vue` (796 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/AddWorkspaceDialog.vue";
pub const TS_LINES: usize = 796;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchHit {
    pub path: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderOption {
    pub label: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub browseFs: Value,
    pub searchFs: Value,
    pub getFsHome: Value,
    pub mkdirFs: Value,
    pub defaultPath: String,
    pub hostId: String,
    pub error: Value,
    pub multiple: bool,
}
