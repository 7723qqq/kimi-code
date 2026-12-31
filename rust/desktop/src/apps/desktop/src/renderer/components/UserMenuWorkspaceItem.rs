//! Port of `apps/desktop/src/renderer/components/UserMenuWorkspaceItem.vue` (104 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/UserMenuWorkspaceItem.vue";
pub const TS_LINES: usize = 104;

pub const TS_FUNCTIONS: &[&str] = &["avatarShape", "avatarSrc", "showInitial", "statusKind"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub workspace: Value,
    pub avatarSrc: Option<String>,
    pub initial: String,
    pub subtitle: String,
    pub tooltip: String,
    pub disabled: bool,
    pub switching: bool,
    pub role: String,
}

pub fn avatar_shape(kind: &str) -> &'static str {
    if kind == "personal" { "circle" } else { "square" }
}

pub fn effective_avatar_src<'a>(kind: &str, avatar_src: Option<&'a str>) -> Option<&'a str> {
    if kind == "personal" {
        avatar_src.filter(|s| !s.is_empty())
    } else {
        None
    }
}

pub fn show_initial(kind: &str, avatar_src: Option<&str>) -> bool {
    kind == "business" || effective_avatar_src(kind, avatar_src).is_none()
}

pub fn status_kind(switching: bool, current: bool) -> &'static str {
    if switching {
        "spinner"
    } else if current {
        "check"
    } else {
        "none"
    }
}

pub fn user_menu_workspace_item_el(
    name: &str,
    kind: &str,
    props: &Props,
    current: bool,
) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let is_circle = avatar_shape(kind) == "circle";
    let status = status_kind(props.switching, current);
    let badge = if show_initial(kind, props.avatarSrc.as_deref()) {
        props.initial.clone()
    } else {
        "•".to_string()
    };
    div()
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .bg(if current { th.accent_soft } else { th.bg })
        .child(
            div()
                .w(px(22.0))
                .h(px(22.0))
                .rounded(px(if is_circle { 999.0 } else { 5.0 }))
                .bg(th.surface)
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(th.text_strong)
                .child(badge),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_xs()
                        .text_color(if props.disabled { th.faint } else { th.text })
                        .child(name.to_string()),
                )
                .child(div().text_xs().text_color(th.faint).child(props.subtitle.clone())),
        )
        .when(status != "none", |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(th.accent)
                    .child(if status == "spinner" { "…" } else { "✓" }),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_avatar_and_status_for_workspace_kind() {
        assert_eq!(avatar_shape("personal"), "circle");
        assert_eq!(avatar_shape("business"), "square");
        assert_eq!(effective_avatar_src("personal", Some("https://a/img.png")), Some("https://a/img.png"));
        assert_eq!(effective_avatar_src("business", Some("https://a/img.png")), None);
        assert!(!show_initial("personal", Some("https://a/img.png")));
        assert!(show_initial("business", Some("https://a/img.png")));
        assert_eq!(status_kind(true, true), "spinner");
        assert_eq!(status_kind(false, true), "check");
        assert_eq!(status_kind(false, false), "none");
    }
}
