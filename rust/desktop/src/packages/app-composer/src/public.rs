//! Port of `packages/app-composer/src/public.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-composer/src/public.ts";
pub const TS_LINES: usize = 17;

pub use super::runtime::createEditor::*;
pub use super::runtime::editorRegistry::*;
pub use super::runtime::contracts::*;
pub use super::transcript::ComposerText::*;
pub use super::transcript::mentionTooltip::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::runtime::createEditor::*",
    "super::runtime::editorRegistry::*",
    "super::runtime::contracts::*",
    "super::transcript::ComposerText::*",
    "super::transcript::mentionTooltip::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
