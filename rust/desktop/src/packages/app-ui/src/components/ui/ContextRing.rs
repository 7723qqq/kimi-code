//! Port of `packages/app-ui/src/components/ui/ContextRing.vue` (86 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/ContextRing.vue";
pub const TS_LINES: usize = 86;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub pct: f64,
    pub weight: String,
    pub indeterminate: bool,
    pub origin: bool,
}
