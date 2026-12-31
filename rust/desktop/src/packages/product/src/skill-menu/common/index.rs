//! Port of packages/product/src/skill-menu/common/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/product/src/skill-menu/common/index.ts";

pub use super::order::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::order::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
