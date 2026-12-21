//! Port of `packages/app-components/src/chat/SelectionActionBubble.vue` (434 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/SelectionActionBubble.vue";
pub const TS_LINES: usize = 434;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("HighlightRegistryLike", "type"),
];

pub type HighlightRegistryLike = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub visible: bool,
    pub x: f64,
    pub y: f64,
    pub bottom: f64,
    pub px: f64,
    pub py: f64,
    pub quote: String,
    pub focusOnOpen: bool,
    pub focusReturnEl: Value,
    pub boundaryEl: Value,
    pub keepOnContextClick: bool,
}
