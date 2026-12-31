//! Port of packages/app-core/src/lib/transcriptScroll/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-core/src/lib/transcriptScroll/index.ts";

pub use super::anchor::*;
pub use super::heights::*;
pub use super::intent::*;
pub use super::layout_model::*;
pub use super::scrollController::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::anchor::*",
    "super::heights::*",
    "super::intent::*",
    "super::layout_model::*",
    "super::scrollController::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
