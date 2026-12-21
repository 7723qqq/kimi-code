//! Port of `apps/desktop/src/renderer/components/dialogs/StartPermissionDialog.vue` (118 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/dialogs/StartPermissionDialog.vue";
pub const TS_LINES: usize = 118;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Choice", "type"),
];

pub type Choice = String;
pub const CHOICE_VALUES: &[&str] = &["auto", "yolo", "manual"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub open: bool,
    pub title: String,
    pub notice: String,
    pub current: String,
    pub allowManual: bool,
}
