//! Port of `packages/app-components/src/chat/tool-calls/ToolDisclosure.vue` (304 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/ToolDisclosure.vue";
pub const TS_LINES: usize = 304;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub status: String,
    pub open: bool,
    pub expandable: bool,
}
