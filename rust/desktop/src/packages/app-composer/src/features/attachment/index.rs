//! Port of packages/app-composer/src/features/attachment/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-composer/src/features/attachment/index.ts";

pub use super::adopt::*;
pub use super::entry::*;
pub use super::inventory::*;
pub use super::registry::*;
pub use super::clipboard::*;
pub use super::pill::*;
pub use super::target::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::adopt::*",
    "super::entry::*",
    "super::inventory::*",
    "super::registry::*",
    "super::clipboard::*",
    "super::pill::*",
    "super::target::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
