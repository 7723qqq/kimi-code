//! Port of `packages/app-ui/src/components/ui/Dialog.vue` (267 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Dialog.vue";
pub const TS_LINES: usize = 267;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub open: bool,
    pub title: String,
    pub ariaLabel: String,
    pub description: String,
    pub closeOnOverlay: bool,
    pub closeOnEsc: bool,
    pub forwardEsc: bool,
    pub size: String,
    pub panelClass: String,
    pub panelStyle: Value,
    pub height: String,
    pub padded: bool,
    pub hideClose: bool,
    pub level: String,
    pub initialFocus: Value,
    pub focusOnOpen: bool,
}
