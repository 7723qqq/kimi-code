//! Port of `packages/app-i18n/src/app.ts` (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-i18n/src/app.ts";

/// The TS default exports, mirrored as module aliases (`appEn::locale_tree()`).
pub use super::locales::en::app as appEn;
pub use super::locales::zh::app as appZh;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::locales::en::app as appEn",
    "super::locales::zh::app as appZh"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
