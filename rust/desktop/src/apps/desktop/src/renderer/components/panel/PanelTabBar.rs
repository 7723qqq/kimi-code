//! Port of `apps/desktop/src/renderer/components/panel/PanelTabBar.vue` (802 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/panel/PanelTabBar.vue";
pub const TS_LINES: usize = 802;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tabs: Vec<Value>,
    pub activeTabId: Value,
    pub revealedTabId: Value,
    pub expanded: bool,
    pub visible: bool,
    pub canExpand: bool,
    pub canOpenDiff: bool,
    pub canOpenFiles: bool,
    pub canOpenTerm: bool,
    pub canOpenBrowser: bool,
    pub canForkBrowser: bool,
    pub browserStates: Value,
    pub canOpenBtw: bool,
}
