//! Port of `packages/app-components/src/chat/AuthMedia.vue` (113 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/AuthMedia.vue";
pub const TS_LINES: usize = 113;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub url: String,
    pub kind: String,
    pub alt: String,
    pub fileId: String,
    pub sessionId: String,
    pub mediaClass: String,
    pub controls: bool,
    pub muted: bool,
}
