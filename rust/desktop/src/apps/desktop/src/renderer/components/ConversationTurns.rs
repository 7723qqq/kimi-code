#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::packages::app_components::src::chat::{
    live_compaction_row as LiveCompactionRow, turn_failed_card as TurnFailedCard,
};
use super::RenderPrepared::ChatPrepared;

impl Desktop {
    pub(crate) fn render_chat_prepared(&mut self, th: Theme, base_text_style: &TextStyle, window: &mut Window, cx: &mut Context<Self>) -> ChatPrepared {
                let keys = transcript_line_keys(&self.lines);
                if let Some(line_ix) = self.transcript_pending_scroll {
                    if let Some(line) = self.lines.get(line_ix) {
                        let key = &keys[line_ix];
                        self.expanded.insert(format!("fold-{}", line.turn_id));
                        self.expanded.insert(format!("user-fold-{key}"));
                        self.expanded.insert(format!("goal-{key}"));
                        if matches!(line.kind, 2 | 3) {
                            self.expanded.insert(if line.id.is_empty() { format!("__empty_{key}") } else { line.id.clone() });
                        }
                    }
                }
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
                                .border(px(1.))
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
                                .border(px(1.))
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
                    Some(
                        crate::packages::app_components::src::chat::AgentDetailPanel::Props::default()
                            .agent_detail_panel_el(row),
                    )
                } else {
                    None
                };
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
                    if !crate::packages::app_client::src::composables::useFlatSessions::load_more_pages_needed(
                        self.view.get("hasMore").and_then(Value::as_bool).unwrap_or(false),
                        self.view.get("nextPageToken").and_then(Value::as_str),
                    ) && self.view.get("hasMore").and_then(Value::as_bool) != Some(true)
                    {
                        self.lines.iter().position(|l| l.kind == 0)
                    } else {
                        None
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
                use crate::packages::app_components::src::chat::TranscriptList::NativeTranscriptRow;
                use std::hash::{Hash, Hasher};
                let mut rows = Vec::new();
                for (line_ix, line) in self.lines.iter().enumerate() {
                    let fold_label = fold_header_at.get(&line_ix).cloned();
                    if fold_hidden.contains(&line_ix) && fold_label.is_none() {
                        line_child.push(group_header_ix);
                        prev_kind = Some(2);
                        continue;
                    }
                    let row_ix = rows.len();
                    if fold_label.is_some() { group_header_ix = Some(row_ix); }
                    line_child.push(Some(row_ix));
                    let mut revision = std::collections::hash_map::DefaultHasher::new();
                    (&line.text, &line.item_status, &line.tool_name, &line.tool_summary, &line.tool_chip,
                        &line.tool_status, &line.tool_input_text, &line.tool_input_json, &line.tool_output).hash(&mut revision);
                    (&line.created_at, &line.system_text, &line.system_kind, &line.origin_kind, &line.origin_text,
                        &line.media_ids, &line.file_attachments, line.reasoning_ms, &line.steer_phase, line.err,
                        line.is_compaction_error, &line.trigger).hash(&mut revision);
                    let folded = fold_hidden.contains(&line_ix);
                    rows.push(NativeTranscriptRow {
                        key: keys[line_ix].clone(), line: Some(line_ix),
                        margin_top: transcript_row_margin(prev_kind, line.kind),
                        fold_label, folded, worktree: wt_anchor_ix == Some(line_ix), revision: revision.finish(),
                    });
                    prev_kind = Some(if folded { 2 } else { line.kind });
                }
                rows.push(NativeTranscriptRow {
                    key: "transcript-tail".into(), line: None, margin_top: 0., fold_label: None,
                    folded: false, worktree: false, revision: 0,
                });
                self.transcript_line_child = line_child;
                self.transcript_fold_hidden = fold_hidden;
                let mut expanded: Vec<_> = self.expanded.iter().cloned().collect();
                expanded.sort();
                let environment = format!("{inner_w:.1}:{}:{expanded:?}:{:?}", ui_font_scale_factor(), self.turn_files);
                let scope = format!("{}:{}", self.selected.as_deref().unwrap_or_default(), self.view_agent);
                let selection_keys: Vec<_> = rows.iter().map(|row| row.key.clone()).collect();
                self.transcript_selection.borrow_mut().begin_frame(&scope, &selection_keys);
                self.transcript.sync(scope, rows, environment, self.at_bottom);
                self.at_bottom = self.transcript.list.is_following_tail();
                if let Some(line) = self.transcript_pending_scroll.take() {
                    if let Some(Some(index)) = self.transcript_line_child.get(line) {
                        self.transcript.navigate(*index);
                        if find_current_line == Some(line) && !self.find_query.is_empty() {
                            *self.transcript.search_target.borrow_mut() = Some((self.transcript.rows[*index].key.clone(), self.find_query.clone()));
                        }
                        self.at_bottom = false;
                    }
                }
                let weak_scroll = cx.weak_entity();
                self.transcript.list.set_scroll_handler(move |_, window, cx| {
                    let weak = weak_scroll.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.at_bottom = this.transcript.list.is_following_tail();
                            if this.at_bottom { this.pill_new = false; }
                            if !this.at_bottom && this.transcript.near_start() { this.try_load_older(); }
                            cx.notify();
                        });
                    });
                });
                let weak = cx.weak_entity();
                let style = base_text_style.clone();
                let transcript = crate::packages::app_components::src::chat::VirtualList::virtual_list_el(
                    self.transcript.list.clone(), move |index, window, cx| {
                        weak.update(cx, |this, cx| {
                            this.render_transcript_row(index, inner_w, bubble_max_w, find_current_line, th, &style, window, cx)
                        }).unwrap_or_else(|_| div().into_any_element())
                    },
                ).into_any_element();
                ChatPrepared { is_mobile, agent_tabs_el, turn_rows: vec![transcript], toc_el }
    }

    pub(crate) fn render_transcript_row(&mut self, index: usize, inner_w: f32, bubble_max_w: f32,
        find_current_line: Option<usize>, th: Theme, base_text_style: &TextStyle,
        window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.transcript.rows.get(index).cloned() else { return div().into_any_element(); };
        let count = self.transcript.rows.len();
        let selection = self.transcript_selection.clone();
        let weak = cx.weak_entity();
        let focus = self.transcript_selection_focus.clone();
        let rows = with_native_transcript_text(&row.key, selection, weak, focus, || {
            if let Some(line_ix) = row.line {
                self.render_transcript_line(line_ix, &row.key, row.margin_top, row.fold_label.as_deref(), row.folded,
                    row.worktree, inner_w, bubble_max_w, find_current_line, th, base_text_style, cx)
            } else {
                self.render_transcript_tail(bubble_max_w, th, cx)
            }
        });
        crate::packages::app_components::src::chat::TranscriptList::transcript_list_el(index, count, &row.key, rows, th,
            crate::packages::app_components::src::chat::TranscriptList::NativeTranscriptSearch {
                list: self.transcript.list.clone(), selection: self.transcript_selection.clone(),
                requested: self.transcript.search_target.clone(),
            })
    }

    fn render_transcript_line(&mut self, target_line: usize, row_key: &str, margin_top: f32, fold_label: Option<&str>,
        folded: bool, worktree: bool, inner_w: f32, bubble_max_w: f32, find_current_line: Option<usize>,
        th: Theme, base_text_style: &TextStyle, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut turn_rows = Vec::new();
        let fold_header_at: std::collections::HashMap<usize, String> = fold_label
            .map(|label| (target_line, label.to_string())).into_iter().collect();
        let fold_hidden: std::collections::HashSet<usize> = folded.then_some(target_line).into_iter().collect();
        let wt_anchor_ix = worktree.then_some(target_line);
        let session_id = self.selected.clone().unwrap_or_default();
        let mut wt_block_el = if worktree {
            self.selected_worktree_value().map(|value| self.wt_progress_block_el(th, &value, &session_id, cx))
        } else { None };
        let ui_fs = ui_font_scale_factor();
        for (line_ix, line) in self.lines.get(target_line).into_iter().map(|line| (target_line, line)) {
                    let child_before = turn_rows.len();
                    // .chat gap vars (ChatPane.vue): turn 16 / assistant 10 / block 10 / strip 12 / tight 4.
                    if let Some(fold_label) = fold_header_at.get(&line_ix) {
                        let fold_key = format!("fold-{}", line.turn_id);
                        let fold_open = self.expanded.contains(&fold_key);
                        let flabel = fold_label.clone();
                        turn_rows.push(
                            crate::packages::app_components::src::chat::TurnFold::turn_fold_el(
                                &flabel,
                                fold_open,
                                th,
                                None,
                            )
                            .id(("turn-fold-header", line_ix))
                            .w_full()
                            .max_w(px(READ_COL_W))
                            .cursor_pointer()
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
                        if fold_hidden.contains(&line_ix) { continue; }
                    } else if fold_hidden.contains(&line_ix) {
                        continue;
                    }
                    let mt = margin_top;
                    let find_here = find_current_line == Some(line_ix);
                    let is_run_end = self
                        .lines
                        .get(line_ix + 1)
                        .map(|next| next.kind != 1)
                        .unwrap_or(true);
                    match line.kind {
                        0 => {
                            if line.origin_kind == "goal" {
                                let eye_key = format!("goal-{row_key}");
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
                                            .rounded(px(16.))
                                            .rounded_br(px(4.))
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
                                        crate::packages::app_components::src::chat::MessageTime::message_time_el(
                                            &line.created_at,
                                            self.locale(),
                                            th,
                                        )
                                        .mt(px(4.))
                                        .px(px(4.))
                                        .text_size(px(14.0 * ui_fs))
                                        .line_height(px(20.)),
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
                                            .rounded(px(16.))
                                            .rounded_br(px(4.))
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
                                        crate::packages::app_components::src::chat::MessageTime::message_time_el(
                                            &line.created_at,
                                            self.locale(),
                                            th,
                                        )
                                        .mt(px(4.))
                                        .px(px(4.))
                                        .text_size(px(14.0 * ui_fs))
                                        .line_height(px(20.)),
                                    );
                                }
                                turn_rows.push(row.into_any_element());
                            } else {
                                let user_fold_key = format!("user-fold-{row_key}");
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
                                                    .border(px(1.))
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
                                            .rounded_tl(px(16.))
                                            .rounded_tr(px(16.))
                                            .rounded_br(px(4.))
                                            .rounded_bl(px(16.))
                                            .px(px(18.))
                                            .py(px(12.))
                                            .child(
                                                div()
                                                    .text_size(px(15.0 * ui_fs))
                                                    .line_height(px(24.))
                                                    .text_color(th.text)
                                                    .child(native_plain_text(user_display_text.clone(), th, base_text_style, 15.0 * ui_fs, 24., th.text)),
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
                                                .rounded(px(7.))
                                                .border(px(1.))
                                                .border_color(th.line)
                                                .bg(th.surface)
                                                .hover(|d| d.bg(th.hover).border_color(th.line_strong))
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
                                            .mt(px(4.))
                                            .px(px(8.))
                                            .py(px(2.))
                                            .rounded(px(6.))
                                            .cursor_pointer()
                                            .text_size(px(12.0 * ui_fs))
                                            .text_color(th.muted)
                                            .hover(|d| d.bg(th.hover).text_color(th.text))
                                            .when(!folded_now, |d| d.bg(th.accent_soft).text_color(th.accent))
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
                                            .rounded(px(6.))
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
                                            .rounded(px(6.))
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
                                        crate::packages::app_components::src::chat::MessageTime::message_time_el(
                                            &line.created_at,
                                            self.locale(),
                                            th,
                                        )
                                        .pl(px(3.))
                                        .text_size(px(14.0 * ui_fs))
                                        .line_height(px(20.))
                                        .text_color(th.muted),
                                    );
                                }
                                row = row.child(meta);
                                turn_rows.push(row.into_any_element());
                            }
                        }
                        1 => {
                            let is_run_start = line_ix == 0
                                || self
                                    .lines
                                    .get(line_ix - 1)
                                    .map(|prev| prev.kind != 1)
                                    .unwrap_or(true);
                            let mut row = div()
                                .w_full()
                                .max_w(px(READ_COL_W))
                                .mt(px(mt))
                                .when(find_here, |d| d.bg(th.accent_soft).rounded(px(12.)))
                                .flex()
                                .flex_col()
                                .when(is_run_start, |d| {
                                    let byline_time = if !line.created_at.is_empty() {
                                        time_hhmm(&line.created_at)
                                    } else {
                                        String::new()
                                    };
                                    d.child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.))
                                            .mb(px(8.))
                                            .child(brand_logo_el(
                                                "assistant-byline-logo",
                                                22.,
                                                theme_is_dark(&self.theme_scheme),
                                                th,
                                            ))
                                            .child(
                                                div()
                                                    .text_size(px(14.0 * ui_fs))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(th.text_strong)
                                                    .child("Kimi"),
                                            )
                                            .child(
                                                div()
                                                    .px(px(6.))
                                                    .py(px(1.))
                                                    .rounded(px(6.))
                                                    .bg(th.accent_soft)
                                                    .text_size(px(11.0 * ui_fs))
                                                    .text_color(th.accent)
                                                    .child("AI"),
                                            )
                                            .when(!byline_time.is_empty(), |b| {
                                                b.child(
                                                    div()
                                                        .text_size(px(12.0 * ui_fs))
                                                        .text_color(th.faint)
                                                        .child(byline_time),
                                                )
                                            }),
                                    )
                                })
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .children(markdown_blocks(&line.text, th, &base_text_style)),
                                );
                            if is_run_end && line.item_status != "running" {
                                let copy_text = line.text.clone();
                                let quote_text: String = line.text.trim().chars().take(280).collect();
                                let mut foot = div()
                                    .mt(px(6.))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .id(("copy-assistant", line_ix))
                                            .h(px(24.))
                                            .px(px(6.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(6.))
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
                                    .when(!quote_text.is_empty(), |f| {
                                        let peek_qt = quote_text.clone();
                                        f.child(
                                            div()
                                                .id(("sidechat-quote-assistant", line_ix))
                                                .h(px(24.))
                                                .px(px(7.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded(px(6.))
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.muted)
                                                .hover(|d| d.bg(th.accent_soft).text_color(th.accent))
                                                .cursor_pointer()
                                                .child("追问")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        this.side_quote = Some(quote_text.clone());
                                                        this.open_panel_page(PanelPage::SideChat, cx);
                                                        cx.notify();
                                                    }),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id(("peek-quote-assistant", line_ix))
                                                .h(px(24.))
                                                .px(px(7.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded(px(6.))
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.muted)
                                                .hover(|d| d.bg(th.accent_soft).text_color(th.accent))
                                                .cursor_pointer()
                                                .child(if self.locale() == Locale::Zh { "引用浮层" } else { "Peek" })
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        this.peek_quote = Some(peek_qt.clone());
                                                        this.peek_replies.clear();
                                                        cx.notify();
                                                    }),
                                                ),
                                        )
                                    });
                                if line.turn_number > 0 {
                                    let fork_sid = self.selected.clone().unwrap_or_default();
                                    let fork_turn = line.turn_number;
                                    if !fork_sid.is_empty() {
                                        foot = foot.child(
                                            div()
                                                .id(("fork-assistant", line_ix))
                                                .h(px(24.))
                                                .px(px(6.))
                                                .py(px(2.))
                                                .flex()
                                                .items_center()
                                                .rounded(px(6.))
                                                .cursor_pointer()
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.muted)
                                                .hover(|d| d.bg(th.hover).text_color(th.text))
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
                                        crate::packages::app_components::src::chat::MessageTime::message_time_el(
                                            &line.created_at,
                                            self.locale(),
                                            th,
                                        )
                                        .text_size(px(14.0 * ui_fs))
                                        .line_height(px(20.)),
                                    );
                                }
                                if !line.turn_id.is_empty() {
                                    let fb_turn_id = line.turn_id.clone();
                                    let fb_reply_id = line.id.clone();
                                    let fb_turn_up = line.turn_id.clone();
                                    let fb_reply_up = line.id.clone();
                                    let fb_target = self.native_turn_feedback_target(&fb_turn_id, &fb_reply_id);
                                    let fb_entry = fb_target.as_ref().and_then(|target| self.native_feedback.entry(target));
                                    let up_active = fb_entry.and_then(|entry| entry.active_rating.as_deref()) == Some("up");
                                    let down_active = fb_entry.and_then(|entry| entry.active_rating.as_deref()) == Some("down");
                                    let fb_recorded = fb_entry.is_some_and(|entry| !entry.pending && entry.feedback_id.is_some());
                                    let fb_pending = fb_entry.is_some_and(|entry| entry.pending);
                                    let fb_thanks = fb_entry.and_then(|entry| entry.thanks_until).is_some_and(|deadline| deadline > std::time::Instant::now());
                                    let active_fb_rating = if up_active {
                                        Some("up")
                                    } else if down_active {
                                        Some("down")
                                    } else {
                                        None
                                    };
                                    if fb_thanks && fb_recorded {
                                        foot = foot.child(
                                            div().text_size(px(12.0 * ui_fs)).text_color(th.muted).child(t(self.locale(), "fb.rated")),
                                        );
                                    }
                                    if fb_pending { foot = foot.child(div().text_size(px(12.0 * ui_fs)).text_color(th.muted).child("…")); }
                                    if active_fb_rating.is_some() {
                                        foot = foot.child(
                                            crate::packages::app_components::src::chat::SessionRatingRow::session_rating_row_el(
                                                active_fb_rating,
                                                self.locale(),
                                                th,
                                            ),
                                        );
                                    }
                                    if crate::apps::desktop::src::renderer::components::feedback::TurnFeedbackActions::show_up_button(active_fb_rating) {
                                        foot = foot.child(
                                            div()
                                                .id(("turn-feedback-up", line_ix))
                                                .h(px(24.))
                                                .px(px(6.))
                                                .py(px(2.))
                                                .flex()
                                                .items_center()
                                                .rounded(px(6.))
                                                .cursor_pointer()
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.muted)
                                                .hover(|d| d.bg(th.hover))
                                                .when(up_active, |d| d.bg(th.accent_soft).text_color(th.accent))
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
                                    if crate::apps::desktop::src::renderer::components::feedback::TurnFeedbackActions::show_down_button(active_fb_rating) {
                                        foot = foot.child(
                                            div()
                                                .id(("turn-feedback-down", line_ix))
                                                .h(px(24.))
                                                .px(px(6.))
                                                .py(px(2.))
                                                .flex()
                                                .items_center()
                                                .rounded(px(6.))
                                                .cursor_pointer()
                                                .text_size(px(12.0 * ui_fs))
                                                .text_color(th.muted)
                                                .hover(|d| d.bg(th.hover))
                                                .when(down_active, |d| d.bg(th.accent_soft).text_color(th.accent))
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
                                format!("__empty_{row_key}")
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
                            let header_label = if dur_label.is_empty() {
                                title_text.clone()
                            } else {
                                format!("{title_text} {dur_label}")
                            };
                            let mut col = div()
                                .w_full()
                                .max_w(px(READ_COL_W))
                                .mt(px(mt))
                                .when(find_here, |d| d.bg(th.accent_soft).rounded(px(12.)))
                                .flex()
                                .flex_col()
                                .child(
                                    crate::packages::app_components::src::chat::ThinkingBlock::thinking_block_el(
                                        &header_label,
                                        "",
                                        is_expanded,
                                        th,
                                    )
                                    .self_start()
                                    .px(px(8.))
                                    .py(px(4.))
                                    .rounded(px(7.))
                                    .when(is_expanded, |d| d.bg(th.accent_soft))
                                    .id(("reasoning-title", line_ix))
                                    .hover(|d| d.bg(th.hover))
                                    .cursor_pointer()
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
                                        .ml(px(14.))
                                        .mt(px(6.))
                                        .border_l(px(2.))
                                        .border_dashed()
                                        .border_color(th.line_strong)
                                        .pl(px(12.))
                                        .child(
                                            div()
                                                .py(px(4.))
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
                                format!("__empty_{row_key}")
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
                                .px(px(10.))
                                .py(px(6.))
                                .rounded(px(10.))
                                .bg(th.sidebar_bg)
                                .border(px(1.))
                                .border_color(th.line)
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .when(has_detail, |d| {
                                    d.cursor_pointer()
                                        .hover(|d| d.bg(th.accent_soft).border_color(th.accent))
                                })
                                .child(
                                    div()
                                        .w(px(22.))
                                        .h(px(22.))
                                        .rounded(px(6.))
                                        .bg(th.bg)
                                        .border(px(1.))
                                        .border_color(th.line)
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(12.))
                                        .text_color(th.accent)
                                        .child(glyph),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(13.0 * ui_fs))
                                        .font_weight(FontWeight::MEDIUM)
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
                                    crate::packages::app_components::src::chat::StatusGlyph::status_glyph_el(
                                        crate::packages::app_components::src::chat::StatusGlyph::StatusGlyphStatus::Fail,
                                        th,
                                    )
                                    .w(px(14.))
                                    .text_center()
                                    .text_size(px(12.0 * ui_fs))
                                    .line_height(px(20.)),
                                ),
                                "cancelled" => head.child(
                                    crate::packages::app_components::src::chat::StatusGlyph::status_glyph_el(
                                        crate::packages::app_components::src::chat::StatusGlyph::StatusGlyphStatus::Fail,
                                        th,
                                    )
                                    .w(px(14.))
                                    .text_center()
                                    .text_size(px(12.0 * ui_fs))
                                    .line_height(px(20.))
                                    .text_color(th.faint),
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
                                let mut registry_shown = false;
                                if !structured_shown && line.tool_name != "ExitPlanMode" {
                                    let mut tc = crate::packages::app_core::src::client::types::ToolCall::default();
                                    tc.id = line.id.clone();
                                    tc.name = line.tool_name.clone();
                                    tc.arg = if !line.tool_input_json.is_empty() {
                                        line.tool_input_json.clone()
                                    } else {
                                        line.tool_input_text.clone()
                                    };
                                    tc.status = line.tool_status.clone();
                                    if !line.tool_output.is_empty() {
                                        tc.output = line
                                            .tool_output
                                            .lines()
                                            .map(str::to_string)
                                            .collect();
                                        tc.resultText = line.tool_output.clone();
                                    }
                                    tc.defaultExpanded = true;
                                    body = body.child(
                                        crate::packages::app_components::src::chat::tool_calls::toolRegistry::render_tool_call_el(
                                            &tc,
                                            true,
                                            Some(true),
                                            self.locale(),
                                            th,
                                            None,
                                        ),
                                    );
                                    let tool_icon = crate::packages::app_components::src::lib::tool_meta::tool_icon_name(&line.tool_name);
                                    body = body.child(
                                        crate::packages::app_components::src::chat::ToolCall::tool_call_el(
                                            &tc,
                                            true,
                                            !tool_icon.is_empty(),
                                            self.locale(),
                                            th,
                                            None,
                                        ),
                                    );
                                    if matches!(line.tool_name.as_str(), "Write" | "Edit" | "MultiEdit" | "Replace") {
                                        use crate::packages::app_core::src::client::diff_lines::DiffViewLineKind;
                                        use crate::packages::app_core::src::client::tool_diff::{
                                            build_edit_diff_lines, build_write_content, tool_file_path,
                                        };
                                        let diff_changes = serde_json::from_str::<Value>(&line.tool_input_json)
                                            .unwrap_or(Value::Null);
                                        let diff_props = crate::packages::app_components::src::chat::DiffView::Props {
                                            changes: diff_changes.clone(),
                                            fileDiff: if diff_changes.is_null() {
                                                Vec::new()
                                            } else {
                                                vec![diff_changes]
                                            },
                                            cwd: workspace_root(),
                                            ..Default::default()
                                        };
                                        let file_path = tool_file_path(&line.tool_input_json).unwrap_or_default();
                                        let mut diff_body = div().flex().flex_col().w_full().min_w_0();
                                        if !file_path.is_empty() {
                                            diff_body = diff_body.child(
                                                div()
                                                    .px(px(10.))
                                                    .py(px(4.))
                                                    .border_b_1()
                                                    .border_color(th.line)
                                                    .bg(th.surface)
                                                    .text_size(px(11.))
                                                    .text_color(th.muted)
                                                    .truncate()
                                                    .child(file_path),
                                            );
                                        }
                                        const MAX_ROWS: usize = 80;
                                        let mut has_diff_content = false;
                                        if let Some(dlines) = build_edit_diff_lines(&line.tool_name, &line.tool_input_json) {
                                            has_diff_content = !dlines.is_empty();
                                            let total = dlines.len();
                                            for dl in dlines.into_iter().take(MAX_ROWS) {
                                                let (glyph, fg, bg) = match dl.kind {
                                                    DiffViewLineKind::Add => ("+", th.accent, th.accent_soft),
                                                    DiffViewLineKind::Del => ("-", th.danger, th.sunken),
                                                    DiffViewLineKind::Hunk => ("@", th.muted, th.surface),
                                                    DiffViewLineKind::Context => (" ", th.text, th.sunken),
                                                };
                                                let no_label = match (dl.old_no, dl.new_no) {
                                                    (Some(o), Some(n)) => format!("{o:>4} {n:>4}"),
                                                    (Some(o), None) => format!("{o:>4}     "),
                                                    (None, Some(n)) => format!("     {n:>4}"),
                                                    (None, None) => "         ".to_string(),
                                                };
                                                diff_body = diff_body.child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .gap(px(8.))
                                                        .px(px(8.))
                                                        .py(px(1.))
                                                        .bg(bg)
                                                        .text_size(px(11.))
                                                        .child(div().flex_none().text_color(th.faint).child(no_label))
                                                        .child(div().flex_none().text_color(fg).child(glyph))
                                                        .child(div().flex_1().min_w_0().truncate().text_color(fg).child(dl.text)),
                                                );
                                            }
                                            if total > MAX_ROWS {
                                                diff_body = diff_body.child(
                                                    div()
                                                        .px(px(10.))
                                                        .py(px(3.))
                                                        .text_size(px(11.))
                                                        .text_color(th.faint)
                                                        .child(format!("… (+{} lines)", total - MAX_ROWS)),
                                                );
                                            }
                                        } else if let Some(wc) = build_write_content(&line.tool_name, &line.tool_input_json) {
                                            let wlines: Vec<&str> = wc.content.lines().collect();
                                            has_diff_content = !wlines.is_empty();
                                            let total = wlines.len();
                                            for (idx, txt) in wlines.into_iter().take(MAX_ROWS).enumerate() {
                                                diff_body = diff_body.child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .gap(px(8.))
                                                        .px(px(8.))
                                                        .py(px(1.))
                                                        .bg(th.accent_soft)
                                                        .text_size(px(11.))
                                                        .child(div().flex_none().text_color(th.faint).child(format!("{:>4}", idx + 1)))
                                                        .child(div().flex_none().text_color(th.accent).child("+"))
                                                        .child(div().flex_1().min_w_0().truncate().text_color(th.text).child(txt.to_string())),
                                                );
                                            }
                                            if total > MAX_ROWS {
                                                diff_body = diff_body.child(
                                                    div()
                                                        .px(px(10.))
                                                        .py(px(3.))
                                                        .text_size(px(11.))
                                                        .text_color(th.faint)
                                                        .child(format!("… (+{} lines)", total - MAX_ROWS)),
                                                );
                                            }
                                        }
                                        if has_diff_content {
                                            body = body.child(diff_props.diff_view_themed_el(diff_body, th));
                                        }
                                    }
                                    if matches!(line.tool_name.as_str(), "Bash" | "Shell") {
                                        let bash_cmd = serde_json::from_str::<Value>(&line.tool_input_json)
                                            .ok()
                                            .and_then(|v| {
                                                v.get("command")
                                                    .or_else(|| v.get("cmd"))
                                                    .and_then(Value::as_str)
                                                    .map(str::to_string)
                                            })
                                            .unwrap_or_else(|| line.tool_input_text.clone());
                                        let bash_member = crate::packages::app_core::src::client::types::AgentMember {
                                            id: line.id.clone(),
                                            toolCallId: line.id.clone(),
                                            name: line.tool_name.clone(),
                                            kind: Value::String("shell".to_string()),
                                            status: line.tool_status.clone(),
                                            prompt: bash_cmd,
                                            outputLines: line.tool_output.lines().map(str::to_string).collect(),
                                            ..Default::default()
                                        };
                                        body = body.child(
                                            crate::packages::app_components::src::chat::BashTaskPanel::bash_task_panel_el(
                                                Some(&bash_member),
                                                th,
                                            ),
                                        );
                                    }
                                    registry_shown = true;
                                }
                                if !structured_shown && !registry_shown && !line.tool_input_text.is_empty() {
                                    if line.tool_name == "ExitPlanMode" {
                                        let mut plan_col = div()
                                            .w_full()
                                            .bg(th.surface)
                                            .border(px(1.))
                                            .border_color(th.line)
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
                                                .border(px(1.))
                                                .border_color(th.line)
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
                                if !registry_shown && !line.tool_output.is_empty() {
                                    body = body.child(
                                        div()
                                            .w_full()
                                            .bg(th.surface)
                                            .border(px(1.))
                                            .border_color(th.line)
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
                                            crate::packages::app_components::src::chat::AuthMedia::auth_media_el(
                                                "image",
                                                &line.tool_name,
                                                crate::packages::app_components::src::chat::useResolvedMedia::ResolvedMediaStatus::Idle,
                                                th,
                                            ),
                                        );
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
                                if matches!(line.tool_name.to_lowercase().as_str(), "askuser" | "askuserquestion")
                                    && line.tool_status == "ok"
                                {
                                    let receipt_rows = vec![
                                        crate::packages::app_components::src::chat::AskAnswerReceipt::AnswerReceiptRow {
                                            question: line.tool_name.clone(),
                                            answer: line.tool_output.clone(),
                                        },
                                    ];
                                    body = body
                                        .child(
                                            crate::packages::app_components::src::chat::AskAnswerReceipt::ask_answer_receipt_el(
                                                &receipt_rows,
                                                true,
                                                th,
                                            ),
                                        )
                                        .child(
                                            crate::packages::app_components::src::chat::QuestionNotificationCard::question_notification_card_el(
                                                crate::packages::app_components::src::chat::QuestionNotificationCard::QuestionNotificationState::Answered,
                                                &line.tool_output,
                                                th,
                                            ),
                                        );
                                }
                                if line.tool_status == "running" {
                                    body = body.child(
                                        crate::packages::app_components::src::chat::ActivityRun::activity_run_el(
                                            &line.tool_name,
                                            crate::packages::app_components::src::chat::ActivityRun::ActivityRunStatus::Running,
                                            true,
                                            th,
                                            None,
                                        ),
                                    );
                                }
                                col = col.child(body);
                            }
                            turn_rows.push(col.into_any_element());
                        }
                        5 => {
                            if line.system_kind == "notification" {
                                let inner = div()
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
                                    );
                                turn_rows.push(
                                    crate::packages::app_components::src::chat::NotificationCard::Props::default()
                                        .notification_card_el(inner),
                                );
                            } else if line.system_kind == "cron" {
                                turn_rows.push(
                                    div()
                                        .w_full()
                                        .max_w(px(READ_COL_W))
                                        .mt(px(mt))
                                        .child(
                                            crate::packages::app_components::src::chat::cron_notice::cron_notice_el(
                                                &line.system_text,
                                                &line.trigger,
                                                th,
                                            ),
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
                                        .child(div().flex_1().h(px(1.)).bg(th.line))
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(px(12.0 * ui_fs))
                                                .line_height(px(16.))
                                                .text_color(th.faint)
                                                .child(line.system_text.clone()),
                                        )
                                        .child(div().flex_1().h(px(1.)).bg(th.line))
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
                            let resume_btn = div()
                                .id(("turn-resume", line_ix))
                                .h(px(28.))
                                .px(px(12.))
                                .flex_none()
                                .rounded(px(8.))
                                .bg(th.bg)
                                .border(px(1.))
                                .border_color(th.line_strong)
                                .hover(|d| d.bg(th.hover))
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
                                )
                                .into_any_element();
                            turn_rows.push(
                                TurnFailedCard::turn_failed_card_el(
                                    line.text.clone(),
                                    &line.system_text,
                                    mt,
                                    ui_fs,
                                    th,
                                    Some(resume_btn),
                                )
                                .border(px(0.))
                                .border_l(px(2.))
                                .border_color(th.danger)
                                .rounded_tl(px(0.))
                                .rounded_bl(px(0.))
                                .rounded_tr(px(8.))
                                .rounded_br(px(8.))
                                .px(px(12.))
                                .py(px(10.))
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
                }
        turn_rows
    }

    fn render_transcript_tail(&mut self, bubble_max_w: f32, th: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ui_fs = ui_font_scale_factor();
        let mut turn_rows = Vec::new();
                if self.compacting || self.pending_compact.is_some() {
                    let instr = self
                        .pending_compact
                        .as_ref()
                        .map(|p| p.instruction.as_str());
                    let cancel_btn = (!self.compacting).then(|| {
                        div()
                            .id("scheduled-compaction-cancel")
                            .flex_none()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(6.))
                            .border(px(1.))
                            .border_color(th.line)
                            .bg(th.bg)
                            .hover(|d| d.bg(th.hover))
                            .cursor_pointer()
                            .text_size(px(12.0 * ui_fs))
                            .text_color(th.muted)
                            .child(t(self.locale(), "composer.cancelScheduledCompact"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.pending_compact = None;
                                    cx.notify();
                                }),
                            )
                            .into_any_element()
                    });
                    turn_rows.push(
                        LiveCompactionRow::live_compaction_row_el(
                            self.compacting,
                            instr,
                            ui_fs,
                            self.locale(),
                            th,
                            cancel_btn,
                        )
                        .into_any_element(),
                    );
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
                    let working_label = if self.pending_compact.is_some() {
                        self.tr_text("压缩排队中…")
                    } else if has_output {
                        self.tr_text("工作中…")
                    } else {
                        self.tr_text("请求中…")
                    };
                    let running_elapsed = self
                        .thinking_started_at
                        .map(|t0| format_duration_ms(t0.elapsed().as_millis() as u64))
                        .unwrap_or_default();
                    let notice_row =
                        crate::packages::app_components::src::chat::ActivityNotice::activity_notice_el(
                            &working_label,
                            &running_elapsed,
                            th,
                        );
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
                                crate::packages::app_components::src::chat::WorkingIndicator::working_indicator_el(
                                    Some(&working_label),
                                    None,
                                    false,
                                    th,
                                ),
                            )
                            .when(!running_elapsed.is_empty(), |d| d.child(notice_row))
                            .into_any_element(),
                    );
                }
                let local_queued_rows: Vec<LocalQueuedPrompt> = self
                    .selected
                    .as_ref()
                    .and_then(|sid| self.local_queue_by_session.get(sid))
                    .map(|rows| visible_local_queue_rows(rows, &self.queued_prompts))
                    .unwrap_or_default();
                if !self.queued_prompts.is_empty() || !local_queued_rows.is_empty()
                    || self.removed_queue_backup.as_ref().is_some_and(|saved| self.selected.as_deref() == Some(saved.session_id.as_str()))
                    || self.queue_editor.as_ref().is_some_and(|editor| self.selected.as_deref() == Some(editor.snapshot.session_id.as_str())) {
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
                        let lexhausted =
                            lix == 0 && lq.flush_failures >= MAX_LOCAL_QUEUE_FLUSH_FAILURES;
                        let local_controls = self.native_queue_controls(&lsession, true, &lq.id, lix, local_queued_rows.len(), th, cx);
                        stack = stack.child(
                            div()
                                .w_full()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("local-queued-row:{lsession}:{}", lq.id)))
                                        .max_w(px(bubble_max_w))
                                        .bg(th.user_bubble)
                                        .rounded(px(16.))
                                        .rounded_br(px(4.))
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
                                        .child(self.native_queue_content_el(&lq.text, &prompt_content_parts(&lq.text, &lq.attachments), th))
                                        .child(local_controls)
                                        .when(lexhausted, |d| {
                                            d.child(
                                                div()
                                                    .flex_none()
                                                    .text_size(px(12.0 * ui_fs))
                                                    .text_color(th.warning)
                                                    .child("⚠"),
                                            )
                                        }),
                                ),
                        );
                    }
                    for (qix, queued) in self.queued_prompts.clone().iter().enumerate() {
                        let qsession = self.selected.clone().unwrap_or_default();
                        let qpid = queued.id.clone();
                        let controls = self.native_queue_controls(&qsession, false, &qpid, qix, self.queued_prompts.len(), th, cx);
                        let edit_session = qsession.clone();
                        let edit_id = qpid.clone();
                        let q_cpl: usize =
                            (((bubble_max_w - 24.0) / (7.0 * ui_fs)).floor() as usize).max(10);
                        let q_est_lines: usize = queued
                            .text
                            .lines()
                            .map(|l| ((l.chars().count() + q_cpl - 1) / q_cpl).max(1))
                            .sum();
                        let q_fold_key = format!("queue-fold:{qsession}:{qpid}");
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
                                        .id(SharedString::from(format!("queued-row:{qsession}:{qpid}")))
                                        .max_w(px(bubble_max_w))
                                        .bg(th.user_bubble)
                                        .rounded(px(16.))
                                        .rounded_br(px(4.))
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
                                        .child(self.native_queue_content_el(&q_display_text, &queued.raw["content"], th))
                                        .when(q_est_lines > 3, |d| {
                                            let fold_key_btn = q_fold_key.clone();
                                            let folded_now = q_folded;
                                            d.child(
                                                div()
                                                    .id(SharedString::from(format!("queue-fold-toggle:{qsession}:{qpid}")))
                                                    .px(px(6.))
                                                    .py(px(2.))
                                                    .rounded(px(6.))
                                                    .cursor_pointer()
                                                    .text_size(px(11.0 * ui_fs))
                                                    .text_color(th.muted)
                                                    .hover(|d| d.bg(th.hover))
                                                    .child(if folded_now { "展开" } else { "收起" })
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _ev, _w, cx| {
                                                            cx.stop_propagation();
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
                                        .child(controls)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, window, cx| {
                                                cx.stop_propagation();
                                                this.edit_native_queue(&edit_session, false, &edit_id, window, cx);
                                            }),
                                        ),
                                ),
                        );
                    }
                    if let Some(editor) = self.native_queue_editor_el(th, cx) {
                        stack = stack.child(editor);
                    }
                    if let Some(backup) = self.removed_queue_backup.as_ref().filter(|backup| self.selected.as_deref() == Some(backup.session_id.as_str())) {
                        let restore_session = backup.session_id.clone();
                        let restore_id = backup.restore_id.clone();
                        stack = stack.child(
                            div()
                                .w_full()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("queue-restore:{restore_session}:{restore_id}")))
                                        .px(px(10.))
                                        .py(px(4.))
                                        .rounded(px(8.))
                                        .border_1()
                                        .border_color(th.line)
                                        .bg(th.sidebar_bg)
                                        .hover(|d| d.bg(th.hover))
                                        .cursor_pointer()
                                        .text_size(px(12.0 * ui_fs))
                                        .text_color(th.accent)
                                        .child(t(self.locale(), "composer.queueRestore"))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, _w, cx| {
                                                cx.stop_propagation();
                                                this.restore_native_queue(&restore_session, &restore_id, cx);
                                            }),
                                        ),
                                ),
                        );
                    }
                    turn_rows.push(stack.into_any_element());
                }
        turn_rows
    }
}

pub fn transcript_line_keys(lines: &[TurnLine]) -> Vec<String> {
    let mut occurrences = std::collections::HashMap::<String, usize>::new();
    lines.iter().map(|line| {
        let base = format!("{}:{}:{}:{}", line.turn_id, line.turn_number, line.kind, line.id);
        let occurrence = occurrences.entry(base.clone()).or_default();
        let key = format!("{base}:{occurrence}");
        *occurrence += 1;
        key
    }).collect()
}

fn transcript_row_margin(previous: Option<u8>, kind: u8) -> f32 {
    match (previous, kind) {
        (None, _) => 0.,
        (Some(0), 0) | (Some(3), 3) => 4.,
        (_, 0 | 5 | 6) => 16.,
        (Some(3), 1) | (_, 2) | (Some(1 | 2), 3) => 12.,
        _ => 10.,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn native_transcript_keys_survive_prepend_and_streamed_revisions() {
        let current = json!({ "turn_id": "current", "ordinal": 8, "items": [
            { "type": "user_message", "item_id": "question", "text": "question" },
            { "type": "assistant_message", "item_id": "answer", "text": "part", "status": "running" }
        ] });
        let original = format_turn_lines(&[current.clone()]);
        let keys = transcript_line_keys(&original);
        let older = json!({ "turn_id": "older", "ordinal": 7, "items": [
            { "type": "user_message", "item_id": "earlier", "text": "earlier" }
        ] });
        let mut updated = current;
        updated["items"][1]["text"] = json!("part completed with additional lines\nsecond line");
        updated["items"][1]["status"] = json!("completed");
        let next = format_turn_lines(&[older, updated]);
        assert_eq!(next.len(), original.len() + 1);
        assert_eq!(&transcript_line_keys(&next)[1..], keys.as_slice());
        assert_eq!(keys.iter().collect::<std::collections::HashSet<_>>().len(), original.len());
    }

    #[core::prelude::v1::test]
    fn native_transcript_keys_disambiguate_multiple_blocks_for_one_item() {
        let lines = format_turn_lines(&[json!({ "turn_id": "turn", "ordinal": 1, "items": [
            { "type": "assistant_message", "item_id": "same", "text": "first" },
            { "type": "assistant_message", "item_id": "same", "text": "second" }
        ] })]);
        let keys = transcript_line_keys(&lines);
        assert_eq!(keys.len(), 2);
        assert_ne!(keys[0], keys[1]);
        assert_eq!(transcript_row_margin(Some(3), 1), 12.);
    }
}
