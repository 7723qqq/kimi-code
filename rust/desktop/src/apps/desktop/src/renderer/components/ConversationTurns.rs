#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use super::RenderPrepared::ChatPrepared;

impl Desktop {
    pub(crate) fn render_chat_prepared(&mut self, th: Theme, base_text_style: &TextStyle, window: &mut Window, cx: &mut Context<Self>) -> ChatPrepared {
                let vw_pre = f32::from(window.viewport_size().width);
                self.viewport_w = vw_pre;
                let is_mobile = vw_pre <= MOBILE_MAX_W;
                let side_pre = if self.sidebar_collapsed {
                    0.0
                } else {
                    let cap = (vw_pre - (320.0 + if self.panel_open { 320.0 } else { 0.0 }))
                        .max(SIDEBAR_MIN_W)
                        .min(SIDEBAR_MAX_W);
                    self.sidebar_width.clamp(SIDEBAR_MIN_W, cap)
                };
                let panel_pre = if !self.panel_open {
                    0.0
                } else if self.panel_expanded {
                    (vw_pre - side_pre - 320.0).max(320.0)
                } else if self.preview_width > 0.0 {
                    let cap = (vw_pre - side_pre - 320.0).max(320.0);
                    self.preview_width.clamp(320.0, cap)
                } else {
                    let cap = (vw_pre - side_pre - 320.0).max(320.0);
                    ((vw_pre - side_pre) / 2.0).clamp(320.0, cap)
                };
                let content_w_pre = (vw_pre - side_pre - panel_pre).max(0.0);
                let inner_w = (content_w_pre.min(READ_COL_W) - CHAT_PAD_X * 2.0).max(40.0);
                let bubble_max_w = (0.78 * inner_w).min(640.0).max(40.0);

                let find_lines_now = self.find_matched_lines();
                let find_current_line: Option<usize> =
                    self.find_pos.and_then(|pos| find_lines_now.get(pos).copied());
                let agent_tabs_el: Option<AnyElement> = if self.agents.len() > 1 {
                    let mut row = div()
                        .absolute()
                        .top_2()
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .gap_1();
                    for (aix, aid) in self.agents.iter().enumerate() {
                        let active = aid == &self.view_agent;
                        let label = if aid == "main" {
                            "主对话".to_string()
                        } else {
                            aid.clone()
                        };
                        let target = aid.clone();
                        let panel_target = aid.clone();
                        row = row.child(
                            div()
                                .id(("agent-tab", aix))
                                .px(px(10.))
                                .py(px(3.))
                                .rounded_full()
                                .cursor_pointer()
                                .text_size(px(12.))
                                .border(px(0.5))
                                .border_color(th.line)
                                .when(active, |d| d.bg(th.accent_soft).text_color(th.text))
                                .when(!active, |d| d.text_color(th.muted))
                                .child(label)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        this.switch_agent(target.clone(), cx);
                                    }),
                                ),
                        );
                        row = row.child(
                            div()
                                .id(("agent-panel-open", aix))
                                .px(px(5.))
                                .py(px(2.))
                                .rounded_full()
                                .border(px(0.5))
                                .border_color(th.line)
                                .cursor_pointer()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .child("面板")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        this.open_panel_keyed(PanelPage::AgentPanel, panel_target.clone(), cx); this.agent_panel_id = Some(panel_target.clone());
                                        this.panel_page = PanelPage::AgentPanel;
                                        this.panel_open = true;
                                        cx.notify();
                                    }),
                                ),
                        );
                    }
                    Some(row.into_any_element())
                } else {
                    None
                };
                let mut turn_rows: Vec<AnyElement> = Vec::new();
                let mut line_child: Vec<Option<usize>> = Vec::with_capacity(self.lines.len());
                let mut group_header_ix: Option<usize> = None;
                let mut prev_kind: Option<u8> = None;
                let mut fold_header_at: std::collections::HashMap<usize, String> =
                    std::collections::HashMap::new();
                let mut fold_hidden: std::collections::HashSet<usize> = std::collections::HashSet::new();
                {
                    let mut range_start = 0usize;
                    let mut scan = 0usize;
                    while scan < self.lines.len() {
                        let tid = self.lines[scan].turn_id.clone();
                        let mut range_end = scan + 1;
                        if !tid.is_empty() {
                            while range_end < self.lines.len()
                                && self.lines[range_end].turn_id == tid
                            {
                                range_end += 1;
                            }
                        }
                        // TurnFold.vue + computeAssistantFold (chatTurnRendering.ts:277):
                        // folded = blocks before the last non-empty text block; with no
                        // text, before the first non-card tool (ok + media) or
                        // notification. While the turn is live the fold stays open and
                        // shows no header (TurnFold effectiveOpen = streaming || open).
                        let split_at = (range_start..range_end)
                            .rev()
                            .find(|&i| self.lines[i].kind == 1 && !self.lines[i].text.trim().is_empty())
                            .or_else(|| {
                                (range_start..range_end).find(|&i| {
                                    let l = &self.lines[i];
                                    (l.kind == 5 && l.system_kind == "notification")
                                        || (l.kind == 3
                                            && l.tool_status == "ok"
                                            && !l.media_ids.is_empty())
                                })
                            })
                            .unwrap_or(range_end);
                        let range_live = (range_start..range_end).any(|i| {
                            self.lines[i].item_status == "running"
                                || self.lines[i].tool_status == "running"
                                || self.lines[i].tool_status == "suspended"
                        });
                        if !range_live {
                            let group: Vec<usize> = (range_start..split_at)
                                .filter(|&i| matches!(self.lines[i].kind, 1 | 2 | 3 | 5))
                                .collect();
                            if !group.is_empty() {
                                let fold_key = format!("fold-{tid}");
                                let dur_text = {
                                    let first_t = parse_iso_secs(&self.lines[range_start].created_at);
                                    let last_t = parse_iso_secs(&self.lines[range_end - 1].created_at);
                                    match (first_t, last_t) {
                                        (Some(a), Some(b)) if b >= a => {
                                            format_duration_ms(((b - a) * 1000) as u64)
                                        }
                                        _ => String::new(),
                                    }
                                };
                                let fold_label = if dur_text.is_empty() {
                                    self.tr_text("工作过程")
                                } else {
                                    tr_fmt_named(self.locale(), "已工作 {duration}", &[("duration", dur_text)])
                                };
                                fold_header_at.insert(group[0], fold_label);
                                if !self.expanded.contains(&fold_key) {
                                    for gi in &group {
                                        fold_hidden.insert(*gi);
                                    }
                                }
                            }
                        }
                        range_start = range_end;
                        scan = range_end;
                    }
                }
                let wt_anchor_ix: Option<usize> =
                    if self.view.get("hasMore").and_then(Value::as_bool) != Some(true) {
                        self.lines.iter().position(|l| l.kind == 0)
                    } else {
                        None
                    };
                let mut wt_block_el: Option<AnyElement> = {
                    let wt_val = self.selected_worktree_value();
                    let sid_clone = self.selected.clone().unwrap_or_default();
                    match wt_val {
                        Some(w) => Some(self.wt_progress_block_el(th, &w, &sid_clone, cx)),
                        None => None,
                    }
                };
                if self.turn_files_session != self.selected {
                    self.turn_files_session = self.selected.clone();
                    self.turn_files.clear();
                    self.turn_files_requested.clear();
                    self.toc_active_line = None;
                    self.toc_open = false;
                    self.toc_hover_ix = None;
                }
                {
                    let mut order: Vec<i64> = Vec::new();
                    let mut running_turns: std::collections::HashSet<i64> = std::collections::HashSet::new();
                    for l in &self.lines {
                        if l.turn_number > 0 {
                            if !order.contains(&l.turn_number) {
                                order.push(l.turn_number);
                            }
                            if l.item_status == "running"
                                || l.tool_status == "running"
                                || l.tool_status == "suspended"
                            {
                                running_turns.insert(l.turn_number);
                            }
                        }
                    }
                    let settled: Vec<i64> = order
                        .iter()
                        .rev()
                        .filter(|n| !running_turns.contains(n))
                        .take(3)
                        .cloned()
                        .collect();
                    if let Some(sid) = self.selected.clone() {
                        for n in settled {
                            if self.turn_files_requested.insert(n) {
                                let _ = self.cmd_tx.send(UiCmd::TurnFileChanges(sid.clone(), n));
                            }
                        }
                    }
                }
                let toc_el: AnyElement = self.toc_el(th, cx);
        let ui_fs = ui_font_scale_factor();
                        for (line_ix, line) in self.lines.iter().enumerate() {
                    let child_before = turn_rows.len();
                    // .chat gap vars (ChatPane.vue): turn 16 / assistant 10 / block 10 / strip 12 / tight 4.
                    if let Some(fold_label) = fold_header_at.get(&line_ix) {
                        let fold_key = format!("fold-{}", line.turn_id);
                        let fold_open = self.expanded.contains(&fold_key);
                        let flabel = fold_label.clone();
                        turn_rows.push(
                            div()
                                .id(("turn-fold-header", line_ix))
                                .w_full()
                                .max_w(px(READ_COL_W))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .child(
                                    div()
                                        .text_size(px(12.0 * ui_fs))
                                        .text_color(th.muted)
                                        .child(if fold_open { "⌄" } else { "›" }),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0 * ui_fs))
                                        .text_color(th.muted)
                                        .child(flabel),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        if this.expanded.contains(&fold_key) {
                                            this.expanded.remove(&fold_key);
                                        } else {
                                            this.expanded.insert(fold_key.clone());
                                        }
                                        cx.notify();
                                    }),
                                )
                                .into_any_element(),
                        );
                        if fold_hidden.contains(&line_ix) {
                            line_child.push(Some(child_before));
                            group_header_ix = Some(child_before);
                            prev_kind = Some(2);
                            continue;
                        }
                    } else if fold_hidden.contains(&line_ix) {
                        line_child.push(group_header_ix);
                        prev_kind = Some(2);
                        continue;
                    }
                    let mt: f32 = match prev_kind {
                        None => 0.0,
                        Some(prev) => match line.kind {
                            0 => {
                                if prev == 0 {
                                    4.0
                                } else {
                                    16.0
                                }
                            }
                            1 => {
                                if prev == 3 {
                                    12.0
                                } else {
                                    10.0
                                }
                            }
                            2 => 12.0,
                            3 => {
                                if prev == 3 {
                                    4.0
                                } else if prev == 1 || prev == 2 {
                                    12.0
                                } else {
                                    10.0
                                }
                            }
                            5 | 6 => 16.0,
                            _ => 10.0,
                        },
                    };
                    prev_kind = Some(line.kind);
                    let find_here = find_current_line == Some(line_ix);
                    let is_run_end = self
                        .lines
                        .get(line_ix + 1)
                        .map(|next| next.kind != 1)
                        .unwrap_or(true);
                    match line.kind {
                        0 => {
                            if line.origin_kind == "goal" {
                                let eye_key = format!("goal-{line_ix}");
                                let goal_open = self.expanded.contains(&eye_key);
                                let mut row = div()
                                    .flex()
                                    .flex_col()
                                    .items_end()
                                    .w_full()
                                    .max_w(px(READ_COL_W))
                                    .mt(px(mt))
                                    .when(find_here, |d| d.bg(th.accent_soft).rounded(px(12.)))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .px(px(4.))
                                            .pb(px(4.))
                                            .child(
                                                div()
                                                    .text_size(px(14.0 * ui_fs))
                                                    .text_color(th.faint)
                                                    .child("◎"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(14.0 * ui_fs))
                                                    .line_height(px(20.))
                                                    .text_color(th.faint)
                                                    .child(self.tr_text("目标续跑")),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .max_w(px(bubble_max_w))
                                            .bg(th.user_bubble)
                                            .rounded(px(12.))
                                            .px(px(12.))
                                            .py(px(8.))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap_1()
                                                    .when(!line.origin_text.is_empty(), |bub| {
                                                        let key = eye_key.clone();
                                                        bub.child(
                                                            div()
                                                                .id(("goal-eye", line_ix))
                                                                .w(px(20.))
                                                                .h(px(20.))
                                                                .flex_none()
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .rounded_full()
                                                                .text_size(px(12.0 * ui_fs))
                                                                .text_color(th.muted)
                                                                .hover(|d| d.bg(th.hover))
                                                                .cursor_pointer()
                                                                .child(if goal_open { "◉" } else { "◎" })
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(move |this, _ev, _w, cx| {
                                                                        if this.expanded.contains(&key) {
                                                                            this.expanded.remove(&key);
                                                                        } else {
                                                                            this.expanded.insert(key.clone());
                                                                        }
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .text_size(px(14.0 * ui_fs))
                                                            .line_height(px(21.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(th.muted)
                                                            .child(self.tr_text("继续完成目标")),
                                                    ),
                                            ),
                                    );
                                if goal_open && !line.origin_text.is_empty() {
                                    row = row.child(
                                        div()
                                            .max_w(px(bubble_max_w))
                                            .mt(px(4.))
                                            .border_l(px(2.))
                                            .border_color(th.line)
                                            .pl(px(12.))
                                            .child(
                                                div()
                                                    .text_size(px(13.0 * ui_fs))
                                                    .line_height(px(20.))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(th.muted)
                                                    .child(line.origin_text.clone()),
                                            ),
                                    );
                                }
                                if !line.created_at.is_empty() {
                                    row = row.child(
                                        div()
                                            .mt(px(4.))
                                            .px(px(4.))
                                            .text_size(px(14.0 * ui_fs))
                                            .line_height(px(20.))
                                            .text_color(th.faint)
                                            .child(msg_time_label(&line.created_at, self.locale())),
                                    );
                                }
                                turn_rows.push(row.into_any_element());
                            } else if line.origin_kind == "cron" {
                                let mut row = div()
                                    .flex()
                                    .flex_col()
                                    .items_end()
                                    .w_full()
                                    .max_w(px(READ_COL_W))
                                    .mt(px(mt))
                                    .when(find_here, |d| d.bg(th.accent_soft).rounded(px(12.)))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .px(px(4.))
                                            .pb(px(4.))
                                            .child(
                                                div()
                                                    .text_size(px(14.0 * ui_fs))
                                                    .text_color(
                                                        if line
                                                            .origin_text
                                                            .starts_with("错过的定时提醒")
                                                        {
                                                            th.danger
                                                        } else {
                                                            th.faint
                                                        },
                                                    )
                                                    .child("◷"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(14.0 * ui_fs))
                                                    .line_height(px(20.))
                                                    .text_color(th.faint)
                                                    .child(line.origin_text.clone()),
                                            ),
                                    );
                                if !line.text.trim().is_empty() {
                                    row = row.child(
                                        div()
                                            .max_w(px(bubble_max_w))
                                            .bg(th.user_bubble)
                                            .rounded(px(12.))
                                            .px(px(12.))
                                            .py(px(10.))
                                            .child(
                                                div()
                                                    .text_size(px(14.0 * ui_fs))
                                                    .line_height(px(21.))
                                                    .text_color(th.text)
                                                    .child(line.text.clone()),
                                            ),
                                    );
                                }
                                if !line.created_at.is_empty() {
                                    row = row.child(
                                        div()
                                            .mt(px(4.))
                                            .px(px(4.))
                                            .text_size(px(14.0 * ui_fs))
                                            .line_height(px(20.))
                                            .text_color(th.faint)
                                            .child(msg_time_label(&line.created_at, self.locale())),
                                    );
                                }
                                turn_rows.push(row.into_any_element());
                            } else {
                                let user_fold_key = format!("user-fold-{line_ix}");
                                let user_lines: Vec<&str> = line.text.lines().collect();
                                let cpl: usize =
                                    (((bubble_max_w - 24.0) / (7.0 * ui_fs)).floor() as usize).max(10);
                                let est_visual_lines: usize = user_lines
                                    .iter()
                                    .map(|l| ((l.chars().count() + cpl - 1) / cpl).max(1))
                                    .sum();
                                let user_is_folded = est_visual_lines > 10
                                    && !self.expanded.contains(&user_fold_key);
                                let user_display_text = if user_is_folded {
                                    let budget = 10 * cpl;
                                    let cut = line
                                        .text
                                        .char_indices()
                                        .nth(budget)
                                        .map(|(i, _)| i)
                                        .unwrap_or(line.text.len());
                                    let mut t = &line.text[..cut.min(line.text.len())];
                                    if let Some(nl) = t.rfind('\n') {
                                        if nl > 0 && nl > cut.saturating_sub(cpl) {
                                            t = &t[..nl];
                                        }
                                    }
                                    t.to_string()
                                } else {
                                    line.text.clone()
                                };
                                let mut row = div()
                                    .flex()
                                    .flex_col()
                                    .items_end()
                                    .w_full()
                                    .max_w(px(READ_COL_W))
                                    .mt(px(mt))
                                    .when(find_here, |d| d.bg(th.accent_soft).rounded(px(12.)))
                                    .when(
                                        line.origin_kind == "skill" || line.origin_kind == "plugin",
                                        |d| {
                                            d.child(
                                                div()
                                                    .mb(px(6.))
                                                    .max_w(px(bubble_max_w))
                                                    .px(px(10.))
                                                    .py(px(6.))
                                                    .rounded(px(8.))
                                                    .border(px(0.5))
                                                    .border_color(th.accent)
                                                    .bg(th.accent_soft)
                                                    .text_size(px(12.0 * ui_fs))
                                                    .text_color(th.text)
                                                    .child(line.origin_text.clone()),
                                            )
                                        },
                                    )
                                    .child(
                                        div()
                                            .max_w(px(bubble_max_w))
                                            .bg(th.user_bubble)
                                            .rounded(px(12.))
                                            .px(px(12.))
                                            .py(px(10.))
                                            .child(
                                                div()
                                                    .text_size(px(14.0 * ui_fs))
                                                    .line_height(px(21.))
                                                    .text_color(th.text)
                                                    .child(user_display_text.clone()),
                                            ),
                                    );
                                if !line.file_attachments.is_empty() {
                                    let mut pill_row = div()
                                        .w_full()
                                        .max_w(px(bubble_max_w))
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .gap_1()
                                        .mt(px(6.))
                                        .justify_end();
                                    for (fpix, (fname, fpath)) in line.file_attachments.iter().enumerate() {
                                        let open_path = fpath.clone();
                                        pill_row = pill_row.child(
                                            div()
                                                .id(("user-file-pill", fpix))
                                                .px(px(8.))
                                                .py(px(3.))
                                                .rounded(px(6.))
                                                .border(px(0.5))
                                                .border_color(th.line)
                                                .bg(th.raised)
                                                .cursor_pointer()
                                                .text_size(px(11.))
                                                .text_color(th.text)
                                                .child(format!("📄 {fname}"))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        if !open_path.is_empty() {
                                                            this.open_panel_file(std::path::PathBuf::from(
                                                                open_path.clone(),
                                                            ), cx);
                                                            this.panel_open = true;
                                                            this.panel_page = PanelPage::File;
                                                        }
                                                        cx.notify();
                                                    }),
                                                ),
                                        );
                                    }
                                    row = row.child(pill_row);
                                }
                                if est_visual_lines > 10 {
                                    let fold_key_btn = user_fold_key.clone();
                                    let folded_now = user_is_folded;
                                    row = row.child(
                                        div()
                                            .id(("user-fold-toggle", line_ix))
                                            .px(px(8.))
                                            .py(px(2.))
                                            .rounded(px(4.))
                                            .cursor_pointer()
                                            .text_size(px(12.0 * ui_fs))
                                            .text_color(th.muted)
                                            .hover(|d| d.bg(th.hover))
                                            .child(if folded_now { "展开全文" } else { "收起" })
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _ev, _w, cx| {
                                                    if this.expanded.contains(&fold_key_btn) {
                                                        this.expanded.remove(&fold_key_btn);
                                                    } else {
                                                        this.expanded.insert(fold_key_btn.clone());
                                                    }
                                                    cx.notify();
                                                }),
                                            ),
                                    );
                                }
                                let copy_text = line.text.clone();
                                let edit_text = line.text.clone();
                                let mut meta = div()
                                    .w_full()
                                    .mt(px(6.))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(6.));
                                let steer_chip: Option<String> = match line.steer_phase.as_deref() {
                                    Some("sending") => Some("未读".to_string()),
                                    Some("accepted") => {
                                        let following_assistant = self
                                            .lines
                                            .iter()
                                            .skip(line_ix + 1)
                                            .any(|l| l.kind == 1);
                                        if following_assistant {
                                            None
                                        } else {
                                            Some("已读".to_string())
                                        }
                                    }
                                    _ => None,
                                };
                                if let Some(chip_text) = steer_chip {
                                    meta = meta.child(
                                        div()
                                            .flex_none()
                                            .px(px(6.))
                                            .py(px(1.))
                                            .rounded(px(4.))
                                            .bg(th.hover)
                                            .text_size(px(11.0 * ui_fs))
                                            .text_color(th.muted)
                                            .child(chip_text),
                                    );
                                }
                                meta = meta.child(
                                        div()
                                            .id(("copy-user", line_ix))
                                            .w(px(20.))
                                            .h(px(20.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(4.))
                                            .text_size(px(12.0 * ui_fs))
                                            .text_color(th.muted)
                                            .hover(|d| d.bg(th.hover).text_color(th.text))
                                            .cursor_pointer()
                                            .child("⧉")
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _ev, _w, cx| {
                                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                                        copy_text.clone(),
                                                    ));
                                                    this.status = "已复制".into();
                                                    cx.notify();
                                                }),
                                            ),
                                    )
                                    .when(!self.is_running, |d| {
                                        d.child(
                                        div()
                                            .id(("edit-user", line_ix))
                                            .w(px(20.))
                                            .h(px(20.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(4.))
                                            .text_size(px(12.0 * ui_fs))
                                            .text_color(th.muted)
                                            .hover(|d| d.bg(th.hover).text_color(th.accent))
                                            .cursor_pointer()
                                            .child("✎")
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _ev, window, cx| {
                                                    let input = this.input.clone();
                                                    let value = edit_text.clone();
                                                    let has = !value.is_empty();
                                                    input.update(cx, |state, cx| {
                                                        state.set_value(&value, window, cx);
                                                        state.focus(window, cx);
                                                    });
                                                    this.has_input_text = has;
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                    });
                                if !line.created_at.is_empty() {
                                    meta = meta.child(
                                        div()
                                            .pl(px(3.))
                                            .text_size(px(14.0 * ui_fs))
                                            .line_height(px(20.))
                                            .text_color(th.muted)
                                            .child(msg_time_label(&line.created_at, self.locale())),
                                    );
                                }
                                row = row.child(meta);
                                turn_rows.push(row.into_any_element());
                            }
                        }
                        1 => {
                            let mut row = div()
                                .w_full()
                                .max_w(px(READ_COL_W))
                                .mt(px(mt))
                                .when(find_here, |d| d.bg(th.accent_soft).rounded(px(12.)))
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .children(markdown_blocks(&line.text, th, &base_text_style)),
                                );
                            if is_run_end && line.item_status != "running" {
                                let copy_text = line.text.clone();
                                let mut foot = div()
                                    .mt(px(6.))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .id(("copy-assistant", line_ix))
                                            .w(px(20.))
                                            .h(px(20.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(4.))
                                            .text_size(px(12.0 * ui_fs))
                                            .text_color(th.muted)
                                            .hover(|d| d.bg(th.hover).text_color(th.text))
                                            .cursor_pointer()
                                            .child("⧉")
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _ev, _w, cx| {
                                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                                        copy_text.clone(),
                                                    ));
                                                    this.status = "已复制".into();
                                                    cx.notify();
                                                }),
                                            ),
                                    );
                                if line.turn_number > 0 {
                                    let fork_sid = self.selected.clone().unwrap_or_default();
                                    let fork_turn = line.turn_number;
                                    if !fork_sid.is_empty() {
                                        foot = foot.child(
                                            div()
                                                .id(("fork-assistant", line_ix))
                                                .px(px(6.))
                                                .py(px(2.))
                                                .rounded(px(4.))
                                                .cursor_pointer()
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.muted)
                                                .hover(|d| d.bg(th.hover))
                                                .child("分叉")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        let _ = this.cmd_tx.send(UiCmd::ForkSessionFrom(
                                                            fork_sid.clone(),
                                                            fork_turn,
                                                        ));
                                                        cx.notify();
                                                    }),
                                                ),
                                        );
                                    }
                                }
                                if !line.created_at.is_empty() {
                                    foot = foot.child(
                                        div()
                                            .text_size(px(14.0 * ui_fs))
                                            .line_height(px(20.))
                                            .text_color(th.faint)
                                            .child(msg_time_label(&line.created_at, self.locale())),
                                    );
                                }
                                if !line.turn_id.is_empty() {
                                    let fb_turn_id = line.turn_id.clone();
                                    let fb_reply_id = line.id.clone();
                                    let fb_turn_up = line.turn_id.clone();
                                    let fb_reply_up = line.id.clone();
                                    let up_active = self
                                        .last_turn_feedback
                                        .as_ref()
                                        .map(|(t, r, _)| t == &fb_turn_up && r == "up")
                                        .unwrap_or(false);
                                    let down_active = self
                                        .last_turn_feedback
                                        .as_ref()
                                        .map(|(t, r, _)| t == &fb_turn_id && r == "down")
                                        .unwrap_or(false);
                                    let fb_recorded = self
                                        .last_turn_feedback
                                        .as_ref()
                                        .map(|(t, _, f)| t == &fb_turn_up && *f != 0)
                                        .unwrap_or(false);
                                    if up_active && fb_recorded {
                                        foot = foot.child(
                                            div()
                                                .text_size(px(11. * ui_fs))
                                                .text_color(th.muted)
                                                .child(t(self.locale(), "fb.rated")),
                                        );
                                    }
                                    if !down_active {
                                        foot = foot.child(
                                            div()
                                                .id(("turn-feedback-up", line_ix))
                                                .px(px(6.))
                                                .py(px(2.))
                                                .rounded(px(4.))
                                                .cursor_pointer()
                                                .text_size(px(12.0 * ui_fs))
                                                .when(up_active, |d| d.bg(th.accent_soft))
                                                .text_color(th.muted)
                                                .child("👍")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        this.turn_feedback(
                                                            fb_turn_up.clone(),
                                                            fb_reply_up.clone(),
                                                            "up",
                                                            cx,
                                                        );
                                                    }),
                                                ),
                                        );
                                    }
                                    if !up_active {
                                        foot = foot.child(
                                            div()
                                                .id(("turn-feedback-down", line_ix))
                                                .px(px(6.))
                                                .py(px(2.))
                                                .rounded(px(4.))
                                                .cursor_pointer()
                                                .text_size(px(12.0 * ui_fs))
                                                .when(down_active, |d| d.bg(th.accent_soft))
                                                .text_color(th.muted)
                                                .child("👎")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        this.turn_feedback(
                                                            fb_turn_id.clone(),
                                                            fb_reply_id.clone(),
                                                            "down",
                                                            cx,
                                                        );
                                                    }),
                                                ),
                                        );
                                    }
                                }
                                row = row.child(foot);
                            }
                            turn_rows.push(row.into_any_element());
                            let is_last_of_turn = self
                                .lines
                                .get(line_ix + 1)
                                .map(|next| next.turn_number != line.turn_number)
                                .unwrap_or(true);
                            if is_last_of_turn {
                                if let Some(card) = self.turn_files_card_el(th, line_ix, cx) {
                                    turn_rows.push(card);
                                }
                            }
                        }
                        2 => {
                            let expand_key = if line.id.is_empty() {
                                format!("__empty_{line_ix}")
                            } else {
                                line.id.clone()
                            };
                            let is_expanded = self.expanded.contains(&expand_key);
                            let chevron = if is_expanded { "⌄" } else { "›" };
                            let toggle_key = expand_key.clone();
                            let streaming = line.item_status == "running";
                            let title_text: String = if streaming {
                                // ThinkingBlock.vue:46-56 — elapsed is
                                // formatDuration(now - startedAt) per block; the turn
                                // anchor is only a fallback when created_at is absent.
                                let elapsed_ms: Option<u64> = parse_iso_secs(&line.created_at)
                                    .map(|start| {
                                        let now = std::time::SystemTime::now()
                                            .duration_since(std::time::UNIX_EPOCH)
                                            .map(|d| d.as_secs() as i64)
                                            .unwrap_or(start);
                                        ((now - start).max(0) * 1000) as u64
                                    })
                                    .or_else(|| {
                                        self.thinking_started_at
                                            .map(|t0| t0.elapsed().as_millis() as u64)
                                    });
                                match elapsed_ms
                                    .map(|ms| format_duration_ms(ms))
                                    .filter(|s| !s.is_empty())
                                {
                                    Some(span) => tr_fmt(self.locale(), "思考中… {}s", &[span]),
                                    None => self.tr_text("思考中…"),
                                }
                            } else {
                                self.tr_text("思考过程")
                            };
                            let dur_label = if streaming {
                                String::new()
                            } else {
                                line.reasoning_ms
                                    .map(|ms| format_duration_ms(ms))
                                    .filter(|s| !s.is_empty())
                                    .map(|s| format!("· {s}"))
                                    .unwrap_or_default()
                            };
                            let mut col = div()
                                .w_full()
                                .max_w(px(READ_COL_W))
                                .mt(px(mt))
                                .when(find_here, |d| d.bg(th.accent_soft).rounded(px(12.)))
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .id(("reasoning-title", line_ix))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .min_h(px(20.))
                                        .text_color(th.muted)
                                        .hover(|d| d.text_color(th.text))
                                        .cursor_pointer()
                                        .child(
                                            div()
                                                .w(px(20.))
                                                .h(px(20.))
                                                .flex_none()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(18.))
                                                .text_color(th.faint)
                                                .child("✦"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(14.0 * ui_fs))
                                                .line_height(px(20.))
                                                .child(title_text),
                                        )
                                        .when(!dur_label.is_empty(), |head| {
                                            head.child(
                                                div()
                                                    .text_size(px(14.0 * ui_fs))
                                                    .line_height(px(20.))
                                                    .text_color(th.faint)
                                                    .child(dur_label.clone()),
                                            )
                                        })
                                        .child(
                                            div()
                                                .text_size(px(12.0 * ui_fs))
                                                .line_height(px(20.))
                                                .text_color(th.faint)
                                                .child(chevron),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, _w, cx| {
                                                if this.expanded.contains(&toggle_key) {
                                                    this.expanded.remove(&toggle_key);
                                                } else {
                                                    this.expanded.insert(toggle_key.clone());
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                );
                            if is_expanded {
                                col = col.child(
                                    div()
                                        .ml(px(18.))
                                        .mt(px(4.))
                                        .border_l(px(2.))
                                        .border_dashed()
                                        .border_color(th.line)
                                        .pl(px(10.))
                                        .child(
                                            div()
                                                .pt(px(6.))
                                                .flex()
                                                .flex_col()
                                                .gap_2()
                                                .children(markdown_blocks(
                                                    &line.text,
                                                    th,
                                                    &base_text_style,
                                                )),
                                        ),
                                );
                            }
                            turn_rows.push(col.into_any_element());
                        }
                        3 => {
                            let expand_key = if line.id.is_empty() {
                                format!("__empty_{line_ix}")
                            } else {
                                line.id.clone()
                            };
                            let is_expanded = self.expanded.contains(&expand_key);
                            let tool_key: String = line
                                .tool_name
                                .chars()
                                .filter(|c| c.is_alphanumeric())
                                .collect::<String>()
                                .to_lowercase();
                            let (glyph, label): (&'static str, String) = match tool_key.as_str() {
                                "bash" => ("❯", "运行".to_string()),
                                "read" => ("▤", "读取".to_string()),
                                "edit" | "multiedit" => ("✎", "编辑".to_string()),
                                "write" => ("✎", "写入".to_string()),
                                "grep" | "search" => ("⌕", "搜索".to_string()),
                                "glob" => ("◍", "查找".to_string()),
                                "ls" => ("▤", "列目录".to_string()),
                                "webfetch" => ("◍", "抓取".to_string()),
                                "todo" | "todowrite" => ("☑", "待办".to_string()),
                                "task" => ("⚙", "任务".to_string()),
                                "agentswarm" => ("⚙", "Swarm".to_string()),
                                "skill" => ("✦", "Skill".to_string()),
                                "askuser" | "askuserquestion" => ("?", "提问".to_string()),
                                "exitplanmode" | "plan" => ("▤", "计划".to_string()),
                                "creategoal" => ("◎", "启动目标".to_string()),
                                "getgoal" => ("◎", "读取目标".to_string()),
                                "setgoalbudget" => ("◎", "设置目标预算".to_string()),
                                "updategoal" => ("◎", "更新目标".to_string()),
                                "waitfor" => ("◌", "等待".to_string()),
                                "tasklist" => ("⚙", "列出任务".to_string()),
                                "taskoutput" => ("⚙", "读取任务输出".to_string()),
                                "taskstop" => ("⚙", "停止任务".to_string()),
                                "croncreate" => ("◷", "创建定时任务".to_string()),
                                "croncreateonce" => ("◷", "创建单次定时任务".to_string()),
                                "cronlist" => ("◷", "定时任务列表".to_string()),
                                "crondelete" => ("◷", "删除定时任务".to_string()),
                                "notifyuser" => ("›", "进展".to_string()),
                                "advisor" => ("✦", "顾问".to_string()),
                                "selecttools" => ("⚙", "选择工具".to_string()),
                                _ if tool_key.starts_with("goal") => ("◎", "目标".to_string()),
                                _ if tool_key.starts_with("browser") => ("◎", "浏览器".to_string()),
                                _ => ("⚙", line.tool_name.clone()),
                            };
                            let label = self.tr_text(&label);
                            let has_detail =
                                !line.tool_input_text.is_empty() || !line.tool_output.is_empty();
                            let mut head = div()
                                .id(("tool-head", line_ix))
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .when(has_detail, |d| d.cursor_pointer())
                                .child(
                                    div()
                                        .w(px(20.))
                                        .h(px(20.))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(18.))
                                        .line_height(px(20.))
                                        .text_color(th.muted)
                                        .child(glyph),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(14.0 * ui_fs))
                                        .line_height(px(20.))
                                        .text_color(th.text)
                                        .child(label),
                                );
                            if !line.tool_summary.is_empty() {
                                head = head.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(14.0 * ui_fs))
                                        .line_height(px(20.))
                                        .text_color(th.muted)
                                        .child(line.tool_summary.clone()),
                                );
                            } else {
                                head = head.child(div().flex_1());
                            }
                            if !line.tool_chip.is_empty() {
                                head = head.child(
                                    div()
                                        .flex_none()
                                        .text_size(px(12.0 * ui_fs))
                                        .line_height(px(20.))
                                        .text_color(th.faint)
                                        .child(line.tool_chip.clone()),
                                );
                            }
                            head = match line.tool_status.as_str() {
                                "running" => head.child(
                                    div()
                                        .w(px(14.))
                                        .flex_none()
                                        .flex()
                                        .justify_center()
                                        .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(th.accent)),
                                ),
                                "error" => head.child(
                                    div()
                                        .w(px(14.))
                                        .flex_none()
                                        .text_center()
                                        .text_size(px(12.0 * ui_fs))
                                        .line_height(px(20.))
                                        .text_color(th.danger)
                                        .child("✕"),
                                ),
                                "cancelled" => head.child(
                                    div()
                                        .w(px(14.))
                                        .flex_none()
                                        .text_center()
                                        .text_size(px(12.0 * ui_fs))
                                        .line_height(px(20.))
                                        .text_color(th.faint)
                                        .child("✕"),
                                ),
                                "suspended" => head.child(
                                    div()
                                        .w(px(14.))
                                        .flex_none()
                                        .flex()
                                        .justify_center()
                                        .child(
                                            div()
                                                .w(px(6.))
                                                .h(px(6.))
                                                .rounded_full()
                                                .bg(th.warning),
                                        ),
                                ),
                                _ => head.child(div().w(px(14.)).flex_none()),
                            };
                            if has_detail {
                                let toggle_key = expand_key.clone();
                                head = head
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(14.0 * ui_fs))
                                            .line_height(px(20.))
                                            .text_color(th.faint)
                                            .child(if is_expanded { "⌄" } else { "›" }),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev, _w, cx| {
                                            if this.expanded.contains(&toggle_key) {
                                                this.expanded.remove(&toggle_key);
                                            } else {
                                                this.expanded.insert(toggle_key.clone());
                                            }
                                            cx.notify();
                                        }),
                                    );
                            }
                            let mut col = div()
                                .w_full()
                                .max_w(px(READ_COL_W))
                                .mt(px(mt))
                                .when(find_here, |d| d.bg(th.accent_soft).rounded(px(12.)))
                                .flex()
                                .flex_col()
                                .child(head);
                            if is_expanded && has_detail {
                                let mut body = div()
                                    .ml(px(18.))
                                    .mt(px(4.))
                                    .border_l(px(2.))
                                    .border_dashed()
                                    .border_color(th.line)
                                    .pl(px(10.))
                                    .flex()
                                    .flex_col()
                                    .gap_2();
                                let mut structured_shown = false;
                                if !line.tool_input_json.is_empty() {
                                    if let Some(el) = tool_structured_el(line, &tool_key, th) {
                                        body = body.child(el);
                                        structured_shown = true;
                                    }
                                }
                                if !structured_shown && !line.tool_input_text.is_empty() {
                                    if line.tool_name == "ExitPlanMode" {
                                        let mut plan_col = div()
                                            .w_full()
                                            .bg(th.surface)
                                            .rounded(px(8.))
                                            .px(px(12.))
                                            .py(px(10.))
                                            .flex()
                                            .flex_col()
                                            .gap_2();
                                        for block in markdown_blocks(&line.tool_input_text, th, &base_text_style) {
                                            plan_col = plan_col.child(block);
                                        }
                                        body = body.child(plan_col);
                                    } else {
                                        body = body.child(
                                            div()
                                                .w_full()
                                                .bg(th.surface)
                                                .rounded(px(8.))
                                                .px(px(12.))
                                                .py(px(10.))
                                                .child(
                                                    div()
                                                        .text_size(px(13.0 * ui_fs))
                                                        .line_height(px(20.))
                                                        .font_family(code_font_name())
                                                        .text_color(th.text)
                                                        .child(line.tool_input_text.clone()),
                                                ),
                                        );
                                    }
                                }
                                if !line.tool_output.is_empty() {
                                    body = body.child(
                                        div()
                                            .w_full()
                                            .bg(th.surface)
                                            .rounded(px(8.))
                                            .px(px(12.))
                                            .py(px(10.))
                                            .child(
                                                div()
                                                    .text_size(px(13.0 * ui_fs))
                                                    .line_height(px(20.))
                                                    .font_family(code_font_name())
                                                    .text_color(th.text)
                                                    .child(line.tool_output.clone()),
                                            ),
                                    );
                                }
                                if line.tool_name.to_lowercase().contains("auth") {
                                    if let Some(url) = line
                                        .tool_output
                                        .split_whitespace()
                                        .find(|w| w.starts_with("http"))
                                    {
                                        let auth_url = url
                                            .trim_matches(|c| c == '"' || c == '\'' || c == ')' || c == ',')
                                            .to_string();
                                        body = body.child(
                                            div()
                                                .id("tool-auth-open")
                                                .px(px(8.))
                                                .py(px(3.))
                                                .rounded(px(4.))
                                                .cursor_pointer()
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.text)
                                                .child("打开授权页")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        open_url(&auth_url);
                                                        cx.notify();
                                                    }),
                                                ),
                                        );
                                    }
                                }
                                col = col.child(body);
                            }
                            turn_rows.push(col.into_any_element());
                        }
                        5 => {
                            if line.system_kind == "notification" {
                                turn_rows.push(
                                    div()
                                        .w_full()
                                        .max_w(px(READ_COL_W))
                                        .mt(px(mt))
                                        .when(find_here, |d| d.bg(th.accent_soft).rounded(px(12.)))
                                        .flex()
                                        .flex_row()
                                        .items_start()
                                        .gap_2()
                                        .child(
                                            div()
                                                .w(px(20.))
                                                .flex_none()
                                                .text_center()
                                                .text_size(px(12.0 * ui_fs))
                                                .line_height(px(21.))
                                                .text_color(th.muted)
                                                .child("◉"),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(14.0 * ui_fs))
                                                .line_height(px(21.))
                                                .text_color(th.muted)
                                                .child(line.system_text.clone()),
                                        )
                                        .into_any_element(),
                                );
                            } else {
                                let comp_turn_id = line.turn_id.clone();
                                let comp_text = line.system_text.clone();
                                let is_compaction = line.system_kind == "compaction";
                                let comp_clickable = is_compaction && !line.is_compaction_error;
                                turn_rows.push(
                                    div()
                                        .w_full()
                                        .max_w(px(READ_COL_W))
                                        .mt(px(mt))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_3()
                                        .child(div().flex_1().h(px(0.5)).bg(th.line))
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(px(12.0 * ui_fs))
                                                .line_height(px(16.))
                                                .text_color(th.faint)
                                                .child(line.system_text.clone()),
                                        )
                                        .child(div().flex_1().h(px(0.5)).bg(th.line))
                                        .when(comp_clickable, |d| d.cursor_pointer())
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, _w, cx| {
                                                if comp_clickable {
                                                    this.open_panel_keyed(PanelPage::Compaction, comp_turn_id.clone(), cx); this.compaction_panel =
                                                        Some((comp_turn_id.clone(), comp_text.clone()));
                                                    this.panel_page = PanelPage::Compaction;
                                                    this.panel_open = true;
                                                }
                                                cx.notify();
                                            }),
                                        )
                                        .into_any_element(),
                                );
                            }
                        }
                        6 => {
                            let mut main_col = div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(14.0 * ui_fs))
                                        .line_height(px(20.))
                                        .text_color(th.text)
                                        .child(line.text.clone()),
                                );
                            if !line.system_text.trim().is_empty() {
                                main_col = main_col.child(
                                    div()
                                        .mt(px(2.))
                                        .text_size(px(13.0 * ui_fs))
                                        .line_height(px(19.))
                                        .text_color(th.muted)
                                        .child(line.system_text.clone()),
                                );
                            }
                            turn_rows.push(
                                div()
                                    .w_full()
                                    .max_w(px(READ_COL_W))
                                    .mt(px(mt))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(12.))
                                    .border(px(0.5))
                                    .border_color(th.danger_bd)
                                    .bg(th.danger_soft)
                                    .child(
                                        div()
                                            .w(px(24.))
                                            .h(px(24.))
                                            .flex_none()
                                            .rounded(px(8.))
                                            .bg(th.raised)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.0 * ui_fs))
                                            .text_color(th.danger)
                                            .child("⚠"),
                                    )
                                    .child(main_col)
                                    .child(
                                        div()
                                            .id(("turn-resume", line_ix))
                                            .h(px(28.))
                                            .px(px(12.))
                                            .flex_none()
                                            .rounded(px(8.))
                                            .bg(th.raised)
                                            .border(px(0.5))
                                            .border_color(th.line_strong)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.0 * ui_fs))
                                            .text_color(th.text)
                                            .cursor_pointer()
                                            .child(t(self.locale(), "hdr.continue"))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _ev, _w, cx| {
                                                    if !this.gate_submit_for_trust(cx) {
                                                        return;
                                                    }
                                                    if let Some(id) = this.selected.clone() {
                                                        this.is_running = true;
                                                        let _ = this.cmd_tx.send(UiCmd::SendPrompt(
                                                            id,
                                                            "继续".to_string(),
                                                            Vec::new(),
                                                            Vec::new(),
                                                            this.swarm_on,
                                                            this.tower_on,
                                                        ));
                                                    }
                                                    cx.notify();
                                                }),
                                            ),
                                    )
                                    .into_any_element(),
                            );
                        }
                        _ => {}
                    }
                    if !line.media_ids.is_empty() {
                        if let Some(el) = self.media_row_el(line, th, line.kind == 0, cx) {
                            turn_rows.push(el);
                        }
                    }
                    if wt_anchor_ix == Some(line_ix) {
                        if let Some(el) = wt_block_el.take() {
                            turn_rows.push(el);
                        }
                    }
                    if fold_header_at.contains_key(&line_ix) {
                        group_header_ix = Some(child_before);
                        line_child.push(Some(child_before));
                    } else if turn_rows.len() > child_before {
                        line_child.push(Some(child_before));
                    } else {
                        line_child.push(group_header_ix);
                    }
                }
                self.transcript_line_child = line_child;
                self.transcript_fold_hidden = fold_hidden.clone();
                if let Some(t) = self.transcript_pending_scroll.take() {
                    if let Some(Some(ix)) = self.transcript_line_child.get(t).copied() {
                        self.scroll.scroll_to_top_of_item(ix);
                        self.at_bottom = false;
                    }
                }

                if self.is_running {
                    // ChatPane.vue workingLabel: working once the last turn has output
                    // (text/thinking/tools), requesting before that.
                    let has_output = {
                        let mut found = false;
                        for l in self.lines.iter().rev() {
                            if l.kind == 0 {
                                break;
                            }
                            if l.kind == 2
                                || l.kind == 3
                                || (l.kind == 1 && !l.text.trim().is_empty())
                            {
                                found = true;
                                break;
                            }
                        }
                        found
                    };
                    turn_rows.push(
                        div()
                            .w_full()
                            .max_w(px(READ_COL_W))
                            .mt(px(16.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                // WorkingIndicator.vue face: accent field, on-accent
                                // eyes (glance/blink animation has no GPUI equivalent).
                                div()
                                    .w(px(24.))
                                    .h(px(16.))
                                    .flex_none()
                                    .rounded(px(2.))
                                    .bg(th.accent)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.))
                                    .child(div().w(px(3.)).h(px(4.5)).bg(hsla(0.0, 0.0, 1.0, 1.0)))
                                    .child(div().w(px(3.)).h(px(4.5)).bg(hsla(0.0, 0.0, 1.0, 1.0))),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0 * ui_fs))
                                    .line_height(px(22.))
                                    .text_color(th.muted)
                                    .child(if self.pending_compact.is_some() {
                                        self.tr_text("压缩排队中…")
                                    } else if has_output {
                                        self.tr_text("工作中…")
                                    } else {
                                        self.tr_text("请求中…")
                                    }),
                            )
                            .into_any_element(),
                    );
                }
                let local_queued_rows: Vec<LocalQueuedPrompt> = self
                    .selected
                    .as_ref()
                    .and_then(|sid| self.local_queue_by_session.get(sid))
                    .cloned()
                    .unwrap_or_default();
                if !self.queued_prompts.is_empty() || !local_queued_rows.is_empty() {
                    let queued_count = self.queued_prompts.len() + local_queued_rows.len();
                    let mut stack = div()
                        .w_full()
                        .max_w(px(READ_COL_W))
                        .mt(px(16.))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .items_end()
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .justify_end()
                                .px(px(6.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_size(px(12.0 * ui_fs))
                                        .text_color(th.faint)
                                        .child("✉")
                                        .child("队列 · ")
                                        .child(
                                            div()
                                                .text_size(px(12.0 * ui_fs))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(th.accent)
                                                .child(tr_fmt_named(self.locale(), "{queued_count} 个任务等待发送", &[("queued_count", (queued_count).to_string())])),
                                        ),
                                ),
                        );
                    // Merged queue view (phase 1): local client-queue entries first
                    // (not yet sent), then server-queued prompts. TS holds the whole
                    // queue client-side; here the server queue still backs the
                    // steer/direct paths, hence the merge.
                    for (lix, lq) in local_queued_rows.iter().enumerate() {
                        let lsession = self.selected.clone().unwrap_or_default();
                        let lid = lq.id.clone();
                        let lexhausted =
                            lix == 0 && lq.flush_failures >= MAX_LOCAL_QUEUE_FLUSH_FAILURES;
                        let ltext = lq.text.clone();
                        stack = stack.child(
                            div()
                                .w_full()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .id(("local-queued-row", lix))
                                        .max_w(px(bubble_max_w))
                                        .bg(th.user_bubble)
                                        .rounded(px(12.))
                                        .px(px(8.))
                                        .pl(px(6.))
                                        .py(px(8.))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.faint)
                                                .child("⠿"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(14.0 * ui_fs))
                                                .line_height(px(21.))
                                                .text_color(th.text)
                                                .child(ltext),
                                        )
                                        .when(lexhausted, |d| {
                                            d.child(
                                                div()
                                                    .flex_none()
                                                    .text_size(px(12.0 * ui_fs))
                                                    .text_color(th.warning)
                                                    .child("⚠"),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id(("local-queued-abort", lix))
                                                .flex_none()
                                                .px(px(6.))
                                                .py(px(2.))
                                                .rounded(px(6.))
                                                .cursor_pointer()
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.muted)
                                                .child("取消")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        if this.remove_local_queue_entry(&lsession, &lid) {
                                                            this.resume_local_queue_if_idle(cx);
                                                        }
                                                        cx.notify();
                                                    }),
                                                ),
                                        ),
                                ),
                        );
                    }
                    for (qix, queued) in self.queued_prompts.clone().iter().enumerate() {
                        let _ = queued.created_at;
                        let qsession = self.selected.clone().unwrap_or_default();
                        let qpid = queued.id.clone();
                        let qsession_b = qsession.clone();
                        let qpid_b = qpid.clone();
                        let qtext = queued.text.clone();
                        let qsession_c = qsession_b.clone();
                        let qpid_c = qpid_b.clone();
                        let q_cpl: usize =
                            (((bubble_max_w - 24.0) / (7.0 * ui_fs)).floor() as usize).max(10);
                        let q_est_lines: usize = queued
                            .text
                            .lines()
                            .map(|l| ((l.chars().count() + q_cpl - 1) / q_cpl).max(1))
                            .sum();
                        let q_fold_key = format!("queue-fold-{qpid}");
                        let q_folded =
                            q_est_lines > 3 && !self.expanded.contains(&q_fold_key);
                        let q_display_text: String = if q_folded {
                            let budget = 3 * q_cpl;
                            let cut = queued
                                .text
                                .char_indices()
                                .nth(budget)
                                .map(|(i, _)| i)
                                .unwrap_or(queued.text.len());
                            queued.text[..cut.min(queued.text.len())].to_string()
                        } else {
                            queued.text.clone()
                        };
                        stack = stack.child(
                            div()
                                .w_full()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .id(("queued-row", qix))
                                        .max_w(px(bubble_max_w))
                                        .bg(th.user_bubble)
                                        .rounded(px(12.))
                                        .px(px(8.))
                                        .pl(px(6.))
                                        .py(px(8.))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.faint)
                                                .child("⠿"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(14.0 * ui_fs))
                                                .line_height(px(21.))
                                                .text_color(th.text)
                                                .child(q_display_text.clone()),
                                        )
                                        .when(q_est_lines > 3, |d| {
                                            let fold_key_btn = q_fold_key.clone();
                                            let folded_now = q_folded;
                                            d.child(
                                                div()
                                                    .id(("queue-fold-toggle", qix))
                                                    .px(px(6.))
                                                    .py(px(2.))
                                                    .rounded(px(4.))
                                                    .cursor_pointer()
                                                    .text_size(px(11.0 * ui_fs))
                                                    .text_color(th.muted)
                                                    .hover(|d| d.bg(th.hover))
                                                    .child(if folded_now { "展开" } else { "收起" })
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _ev, _w, cx| {
                                                            if this.expanded.contains(&fold_key_btn) {
                                                                this.expanded.remove(&fold_key_btn);
                                                            } else {
                                                                this.expanded.insert(fold_key_btn.clone());
                                                            }
                                                            cx.notify();
                                                        }),
                                                    ),
                                            )
                                        })
                                        .when(qix == 0, |d| d.child(
                                            div()
                                                .id(("queued-steer", qix))
                                                .flex_none()
                                                .px(px(6.))
                                                .py(px(2.))
                                                .rounded(px(6.))
                                                .cursor_pointer()
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.muted)
                                                .child("转向"))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        if !qsession.is_empty() && !qpid.is_empty() {
                                                            let _ = this.cmd_tx.send(
                                                                UiCmd::SteerQueued(qsession.clone(), vec![qpid.clone()]),
                                                            );
                                                        }
                                                        cx.notify();
                                                    }),
                                                ),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, _w, cx| {
                                                let cleaned = this.restore_edit_pills(&qtext);
                                                this.input_refill_pending = Some(cleaned);
                                                if !qsession_c.is_empty() && !qpid_c.is_empty() {
                                                    let _ = this.cmd_tx.send(UiCmd::AbortQueued(
                                                        qsession_c.clone(),
                                                        qpid_c.clone(),
                                                    ));
                                                }
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            div()
                                                .id(("queued-abort", qix))
                                                .flex_none()
                                                .px(px(6.))
                                                .py(px(2.))
                                                .rounded(px(6.))
                                                .cursor_pointer()
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.muted)
                                                .child("取消")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        if !qsession_b.is_empty() && !qpid_b.is_empty() {
                                                            let _ = this.cmd_tx.send(
                                                                UiCmd::AbortQueued(qsession_b.clone(), qpid_b.clone()),
                                                            );
                                                        }
                                                        cx.notify();
                                                    }),
                                                ),
                                        ),
                                ),
                        );
                    }
                    turn_rows.push(stack.into_any_element());
                }
                let turn_rows: Vec<AnyElement> = {
                    let setsize = turn_rows.len();
                    turn_rows
                        .into_iter()
                        .enumerate()
                        .map(|(ix, row)| {
                            div()
                                .id(("turn-row", ix))
                                .w_full()
                                .flex()
                                .flex_col()
                                .items_center()
                                .role(Role::ListItem)
                                .aria_position_in_set(ix + 1)
                                .aria_size_of_set(setsize)
                                .child(row)
                                .into_any_element()
                        })
                        .collect()
                };
        ChatPrepared { is_mobile, agent_tabs_el, turn_rows, toc_el }
    }
}
