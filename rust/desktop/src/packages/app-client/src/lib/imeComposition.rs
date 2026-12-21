//! Port of packages/app-client/src/lib/imeComposition.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "packages/app-client/src/lib/imeComposition.ts";

pub use crate::packages::app_ui::src::composables::ime_composition::*;

/// TS: no-op latch installer.
pub fn install_ime_composition_latch() {}