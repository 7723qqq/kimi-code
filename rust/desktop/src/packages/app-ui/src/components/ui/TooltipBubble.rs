//! Port of `packages/app-ui/src/components/ui/TooltipBubble.vue` (337 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/TooltipBubble.vue";
pub const TS_LINES: usize = 337;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Placement", "type"),
];

pub type Placement = String;
pub const PLACEMENT_VALUES: &[&str] = &["top", "bottom", "left", "right"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub target: Value,
    pub delegate: Value,
    pub text: Value,
    pub keys: Vec<String>,
    pub placement: Placement,
    pub maxWidth: f64,
    pub maxLines: f64,
    pub arrow: bool,
}
