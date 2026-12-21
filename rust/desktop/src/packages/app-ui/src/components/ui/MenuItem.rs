//! Port of `packages/app-ui/src/components/ui/MenuItem.vue` (126 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/MenuItem.vue";
pub const TS_LINES: usize = 126;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub active: bool,
    pub danger: bool,
    pub disabled: bool,
    pub separator: bool,
    pub size: String,
    pub role: String,
    pub hasPopup: String,
    pub expanded: bool,
    pub selected: bool,
    pub description: String,
}
