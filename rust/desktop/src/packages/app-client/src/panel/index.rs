//! Port of packages/app-client/src/panel/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-client/src/panel/index.ts";

pub use super::panelApi::*;
pub use super::panelRegistry::*;
pub use super::draftContextKey::*;
pub use super::panelCloseTargets::*;
pub use super::sideChatCloseGuard::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::panelApi::*",
    "super::panelRegistry::*",
    "super::draftContextKey::*",
    "super::panelCloseTargets::*",
    "super::sideChatCloseGuard::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
