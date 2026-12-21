//! Port of `packages/app-ui/src/components/ui/Kbd.vue` (83 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Kbd.vue";
pub const TS_LINES: usize = 83;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyDisplay {
    pub id: String,
    pub text: String,
    pub icon: String,
    pub name: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub keys: Value,
    pub variant: String,
    pub literal: bool,
}
