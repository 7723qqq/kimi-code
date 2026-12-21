//! Port of `packages/app-components/src/composer/ContextSummaryBody.vue` (152 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ContextSummaryBody.vue";
pub const TS_LINES: usize = 152;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub snapshot: Value,
    pub ctxUsed: f64,
    pub ctxMax: f64,
    pub loading: bool,
    pub error: String,
    pub canCompact: bool,
    pub compactPhase: Value,
    pub canOpenDetail: bool,
    pub showDivider: bool,
}
