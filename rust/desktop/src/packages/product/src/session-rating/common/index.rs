//! Port of `packages/product/src/session-rating/common/index.ts`.
#![allow(dead_code, unused_imports, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/product/src/session-rating/common/index.ts";
pub const TS_LINES: usize = 7;

pub use super::types::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::types::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
