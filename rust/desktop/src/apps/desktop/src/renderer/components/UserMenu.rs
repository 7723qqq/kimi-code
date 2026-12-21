//! Port of `apps/desktop/src/renderer/components/UserMenu.vue` (909 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/UserMenu.vue";
pub const TS_LINES: usize = 909;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SubmenuTarget", "type"),
];

pub type SubmenuTarget = String;
pub const SUBMENU_TARGET_VALUES: &[&str] = &["workspaces", "usage", "theme", "language"];
