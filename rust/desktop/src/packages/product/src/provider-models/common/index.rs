//! Port of packages/product/src/provider-models/common/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/product/src/provider-models/common/index.ts";

pub use super::types::*;
pub use super::candidates::*;
pub use super::headers::*;
pub use super::parse::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::types::*",
    "super::candidates::*",
    "super::headers::*",
    "super::parse::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
