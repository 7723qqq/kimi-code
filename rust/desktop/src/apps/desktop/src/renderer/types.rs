//! Port of `apps/desktop/src/renderer/types.ts` (barrel re-export).
#![allow(ambiguous_glob_reexports, unused_imports)]
pub const TS_SOURCE: &str = "apps/desktop/src/renderer/types.ts";
pub use crate::packages::app_core::src::client::types::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "crate::packages::app_core::src::client::types::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
