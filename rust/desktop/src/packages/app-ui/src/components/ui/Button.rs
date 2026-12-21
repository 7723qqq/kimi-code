//! Port of `packages/app-ui/src/components/ui/Button.vue` (194 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Button.vue";
pub const TS_LINES: usize = 194;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapPart {
    pub id: String,
    pub text: String,
    pub icon: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub variant: String,
    pub size: String,
    pub disabled: bool,
    pub loading: bool,
    pub r#type: String,
    pub icon: String,
    pub trailingIcon: String,
    pub keys: Vec<String>,
}
