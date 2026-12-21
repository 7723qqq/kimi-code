//! Port of `packages/app-components/src/chat/BlockList.vue` (50 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/BlockList.vue";
pub const TS_LINES: usize = 50;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub itemKey: Value,
    pub enabled: bool,
    pub scope: String,
    pub gap: Value,
}
