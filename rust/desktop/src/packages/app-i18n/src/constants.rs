//! Port of `packages/app-i18n/src/constants.ts`.
#![allow(dead_code)]
pub const TS_SOURCE: &str = "packages/app-i18n/src/constants.ts";
pub const TS_LINES: usize = 1;
pub const LOCALE_STORAGE_KEY: &str = "kimi-locale";


pub fn locale_storage_key() -> &'static str {
    LOCALE_STORAGE_KEY
}
