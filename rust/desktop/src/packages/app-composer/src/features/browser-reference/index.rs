//! Port of packages/app-composer/src/features/browser-reference/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-composer/src/features/browser-reference/index.ts";

pub use super::inventory::*;
pub use super::name::*;
pub use super::pill::*;
pub use super::time::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::inventory::*",
    "super::name::*",
    "super::pill::*",
    "super::time::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
