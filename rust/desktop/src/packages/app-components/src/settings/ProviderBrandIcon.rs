//! Port of `packages/app-components/src/settings/ProviderBrandIcon.vue` (94 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/ProviderBrandIcon.vue";
pub const TS_LINES: usize = 94;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Brand", "type"),
];

pub type Brand = String;
pub const BRAND_VALUES: &[&str] = &["kimi", "zai", "zhipu", "deepseek", "minimax", "qwen"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub id: String,
    pub size: String,
}
