//! Mirror of `packages/app-i18n/src/locales/en/fileTree.ts` (locale data, 22 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/fileTree.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "searchPlaceholder": "Search files",
  "refresh": "Refresh",
  "emptyTitle": "Select a file to preview",
  "emptyHint": "Pick a file from the tree to preview it here",
  "emptyDir": "(Empty)",
  "loadError": "Failed to load files",
  "retry": "Retry",
  "copyPath": "Copy path",
  "copied": "Copied",
  "reveal": "Reveal in folder",
  "treeShow": "Show file tree",
  "treeHide": "Hide file tree",
  "settings": "File tree settings",
  "positionTitle": "File tree position",
  "positionLeft": "Left",
  "positionRight": "Right",
  "resize": "Resize file tree",
  "noSession": "No active session",
  "noResults": "No matching files",
  "switchRoot": "Switch file tree root",
  "symlinkFolder": "Symlinked folder",
  "symlinkFile": "Symlinked file"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("searchPlaceholder", "Search files"),
        ("refresh", "Refresh"),
        ("emptyTitle", "Select a file to preview"),
        ("emptyHint", "Pick a file from the tree to preview it here"),
        ("emptyDir", "(Empty)"),
        ("loadError", "Failed to load files"),
        ("retry", "Retry"),
        ("copyPath", "Copy path"),
        ("copied", "Copied"),
        ("reveal", "Reveal in folder"),
        ("treeShow", "Show file tree"),
        ("treeHide", "Hide file tree"),
        ("settings", "File tree settings"),
        ("positionTitle", "File tree position"),
        ("positionLeft", "Left"),
        ("positionRight", "Right"),
        ("resize", "Resize file tree"),
        ("noSession", "No active session"),
        ("noResults", "No matching files"),
        ("switchRoot", "Switch file tree root"),
        ("symlinkFolder", "Symlinked folder"),
        ("symlinkFile", "Symlinked file"),
    ]
}
