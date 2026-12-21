//! Port of `packages/app-composer/src/transcript/ComposerText.vue` (260 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-composer/src/transcript/ComposerText.vue";
pub const TS_LINES: usize = 260;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("RenderSegment", "type"),
    ("RenderBlock", "type"),
];

pub type RenderSegment = Value;
pub type RenderBlock = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub text: String,
    pub snapshot: Value,
    pub browserReferences: Vec<Value>,
    pub openBrowserReference: Value,
    pub interactive: bool,
    pub openFile: Value,
    pub attachments: Vec<Value>,
    pub mediaLabels: Value,
    pub pastedTextMeta: Value,
}
