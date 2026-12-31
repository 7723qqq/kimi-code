//! Port of packages/app-core/src/lib/index.ts (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-core/src/lib/index.ts";

pub use super::activity_summary::*;
pub use super::boot_stage::*;
pub use super::browser_tool_name::*;
pub use super::computer_use_tool_name::*;
pub use super::client_visibility::*;
pub use super::clipboard::*;
pub use super::code_language::*;
pub use super::connect_issue::*;
pub use super::cron_humanize::*;
pub use super::cron_schedule::*;
pub use super::desktop_flag::*;
pub use super::emojiData::*;
pub use super::effort_switch::*;
pub use super::favicon_ink::*;
pub use super::file_type_icon::*;
pub use super::file_url_path::*;
pub use super::follow_scroll::*;
pub use super::transcriptScroll::*;
pub use super::transcriptStability::*;
pub use super::font_metadata::*;
pub use super::bundled_fonts::*;
pub use super::format_duration::*;
pub use super::format_message_time::*;
pub use super::formatTokens::*;
pub use super::cache_hint::*;
pub use super::format_zoned_date_time::*;
pub use super::git_status_summary::*;
pub use super::host_display::*;
pub use super::is_absolute_local_path::*;
pub use super::log::*;
pub use super::managed_workspace::*;
pub use super::merge_workspaces::*;
pub use super::media_mime::*;
pub use super::model_display::*;
pub use super::model_thinking::*;
pub use super::model_switch_confirm::*;
pub use super::native_workspace_drop::*;
pub use super::normalize_tool_name::*;
pub use super::notify_user::*;
pub use super::oauth_login_cards::*;
pub use super::open_groups::*;
pub use super::parse_cron_tool_result::*;
pub use super::parse_swarm_result::*;
pub use super::parse_task_tool_result::*;
pub use super::parse_wait_for_result::*;
pub use super::native_path::*;
pub use super::normalize_relative_path::*;
pub use super::panel_roots::*;
pub use super::path_basename::*;
pub use super::path_dirname::*;
pub use super::path_relative_to::*;
pub use super::permission_mode::*;
pub use super::pinned_section_layout::*;
pub use super::pinned_sessions::*;
pub use super::pointer_movement::*;
pub use super::placeholder_html::*;
pub use super::plan_mode::*;
pub use super::plan_usage::*;
pub use super::provider_form::*;
pub use super::providerModelsFetch::*;
pub use super::provider_presets::*;
pub use super::pure_preview::*;
pub use super::rc_devices::*;
pub use super::rcDevicesApi::*;
pub use super::read_output::*;
pub use super::resolve_local_path::*;
pub use super::resolve_relative_path::*;
pub use super::rive_inputs::*;
pub use super::rive_playback::*;
pub use super::root_key::*;
pub use super::search_highlight::*;
pub use super::secondary_model::*;
pub use super::server_auth::*;
pub use super::session_display_status::*;
pub use super::session_emoji::*;
pub use super::session_recency::*;
pub use super::session_route::*;
pub use super::session_worktree::*;
pub use super::session_stats::*;
pub use super::shortcut_keys::*;
pub use super::shell_danger::*;
pub use super::slash_commands::*;
pub use super::snapshot_sync::*;
pub use super::source_mapped_text::*;
pub use super::step_timing::*;
pub use super::storage::*;
pub use super::strip_surrounding_quotes::*;
pub use super::submenu_placement::*;
pub use super::swarm_mode::*;
pub use super::task_output::*;
pub use super::tool_text::*;
pub use super::tower_mode::*;
pub use super::transcript_search::*;
pub use super::transcript_select_all::*;
pub use super::ui_preferences::*;
pub use super::upgrade::*;
pub use super::workspace_order::*;
pub use super::worktree_disk_reminder::*;
pub use super::workspace_path_input::*;
pub use super::workspace_picker::*;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::activity_summary::*",
    "super::boot_stage::*",
    "super::browser_tool_name::*",
    "super::computer_use_tool_name::*",
    "super::client_visibility::*",
    "super::clipboard::*",
    "super::code_language::*",
    "super::connect_issue::*",
    "super::cron_humanize::*",
    "super::cron_schedule::*",
    "super::desktop_flag::*",
    "super::emojiData::*",
    "super::effort_switch::*",
    "super::favicon_ink::*",
    "super::file_type_icon::*",
    "super::file_url_path::*",
    "super::follow_scroll::*",
    "super::transcriptScroll::*",
    "super::transcriptStability::*",
    "super::font_metadata::*",
    "super::bundled_fonts::*",
    "super::format_duration::*",
    "super::format_message_time::*",
    "super::formatTokens::*",
    "super::cache_hint::*",
    "super::format_zoned_date_time::*",
    "super::git_status_summary::*",
    "super::host_display::*",
    "super::is_absolute_local_path::*",
    "super::log::*",
    "super::managed_workspace::*",
    "super::merge_workspaces::*",
    "super::media_mime::*",
    "super::model_display::*",
    "super::model_thinking::*",
    "super::model_switch_confirm::*",
    "super::native_workspace_drop::*",
    "super::normalize_tool_name::*",
    "super::notify_user::*",
    "super::oauth_login_cards::*",
    "super::open_groups::*",
    "super::parse_cron_tool_result::*",
    "super::parse_swarm_result::*",
    "super::parse_task_tool_result::*",
    "super::parse_wait_for_result::*",
    "super::native_path::*",
    "super::normalize_relative_path::*",
    "super::panel_roots::*",
    "super::path_basename::*",
    "super::path_dirname::*",
    "super::path_relative_to::*",
    "super::permission_mode::*",
    "super::pinned_section_layout::*",
    "super::pinned_sessions::*",
    "super::pointer_movement::*",
    "super::placeholder_html::*",
    "super::plan_mode::*",
    "super::plan_usage::*",
    "super::provider_form::*",
    "super::providerModelsFetch::*",
    "super::provider_presets::*",
    "super::pure_preview::*",
    "super::rc_devices::*",
    "super::rcDevicesApi::*",
    "super::read_output::*",
    "super::resolve_local_path::*",
    "super::resolve_relative_path::*",
    "super::rive_inputs::*",
    "super::rive_playback::*",
    "super::root_key::*",
    "super::search_highlight::*",
    "super::secondary_model::*",
    "super::server_auth::*",
    "super::session_display_status::*",
    "super::session_emoji::*",
    "super::session_recency::*",
    "super::session_route::*",
    "super::session_worktree::*",
    "super::session_stats::*",
    "super::shortcut_keys::*",
    "super::shell_danger::*",
    "super::slash_commands::*",
    "super::snapshot_sync::*",
    "super::source_mapped_text::*",
    "super::step_timing::*",
    "super::storage::*",
    "super::strip_surrounding_quotes::*",
    "super::submenu_placement::*",
    "super::swarm_mode::*",
    "super::task_output::*",
    "super::tool_text::*",
    "super::tower_mode::*",
    "super::transcript_search::*",
    "super::transcript_select_all::*",
    "super::ui_preferences::*",
    "super::upgrade::*",
    "super::workspace_order::*",
    "super::worktree_disk_reminder::*",
    "super::workspace_path_input::*",
    "super::workspace_picker::*"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
