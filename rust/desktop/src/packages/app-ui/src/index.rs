//! Port of `packages/app-ui/src/index.ts` (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-ui/src/index.ts";

pub use super::composables::dialog_stack::DialogStack;
pub use super::composables::menu_stack::{MenuStack, MenuSurfaceEntry};
pub use super::composables::ime_composition::ImeCompositionState;
pub use super::composables::menu_navigation::{focus_menu_container_item, menu_navigation_index};
pub use super::lib::select_menu::{compute_select_menu_layout, should_block_behind_scroll};
pub use super::lib::terminal_theme::{TerminalTheme, TERMINAL_ANSI_SLOTS, TERMINAL_MINIMUM_CONTRAST_RATIO};


pub const EXPORT_SURFACE: &[&str] = &[
    "super::composables::dialog_stack::DialogStack",
    "super::composables::menu_stack::{MenuStack, MenuSurfaceEntry}",
    "super::composables::ime_composition::ImeCompositionState",
    "super::composables::menu_navigation::{focus_menu_container_item, menu_navigation_index}",
    "super::lib::select_menu::{compute_select_menu_layout, should_block_behind_scroll}",
    "super::lib::terminal_theme::{TerminalTheme, TERMINAL_ANSI_SLOTS, TERMINAL_MINIMUM_CONTRAST_RATIO}"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
