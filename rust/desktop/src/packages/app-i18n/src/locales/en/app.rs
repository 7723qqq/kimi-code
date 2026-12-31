//! Mirror of `packages/app-i18n/src/locales/en/app.ts` (locale data, 40 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/app.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "connecting": "Connecting…",
  "connectingStageAuth": "Checking sign-in…",
  "connectingStageServer": "Connecting to the Kimi Code service…",
  "connectingStageConfig": "Loading configuration…",
  "connectingStageSessions": "Loading sessions…",
  "connectingStageSession": "Opening session…",
  "connectingRetrySuffix": " (retry {n})",
  "connectingIssueNetworkTitle": "Cannot connect",
  "connectingIssueNetworkMessage": "Check your network connection and make sure the Kimi Code service is still running.",
  "connectingIssueTimeoutTitle": "Response timed out",
  "connectingIssueTimeoutMessage": "Still retrying automatically — please wait.",
  "connectingIssueApiTitle": "Request failed",
  "connectingIssueUnknownTitle": "Connection problem",
  "externalLinkOpenFailedTitle": "Couldn't open link",
  "externalLinkOpenFailedMessage": "Couldn't open your browser. Copy the link and open it manually",
  "externalLinkOpenFailedCopy": "Copy link",
  "externalLinkOpenFailedCopied": "Link copied",
  "externalLinkOpenFailedOk": "OK",
  "screenshotSaveFailedTitle": "Couldn't save screenshot",
  "screenshotSaveFailedMessage": "Choose another location and try again",
  "menuFile": "File",
  "menuEdit": "Edit",
  "menuView": "View",
  "menuHelp": "Help",
  "applicationMenu": "Application menu",
  "quitConfirmTitle": "Quit Kimi Code?",
  "quitConfirmMessage": "Sessions are still in progress on this machine and will be interrupted if you quit.",
  "quitConfirmMessageRemoteControl": "Remote Control is running. Quitting the app will stop it",
  "quitConfirmMessageBusyAndRemoteControl": "Sessions are still in progress and will be interrupted. Remote Control is also running — quitting the app will stop it",
  "quitConfirmQuit": "Quit",
  "quitConfirmCancel": "Cancel",
  "restartConfirmTitle": "Restart Kimi Code?",
  "restartConfirmAction": "Restart",
  "updateRestartTitle": "Restart and update Kimi Code?",
  "updateRestartMessage": "Sessions are still in progress on this machine and will be interrupted by the restart.",
  "updateRestartMessageSessions": "These sessions are still in progress and will be interrupted by the restart:",
  "updateRestartMoreSessions": "and {count} more",
  "updateRestartMessageRemoteControl": "Remote Control is running and will be interrupted by the restart",
  "updateRestartContinueSessions": "Continue these sessions after restart",
  "updateRestartConfirm": "Restart & Update"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("connecting", "Connecting…"),
        ("connectingStageAuth", "Checking sign-in…"),
        ("connectingStageServer", "Connecting to the Kimi Code service…"),
        ("connectingStageConfig", "Loading configuration…"),
        ("connectingStageSessions", "Loading sessions…"),
        ("connectingStageSession", "Opening session…"),
        ("connectingRetrySuffix", " (retry {n})"),
        ("connectingIssueNetworkTitle", "Cannot connect"),
        ("connectingIssueNetworkMessage", "Check your network connection and make sure the Kimi Code service is still running."),
        ("connectingIssueTimeoutTitle", "Response timed out"),
        ("connectingIssueTimeoutMessage", "Still retrying automatically — please wait."),
        ("connectingIssueApiTitle", "Request failed"),
        ("connectingIssueUnknownTitle", "Connection problem"),
        ("externalLinkOpenFailedTitle", "Couldn't open link"),
        ("externalLinkOpenFailedMessage", "Couldn't open your browser. Copy the link and open it manually"),
        ("externalLinkOpenFailedCopy", "Copy link"),
        ("externalLinkOpenFailedCopied", "Link copied"),
        ("externalLinkOpenFailedOk", "OK"),
        ("screenshotSaveFailedTitle", "Couldn't save screenshot"),
        ("screenshotSaveFailedMessage", "Choose another location and try again"),
        ("menuFile", "File"),
        ("menuEdit", "Edit"),
        ("menuView", "View"),
        ("menuHelp", "Help"),
        ("applicationMenu", "Application menu"),
        ("quitConfirmTitle", "Quit Kimi Code?"),
        ("quitConfirmMessage", "Sessions are still in progress on this machine and will be interrupted if you quit."),
        ("quitConfirmMessageRemoteControl", "Remote Control is running. Quitting the app will stop it"),
        ("quitConfirmMessageBusyAndRemoteControl", "Sessions are still in progress and will be interrupted. Remote Control is also running — quitting the app will stop it"),
        ("quitConfirmQuit", "Quit"),
        ("quitConfirmCancel", "Cancel"),
        ("restartConfirmTitle", "Restart Kimi Code?"),
        ("restartConfirmAction", "Restart"),
        ("updateRestartTitle", "Restart and update Kimi Code?"),
        ("updateRestartMessage", "Sessions are still in progress on this machine and will be interrupted by the restart."),
        ("updateRestartMessageSessions", "These sessions are still in progress and will be interrupted by the restart:"),
        ("updateRestartMoreSessions", "and {count} more"),
        ("updateRestartMessageRemoteControl", "Remote Control is running and will be interrupted by the restart"),
        ("updateRestartContinueSessions", "Continue these sessions after restart"),
        ("updateRestartConfirm", "Restart & Update"),
    ]
}
