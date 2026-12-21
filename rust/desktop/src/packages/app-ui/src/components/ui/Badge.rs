//! Port of `packages/app-ui/src/components/ui/Badge.vue` (62 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Badge.vue";
pub const TS_LINES: usize = 62;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub variant: String,
    pub size: String,
    pub dot: bool,
}
