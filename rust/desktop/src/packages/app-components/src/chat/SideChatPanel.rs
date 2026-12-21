//! Desktop methods ported from chat/SideChatPanel.rs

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

    pub fn side_send_params(&self) -> (String, String, String, bool, bool) {
        let row = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id));
        match row {
            Some(r) => {
                let thinking = if !r.thinking_enabled {
                    "off".to_string()
                } else if !r.thinking_effort.is_empty() {
                    r.thinking_effort.clone()
                } else {
                    "on".to_string()
                };
                (
                    r.model.clone(),
                    thinking,
                    r.perm_mode.clone(),
                    r.plan_mode,
                    r.swarm_mode,
                )
            }
            None => (String::new(), String::new(), String::new(), false, false),
        }
    }

    pub fn restore_edit_pills(&mut self, raw: &str) -> String {
        let (cleaned, pills, skills) = extract_inline_pills(raw);
        self.pending_inline_pills = pills;
        for skill in skills {
            if !skill.0.is_empty() && !self.pending_skills.contains(&skill) {
                self.pending_skills.push(skill);
            }
        }
        cleaned
    }

    pub fn restore_side_inflight(&mut self) {
        if !self.side_inflight_attachments.is_empty() {
            let mut restored = std::mem::take(&mut self.side_inflight_attachments);
            restored.extend(std::mem::take(&mut self.pending_attachments));
            self.pending_attachments = restored;
        }
        if !self.side_inflight_skills.is_empty() {
            let mut restored = std::mem::take(&mut self.side_inflight_skills);
            restored.extend(std::mem::take(&mut self.pending_skills));
            self.pending_skills = restored;
        }
        self.side_sending = false;
        self.side_esc_armed_until = None;
    }

    pub fn stash_side_chat_draft(&mut self, cx: &mut Context<Self>) {
        let Some(agent) = self.side_agent.clone() else {
            return;
        };
        let text = self.side_input.read(cx).value().to_string();
        if text.is_empty() && self.pending_attachments.is_empty() {
            self.side_chat_drafts.remove(&agent);
            return;
        }
        let attachments = self.pending_attachments.clone();
        self.side_chat_drafts.insert(agent, (text, attachments));
    }

    pub fn side_chat_draft_prefill(&mut self, agent: &str, fallback: &str) -> String {
        match self.side_chat_drafts.get(agent).cloned() {
            Some((text, attachments)) => {
                if !attachments.is_empty() {
                    self.pending_attachments = attachments;
                }
                text
            }
            None => fallback.to_string(),
        }
    }

    pub fn dispatch_side_send(
        &mut self,
        session: String,
        agent: String,
        text: String,
        cx: &mut Context<Self>,
    ) {
        if self.side_sending {
            self.side_pending_text = Some(text);
            self.status = "侧边消息发送中，请稍候再试".into();
            cx.notify();
            return;
        }
        self.side_last_failed_text = text.trim().to_string();
        let attachments = std::mem::take(&mut self.pending_attachments);
        let skills = std::mem::take(&mut self.pending_skills);
        self.side_inflight_attachments = attachments.clone();
        self.side_inflight_skills = skills.clone();
        let (model, thinking, perm, plan, swarm) = self.side_send_params();
        let sent_agent = agent.clone();
        match self.cmd_tx.send(UiCmd::SideChatSend(
            session,
            agent,
            text,
            attachments,
            skills,
            model,
            thinking,
            perm,
            plan,
            swarm,
        )) {
            Ok(()) => {
                self.side_sending = true;
                self.side_chat_drafts.remove(&sent_agent);
            }
            Err(_) => {
                self.restore_side_inflight();
                self.side_error = Some("侧边发送失败：后端未连接".into());
            }
        }
        cx.notify();
    }

    pub fn side_send(&mut self, cx: &mut Context<Self>) {
        let (Some(session), Some(agent)) = (self.side_session.clone(), self.side_agent.clone())
        else {
            return;
        };
        let text = self.side_input.read(cx).value().to_string();
        if text.trim().is_empty() && self.pending_attachments.is_empty() {
            return;
        }
        self.dispatch_side_send(session, agent, text.trim().to_string(), cx);
    }

    pub fn side_lines_cached(&mut self) -> &Vec<TurnLine> {
        let turns: &[Value] = self
            .side_view
            .get("turns")
            .and_then(Value::as_array)
            .map(|a| a.as_slice())
            .unwrap_or(&[]);
        let fp = turns_fingerprint(turns);
        if fp != self.side_lines_key || (fp == 0 && turns.is_empty()) {
            self.side_lines_cache = format_turn_lines(turns);
            self.side_lines_key = fp;
        }
        &self.side_lines_cache
    }

    pub fn agent_lines_cached(&mut self, agent_id: &str) -> &Vec<TurnLine> {
        let empty_view;
        let view = match self.agent_views.get(agent_id) {
            Some(v) => v,
            None => {
                empty_view = json!({ "turns": [], "hasMore": false });
                &empty_view
            }
        };
        let turns: &[Value] = view
            .get("turns")
            .and_then(Value::as_array)
            .map(|a| a.as_slice())
            .unwrap_or(&[]);
        let fp = turns_fingerprint(turns);
        if self.agent_lines_key != (agent_id.to_string(), fp)
            || (fp == 0 && turns.is_empty())
        {
            self.agent_lines_cache = format_turn_lines(turns);
            self.agent_lines_key = (agent_id.to_string(), fp);
        }
        &self.agent_lines_cache
    }

    pub fn panel_sidechat_page(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let session_id = self.selected.clone();
        let Some(sid) = session_id else {
            return div()
                .px(px(16.))
                .py(px(16.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.select_sidechat")),
                )
                .into_any_element();
        };
        if self.side_agent.is_none() {
            let opening = self.side_opening_for.as_deref() == Some(sid.as_str());
            let user_closed = self.side_user_closed.as_deref() == Some(sid.as_str());
            if !opening && !user_closed && self.side_error.is_none() {
                self.side_opening_for = Some(sid.clone());
                self.side_session = Some(sid.clone());
                let _ = self.cmd_tx.send(UiCmd::SideChatOpen(sid));
            }
            let mut body = div()
                .px(px(16.))
                .py(px(16.))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(if opening {
                            "正在打开侧边聊天…".to_string()
                        } else {
                            self.side_error.clone().unwrap_or_else(|| "正在打开侧边聊天…".to_string())
                        }),
                );
            if self.side_error.is_some() {
                body = body.child(
                    div()
                        .id("sidechat-retry")
                        .px(px(10.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(self.locale(), "hdr.retry"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.side_error = None;
                                this.side_opening_for = None;
                                this.side_user_closed = None;
                                cx.notify();
                            }),
                        ),
                );
            }
            return body.into_any_element();
        }
        let agent_id = self.side_agent.clone().unwrap_or_default();
        if self.side_session.as_deref() != Some(sid.as_str()) {
            self.side_session = Some(sid.clone());
        }
        let side_lines = self.side_lines_cached().clone();
        let mut transcript = div()
            .id("sidechat-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.side_scroll)
            .flex()
            .flex_col()
            .gap_2()
            .px(px(12.))
            .py(px(12.));
        if side_lines.is_empty() {
            // SideChatPanel.vue:179-183 empty state: title + hint.
            transcript = transcript.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .mt(px(48.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(th.text)
                            .child(t(self.locale(), "sideChat.title").to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(t(self.locale(), "sideChat.empty").to_string()),
                    ),
            );
        }
        for line in &side_lines {
            let text = if line.kind == 5 && !line.system_text.is_empty() {
                line.system_text.clone()
            } else if line.kind == 3 {
                let head = format!("{} {}", line.tool_name, line.tool_summary).trim().to_string();
                if head.is_empty() { line.text.clone() } else { head }
            } else {
                line.text.clone()
            };
            if text.trim().is_empty() {
                continue;
            }
            transcript = match line.kind {
                0 => transcript.child(
                    div()
                        .w_full()
                        .flex()
                        .justify_end()
                        .child(
                            div()
                                .max_w(px(320.))
                                .bg(th.user_bubble)
                                .rounded(px(10.))
                                .px(px(10.))
                                .py(px(6.))
                                .text_size(px(13.))
                                .text_color(th.text)
                                .child(text),
                        ),
                ),
                2 => transcript.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(text),
                ),
                6 => transcript.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.danger)
                        .child(text),
                ),
                _ => transcript.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(text),
                ),
            };
        }
        let short_agent: String = agent_id.chars().take(12).collect();
        let mut root = div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(10.))
                    .py(px(8.))
                    .border_b(px(0.5))
                    .border_color(th.line)
                    .child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.sidechat")))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.faint)
                            .child(short_agent),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("sidechat-close")
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(if self.side_close_pending {
                                "确认关闭?"
                            } else {
                                "关闭"
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    if !this.side_close_pending {
                                        this.side_close_pending = true;
                                        cx.notify();
                                        return;
                                    }
                                    this.side_close_pending = false;
                                    if let (Some(s), Some(a)) =
                                        (this.side_session.clone(), this.side_agent.clone())
                                    {
                                        this.side_chat_drafts.remove(&a);
                                        this.side_esc_armed_until = None;
                                        if let Some(entries) = this.side_snapshots.get_mut(&s) {
                                            if this.side_active_ix < entries.len() {
                                                entries.remove(this.side_active_ix);
                                            }
                                            if this.side_active_ix >= entries.len() && !entries.is_empty() {
                                                this.side_active_ix = entries.len() - 1;
                                            }
                                        }
                                        this.side_user_closed = Some(s.clone());
                                        let _ = this.cmd_tx.send(UiCmd::SideChatClose(s, a));
                                    }
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .when(
                self.side_snapshots
                    .get(&sid)
                    .map(|v| v.len())
                    .unwrap_or(0)
                    >= 1,
                |d| {
                    let entries = self.side_snapshots.get(&sid).cloned().unwrap_or_default();
                    let mut tabs = div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .px(px(10.))
                        .py(px(4.))
                        .border_b(px(0.5))
                        .border_color(th.line);
                    for (six, (sagent, _sv, _si)) in entries.iter().enumerate() {
                        let active = six == self.side_active_ix;
                        let label = tr_fmt(self.locale(), "侧聊 {}", &[(six + 1).to_string()]);
                        let agent_c = sagent.clone();
                        tabs = tabs.child(
                            div()
                                .id(("sidechat-tab-chip", six))
                                .flex()
                                .items_center()
                                .gap_1()
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .when(active, |x| x.bg(th.selected_soft))
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(if active { th.text } else { th.muted })
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .id(("sidechat-tab-close", six))
                                        .flex_none()
                                        .px(px(2.))
                                        .text_size(px(11.))
                                        .text_color(th.muted)
                                        .child("×")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, _w, cx| {
                                                cx.stop_propagation();
                                                let sess = this.selected.clone().unwrap_or_default();
                                                if let Some(entries2) =
                                                    this.side_snapshots.get_mut(&sess)
                                                {
                                                    if six < entries2.len() {
                                                        let removed = entries2.remove(six);
                                                        this.side_chat_drafts.remove(&removed.0);
                                                        if this.side_esc_armed_until.as_ref().map_or(false, |(armed_agent, _)| armed_agent == &removed.0) {
                                                            this.side_esc_armed_until = None;
                                                        }
                                                        let _ = this.cmd_tx.send(UiCmd::SideChatClose(
                                                            sess.clone(),
                                                            removed.0.clone(),
                                                        ));
                                                    }
                                                    if six == this.side_active_ix {
                                                        if entries2.is_empty() {
                                                            this.side_agent = None;
                                                            this.side_session = None;
                                                            this.side_opening_for = None;
                                                            this.side_user_closed =
                                                                Some(sess.clone());
                                                        } else {
                                                            let nix = six.min(entries2.len() - 1);
                                                            this.side_active_ix = nix;
                                                            let (a2, v2, i2) = entries2[nix].clone();
                                                            let restored2 = match this.side_chat_drafts.get(&a2).cloned() {
                                                                Some((draft_text, draft_atts)) => {
                                                                    if !draft_atts.is_empty() {
                                                                        this.pending_attachments = draft_atts;
                                                                    }
                                                                    draft_text
                                                                }
                                                                None => i2,
                                                            };
                                                            this.side_agent = Some(a2);
                                                            this.side_session = Some(sess.clone());
                                                            this.side_view = v2;
                                                            this.side_loaded = true;
                                                            this.agent_prefill_pending.push((
                                                                this.side_input.clone(),
                                                                restored2,
                                                            ));
                                                        }
                                                    } else if six < this.side_active_ix {
                                                        this.side_active_ix -= 1;
                                                    }
                                                }
                                                let _ = agent_c.clone();
                                                cx.notify();
                                            }),
                                        ),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        if six == this.side_active_ix {
                                            return;
                                        }
                                        this.stash_side_chat_draft(cx);
                                        this.side_esc_armed_until = None;
                                        let sess = this.selected.clone().unwrap_or_default();
                                        let cur_input =
                                            this.side_input.read(cx).value().to_string();
                                        if let Some(entries2) =
                                            this.side_snapshots.get_mut(&sess)
                                        {
                                            if this.side_active_ix < entries2.len() {
                                                entries2[this.side_active_ix] = (
                                                    this.side_agent.clone().unwrap_or_default(),
                                                    this.side_view.clone(),
                                                    cur_input,
                                                );
                                            }
                                            if six < entries2.len() {
                                                let (a2, v2, i2) = entries2[six].clone();
                                                let restored_draft = match this.side_chat_drafts.get(&a2).cloned() {
                                                    Some((draft_text, draft_atts)) => {
                                                        if !draft_atts.is_empty() {
                                                            this.pending_attachments = draft_atts;
                                                        }
                                                        draft_text
                                                    }
                                                    None => i2,
                                                };
                                                this.side_active_ix = six;
                                                this.side_agent = Some(a2);
                                                this.side_session = Some(sess.clone());
                                                this.side_view = v2;
                                                this.side_loaded = true;
                                                this.agent_prefill_pending
                                                    .push((this.side_input.clone(), restored_draft));
                                            }
                                        }
                                        cx.notify();
                                    }),
                                ),
                        );
                    }
                    tabs = tabs.child(
                        div()
                            .id("sidechat-tab-new")
                            .w(px(22.))
                            .h(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .hover(|x| x.bg(th.hover))
                            .child("+")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    if let Some(sess) = this.selected.clone() {
                                        this.stash_side_chat_draft(cx);
                                        this.side_esc_armed_until = None;
                                        let cur_input =
                                            this.side_input.read(cx).value().to_string();
                                        if let Some(entries2) =
                                            this.side_snapshots.get_mut(&sess)
                                        {
                                            if this.side_active_ix < entries2.len() {
                                                entries2[this.side_active_ix] = (
                                                    this.side_agent.clone().unwrap_or_default(),
                                                    this.side_view.clone(),
                                                    cur_input,
                                                );
                                            }
                                        }
                                        this.side_user_closed = None;
                                        this.side_opening_for = Some(sess.clone());
                                        this.side_session = Some(sess.clone());
                                        let _ = this.cmd_tx.send(UiCmd::SideChatOpen(sess));
                                    }
                                    cx.notify();
                                }),
                            ),
                    );
                    d.child(tabs)
                },
            )
            .when(self.side_running, |d| {
                d.child(
                    div()
                        .id("sidechat-stop")
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.danger)
                        .hover(|x| x.bg(th.hover))
                        .child("停止")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.side_esc_armed_until = None;
                                if let (Some(s), Some(a)) =
                                    (this.side_session.clone(), this.side_agent.clone())
                                {
                                    let _ = this.cmd_tx.send(UiCmd::SideChatCancel(s, a));
                                }
                                cx.notify();
                            }),
                        ),
                )
            })
            // Bottom fade approximation (SideChatPanel.vue:44,236-245):
            // TS masks the scroll body over the last SCROLL_FADE_PX (48px)
            // above the docked composer; Rust docks the composer in-flow, so
            // a 48px transparent->bg gradient overlays the transcript bottom.
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(transcript)
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .h(px(48.))
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(hsla(0.0, 0.0, 0.0, 0.0), 0.),
                                linear_color_stop(th.bg, 1.),
                            )),
                    ),
            );
        if let Some(err) = &self.side_error {
            root = root.child(
                div()
                    .px(px(10.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .text_color(th.danger)
                    .child(err.clone()),
            );
            if !self.side_last_failed_text.is_empty() {
                let retry_text = self.side_last_failed_text.clone();
                root = root.child(
                    div()
                        .id("sidechat-retry-turn")
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child("重试上句")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.agent_prefill_pending
                                    .push((this.side_input.clone(), retry_text.clone()));
                                this.side_error = None;
                                cx.notify();
                            }),
                        ),
                );
            }
        }
        root.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px(px(8.))
                .py(px(8.))
                .border_t(px(0.5))
                .border_color(th.line)
                .child(
                    div()
                        .flex_1()
                        .rounded(px(6.))
                        .border(px(0.5))
                        .border_color(th.line_strong)
                        .px(px(8.))
                        .py(px(4.))
                        .child(
                            Textarea::new(&self.side_input)
                                .appearance(false)
                                .bordered(false)
                                .w_full(),
                        ),
                )
                .child(
                    div()
                        .id("sidechat-send")
                        .h(px(28.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(self.locale(), "hdr.send"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.side_send(cx);
                            }),
                        ),
                ),
        )
        .into_any_element()
    }
}
