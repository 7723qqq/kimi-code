//! Port of packages/app-client/src/lib/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-client/src/lib/index.ts";

pub use super::composer_attachments::*;
pub use super::panel_tab_drag::*;
pub use super::wrap_reorder::*;
pub use super::composerAttachmentStore::*;
pub use super::composer_draft_lifecycle::*;
pub use super::draftRestore::*;
pub use super::composerSubmit::*;
pub use super::composerMessageSnapshot::*;
pub use super::chat_gate::*;
pub use super::imeComposition::*;
pub use super::model_capabilities::*;
pub use super::model_menu_search::*;
pub use super::model_quick_switch::*;
pub use super::open_file_attachment::*;
pub use super::media_preview::*;
pub use super::videoThumbnail::*;
pub use super::oauth_auto_open::*;
pub use super::oauthAuthWake::*;
pub use super::quoteSelection::*;
pub use super::browserScreenshotRecovery::*;
pub use super::session_execution_readiness::*;
pub use super::commandPrompt::*;
pub use super::workflow_command::*;
pub use super::hello_world_command::*;
pub use super::undoChoices::*;
pub use super::dock_metrics::*;
pub use super::dock_pills::*;
pub use super::app_viewport_vars::*;
pub use super::session_references::*;
pub use super::worktree_manage::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::composer_attachments::*",
    "super::panel_tab_drag::*",
    "super::wrap_reorder::*",
    "super::composerAttachmentStore::*",
    "super::composer_draft_lifecycle::*",
    "super::draftRestore::*",
    "super::composerSubmit::*",
    "super::composerMessageSnapshot::*",
    "super::chat_gate::*",
    "super::imeComposition::*",
    "super::model_capabilities::*",
    "super::model_menu_search::*",
    "super::model_quick_switch::*",
    "super::open_file_attachment::*",
    "super::media_preview::*",
    "super::videoThumbnail::*",
    "super::oauth_auto_open::*",
    "super::oauthAuthWake::*",
    "super::quoteSelection::*",
    "super::browserScreenshotRecovery::*",
    "super::session_execution_readiness::*",
    "super::commandPrompt::*",
    "super::workflow_command::*",
    "super::hello_world_command::*",
    "super::undoChoices::*",
    "super::dock_metrics::*",
    "super::dock_pills::*",
    "super::app_viewport_vars::*",
    "super::session_references::*",
    "super::worktree_manage::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
