//! Port of packages/product/src/ui-preferences/common/keys.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "packages/product/src/ui-preferences/common/keys.ts";

pub const UI_PREFERENCE_VALUE_MAX_BYTES: usize = 64 * 1024;
pub const UI_PREFERENCES_DOCUMENT_MAX_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiPreferenceMerge {
    Scalar,
    Set,
    Ordered,
    Flag,
    Map,
}

pub const UI_PREFERENCE_KEYS_SIDEBAR_PINNED_SESSIONS: &str = "sidebar.pinned_sessions";
pub const UI_PREFERENCE_KEYS_SIDEBAR_PINNED_WORKSPACES: &str = "sidebar.pinned_workspaces";
pub const UI_PREFERENCE_KEYS_SIDEBAR_PINNED_ORDER: &str = "sidebar.pinned_order";
pub const UI_PREFERENCE_KEYS_SIDEBAR_WORKSPACE_ORDER: &str = "sidebar.workspace_order";
pub const UI_PREFERENCE_KEYS_SIDEBAR_WORKSPACE_SORT: &str = "sidebar.workspace_sort";
pub const UI_PREFERENCE_KEYS_SIDEBAR_WORKSPACE_RECENCY_FLOOR: &str =
    "sidebar.workspace_recency_floor";
pub const UI_PREFERENCE_KEYS_SIDEBAR_HIDDEN_WORKSPACE_IDS: &str = "sidebar.hidden_workspace_ids";
pub const UI_PREFERENCE_KEYS_SIDEBAR_COLLAPSED_WORKSPACES: &str = "sidebar.collapsed_workspaces";
pub const UI_PREFERENCE_KEYS_SIDEBAR_PINNED_COLLAPSED: &str = "sidebar.pinned_collapsed";
pub const UI_PREFERENCE_KEYS_SIDEBAR_SESSIONS_SECTION_COLLAPSED: &str =
    "sidebar.sessions_section_collapsed";
pub const UI_PREFERENCE_KEYS_SIDEBAR_PINNED_SESSION_DISPLAY_MODE: &str =
    "sidebar.pinned_session_display_mode";
pub const UI_PREFERENCE_KEYS_SIDEBAR_VIEW_MODE: &str = "sidebar.view_mode";
pub const UI_PREFERENCE_KEYS_SIDEBAR_RECENT_EMOJIS: &str = "sidebar.recent_emojis";
pub const UI_PREFERENCE_KEYS_MODELS_RECENT_IDS: &str = "models.recent_ids";
pub const UI_PREFERENCE_KEYS_COMPOSER_RUNNING_SEND_MODE: &str = "composer.running_send_mode";
pub const UI_PREFERENCE_KEYS_ONBOARDING_COMPLETED: &str = "onboarding.completed";
pub const UI_PREFERENCE_KEYS_RUNNING_SEND_STEER_TIP_DISMISSED: &str =
    "notice.running_send_steer_tip_dismissed";
pub const UI_PREFERENCE_KEYS_CLI_SESSION_IMPORT_NOTICE_DISMISSED: &str =
    "notice.cli_session_import_dismissed";

pub const UI_PREFERENCE_DEFINITIONS: &[(&str, UiPreferenceMerge)] = &[
    ("sidebar.pinned_sessions", UiPreferenceMerge::Set),
    ("sidebar.pinned_workspaces", UiPreferenceMerge::Set),
    ("sidebar.pinned_order", UiPreferenceMerge::Ordered),
    ("sidebar.workspace_order", UiPreferenceMerge::Ordered),
    ("sidebar.workspace_sort", UiPreferenceMerge::Scalar),
    ("sidebar.workspace_recency_floor", UiPreferenceMerge::Map),
    ("sidebar.hidden_workspace_ids", UiPreferenceMerge::Set),
    ("sidebar.collapsed_workspaces", UiPreferenceMerge::Set),
    ("sidebar.pinned_collapsed", UiPreferenceMerge::Scalar),
    ("sidebar.sessions_section_collapsed", UiPreferenceMerge::Scalar),
    ("sidebar.pinned_session_display_mode", UiPreferenceMerge::Scalar),
    ("sidebar.view_mode", UiPreferenceMerge::Scalar),
    ("sidebar.recent_emojis", UiPreferenceMerge::Ordered),
    ("models.recent_ids", UiPreferenceMerge::Ordered),
    ("composer.running_send_mode", UiPreferenceMerge::Scalar),
    ("onboarding.completed", UiPreferenceMerge::Flag),
    ("notice.running_send_steer_tip_dismissed", UiPreferenceMerge::Flag),
    ("notice.cli_session_import_dismissed", UiPreferenceMerge::Flag),
];

pub fn ui_preference_definition(key: &str) -> UiPreferenceMerge {
    UI_PREFERENCE_DEFINITIONS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, m)| *m)
        .unwrap_or(UiPreferenceMerge::Scalar)
}

/// Matches `/^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$/`.
pub fn is_ui_preference_key(key: &str) -> bool {
    let segments: Vec<&str> = key.split('.').collect();
    if segments.len() < 2 {
        return false;
    }
    segments.iter().all(|seg| {
        let mut bytes = seg.bytes();
        match bytes.next() {
            Some(b) if b.is_ascii_lowercase() => {
                bytes.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            }
            _ => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{TS_SOURCE, UI_PREFERENCE_VALUE_MAX_BYTES, UI_PREFERENCES_DOCUMENT_MAX_BYTES, UiPreferenceMerge, UI_PREFERENCE_KEYS_SIDEBAR_PINNED_SESSIONS, UI_PREFERENCE_KEYS_SIDEBAR_PINNED_WORKSPACES, UI_PREFERENCE_KEYS_SIDEBAR_PINNED_ORDER, UI_PREFERENCE_KEYS_SIDEBAR_WORKSPACE_ORDER, UI_PREFERENCE_KEYS_SIDEBAR_WORKSPACE_SORT, UI_PREFERENCE_KEYS_SIDEBAR_WORKSPACE_RECENCY_FLOOR, UI_PREFERENCE_KEYS_SIDEBAR_HIDDEN_WORKSPACE_IDS, UI_PREFERENCE_KEYS_SIDEBAR_COLLAPSED_WORKSPACES, UI_PREFERENCE_KEYS_SIDEBAR_PINNED_COLLAPSED, UI_PREFERENCE_KEYS_SIDEBAR_SESSIONS_SECTION_COLLAPSED, UI_PREFERENCE_KEYS_SIDEBAR_PINNED_SESSION_DISPLAY_MODE, UI_PREFERENCE_KEYS_SIDEBAR_VIEW_MODE, UI_PREFERENCE_KEYS_SIDEBAR_RECENT_EMOJIS, UI_PREFERENCE_KEYS_MODELS_RECENT_IDS, UI_PREFERENCE_KEYS_COMPOSER_RUNNING_SEND_MODE, UI_PREFERENCE_KEYS_ONBOARDING_COMPLETED, UI_PREFERENCE_KEYS_RUNNING_SEND_STEER_TIP_DISMISSED, UI_PREFERENCE_KEYS_CLI_SESSION_IMPORT_NOTICE_DISMISSED, UI_PREFERENCE_DEFINITIONS, ui_preference_definition, is_ui_preference_key};

    #[core::prelude::v1::test]
    fn key_pattern_matches_ts_regex() {
        assert!(is_ui_preference_key("sidebar.pinned_sessions"));
        assert!(!is_ui_preference_key("sidebar"));
        assert!(!is_ui_preference_key("Sidebar.x"));
        assert!(!is_ui_preference_key("sidebar..x"));
        assert!(!is_ui_preference_key("sidebar.x-"));
    }

    #[core::prelude::v1::test]
    fn definitions_default_to_scalar() {
        assert_eq!(ui_preference_definition("sidebar.pinned_sessions"), UiPreferenceMerge::Set);
        assert_eq!(ui_preference_definition("unknown.key"), UiPreferenceMerge::Scalar);
    }
}