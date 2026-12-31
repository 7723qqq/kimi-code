//! Port of packages/app-client/src/testing/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-client/src/testing/index.ts";

pub use super::fakeKimiWebApi::*;
pub use super::workspaceRig::*;
pub use super::worktreeFixtures::*;
pub use super::worktreeManageFixtures::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::fakeKimiWebApi::*",
    "super::workspaceRig::*",
    "super::worktreeFixtures::*",
    "super::worktreeManageFixtures::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
