//! Port of `packages/app-core/src/api/index.ts` (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-core/src/api/index.ts";

pub use super::createKimiWebApi::createKimiWebApi;
pub use super::config::{build_rest_url, build_super_agent_ws_url, build_ws_url};
pub use super::daemon::event_reducer::{
    build_agent_error_notice, create_initial_state, is_model_turn_error_notice, reduce_app_event,
};
pub use super::daemon::slice_equality::{shallow_equal_array, shallow_equal_record};
pub use super::errors::{
    is_daemon_api_error, is_page_token_mismatch_error, session_occupied_holder_display_name,
    worktree_remove_failure, DaemonApiError, FS_PATH_NOT_FOUND_CODE,
};


pub const EXPORT_SURFACE: &[&str] = &[
    "super::createKimiWebApi::createKimiWebApi",
    "super::config::{build_rest_url, build_super_agent_ws_url, build_ws_url}",
    "super::daemon::event_reducer::{ build_agent_error_notice, create_initial_state, is_model_turn_error_notice, reduce_app_event, }",
    "super::daemon::slice_equality::{shallow_equal_array, shallow_equal_record}",
    "super::errors::{ is_daemon_api_error, is_page_token_mismatch_error, session_occupied_holder_display_name, worktree_remove_failure, DaemonApiError, FS_PATH_NOT_FOUND_CODE, }"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
