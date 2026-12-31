//! Port of `packages/app-i18n/src/index.ts`.
#![allow(dead_code, unused_imports, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-i18n/src/index.ts";
pub const TS_LINES: usize = 4;

pub use super::constants::*;
pub use super::createKimiI18n::*;
pub use super::KimiI18nKey::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::constants::*",
    "super::createKimiI18n::*",
    "super::KimiI18nKey::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
