//! Port of `apps/desktop/src/renderer/components/chat/ChatHeader.vue` (521 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/ChatHeader.vue";
pub const TS_LINES: usize = 521;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CopyAction", "type"),
];

pub type CopyAction = String;
pub const COPY_ACTION_VALUES: &[&str] = &["all", "summary", "id", "link"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sessionInfoEnabled: bool,
}
