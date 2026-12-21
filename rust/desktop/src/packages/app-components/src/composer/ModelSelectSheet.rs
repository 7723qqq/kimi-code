//! Port of `packages/app-components/src/composer/ModelSelectSheet.vue` (1070 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ModelSelectSheet.vue";
pub const TS_LINES: usize = 1070;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SheetPage", "type"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavItem {
    pub key: String,
    pub expand: bool,
    pub run: Value,
}
pub type SheetPage = String;
pub const SHEET_PAGE_VALUES: &[&str] = &["main", "provider", "effort", "detail"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: bool,
    pub payload: Value,
}
