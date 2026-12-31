//! Mirror of `packages/app-i18n/src/locales/en/account.ts` (locale data, 25 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/account.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "title": "Account",
  "subtitle": "Manage your account",
  "devices": "Devices",
  "navigation": "Account navigation",
  "signOut": "Log out",
  "signOutFailed": "Log out failed. Check your connection and try again",
  "workspaceSection": "Workspace",
  "personalWorkspace": "Personal workspace",
  "businessWorkspace": "Business workspace",
  "unnamedWorkspace": "Not set",
  "moreWorkspaces": "More workspaces",
  "searchWorkspaces": "Search workspaces",
  "noMatchingWorkspaces": "No matching workspaces",
  "clearSearch": "Clear search",
  "loadingWorkspaces": "Loading workspaces…",
  "loadWorkspacesFailed": "Unable to load workspaces",
  "retryWorkspaces": "Retry",
  "switchSuccessToast": "Switched to {name}. Usage will be billed accordingly.",
  "switchFailedTitle": "Unable to switch workspace",
  "switchBusyMessage": "Finish or stop the active response before switching workspaces.",
  "workspaceDisabledTitle": "Business workspace disabled",
  "workspaceDisabledHint": "Disabled. Contact your workspace administrator.",
  "membershipRevokedTitle": "Removed from Business Workspace",
  "membershipRevokedBody": "You have been removed from Business Membership. Your access to the workspace will no longer be available. Please log in again. If you have any questions, please contact your business administrator.",
  "membershipRevokedConfirm": "Confirm"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("title", "Account"),
        ("subtitle", "Manage your account"),
        ("devices", "Devices"),
        ("navigation", "Account navigation"),
        ("signOut", "Log out"),
        ("signOutFailed", "Log out failed. Check your connection and try again"),
        ("workspaceSection", "Workspace"),
        ("personalWorkspace", "Personal workspace"),
        ("businessWorkspace", "Business workspace"),
        ("unnamedWorkspace", "Not set"),
        ("moreWorkspaces", "More workspaces"),
        ("searchWorkspaces", "Search workspaces"),
        ("noMatchingWorkspaces", "No matching workspaces"),
        ("clearSearch", "Clear search"),
        ("loadingWorkspaces", "Loading workspaces…"),
        ("loadWorkspacesFailed", "Unable to load workspaces"),
        ("retryWorkspaces", "Retry"),
        ("switchSuccessToast", "Switched to {name}. Usage will be billed accordingly."),
        ("switchFailedTitle", "Unable to switch workspace"),
        ("switchBusyMessage", "Finish or stop the active response before switching workspaces."),
        ("workspaceDisabledTitle", "Business workspace disabled"),
        ("workspaceDisabledHint", "Disabled. Contact your workspace administrator."),
        ("membershipRevokedTitle", "Removed from Business Workspace"),
        ("membershipRevokedBody", "You have been removed from Business Membership. Your access to the workspace will no longer be available. Please log in again. If you have any questions, please contact your business administrator."),
        ("membershipRevokedConfirm", "Confirm"),
    ]
}
