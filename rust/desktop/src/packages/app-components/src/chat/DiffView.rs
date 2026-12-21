//! Port of `packages/app-components/src/chat/DiffView.vue` (698 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/DiffView.vue";
pub const TS_LINES: usize = 698;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BadgeKind", "type"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeNode {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub status: String,
    pub children: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlatNode {
    pub node: TreeNode,
    pub depth: f64,
}
pub type BadgeKind = String;
pub const BADGE_KIND_VALUES: &[&str] = &["modified", "added", "deleted", "renamed", "untracked", "conflicted", "ignored", "clean", "unknown"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub changes: Value,
    pub gitInfo: Value,
    pub fileDiff: Vec<Value>,
    pub fullTexts: Value,
    pub emptyFile: bool,
    pub selectedDiffPath: Value,
    pub fileDiffLoading: bool,
    pub mode: String,
    pub hideBack: bool,
    pub stale: bool,
    pub refreshing: bool,
    pub cwd: String,
    pub roots: Vec<String>,
}
