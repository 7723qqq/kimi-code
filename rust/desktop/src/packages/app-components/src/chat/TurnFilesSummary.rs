//! Desktop methods ported from chat/TurnFilesSummary.rs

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

pub fn display_path(path: &str, cwd: &str) -> String {
    turn_file_display_path(path, cwd)
}

pub fn dir_of(path: &str, cwd: &str) -> String {
    let disp = display_path(path, cwd);
    let idx = disp.rfind('/').or_else(|| disp.rfind('\\'));
    match idx {
        Some(i) if i > 0 => disp[..i].to_string(),
        _ => String::new(),
    }
}

pub fn base_of(path: &str, cwd: &str) -> String {
    let disp = display_path(path, cwd);
    let idx = disp.rfind('/').or_else(|| disp.rfind('\\'));
    match idx {
        Some(i) => disp[i + 1..].to_string(),
        None => disp,
    }
}

pub fn row_stats(added: i64, removed: i64) -> Option<(i64, i64)> {
    if added == 0 && removed == 0 {
        None
    } else {
        Some((added, removed))
    }
}

impl Desktop {

    pub fn open_change(
        &mut self,
        turn_number: i64,
        path: String,
        cx: &mut Context<Self>,
    ) {
        let Some(sid) = self.selected.clone() else {
            return;
        };
        if sid.is_empty() {
            return;
        }
        self.change_diff_path = path.clone();
        self.change_diff_loading = true;
        self.change_diff_text.clear();
        self.turn_diff = Some((turn_number, path.clone()));
        self.turn_diff_start.clear();
        self.turn_diff_end.clear();
        self.turn_diff_rows.clear();
        self.turn_diff_ready = false;
        self.turn_diff_path = path.clone();
        self.panel_page = PanelPage::TurnDiff;
        self.panel_open = true;
        let _ = self
            .cmd_tx
            .send(UiCmd::TurnDiffFetch(sid, turn_number, path));
        cx.notify();
    }

    pub fn turn_files_card_el(
        &self,
        th: Theme,
        line_ix: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        const PREVIEW_COUNT: usize = 3;
        let turn_number = self.lines.get(line_ix)?.turn_number;
        if turn_number <= 0 {
            return None;
        }
        let changes = self.turn_files.get(&turn_number)?;
        if changes.is_empty() {
            return None;
        }
        let locale = self.locale();
        let title = if changes.len() == 1 {
            t(locale, "turnfiles.titleOne").replace("{number}", &changes.len().to_string())
        } else {
            t(locale, "turnfiles.titleOther").replace("{number}", &changes.len().to_string())
        };
        let any_uncountable = changes.iter().any(|c| c.binary || c.oversize);
        let (total_added, total_removed): (i64, i64) = changes
            .iter()
            .fold((0i64, 0i64), |(a, r), c| (a + c.additions, r + c.deletions));
        let has_totals = !any_uncountable && (total_added > 0 || total_removed > 0);
        let expanded = self.expanded.contains(&format!("turnfiles-{turn_number}"));
        let visible: Vec<&TurnChangeRow> = if expanded {
            changes.iter().collect()
        } else {
            changes.iter().take(PREVIEW_COUNT).collect()
        };
        let cwd = self.session_workspace_root();
        let mut card = div()
            .w_full()
            .max_w(px(READ_COL_W))
            .mt(px(10.))
            .rounded(px(12.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.bg)
            .px(px(12.))
            .py(px(8.));
        let mut head = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_none()
                    .text_size(px(13.))
                    .text_color(th.faint)
                    .child("✎"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .text_color(th.text)
                    .child(title),
            );
        if has_totals {
            let mut stats = div().flex_none().flex().items_center().gap_1();
            if total_added > 0 {
                stats = stats.child(
                    div()
                        .text_size(px(11.))
                        .font_family(code_font_name())
                        .text_color(th.success)
                        .child(format!("+{total_added}")),
                );
            }
            if total_removed > 0 {
                stats = stats.child(
                    div()
                        .text_size(px(11.))
                        .font_family(code_font_name())
                        .text_color(th.danger)
                        .child(format!("−{total_removed}")),
                );
            }
            let total = (total_added + total_removed).max(1) as f32;
            let add_w = 36.0 * total_added as f32 / total;
            let del_w = 36.0 * total_removed as f32 / total;
            let mut bar = div()
                .flex_none()
                .w(px(36.))
                .h(px(3.))
                .rounded_full()
                .overflow_hidden()
                .flex();
            if total_added > 0 {
                bar = bar.child(div().h(px(3.)).w(px(add_w)).bg(th.success));
            }
            if total_removed > 0 {
                bar = bar.child(div().h(px(3.)).w(px(del_w)).bg(th.danger));
            }
            stats = stats.child(bar);
            head = head.child(stats);
        }
        card = card.child(head);
        let mut list = div().flex().flex_col().mt(px(4.));
        for change in visible {
            let disp = turn_file_display_path(&change.path, &cwd);
            let (dir, base) = match disp.rfind('/') {
                Some(idx) if idx > 0 => (
                    disp[..idx].to_string(),
                    disp[idx + 1..].to_string(),
                ),
                _ => (String::new(), disp.clone()),
            };
            let cpath = change.path.clone();
            let sid = self.selected.clone().unwrap_or_default();
            let mut file_el = div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap_3()
                .cursor_pointer()
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.text)
                        .child(base),
                );
            if !dir.is_empty() {
                file_el = file_el.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .text_color(th.faint)
                        .child(dir),
                );
            }
            let file_el = file_el.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _w, cx| {
                    if sid.is_empty() {
                        return;
                    }
                    this.change_diff_path = cpath.clone();
                    this.change_diff_loading = true;
                    this.change_diff_text.clear();
                    this.turn_diff = Some((turn_number, cpath.clone()));
                    this.turn_diff_start.clear();
                    this.turn_diff_end.clear();
                    this.turn_diff_rows.clear();
                    this.turn_diff_ready = false;
                    this.turn_diff_path = cpath.clone();
                    this.panel_page = PanelPage::TurnDiff;
                    this.panel_open = true;
                    let _ = this
                        .cmd_tx
                        .send(UiCmd::TurnDiffFetch(sid.clone(), turn_number, cpath.clone()));
                    cx.notify();
                }),
            );
            let mut row = div()
                .flex()
                .items_center()
                .gap_3()
                .py(px(3.))
                .child(file_el);
            if change.additions > 0 || change.deletions > 0 {
                let mut st = div().flex_none().flex().items_center().gap_1();
                if change.additions > 0 {
                    st = st.child(
                        div()
                            .text_size(px(11.))
                            .font_family(code_font_name())
                            .text_color(th.success)
                            .child(format!("+{}", change.additions)),
                    );
                }
                if change.deletions > 0 {
                    st = st.child(
                        div()
                            .text_size(px(11.))
                            .font_family(code_font_name())
                            .text_color(th.danger)
                            .child(format!("−{}", change.deletions)),
                    );
                }
                row = row.child(st);
            }
            list = list.child(row);
        }
        card = card.child(list);
        if changes.len() > PREVIEW_COUNT {
            let hidden = changes.len() - PREVIEW_COUNT;
            let more_label = if expanded {
                t(locale, "turnfiles.showLess").to_string()
            } else if hidden == 1 {
                t(locale, "turnfiles.moreOne").to_string()
            } else {
                t(locale, "turnfiles.more").replace("{number}", &hidden.to_string())
            };
            let fold_key = format!("turnfiles-{turn_number}");
            card = card.child(
                div()
                    .mt(px(4.))
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(th.text)
                    .child(more_label)
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.faint)
                            .child(if expanded { "⌃" } else { "⌄" }),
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
                    ),
            );
        }
        Some(card.into_any_element())
    }
}
