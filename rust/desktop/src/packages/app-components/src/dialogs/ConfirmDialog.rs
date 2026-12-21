//! Port of `packages/app-components/src/dialogs/ConfirmDialog.vue` (218 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/ConfirmDialog.vue";
pub const TS_LINES: usize = 218;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub open: bool,
    pub title: String,
    pub message: String,
    pub blocks: Vec<Value>,
    pub rows: Vec<Value>,
    pub confirmLabel: String,
    pub cancelLabel: String,
    pub variant: String,
    pub loading: bool,
    pub hideCancel: bool,
    pub initialFocus: String,
    pub checkboxLabel: String,
    pub checked: bool,
}
