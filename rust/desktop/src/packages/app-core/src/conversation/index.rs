//! Port of packages/app-core/src/conversation/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-core/src/conversation/index.ts";

pub use super::types::*;
pub use super::reducer::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::types::*",
    "super::reducer::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
