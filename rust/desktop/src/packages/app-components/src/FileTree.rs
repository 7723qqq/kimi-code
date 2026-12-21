//! Port of `packages/app-components/src/FileTree.vue` (385 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/FileTree.vue";
pub const TS_LINES: usize = 385;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlatRow {
    pub entry: Value,
    pub depth: f64,
    pub key: String,
    pub errorPath: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub childrenOf: Value,
    pub loadingOf: Value,
    pub failedOf: Value,
    pub expanded: Value,
    pub selectedPath: Value,
    pub cwd: String,
    pub rootPath: String,
}
