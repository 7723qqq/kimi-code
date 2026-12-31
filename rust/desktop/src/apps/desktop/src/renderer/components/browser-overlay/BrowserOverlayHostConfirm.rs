//! Port of `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayHostConfirm.vue` (30 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayHostConfirm.vue";
pub const TS_LINES: usize = 30;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const HOST_CONFIRM_TITLE_KEY: &str = "browserReference.discardDraftTitle";
pub const HOST_CONFIRM_MESSAGE_KEY: &str = "browserReference.discardDraftMessage";
pub const HOST_CONFIRM_CONFIRM_KEY: &str = "browserReference.discardDraftConfirm";
pub const HOST_CONFIRM_CANCEL_KEY: &str = "browserReference.discardDraftCancel";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayHostConfirmLabels {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub cancel_label: String,
}

pub fn browser_overlay_host_confirm_labels(
    translate: &dyn Fn(&str) -> String,
) -> BrowserOverlayHostConfirmLabels {
    BrowserOverlayHostConfirmLabels {
        title: translate(HOST_CONFIRM_TITLE_KEY),
        message: translate(HOST_CONFIRM_MESSAGE_KEY),
        confirm_label: translate(HOST_CONFIRM_CONFIRM_KEY),
        cancel_label: translate(HOST_CONFIRM_CANCEL_KEY),
    }
}

pub fn browser_overlay_host_confirm_open() -> bool {
    crate::apps::desktop::src::renderer::lib::browserOverlayDialog::browser_overlay_host_confirm_open()
}

pub fn resolve_host_confirm(confirmed: bool) -> Option<(u64, bool)> {
    crate::apps::desktop::src::renderer::lib::browserOverlayDialog::resolve_browser_overlay_host_confirm(confirmed)
}

pub fn browser_overlay_host_confirm_el(labels: &BrowserOverlayHostConfirmLabels, open: bool) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    if !open {
        return div().into_any_element();
    }
    div()
        .w(px(360.0))
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(div().text_sm().text_color(th.text_strong).child(labels.title.clone()))
        .child(div().text_xs().text_color(th.muted).child(labels.message.clone()))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(th.surface)
                        .text_xs()
                        .text_color(th.text)
                        .child(labels.cancel_label.clone()),
                )
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(th.danger)
                        .text_xs()
                        .text_color(th.bg)
                        .child(labels.confirm_label.clone()),
                ),
        )
        .into_any_element()
}
