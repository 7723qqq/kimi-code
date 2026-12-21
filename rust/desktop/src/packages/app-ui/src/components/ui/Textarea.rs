//! Port of `packages/app-ui/src/components/ui/Textarea.vue` (95 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Textarea.vue";
pub const TS_LINES: usize = 95;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: String,
    pub rows: f64,
    pub autosize: bool,
    pub size: String,
    pub placeholder: String,
    pub disabled: bool,
    pub readonly: bool,
    pub error: bool,
    pub resize: bool,
}
