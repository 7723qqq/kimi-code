//! Port of `packages/app-components/src/chat/StatusPanel.vue` (223 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/StatusPanel.vue";
pub const TS_LINES: usize = 223;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub status: Value,
    pub sessionId: String,
    pub thinking: Value,
    pub model: Value,
    pub planMode: bool,
    pub swarmMode: bool,
    pub towerMode: bool,
    pub towerEnabled: bool,
    pub costUsd: f64,
}
