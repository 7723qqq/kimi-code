//! Port of packages/product/src/client-configs/node/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/product/src/client-configs/node/index.ts";

pub use super::client_configs::*;
pub use super::upgrade_policy::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::client_configs::*",
    "super::upgrade_policy::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
