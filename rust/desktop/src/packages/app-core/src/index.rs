//! Port of packages/app-core/src/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-core/src/index.ts";

pub use super::api::*;
pub use super::client::*;
pub use super::composables::*;
pub use super::contracts::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::api::*",
    "super::client::*",
    "super::composables::*",
    "super::contracts::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
