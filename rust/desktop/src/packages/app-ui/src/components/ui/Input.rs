//! Port of `packages/app-ui/src/components/ui/Input.vue` (82 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Input.vue";
pub const TS_LINES: usize = 82;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: Value,
    pub size: String,
    pub r#type: String,
    pub placeholder: String,
    pub disabled: bool,
    pub readonly: bool,
    pub error: bool,
    pub embedded: bool,
}
