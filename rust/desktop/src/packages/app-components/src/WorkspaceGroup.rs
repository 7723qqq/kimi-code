//! Port of `packages/app-components/src/WorkspaceGroup.vue` (464 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/WorkspaceGroup.vue";
pub const TS_LINES: usize = 464;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub group: Value,
    pub activeWorkspaceId: Value,
    pub activeId: String,
    pub renamingId: Value,
    pub renameValue: String,
    pub renameInputRef: Value,
    pub pendingBySession: Value,
    pub unreadBySession: Value,
    pub wsMenuOpenId: Value,
    pub sortable: bool,
    pub isCollapsed: Value,
    pub visibleLimit: Value,
    pub flashSessionId: Value,
    pub stateTag: String,
    pub workspaceHoverEnabled: bool,
    pub inPinnedSection: bool,
}
