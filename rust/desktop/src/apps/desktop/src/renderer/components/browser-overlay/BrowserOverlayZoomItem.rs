//! Port of `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayZoomItem.vue` (108 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayZoomItem.vue";
pub const TS_LINES: usize = 108;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ZoomMenuItem", "type"),
];

pub type ZoomMenuItem = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub item: ZoomMenuItem,
    pub showIconGutter: bool,
}
