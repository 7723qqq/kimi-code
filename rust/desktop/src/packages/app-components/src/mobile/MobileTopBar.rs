//! Desktop methods ported from mobile/MobileTopBar.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn mobile_topbar_el(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let row = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id));
        let ws_label = match row {
            Some(r) => {
                let root = if r.workspace_root.is_empty() {
                    r.cwd.clone()
                } else {
                    r.workspace_root.clone()
                };
                let b = path_basename(&root);
                if b.is_empty() {
                    t(self.locale(), "mobile.openSwitcher").to_string()
                } else {
                    b
                }
            }
            None => t(self.locale(), "mobile.openSwitcher").to_string(),
        };
        let title = row.map(|r| r.title.clone()).unwrap_or_default();
        let busy = row.map(|r| r.busy).unwrap_or(false);
        let pending_kind = self.pending.as_ref().map(|p| p.kind.clone());
        let has_approval = matches!(pending_kind.as_deref(), Some(k) if k != "question")
            || !self.approval_pending.is_empty();
        let has_question = pending_kind.as_deref() == Some("question")
            || !self.pending_questions().is_empty();
        let running = busy || (self.selected.is_some() && self.is_running);
        let failed = self.selected.is_some()
            && !running
            && self
                .view
                .get("turns")
                .and_then(Value::as_array)
                .and_then(|turns| turns.last())
                .map(|turn| {
                    matches!(conversation::turn_result(turn.clone()), Ok(r) if r == "failed")
                })
                .unwrap_or(false);
        let is_unread = self
            .selected
            .as_ref()
            .and_then(|id| self.unread.get(id).copied())
            .unwrap_or(false)
            && !busy;
        let status = mobile_topbar_status(has_approval, has_question, running, failed, is_unread);
        let approval_label = t(self.locale(), "workspace.awaitingPermission").to_string();
        let question_label = t(self.locale(), "workspace.awaitingAnswer").to_string();
        let aborted_label = t(self.locale(), "workspace.aborted").to_string();
        let pill = |bg: Hsla, bd: Hsla, fg: Hsla, label: String| {
            div()
                .flex_none()
                .px(px(6.))
                .py(px(1.))
                .rounded(px(6.))
                .border(px(0.5))
                .border_color(bd)
                .bg(bg)
                .text_size(px(11.))
                .text_color(fg)
                .child(label)
        };
        div()
            .id("mobile-topbar")
            .h(px(50.))
            .flex_none()
            .flex()
            .items_center()
            .px(px(12.))
            .bg(th.bg)
            .border_b(px(0.5))
            .border_color(th.line)
            .child(
                div()
                    .id("mobile-topbar-main")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .when(status == "awaiting-approval", |d| {
                        d.child(pill(th.warning_soft, th.warning_bd, th.warning, approval_label.clone()))
                    })
                    .when(status == "awaiting-question", |d| {
                        d.child(pill(th.accent_soft, th.accent, th.accent, question_label.clone()))
                    })
                    .when(status == "running", |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .text_color(th.accent)
                                .child("◌"),
                        )
                    })
                    .when(status == "aborted", |d| {
                        d.child(pill(th.danger_soft, th.danger_bd, th.danger, aborted_label.clone()))
                    })
                    .when(status == "unread", |d| {
                        d.child(div().w(px(7.)).h(px(7.)).rounded_full().bg(th.accent).flex_none())
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(16.))
                            .text_color(th.muted)
                            .child(ws_label),
                    )
                    .when(!title.is_empty(), |d| {
                        d.child(div().text_size(px(16.)).text_color(th.faint).child("/"))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(th.text)
                                    .child(title.clone()),
                            )
                    })
                    .child(div().flex_none().text_size(px(14.)).text_color(th.muted).child("⌄"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, window, cx| {
                            this.show_mobile_switcher = true;
                            this.show_mobile_settings = false;
                            let input = this.mobile_ws_input.clone();
                            input.update(cx, |state, cx| {
                                state.set_value("", window, cx);
                            });
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .id("mobile-topbar-settings")
                    .w(px(44.))
                    .h(px(44.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_none()
                    .text_size(px(17.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .child("⚙")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.open_settings_section("general", cx);
                        }),
                    ),
            )
            .into_any_element()
    }
}
