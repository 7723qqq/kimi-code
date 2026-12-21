//! Port of `packages/app-components/src/chat/SessionRatingRow.vue` (623 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/SessionRatingRow.vue";
pub const TS_LINES: usize = 623;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("RatingStage", "type"),
];

pub type RatingStage = String;
pub const RATING_STAGE_VALUES: &[&str] = &["question", "picking", "result"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub view: Value,
    pub standalone: bool,
}
