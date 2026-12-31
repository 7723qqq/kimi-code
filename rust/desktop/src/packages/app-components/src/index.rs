//! Port of `packages/app-components/src/index.ts` (barrel re-exports).
//!
//! Only the groups whose Rust modules are registered in the module tree are
//! re-exported; the rest stay with their per-file ports.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-components/src/index.ts";

pub use super::admin::format_admin_time::format_admin_time;
pub use super::admin::page_items::page_items;
pub use super::dialogs::confirm_dialog_row::{ConfirmDialogCancelSource, ConfirmDialogRow, ConfirmDialogRowTone};
pub use super::settings::font_preview_chrome::{font_preview_chrome, FontPreviewChrome, FontPreviewPlatform};


pub const EXPORT_SURFACE: &[&str] = &[
    "super::admin::format_admin_time::format_admin_time",
    "super::admin::page_items::page_items",
    "super::dialogs::confirm_dialog_row::{ConfirmDialogCancelSource, ConfirmDialogRow, ConfirmDialogRowTone}",
    "super::settings::font_preview_chrome::{font_preview_chrome, FontPreviewChrome, FontPreviewPlatform}"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
