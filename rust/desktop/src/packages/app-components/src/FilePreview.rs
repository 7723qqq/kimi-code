//! Port of `packages/app-components/src/FilePreview.vue` (894 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/FilePreview.vue";
pub const TS_LINES: usize = 894;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ContentKind", "type"),
];

pub type ContentKind = String;
pub const CONTENT_KIND_VALUES: &[&str] = &["markdown", "json", "html", "pdf", "csv", "image", "text", "binary"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub file: Value,
    pub loading: bool,
    pub error: Value,
    pub line: f64,
    pub downloadUrl: Value,
    pub mediaUrl: Value,
    pub displayPath: String,
    pub closable: bool,
    pub externalActions: bool,
    pub assumed: bool,
    pub stale: bool,
    pub refreshing: bool,
    pub treeAvailable: bool,
    pub treeOpen: bool,
    pub treePosition: Value,
    pub openFile: Value,
}
