//! Port of `packages/app-components/src/chat/WorkspaceRecentSessions.vue` (145 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/WorkspaceRecentSessions.vue";
pub const TS_LINES: usize = 145;

pub const TS_FUNCTIONS: &[&str] = &["rowIconName", "rowIconClass"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sessions: Vec<Value>,
}

pub fn open_session_admin(open: &mut impl FnMut()) {
    open();
}

pub fn select_session(session_id: &str, select: &mut impl FnMut(&str)) {
    select(session_id);
}

pub fn row_icon_name(archived: bool) -> &'static str {
    if archived {
        "state-done"
    } else {
        "state-open"
    }
}

pub fn row_icon_class(archived: bool) -> &'static str {
    if archived {
        "wrs-ico--done"
    } else {
        "wrs-ico--open"
    }
}

pub fn workspace_recent_sessions_el(items: &[(String, bool)], th: Theme) -> Div {
    let mut list = div().flex().flex_col().gap(px(4.));
    for (title, archived) in items {
        list = list.child(
            div()
                .rounded(px(8.))
                .bg(th.surface)
                .px(px(10.))
                .py(px(6.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .child(div().flex_none().text_color(if *archived { th.faint } else { th.success }).child(if *archived { "✓" } else { "●" }))
                .child(div().flex_1().min_w_0().truncate().text_color(th.text).child(title.clone())),
        );
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_archived_flag_to_session_state_icon_and_class() {
        assert_eq!(row_icon_name(true), "state-done");
        assert_eq!(row_icon_name(false), "state-open");
        assert_eq!(row_icon_class(true), "wrs-ico--done");
        assert_eq!(row_icon_class(false), "wrs-ico--open");
    }
}
