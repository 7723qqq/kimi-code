//! Port of `packages/app-components/src/admin/SessionAdminMenu.vue` (87 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/admin/SessionAdminMenu.vue";
pub const TS_LINES: usize = 87;

pub const TS_FUNCTIONS: &[&str] = &["canBatchArchive", "canBatchRestore", "showsOpenAction"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SessionAdminMenuMode", "type"),
    ("SessionAdminMenuAction", "type"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionAdminMenuMode {
    Single,
    RowActions,
    Multi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionAdminMenuAction {
    Open,
    Rename,
    Fork,
    Export,
    Archive,
    Restore,
}

pub fn shows_open_action(mode: SessionAdminMenuMode) -> bool {
    mode == SessionAdminMenuMode::Single
}

pub fn can_batch_archive(open_count: usize) -> bool {
    open_count > 0
}

pub fn can_batch_restore(done_count: usize) -> bool {
    done_count > 0
}

pub fn session_admin_menu_el(
    mode: SessionAdminMenuMode,
    open_count: usize,
    done_count: usize,
    th: Theme,
) -> Div {
    let mut menu = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .p(px(4.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .text_size(px(12.))
        .text_color(th.text);
    if shows_open_action(mode) {
        menu = menu.child(div().rounded(px(6.)).px(px(8.)).py(px(4.)).child("Open"));
    }
    if can_batch_archive(open_count) {
        menu = menu.child(div().rounded(px(6.)).px(px(8.)).py(px(4.)).child(format!("Archive ({open_count})")));
    }
    if can_batch_restore(done_count) {
        menu = menu.child(div().rounded(px(6.)).px(px(8.)).py(px(4.)).child(format!("Restore ({done_count})")));
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn gates_single_and_batch_admin_menu_actions() {
        assert!(shows_open_action(SessionAdminMenuMode::Single));
        assert!(!shows_open_action(SessionAdminMenuMode::RowActions));
        assert!(!shows_open_action(SessionAdminMenuMode::Multi));
        assert!(!can_batch_archive(0));
        assert!(can_batch_archive(2));
        assert!(!can_batch_restore(0));
        assert!(can_batch_restore(1));
    }
}
