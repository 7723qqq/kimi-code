//! Desktop methods ported from dialogs/CacheHintDialog.rs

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

    pub fn ch_pref_enabled(&self) -> bool {
        let prefs = read_local_json_for_init();
        prefs
            .get("cacheHint")
            .and_then(Value::as_bool)
            .unwrap_or(true)
    }

    pub fn ch_activity_ms_for(&self, sid: &str) -> Option<i64> {
        let row_ms = self
            .sessions
            .iter()
            .find(|s| s.id == sid)
            .and_then(|s| parse_iso_secs(&s.updated_at))
            .map(|s| s * 1000);
        let stored_ms = if self.ch_activity_session == sid {
            self.ch_last_activity_ms
        } else {
            None
        };
        match (row_ms, stored_ms) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    pub fn ch_eval_hint(&self, sid: &str, with_floor: bool) -> Option<(i64, i64)> {
        if !self.ch_pref_enabled() {
            return None;
        }
        let config = self.cc_cache_hint.as_ref()?;
        let row = self.sessions.iter().find(|s| s.id == sid)?;
        if row.model.is_empty() {
            return None;
        }
        let last = self.ch_activity_ms_for(sid)?;
        if self.ch_prompted_activity == Some(last) {
            return None;
        }
        let rule = config.get("config")?.get(row.model.as_str())?;
        let min_tokens = rule.get("min_tokens_to_hint")?.as_f64()? as i64;
        let duration_s = rule.get("cache_duration")?.as_f64()? as i64;
        let tokens = self.ctx_tokens as i64;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let idle_ms = now - last;
        if idle_ms < 0 {
            return None;
        }
        if with_floor && idle_ms < 60_000 {
            return None;
        }
        if idle_ms <= duration_s * 1000 {
            return None;
        }
        if tokens < min_tokens {
            return None;
        }
        Some((idle_ms / 1000, tokens))
    }

    pub fn ch_disable_pref(&mut self) {
        let path = kimi_home().join("desktop-prefs.json");
        let mut prefs = read_local_json_for_init();
        if !prefs.is_object() {
            prefs = json!({});
        }
        prefs
            .as_object_mut()
            .unwrap()
            .insert("cacheHint".to_string(), Value::Bool(false));
        let _ = write_json_atomic(&path, &prefs);
    }

    pub fn ch_continue_payload(&mut self, cx: &mut Context<Self>) {
        self.ch_payload = None;
        self.ch_bypass_once = true;
        self.do_send_inner(None, cx);
    }

    pub fn ch_run_action(&mut self, action: &str, cx: &mut Context<Self>) {
        let Some(st) = self.ch_state.take() else {
            return;
        };
        match action {
            "dismiss" => {
                self.ch_payload = None;
            }
            "never" => {
                self.ch_disable_pref();
                self.ch_continue_payload(cx);
                return;
            }
            "continue" => {
                self.ch_continue_payload(cx);
                return;
            }
            "compact" => {
                let kind = if st.has_payload {
                    "cache-send"
                } else {
                    "cache-compact"
                };
                self.start_pending_compact(kind, &st.session_id, "", "", cx);
            }
            "new" => {
                if !self.gate_submit_for_trust(cx) {
                    return;
                }
                let payload = self.ch_payload.take();
                self.close_current_session_to_empty();
                if let Some((text, atts, skills)) = payload {
                    self.starting = true;
                    let pills_backup = std::mem::take(&mut self.pending_inline_pills);
                    let text = expand_inline_pills(&text, &pills_backup);
                    let req = self.new_session_worktree_request();
                    let sent = self
                        .cmd_tx
                        .send(UiCmd::NewSessionWithText(
                            text,
                            atts,
                            skills,
                            self.swarm_on,
                            self.tower_on,
                            req,
                        ))
                        .is_ok();
                    if !sent {
                        self.pending_inline_pills = pills_backup;
                        self.starting = false;
                        self.status = t(self.locale(), "ch.new_failed").to_string();
                    }
                }
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn ch_dialog_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let st = self.ch_state.as_ref()?;
        let locale = self.locale();
        let title = t(locale, "ch.title")
            .replace("{idle}", &format_idle_duration(st.idle_secs))
            .replace("{tokens}", &formatTokens::formatTokens(st.tokens));
        let mut col = div().flex().flex_col().gap(px(8.));
        col = col.child(
            div()
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(title),
        );
        col = col.child(
            div()
                .text_size(px(13.))
                .text_color(th.muted)
                .child(t(locale, "ch.expired")),
        );
        for (ix, (act, label_key, desc_key)) in [
            ("compact", "ch.compact_label", "ch.compact_desc"),
            ("new", "ch.new_label", "ch.new_desc"),
            ("continue", "ch.continue_label", "ch.continue_desc"),
            ("never", "ch.never_label", ""),
        ]
        .iter()
        .enumerate()
        {
            let act_owned = act.to_string();
            let mut opt = div()
                .id(("ch-option", ix))
                .w_full()
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .border(px(0.5))
                .border_color(th.line)
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.text)
                        .child(t(locale, label_key)),
                );
            if !desc_key.is_empty() {
                opt = opt.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(locale, desc_key)),
                );
            }
            col = col.child(
                opt.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        this.ch_run_action(&act_owned, cx);
                    }),
                ),
            );
        }
        col = col.child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .child(div().flex_1())
                .child(
                    div()
                        .id("ch-dismiss")
                        .flex_none()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .border(px(0.5))
                        .border_color(th.line)
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(locale, "ch.dismiss"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.ch_run_action("dismiss", cx);
                            }),
                        ),
                ),
        );
        Some(
            div()
                .mx(px(16.))
                .mt(px(8.))
                .rounded(px(10.))
                .border(px(0.5))
                .border_color(th.line)
                .bg(th.raised)
                .shadow_sm()
                .px(px(16.))
                .py(px(12.))
                .child(col)
                .into_any_element(),
        )
    }
}
