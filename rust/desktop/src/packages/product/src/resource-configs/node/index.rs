//! Port of `packages/product/src/resource-configs/node/index.ts` (barrel re-exports).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/product/src/resource-configs/node/index.ts";
pub const TS_LINES: usize = 5;

pub use super::super::common::index::*;
pub use super::audience::*;
pub use super::client_banner::*;
pub use super::select::*;
pub use super::shown_state::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::super::common::index::*",
    "super::audience::*",
    "super::client_banner::*",
    "super::select::*",
    "super::shown_state::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
