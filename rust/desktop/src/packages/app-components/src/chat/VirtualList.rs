//! Port of `packages/app-components/src/chat/VirtualList.vue` (140 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/VirtualList.vue";
pub const TS_LINES: usize = 140;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Entry", "type"),
];

pub type Entry = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub itemKey: Value,
    pub itemSize: f64,
    pub gap: f64,
    pub enabled: bool,
    pub overscan: f64,
    pub scrollRoot: String,
}
