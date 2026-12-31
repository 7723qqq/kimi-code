//! Desktop methods ported from renderer/components/BusinessMembershipRevokedDialog.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn membership_revoked_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.membership_revoked_open {
            return None;
        }
        let locale = self.locale();
        let mut col = div().flex().flex_col().gap(px(8.));
        col = col.child(
            div()
                .text_size(px(15.))
                .line_height(px(21.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(t(locale, "mr.title")),
        );
        col = col.child(
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(th.text)
                .child(t(locale, "mr.body")),
        );
        col = col.child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1())
                .child(
                    div()
                        .id("mr-confirm")
                        .flex_none()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .bg(th.accent)
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                        .child(t(locale, "mr.confirm"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.membership_revoked_open = false;
                                this.auth_signed_in = Some(false);
                                this.open_settings_section("account", cx);
                                this.settings_act(
                                    "account",
                                    "POST",
                                    "/api/v1/oauth/logout".into(),
                                    Some(json!({})),
                                    cx,
                                );
                                this.start_login_flow(None, cx);
                                cx.notify();
                            }),
                        ),
                ),
        );
        Some(
            div()
                .mx(px(16.))
                .mt(px(8.))
                .rounded(px(18.))
                .border(px(1.))
                .border_color(th.danger)
                .bg(th.bg)
                .shadow_sm()
                .px(px(16.))
                .py(px(12.))
                .child(col)
                .into_any_element(),
        )
    }
}

fn on_confirm(acknowledging: &mut bool, acknowledge: &mut dyn FnMut() -> bool) -> bool {
    if *acknowledging {
        return false;
    }
    *acknowledging = true;
    let cleared = acknowledge();
    *acknowledging = false;
    cleared
}
