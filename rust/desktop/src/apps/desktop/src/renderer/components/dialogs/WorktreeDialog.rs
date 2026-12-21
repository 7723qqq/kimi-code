//! Port of `apps/desktop/src/renderer/components/dialogs/WorktreeDialog.vue` (316 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/dialogs/WorktreeDialog.vue";
pub const TS_LINES: usize = 316;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub open: bool,
    pub workspace: Value,
    pub activeSessionId: Value,
    pub sessionBusy: bool,
}
