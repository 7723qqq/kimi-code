//! Port of `packages/app-components/src/dialogs/CliSessionImportDialog.vue` (462 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/CliSessionImportDialog.vue";
pub const TS_LINES: usize = 462;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CliSessionImportDialogTrack", "interface"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CliSessionImportDialogTrack {
    pub candidateCount: f64,
    pub selectedCount: f64,
    pub succeeded: f64,
    pub failed: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirectoryGroup {
    pub key: String,
    pub name: String,
    pub path: String,
    pub sessions: Vec<Value>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub getFsHome: Value,
    pub onTrack: Value,
}
