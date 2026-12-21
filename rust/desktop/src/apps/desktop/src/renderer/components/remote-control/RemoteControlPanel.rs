//! Port of `apps/desktop/src/renderer/components/remote-control/RemoteControlPanel.vue` (394 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/remote-control/RemoteControlPanel.vue";
pub const TS_LINES: usize = 394;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub controller: Value,
    pub signedIn: bool,
}
