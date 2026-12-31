//! Port of `packages/app-composer/src/features/link/index.ts` (barrel re-exports).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-composer/src/features/link/index.ts";
pub const TS_LINES: usize = 4;

pub use super::edit::*;
pub use super::metadata::*;
pub use super::pill::*;
pub use super::url::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::edit::*",
    "super::metadata::*",
    "super::pill::*",
    "super::url::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
