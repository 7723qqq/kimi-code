//! Port of `packages/app-components/src/sidebar/SidebarSectionHeader.vue` (132 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/sidebar/SidebarSectionHeader.vue";
pub const TS_LINES: usize = 132;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub title: String,
    pub collapsed: bool,
    pub toggleLabel: String,
    pub labelClass: String,
    pub headingClass: String,
    pub titleClass: String,
    pub toggleClass: String,
    pub collapsedToggleClass: String,
    pub actionsClass: String,
}
