//! Port of apps/desktop/src/renderer/api/types.ts.
//!
//! TS: `export * from '@moonshot-ai/app-core/api';`
//! The Rust twin re-exports the app-core api surface.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/api/types.ts";

pub use crate::packages::app_core::src::api::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "crate::packages::app_core::src::api::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
