//! Port of `packages/app-components/src/settings/PluginCapabilities.vue` (442 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/PluginCapabilities.vue";
pub const TS_LINES: usize = 442;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("McpServer", "type"),
];

pub type McpServer = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub capabilities: Value,
    pub loading: bool,
    pub error: String,
    pub pluginId: String,
    pub managed: bool,
    pub mcpBusy: Value,
    pub authorization: Value,
    pub authorizationError: String,
}
