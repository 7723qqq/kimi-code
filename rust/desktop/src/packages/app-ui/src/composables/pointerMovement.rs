//! Port of `packages/app-ui/src/composables/pointerMovement.ts`.
#![allow(dead_code, unused_imports)]
pub const TS_SOURCE: &str = "packages/app-ui/src/composables/pointerMovement.ts";
pub use crate::packages::app_core::src::lib::pointer_movement::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "crate::packages::app_core::src::lib::pointer_movement::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
