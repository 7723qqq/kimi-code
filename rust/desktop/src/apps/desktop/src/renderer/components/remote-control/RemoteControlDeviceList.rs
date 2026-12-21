//! Port of `apps/desktop/src/renderer/components/remote-control/RemoteControlDeviceList.vue` (441 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/remote-control/RemoteControlDeviceList.vue";
pub const TS_LINES: usize = 441;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub devices: Value,
    pub loading: bool,
    pub refreshing: bool,
    pub error: Value,
    pub currentDeviceId: String,
    pub refresh: Value,
    pub rename: Value,
}
