//! Port of `apps/desktop/src/renderer/web-stubs/EmptyComponent.vue` (3 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/web-stubs/EmptyComponent.vue";
pub const TS_LINES: usize = 3;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];



pub fn render() -> AnyElement {
    div().into_any_element()
}
