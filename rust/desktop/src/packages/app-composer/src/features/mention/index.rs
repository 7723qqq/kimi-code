//! Port of packages/app-composer/src/features/mention/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-composer/src/features/mention/index.ts";

pub use super::icons::*;
pub use super::link_path::*;
pub use super::mention_match::*;
pub use super::pill::*;
pub use super::selectionSync::*;
pub use super::skillActivation::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::icons::*",
    "super::link_path::*",
    "super::mention_match::*",
    "super::pill::*",
    "super::selectionSync::*",
    "super::skillActivation::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
