//! Mirror of `packages/app-i18n/src/locales/en/devices.ts` (locale data, 27 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/devices.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "title": "Remote Control devices",
  "subtitle": "Pick a device to continue",
  "refresh": "Refresh",
  "connectable": "Connectable",
  "unavailable": "Unavailable",
  "online": "Online",
  "offline": "Offline",
  "offlineTitle": "The device you’re trying to access is offline",
  "backHome": "Back to home",
  "emptyTitle": "No devices yet",
  "emptyHint": "Turn on Remote Control in Kimi Code on your computer — the device will show up here",
  "docsLink": "Remote Control docs",
  "allOfflineHint": "Device offline — turn on Remote Control in Kimi Code on that computer to bring it back",
  "loadFailed": "Failed to load devices",
  "deviceCount": "{count}/{max} devices",
  "menuLabel": "Device actions",
  "rename": "Rename",
  "renameFailed": "Rename failed. Please try again",
  "deactivate": "Take offline",
  "delete": "Delete",
  "renameTitle": "Rename device",
  "renamePlaceholder": "Device name",
  "deactivateTitle": "Take {name} offline",
  "deactivateHint": "Once offline, the remote link to this device will stop working until you turn Remote Control back on in Kimi Code on the host machine",
  "deleteTitle": "Delete {name}",
  "deleteHint": "Once deleted, the device is removed from the list until you turn Remote Control back on in Kimi Code on the host machine",
  "actionFailed": "Action failed. Check your connection and try again."
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("title", "Remote Control devices"),
        ("subtitle", "Pick a device to continue"),
        ("refresh", "Refresh"),
        ("connectable", "Connectable"),
        ("unavailable", "Unavailable"),
        ("online", "Online"),
        ("offline", "Offline"),
        ("offlineTitle", "The device you’re trying to access is offline"),
        ("backHome", "Back to home"),
        ("emptyTitle", "No devices yet"),
        ("emptyHint", "Turn on Remote Control in Kimi Code on your computer — the device will show up here"),
        ("docsLink", "Remote Control docs"),
        ("allOfflineHint", "Device offline — turn on Remote Control in Kimi Code on that computer to bring it back"),
        ("loadFailed", "Failed to load devices"),
        ("deviceCount", "{count}/{max} devices"),
        ("menuLabel", "Device actions"),
        ("rename", "Rename"),
        ("renameFailed", "Rename failed. Please try again"),
        ("deactivate", "Take offline"),
        ("delete", "Delete"),
        ("renameTitle", "Rename device"),
        ("renamePlaceholder", "Device name"),
        ("deactivateTitle", "Take {name} offline"),
        ("deactivateHint", "Once offline, the remote link to this device will stop working until you turn Remote Control back on in Kimi Code on the host machine"),
        ("deleteTitle", "Delete {name}"),
        ("deleteHint", "Once deleted, the device is removed from the list until you turn Remote Control back on in Kimi Code on the host machine"),
        ("actionFailed", "Action failed. Check your connection and try again."),
    ]
}
