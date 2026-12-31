//! Port of packages/app-composer/src/model/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-composer/src/model/index.ts";

pub use super::wire_codec::*;
pub use super::quote_blocks::*;
pub use super::schema::*;
pub use super::inlineLinks::*;
pub use super::command_text::*;
pub use super::documentCodec::*;
pub use super::positionMapping::*;
pub use super::transactions::*;
pub use super::clipboard::*;
pub use super::snapshot::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::wire_codec::*",
    "super::quote_blocks::*",
    "super::schema::*",
    "super::inlineLinks::*",
    "super::command_text::*",
    "super::documentCodec::*",
    "super::positionMapping::*",
    "super::transactions::*",
    "super::clipboard::*",
    "super::snapshot::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
