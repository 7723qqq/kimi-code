//! Port of `packages/app-ui/src/components/ui/Avatar.vue` (52 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Avatar.vue";
pub const TS_LINES: usize = 52;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub src: String,
    pub size: String,
    pub shape: String,
    pub fallbackIcon: String,
}
