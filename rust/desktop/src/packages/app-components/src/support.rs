//! Port of `packages/app-components/src/support.ts` (barrel re-exports).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-components/src/support.ts";
pub const TS_LINES: usize = 18;

pub use super::chatTurnRendering::*;
pub use super::chat::tool_calls::tool_args::*;
pub use super::chat::tool_calls::ask_user_tool_parse::*;
pub use super::admin::page_items::*;
pub use super::admin::format_admin_time::*;
pub use super::composables::useAnchoredMenu::*;
pub use super::lib::tool_meta::*;
pub use super::lib::activitySummary::*;
pub use super::composables::useDialogFocus::*;
pub use super::composer::ContextComposition::*;
pub use super::composer::ContextSummaryBody::*;
pub use super::composer::compact_phase::*;
pub use super::WorkspaceIcon::*;
pub use super::HostNotice::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::chatTurnRendering::*",
    "super::chat::tool_calls::tool_args::*",
    "super::chat::tool_calls::ask_user_tool_parse::*",
    "super::admin::page_items::*",
    "super::admin::format_admin_time::*",
    "super::composables::useAnchoredMenu::*",
    "super::lib::tool_meta::*",
    "super::lib::activitySummary::*",
    "super::composables::useDialogFocus::*",
    "super::composer::ContextComposition::*",
    "super::composer::ContextSummaryBody::*",
    "super::composer::compact_phase::*",
    "super::WorkspaceIcon::*",
    "super::HostNotice::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
