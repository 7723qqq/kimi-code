//! Port of `packages/app-composer/src/transcript/index.ts`.
#![allow(dead_code, unused_imports, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-composer/src/transcript/index.ts";
pub const TS_LINES: usize = 4;

pub use super::ComposerText::*;
pub use super::clipboard_bridge::*;
pub use super::mentionTooltip::*;
pub use super::selectionClipboard::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::ComposerText::*",
    "super::clipboard_bridge::*",
    "super::mentionTooltip::*",
    "super::selectionClipboard::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
