//! Port of apps/desktop/src/renderer/api/index.ts.
//!
//! TS: `export { api, getKimiWebApi } from './bootstrap';`
//! Rust mirror re-exports the bootstrap API singleton accessor.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/api/index.ts";

pub use super::bootstrap::{api, get_kimi_web_api as getKimiWebApi};


pub const EXPORT_SURFACE: &[&str] = &[
    "super::bootstrap::{api, get_kimi_web_api as getKimiWebApi}"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
