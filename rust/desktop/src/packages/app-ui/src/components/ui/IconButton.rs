//! Port of `packages/app-ui/src/components/ui/IconButton.vue` (74 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/IconButton.vue";
pub const TS_LINES: usize = 74;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub size: String,
    pub tone: String,
    pub disabled: bool,
    pub pressed: bool,
    pub label: String,
    pub tooltip: String,
    pub tooltipArrow: bool,
    pub keys: Vec<String>,
    pub r#type: String,
}
