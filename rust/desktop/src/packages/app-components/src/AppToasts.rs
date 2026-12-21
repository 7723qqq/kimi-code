//! Port of `packages/app-components/src/AppToasts.vue` (261 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/AppToasts.vue";
pub const TS_LINES: usize = 261;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandItem {
    pub id: f64,
    pub key: f64,
    pub options: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoticeItem {
    pub id: f64,
    pub key: String,
    pub warning: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroupItem {
    pub key: String,
    pub options: Value,
    pub close: Value,
}
