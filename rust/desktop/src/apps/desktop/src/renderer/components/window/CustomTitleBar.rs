//! Port of `apps/desktop/src/renderer/components/window/CustomTitleBar.vue` (286 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/window/CustomTitleBar.vue";
pub const TS_LINES: usize = 286;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("MenuId", "type"),
];

pub type MenuId = String;
pub const MENU_ID_VALUES: &[&str] = &["file", "edit", "view", "help"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sidebarCollapsed: Value,
}
