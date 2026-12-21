//! Port of `packages/app-components/src/admin/FilterSelect.vue` (91 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/admin/FilterSelect.vue";
pub const TS_LINES: usize = 91;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("FilterSelectOption", "interface"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilterSelectOption {
    pub value: String,
    pub label: String,
    pub dot: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: String,
    pub options: Vec<FilterSelectOption>,
    pub ariaLabel: String,
}
