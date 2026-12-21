//! Port of `apps/desktop/src/renderer/components/chat/SessionInfoPanel.vue` (173 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/SessionInfoPanel.vue";
pub const TS_LINES: usize = 173;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sessionId: String,
    pub mode: Value,
    pub ctxUsed: f64,
    pub ctxMax: f64,
    pub modelId: String,
    pub running: bool,
    pub hasMessages: bool,
    pub compactPhase: Value,
    pub tabs: Vec<Value>,
    pub available: Vec<Value>,
}
