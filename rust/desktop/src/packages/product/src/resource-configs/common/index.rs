//! Port of `packages/product/src/resource-configs/common/index.ts` (barrel re-exports).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/product/src/resource-configs/common/index.ts";
pub const TS_LINES: usize = 4;

pub use super::audience::*;
pub use super::definition::*;
pub use super::desktop_announcement::*;
pub use super::rules::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::audience::*",
    "super::definition::*",
    "super::desktop_announcement::*",
    "super::rules::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
