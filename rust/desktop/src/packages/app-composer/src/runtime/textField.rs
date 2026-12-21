//! Port of `packages/app-composer/src/runtime/textField.ts`.
#![allow(dead_code, unused_imports)]
use crate::prelude::*;
pub const TS_SOURCE: &str = "packages/app-composer/src/runtime/textField.ts";
pub const TS_LINES: usize = 9;
pub trait TextFieldLike {
    fn selection_start(&self) -> Option<i64>;
    fn selection_end(&self) -> Option<i64>;
    fn set_selection_range(&mut self, start: i64, end: i64);
    fn focus(&mut self);
    fn inline_text_run_start(&self) -> Option<i64> { None }
    fn inline_text_run_end(&self) -> Option<i64> { None }
}