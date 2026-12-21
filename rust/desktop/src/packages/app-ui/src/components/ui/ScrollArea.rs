//! Port of `packages/app-ui/src/components/ui/ScrollArea.vue` (287 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/ScrollArea.vue";
pub const TS_LINES: usize = 287;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Axis", "type"),
    ("Orientation", "type"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollMetric {
    pub overflow: bool,
    pub size: f64,
    pub offset: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragState {
    pub axis: Axis,
    pub pointerId: f64,
    pub startPointer: f64,
    pub startScroll: f64,
}
pub type Axis = String;
pub const AXIS_VALUES: &[&str] = &["vertical", "horizontal"];
pub type Orientation = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub orientation: Orientation,
    pub hideDelay: f64,
    pub overscroll: String,
}
