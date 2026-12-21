//! Port of `packages/app-components/src/chat/NotificationCard.vue` (382 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/NotificationCard.vue";
pub const TS_LINES: usize = 382;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DetailRow {
    pub key: String,
    pub label: String,
    pub value: String,
    pub mono: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
}
