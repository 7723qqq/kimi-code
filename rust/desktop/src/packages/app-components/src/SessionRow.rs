//! Port of `packages/app-components/src/SessionRow.vue` (1127 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/SessionRow.vue";
pub const TS_LINES: usize = 1127;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CopyTarget", "type"),
];

pub type CopyTarget = String;
pub const COPY_TARGET_VALUES: &[&str] = &["id", "link"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub session: Value,
    pub active: bool,
    pub approvalCount: f64,
    pub questionCount: f64,
    pub unread: bool,
    pub stateTag: String,
    pub compactPinned: bool,
    pub showPinnedWorkspace: bool,
}
