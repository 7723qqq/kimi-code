//! Port of `packages/app-client/src/client/useKimiWebClient.ts` (4361 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/client/useKimiWebClient.ts";
pub const TS_LINES: usize = 4361;

pub const TS_FUNCTIONS: &[&str] = &["connectEventsIfNeeded", "useKimiWebClient"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("EnsureChatReadyResult", "type"),
    ("AppActionToastInput", "type"),
    ("connectEventsIfNeeded", "function"),
    ("useKimiWebClient", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileWriteTokens {
    pub model: Value,
    pub thinking: Value,
    pub swarm: Value,
    pub tower: Value,
    pub plan: Value,
    pub permission: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkillRootsRefreshState {
    pub rootsKey: String,
    pub failed: bool,
}
pub type EnsureChatReadyResult = Value;
pub type AppActionToastInput = Value;
