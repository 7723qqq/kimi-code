//! Port of `packages/app-composer/src/runtime/index.ts`.
#![allow(dead_code, unused_imports, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-composer/src/runtime/index.ts";
pub const TS_LINES: usize = 9;

pub use super::textField::*;
pub use super::createEditor::*;
pub use super::editorRegistry::*;
pub use super::contracts::*;
pub use super::editor_state_cache::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::textField::*",
    "super::createEditor::*",
    "super::editorRegistry::*",
    "super::contracts::*",
    "super::editor_state_cache::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
