//! Port of `packages/app-components/src/settings/SecondaryModelPicker.vue` (646 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/SecondaryModelPicker.vue";
pub const TS_LINES: usize = 646;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SecondaryModelGroup", "type"),
];

pub type SecondaryModelGroup = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub summary: String,
    pub placeholder: bool,
    pub preventClose: bool,
    pub error: bool,
    pub followMain: bool,
    pub selected: Vec<String>,
    pub allProviders: Vec<String>,
    pub groups: Vec<SecondaryModelGroup>,
}
