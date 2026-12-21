//! Port of `packages/app-components/src/chat/TranscriptList.vue` (407 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/TranscriptList.vue";
pub const TS_LINES: usize = 407;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Slot", "type"),
    ("View", "type"),
];

pub type Slot = Value;
pub type View = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub itemKey: Value,
    pub scope: String,
    pub state: Value,
    pub estimate: Value,
    pub kind: Value,
    pub tail: f64,
    pub overscan: f64,
    pub renderAll: bool,
}
