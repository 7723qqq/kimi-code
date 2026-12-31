//! Port of `packages/product/src/session-rating/node/index.ts`.
#![allow(dead_code, unused_imports, ambiguous_glob_reexports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/product/src/session-rating/node/index.ts";
pub const TS_LINES: usize = 10;

pub use super::cooldown_store::*;
pub use super::engine::*;
pub use super::ledger::*;
pub use super::survey_turns::*;
pub use super::survey_popup_config_feed::*;
pub use super::session_rating_host::*;
pub use super::super::common::survey_popup_config::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::cooldown_store::*",
    "super::engine::*",
    "super::ledger::*",
    "super::survey_turns::*",
    "super::survey_popup_config_feed::*",
    "super::session_rating_host::*",
    "super::super::common::survey_popup_config::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
