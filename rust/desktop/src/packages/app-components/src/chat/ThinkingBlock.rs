//! Port of `packages/app-components/src/chat/ThinkingBlock.vue` (231 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/ThinkingBlock.vue";
pub const TS_LINES: usize = 231;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub text: String,
    pub mobile: bool,
    pub streaming: bool,
    pub startedAt: String,
    pub durationMs: f64,
    pub instantReveal: bool,
}
