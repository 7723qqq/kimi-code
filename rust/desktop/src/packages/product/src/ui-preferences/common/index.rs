//! Port of packages/product/src/ui-preferences/common/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/product/src/ui-preferences/common/index.ts";

pub use super::keys::*;
pub use super::ops::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::keys::*",
    "super::ops::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
