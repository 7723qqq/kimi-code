//! Port of packages/app-core/src/client/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-core/src/client/index.ts";

pub use super::types::*;
pub use super::apply_record_diff::*;
pub use super::collect_turn_images::*;
pub use super::conversationToTurns::*;
pub use super::diff_full_texts::*;
pub use super::diff_lines::*;
pub use super::toolCalls::*;
pub use super::mcp_auth_card::*;
pub use super::task_notification::*;
pub use super::notice_format::*;
pub use super::parse_diff::*;
pub use super::swarm_card_rows::*;
pub use super::swarm_groups::*;
pub use super::tool_diff::*;
pub use super::session_tasks::*;
pub use super::browser_panel_state::*;
pub use super::row_memo::*;
pub use super::workspace_folders::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::types::*",
    "super::apply_record_diff::*",
    "super::collect_turn_images::*",
    "super::conversationToTurns::*",
    "super::diff_full_texts::*",
    "super::diff_lines::*",
    "super::toolCalls::*",
    "super::mcp_auth_card::*",
    "super::task_notification::*",
    "super::notice_format::*",
    "super::parse_diff::*",
    "super::swarm_card_rows::*",
    "super::swarm_groups::*",
    "super::tool_diff::*",
    "super::session_tasks::*",
    "super::browser_panel_state::*",
    "super::row_memo::*",
    "super::workspace_folders::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
