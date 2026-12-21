//! Port of `packages/app-components/src/chat/ActivityRun.vue` (395 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/ActivityRun.vue";
pub const TS_LINES: usize = 395;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub mobile: bool,
    pub live: bool,
    pub streaming: bool,
    pub forceOpen: bool,
    pub resolveFilePath: Value,
    pub resolveImage: Value,
}
