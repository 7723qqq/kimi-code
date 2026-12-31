//! Port of packages/app-client/src/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-client/src/index.ts";

pub use super::composables::*;
pub use super::contracts::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::composables::*",
    "super::contracts::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
