//! Port of `packages/app-ui/src/components/ui/NumberInput.vue` (226 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/NumberInput.vue";
pub const TS_LINES: usize = 226;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: Value,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub size: String,
    pub placeholder: f64,
    pub disabled: bool,
    pub ariaLabel: String,
}
