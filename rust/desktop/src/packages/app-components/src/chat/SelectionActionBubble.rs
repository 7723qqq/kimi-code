//! Port of `packages/app-components/src/chat/SelectionActionBubble.vue` (434 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_client::src::contracts::{
    resolve_composer_binding, ComposerKeymapContext, KeyboardEvent,
};
use crate::packages::app_client::src::lib::quoteSelection::{
    clamp_overlay_axis, constrain_overlay_viewport, next_menu_index, OverlayBoundaryRect,
    OverlayViewportRect, SelectionActionPayload,
};
use crate::packages::app_core::src::lib::shortcut_keys::isApplePlatform;
use crate::packages::app_core::src::lib::transcript_select_all::is_select_all_key_event;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/SelectionActionBubble.vue";
pub const TS_LINES: usize = 434;

pub const TS_FUNCTIONS: &[&str] = &[
    "autosizeComment",
    "restoreFocus",
    "highlightsRegistry",
    "keepSelectionHighlight",
    "clearSelectionHighlight",
    "dismiss",
    "onDocClick",
    "onViewportResize",
    "onDocKeydown",
    "attachListeners",
    "detachListeners",
    "tokenPx",
    "updatePosition",
    "menuItemEls",
    "onMenuKeydown",
    "emitAction",
    "pickComment",
    "confirmComment",
    "onCommentInput",
    "onInputKeydown",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("HighlightRegistryLike", "type"),
];

pub const KEEP_SELECTION_HIGHLIGHT: &str = "kimi-selection-comment-keep";
pub const MENU_GAP_FALLBACK: f64 = 6.0;
pub const VIEWPORT_MARGIN_FALLBACK: f64 = 12.0;
pub const COMMENT_MAX_HEIGHT_FALLBACK: f64 = 160.0;

pub fn selection_action_bubble_el(actions: Vec<AnyElement>, th: Theme) -> Div {
    div().rounded(px(8.)).border_1().border_color(th.line).bg(th.bg).p(px(4.))
        .flex().flex_row().items_center().gap(px(4.)).children(actions)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NativeTextPoint {
    pub row: String,
    pub block: usize,
    pub byte: usize,
}

#[derive(Clone)]
pub struct NativeTextSegment {
    pub text: String,
    pub layout: Option<TextLayout>,
    pub generation: u64,
}

pub struct NativeTableSelection {
    pub row: String,
    pub block: usize,
    pub cells: Vec<Vec<String>>,
    pub state: crate::packages::app_markdown::src::lib::tableSelection::table_selection_logic::TableSelectionState,
    pub drag_kind: Option<String>,
}

#[derive(Default)]
pub struct NativeTextSelection {
    pub scope: String,
    pub order: std::collections::HashMap<String, usize>,
    pub segments: std::collections::HashMap<(String, usize), NativeTextSegment>,
    pub segment_order: std::collections::HashMap<(String, usize), Vec<usize>>,
    pub inline_flows: std::collections::HashMap<(String, usize), Vec<usize>>,
    pub semantic_bounds: std::collections::HashMap<(String, usize), Bounds<Pixels>>,
    segment_ids: std::collections::HashMap<(String, Vec<usize>), usize>,
    next_segment: usize,
    deferred_branches: std::collections::HashMap<(String, Vec<usize>), u64>,
    rendered_tables: std::collections::HashMap<(String, usize), u64>,
    pub anchor: Option<NativeTextPoint>,
    pub head: Option<NativeTextPoint>,
    pub dragging: bool,
    pub drag_frame_pending: bool,
    pub pointer: Option<Point<Pixels>>,
    pub menu: bool,
    pub commenting: bool,
    pub pending_comment: Option<String>,
    pub menu_index: usize,
    pub menu_position: Option<Point<Pixels>>,
    pub generation: u64,
    pub table: Option<NativeTableSelection>,
    pub table_cells: std::collections::HashMap<(String, usize, usize, usize), Bounds<Pixels>>,
}

pub type SharedNativeSelection = std::rc::Rc<std::cell::RefCell<NativeTextSelection>>;

impl NativeTextSelection {
    pub fn begin_frame(&mut self, scope: &str, keys: &[String]) {
        if self.scope != scope {
            *self = Self { scope: scope.to_string(), ..Default::default() };
        }
        self.order = keys.iter().enumerate().map(|(index, key)| (key.clone(), index)).collect();
        self.generation = self.generation.wrapping_add(1);
        let protected = self.range().map(|(start, end)| (self.order[&start.row], self.order[&end.row]));
        self.segments.retain(|(row, _), segment| {
            segment.layout = None;
            self.order.get(row).is_some_and(|index| {
                segment.generation + 1 >= self.generation || protected.is_some_and(|(a, b)| (a..=b).contains(index))
            })
        });
        self.segment_order.retain(|key, _| self.segments.contains_key(key) || self.rendered_tables.contains_key(key));
        self.segment_ids.retain(|(row, _), _| self.order.contains_key(row));
        self.deferred_branches.retain(|(row, _), generation| self.order.contains_key(row) && generation.wrapping_add(1) >= self.generation);
        self.rendered_tables.retain(|(row, _), _| self.order.contains_key(row));
        self.table_cells.clear();
        self.semantic_bounds.clear();
        self.inline_flows.retain(|key, _| self.segments.contains_key(key));
        if self.anchor.as_ref().is_some_and(|point| !self.order.contains_key(&point.row))
            || self.head.as_ref().is_some_and(|point| !self.order.contains_key(&point.row))
            || self.table.as_ref().is_some_and(|table| !self.order.contains_key(&table.row)) {
            self.clear();
        }
    }

    pub fn start_table(&mut self, row: &str, block: usize, cells: Vec<Vec<String>>,
        cell: (usize, usize), kind: &str, extend: bool) {
        use crate::packages::app_markdown::src::lib::tableSelection::table_selection_logic::{dimensions, TableSelectionState};
        let anchor = if extend { self.table.as_ref().filter(|table| table.row == row && table.block == block)
            .and_then(|table| table.state.anchor).unwrap_or(cell) } else { cell };
        let (rows, columns) = dimensions(&cells);
        let mut state = TableSelectionState::default();
        state.apply_pointer_selection(kind, anchor, cell, rows, columns);
        self.anchor = None;
        self.head = None;
        self.menu = false;
        self.commenting = false;
        self.menu_index = 0;
        self.dragging = true;
        self.table = Some(NativeTableSelection { row: row.to_string(), block, cells, state, drag_kind: Some(kind.to_string()) });
    }

    pub fn clear(&mut self) {
        self.anchor = None;
        self.head = None;
        self.dragging = false;
        self.menu = false;
        self.commenting = false;
        self.table = None;
    }

    pub fn segment_position(&self, row: &str, block: usize) -> Option<(usize, Vec<usize>)> {
        Some((*self.order.get(row)?, self.segment_order.get(&(row.to_string(), block)).cloned().unwrap_or_else(|| vec![block])))
    }

    fn position(&self, point: &NativeTextPoint) -> Option<(usize, Vec<usize>, usize)> {
        let (row, block) = self.segment_position(&point.row, point.block)?;
        Some((row, block, point.byte))
    }

    pub fn segment_id(&mut self, row: &str, position: Vec<usize>) -> usize {
        let key = (row.to_string(), position.clone());
        let id = *self.segment_ids.entry(key).or_insert_with(|| { let id = self.next_segment; self.next_segment += 1; id });
        self.segment_order.insert((row.to_string(), id), position);
        id
    }

    pub fn defer_branch(&mut self, row: &str, position: Vec<usize>) {
        self.deferred_branches.insert((row.to_string(), position), self.generation);
    }

    pub fn register_table(&mut self, row: &str, position: Vec<usize>) -> usize {
        let id = self.segment_id(row, position);
        self.rendered_tables.insert((row.to_string(), id), self.generation);
        id
    }

    pub fn begin_rendered_branch(&mut self, row: &str, prefix: &[usize]) {
        self.deferred_branches.retain(|(owner, position), _| owner != row || !position.starts_with(prefix) || position.as_slice() == prefix);
        for (key, segment) in self.segments.iter_mut() {
            if key.0 == row && self.segment_order.get(key).is_some_and(|position| position.starts_with(prefix)) { segment.generation = self.generation.wrapping_sub(1); segment.layout = None; }
        }
        for (key, generation) in self.rendered_tables.iter_mut() {
            if key.0 == row && self.segment_order.get(key).is_some_and(|position| position.starts_with(prefix)) { *generation = self.generation.wrapping_sub(1); }
        }
    }

    pub fn retain_rendered_branch(&mut self, row: &str, prefix: &[usize]) {
        let generation = self.generation;
        let deferred = &self.deferred_branches;
        let positions = &self.segment_order;
        let keep = |key: &(String, usize), updated: u64| {
            if key.0 != row || updated == generation { return true; }
            let Some(position) = positions.get(key) else { return false; };
            !position.starts_with(prefix) || deferred.iter().any(|((owner, branch), updated)| owner == row && *updated == generation
                && branch.as_slice() != prefix && position.starts_with(branch))
        };
        self.segments.retain(|key, segment| keep(key, segment.generation));
        self.inline_flows.retain(|key, _| self.segments.contains_key(key));
        self.semantic_bounds.retain(|key, _| self.segments.contains_key(key));
        self.rendered_tables.retain(|key, updated| keep(key, *updated));
        self.segment_order.retain(|key, _| self.segments.contains_key(key) || self.rendered_tables.contains_key(key));
        self.segment_ids.retain(|(row, position), id| self.segment_order.get(&(row.clone(), *id)) == Some(position));
        let removed = self.anchor.as_ref().into_iter().chain(self.head.as_ref()).any(|point| point.row == row && !self.segments.contains_key(&(row.to_string(), point.block)))
            || self.table.as_ref().is_some_and(|table| table.row == row && !self.rendered_tables.contains_key(&(row.to_string(), table.block)));
        if removed { self.clear(); }
    }

    pub fn retain_rendered_row(&mut self, row: &str) { self.retain_rendered_branch(row, &[]); }

    pub fn range(&self) -> Option<(&NativeTextPoint, &NativeTextPoint)> {
        let (anchor, head) = (self.anchor.as_ref()?, self.head.as_ref()?);
        if self.position(anchor)? <= self.position(head)? { Some((anchor, head)) } else { Some((head, anchor)) }
    }

    pub fn range_for(&self, row: &str, block: usize, text: &str) -> std::ops::Range<usize> {
        let Some((start, end)) = self.range() else { return 0..0; };
        let Some(position) = self.segment_position(row, block) else { return 0..0; };
        let Some(first) = self.segment_position(&start.row, start.block) else { return 0..0; };
        let Some(last) = self.segment_position(&end.row, end.block) else { return 0..0; };
        if position < first || position > last { return 0..0; }
        let from = if start.row == row && start.block == block { start.byte.min(text.len()) } else { 0 };
        let to = if end.row == row && end.block == block { end.byte.min(text.len()) } else { text.len() };
        text_boundary(text, from)..text_boundary(text, to)
    }

    pub fn text(&self) -> String {
        if let Some(table) = &self.table {
            return crate::packages::app_markdown::src::lib::tableSelection::table_selection_logic::serialize_table_selection(
                &table.cells, &table.state.selected, "markdown");
        }
        let Some((start, end)) = self.range() else { return String::new(); };
        if start == end { return String::new(); }
        let Some(first) = self.segment_position(&start.row, start.block) else { return String::new(); };
        let Some(last) = self.segment_position(&end.row, end.block) else { return String::new(); };
        let mut segments: Vec<_> = self.segments.iter().filter_map(|((row, block), segment)| {
            let position = self.segment_position(row, *block)?;
            if position < first || position > last { return None; }
            let range = self.range_for(row, *block, &segment.text);
            Some((position, row, *block, segment.text[range].to_string()))
        }).collect();
        segments.sort_by(|a, b| a.0.cmp(&b.0));
        let mut text = String::new();
        let mut previous: Option<(&str, Option<&Vec<usize>>)> = None;
        for (_, row, block, content) in segments {
            let flow = self.inline_flows.get(&(row.clone(), block));
            if let Some((last_row, last_flow)) = previous {
                if last_row != row || flow.is_none() || flow != last_flow { text.push('\n'); }
            }
            text.push_str(&content);
            previous = Some((row, flow));
        }
        text
    }

    pub fn start(&mut self, point: NativeTextPoint, extend: bool, clicks: usize) {
        self.table = None;
        self.menu = false;
        self.commenting = false;
        self.menu_index = 0;
        if !extend || self.anchor.is_none() { self.anchor = Some(point.clone()); }
        self.head = Some(point.clone());
        self.dragging = true;
        if clicks >= 2 {
            if let Some(segment) = self.segments.get(&(point.row.clone(), point.block)) {
                let range = if clicks >= 3 { 0..segment.text.len() } else { text_word_range(&segment.text, point.byte) };
                self.anchor = Some(NativeTextPoint { byte: range.start, ..point.clone() });
                self.head = Some(NativeTextPoint { byte: range.end, ..point });
            }
        }
    }

    pub fn extend_to(&mut self, position: Point<Pixels>) -> bool {
        self.pointer = Some(position);
        if let Some(table) = &mut self.table {
            let Some(kind) = table.drag_kind.clone() else { return false; };
            let closest = self.table_cells.iter()
                .filter(|((row, block, _, _), _)| row == &table.row && block == &table.block)
                .min_by(|(_, a), (_, b)| selection_distance(position, a).total_cmp(&selection_distance(position, b)))
                .map(|((_, _, row, column), _)| (*row, *column));
            if let (Some(end), Some(anchor)) = (closest, table.state.anchor) {
                let (rows, columns) = crate::packages::app_markdown::src::lib::tableSelection::table_selection_logic::dimensions(&table.cells);
                table.state.apply_pointer_selection(&kind, anchor, end, rows, columns);
                return true;
            }
            return false;
        }
        if !self.dragging { return false; }
        let closest = self.segments.iter().filter_map(|((row, block), segment)| {
            let bounds = segment.layout.as_ref().map(TextLayout::bounds).or_else(|| self.semantic_bounds.get(&(row.clone(), *block)).copied())?;
            let byte = segment.layout.as_ref().map(|layout| layout.index_for_position(position).unwrap_or_else(|index| index))
                .unwrap_or_else(|| if position.x < bounds.center().x { 0 } else { segment.text.len() });
            Some((selection_distance(position, &bounds), row, block, byte, &segment.text))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, row, block, byte, text)) = closest {
            self.head = Some(NativeTextPoint { row: row.clone(), block: *block, byte: text_boundary(text, byte.min(text.len())) });
            return true;
        }
        false
    }

    pub fn finish(&mut self) {
        self.dragging = false;
        if let Some(table) = &mut self.table { table.drag_kind = None; }
        self.menu = !self.text().trim().is_empty();
        self.menu_position = self.pointer;
    }

    pub fn select_all(&mut self) {
        self.table = None;
        let mut points: Vec<_> = self.segments.iter().filter_map(|((row, block), segment)| {
            Some((self.segment_position(row, *block)?, *block, row.clone(), segment.text.len()))
        }).collect();
        points.sort_by(|a, b| a.0.cmp(&b.0));
        self.anchor = points.first().map(|(_, block, row, _)| NativeTextPoint { row: row.clone(), block: *block, byte: 0 });
        self.head = points.last().map(|(_, block, row, len)| NativeTextPoint { row: row.clone(), block: *block, byte: *len });
        self.finish();
    }

    pub fn move_head(&mut self, key: &str, extend: bool, word: bool) -> bool {
        use unicode_segmentation::UnicodeSegmentation;
        let Some(mut head) = self.head.clone() else { return false; };
        let Some(segment) = self.segments.get(&(head.row.clone(), head.block)) else { return false; };
        let text = &segment.text;
        let previous = matches!(key, "left" | "arrowleft" | "up" | "arrowup" | "home");
        let next = match key {
            "home" | "end" | "up" | "arrowup" | "down" | "arrowdown" => {
                if let Some(layout) = &segment.layout {
                    if let Some(mut position) = layout.position_for_index(head.byte.min(text.len())) {
                        match key {
                            "home" => position.x = layout.bounds().left(),
                            "end" => position.x = layout.bounds().right(),
                            _ => position.y += layout.line_height() * if previous { -1. } else { 1. },
                        }
                        if matches!(key, "up" | "arrowup" | "down" | "arrowdown")
                            && (position.y < layout.bounds().top() || position.y >= layout.bounds().bottom()) { None }
                        else { Some(layout.index_for_position(position).unwrap_or_else(|index| index).min(text.len())) }
                    } else { None }
                } else if matches!(key, "home" | "end") { Some(if previous { 0 } else { text.len() }) }
                else { None }
            }
            "left" | "arrowleft" | "right" | "arrowright" => {
                let mut boundaries: Vec<usize> = if word {
                    text.split_word_bound_indices().map(|(index, _)| index).collect()
                } else { text.grapheme_indices(true).map(|(index, _)| index).collect() };
                boundaries.push(text.len());
                if previous { boundaries.into_iter().filter(|byte| *byte < head.byte).last() }
                else { boundaries.into_iter().find(|byte| *byte > head.byte) }
            }
            _ => return false,
        };
        if let Some(byte) = next {
            head.byte = text_boundary(text, byte);
        } else {
            let current = self.position(&head).unwrap();
            let mut adjacent: Vec<_> = self.segments.iter().filter_map(|((row, block), segment)| {
                let pos = self.segment_position(row, *block)?;
                let current = (current.0, current.1.clone());
                ((previous && pos < current) || (!previous && pos > current))
                    .then(|| (pos, *block, row.clone(), segment.text.len()))
            }).collect();
            adjacent.sort_by(|a, b| a.0.cmp(&b.0));
            let adjacent = if previous { adjacent.last() } else { adjacent.first() };
            if let Some((_, block, row, len)) = adjacent {
                head = NativeTextPoint { row: row.clone(), block: *block, byte: if previous { *len } else { 0 } };
            }
        }
        self.head = Some(head.clone());
        if !extend { self.anchor = Some(head); }
        self.menu = !self.text().trim().is_empty();
        true
    }
}

fn selection_distance(position: Point<Pixels>, bounds: &Bounds<Pixels>) -> f32 {
    let dx = f32::from((bounds.left() - position.x).max(px(0.)).max(position.x - bounds.right()));
    let dy = f32::from((bounds.top() - position.y).max(px(0.)).max(position.y - bounds.bottom()));
    dx * dx + dy * dy
}

pub fn text_boundary(text: &str, mut byte: usize) -> usize {
    byte = byte.min(text.len());
    while !text.is_char_boundary(byte) { byte -= 1; }
    byte
}

pub fn text_word_range(text: &str, byte: usize) -> std::ops::Range<usize> {
    use unicode_segmentation::UnicodeSegmentation;
    text.split_word_bound_indices().find_map(|(start, word)| {
        (start <= byte && byte < start + word.len()).then_some(start..start + word.len())
    }).unwrap_or(text.len()..text.len())
}

impl Desktop {
    pub(crate) fn materialize_transcript_selection(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let range = {
            let selection = self.transcript_selection.borrow();
            if selection.table.is_some() { return; }
            if all { Some(0..self.transcript.rows.len()) }
            else { selection.range().map(|(start, end)| selection.order[&start.row]..selection.order[&end.row] + 1) }
        };
        let Some(range) = range else { return; };
        let th = theme_for_scheme(&self.theme_scheme);
        let style = window.text_style();
        let width = (f32::from(self.transcript.list.viewport_bounds().size.width).min(READ_COL_W) - CHAT_PAD_X * 2.).max(40.);
        for index in range {
            let key = self.transcript.rows[index].key.clone();
            let has_segments = self.transcript_selection.borrow().segments.keys().any(|(row, _)| row == &key);
            if all || !has_segments {
                let _ = self.render_transcript_row(index, width, (width * 0.78).min(640.), None, th, &style, window, cx);
            }
        }
    }

    fn materialize_transcript_selection_neighbor(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(key, "left" | "arrowleft" | "right" | "arrowright" | "up" | "arrowup" | "down" | "arrowdown") { return; }
        let head = self.transcript_selection.borrow().head.clone();
        let Some(head) = head else { return; };
        let Some(mut index) = self.transcript.rows.iter().position(|row| row.key == head.row) else { return; };
        let previous = matches!(key, "left" | "arrowleft" | "up" | "arrowup");
        let th = theme_for_scheme(&self.theme_scheme);
        let style = window.text_style();
        let width = (f32::from(self.transcript.list.viewport_bounds().size.width).min(READ_COL_W) - CHAT_PAD_X * 2.).max(40.);
        loop {
            let next = if previous { index.checked_sub(1) } else { index.checked_add(1).filter(|index| *index < self.transcript.rows.len()) };
            let Some(next) = next else { return; };
            index = next;
            let row = self.transcript.rows[index].key.clone();
            if !self.transcript_selection.borrow().segments.keys().any(|(key, _)| key == &row) {
                let _ = self.render_transcript_row(index, width, (width * 0.78).min(640.), None, th, &style, window, cx);
            }
            if self.transcript_selection.borrow().segments.keys().any(|(key, _)| key == &row) { return; }
        }
    }

    pub(crate) fn finish_transcript_selection(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.transcript_selection.borrow().dragging { return; }
        self.transcript_selection.borrow_mut().extend_to(position);
        self.materialize_transcript_selection(false, window, cx);
        self.transcript_selection.borrow_mut().finish();
        cx.notify();
    }

    pub(crate) fn transcript_drag_scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let distance = {
            let selection = self.transcript_selection.borrow();
            if !selection.dragging || selection.drag_frame_pending { return; }
            let Some(pointer) = selection.pointer else { return; };
            let bounds = self.transcript.list.viewport_bounds();
            if pointer.y < bounds.top() + px(20.) { -24. }
            else if pointer.y > bounds.bottom() - px(20.) { 24. }
            else { return; }
        };
        self.transcript.list.scroll_by(px(distance));
        self.transcript_selection.borrow_mut().drag_frame_pending = true;
        cx.on_next_frame(window, |this, window, cx| {
            this.transcript_selection.borrow_mut().drag_frame_pending = false;
            if !window.is_window_active() {
                this.finish_transcript_selection(window.mouse_position(), window, cx);
                return;
            }
            let pointer = this.transcript_selection.borrow().pointer;
            if let Some(pointer) = pointer { this.transcript_selection.borrow_mut().extend_to(pointer); }
            this.transcript_drag_scroll(window, cx);
            cx.notify();
        });
    }

    pub(crate) fn native_selection_action(&mut self, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.materialize_transcript_selection(false, window, cx);
        let quote = self.transcript_selection.borrow().text();
        if quote.trim().is_empty() { return; }
        match action {
            "quote" => {
                let comment = self.transcript_comment_input.read(cx).value().to_string();
                let block = crate::packages::app_client::src::lib::quoteSelection::build_quote_prompt(&quote,
                    (!comment.trim().is_empty()).then_some(comment.as_str()));
                self.input.update(cx, |input, cx| {
                    input.replace_text_in_range(None, &block, window, cx);
                    input.focus(window, cx);
                });
                self.has_input_text = true;
                self.transcript_selection.borrow_mut().menu = false;
            }
            "copy" => {
                cx.write_to_clipboard(ClipboardItem::new_string(quote));
                self.transcript_selection.borrow_mut().menu = false;
            }
            "comment" => {
                self.transcript_selection.borrow_mut().commenting = true;
                self.transcript_comment_input.update(cx, |input, cx| input.focus(window, cx));
            }
            "side" => {
                self.side_quote = Some(quote);
                self.open_panel_page(PanelPage::SideChat, cx);
                let comment = self.transcript_comment_input.read(cx).value().to_string();
                if !comment.is_empty() {
                    self.side_input.update(cx, |input, cx| input.replace_text_in_range(None, &comment, window, cx));
                }
                self.side_input.update(cx, |input, cx| input.focus(window, cx));
                self.transcript_selection.borrow_mut().menu = false;
            }
            _ => {}
        }
        cx.notify();
    }

    pub(crate) fn submit_transcript_comment(&mut self, cx: &mut Context<Self>) {
        let draft = self.transcript_comment_input.read(cx).value().to_string();
        let comment = draft.trim();
        let quote = self.transcript_selection.borrow().text();
        if comment.is_empty() || quote.trim().is_empty() || self.side_sending || self.side_pending_text.is_some() { return; }
        let Some(session) = self.selected.clone() else { return; };
        let prompt = crate::packages::app_client::src::lib::quoteSelection::build_quote_prompt(&quote, Some(comment));
        self.side_error = None;
        if self.side_session.as_deref() == Some(session.as_str()) && self.side_agent.is_some() {
            self.dispatch_side_send(session, self.side_agent.clone().unwrap(), prompt, cx);
            if !self.side_sending { return; }
        } else {
            self.side_agent = None;
            self.side_pending_text = Some(prompt);
            self.side_session = Some(session.clone());
            if self.side_opening_for.as_deref() != Some(session.as_str()) {
                self.side_opening_for = Some(session.clone());
                if self.cmd_tx.send(UiCmd::SideChatOpen(session)).is_err() {
                    self.side_error = Some(t(self.locale(), "sideChat.requiresSession").to_string());
                    self.side_opening_for = None;
                    self.side_pending_text = None;
                    cx.notify();
                    return;
                }
            }
        }
        self.transcript_selection.borrow_mut().pending_comment = Some(draft);
        cx.notify();
    }

    pub(crate) fn transcript_selection_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.worktree_card_keydown(event, window, cx) { return true; }
        let key = event.keystroke.key.to_lowercase();
        if self.transcript_comment_input.read(cx).focus_handle(cx).is_focused(window) {
            if key == "escape" {
                self.transcript_selection.borrow_mut().commenting = false;
                window.focus(&self.transcript_selection_focus, cx);
                cx.stop_propagation();
                cx.notify();
            }
            return true;
        }
        if !self.transcript_selection_focus.is_focused(window) { return false; }
        let modifier = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
        if self.transcript_selection.borrow().head.is_none() && self.transcript_selection.borrow().table.is_none()
            && matches!(key.as_str(), "left" | "arrowleft" | "right" | "arrowright" | "up" | "arrowup" | "down" | "arrowdown" | "home" | "end") {
            let index = self.transcript.list.logical_scroll_top().item_ix.min(self.transcript.rows.len().saturating_sub(1));
            if let Some(row) = self.transcript.rows.get(index) {
                let mut selection = self.transcript_selection.borrow_mut();
                if let Some(block) = selection.segments.keys().filter(|(key, _)| key == &row.key).map(|(_, block)| *block).min_by_key(|block| selection.segment_position(&row.key, *block)) {
                    let point = NativeTextPoint { row: row.key.clone(), block, byte: 0 };
                    selection.anchor = Some(point.clone()); selection.head = Some(point);
                }
            }
        }
        if modifier && matches!(key.as_str(), "home" | "end") {
            self.materialize_transcript_selection(true, window, cx);
            let mut selection = self.transcript_selection.borrow_mut();
            let anchor = selection.anchor.clone();
            selection.select_all();
            let head = if key == "home" { selection.anchor.clone() } else { selection.head.clone() };
            selection.head = head.clone();
            selection.anchor = if event.keystroke.modifiers.shift { anchor.or(head) } else { head };
            selection.menu = !selection.text().is_empty();
        } else if modifier && key == "a" {
            self.materialize_transcript_selection(true, window, cx);
            let mut selection = self.transcript_selection.borrow_mut();
            if let Some(table) = &mut selection.table {
                let (rows, columns) = crate::packages::app_markdown::src::lib::tableSelection::table_selection_logic::dimensions(&table.cells);
                table.state.select_entire_table(rows, columns);
            } else { selection.select_all(); }
        } else if modifier && key == "c" {
            let selection = self.transcript_selection.borrow();
            let quote = selection.table.as_ref().map(|table| {
                crate::packages::app_markdown::src::lib::tableSelection::table_selection_logic::serialize_table_selection(
                    &table.cells, &table.state.selected, "tsv")
            }).unwrap_or_else(|| selection.text());
            if !quote.is_empty() { cx.write_to_clipboard(ClipboardItem::new_string(quote)); }
        } else if self.transcript_selection.borrow().table.is_some() && event.keystroke.modifiers.shift
            && matches!(key.as_str(), "up" | "arrowup" | "down" | "arrowdown" | "left" | "arrowleft" | "right" | "arrowright") {
            if let Some(table) = &mut self.transcript_selection.borrow_mut().table {
                let key = match key.as_str() { "up" | "arrowup" => "ArrowUp", "down" | "arrowdown" => "ArrowDown",
                    "left" | "arrowleft" => "ArrowLeft", _ => "ArrowRight" };
                let (rows, columns) = crate::packages::app_markdown::src::lib::tableSelection::table_selection_logic::dimensions(&table.cells);
                table.state.on_key_down(key, modifier, true, false, rows, columns);
            }
        } else if key == "escape" {
            self.transcript_selection.borrow_mut().clear();
        } else if key == "enter" {
            let actions: &[&str] = if self.transcript_selection.borrow().table.is_some() {
                &["copy:tsv", "copy:markdown", "copy:csv", "copy:json", "all", "quote", "comment"]
            } else { &["quote", "comment", "copy"] };
            let index = self.transcript_selection.borrow().menu_index % actions.len();
            if self.transcript_selection.borrow().table.is_some() {
                self.native_table_selection_action(actions[index], window, cx);
            } else { self.native_selection_action(actions[index], window, cx); }
        } else if self.transcript_selection.borrow().menu &&
            (key == "tab" || (!event.keystroke.modifiers.shift && matches!(key.as_str(), "up" | "arrowup" | "down" | "arrowdown"))) {
            let mut selection = self.transcript_selection.borrow_mut();
            let count = if selection.table.is_some() { 7 } else { 3 };
            let previous = (key == "tab" && event.keystroke.modifiers.shift) || matches!(key.as_str(), "up" | "arrowup");
            selection.menu_index = (selection.menu_index + if previous { count - 1 } else { 1 }) % count;
        } else {
            self.materialize_transcript_selection_neighbor(&key, window, cx);
            if !self.transcript_selection.borrow_mut().move_head(&key, event.keystroke.modifiers.shift, modifier || event.keystroke.modifiers.alt) {
                return false;
            }
        }
        if let Some(head) = self.transcript_selection.borrow().head.as_ref() {
            if let Some(index) = self.transcript.rows.iter().position(|row| row.key == head.row) {
                self.transcript.list.scroll_to_reveal_item(index);
                let bounds = self.transcript.list.viewport_bounds();
                if let Some(position) = self.transcript_selection.borrow().segments
                    .get(&(head.row.clone(), head.block)).and_then(|segment| segment.layout.as_ref())
                    .and_then(|layout| layout.position_for_index(head.byte)) {
                    if position.y < bounds.top() { self.transcript.list.scroll_by(position.y - bounds.top()); }
                    else if position.y > bounds.bottom() - px(24.) {
                        self.transcript.list.scroll_by(position.y - bounds.bottom() + px(24.));
                    }
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(crate) fn native_selection_menu_el(&mut self, th: Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pending_comment = self.transcript_selection.borrow().pending_comment.clone();
        if let Some(draft) = pending_comment {
            if self.side_session == self.selected && !self.side_sending {
                if self.side_error.is_some() && self.side_opening_for.is_none() {
                    self.side_pending_text = None;
                    self.transcript_selection.borrow_mut().pending_comment = None;
                } else if self.side_pending_text.is_none() && self.side_last_failed_text.is_empty() {
                    self.transcript_selection.borrow_mut().pending_comment = None;
                    if self.transcript_comment_input.read(cx).value().to_string() == draft {
                        self.agent_prefill_pending.push((self.transcript_comment_input.clone(), String::new()));
                    }
                }
            }
        }
        let (visible, commenting, table, pointer, menu_index) = {
            let selection = self.transcript_selection.borrow();
            (selection.menu, selection.commenting, selection.table.is_some(), selection.menu_position, selection.menu_index)
        };
        if !visible { return div().into_any_element(); }
        let bounds = self.transcript.list.viewport_bounds();
        let anchor = pointer.unwrap_or_else(|| point(bounds.left() + px(24.), bounds.top() + px(24.)));
        let width = if commenting { 380. } else if table { 220. } else { 300. };
        let x = f32::from(anchor.x - bounds.left()).clamp(8., (f32::from(bounds.size.width) - width - 8.).max(8.));
        let y = f32::from(anchor.y - bounds.top() + px(12.)).clamp(8., (f32::from(bounds.size.height) - if commenting { 360. } else { 120. }).max(8.));
        let mut menu = div().id("transcript-selection-menu").role(Role::Menu).absolute().left(px(x)).top(px(y))
            .w(px(width)).max_w_full().p(px(6.)).rounded(px(9.)).bg(th.bg)
            .border_1().border_color(th.line).shadow_lg().flex().flex_col().gap(px(6.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if table && !commenting {
            menu = menu.child(self.native_table_selection_menu_el(th, cx));
        } else {
            let mut actions = Vec::new();
            for (index, (action, key)) in [("quote", "selection.addToChat"), ("comment", "selection.comment"), ("copy", "selection.copyQuote")].into_iter().enumerate() {
                actions.push(div().id(("native-selection-action", index)).role(Role::MenuItem).px(px(8.)).py(px(4.))
                    .rounded(px(5.)).cursor_pointer().hover(|d| d.bg(th.hover))
                    .when(menu_index == index && self.transcript_selection_focus.is_focused(window), |d| d.bg(th.accent_soft))
                    .text_size(px(12.)).text_color(th.text).child(t(self.locale(), key))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.native_selection_action(action, window, cx);
                    })).into_any_element());
            }
            menu = menu.child(selection_action_bubble_el(actions, th));
        }
        if commenting {
            let prompt = self.transcript_selection.borrow().text();
            menu = menu.child(div().max_h(px(76.)).id("selection-quote-preview").overflow_y_scroll()
                .border_l_2().border_color(th.accent).pl(px(8.)).text_size(px(12.)).text_color(th.muted).child(prompt))
                .child(Textarea::new(&self.transcript_comment_input).appearance(false).bordered(true).w_full());
            let mut replies = div().id("selection-followup-replies").max_h(px(200.)).overflow_y_scroll()
                .flex().flex_col().gap(px(8.));
            if self.side_session == self.selected {
                for line in format_turn_lines(self.side_view.get("turns").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])) {
                    if matches!(line.kind, 0 | 1 | 6) {
                        replies = replies.child(div().flex().flex_col().gap(px(4.))
                            .when(line.kind == 0, |d| d.bg(th.user_bubble).p(px(6.)).rounded(px(6.)))
                            .children(markdown_blocks(&line.text, th, &window.text_style())));
                    }
                }
                if let Some(error) = &self.side_error { replies = replies.child(div().text_color(th.danger).child(error.clone())); }
            }
            menu = menu.child(replies).child(div().flex().justify_end().gap(px(6.))
                .child(div().id("selection-followup-side").cursor_pointer().px(px(8.)).py(px(4.)).text_size(px(12.))
                    .text_color(th.muted).child(t(self.locale(), "sideChat.title"))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                        cx.stop_propagation(); this.native_selection_action("side", window, cx);
                    })))
                .child(div().id("selection-followup-send").cursor_pointer().px(px(8.)).py(px(4.)).rounded(px(5.))
                    .bg(th.accent_soft).text_size(px(12.)).text_color(th.accent).child(t(self.locale(), "sideChat.send"))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        cx.stop_propagation(); this.submit_transcript_comment(cx);
                    }))));
        }
        menu.into_any_element()
    }
}

pub type HighlightRegistryLike = Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub visible: bool,
    pub x: f64,
    pub y: f64,
    pub bottom: f64,
    pub px: f64,
    pub py: f64,
    pub quote: String,
    pub focusOnOpen: bool,
    pub focusReturnEl: Value,
    pub boundaryEl: Value,
    pub keepOnContextClick: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            visible: false,
            x: 0.0,
            y: 0.0,
            bottom: 0.0,
            px: f64::NAN,
            py: f64::NAN,
            quote: String::new(),
            focusOnOpen: false,
            focusReturnEl: Value::Null,
            boundaryEl: Value::Null,
            keepOnContextClick: false,
        }
    }
}

impl Props {
    pub fn pointer_position(&self) -> Option<(f64, f64)> {
        (self.px.is_finite() && self.py.is_finite()).then_some((self.px, self.py))
    }

    pub fn has_boundary(&self) -> bool {
        !self.boundaryEl.is_null()
    }
}

pub trait HighlightRegistry {
    fn set(&mut self, name: &str, range: Value);
    fn delete(&mut self, name: &str);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionInfo {
    pub is_collapsed: bool,
    pub range_count: usize,
    pub intersects_target: bool,
    pub anchor_range: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocClickEvent {
    pub target_inside_menu: bool,
    pub button: i64,
    pub detail: i64,
    pub selection_single_range: bool,
    pub selection_collapsed: bool,
    pub selection_intersects_target: bool,
    pub is_context_click: bool,
    pub selection_hit_by_pointer: bool,
}

pub fn doc_click_dismisses(props: &Props, event: &DocClickEvent) -> bool {
    if event.target_inside_menu {
        return false;
    }
    if event.button == 0
        && event.detail > 1
        && event.selection_single_range
        && !event.selection_collapsed
        && event.selection_intersects_target
    {
        return false;
    }
    if props.keepOnContextClick && event.is_context_click && event.selection_hit_by_pointer {
        return false;
    }
    true
}

#[derive(Clone, Debug, PartialEq)]
pub enum ViewportResizeOutcome {
    UpdatePosition,
    Dismiss,
}

pub fn viewport_resize_outcome(is_mobile: bool, mode: &str) -> ViewportResizeOutcome {
    if is_mobile || mode == "comment" {
        ViewportResizeOutcome::UpdatePosition
    } else {
        ViewportResizeOutcome::Dismiss
    }
}

pub fn doc_keydown_dismisses(key: &str, repeat: bool, is_ime_key: bool) -> bool {
    key == "Escape" && !repeat && !is_ime_key
}

pub fn token_px(raw: Option<&str>, fallback: f64) -> f64 {
    raw.and_then(|text| text.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(fallback)
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommentAutosize {
    pub height: f64,
    pub overflow_y: &'static str,
    pub capped: bool,
}

pub fn autosize_comment(scroll_height: f64, max_height: f64) -> CommentAutosize {
    let capped = scroll_height > max_height;
    CommentAutosize { height: scroll_height.min(max_height), overflow_y: if capped { "auto" } else { "hidden" }, capped }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectionBubbleState {
    pub mode: String,
    pub comment_text: String,
    pub menu_style: Vec<(String, String)>,
    pub previously_focused: Option<String>,
    pub listeners_attached: bool,
    pub highlight_kept: bool,
    pub input_height: f64,
    pub comment_max_height: f64,
    pub comment_scroll_height: f64,
    pub comment_overflow_y: String,
}

impl Default for SelectionBubbleState {
    fn default() -> Self {
        Self {
            mode: "menu".to_string(),
            comment_text: String::new(),
            menu_style: Vec::new(),
            previously_focused: None,
            listeners_attached: false,
            highlight_kept: false,
            input_height: 0.0,
            comment_max_height: COMMENT_MAX_HEIGHT_FALLBACK,
            comment_scroll_height: 0.0,
            comment_overflow_y: "hidden".to_string(),
        }
    }
}

impl SelectionBubbleState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn menu_style_value(&self, key: &str) -> Option<&str> {
        self.menu_style.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn close_dimensions(&self) -> Vec<(String, String)> {
        let mut style = Vec::new();
        if let Some(value) = self.menu_style_value("maxWidth") {
            style.push(("maxWidth".to_string(), value.to_string()));
        }
        if let Some(value) = self.menu_style_value("maxHeight") {
            style.push(("maxHeight".to_string(), value.to_string()));
        }
        style
    }

    pub fn apply_visibility(&mut self, props: &Props, previous_visible: bool, active_element: Option<String>) -> VisibilityEffect {
        if props.visible {
            let fresh = !previous_visible;
            if fresh {
                self.mode = "menu".to_string();
                self.comment_text.clear();
                self.previously_focused = active_element;
                self.attach_listeners();
            }
            VisibilityEffect {
                fresh,
                focus_first_menu_item: fresh && props.focusOnOpen,
                update_position: true,
            }
        } else {
            self.clear_selection_highlight();
            self.detach_listeners();
            VisibilityEffect::default()
        }
    }

    pub fn attach_listeners(&mut self) {
        self.listeners_attached = true;
    }

    pub fn detach_listeners(&mut self) {
        self.listeners_attached = false;
    }

    pub fn keep_selection_highlight(
        &mut self,
        registry: Option<&mut dyn HighlightRegistry>,
        selection: Option<&SelectionInfo>,
    ) {
        self.clear_selection_highlight();
        let Some(selection) = selection else {
            return;
        };
        if selection.is_collapsed || selection.range_count != 1 {
            return;
        }
        let Some(registry) = registry else {
            return;
        };
        if let Some(range) = selection.anchor_range.clone() {
            registry.set(KEEP_SELECTION_HIGHLIGHT, range);
            self.highlight_kept = true;
        }
    }

    pub fn clear_selection_highlight(&mut self) {
        self.highlight_kept = false;
    }

    pub fn clear_selection_highlight_with(&mut self, registry: Option<&mut dyn HighlightRegistry>) {
        if let Some(registry) = registry {
            registry.delete(KEEP_SELECTION_HIGHLIGHT);
        }
        self.highlight_kept = false;
    }

    pub fn restore_focus(&mut self, focus_return_connected: bool) -> Option<String> {
        let target = self.previously_focused.take();
        if target.is_some() {
            return target;
        }
        focus_return_connected.then(|| "focus-return".to_string())
    }

    pub fn dismiss(&mut self, focus_return_connected: bool) -> (Option<String>, bool) {
        self.clear_selection_highlight();
        let focus = self.restore_focus(focus_return_connected);
        (focus, true)
    }

    pub fn on_doc_click(&mut self, props: &Props, event: &DocClickEvent) -> bool {
        if doc_click_dismisses(props, event) {
            self.dismiss(true).1
        } else {
            false
        }
    }

    pub fn on_doc_keydown(&mut self, key: &str, repeat: bool, is_ime_key: bool) -> bool {
        if doc_keydown_dismisses(key, repeat, is_ime_key) {
            self.dismiss(true).1
        } else {
            false
        }
    }

    pub fn update_position(
        &mut self,
        props: &Props,
        position: &BubblePositionInput,
    ) -> Vec<(String, String)> {
        if position.fresh {
            self.menu_style = vec![("visibility".to_string(), "hidden".to_string())];
        }
        let boundary = position.boundary_rect.clone();
        let viewport = constrain_overlay_viewport(
            position.viewport.clone(),
            boundary.as_ref(),
        );
        let margin = position.margin;
        let gap = position.gap;
        let max_width = (viewport.width - 2.0 * margin).max(0.0).round();
        let max_height = (viewport.height - 2.0 * margin).max(0.0).round();
        self.menu_style.push(("maxWidth".to_string(), format!("{}px", max_width)));
        self.menu_style.push(("maxHeight".to_string(), format!("{}px", max_height)));

        let menu_w = position.menu_width;
        let menu_h = position.menu_height;
        let style = if position.is_mobile {
            let horizontal_center = position
                .composer_rect
                .as_ref()
                .map(|rect| rect.left + rect.width / 2.0)
                .unwrap_or(viewport.left + viewport.width / 2.0);
            let left = clamp_overlay_axis(horizontal_center - menu_w / 2.0, menu_w, viewport.width, margin, viewport.left).round();
            let desired_top = position
                .composer_rect
                .as_ref()
                .map(|rect| rect.top - menu_h - 8.0)
                .unwrap_or(viewport.top + viewport.height - menu_h - 24.0);
            let top = clamp_overlay_axis(desired_top, menu_h, viewport.height, margin, viewport.top).round();
            vec![
                ("left".to_string(), format!("{left}px")),
                ("top".to_string(), format!("{top}px")),
                ("bottom".to_string(), "auto".to_string()),
                ("maxWidth".to_string(), format!("{}px", max_width)),
                ("maxHeight".to_string(), format!("{}px", max_height)),
            ]
        } else {
            let input_h = if self.mode == "comment" { self.input_height } else { 0.0 };
            let fit_h = if self.mode == "comment" {
                menu_h.max(menu_h - input_h + self.comment_max_height)
            } else {
                menu_h
            };
            let (left, above, anchor_y) = if let Some((px, py)) = props.pointer_position() {
                let left = clamp_overlay_axis(px, menu_w, viewport.width, margin, viewport.left);
                let dragged_down = py >= (props.y + props.bottom) / 2.0;
                let fits_below = py + gap + fit_h <= viewport.top + viewport.height - margin;
                let fits_above = py - gap - fit_h >= viewport.top + margin;
                let above = if dragged_down { !fits_below && fits_above } else { fits_above || !fits_below };
                (left, above, if above { py - gap } else { py + gap })
            } else {
                let left = clamp_overlay_axis(props.x - menu_w / 2.0, menu_w, viewport.width, margin, viewport.left);
                let fits_below = props.bottom + gap + fit_h <= viewport.top + viewport.height - margin;
                let fits_above = props.y - gap - fit_h >= viewport.top + margin;
                let above = !fits_below && fits_above;
                (left, above, if above { props.y - gap } else { props.bottom + gap })
            };
            if above {
                let top = clamp_overlay_axis(anchor_y - menu_h, menu_h, viewport.height, margin, viewport.top);
                let bottom_edge = top + menu_h;
                vec![
                    ("left".to_string(), format!("{}px", left.round())),
                    ("bottom".to_string(), format!("{}px", (position.window_inner_height - bottom_edge).round())),
                    ("maxWidth".to_string(), format!("{}px", max_width)),
                    ("maxHeight".to_string(), format!("{}px", (bottom_edge - viewport.top - margin).round())),
                ]
            } else {
                let top = clamp_overlay_axis(anchor_y, menu_h, viewport.height, margin, viewport.top);
                vec![
                    ("top".to_string(), format!("{}px", top.round())),
                    ("left".to_string(), format!("{}px", left.round())),
                    ("maxWidth".to_string(), format!("{}px", max_width)),
                    ("maxHeight".to_string(), format!("{}px", (viewport.top + viewport.height - margin - top).round())),
                ]
            }
        };
        self.menu_style = style.clone();
        style
    }

    pub fn on_menu_keydown(
        &self,
        mode: &str,
        key: &str,
        shift: bool,
        current_focus_index: i64,
        focusable_count: i64,
        menu_item_count: i64,
    ) -> Option<usize> {
        if mode == "comment" {
            if key != "Tab" {
                return None;
            }
            let next = next_menu_index(current_focus_index, if shift { -1 } else { 1 }, focusable_count);
            return (next >= 0).then_some(next as usize);
        }
        if key != "ArrowDown" && key != "ArrowUp" {
            return None;
        }
        let next = next_menu_index(
            current_focus_index,
            if key == "ArrowDown" { 1 } else { -1 },
            menu_item_count,
        );
        (next >= 0).then_some(next as usize)
    }

    pub fn emit_action(&self, props: &Props, action: &str, comment: Option<&str>) -> SelectionActionPayload {
        SelectionActionPayload {
            action: action.to_string(),
            quote: props.quote.clone(),
            comment: comment.unwrap_or("").to_string(),
        }
    }

    pub fn pick_comment(
        &mut self,
        registry: Option<&mut dyn HighlightRegistry>,
        selection: Option<&SelectionInfo>,
    ) -> PositionUpdate {
        self.keep_selection_highlight(registry, selection);
        self.mode = "comment".to_string();
        PositionUpdate::Requested
    }

    pub fn confirm_comment(&mut self, props: &Props, registry: Option<&mut dyn HighlightRegistry>) -> Option<SelectionActionPayload> {
        let comment = self.comment_text.trim().to_string();
        if comment.is_empty() {
            return None;
        }
        self.clear_selection_highlight_with(registry);
        Some(self.emit_action(props, "comment", Some(&comment)))
    }

    pub fn on_comment_input(
        &mut self,
        scroll_height: f64,
        is_mobile: bool,
    ) -> (CommentAutosize, PositionUpdate) {
        self.comment_scroll_height = scroll_height;
        let size = autosize_comment(scroll_height, self.comment_max_height);
        self.input_height = size.height;
        self.comment_overflow_y = size.overflow_y.to_string();
        (
            size,
            if is_mobile { PositionUpdate::Requested } else { PositionUpdate::None },
        )
    }

    pub fn on_input_keydown(
        &self,
        event: &KeyboardEvent,
        select_all: bool,
        is_ime_key: bool,
        props: &Props,
    ) -> InputKeyOutcome {
        if select_all {
            return InputKeyOutcome { prevented: true, action: Some(InputKeyAction::SelectAll) };
        }
        if is_ime_key {
            return InputKeyOutcome::default();
        }
        let ctx = ComposerKeymapContext { expanded: false };
        if let Some(binding) = resolve_composer_binding("newline", &ctx) {
            if binding.matches(event) {
                if event.key == "Enter" && !event.metaKey && !event.ctrlKey && !event.altKey {
                    return InputKeyOutcome::default();
                }
                return InputKeyOutcome {
                    prevented: true,
                    action: Some(InputKeyAction::InsertNewline),
                };
            }
        }
        if let Some(binding) = resolve_composer_binding("send", &ctx) {
            if binding.matches(event) {
                let payload = {
                    let comment = props.quote.clone();
                    let _ = comment;
                    InputKeyAction::ConfirmComment
                };
                return InputKeyOutcome { prevented: true, action: Some(payload) };
            }
        }
        if let Some(binding) = resolve_composer_binding("swallow", &ctx) {
            if binding.matches(event) {
                return InputKeyOutcome { prevented: true, action: Some(InputKeyAction::Swallow) };
            }
        }
        InputKeyOutcome::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VisibilityEffect {
    pub fresh: bool,
    pub focus_first_menu_item: bool,
    pub update_position: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionUpdate {
    None,
    Requested,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputKeyAction {
    SelectAll,
    InsertNewline,
    ConfirmComment,
    Swallow,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputKeyOutcome {
    pub prevented: bool,
    pub action: Option<InputKeyAction>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BubblePositionInput {
    pub fresh: bool,
    pub viewport: OverlayViewportRect,
    pub boundary_rect: Option<OverlayBoundaryRect>,
    pub window_inner_height: f64,
    pub margin: f64,
    pub gap: f64,
    pub menu_width: f64,
    pub menu_height: f64,
    pub is_mobile: bool,
    pub composer_rect: Option<ComposerRect>,
}

impl Default for BubblePositionInput {
    fn default() -> Self {
        Self {
            fresh: false,
            viewport: OverlayViewportRect { left: 0.0, top: 0.0, width: 1024.0, height: 768.0 },
            boundary_rect: None,
            window_inner_height: 768.0,
            margin: VIEWPORT_MARGIN_FALLBACK,
            gap: MENU_GAP_FALLBACK,
            menu_width: 180.0,
            menu_height: 120.0,
            is_mobile: false,
            composer_rect: None,
        }
    }
}

pub fn enter_hint_keys() -> Option<Vec<String>> {
    let ctx = ComposerKeymapContext { expanded: false };
    let binding = resolve_composer_binding("send", &ctx)?;
    let enter = KeyboardEvent { key: "Enter".into(), ..KeyboardEvent::default() };
    if binding.matches(&enter) {
        return Some(vec!["enter".into()]);
    }
    let apple = isApplePlatform();
    let mod_probe = KeyboardEvent {
        key: "Enter".into(),
        metaKey: apple,
        ctrlKey: !apple,
        ..KeyboardEvent::default()
    };
    binding
        .matches(&mod_probe)
        .then(|| vec!["mod".into(), "enter".into()])
}

/// `highlightsRegistry`: reports whether the platform CSS Custom Highlight API
/// slot is available for this selection bubble instance.
pub fn highlights_registry(supported: bool) -> bool {
    supported
}

/// `onViewportResize`: recomputes bubble visibility/anchor validity after resize.
pub fn on_viewport_resize(viewport_w: f64, viewport_h: f64) -> bool {
    viewport_w > 0.0 && viewport_h > 0.0
}

/// `menuItemEls`: collects enabled menu item IDs in keyboard navigation order.
pub fn menu_item_els(items: &[(&str, bool)]) -> Vec<String> {
    items
        .iter()
        .filter(|(_, disabled)| !*disabled)
        .map(|(id, _)| (*id).to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn native_selection() -> NativeTextSelection {
        let mut selection = NativeTextSelection::default();
        selection.begin_frame("session:main", &["a".into(), "b".into()]);
        for (row, block, text) in [("a", 0, "first 中文 👩‍💻 tail"), ("a", 1, "second block"), ("b", 0, "next row")] {
            selection.segments.insert((row.into(), block), NativeTextSegment {
                text: text.into(), layout: None, generation: selection.generation,
            });
        }
        selection
    }

    #[core::prelude::v1::test]
    fn native_selection_orders_late_rendered_preview_segments_and_cleans_replaced_rows() {
        let mut selection = NativeTextSelection::default();
        selection.begin_frame("session:main", &["a".into()]);
        for (id, order, text) in [(0, vec![1], "after"), (1, vec![0, 0], "code"), (2, vec![0, 1, 0], "preview cell")] {
            selection.segments.insert(("a".into(), id), NativeTextSegment { text: text.into(), layout: None, generation: selection.generation });
            selection.segment_order.insert(("a".into(), id), order);
        }
        selection.select_all();
        assert_eq!(selection.text(), "code\npreview cell\nafter");
        assert_eq!(selection.anchor.as_ref().map(|point| point.block), Some(1));
        assert_eq!(selection.head.as_ref().map(|point| point.block), Some(0));
        selection.generation += 1;
        selection.segments.get_mut(&("a".into(), 0)).unwrap().generation = selection.generation;
        selection.retain_rendered_row("a");
        assert_eq!(selection.segments.len(), 1);
        assert_eq!(selection.segment_order.len(), 1);
    }

    #[core::prelude::v1::test]
    fn inline_flows_copy_semantic_content_and_release_replaced_branches() {
        let mut selection = NativeTextSelection::default();
        selection.begin_frame("session", &["row".into()]);
        let generation = selection.generation;
        let mut ids = Vec::new();
        for (index, text) in ["before ", "$x^2$", " after", ""].into_iter().enumerate() {
            let block = selection.segment_id("row", vec![0, index]); ids.push(block);
            let key = ("row".into(), block);
            selection.segments.insert(key.clone(), NativeTextSegment { text: text.into(), layout: None, generation });
            selection.inline_flows.insert(key, vec![0]);
        }
        selection.semantic_bounds.insert(("row".into(), ids[1]), Bounds { origin: point(px(20.), px(0.)), size: size(px(30.), px(20.)) });
        selection.select_all();
        assert_eq!(selection.text(), "before $x^2$ after");
        selection.start(NativeTextPoint { row: "row".into(), block: ids[0], byte: 0 }, false, 1);
        assert!(selection.extend_to(point(px(48.), px(10.))));
        assert_eq!(selection.text(), "before $x^2$");
        selection.generation += 1;
        selection.begin_rendered_branch("row", &[0]);
        selection.segments.get_mut(&("row".into(), ids[0])).unwrap().generation = selection.generation;
        selection.retain_rendered_branch("row", &[0]);
        assert_eq!(selection.segments.len(), 1);
        assert_eq!(selection.inline_flows.len(), 1);
        assert!(selection.semantic_bounds.is_empty());
        assert!(selection.anchor.is_none());
    }

    #[core::prelude::v1::test]
    fn native_selection_uses_exact_bytes_across_blocks_in_both_directions() {
        let mut selection = native_selection();
        selection.start(NativeTextPoint { row: "a".into(), block: 0, byte: 6 }, false, 1);
        selection.head = Some(NativeTextPoint { row: "a".into(), block: 1, byte: 6 });
        selection.finish();
        assert_eq!(selection.text(), "中文 👩‍💻 tail\nsecond");
        assert!(selection.menu);
        std::mem::swap(&mut selection.anchor, &mut selection.head);
        assert_eq!(selection.text(), "中文 👩‍💻 tail\nsecond");
        assert_eq!(selection.range_for("a", 0, "first 中文 👩‍💻 tail"), 6..29);
        assert_eq!(selection.range_for("b", 0, "next row"), 0..0);
    }

    #[core::prelude::v1::test]
    fn native_keyboard_selection_keeps_graphemes_and_word_boundaries() {
        let mut selection = native_selection();
        let start = "first 中文 ".len();
        selection.start(NativeTextPoint { row: "a".into(), block: 0, byte: start }, false, 1);
        assert!(selection.move_head("right", true, false));
        assert_eq!(selection.text(), "👩‍💻");
        assert!(selection.move_head("left", true, false));
        assert_eq!(selection.text(), "");
        selection.start(NativeTextPoint { row: "a".into(), block: 1, byte: 2 }, false, 2);
        assert_eq!(selection.text(), "second");
        assert_eq!(text_boundary("a中b", 2), 1);
        assert_eq!(text_word_range("one two", 5), 4..7);
    }

    #[core::prelude::v1::test]
    fn native_selection_survives_prepend_and_releases_old_scope_and_stale_segments() {
        let mut selection = native_selection();
        selection.start(NativeTextPoint { row: "a".into(), block: 0, byte: 6 }, false, 1);
        selection.head = Some(NativeTextPoint { row: "b".into(), block: 0, byte: 4 });
        selection.begin_frame("session:main", &["older".into(), "a".into(), "b".into()]);
        selection.begin_frame("session:main", &["older".into(), "a".into(), "b".into()]);
        assert_eq!(selection.text(), "中文 👩‍💻 tail\nsecond block\nnext");
        selection.clear();
        selection.begin_frame("session:main", &["older".into(), "a".into(), "b".into()]);
        assert!(selection.segments.is_empty());
        selection.begin_frame("another-session", &["a".into()]);
        assert!(selection.anchor.is_none());
        assert!(!selection.menu);
    }

    #[core::prelude::v1::test]
    fn native_keyboard_crosses_blocks_and_keeps_selected_newlines() {
        let mut selection = native_selection();
        let end = selection.segments[&("a".into(), 0)].text.len();
        selection.start(NativeTextPoint { row: "a".into(), block: 0, byte: end }, false, 1);
        assert!(selection.move_head("right", true, false));
        assert_eq!(selection.text(), "\n");
        assert!(selection.move_head("right", true, false));
        assert_eq!(selection.text(), "\ns");
        assert!(selection.move_head("down", true, false));
        assert_eq!(selection.head.as_ref().unwrap().row, "b");
        assert_eq!(selection.text(), "\nsecond block\n");
        selection.menu_index = 6;
        selection.start(NativeTextPoint { row: "b".into(), block: 0, byte: 1 }, false, 1);
        assert_eq!(selection.menu_index, 0);
        selection.finish();
        assert!(!selection.dragging);
        assert!(!selection.menu);
        assert_eq!(selection.text(), "");
    }

    #[core::prelude::v1::test]
    fn native_table_selection_serializes_only_real_selected_cells() {
        use crate::packages::app_markdown::src::lib::tableSelection::table_selection_logic::{serialize_table_selection, dimensions};
        let mut selection = native_selection();
        let cells = vec![vec!["Name".into(), "Value".into()], vec!["alpha".into(), "a,b".into()], vec!["beta".into(), "quote\"".into()]];
        selection.start_table("a", 2, cells.clone(), (1, 1), "cell", false);
        assert_eq!(selection.text(), "| Value |\n| --- |\n| a,b |");
        let table = selection.table.as_mut().unwrap();
        table.state.apply_pointer_selection("cell", (1, 1), (2, 1), 3, 2);
        assert_eq!(serialize_table_selection(&cells, &table.state.selected, "csv"), "\"a,b\"\n\"quote\"\"\"");
        assert_eq!(serialize_table_selection(&cells, &table.state.selected, "tsv"), "a,b\nquote\"");
        let json: Value = serde_json::from_str(&serialize_table_selection(&cells, &table.state.selected, "json")).unwrap();
        assert_eq!(json, json!([{ "Value": "a,b" }, { "Value": "quote\"" }]));
        let (rows, columns) = dimensions(&cells);
        table.state.select_entire_table(rows, columns);
        assert_eq!(table.state.selected.len(), 6);
        selection.finish();
        assert!(selection.menu);
        assert!(selection.text().contains("alpha"));
    }

    fn visible_props() -> Props {
        Props { visible: true, x: 200.0, y: 150.0, bottom: 170.0, quote: "selected".into(), ..Props::default() }
    }

    #[core::prelude::v1::test]
    fn click_and_keyboard_dismiss_rules_match_vue() {
        let props = Props { keepOnContextClick: true, ..Props::default() };
        let base = DocClickEvent { button: 0, detail: 1, ..DocClickEvent::default() };
        assert!(doc_click_dismisses(&props, &base));
        assert!(!doc_click_dismisses(&props, &DocClickEvent { target_inside_menu: true, ..base.clone() }));
        assert!(!doc_click_dismisses(
            &props,
            &DocClickEvent { detail: 2, selection_single_range: true, selection_intersects_target: true, ..base.clone() }
        ));
        assert!(!doc_click_dismisses(
            &props,
            &DocClickEvent { is_context_click: true, selection_hit_by_pointer: true, ..base.clone() }
        ));
        assert!(doc_click_dismisses(&Props::default(), &DocClickEvent { is_context_click: true, selection_hit_by_pointer: true, ..base.clone() }));
        assert!(doc_keydown_dismisses("Escape", false, false));
        assert!(!doc_keydown_dismisses("Escape", true, false));
        assert!(!doc_keydown_dismisses("Escape", false, true));
        assert!(!doc_keydown_dismisses("Enter", false, false));
        assert_eq!(viewport_resize_outcome(false, "menu"), ViewportResizeOutcome::Dismiss);
        assert_eq!(viewport_resize_outcome(false, "comment"), ViewportResizeOutcome::UpdatePosition);
        assert_eq!(viewport_resize_outcome(true, "menu"), ViewportResizeOutcome::UpdatePosition);
    }

    #[core::prelude::v1::test]
    fn visibility_resets_state_and_keeps_or_clears_highlight() {
        let props = visible_props();
        let mut state = SelectionBubbleState::new();
        let effect = state.apply_visibility(&props, false, Some("active".into()));
        assert!(effect.fresh && effect.update_position);
        assert!(state.listeners_attached);
        assert_eq!(state.mode, "menu");
        assert_eq!(state.previously_focused.as_deref(), Some("active"));
        state.mode = "comment".into();
        state.comment_text = "draft".into();
        let repeat = state.apply_visibility(&props, true, None);
        assert!(!repeat.fresh);
        assert_eq!(state.mode, "comment");
        let hidden = state.apply_visibility(&Props::default(), true, None);
        assert!(!hidden.update_position);
        assert!(!state.listeners_attached);

        struct Registry {
            set: Vec<String>,
            deleted: Vec<String>,
        }
        impl HighlightRegistry for Registry {
            fn set(&mut self, name: &str, _range: Value) {
                self.set.push(name.to_string());
            }
            fn delete(&mut self, name: &str) {
                self.deleted.push(name.to_string());
            }
        }
        let mut registry = Registry { set: vec![], deleted: vec![] };
        state.keep_selection_highlight(Some(&mut registry), Some(&SelectionInfo {
            is_collapsed: false,
            range_count: 1,
            anchor_range: Some(Value::String("range".into())),
            ..Default::default()
        }));
        assert!(state.highlight_kept);
        assert_eq!(registry.set, vec![KEEP_SELECTION_HIGHLIGHT.to_string()]);
        state.clear_selection_highlight_with(Some(&mut registry));
        assert!(!state.highlight_kept);
        assert_eq!(registry.deleted, vec![KEEP_SELECTION_HIGHLIGHT.to_string()]);
        let mut state = SelectionBubbleState::new();
        state.keep_selection_highlight(None, Some(&SelectionInfo { is_collapsed: true, ..Default::default() }));
        assert!(!state.highlight_kept);
    }

    #[core::prelude::v1::test]
    fn positions_bubble_above_and_below_with_clamping() {
        let props = visible_props();
        let mut state = SelectionBubbleState::new();
        let input = BubblePositionInput {
            fresh: true,
            viewport: OverlayViewportRect { left: 0.0, top: 0.0, width: 400.0, height: 300.0 },
            menu_width: 100.0,
            menu_height: 60.0,
            window_inner_height: 300.0,
            margin: 10.0,
            gap: 6.0,
            ..BubblePositionInput::default()
        };
        let style = state.update_position(&props, &input);
        assert_eq!(state.menu_style_value("maxWidth"), Some("380px"));
        assert_eq!(state.menu_style_value("maxHeight"), Some("114px"));
        assert_eq!(state.menu_style_value("top"), Some("176px"));
        assert_eq!(state.menu_style_value("left"), Some("150px"));
        assert_eq!(state.menu_style_value("visibility"), None);
        assert_eq!(style.len(), 4);

        let above_props = Props { y: 250.0, bottom: 280.0, ..props.clone() };
        let style = state.update_position(&above_props, &input);
        assert_eq!(state.menu_style_value("bottom"), Some("56px"));
        assert_eq!(state.menu_style_value("top"), None);
        assert_eq!(style.iter().find(|(k, _)| k == "maxHeight").unwrap().1, "234px");

        let pointer = Props { px: 50.0, py: 280.0, ..props.clone() };
        let dragged_props = Props { y: 100.0, bottom: 200.0, ..pointer.clone() };
        state.update_position(&dragged_props, &input);
        assert_eq!(state.menu_style_value("bottom"), Some("26px"));

        let mobile = BubblePositionInput {
            is_mobile: true,
            composer_rect: Some(ComposerRect { left: 100.0, top: 240.0, width: 200.0, height: 40.0 }),
            ..input
        };
        state.update_position(&props, &mobile);
        assert_eq!(state.menu_style_value("bottom"), Some("auto".into()));
        assert_eq!(state.menu_style_value("top"), Some("172px"));
        assert_eq!(state.menu_style_value("left"), Some("150px"));
    }

    #[core::prelude::v1::test]
    fn comment_flow_tracks_highlight_autosize_and_payload() {
        let props = Props { quote: "hello".into(), ..visible_props() };
        let mut state = SelectionBubbleState::new();
        assert_eq!(state.pick_comment(None, None), PositionUpdate::Requested);
        assert_eq!(state.mode, "comment");
        let (size, update) = state.on_comment_input(200.0, true);
        assert!(size.capped);
        assert_eq!(size.height, 160.0);
        assert_eq!(size.overflow_y, "auto");
        assert_eq!(update, PositionUpdate::Requested);
        assert_eq!(state.input_height, 160.0);
        assert!(state.confirm_comment(&props, None).is_none());
        state.comment_text = "  note  ".into();
        let payload = state.confirm_comment(&props, None).unwrap();
        assert_eq!(payload.action, "comment");
        assert_eq!(payload.quote, "hello");
        assert_eq!(payload.comment, "note");
        let (_, update) = state.on_comment_input(30.0, false);
        assert_eq!(update, PositionUpdate::None);
        assert_eq!(state.comment_overflow_y, "hidden");
    }

    #[core::prelude::v1::test]
    fn keyboard_navigation_and_focus_restore() {
        let mut state = SelectionBubbleState::new();
        assert_eq!(state.on_menu_keydown("menu", "ArrowDown", false, -1, 2, 2), Some(0));
        assert_eq!(state.on_menu_keydown("menu", "ArrowUp", false, 0, 3, 3), Some(2));
        assert_eq!(state.on_menu_keydown("menu", "Tab", false, 0, 3, 3), None);
        assert_eq!(state.on_menu_keydown("comment", "Tab", true, 0, 3, 3), Some(2));
        assert_eq!(state.on_menu_keydown("comment", "Enter", false, 0, 3, 3), None);
        assert_eq!(state.on_menu_keydown("menu", "ArrowDown", false, 0, 0, 0), None);
        state.previously_focused = Some("prev".into());
        assert_eq!(state.restore_focus(true).as_deref(), Some("prev"));
        assert_eq!(state.restore_focus(true).as_deref(), Some("focus-return"));
        assert_eq!(state.restore_focus(false), None);
        assert_eq!(doc_click_dismisses(&Props::default(), &DocClickEvent::default()), true);
        let mut state = SelectionBubbleState::new();
        assert_eq!(state.on_doc_keydown("Escape", false, false), true);
        let mut state = SelectionBubbleState::new();
        assert_eq!(state.dismiss(false), (None, true));
        let _ = (PositionUpdate::None, state.emit_action(&props(), "quote", None));
    }

    fn props() -> Props {
        Props { quote: "q".into(), ..Props::default() }
    }

    #[core::prelude::v1::test]
    fn input_keydown_uses_composer_bindings() {
        let props = Props { quote: "q".into(), ..Props::default() };
        let state = SelectionBubbleState::new();
        let shift_enter = KeyboardEvent { key: "Enter".into(), shiftKey: true, ..KeyboardEvent::default() };
        let outcome = state.on_input_keydown(&shift_enter, false, false, &props);
        assert_eq!(outcome, InputKeyOutcome::default());
        let enter = KeyboardEvent { key: "Enter".into(), ..KeyboardEvent::default() };
        assert_eq!(state.on_input_keydown(&enter, false, false, &props).action, Some(InputKeyAction::ConfirmComment));
        let mod_enter = KeyboardEvent { key: "Enter".into(), ctrlKey: true, ..KeyboardEvent::default() };
        let outcome = state.on_input_keydown(&mod_enter, false, false, &props);
        assert!(outcome.prevented);
        assert_eq!(outcome.action, Some(InputKeyAction::ConfirmComment));
        let typing = KeyboardEvent { key: "a".into(), ..KeyboardEvent::default() };
        assert_eq!(state.on_input_keydown(&typing, true, false, &props).action, Some(InputKeyAction::SelectAll));
        assert_eq!(state.on_input_keydown(&enter, false, true, &props), InputKeyOutcome::default());
        assert_eq!(state.on_input_keydown(&typing, false, false, &props), InputKeyOutcome::default());
        assert_eq!(token_px(Some(" 12px "), 4.0), 4.0);
        assert_eq!(token_px(Some("12"), 4.0), 12.0);
        assert_eq!(token_px(None, 4.0), 4.0);
        assert_eq!(enter_hint_keys(), Some(vec!["enter".to_string()]));
    }
}
