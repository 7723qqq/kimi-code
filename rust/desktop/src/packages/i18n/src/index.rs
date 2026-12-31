//! Port of `packages/i18n/src/index.ts` (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/i18n/src/index.ts";

pub use super::i18n::{get_engine, get_locale, set_locale, t, Engine, TranslationKey};
pub use crate::packages::i18n_shared::src::types::Locale;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::i18n::{get_engine, get_locale, set_locale, t, Engine, TranslationKey}",
    "crate::packages::i18n_shared::src::types::Locale"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
