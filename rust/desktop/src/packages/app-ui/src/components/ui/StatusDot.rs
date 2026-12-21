//! Port of `packages/app-ui/src/components/ui/StatusDot.vue` (89 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/StatusDot.vue";
pub const TS_LINES: usize = 89;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DotKind", "type"),
];

pub type DotKind = String;
pub const DOT_KIND_VALUES: &[&str] = &["ok", "error", "running", "suspended", "unread", "archived", "idle"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub status: String,
    pub size: String,
    pub ring: String,
}
