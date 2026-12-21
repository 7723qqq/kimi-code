//! Port of `packages/app-components/src/chat/StatusGlyph.vue` (53 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/StatusGlyph.vue";
pub const TS_LINES: usize = 53;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("StatusGlyphStatus", "type"),
];

pub type StatusGlyphStatus = String;
pub const STATUS_GLYPH_STATUS_VALUES: &[&str] = &["pending", "run", "current", "done", "fail"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub status: StatusGlyphStatus,
}
