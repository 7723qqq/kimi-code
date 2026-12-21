//! Port of `apps/desktop/src/main/server/embedded-server.ts` (84 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/server/embedded-server.ts";
pub const TS_LINES: usize = 84;

pub const TS_FUNCTIONS: &[&str] = &["startDesktopServer"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DesktopServerHandle", "interface"),
    ("StartDesktopServerOptions", "interface"),
    ("startDesktopServer", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopServerHandle {
    pub origin: String,
    pub port: f64,
    pub recoverHosts: Value,
    pub shutdownTelemetry: Value,
    pub killChildProcessesSync: Value,
    pub stopChildProcesses: Value,
    pub close: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartDesktopServerOptions {
    pub webAssetsDir: String,
    pub extraCorsOrigins: Vec<String>,
    pub debugEndpoints: bool,
}
