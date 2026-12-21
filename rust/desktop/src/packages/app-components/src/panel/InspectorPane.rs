//! Port of `packages/app-components/src/panel/InspectorPane.vue` (506 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/panel/InspectorPane.vue";
pub const TS_LINES: usize = 506;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SourceFilter", "type"),
    ("TypeMode", "type"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectedEntry {
    pub entry: Value,
    pub json: String,
    pub pending: bool,
    pub http: Value,
}
pub type SourceFilter = Value;
pub type TypeMode = String;
pub const TYPE_MODE_VALUES: &[&str] = &["include", "exclude", "none"];
