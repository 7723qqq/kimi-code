//! Port of `packages/app-ui/src/components/ui/Pill.vue` (55 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Pill.vue";
pub const TS_LINES: usize = 55;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub clickable: bool,
    pub active: bool,
    pub disabled: bool,
    pub ariaPressed: bool,
}
