//! Mirror of `packages/app-i18n/src/locales/en/filePreview.ts` (locale data, 35 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/filePreview.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "empty": "Select a file on the left to preview",
  "loading": "Loading…",
  "copy": "Copy",
  "copied": "Copied",
  "copyPath": "Copy path",
  "openInEditor": "Open",
  "openInSystemBrowser": "Open in system browser",
  "openInPanelBrowser": "Open in side panel browser",
  "openFailed": "Could not open the file",
  "reveal": "Reveal",
  "download": "Download",
  "close": "Close",
  "moreActions": "More actions",
  "refresh": "Refresh",
  "assumedResolution": "Resolved against the current project: {path}",
  "truncatedNotice": "Large file: showing only the first {shown} of {total}. Download it to view the full content",
  "csvTruncatedNotice": "Too many rows: showing only the first {shown} of {total} rows",
  "metadata": "Metadata",
  "markdownCode": "Code",
  "preview": "Preview",
  "source": "Source",
  "fit": "Fit",
  "actual": "Actual",
  "pdfNoPreview": "This PDF cannot be embedded here. Download it to view.",
  "unsupportedFormat": "This file format can't be previewed yet",
  "copyCode": "Copy code",
  "goToLine": "Line number",
  "errors": {
    "emptyPath": "File path is empty",
    "unsupportedPath": "URLs and remote paths cannot be previewed",
    "outsideWorkspace": "Only files inside the current project can be previewed",
    "isDirectory": "Select a file instead of a directory",
    "notFound": "File no longer exists or was moved",
    "notFoundInWorkspace": "Can't find {path} in the current project. It may belong to another directory",
    "tooLarge": "File is too large to preview",
    "loadFailed": "Unable to read this file"
  }
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("empty", "Select a file on the left to preview"),
        ("loading", "Loading…"),
        ("copy", "Copy"),
        ("copied", "Copied"),
        ("copyPath", "Copy path"),
        ("openInEditor", "Open"),
        ("openInSystemBrowser", "Open in system browser"),
        ("openInPanelBrowser", "Open in side panel browser"),
        ("openFailed", "Could not open the file"),
        ("reveal", "Reveal"),
        ("download", "Download"),
        ("close", "Close"),
        ("moreActions", "More actions"),
        ("refresh", "Refresh"),
        ("assumedResolution", "Resolved against the current project: {path}"),
        ("truncatedNotice", "Large file: showing only the first {shown} of {total}. Download it to view the full content"),
        ("csvTruncatedNotice", "Too many rows: showing only the first {shown} of {total} rows"),
        ("metadata", "Metadata"),
        ("markdownCode", "Code"),
        ("preview", "Preview"),
        ("source", "Source"),
        ("fit", "Fit"),
        ("actual", "Actual"),
        ("pdfNoPreview", "This PDF cannot be embedded here. Download it to view."),
        ("unsupportedFormat", "This file format can't be previewed yet"),
        ("copyCode", "Copy code"),
        ("goToLine", "Line number"),
        ("errors.emptyPath", "File path is empty"),
        ("errors.unsupportedPath", "URLs and remote paths cannot be previewed"),
        ("errors.outsideWorkspace", "Only files inside the current project can be previewed"),
        ("errors.isDirectory", "Select a file instead of a directory"),
        ("errors.notFound", "File no longer exists or was moved"),
        ("errors.notFoundInWorkspace", "Can't find {path} in the current project. It may belong to another directory"),
        ("errors.tooLarge", "File is too large to preview"),
        ("errors.loadFailed", "Unable to read this file"),
    ]
}
