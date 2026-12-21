//! Port of `packages/app-ui/src/components/ui/Switch.vue` (86 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Switch.vue";
pub const TS_LINES: usize = 86;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: bool,
    pub disabled: bool,
    pub label: String,
    pub size: String,
    pub decorative: bool,
}
