//! Port of `apps/desktop/src/renderer/components/UserMenuWorkspaceItem.vue` (104 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/UserMenuWorkspaceItem.vue";
pub const TS_LINES: usize = 104;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub workspace: Value,
    pub avatarSrc: String,
    pub initial: String,
    pub subtitle: String,
    pub tooltip: String,
    pub disabled: bool,
    pub switching: bool,
    pub role: String,
}
