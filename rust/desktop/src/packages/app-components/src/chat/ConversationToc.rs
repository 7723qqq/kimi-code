//! Desktop methods ported from chat/ConversationToc.rs
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::HashMap;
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
    pub fn toc_el(&self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let toc_items: Vec<(usize, String)> = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.kind == 0)
            .map(|(ix, l)| (ix, toc_title_for_line(l)))
            .collect();
        let toc_el: AnyElement = if toc_items.len() > 2 {
            let active_line = self
                .toc_active_line
                .filter(|ix| toc_items.iter().any(|(l, _)| l == ix))
                .or_else(|| toc_items.last().map(|(l, _)| *l));
            let wave: Option<f32> = self
                .toc_hover_ix
                .filter(|h| *h < toc_items.len())
                .map(|h| h as f32);
            let mut rail_col = div()
                .flex()
                .flex_col()
                .max_h(px(240.))
                .overflow_hidden()
                .py(px(8.));
            for (i, (line_ix, _title)) in toc_items.iter().enumerate() {
                let target = *line_ix;
                let is_active = active_line == Some(target);
                let is_hover = self.toc_hover_ix == Some(i);
                let scale: f32 = match wave {
                    Some(w) => {
                        let prox = (1.0 - (i as f32 - w).abs() / 3.0).max(0.0);
                        1.0 + 2.5 * prox.powf(1.5)
                    }
                    None => 1.0,
                };
                let bar_bg = if is_active || is_hover {
                    th.accent
                } else if self.toc_open {
                    th.muted
                } else {
                    th.line_strong
                };
                rail_col = rail_col.child(
                    div()
                        .id(("toc-bar", i))
                        .h(px(8.))
                        .w(px(44.))
                        .flex()
                        .items_center()
                        .px(px(8.))
                        .cursor_pointer()
                        .child(
                            div()
                                .h(px(2.))
                                .w(px(8.0 * scale))
                                .rounded_full()
                                .bg(bar_bg),
                        )
                        .on_mouse_move(cx.listener(move |this, _ev, _w, cx| {
                            if this.toc_hover_ix != Some(i) || !this.toc_open {
                                this.toc_hover_ix = Some(i);
                                this.toc_open = true;
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.toc_active_line = Some(target);
                                this.scroll_to_transcript_line(target, cx);
                                cx.notify();
                            }),
                        ),
                );
            }
            let mut toc_wrap = div()
                .id("conversation-toc")
                .absolute()
                .left(px(12.))
                .top(px(0.))
                .bottom(px(0.))
                .w(px(44.))
                .flex()
                .flex_col()
                .justify_center()
                .child(rail_col);
            if self.toc_open {
                let mut dir_list = div().flex().flex_col();
                for (i, (line_ix, title)) in toc_items.iter().enumerate() {
                    let target = *line_ix;
                    let is_active = active_line == Some(target);
                    let is_hover = self.toc_hover_ix == Some(i);
                    dir_list = dir_list.child(
                        div()
                            .id(("toc-entry", i))
                            .h(px(36.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .px(px(8.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .when(is_active || is_hover, |d| d.bg(th.hover))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(th.text)
                                    .child(title.clone()),
                            )
                            .on_mouse_move(cx.listener(move |this, _ev, _w, cx| {
                                if this.toc_hover_ix != Some(i) {
                                    this.toc_hover_ix = Some(i);
                                    cx.notify();
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    this.toc_active_line = Some(target);
                                    this.scroll_to_transcript_line(target, cx);
                                    cx.notify();
                                }),
                            ),
                    );
                }
                let locale = self.locale();
                let dir_card = div()
                    .id("toc-directory")
                    .flex()
                    .flex_col()
                    .w(px(260.))
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .track_scroll(&self.toc_scroll)
                    .rounded(px(12.))
                    .border(px(1.))
                    .border_color(th.line_strong)
                    .bg(th.bg)
                    .shadow_sm()
                    .py(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .px(px(12.))
                            .py(px(4.))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .child(t(locale, "conversation.toc")),
                            )
                            .child(
                                div()
                                    .id("toc-close")
                                    .px(px(6.))
                                    .cursor_pointer()
                                    .text_size(px(13.))
                                    .text_color(th.muted)
                                    .hover(|d| d.text_color(th.text))
                                    .child("×")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            this.toc_open = false;
                                            this.toc_hover_ix = None;
                                            cx.notify();
                                        }),
                                    ),
                            ),
                    )
                    .child(dir_list);
                toc_wrap = toc_wrap.child(
                    div()
                        .absolute()
                        .left(px(44.))
                        .top(px(0.))
                        .bottom(px(0.))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .child(dir_card),
                );
            }
            toc_wrap.into_any_element()
        } else {
            div().into_any_element()
        };
        toc_el
    }
}

pub const CONVERSATION_TOC_RAIL_ROW_HEIGHT: f64 = 8.0;
pub const CONVERSATION_TOC_EXPANDED_WIDTH: f64 = 260.0;
pub const CONVERSATION_TOC_RIGHT_INSET: f64 = 12.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationTocEntry {
    pub id: String,
    pub role: String,
    pub no: usize,
    pub title: String,
}

#[derive(Clone, Debug, Default)]
pub struct ConversationTocController {
    pub items: Vec<ConversationTocEntry>,
    pub active_turn_id: Option<String>,
    pub expanded: bool,
    pub expanded_width: f64,
    pub panel_height: f64,
    pub hovered_id: Option<String>,
    pub can_scroll_up: bool,
    pub can_scroll_down: bool,
    pub rail_wave_position: Option<f64>,
    pub directory_entries: HashMap<String, (f64, f64)>,
    pub open_timer_active: bool,
    pub close_timer_active: bool,
    pub alignment_version: u64,
    pub manual_browse: bool,
    pub hover_positioning: bool,
    pub last_rail_pointer: Option<(f64, f64)>,
    pub rail_scroll_top: f64,
    pub list_scroll_top: f64,
}

impl ConversationTocController {
    pub fn new(items: Vec<ConversationTocEntry>) -> Self {
        Self {
            items,
            expanded_width: CONVERSATION_TOC_EXPANDED_WIDTH,
            panel_height: 360.0,
            ..Default::default()
        }
    }

    pub fn toc_item_key(item: &ConversationTocEntry) -> String {
        item.id.clone()
    }

    pub fn clear_preview_on_blur(&mut self, focus_stayed_inside: bool) {
        if focus_stayed_inside {
            return;
        }
        self.close_directory();
    }

    pub fn register_entry(&mut self, id: &str, bounds: Option<(f64, f64)>) {
        match bounds {
            Some(b) => {
                self.directory_entries.insert(id.to_string(), b);
            }
            None => {
                self.directory_entries.remove(id);
            }
        }
    }

    pub fn update_scroll_edges(&mut self, scroll_top: f64, scroll_height: f64, client_height: f64) {
        self.list_scroll_top = scroll_top;
        self.can_scroll_up = scroll_top > 1.0;
        self.can_scroll_down = scroll_height - client_height - scroll_top > 1.0;
    }

    pub fn sync_rail(&mut self, list_top: f64, list_height: f64, scroll_height: f64, rail_client_height: f64) {
        self.update_scroll_edges(self.list_scroll_top, scroll_height, list_height);
        if self.hover_positioning || self.directory_entries.is_empty() {
            return;
        }
        let center = list_top + list_height / 2.0;
        let mut nearest: Option<(&str, f64, f64, f64)> = None;
        for (id, (top, height)) in &self.directory_entries {
            if *height <= 0.0 {
                continue;
            }
            let bottom = top + height;
            let dist = if center < *top {
                top - center
            } else if center > bottom {
                center - bottom
            } else {
                0.0
            };
            if nearest.map(|n| dist < n.1).unwrap_or(true) {
                nearest = Some((id.as_str(), dist, *top, *height));
            }
        }
        let Some((id, _, top, height)) = nearest else {
            return;
        };
        let Some(index) = self.items.iter().position(|it| it.id == id) else {
            return;
        };
        let fraction = ((center - top) / height).clamp(0.0, 1.0);
        self.rail_scroll_top = ((index as f64 + fraction) * CONVERSATION_TOC_RAIL_ROW_HEIGHT - rail_client_height / 2.0 + 8.0).max(0.0);
    }

    pub fn reveal_directory_item(&mut self, id: Option<&str>, version: u64, list_height: f64) -> Option<f64> {
        let target_id = id?;
        if version != self.alignment_version || !self.expanded {
            return None;
        }
        let (top, height) = *self.directory_entries.get(target_id)?;
        let delta = top - (list_height - height) / 2.0;
        self.list_scroll_top = (self.list_scroll_top + delta).max(0.0);
        Some(self.list_scroll_top)
    }

    pub fn begin_directory_browse(&mut self) {
        self.hover_positioning = false;
        self.manual_browse = true;
        self.alignment_version += 1;
    }

    pub fn scroll_from_rail(&mut self, delta_y: f64, delta_mode: u32, list_client_height: f64, ctrl_key: bool) {
        if ctrl_key || delta_y == 0.0 {
            return;
        }
        self.open_directory();
        self.begin_directory_browse();
        let unit = match delta_mode {
            1 => 40.0,
            2 => list_client_height,
            _ => 1.0,
        };
        self.list_scroll_top = (self.list_scroll_top + delta_y * unit).max(0.0);
    }

    pub fn bar_scale(&self, id: &str) -> f64 {
        let Some(index) = self.items.iter().position(|it| it.id == id) else {
            return 1.0;
        };
        let wave = self.rail_wave_position.or_else(|| {
            self.hovered_id
                .as_deref()
                .and_then(|hid| self.items.iter().position(|it| it.id == hid))
                .map(|i| i as f64)
        });
        let Some(pos) = wave else {
            return 1.0;
        };
        let proximity = (1.0 - (index as f64 - pos).abs() / 3.0).max(0.0);
        1.0 + 2.5 * proximity.powf(1.5)
    }

    pub fn cancel_scheduled_open(&mut self) {
        self.open_timer_active = false;
    }

    pub fn cancel_scheduled_close(&mut self) {
        self.close_timer_active = false;
    }

    pub fn schedule_open_directory(&mut self) {
        self.cancel_scheduled_close();
        if self.expanded || self.open_timer_active {
            return;
        }
        self.open_timer_active = true;
    }

    pub fn schedule_close_directory(&mut self, focus_inside_nav: bool) {
        self.cancel_scheduled_open();
        self.cancel_scheduled_close();
        if !self.expanded || focus_inside_nav {
            return;
        }
        self.close_timer_active = true;
    }

    pub fn close_directory(&mut self) {
        self.cancel_scheduled_open();
        self.cancel_scheduled_close();
        self.alignment_version += 1;
        self.expanded = false;
        self.hovered_id = None;
        self.manual_browse = false;
        self.hover_positioning = false;
        self.last_rail_pointer = None;
        self.rail_wave_position = None;
    }

    pub fn open_directory(&mut self) {
        self.cancel_scheduled_open();
        self.cancel_scheduled_close();
        if self.expanded {
            return;
        }
        self.expanded = true;
        self.manual_browse = self.hover_positioning;
        self.alignment_version += 1;
    }

    pub fn highlight_item(&mut self, id: &str, pointer: Option<(f64, f64, f64, f64)>) {
        if let Some((px, py, row_top, row_height)) = pointer {
            if self.last_rail_pointer == Some((px, py)) {
                return;
            }
            self.last_rail_pointer = Some((px, py));
            if let Some(index) = self.items.iter().position(|it| it.id == id) {
                let fraction = if row_height > 0.0 {
                    ((py - row_top) / row_height).clamp(0.0, 1.0) - 0.5
                } else {
                    0.0
                };
                self.rail_wave_position = Some(index as f64 + fraction);
            }
            self.schedule_open_directory();
        } else {
            self.open_directory();
        }
        self.hovered_id = Some(id.to_string());
        self.hover_positioning = true;
        self.manual_browse = true;
        self.alignment_version += 1;
    }

    pub fn leave_rail(&mut self) {
        self.hover_positioning = false;
        self.last_rail_pointer = None;
        self.rail_wave_position = None;
    }

    pub fn leave_nav(&mut self, focus_inside_nav: bool) {
        self.leave_rail();
        if !self.expanded {
            self.cancel_scheduled_open();
            self.hovered_id = None;
            self.manual_browse = false;
            return;
        }
        self.schedule_close_directory(focus_inside_nav);
    }

    pub fn measure(&mut self, nav_left: f64, parent_right: f64, parent_height: f64) {
        let available_width = parent_right - nav_left - 44.0 - CONVERSATION_TOC_RIGHT_INSET;
        self.expanded_width = available_width.clamp(0.0, CONVERSATION_TOC_EXPANDED_WIDTH);
        self.panel_height = (parent_height - 160.0)
            .min(parent_height * 0.7)
            .clamp(80.0, 360.0);
    }
}
