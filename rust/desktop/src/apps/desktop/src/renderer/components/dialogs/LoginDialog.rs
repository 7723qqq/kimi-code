//! Desktop methods ported from renderer/components/dialogs/LoginDialog.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

pub fn format_seconds(s: i64) -> String {
    let clamped = s.max(0);
    format!("{}:{:02}", clamped / 60, clamped % 60)
}

impl Desktop {

    pub fn start_login(&mut self, region: Option<String>, cx: &mut Context<Self>) {
        self.start_login_flow(region, cx);
    }

    pub fn on_platform_success(&mut self, cx: &mut Context<Self>) {
        self.login_flow = None;
        self.login_flow_started = None;
        self.login_success_deadline = None;
        self.login_poll_inflight = false;
        self.login_next_poll_at = None;
        let _ = self.cmd_tx.send(UiCmd::FetchUserInfo);
        cx.notify();
    }

    pub fn copy_link(&mut self, cx: &mut Context<Self>) -> bool {
        let uri = self
            .login_flow
            .as_ref()
            .and_then(|f| f.get("verification_uri_complete"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if uri.is_empty() {
            return false;
        }
        let complete = login_url_with_source(uri);
        cx.write_to_clipboard(ClipboardItem::new_string(complete));
        self.login_copied = true;
        cx.notify();
        true
    }

    pub fn reopen_verification(&self) -> bool {
        let uri = self
            .login_flow
            .as_ref()
            .and_then(|f| f.get("verification_uri_complete"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let complete = login_url_with_source(uri);
        if complete.starts_with("http://") || complete.starts_with("https://") {
            open_url(&complete);
            true
        } else {
            false
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.login_flow.is_some() {
            self.login_start_cancelled = true;
            self.settings_act(
                "account",
                "DELETE",
                "/api/v1/oauth/login".into(),
                None,
                cx,
            );
        }
        self.login_flow = None;
        self.login_flow_started = None;
        self.login_poll_inflight = false;
        self.login_start_inflight = false;
        self.login_next_poll_at = None;
        self.login_success_deadline = None;
        cx.notify();
    }

    pub fn start_login_flow(&mut self, region: Option<String>, cx: &mut Context<Self>) {
        if let Some(r) = region {
            self.login_active_region = Some(r);
        }
        self.login_flow = Some(json!({ "status": "starting" }));
        self.login_flow_started = None;
        self.login_copied = false;
        self.login_auto_blocked = false;
        self.login_poll_failures = 0;
        self.login_poll_inflight = false;
        self.login_poll_error = false;
        self.login_next_poll_at = None;
        self.login_success_deadline = None;
        self.login_last_tick = -1;
        self.login_start_cancelled = false;
        self.login_start_inflight = true;
        self.login_start_with_region = self.login_active_region.is_some();
        let body = match &self.login_active_region {
            Some(r) => json!({ "region": r }),
            None => json!({}),
        };
        self.settings_act(
            "account",
            "POST",
            "/api/v1/oauth/login".into(),
            Some(body),
            cx,
        );
    }

    pub fn poll_login_now(&mut self, cx: &mut Context<Self>) {
        let pending = matches!(
            self.login_flow
                .as_ref()
                .and_then(|f| f.get("status"))
                .and_then(Value::as_str),
            Some("pending")
        );
        if !pending || self.login_poll_inflight || self.login_start_inflight {
            return;
        }
        self.login_poll_inflight = true;
        self.login_next_poll_at = None;
        self.settings_act("account", "GET", "/api/v1/oauth/login".into(), None, cx);
    }

    pub fn schedule_login_poll(&mut self) {
        let interval = self
            .login_flow
            .as_ref()
            .and_then(|f| f.get("interval"))
            .and_then(Value::as_i64)
            .unwrap_or(5)
            .max(1);
        self.login_next_poll_at =
            Some(std::time::Instant::now() + Duration::from_secs(interval as u64));
    }

    pub fn login_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        let Some(flow) = self.login_flow.clone() else {
            return false;
        };
        let status = flow
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if status == "pending" {
            let secs = flow.get("expires_in").and_then(Value::as_i64).unwrap_or(0);
            let left = match self.login_flow_started {
                Some(t0) => secs
                    .saturating_sub(t0.elapsed().as_secs() as i64)
                    .max(0),
                None => secs,
            };
            if left != self.login_last_tick {
                self.login_last_tick = left;
                changed = true;
            }
            if !self.login_poll_inflight
                && !self.login_start_inflight
                && !self.login_poll_error
            {
                if let Some(at) = self.login_next_poll_at {
                    if std::time::Instant::now() >= at {
                        self.poll_login_now(cx);
                    }
                }
            }
        } else if status == "authenticated" {
            if let Some(deadline) = self.login_success_deadline {
                if std::time::Instant::now() >= deadline {
                    self.login_flow = None;
                    self.login_flow_started = None;
                    self.login_success_deadline = None;
                    self.login_poll_inflight = false;
                    self.login_next_poll_at = None;
                    let _ = self.cmd_tx.send(UiCmd::FetchUserInfo);
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn ensure_login_region_probe(&mut self) {
        if self.login_region_probe_started {
            return;
        }
        self.login_region_probe_started = true;
        let _ = self.cmd_tx.send(UiCmd::SettingsAction(
            "account".into(),
            "GET".into(),
            "/api/v1/oauth/region".into(),
            None,
        ));
    }

    pub fn login_choice_cards(
        &mut self,
        th: Theme,
        cx: &mut Context<Self>,
        id_prefix: &'static str,
        cards: Vec<(Option<String>, String, Option<String>)>,
        fallback: (String, Option<String>),
    ) -> AnyElement {
        let support = self.login_region_support.clone();
        let disabled = support.is_none();
        let list: Vec<(Option<String>, String, Option<String>)> =
            if support.as_deref() == Some("unsupported") {
                vec![(None, fallback.0, fallback.1)]
            } else {
                cards
            };
        let mut col = div().flex().flex_col().gap(px(8.)).w_full();
        for (ix, (region, title, hint)) in list.into_iter().enumerate() {
            let mut card = div()
                .id((id_prefix, ix))
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(7.))
                .border(px(1.))
                .border_color(th.line)
                .text_color(if disabled { th.faint } else { th.text })
                .child(div().text_size(px(13.)).child(title));
            if let Some(hint) = hint {
                card = card.child(
                    div()
                        .text_size(px(12.))
                        .text_color(if disabled { th.faint } else { th.muted })
                        .child(hint),
                );
            }
            if !disabled {
                let region_pick = region.clone();
                card = card
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.start_login_flow(region_pick.clone(), cx);
                        }),
                    );
            }
            col = col.child(card);
        }
        col.into_any_element()
    }

    pub fn login_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let flow = self.login_flow.clone()?;
        let locale = self.locale();
        let status = flow.get("status").and_then(Value::as_str).unwrap_or("");
        let uri = flow
            .get("verification_uri_complete")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let error_message = flow
            .get("error_message")
            .and_then(Value::as_str)
            .unwrap_or("");
        let mut col = div().flex().flex_col().gap(px(8.));
        let mut foot = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1());
        let mk_btn = |id: &'static str,
                      label: String,
                      primary: bool,
                      th: Theme,
                      cx: &mut Context<Self>,
                      on_click: for<'a, 'b, 'c, 'd, 'e> fn(
                        &'a mut Desktop,
                        &'b MouseDownEvent,
                        &'c mut gpui_kit::Window,
                        &'d mut Context<'e, Desktop>,
                      )| {
            let mut btn = div()
                .id(id)
                .flex_none()
                .px(px(12.))
                .py(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(13.))
                .child(label);
            btn = if primary {
                btn.bg(th.accent).text_color(hsla(0.0, 0.0, 1.0, 1.0))
            } else {
                btn.border(px(1.))
                    .border_color(th.line)
                    .text_color(th.text)
            };
            btn.on_mouse_down(MouseButton::Left, cx.listener(on_click))
        };
        match status {
            "starting" => {
                col = col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(locale, "login.starting")),
                );
                foot = foot.child(mk_btn(
                    "login-start-cancel",
                    t(locale, "common.cancel").to_string(),
                    false,
                    th,
                    cx,
                    |this, _ev, _w, cx| {
                        this.login_start_cancelled = true;
                        this.login_flow = None;
                        this.login_next_poll_at = None;
                        cx.notify();
                    },
                ));
            }
            "pending" => {
                let secs = flow
                    .get("expires_in")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let started = self.login_flow_started;
                let left = match started {
                    Some(t0) => secs
                        .saturating_sub(t0.elapsed().as_secs() as i64)
                        .max(0),
                    None => secs,
                };
                let time = format!("{}:{:02}", left / 60, left % 60);
                if self.login_auto_blocked {
                    col = col.child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.text)
                            .child(t(locale, "login.blocked_title")),
                    );
                    col = col.child(
                        div()
                            .text_size(px(13.))
                            .text_color(th.text)
                            .child(t(locale, "login.blocked_hint")),
                    );
                } else {
                    col = col.child(
                        div()
                            .text_size(px(13.))
                            .text_color(th.text)
                            .child(
                                t(locale, "login.opened_hint")
                                    .replace("{time}", &time),
                            ),
                    );
                }
                let uri_copy = login_url_with_source(&uri);
                foot = foot.child(
                    div()
                        .id("login-copy")
                        .flex_none()
                        .px(px(10.))
                        .py(px(5.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(if self.login_copied {
                            th.accent
                        } else {
                            th.muted
                        })
                        .child(t(
                            locale,
                            if self.login_copied {
                                "login.copied"
                            } else {
                                "login.copy_link"
                            },
                        ))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                if !uri_copy.is_empty() {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        uri_copy.clone(),
                                    ));
                                    this.login_copied = true;
                                    cx.notify();
                                }
                            }),
                        ),
                );
                if self.login_auto_blocked {
                    let uri_blocked = login_url_with_source(&uri);
                    col = col.child(
                        div()
                            .id("login-blocked-open")
                            .flex_none()
                            .px(px(12.))
                            .py(px(5.))
                            .rounded(px(6.))
                            .bg(th.accent)
                            .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .child(t(locale, "login.authorize"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |_this, _ev, _w, _cx| {
                                    if !uri_blocked.is_empty() {
                                        open_url(&uri_blocked);
                                    }
                                }),
                            ),
                    );
                } else {
                    let uri_manual = login_url_with_source(&uri);
                    foot = foot.child(
                        div()
                            .id("login-manual-open")
                            .flex_none()
                            .px(px(12.))
                            .py(px(5.))
                            .rounded(px(7.))
                            .border(px(1.))
                            .border_color(th.line)
                            .cursor_pointer()
                            .text_size(px(13.))
                            .text_color(th.text)
                            .child(t(locale, "login.authorize"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |_this, _ev, _w, _cx| {
                                    if !uri_manual.is_empty() {
                                        open_url(&uri_manual);
                                    }
                                }),
                            ),
                    );
                }
                foot = foot.child(mk_btn(
                    "login-poll",
                    t(locale, "login.check_status").to_string(),
                    false,
                    th,
                    cx,
                    |this, _ev, _w, cx| {
                        this.poll_login_now(cx);
                    },
                ));
                foot = foot.child(mk_btn(
                    "login-cancel",
                    t(locale, "common.cancel").to_string(),
                    false,
                    th,
                    cx,
                    |this, _ev, _w, cx| {
                        this.settings_act(
                            "account",
                            "DELETE",
                            "/api/v1/oauth/login".into(),
                            None,
                            cx,
                        );
                        this.login_flow = None;
                        this.login_poll_inflight = false;
                        this.login_start_inflight = false;
                        this.login_next_poll_at = None;
                        this.login_success_deadline = None;
                    },
                ));
            }
            "authenticated" => {
                col = col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(locale, "login.success")),
                );
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(locale, "login.success_hint")),
                );
            }
            "denied" => {
                col = col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.danger)
                        .child(t(locale, "login.denied_title")),
                );
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(locale, "login.expired_hint")),
                );
            }
            "expired" | "cancelled" => {
                col = col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.danger)
                        .child(t(locale, "login.expired_title")),
                );
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(locale, "login.expired_hint")),
                );
            }
            _ => {
                if self.login_poll_error {
                    col = col.child(
                        div()
                            .text_size(px(13.))
                            .text_color(th.warning)
                            .child(t(locale, "login.poll_error_title")),
                    );
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(t(locale, "login.poll_error_hint")),
                    );
                } else {
                    col = col.child(
                        div()
                            .text_size(px(13.))
                            .text_color(th.warning)
                            .child(t(locale, "login.failed_title")),
                    );
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(if error_message.is_empty() {
                                t(locale, "login.error_hint").to_string()
                            } else {
                                error_message.to_string()
                            }),
                    );
                }
            }
        }
        if status != "pending" && status != "authenticated" && status != "starting" {
            foot = foot.child(mk_btn(
                "login-retry",
                t(locale, "login.retry").to_string(),
                true,
                th,
                cx,
                |this, _ev, _w, cx| {
                    this.start_login_flow(None, cx);
                },
            ));
            foot = foot.child(mk_btn(
                "login-close",
                t(locale, "common.close").to_string(),
                false,
                th,
                cx,
                |this, _ev, _w, cx| {
                    this.login_flow = None;
                    this.login_poll_inflight = false;
                    this.login_start_inflight = false;
                    this.login_next_poll_at = None;
                    this.login_success_deadline = None;
                    cx.notify();
                },
            ));
        }
        col = col.child(foot);
        Some(
            div()
                .mx(px(16.))
                .mt(px(8.))
                .rounded(px(18.))
                .border(px(1.))
                .border_color(th.line)
                .bg(th.bg)
                .shadow_sm()
                .px(px(16.))
                .py(px(12.))
                .child(col)
                .into_any_element(),
        )
    }
}
