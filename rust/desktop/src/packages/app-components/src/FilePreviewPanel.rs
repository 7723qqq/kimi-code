//! Desktop methods ported from FilePreviewPanel.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use gpui_kit as gpui;

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreviewMatch {
    line: usize,
    bytes: std::ops::Range<usize>,
}

fn preview_source(kind: Option<&PreviewKind>) -> Option<&str> {
    match kind {
        Some(PreviewKind::Text(text))
        | Some(PreviewKind::Markdown(text))
        | Some(PreviewKind::Json(text))
        | Some(PreviewKind::Csv(text))
        | Some(PreviewKind::Html(text)) => Some(text),
        _ => None,
    }
}

fn preview_source_lines(source: &str) -> Vec<&str> {
    source.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).collect()
}

fn preview_matches(lines: &[&str], query: &str) -> Vec<PreviewMatch> {
    if query.is_empty() {
        return Vec::new();
    }
    let query: String = query.chars().flat_map(char::to_lowercase).collect();
    let mut matches = Vec::new();
    for (line, text) in lines.iter().enumerate() {
        let mut folded = String::new();
        let mut boundaries = Vec::new();
        for (start, ch) in text.char_indices() {
            for lowered in ch.to_lowercase() {
                boundaries.push((folded.len(), start, start + ch.len_utf8()));
                folded.push(lowered);
            }
        }
        let mut previous_end = 0;
        for (start, value) in folded.match_indices(&query) {
            let first = boundaries.partition_point(|(offset, _, _)| *offset <= start) - 1;
            let last = boundaries.partition_point(|(offset, _, _)| *offset < start + value.len()) - 1;
            let bytes = boundaries[first].1..boundaries[last].2;
            if bytes.start < previous_end {
                continue;
            }
            previous_end = bytes.end;
            matches.push(PreviewMatch { line, bytes });
        }
    }
    matches
}

fn preview_advance_cursor(cursor: usize, total: usize, forward: bool) -> Option<usize> {
    if total == 0 {
        return None;
    }
    let index = cursor % total;
    let next = if forward {
        if index + 1 == total { 0 } else { index + 1 }
    } else if index == 0 {
        total - 1
    } else {
        index - 1
    };
    Some((cursor - index).checked_add(total)
        .and_then(|cycle| cycle.checked_add(next)).unwrap_or(next))
}

fn preview_line_target(input: &str, total: usize) -> Option<usize> {
    let input = input.trim();
    if input.is_empty() || total == 0 || !input.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let line = input.bytes().fold(0usize, |line, byte| {
        line.saturating_mul(10).saturating_add((byte - b'0') as usize)
    });
    Some(line.clamp(1, total) - 1)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreviewNavigation {
    source: SharedString,
    query: String,
    match_index: usize,
    match_target: Option<PreviewMatch>,
    line_target: Option<usize>,
    wrap: bool,
}

impl PreviewNavigation {
    fn target_after(&self, previous: Option<&Self>) -> Option<PreviewMatch> {
        let line_changed = previous.is_some_and(|previous| previous.line_target != self.line_target);
        let search_changed = previous.is_none_or(|previous| {
            previous.source != self.source
                || previous.query != self.query
                || previous.match_index != self.match_index
                || previous.wrap != self.wrap
        });
        if line_changed {
            self.line_target.map(|line| PreviewMatch { line, bytes: 0..0 })
                .or_else(|| self.match_target.clone())
        } else if search_changed {
            self.match_target.clone()
                .or_else(|| self.line_target.map(|line| PreviewMatch { line, bytes: 0..0 }))
        } else {
            None
        }
    }
}

fn preview_reveal_offset(
    current: f32,
    maximum: f32,
    viewport: std::ops::Range<f32>,
    target: std::ops::Range<f32>,
    center: bool,
) -> f32 {
    let adjustment = if center {
        (viewport.start + viewport.end - target.start - target.end) / 2.
    } else if target.start < viewport.start || target.end - target.start > viewport.end - viewport.start {
        viewport.start - target.start
    } else if target.end > viewport.end {
        viewport.end - target.end
    } else {
        0.
    };
    (current + adjustment).clamp(-maximum.max(0.), 0.)
}

#[derive(IntoElement)]
struct PreviewNavigationBody {
    body: Stateful<Div>,
    scroll: ScrollHandle,
    state_key: SharedString,
    navigation: PreviewNavigation,
    match_layout: Option<TextLayout>,
    line_layout: Option<TextLayout>,
}

impl RenderOnce for PreviewNavigationBody {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let previous = window.use_keyed_state(
            SharedString::from(format!("file-preview-navigation:{}", self.state_key)),
            cx,
            |_, _| None::<PreviewNavigation>,
        );
        let target = previous.update(cx, |previous, _| {
            let target = self.navigation.target_after(previous.as_ref());
            *previous = Some(self.navigation);
            target
        });
        let mut body = self.body;
        if let Some(target) = target {
            self.scroll.scroll_to_item(target.line);
            let layout = if target.bytes.is_empty() { self.line_layout } else { self.match_layout };
            if let Some(layout) = layout {
                let scroll = self.scroll;
                body = body.child(
                    canvas(
                        move |_, window, _| {
                            if let Some(position) = layout.position_for_index(target.bytes.start) {
                                let end = layout.position_for_index(target.bytes.end).unwrap_or(position);
                                let right = if end.y == position.y { end.x } else { position.x + px(1.) };
                                let viewport = scroll.bounds();
                                let offset = scroll.offset();
                                let maximum = scroll.max_offset();
                                let next = point(
                                    px(preview_reveal_offset(
                                        f32::from(offset.x), f32::from(maximum.x),
                                        f32::from(viewport.left())..f32::from(viewport.right()),
                                        f32::from(position.x)..f32::from(right), false,
                                    )),
                                    px(preview_reveal_offset(
                                        f32::from(offset.y), f32::from(maximum.y),
                                        f32::from(viewport.top())..f32::from(viewport.bottom()),
                                        f32::from(position.y)..f32::from(position.y + layout.line_height()), true,
                                    )),
                                );
                                if next != offset {
                                    scroll.set_offset(next);
                                    window.refresh();
                                }
                            }
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_0(),
                );
            }
        }
        body
    }
}

fn preview_image(path: PathBuf, fit: bool) -> Img {
    let image = img(path).rounded(px(8.)).flex_none();
    if fit {
        image.max_w_full().max_h_full().object_fit(ObjectFit::Contain)
    } else {
        image
    }
}

impl Desktop {
    fn preview_advance_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(source) = preview_source(self.preview_kind.as_ref()) else { return };
        let lines = preview_source_lines(source);
        let matches = preview_matches(&lines, self.preview_search_in.read(cx).value().as_ref());
        if let Some(cursor) = preview_advance_cursor(self.preview_match_ix, matches.len(), forward) {
            self.preview_match_ix = cursor;
            self.preview_scroll.scroll_to_item(matches[cursor % matches.len()].line);
            cx.notify();
        }
    }

    fn preview_jump_to_line(&mut self, cx: &mut Context<Self>) {
        let Some(source) = preview_source(self.preview_kind.as_ref()) else { return };
        let total = preview_source_lines(source).len();
        if let Some(line) = preview_line_target(self.preview_goline_in.read(cx).value().as_ref(), total) {
            self.preview_scroll.scroll_to_top_of_item(line);
            cx.notify();
        }
    }

    pub fn panel_file_page(&mut self, th: Theme, base: &TextStyle, cx: &mut Context<Self>) -> AnyElement {
        let Some(path) = self.preview_path.clone() else {
            return div()
                .px(px(16.))
                .py(px(16.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.no_file")),
                )
                .into_any_element();
        };
        let path_str = path.to_string_lossy().to_string();
        let sid = self.selected.clone().unwrap_or_default();
        let mut header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .px(px(12.))
            .py(px(8.))
            .bg(th.sidebar_bg)
            .border_b(px(1.))
            .border_color(th.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(code_font_name())
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.text)
                    .child(path_str.clone()),
            );
        let copy_payload = preview_source(self.preview_kind.as_ref()).map(str::to_string);
        let is_text_kind = copy_payload.is_some();
        let is_image_kind = matches!(&self.preview_kind, Some(PreviewKind::Image(_)) | Some(PreviewKind::ImageFile(_)));
        let source_lines = copy_payload.as_deref().map(preview_source_lines).unwrap_or_default();
        let line_count = source_lines.len();
        let search_query = self.preview_search_in.read(cx).value().to_string();
        let matches = preview_matches(&source_lines, &search_query);
        let active_match_ix = self.preview_match_ix.checked_rem(matches.len()).unwrap_or(0);
        let active_match = matches.get(active_match_ix);
        let go_line_target = preview_line_target(
            self.preview_goline_in.read(cx).value().as_ref(),
            line_count,
        );
        let source_mode = !search_query.is_empty() || go_line_target.is_some()
            || matches!(&self.preview_kind, Some(PreviewKind::Text(_) | PreviewKind::Json(_) | PreviewKind::Html(_)));
        if is_text_kind {
            let wrap_on = self.preview_wrap;
            header = header.when(source_mode, |header| header.child(
                div()
                    .id("file-wrap-toggle")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(7.))
                    .bg(if wrap_on { th.accent_soft } else { th.bg })
                    .border(px(1.))
                    .border_color(if wrap_on { th.accent } else { th.line })
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(if wrap_on { th.accent } else { th.text })
                    .child(t(self.locale(), if wrap_on { "conversation.unwrapCode" } else { "conversation.wrapCode" }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.preview_wrap = !this.preview_wrap;
                            cx.notify();
                        }),
                    ),
            ));
            if let Some(copy_text) = copy_payload.clone() {
                header = header.child(
                    div()
                        .id("file-copy-content")
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(7.))
                        .bg(th.bg)
                        .border(px(1.))
                        .border_color(th.line)
                        .hover(|d| d.bg(th.hover))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(t(self.locale(), "filePreview.copy"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                                this.status = t(this.locale(), "filePreview.copied").into();
                                cx.notify();
                            }),
                        ),
                );
            }
            header = header.child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(th.faint)
                    .child(format!("{line_count}L")),
            );
        }
        if is_image_kind {
            if let Some(PreviewKind::Image(bytes)) = &self.preview_kind {
                header = header.child(
                    div().flex_none().text_size(px(11.)).text_color(th.muted)
                        .child(crate::packages::app_components::src::FilePreview::format_size(*bytes as f64)),
                );
            }
            let fit_on = self.preview_image_fit;
            header = header.child(
                div()
                    .id("file-image-fit-toggle")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(7.))
                    .bg(if fit_on { th.accent_soft } else { th.bg })
                    .border(px(1.))
                    .border_color(if fit_on { th.accent } else { th.line })
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(if fit_on { th.accent } else { th.text })
                    .child(t(self.locale(), if fit_on { "filePreview.fit" } else { "filePreview.actual" }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.preview_image_fit = !this.preview_image_fit;
                            cx.notify();
                        }),
                    ),
            );
        }
        let host_actions = !sid.is_empty()
            && self.sessions.iter().find(|session| session.id == sid)
                .is_some_and(|session| session.host_id.is_empty());
        if host_actions {
            let open_path = path_str.clone();
            let open_sid = sid.clone();
            header = header.child(
                div()
                    .id("file-open-external")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(7.))
                    .bg(th.bg)
                    .border(px(1.))
                    .border_color(th.line)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(t(self.locale(), "filePreview.openInEditor"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let _ = this.cmd_tx.send(UiCmd::FsOpen(open_sid.clone(), open_path.clone()));
                            cx.notify();
                        }),
                    ),
            );
            let reveal_path = path_str.clone();
            let reveal_sid = sid.clone();
            header = header.child(
                div()
                    .id("file-reveal")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(7.))
                    .bg(th.bg)
                    .border(px(1.))
                    .border_color(th.line)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(t(self.locale(), "filePreview.reveal"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let _ = this.cmd_tx.send(UiCmd::FsReveal(reveal_sid.clone(), reveal_path.clone()));
                            cx.notify();
                        }),
                    ),
            );
        }
        if self.panel_page == PanelPage::Files {
            let expanded_path = path.clone();
            header = header.child(
                div().id("file-fullscreen-btn").role(Role::Button)
                    .px(px(8.)).py(px(3.)).rounded(px(7.)).cursor_pointer()
                    .text_size(px(12.)).text_color(th.text).hover(|d| d.bg(th.hover))
                    .child(t(self.locale(), "panel.expand"))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        this.open_panel_file(expanded_path.clone(), cx);
                    })),
            );
        }
        let quote_path = path_str.replace('\\', "/");
        header = header.child(
            div().id("file-quote-btn").role(Role::Button)
                .px(px(8.)).py(px(3.)).rounded(px(7.)).cursor_pointer()
                .text_size(px(12.)).text_color(th.text).hover(|d| d.bg(th.hover))
                .child(t(self.locale(), "selection.quoteLabel"))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    let current = this.input.read(cx).value().to_string();
                    let separator = if current.is_empty() || current.ends_with(char::is_whitespace) { "" } else { " " };
                    this.input_refill_pending = Some(format!("{current}{separator}{} ", serialize_path_mention(&quote_path, false)));
                    cx.notify();
                })),
        );
        let mut search_bar_el: Option<AnyElement> = None;
        if is_text_kind {
            let total_matches = matches.len();
            let cur_match = if total_matches == 0 { 0 } else { active_match_ix + 1 };
            search_bar_el = Some(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(12.))
                    .py(px(6.))
                    .bg(th.bg)
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(svg().path("kimi/search.svg").size(px(13.)).text_color(th.muted))
                    .child(
                        div()
                            .id("file-search-input")
                            .flex_1()
                            .min_w_0()
                            .h(px(26.))
                            .px(px(6.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(th.line)
                            .bg(th.sidebar_bg)
                            .flex()
                            .items_center()
                            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key.eq_ignore_ascii_case("enter") {
                                    cx.stop_propagation();
                                    window.prevent_default();
                                    this.preview_advance_match(!event.keystroke.modifiers.shift, cx);
                                } else if event.keystroke.key.eq_ignore_ascii_case("escape") {
                                    cx.stop_propagation();
                                    this.preview_search_in.update(cx, |input, cx| input.set_value("", window, cx));
                                    cx.notify();
                                }
                            }))
                            .child(
                                Textarea::new(&self.preview_search_in)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            ),
                    )
                    .when(!search_query.is_empty(), |d| {
                        d.child(
                            div()
                                .id("file-search-status")
                                .role(Role::Status)
                                .text_size(px(11.))
                                .text_color(if total_matches == 0 { th.danger } else { th.muted })
                                .child(format!("{cur_match}/{total_matches}")),
                        )
                        .child(
                            div()
                                .id("file-search-prev")
                                .role(Role::Button)
                                .aria_label(t(self.locale(), "browser.find.previous"))
                                .when(total_matches == 0, |d| d.opacity(0.45))
                                .px(px(5.))
                                .py(px(2.))
                                .rounded(px(5.))
                                .border_1()
                                .border_color(th.line)
                                .cursor_pointer()
                                .hover(|d| d.bg(th.hover))
                                .child(svg().path("kimi/chevron-up.svg").size(px(12.)).text_color(th.muted))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _w, cx| this.preview_advance_match(false, cx)),
                                ),
                        )
                        .child(
                            div()
                                .id("file-search-next")
                                .role(Role::Button)
                                .aria_label(t(self.locale(), "browser.find.next"))
                                .when(total_matches == 0, |d| d.opacity(0.45))
                                .px(px(5.))
                                .py(px(2.))
                                .rounded(px(5.))
                                .border_1()
                                .border_color(th.line)
                                .cursor_pointer()
                                .hover(|d| d.bg(th.hover))
                                .child(svg().path("kimi/chevron-down.svg").size(px(12.)).text_color(th.muted))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _w, cx| this.preview_advance_match(true, cx)),
                                ),
                        )
                    })
                    .child(
                        div()
                            .id("file-goline-input")
                            .w(px(64.))
                            .h(px(26.))
                            .px(px(6.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(th.line)
                            .bg(th.sidebar_bg)
                            .flex()
                            .items_center()
                            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key.eq_ignore_ascii_case("enter") {
                                    cx.stop_propagation();
                                    window.prevent_default();
                                    this.preview_jump_to_line(cx);
                                } else if event.keystroke.key.eq_ignore_ascii_case("escape") {
                                    cx.stop_propagation();
                                    this.preview_goline_in.update(cx, |input, cx| input.set_value("", window, cx));
                                    cx.notify();
                                }
                            }))
                            .child(
                                Textarea::new(&self.preview_goline_in)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            ),
                    )
                    .when_some(go_line_target, |d, line| {
                        d.child(
                            div()
                                .id("file-goline-jump")
                                .role(Role::Button)
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(5.))
                                .border_1()
                                .border_color(th.accent)
                                .bg(th.accent_soft)
                                .cursor_pointer()
                                .text_size(px(11.))
                                .text_color(th.accent)
                                .child(format!("L{}", line + 1))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _w, cx| this.preview_jump_to_line(cx)),
                                ),
                        )
                    })
                    .into_any_element(),
            );
        }
        let truncation_notice = self.preview_truncated.map(|(shown, total)| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .px(px(12.))
                .py(px(6.))
                .bg(th.bg)
                .text_size(px(11.))
                .text_color(th.muted)
                .child(t(self.locale(), "filePreview.preview"))
                .child(tr_fmt_named(self.locale(), t(self.locale(), "panel.inspector.count"), &[
                    ("shown", crate::packages::app_components::src::FilePreview::format_size(shown as f64)),
                    ("total", crate::packages::app_components::src::FilePreview::format_size(total as f64)),
                ]))
        });
        let mut body_col = div()
            .id("file-preview-scroll")
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .overflow_x_scroll()
            .track_scroll(&self.preview_scroll)
            .flex()
            .flex_col()
            .gap(px(if source_mode { 0. } else { 8. }))
            .when((source_mode && !self.preview_wrap) || is_image_kind, |d| d.items_start())
            .when(is_image_kind && self.preview_image_fit, |d| d.items_center().justify_center())
            .bg(th.sidebar_bg)
            .px(px(14.))
            .py(px(12.));
        let mut match_layout = None;
        let mut line_layout = None;
        match &self.preview_kind {
            Some(PreviewKind::Markdown(text)) if !source_mode => {
                for block in markdown_blocks(text, th, base) {
                    body_col = body_col.child(block);
                }
            }
            Some(PreviewKind::Csv(text)) if !source_mode => {
                use crate::packages::app_components::src::FilePreview::{parse_csv_document, CSV_MAX_ROWS};
                let parsed = parse_csv_document(text, CSV_MAX_ROWS);
                if parsed.truncated {
                    body_col = body_col.child(
                        div().flex_none().text_size(px(11.)).text_color(th.muted)
                            .child(tr_fmt_named(self.locale(), t(self.locale(), "filePreview.csvTruncatedNotice"), &[
                                ("shown", parsed.rows.len().to_string()),
                                ("total", parsed.total_rows.to_string()),
                            ])),
                    );
                }
                for (index, row) in parsed.rows.into_iter().enumerate() {
                    let mut row_el = div()
                        .flex_none()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .text_size(px(12.))
                        .font_family(code_font_name())
                        .when(index == 0, |d| d.font_weight(FontWeight::BOLD));
                    for cell in row {
                        row_el = row_el.child(
                            div().flex_1().min_w_0().text_color(th.text).child(cell),
                        );
                    }
                    body_col = body_col.child(row_el);
                }
            }
            Some(PreviewKind::Text(_) | PreviewKind::Json(_) | PreviewKind::Html(_)
                | PreviewKind::Markdown(_) | PreviewKind::Csv(_)) => {
                for (line_index, line) in source_lines.iter().enumerate() {
                    let first = matches.partition_point(|hit| hit.line < line_index);
                    let last = matches.partition_point(|hit| hit.line <= line_index);
                    let highlights = matches[first..last].iter().enumerate().map(|(offset, hit)| {
                        let current = first + offset == active_match_ix;
                        (hit.bytes.clone(), HighlightStyle {
                            background_color: Some(if current { th.accent } else { th.warning_soft }),
                            color: Some(if current { th.bg } else { th.text }),
                            ..Default::default()
                        })
                    });
                    let text = StyledText::new((*line).to_string()).with_highlights(highlights);
                    if active_match.is_some_and(|hit| hit.line == line_index) {
                        match_layout = Some(text.layout().clone());
                    }
                    if go_line_target == Some(line_index) && !line.is_empty() {
                        line_layout = Some(text.layout().clone());
                    }
                    let content = div()
                        .min_h(px(18.))
                        .text_color(th.text)
                        .when(self.preview_wrap, |d| d.flex_1().min_w_0())
                        .when(!self.preview_wrap, |d| d.flex_none().whitespace_nowrap())
                        .child(text);
                    body_col = body_col.child(
                        div()
                            .id(("file-source-line", line_index))
                            .flex_none()
                            .min_h(px(18.))
                            .flex()
                            .flex_row()
                            .items_start()
                            .gap(px(12.))
                            .min_w_full()
                            .when(self.preview_wrap, |d| d.w_full())
                            .when(go_line_target == Some(line_index)
                                || active_match.is_some_and(|hit| hit.line == line_index),
                                |d| d.bg(th.selected_soft))
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .font_family(code_font_name())
                            .child(
                                div()
                                    .w(px(48.))
                                    .flex_none()
                                    .flex()
                                    .justify_end()
                                    .pr(px(4.))
                                    .text_color(th.muted)
                                    .child((line_index + 1).to_string()),
                            )
                            .child(content),
                    );
                }
            }
            Some(PreviewKind::Binary) => {
                body_col = body_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.binary")),
                );
            }
            Some(PreviewKind::Image(_)) => {
                body_col = body_col.child(preview_image(path.clone(), self.preview_image_fit));
            }
            Some(PreviewKind::Pdf) => {
                body_col = body_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.pdf")),
                );
            }
            Some(PreviewKind::ImageFile(cache_path)) => {
                body_col = body_col.child(preview_image(cache_path.clone(), self.preview_image_fit));
            }
            Some(PreviewKind::Error(e)) => {
                body_col = body_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.danger)
                        .child(e.clone()),
                );
            }
            None => {
                body_col = body_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.loading")),
                );
            }
        }
        let body = PreviewNavigationBody {
            body: body_col,
            scroll: self.preview_scroll.clone(),
            state_key: self.panel_keyed_ns(&path_str).into(),
            navigation: PreviewNavigation {
                source: copy_payload.unwrap_or_default().into(),
                query: search_query,
                match_index: self.preview_match_ix,
                match_target: active_match.cloned(),
                line_target: go_line_target,
                wrap: self.preview_wrap,
            },
            match_layout,
            line_layout,
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header.flex_none())
            .when_some(search_bar_el, |d, bar| d.child(bar))
            .when_some(truncation_notice, |d, notice| d.child(notice))
            .child(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn navigation() -> PreviewNavigation {
        PreviewNavigation {
            source: "first\nneedle needle\nlast".into(),
            query: "needle".into(),
            match_index: 0,
            match_target: Some(PreviewMatch { line: 1, bytes: 0..6 }),
            line_target: None,
            wrap: false,
        }
    }

    #[core::prelude::v1::test]
    fn preserves_empty_crlf_and_trailing_source_lines() {
        assert_eq!(preview_source_lines(""), vec![""]);
        assert_eq!(preview_source_lines("a\r\n\r\nb\n"), vec!["a", "", "b", ""]);
        assert_eq!(preview_source_lines("\n\n").len(), 3);
    }

    #[core::prelude::v1::test]
    fn searches_all_loaded_lines_in_each_text_preview_kind() {
        let source = format!("{}needle needle\n", "plain\n".repeat(2400));
        for kind in [
            PreviewKind::Text(source.clone()),
            PreviewKind::Markdown(source.clone()),
            PreviewKind::Json(source.clone()),
            PreviewKind::Html(source.clone()),
            PreviewKind::Csv(source.clone()),
        ] {
            let lines = preview_source_lines(preview_source(Some(&kind)).unwrap());
            assert_eq!(lines.len(), 2402);
            assert_eq!(preview_matches(&lines, "needle"), vec![
                PreviewMatch { line: 2400, bytes: 0..6 },
                PreviewMatch { line: 2400, bytes: 7..13 },
            ]);
            assert_eq!(preview_line_target("99999", lines.len()), Some(2401));
        }
        assert_eq!(preview_source(Some(&PreviewKind::Binary)), None);
        assert_eq!(preview_source(Some(&PreviewKind::Image(1024))), None);
        assert_eq!(preview_source(None), None);
    }

    #[core::prelude::v1::test]
    fn counts_occurrences_and_preserves_literal_query_whitespace() {
        let lines = preview_source_lines("Echo echo ECHO\n echo\n");
        assert_eq!(preview_matches(&lines, "echo"), vec![
            PreviewMatch { line: 0, bytes: 0..4 },
            PreviewMatch { line: 0, bytes: 5..9 },
            PreviewMatch { line: 0, bytes: 10..14 },
            PreviewMatch { line: 1, bytes: 1..5 },
        ]);
        assert_eq!(preview_matches(&lines, " echo").len(), 3);
        assert_eq!(preview_matches(&preview_source_lines("a.* a.*"), ".*").len(), 2);
        assert_eq!(preview_matches(&preview_source_lines("aaa"), "aa")[0].bytes, 0..2);
        assert!(preview_matches(&lines, "").is_empty());
        assert!(preview_matches(&lines, "missing").is_empty());
    }

    #[core::prelude::v1::test]
    fn maps_unicode_lowercase_matches_back_to_original_byte_boundaries() {
        let lines = preview_source_lines("éÉ İi🦀\n中文中文\nΟΣ");
        assert_eq!(preview_matches(&lines, "é"), vec![
            PreviewMatch { line: 0, bytes: 0..2 },
            PreviewMatch { line: 0, bytes: 2..4 },
        ]);
        assert_eq!(preview_matches(&lines, "i"), vec![
            PreviewMatch { line: 0, bytes: 5..7 },
            PreviewMatch { line: 0, bytes: 7..8 },
        ]);
        assert_eq!(preview_matches(&lines, "i\u{307}"), vec![PreviewMatch { line: 0, bytes: 5..7 }]);
        assert_eq!(preview_matches(&lines, "🦀"), vec![PreviewMatch { line: 0, bytes: 8..12 }]);
        assert_eq!(preview_matches(&lines, "中文"), vec![
            PreviewMatch { line: 1, bytes: 0..6 },
            PreviewMatch { line: 1, bytes: 6..12 },
        ]);
        assert_eq!(preview_matches(&lines, "ΟΣ"), vec![PreviewMatch { line: 2, bytes: 0..4 }]);
        for hit in preview_matches(&lines, "i") {
            assert!(lines[hit.line].is_char_boundary(hit.bytes.start));
            assert!(lines[hit.line].is_char_boundary(hit.bytes.end));
        }
    }

    #[core::prelude::v1::test]
    fn wraps_navigation_and_keeps_repeated_single_match_requests_observable() {
        assert_eq!(preview_advance_cursor(0, 0, true), None);
        assert_eq!(preview_advance_cursor(2, 3, true).unwrap() % 3, 0);
        assert_eq!(preview_advance_cursor(0, 3, false).unwrap() % 3, 2);
        assert_eq!(preview_advance_cursor(2, 3, false).unwrap() % 3, 1);
        let first = preview_advance_cursor(0, 1, true).unwrap();
        let second = preview_advance_cursor(first, 1, true).unwrap();
        assert_ne!(first, second);
        assert_eq!((first % 1, second % 1), (0, 0));
        assert_eq!(preview_advance_cursor(usize::MAX, 1, true), Some(0));
        assert!(preview_advance_cursor(usize::MAX, 3, false).is_some());
    }

    #[core::prelude::v1::test]
    fn validates_and_clamps_line_numbers_without_integer_overflow() {
        assert_eq!(preview_line_target(" 0002 ", 4), Some(1));
        assert_eq!(preview_line_target("0", 4), Some(0));
        assert_eq!(preview_line_target("1", 4), Some(0));
        assert_eq!(preview_line_target("4", 4), Some(3));
        assert_eq!(preview_line_target(&"9".repeat(100), 4), Some(3));
        assert_eq!(preview_line_target("1", 0), None);
        for input in ["", " ", "-1", "+1", "1.5", "1e2", "line", "一"] {
            assert_eq!(preview_line_target(input, 4), None, "{input}");
        }
    }

    #[core::prelude::v1::test]
    fn navigation_scrolls_on_target_changes_and_allows_manual_scrolling_between_them() {
        let initial = navigation();
        assert_eq!(initial.target_after(None), initial.match_target);
        assert_eq!(initial.target_after(Some(&initial)), None);
        let mut next = initial.clone();
        next.match_index = 4;
        next.match_target = Some(PreviewMatch { line: 1, bytes: 7..13 });
        assert_eq!(next.target_after(Some(&initial)), next.match_target);
        next = initial.clone();
        next.match_index = 1;
        assert_eq!(next.target_after(Some(&initial)), next.match_target);
        next = initial.clone();
        next.line_target = Some(2);
        assert_eq!(next.target_after(Some(&initial)), Some(PreviewMatch { line: 2, bytes: 0..0 }));
        assert_eq!(initial.target_after(Some(&next)), initial.match_target);
        next = initial.clone();
        next.wrap = true;
        assert_eq!(next.target_after(Some(&initial)), next.match_target);
        next = initial.clone();
        next.source = "replacement\nneedle".into();
        assert_eq!(next.target_after(Some(&initial)), next.match_target);
        next.query = "missing".into();
        next.match_target = None;
        assert_eq!(next.target_after(Some(&initial)), None);
    }

    #[core::prelude::v1::test]
    fn reveals_horizontal_matches_and_centers_vertical_targets_with_scroll_bounds() {
        assert_eq!(preview_reveal_offset(-100., 500., 10.0..210.0, 30.0..80.0, false), -100.);
        assert_eq!(preview_reveal_offset(-100., 500., 10.0..210.0, 230.0..280.0, false), -170.);
        assert_eq!(preview_reveal_offset(-100., 500., 10.0..210.0, -20.0..0.0, false), -70.);
        assert_eq!(preview_reveal_offset(-100., 500., 10.0..210.0, 30.0..500.0, false), -120.);
        assert_eq!(preview_reveal_offset(-100., 500., 10.0..210.0, 230.0..250.0, true), -230.);
        assert_eq!(preview_reveal_offset(0., 500., 10.0..210.0, 10.0..28.0, true), 0.);
        assert_eq!(preview_reveal_offset(-480., 500., 10.0..210.0, 400.0..418.0, true), -500.);
        assert_eq!(preview_reveal_offset(-100., 0., 10.0..210.0, 400.0..418.0, true), 0.);
    }

    #[core::prelude::v1::test]
    fn applies_fit_size_to_both_local_and_cached_images() {
        for path in ["local/image.png", "cache/remote-image.png"] {
            let mut fit = preview_image(PathBuf::from(path), true);
            let mut actual = preview_image(PathBuf::from(path), false);
            assert_ne!(fit.style().max_size, actual.style().max_size);
            assert_eq!(fit.style().size, actual.style().size);
        }
    }

    #[core::prelude::v1::test]
    fn resolves_panel_copy_from_existing_locale_keys() {
        for locale in [Locale::En, Locale::Zh] {
            for key in [
                "filePreview.copy", "filePreview.copied", "filePreview.fit", "filePreview.actual",
                "filePreview.openInEditor", "filePreview.reveal", "filePreview.csvTruncatedNotice",
                "conversation.wrapCode", "conversation.unwrapCode", "browser.find.previous",
                "browser.find.next", "panel.inspector.count", "filePreview.goToLine", "admin.invalidDateRange",
            ] {
                assert!(!t(locale, key).is_empty(), "{key}");
                assert_ne!(t(locale, key), key);
            }
        }
    }
}
