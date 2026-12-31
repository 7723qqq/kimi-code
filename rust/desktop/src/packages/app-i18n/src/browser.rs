//! Port of `packages/app-i18n/src/browser.ts` (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-i18n/src/browser.ts";

/// The TS default exports, mirrored as module aliases (`browserEn::locale_tree()`).
pub use super::locales::en::browser as browserEn;
pub use super::locales::zh::browser as browserZh;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::locales::en::browser as browserEn",
    "super::locales::zh::browser as browserZh"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
