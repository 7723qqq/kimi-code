//! Port of `packages/i18n-shared/src/index.ts`.
#![allow(dead_code, unused_imports, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/i18n-shared/src/index.ts";
pub const TS_LINES: usize = 16;

pub use super::types::*;
pub use super::core::*;
pub use super::detect::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::types::*",
    "super::core::*",
    "super::detect::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
