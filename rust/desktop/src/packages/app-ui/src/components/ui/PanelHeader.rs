//! Port of `packages/app-ui/src/components/ui/PanelHeader.vue` (94 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/PanelHeader.vue";
pub const TS_LINES: usize = 94;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub title: String,
    pub titleTooltip: String,
    pub subtitle: String,
    pub closable: bool,
    pub closeLabel: String,
    pub closeIcon: String,
    pub wrap: bool,
}
