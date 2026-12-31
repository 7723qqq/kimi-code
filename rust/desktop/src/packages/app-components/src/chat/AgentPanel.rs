//! Desktop methods ported from chat/AgentPanel.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::packages::app_components::src::chat::BashTaskPanel::COPIED_RESET_MS;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn panel_agent_page(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let agent_id = self.agent_panel_id.clone().unwrap_or_else(|| "main".to_string());
        let shell_task = self.selected.clone().and_then(|sid| {
            let mut found: Option<TaskRow> = None;
            for tasks in self
                .tasks_by_session
                .get(&sid)
                .map(|agents| agents.values())
                .into_iter()
                .flatten()
            {
                if let Some(task) = tasks
                    .iter()
                    .find(|task| task.task_id == agent_id && task.kind != "subagent")
                {
                    found = Some(task.clone());
                    break;
                }
            }
            found.map(|task| (sid, task))
        });
        if let Some((sid, task)) = &shell_task {
            let watched_key = (sid.clone(), task.task_id.clone());
            if self.agent_panel_watched.as_ref() != Some(&watched_key) {
                if let Some((prev_sid, prev_task)) = self.agent_panel_watched.take() {
                    self.unwatch_task_output(&prev_sid, "main", &prev_task);
                }
                self.watch_task_output(sid, "main", &task.task_id);
                self.agent_panel_watched = Some(watched_key);
            }
            let entry = self
                .task_outputs
                .get(&(sid.clone(), "main".to_string(), task.task_id.clone()))
                .cloned();
            let mut col = div()
                .id("agent-panel-scroll-detail")
                .overflow_y_scroll()
                .track_scroll(&self.preview_scroll)
                .flex()
                .flex_col()
                .gap_2()
                .px(px(12.))
                .py(px(10.));
            // BashTaskPanel.vue:19-33 output dedup: [text, outputLines.join]
            // trimmed, de-duplicated, `$ {command}` placeholder dropped; the
            // task-output stream text (agent-35) joins as a third source.
            let placeholder = if task.command.trim().is_empty() {
                None
            } else {
                Some(format!("$ {}", task.command.trim()))
            };
            let mut seen_blocks: Vec<String> = Vec::new();
            let mut raw_blocks: Vec<String> = vec![task.text.clone()];
            if !task.output_lines.is_empty() {
                raw_blocks.push(task.output_lines.join("\n"));
            }
            if let Some(TaskOutputEntry::Ready { text, .. }) = &entry {
                raw_blocks.push(text.clone());
            }
            for value in &raw_blocks {
                let block = value.trim().to_string();
                if block.is_empty() || seen_blocks.contains(&block) {
                    continue;
                }
                if placeholder.as_deref() == Some(block.as_str()) {
                    continue;
                }
                seen_blocks.push(block);
            }
            let output_text = seen_blocks.join("\n");
            let cmd_copied = self.bash_copied_for.as_ref().map_or(false, |(id, kind, until)| {
                id == &task.task_id && kind == "cmd" && std::time::Instant::now() < *until
            });
            let out_copied = self.bash_copied_for.as_ref().map_or(false, |(id, kind, until)| {
                id == &task.task_id && kind == "out" && std::time::Instant::now() < *until
            });
            let make_copy_btn = |id: &'static str, label: String, value: String, kind: &'static str, task_id: String| {
                div()
                    .id(id)
                    .flex_none()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .border(px(1.))
                    .border_color(th.line)
                    .bg(th.bg)
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                            this.bash_copied_for = Some((
                                task_id.clone(),
                                kind.to_string(),
                                std::time::Instant::now()
                                    + std::time::Duration::from_millis(COPIED_RESET_MS),
                            ));
                            cx.notify();
                        }),
                    )
            };
            if !task.command.trim().is_empty() {
                let cmd_label = if cmd_copied {
                    t(self.locale(), "tasks.copied").to_string()
                } else {
                    t(self.locale(), "tasks.copyCommand").to_string()
                };
                col = col.child(
                    div()
                        .flex()
                        .items_start()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(format!("$ {}", task.command)),
                        )
                        .child(make_copy_btn(
                            "bash-copy-command",
                            cmd_label,
                            task.command.clone(),
                            "cmd",
                            task.task_id.clone(),
                        )),
                );
            }
            if !seen_blocks.is_empty() {
                let out_label = if out_copied {
                    t(self.locale(), "tasks.copied").to_string()
                } else {
                    t(self.locale(), "tasks.copyOutput").to_string()
                };
                let mut out_col = div().flex_1().min_w_0().flex().flex_col();
                for line in output_text.lines() {
                    out_col = out_col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(line.to_string()),
                    );
                }
                col = col.child(
                    div()
                        .flex()
                        .items_start()
                        .gap_2()
                        .child(out_col)
                        .child(make_copy_btn(
                            "bash-copy-output",
                            out_label,
                            output_text.clone(),
                            "out",
                            task.task_id.clone(),
                        )),
                );
            } else if task.output_loading && task.state != "running" {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "tools.output.waiting").to_string()),
                );
            } else if matches!(entry, Some(TaskOutputEntry::Failed)) || task.output_unavailable {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "tools.output.unavailable").to_string()),
                );
            } else {
                let label = if task.state == "running" || task.output_loading {
                    t(self.locale(), "tools.output.waiting").to_string()
                } else {
                    t(self.locale(), "tools.output.empty").to_string()
                };
                col = col.child(div().text_size(px(12.)).text_color(th.muted).child(label));
            }
            // BashTaskPanel.vue:149-157 status tail: running (phase not
            // suspended) / suspended reason / failed / cancelled only.
            let suspended_reason = if task.phase == "suspended" {
                if !task.suspended_reason.trim().is_empty() {
                    task.suspended_reason.clone()
                } else {
                    task.state_reason.clone()
                }
            } else {
                String::new()
            };
            let (status_text, status_danger) =
                if task.state == "running" && task.phase != "suspended" {
                    (t(self.locale(), "tasks.running").to_string(), false)
                } else if task.phase == "suspended" && !suspended_reason.is_empty() {
                    (suspended_reason, false)
                } else if task.state == "running" {
                    (t(self.locale(), "tasks.running").to_string(), false)
                } else if task.state == "failed" {
                    (t(self.locale(), "tools.agent.status.error").to_string(), true)
                } else if task.state == "cancelled" || task.state == "killed" {
                    (
                        t(self.locale(), "tools.agent.status.cancelled").to_string(),
                        false,
                    )
                } else {
                    (String::new(), false)
                };
            if !status_text.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(if status_danger { th.danger } else { th.muted })
                        .child(status_text),
                );
            }
            return col.into_any_element();
        }
        // AgentDetailPanel.vue: member task row carries the TS AgentMember
        // fields (type/model/effort/prompt/text/output) when the wire has them.
        let member: Option<TaskRow> = self.selected.clone().and_then(|sid| {
            let mut found: Option<TaskRow> = None;
            for tasks in self
                .tasks_by_session
                .get(&sid)
                .map(|agents| agents.values())
                .into_iter()
                .flatten()
            {
                if let Some(task) = tasks.iter().find(|task| {
                    task.child_agent_id == agent_id || task.task_id == agent_id
                }) {
                    found = Some(task.clone());
                    break;
                }
            }
            found
        });
        let lines = self.agent_lines_cached(&agent_id).clone();
        let mut col = div()
            .id("agent-panel-scroll")
            .overflow_y_scroll()
            .track_scroll(&self.preview_scroll)
            .flex()
            .flex_col()
            .gap_2()
            .px(px(12.))
            .py(px(10.));
        // Meta label row (AgentDetailPanel.vue:204-218,225-227):
        // [Type] · [model · effort], hairlines either side.
        let meta_label = {
            let type_label = member
                .as_ref()
                .map(|m| m.subagent_type.trim().to_string())
                .unwrap_or_default();
            let type_label = {
                let mut chars = type_label.chars();
                match chars.next() {
                    Some(first) => {
                        first.to_uppercase().collect::<String>() + chars.as_str()
                    }
                    None => String::new(),
                }
            };
            let model_label = member
                .as_ref()
                .map(|m| {
                    let display = if m.model.is_empty() {
                        String::new()
                    } else {
                        self.models
                            .iter()
                            .find(|info| info.id == m.model)
                            .map(|info| {
                                if info.label.trim().is_empty() {
                                    info.id.clone()
                                } else {
                                    info.label.clone()
                                }
                            })
                            .unwrap_or_else(|| m.model.clone())
                    };
                    let effort = if m.thinking.trim().is_empty() {
                        String::new()
                    } else {
                        effort_label(m.thinking.trim())
                    };
                    [display, effort]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ")
                })
                .unwrap_or_default();
            [type_label, model_label]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        };
        if !meta_label.is_empty() {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().h(px(1.)).bg(th.line))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(meta_label),
                    )
                    .child(div().flex_1().h(px(1.)).bg(th.line)),
            );
        } else {
            col = col.child(
                div()
                    .text_size(px(13.))
                    .text_color(th.text)
                    .child(tr_fmt_named(self.locale(), "智能体 {agent_id}", &[("agent_id", (agent_id).to_string())])),
            );
        }
        // Prompt bubble with 6-line clamp (AgentDetailPanel.vue:51-88,228-254).
        // Clampability is line-count based here (TS measures scrollHeight).
        let prompt_text: Option<String> = member.as_ref().and_then(|m| {
            if m.prompt.trim().is_empty() {
                None
            } else {
                Some(m.prompt.clone())
            }
        });
        let prompt_expanded = prompt_text.as_ref().map_or(false, |p| {
            self.agent_prompt_expanded_for.as_ref().map_or(false, |(a, t)| {
                a == &agent_id && t == p
            })
        });
        let prompt_line_count = prompt_text
            .as_ref()
            .map(|p| p.lines().count())
            .unwrap_or(0);
        let prompt_clampable = prompt_line_count > 6;
        let is_prompt_clamped = prompt_clampable && !prompt_expanded;
        if let Some(prompt) = &prompt_text {
            let shown_prompt: String = if is_prompt_clamped {
                prompt.lines().take(6).collect::<Vec<_>>().join("\n")
            } else {
                prompt.clone()
            };
            let mut bubble = div()
                .max_w(px(320.))
                .bg(th.user_bubble)
                .rounded(px(10.))
                .px(px(10.))
                .py(px(6.))
                .text_size(px(13.))
                .text_color(th.text)
                .relative()
                .child(shown_prompt);
            if is_prompt_clamped {
                bubble = bubble.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(36.))
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(crate::packages::app_ui::src::theme::transparent_surface(th.user_bubble), 0.),
                            linear_color_stop(th.user_bubble, 1.),
                        )),
                );
            }
            let mut prompt_col = div()
                .w_full()
                .flex()
                .flex_col()
                .items_end()
                .child(bubble);
            if prompt_clampable {
                let toggle_agent = agent_id.clone();
                let toggle_prompt = prompt.clone();
                let toggle_label = if is_prompt_clamped {
                    t(self.locale(), "tasks.expand").to_string()
                } else {
                    t(self.locale(), "tasks.collapse").to_string()
                };
                let carat = if is_prompt_clamped { "▾" } else { "▴" };
                prompt_col = prompt_col.child(
                    div()
                        .id("agent-prompt-toggle")
                        .mt(px(4.))
                        .px(px(10.))
                        .py(px(3.))
                        .rounded_full()
                        .bg(th.bg)
                        .border(px(1.))
                        .border_color(th.line)
                        .cursor_pointer()
                        .text_size(px(11.))
                        .text_color(th.text)
                        .child(format!("{toggle_label} {carat}"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                if this.agent_prompt_expanded_for.as_ref().map_or(false, |(a, t)| {
                                    a == &toggle_agent && t == &toggle_prompt
                                }) {
                                    this.agent_prompt_expanded_for = None;
                                } else {
                                    this.agent_prompt_expanded_for =
                                        Some((toggle_agent.clone(), toggle_prompt.clone()));
                                }
                                cx.notify();
                            }),
                        ),
                );
            }
            col = col.child(prompt_col);
        }
        // transcriptTurns dedup (AgentDetailPanel.vue:90-102): the first user
        // turn echoing the prompt is dropped (it renders as the bubble above).
        let mut skip_prompt_turn = false;
        if let Some(prompt) = &prompt_text {
            if let Some(first_user) = lines.iter().find(|l| l.kind == 0) {
                if &first_user.text == prompt {
                    skip_prompt_turn = true;
                }
            }
        }
        let mut rendered_any = false;
        let mut skipped_prompt_once = false;
        for line in &lines {
            if skip_prompt_turn && !skipped_prompt_once && line.kind == 0 {
                skipped_prompt_once = true;
                continue;
            }
            let text = if line.kind == 5 && !line.system_text.is_empty() {
                line.system_text.clone()
            } else if line.kind == 3 {
                format!("{} {}", line.tool_name, line.tool_summary).trim().to_string()
            } else {
                line.text.clone()
            };
            if text.trim().is_empty() {
                continue;
            }
            rendered_any = true;
            col = col.child(match line.kind {
                0 => div()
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
                2 => div().text_size(px(12.)).text_color(th.muted).child(text),
                6 => div().text_size(px(13.)).text_color(th.danger).child(text),
                _ => div().text_size(px(13.)).text_color(th.text).child(text),
            });
        }
        if !rendered_any {
            // Fallback output (AgentDetailPanel.vue:170-198,255-270):
            // [suspendedReason, text, outputLines.join("\n")] trimmed,
            // de-duplicated, `$ {prompt}` placeholder dropped.
            let placeholder = prompt_text
                .as_ref()
                .map(|p| format!("$ {}", p.trim().to_string()));
            let mut fallback: Vec<String> = Vec::new();
            let mut raw_fallback: Vec<String> = Vec::new();
            if let Some(m) = &member {
                if !m.suspended_reason.trim().is_empty() {
                    raw_fallback.push(m.suspended_reason.clone());
                }
                if !m.text.trim().is_empty() {
                    raw_fallback.push(m.text.clone());
                }
                if !m.output_lines.is_empty() {
                    raw_fallback.push(m.output_lines.join("\n"));
                }
            }
            for value in &raw_fallback {
                let block = value.trim().to_string();
                if block.is_empty() || fallback.contains(&block) {
                    continue;
                }
                if placeholder.as_deref() == Some(block.as_str()) {
                    continue;
                }
                fallback.push(block);
            }
            let working = member.as_ref().map_or(false, |m| {
                m.state == "running" && m.phase != "queued" && m.phase != "suspended"
            });
            for block in &fallback {
                for line in block.lines() {
                    col = col.child(
                        div()
                            .text_size(px(13.))
                            .text_color(th.text)
                            .child(line.to_string()),
                    );
                }
            }
            let output_loading = member.as_ref().map_or(false, |m| m.output_loading);
            let show_empty_output = member.as_ref().map_or(false, |m| {
                !m.output_loading && m.kind == "tool" && !working && fallback.is_empty()
            });
            if output_loading {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "tools.output.waiting").to_string()),
                );
            } else if show_empty_output {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "tools.output.empty").to_string()),
                );
            }
            if working {
                let label_key = if fallback.is_empty() {
                    "conversation.requesting"
                } else {
                    "conversation.working"
                };
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(self.locale(), label_key).to_string()),
                );
            }
            if fallback.is_empty() && !output_loading && !show_empty_output && !working {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child("暂无记录"),
                );
            }
        }
        col.into_any_element()
    }
}
