//! Port of `packages/app-components/src/chat/MediaThumb.vue` (420 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/MediaThumb.vue";
pub const TS_LINES: usize = 420;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub kind: String,
    pub name: String,
    pub url: String,
    pub thumbnailUrl: String,
    pub fileId: String,
    pub sessionId: String,
    pub uploading: bool,
    pub error: bool,
    pub ordinal: f64,
    pub mentionable: bool,
    pub mentionLabel: String,
    pub removable: bool,
    pub removeLabel: String,
    pub size: String,
    pub reorderable: bool,
    pub dragging: bool,
}
