//! Desktop methods ported from dialogs/ModelSwitchConfirmDialog.rs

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

    pub fn try_model_switch_confirm(
        &mut self,
        target: &str,
        mid: &str,
        _cx: &mut Context<Self>,
    ) -> bool {
        let Some(cfg) = self.cc_model_switch.clone() else {
            return false;
        };
        if cfg.get("enable").and_then(Value::as_bool) != Some(true) {
            return false;
        }
        let Some(row) = self.sessions.iter().find(|s| s.id == target).cloned() else {
            return false;
        };
        let from_alias = row.model.clone();
        if from_alias.is_empty() || from_alias == mid {
            return false;
        }
        let from_up = self.cc_upstream(&from_alias);
        let to_up = self.cc_upstream(mid);
        let has_history = !row.last_prompt.is_empty() || !self.lines.is_empty();
        let session_type = if has_history { "old" } else { "new" };
        let includes = |v: &Value, id: &str| -> bool {
            match v {
                Value::String(s) if s == "*" => true,
                Value::String(s) => s == id,
                Value::Array(a) => a.iter().any(|x| x.as_str() == Some(id)),
                _ => false,
            }
        };
        let matched = cfg
            .get("rules")
            .and_then(Value::as_array)
            .and_then(|rules| {
                rules
                    .iter()
                    .find(|r| {
                        let st = r.get("session_type").and_then(Value::as_str).unwrap_or("all");
                        if st != "all" && st != session_type {
                            return false;
                        }
                        r.get("from").map(|v| includes(v, &from_up)).unwrap_or(false)
                            && r.get("to").map(|v| includes(v, &to_up)).unwrap_or(false)
                    })
                    .cloned()
            });
        let Some(rule) = matched else {
            return false;
        };
        let to_display = self
            .models
            .iter()
            .find(|m| m.id == mid)
            .map(|m| {
                if m.label.is_empty() {
                    mid.to_string()
                } else {
                    m.label.clone()
                }
            })
            .unwrap_or_else(|| mid.to_string());
        let hint = rule
            .get("hint")
            .and_then(|h| resolve_localized(h, self.locale()));
        let warning = rule
            .get("warning")
            .and_then(|w| resolve_localized(w, self.locale()));
        self.ms_pending = Some(MsPending {
            session_id: target.to_string(),
            to_id: mid.to_string(),
            to_display,
            session_type: session_type.to_string(),
            hint,
            warning,
            from_model: from_alias,
        });
        true
    }

    pub fn apply_model_switch(&mut self, sid: &str, to_id: &str, cx: &mut Context<Self>) {
        let _ = self
            .cmd_tx
            .send(UiCmd::SetModel(sid.to_string(), to_id.to_string()));
        if !to_id.is_empty() && to_id != self.cc_default_model {
            self.settings_act(
                "config",
                "POST",
                "/api/v1/config".into(),
                Some(json!({ "default_model": to_id })),
                cx,
            );
            self.cc_default_model = to_id.to_string();
        }
    }

    pub fn ms_run_action(&mut self, action: &str, cx: &mut Context<Self>) {
        let Some(p) = self.ms_pending.take() else {
            return;
        };
        match action {
            "continue" => self.apply_model_switch(&p.session_id, &p.to_id, cx),
            "compact" => {
                self.start_pending_compact("model-switch", &p.session_id, &p.from_model, &p.to_id, cx)
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn ms_dialog_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.ms_pending.as_ref()?;
        let locale = self.locale();
        let old = p.session_type == "old";
        let mut col = div().flex().flex_col().gap(px(8.));
        col = col.child(
            div()
                .text_size(px(15.))
                .line_height(px(21.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(t(locale, "ms.title")),
        );
        if old {
            col = col.child(
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(th.text)
                    .child(t(locale, "ms.prompt").replace("{model}", &p.to_display)),
            );
        }
        if let Some(hint) = &p.hint {
            col = col.child(
                div()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(hint.clone()),
            );
        }
        if let Some(warning) = &p.warning {
            col = col.child(
                div()
                    .text_size(px(13.))
                    .text_color(th.warning)
                    .child(warning.clone()),
            );
        }
        if old {
            for (ix, (act, title_key, desc_key)) in [
                ("compact", "ms.compact", "ms.compact_desc"),
                ("continue", "ms.continue_opt", "ms.continue_desc"),
            ]
            .iter()
            .enumerate()
            {
                let act_owned = act.to_string();
                col = col.child(
                    div()
                        .id(("ms-option", ix))
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .border(px(1.))
                        .border_color(th.line)
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(th.text)
                                .child(t(locale, title_key)),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(t(locale, desc_key)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.ms_run_action(&act_owned, cx);
                            }),
                        ),
                );
            }
        }
        let mut foot = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1());
        foot = foot.child(
            div()
                .id("ms-cancel")
                .flex_none()
                .px(px(12.))
                .py(px(5.))
                .rounded(px(6.))
                .border(px(1.))
                .border_color(th.line)
                .cursor_pointer()
                .text_size(px(13.))
                .text_color(th.text)
                .child(t(locale, "ms.cancel"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.ms_run_action("cancel", cx);
                    }),
                ),
        );
        if !old {
            foot = foot.child(
                div()
                    .id("ms-confirm")
                    .flex_none()
                    .px(px(12.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .bg(th.accent)
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                    .child(t(locale, "ms.confirm"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.ms_run_action("continue", cx);
                        }),
                    ),
            );
        }
        col = col.child(foot);
        Some(
            div()
                .mx(px(16.))
                .mt(px(8.))
                .rounded(px(10.))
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

fn choose<'a>(action: &'a str) -> &'a str {
    action
}
