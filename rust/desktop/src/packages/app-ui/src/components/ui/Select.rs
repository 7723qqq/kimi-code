//! Port of `packages/app-ui/src/components/ui/Select.vue` (453 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Select.vue";
pub const TS_LINES: usize = 453;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SelectOption", "type"),
];

pub type SelectOption = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: Value,
    pub options: Vec<SelectOption>,
    pub placeholder: String,
    pub size: String,
    pub disabled: bool,
    pub error: bool,
}
