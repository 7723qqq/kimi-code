//! Desktop methods ported from renderer/components/chat/TranscriptSearch.rs
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {
    pub fn find_bar_el(&self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let find_lines_now = self.find_matched_lines();
        let find_total: usize = if self.find_query.is_empty() {
            0
        } else {
            self.lines
                .iter()
                .map(|l| l.text.matches(&self.find_query).count())
                .sum()
        };
        let find_ordinal: usize = match self.find_pos {
            Some(pos) => {
                let before: usize = find_lines_now
                    .iter()
                    .take(pos)
                    .map(|ix| self.lines[*ix].text.matches(&self.find_query).count())
                    .sum();
                before + 1
            }
            None => 1,
        };
        let find_count_label = if self.find_query.is_empty() {
            String::new()
        } else if find_total == 0 {
            "无结果".to_string()
        } else {
            tr_fmt_named(self.locale(), "{find_ordinal}/{find_total} 条结果", &[("find_ordinal", (find_ordinal).to_string()), ("find_total", (find_total).to_string())])
        };
        let find_bar: AnyElement = div()
            .id("find-bar")
            .absolute()
            .top(px(PANEL_HEAD_H + 8.))
            .right(px(14.))
            .w(px(340.))
            .max_w(relative(0.92))
            .rounded(px(12.))
            .bg(th.sidebar_bg)
            .border(px(1.))
            .border_color(th.line)
            .shadow(vec![BoxShadow {
                color: Rgba { r: 21.0 / 255.0, g: 41.0 / 255.0, b: 73.0 / 255.0, a: 0.14 }.into(),
                offset: point(px(0.0), px(12.0)),
                blur_radius: px(28.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(6.))
            .child(
                div()
                    .flex_none()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child("⌕"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(7.))
                    .bg(th.bg)
                    .border(px(1.))
                    .border_color(th.line)
                    .child(
                        Textarea::new(&self.find_input)
                            .appearance(false)
                            .bordered(false)
                            .w_full(),
                    ),
            )
            .when(!find_count_label.is_empty(), |bar| {
                bar.child(
                    div()
                        .flex_none()
                        .font_family(code_font_name())
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(find_count_label.clone()),
                )
                .child(div().w(px(1.)).h(px(16.)).flex_none().bg(th.line))
            })
            .child(
                div()
                    .id("find-prev")
                    .w(px(26.))
                    .h(px(26.))
                    .rounded(px(7.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover).text_color(th.text))
                    .cursor_pointer()
                    .child("↑")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.find_advance(false, cx);
                        }),
                    ),
            )
            .child(
                div()
                    .id("find-next")
                    .w(px(26.))
                    .h(px(26.))
                    .rounded(px(7.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover).text_color(th.text))
                    .cursor_pointer()
                    .child("↓")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.find_advance(true, cx);
                        }),
                    ),
            )
            .child(
                div()
                    .id("find-close")
                    .w(px(26.))
                    .h(px(26.))
                    .rounded(px(7.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover).text_color(th.text))
                    .cursor_pointer()
                    .child("×")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.find_open = false;
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element();
        find_bar
    }
}

pub const TRANSCRIPT_SEARCH_DEBOUNCE_MS: u64 = 800;
pub const TRANSCRIPT_MUTATION_DEBOUNCE_MS: u64 = 400;
pub const TRANSCRIPT_STREAM_REFRESH_MAX_WAIT_MS: u64 = 1500;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptSearchRange {
    pub node_id: String,
    pub start_offset: usize,
    pub end_offset: usize,
    pub top: f64,
    pub left: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptSearchRingRect {
    pub top: String,
    pub left: String,
    pub width: String,
    pub height: String,
}

pub trait TranscriptSearchHost {
    fn collect_match_ranges(&self, _query: &str) -> (Vec<TranscriptSearchRange>, bool) {
        (Vec::new(), false)
    }
    fn clear_highlights(&mut self) {}
    fn set_highlights(&mut self, _ranges: &[TranscriptSearchRange], _current: usize) {}
    fn reveal_range(&mut self, _range: &TranscriptSearchRange) {}
    fn emit_close(&mut self) {}
    fn track_search(&mut self, _bucket: &str) {}
    fn focus_and_select_input(&mut self) {}
    fn now_ms(&self) -> u64 {
        0
    }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopTranscriptSearchHost {
    pub highlights: Vec<TranscriptSearchRange>,
    pub current: usize,
    pub revealed: Option<TranscriptSearchRange>,
    pub closed: bool,
    pub input_focused: bool,
}

impl TranscriptSearchHost for DesktopTranscriptSearchHost {
    fn clear_highlights(&mut self) {
        self.highlights.clear();
        self.current = 0;
    }
    fn set_highlights(&mut self, ranges: &[TranscriptSearchRange], current: usize) {
        self.highlights = ranges.to_vec();
        self.current = current;
    }
    fn reveal_range(&mut self, range: &TranscriptSearchRange) {
        self.revealed = Some(range.clone());
    }
    fn emit_close(&mut self) {
        self.closed = true;
    }
    fn track_search(&mut self, bucket: &str) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(
            "transcript_search",
            json!({ "bucket": bucket }),
        );
    }
    fn focus_and_select_input(&mut self) {
        self.input_focused = true;
    }
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

#[derive(Clone, Debug, Default)]
pub struct TranscriptSearchController {
    pub query: String,
    pub searching: bool,
    pub matches: Vec<TranscriptSearchRange>,
    pub current: usize,
    pub truncated: bool,
    pub ring_rects: Vec<TranscriptSearchRingRect>,
    pub search_timer_active: bool,
    pub mutation_timer_active: bool,
    pub scroll_ring_timer_active: bool,
    pub last_auto_refresh_at: u64,
    pub pane_bound: bool,
}

impl TranscriptSearchController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update_rings(&mut self, pane_top: f64, pane_left: f64, scroll_top: f64, scroll_left: f64) {
        let Some(range) = self.matches.get(self.current) else {
            self.ring_rects.clear();
            return;
        };
        self.ring_rects = vec![TranscriptSearchRingRect {
            top: format!("{}px", range.top - pane_top + scroll_top),
            left: format!("{}px", range.left - pane_left + scroll_left),
            width: format!("{}px", range.width),
            height: format!("{}px", range.height),
        }];
    }

    pub fn is_ignorable_mutation(mutation_type: &str, target_is_pane: bool, target_is_overlay: bool) -> bool {
        if mutation_type == "attributes" && target_is_pane {
            return true;
        }
        Self::is_ring_overlay_mutation(target_is_overlay)
    }

    pub fn is_ring_overlay_mutation(target_is_overlay: bool) -> bool {
        target_is_overlay
    }

    pub fn on_pane_scroll(&mut self) {
        if self.ring_rects.is_empty() {
            return;
        }
        self.scroll_ring_timer_active = true;
    }

    pub fn transcript_root(has_pane: bool) -> Option<&'static str> {
        if has_pane { Some(".chat") } else { None }
    }

    pub fn on_query_input(&mut self, host: &mut dyn TranscriptSearchHost) {
        self.search_timer_active = false;
        if self.query.trim().is_empty() {
            self.searching = false;
            self.run_search(host, Some("first"), 0.0);
            return;
        }
        self.searching = true;
        self.search_timer_active = true;
    }

    pub fn result_count_bucket(count: usize) -> &'static str {
        if count == 0 {
            "0"
        } else if count <= 10 {
            "1-10"
        } else if count <= 50 {
            "11-50"
        } else {
            "50+"
        }
    }

    pub fn first_match_in_view(ranges: &[TranscriptSearchRange], pane_top: f64) -> usize {
        ranges
            .iter()
            .position(|r| r.top + r.height >= pane_top)
            .unwrap_or(0)
    }

    pub fn run_search(&mut self, host: &mut dyn TranscriptSearchHost, reveal: Option<&str>, pane_top: f64) {
        self.search_timer_active = false;
        self.searching = false;
        let q = self.query.trim().to_string();
        if q.is_empty() {
            self.matches.clear();
            self.truncated = false;
            self.current = 0;
            host.clear_highlights();
            self.ring_rects.clear();
            return;
        }
        let anchor = self.matches.get(self.current).map(|r| (r.node_id.clone(), r.start_offset));
        let (found, truncated) = host.collect_match_ranges(&q);
        self.truncated = truncated;
        if reveal.is_some() {
            host.track_search(Self::result_count_bucket(found.len()));
        }
        self.matches = found;
        if self.matches.is_empty() {
            self.current = 0;
            host.set_highlights(&[], 0);
            self.ring_rects.clear();
            return;
        }
        if let Some(dir) = reveal {
            let first = Self::first_match_in_view(&self.matches, pane_top);
            self.current = if dir == "backward" {
                (first + self.matches.len() - 1) % self.matches.len()
            } else {
                first
            };
            self.reveal_match(host);
            return;
        }
        let kept = anchor.and_then(|(nid, off)| {
            self.matches
                .iter()
                .position(|r| r.node_id == nid && r.start_offset == off)
        });
        self.current = kept.unwrap_or_else(|| Self::first_match_in_view(&self.matches, pane_top));
        host.set_highlights(&self.matches, self.current);
    }

    pub fn reveal_match(&mut self, host: &mut dyn TranscriptSearchHost) {
        host.set_highlights(&self.matches, self.current);
        if let Some(range) = self.matches.get(self.current) {
            host.reveal_range(range);
        }
    }

    pub fn step(&mut self, host: &mut dyn TranscriptSearchHost, delta: isize) {
        let total = self.matches.len();
        if total == 0 {
            return;
        }
        let next = ((self.current as isize + delta).rem_euclid(total as isize)) as usize;
        self.current = next;
        self.reveal_match(host);
    }

    pub fn on_input_keydown(&mut self, host: &mut dyn TranscriptSearchHost, key: &str, shift: bool, is_ime: bool, pane_top: f64) -> bool {
        if key != "Enter" || is_ime {
            return false;
        }
        if self.search_timer_active {
            self.run_search(host, Some(if shift { "backward" } else { "first" }), pane_top);
        } else {
            self.step(host, if shift { -1 } else { 1 });
        }
        true
    }

    pub fn on_container_keydown(&self, host: &mut dyn TranscriptSearchHost, key: &str, is_ime: bool) -> bool {
        if key != "Escape" || is_ime {
            return false;
        }
        host.emit_close();
        true
    }

    pub fn focus_input(&self, host: &mut dyn TranscriptSearchHost) {
        host.focus_and_select_input();
    }

    pub fn unbind_pane(&mut self) {
        self.pane_bound = false;
    }

    pub fn bind_pane(&mut self, has_pane: bool) {
        self.unbind_pane();
        self.pane_bound = has_pane;
    }
}
