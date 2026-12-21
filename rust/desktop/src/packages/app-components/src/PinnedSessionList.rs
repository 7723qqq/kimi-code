//! Port of `packages/app-components/src/PinnedSessionList.vue` (910 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/PinnedSessionList.vue";
pub const TS_LINES: usize = 910;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sessions: Vec<Value>,
    pub entries: Vec<Value>,
    pub pinnedWorkspaceIds: Vec<String>,
    pub workspaceRowCount: f64,
    pub activeId: String,
    pub pendingBySession: Value,
    pub unreadBySession: Value,
    pub stateTag: String,
    pub flashSessionId: Value,
    pub flashWorkspaceId: Value,
}
