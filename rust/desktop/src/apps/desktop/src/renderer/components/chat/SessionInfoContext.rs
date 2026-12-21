//! Port of `apps/desktop/src/renderer/components/chat/SessionInfoContext.vue` (120 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/SessionInfoContext.vue";
pub const TS_LINES: usize = 120;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub state: Value,
    pub ctxUsed: f64,
    pub ctxMax: f64,
    pub canCompact: bool,
    pub compactPhase: Value,
}
