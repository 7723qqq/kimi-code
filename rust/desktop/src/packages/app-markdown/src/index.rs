//! Port of `packages/app-markdown/src/index.ts`.
#![allow(dead_code, unused_imports, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-markdown/src/index.ts";
pub const TS_LINES: usize = 4;

pub use super::markdown::*;
pub use super::lib::tableSelection::*;
pub use super::lib::history_images::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::markdown::*",
    "super::lib::tableSelection::*",
    "super::lib::history_images::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
