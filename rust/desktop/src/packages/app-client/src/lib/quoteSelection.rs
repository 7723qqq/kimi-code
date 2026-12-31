//! Port of `packages/app-client/src/lib/quoteSelection.ts` (325 lines).
//!
//! Pure overlay/quote helpers plus DOM-facing selection ownership, anchor and
//! source-capture algorithms driven through an injectable [`QuoteSelectionDom`].
#![allow(
    dead_code,
    unused_imports,
    unused_variables,
    non_snake_case,
    non_upper_case_globals
)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/lib/quoteSelection.ts";
pub const TS_LINES: usize = 325;

pub const TS_FUNCTIONS: &[&str] = &[
    "sharedQuoteContainer",
    "selectionOwnedByRoot",
    "isContextClick",
    "selectionHitByPointer",
    "selectionQuoteAnchor",
    "clampOverlayAxis",
    "constrainOverlayViewport",
    "captureQuoteSource",
    "nextMenuIndex",
    "partitionPendingQuotes",
    "sweepPendingQuotes",
    "buildQuoteLines",
    "buildQuoteBlock",
    "buildQuotePrompt",
    "rewriteQuoteLinks",
    "rewriteInlineLinksForSubmit",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SelectionActionPayload", "interface"),
    ("SelectionQuoteAnchor", "interface"),
    ("OverlayViewportRect", "interface"),
    ("OverlayBoundaryRect", "interface"),
    ("SelectionActionKind", "type"),
    ("TRANSCRIPT_QUOTE_CONTAINER", "const"),
    ("PANEL_QUOTE_CONTAINER", "const"),
    ("sharedQuoteContainer", "function"),
    ("selectionOwnedByRoot", "function"),
    ("isContextClick", "function"),
    ("selectionHitByPointer", "function"),
    ("selectionQuoteAnchor", "function"),
    ("clampOverlayAxis", "function"),
    ("constrainOverlayViewport", "function"),
    ("captureQuoteSource", "function"),
    ("nextMenuIndex", "function"),
    ("partitionPendingQuotes", "function"),
    ("sweepPendingQuotes", "function"),
    ("buildQuoteLines", "function"),
    ("buildQuoteBlock", "function"),
    ("buildQuotePrompt", "function"),
    ("rewriteQuoteLinks", "function"),
    ("rewriteInlineLinksForSubmit", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionActionPayload {
    pub action: SelectionActionKind,
    pub quote: String,
    pub comment: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionQuoteAnchor {
    pub x: f64,
    pub y: f64,
    pub bottom: f64,
    pub quote: String,
    pub px: f64,
    pub py: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayViewportRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayBoundaryRect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}
pub type SelectionActionKind = String;
pub const SELECTION_ACTION_KIND_VALUES: &[&str] = &["comment", "quote"];
pub const TRANSCRIPT_QUOTE_CONTAINER: &str = ".a-msg .msg";
pub const PANEL_QUOTE_CONTAINER: &str =
    ".file-preview .fp-body, .changes-pane .dv-lines-wrap, .td .td-body";

pub use crate::packages::app_composer::src::model::quote_blocks::selection_quote_enabled;

pub fn clamp_overlay_axis(pos: f64, extent: f64, viewport: f64, margin: f64, offset: f64) -> f64 {
    pos.max(offset + margin)
        .min((offset + margin).max(offset + viewport - extent - margin))
}

pub fn constrain_overlay_viewport(
    viewport: OverlayViewportRect,
    boundary: Option<&OverlayBoundaryRect>,
) -> OverlayViewportRect {
    let Some(boundary) = boundary else {
        return viewport;
    };
    let right = (viewport.left + viewport.width).min(boundary.right);
    let bottom = (viewport.top + viewport.height).min(boundary.bottom);
    let left = viewport.left.max(boundary.left);
    let top = viewport.top.max(boundary.top);
    OverlayViewportRect {
        left,
        top,
        width: (right - left).max(0.0),
        height: (bottom - top).max(0.0),
    }
}

pub fn next_menu_index(current: i64, delta: i64, count: i64) -> i64 {
    if count <= 0 {
        return -1;
    }
    if current < 0 {
        return if delta == 1 { 0 } else { count - 1 };
    }
    (current + delta + count).rem_euclid(count)
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingQuotePartition<T> {
    pub replay: Vec<T>,
    pub dropped: Vec<T>,
}

impl<T> Default for PendingQuotePartition<T> {
    fn default() -> Self {
        Self {
            replay: Vec::new(),
            dropped: Vec::new(),
        }
    }
}

pub fn partition_pending_quotes<T: Clone>(
    items: &[T],
    session_id: impl Fn(&T) -> Option<&str>,
    active_session_id: Option<&str>,
) -> PendingQuotePartition<T> {
    let mut partition = PendingQuotePartition::default();
    for item in items {
        match session_id(item) {
            Some(id) if !id.is_empty() && Some(id) != active_session_id => {
                partition.dropped.push(item.clone())
            }
            _ => partition.replay.push(item.clone()),
        }
    }
    partition
}

pub fn sweep_pending_quotes<T: Clone>(
    items: &[T],
    session_id: impl Fn(&T) -> Option<&str>,
    active_session_id: Option<&str>,
    replay: impl Fn(&T) -> bool,
) -> Vec<T> {
    partition_pending_quotes(items, session_id, active_session_id)
        .replay
        .into_iter()
        .filter(|item| !replay(item))
        .collect()
}

pub fn build_quote_lines(quote: &str) -> String {
    quote
        .split('\n')
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn build_quote_block(quote: &str) -> String {
    format!("{}\n\n", build_quote_lines(quote))
}

pub fn build_quote_prompt(quote: &str, comment: Option<&str>) -> String {
    format!(
        "{}{}",
        build_quote_block(quote),
        comment.map(str::trim).unwrap_or("")
    )
}

pub fn rewrite_quote_links(text: &str) -> String {
    let matches = crate::packages::app_composer::src::model::inlineLinks::parse_quote_links(text);
    if matches.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    let mut cursor = 0usize;
    let append_raw_text = |out: &mut String, segment: &str| {
        if !segment.chars().any(|ch| !ch.is_whitespace()) {
            out.push_str(segment);
            return;
        }
        if !out.is_empty() {
            let trimmed = strip_trailing_newlines(out, 2);
            *out = format!("{trimmed}\n\n\n");
            out.push_str(segment.trim_start_matches('\n'));
            return;
        }
        out.push_str(segment);
    };
    for matched in matches {
        let segment = &text[cursor..matched.start];
        append_raw_text(&mut out, segment);
        cursor = matched.end;
        if text[cursor..].starts_with(' ') {
            cursor += 1;
        }
        if !out.is_empty() && !out.ends_with("\n\n") {
            let trimmed = out.trim_end_matches([' ', '\n']);
            out = format!("{trimmed}\n\n");
        }
        let source = matched
            .attrs
            .get("source")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if !source.is_empty() {
            out.push_str(&format!("from: {}\n", encode_quote_source_header(source)));
        }
        let quote_text = matched
            .attrs
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let comment = matched
            .attrs
            .get("comment")
            .and_then(serde_json::Value::as_str)
            .filter(|c| !c.is_empty());
        out.push_str(&build_quote_prompt(quote_text, comment));
    }
    let tail = &text[cursor..];
    append_raw_text(&mut out, tail);
    out
}

fn strip_trailing_newlines(value: &str, max: usize) -> &str {
    let mut end = value.len();
    let mut removed = 0;
    while removed < max && end > 0 && value.as_bytes()[end - 1] == b'\n' {
        end -= 1;
        removed += 1;
    }
    &value[..end]
}

pub fn encode_quote_source_header(source: &str) -> String {
    source
        .replace('%', "%25")
        .replace('\n', "%0A")
        .replace('\r', "%0D")
}

pub fn rewrite_inline_links_for_submit(text: &str) -> String {
    crate::packages::app_composer::src::model::inlineLinks::expand_pasted_text_links(
        &rewrite_quote_links(text),
    )
}

pub type NodeId = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DomRect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuoteRange {
    pub start_container: NodeId,
    pub start_offset: usize,
    pub end_container: NodeId,
    pub end_offset: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuoteSelection {
    pub is_collapsed: bool,
    pub range_count: usize,
    pub ranges: Vec<QuoteRange>,
    pub text: String,
    /// Shadow-composed ranges returned by `Selection.getComposedRanges`.
    pub composed_ranges: Vec<QuoteRange>,
}

impl QuoteSelection {
    fn primary_range(&self) -> Option<QuoteRange> {
        if self.is_collapsed || self.range_count == 0 {
            None
        } else {
            self.ranges.first().copied()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuotePointerEvent {
    pub button: i64,
    pub ctrl_key: bool,
    pub client_x: f64,
    pub client_y: f64,
    pub composed_path: Vec<NodeId>,
}

/// DOM operations needed by the selection-quote helpers.
pub trait QuoteSelectionDom {
    fn node_type(&self, node: NodeId) -> u8;
    fn parent_element(&self, node: NodeId) -> Option<NodeId>;
    fn parent_node(&self, node: NodeId) -> Option<NodeId>;
    fn root_node(&self, node: NodeId) -> NodeId;
    fn shadow_host(&self, node: NodeId) -> Option<NodeId>;
    fn is_shadow_root(&self, node: NodeId) -> bool;
    fn closest(&self, node: NodeId, selector: &str) -> Option<NodeId>;
    fn tag_name(&self, node: NodeId) -> String;
    fn class_contains(&self, node: NodeId, class_name: &str) -> bool;
    fn get_attribute(&self, node: NodeId, name: &str) -> Option<String>;
    fn child_count(&self, node: NodeId) -> usize;
    fn prev_sibling(&self, node: NodeId) -> Option<NodeId>;
    fn next_sibling(&self, node: NodeId) -> Option<NodeId>;
    fn node_value(&self, node: NodeId) -> String;
    fn computed_style(&self, node: NodeId, property: &str) -> String;
    fn range_rect(&self, range: &QuoteRange) -> DomRect;
    fn range_client_rects(&self, range: &QuoteRange) -> Vec<DomRect>;
    fn intersects_node(&self, range: &QuoteRange, node: NodeId) -> bool;
    fn compare_point(&self, range: &QuoteRange, node: NodeId, offset: usize) -> i32;
    fn text_nodes(&self, root: NodeId) -> Vec<NodeId>;
    fn common_ancestor(&self, range: &QuoteRange) -> NodeId;
}

#[derive(Default)]
pub struct EmptyQuoteSelectionDom;

impl QuoteSelectionDom for EmptyQuoteSelectionDom {
    fn node_type(&self, _node: NodeId) -> u8 { 0 }
    fn parent_element(&self, _node: NodeId) -> Option<NodeId> { None }
    fn parent_node(&self, _node: NodeId) -> Option<NodeId> { None }
    fn root_node(&self, node: NodeId) -> NodeId { node }
    fn shadow_host(&self, _node: NodeId) -> Option<NodeId> { None }
    fn is_shadow_root(&self, _node: NodeId) -> bool { false }
    fn closest(&self, _node: NodeId, _selector: &str) -> Option<NodeId> { None }
    fn tag_name(&self, _node: NodeId) -> String { String::new() }
    fn class_contains(&self, _node: NodeId, _class_name: &str) -> bool { false }
    fn get_attribute(&self, _node: NodeId, _name: &str) -> Option<String> { None }
    fn child_count(&self, _node: NodeId) -> usize { 0 }
    fn prev_sibling(&self, _node: NodeId) -> Option<NodeId> { None }
    fn next_sibling(&self, _node: NodeId) -> Option<NodeId> { None }
    fn node_value(&self, _node: NodeId) -> String { String::new() }
    fn computed_style(&self, _node: NodeId, _property: &str) -> String { String::new() }
    fn range_rect(&self, _range: &QuoteRange) -> DomRect {
        DomRect { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0, width: 0.0, height: 0.0 }
    }
    fn range_client_rects(&self, _range: &QuoteRange) -> Vec<DomRect> { Vec::new() }
    fn intersects_node(&self, _range: &QuoteRange, _node: NodeId) -> bool { false }
    fn compare_point(&self, _range: &QuoteRange, _node: NodeId, _offset: usize) -> i32 { 0 }
    fn text_nodes(&self, _root: NodeId) -> Vec<NodeId> { Vec::new() }
    fn common_ancestor(&self, range: &QuoteRange) -> NodeId { range.start_container }
}

fn to_element(dom: &dyn QuoteSelectionDom, node: NodeId) -> Option<NodeId> {
    if dom.node_type(node) == 1 {
        Some(node)
    } else {
        dom.parent_element(node)
    }
}

fn closest_crossing_shadow(
    dom: &dyn QuoteSelectionDom,
    el: NodeId,
    selector: &str,
) -> Option<NodeId> {
    let mut current = Some(el);
    while let Some(node) = current {
        if let Some(hit) = dom.closest(node, selector) {
            return Some(hit);
        }
        current = dom.shadow_host(node);
    }
    None
}

pub fn sharedQuoteContainer(
    dom: &dyn QuoteSelectionDom,
    start: Option<NodeId>,
    end: Option<NodeId>,
    selector: &str,
) -> Option<NodeId> {
    let start_container = closest_crossing_shadow(dom, start?, selector)?;
    let end_container = closest_crossing_shadow(dom, end?, selector)?;
    (end_container == start_container).then_some(start_container)
}

fn reaches_root(dom: &dyn QuoteSelectionDom, el: NodeId, root: NodeId) -> bool {
    let mut current = Some(el);
    while let Some(node) = current {
        if node == root {
            return true;
        }
        if let Some(parent) = dom.parent_element(node) {
            current = Some(parent);
            continue;
        }
        current = dom.shadow_host(node);
    }
    false
}

fn pointer_shadow_range(
    dom: &dyn QuoteSelectionDom,
    sel: &QuoteSelection,
    event: &QuotePointerEvent,
) -> Option<QuoteRange> {
    let shadow_roots: Vec<NodeId> = event
        .composed_path
        .iter()
        .copied()
        .filter(|node| dom.is_shadow_root(*node))
        .collect();
    if shadow_roots.is_empty() {
        return None;
    }
    let composed = sel.composed_ranges.first().copied()?;
    if composed.start_container == composed.end_container
        && composed.start_offset == composed.end_offset
    {
        return None;
    }
    let start_root = dom.root_node(composed.start_container);
    if !dom.is_shadow_root(start_root) || dom.root_node(composed.end_container) != start_root {
        return None;
    }
    Some(composed)
}

fn selection_range(
    dom: &dyn QuoteSelectionDom,
    sel: &QuoteSelection,
    event: Option<&QuotePointerEvent>,
) -> Option<QuoteRange> {
    if let Some(event) = event {
        if let Some(range) = pointer_shadow_range(dom, sel, event) {
            return Some(range);
        }
    }
    sel.primary_range()
}

fn ends_at_container_boundary(
    dom: &dyn QuoteSelectionDom,
    range: &QuoteRange,
    container: NodeId,
) -> bool {
    if dom.root_node(container) != dom.root_node(range.end_container) {
        return false;
    }
    let trailing = QuoteRange {
        start_container: container,
        start_offset: dom.child_count(container),
        end_container: range.end_container,
        end_offset: range.end_offset,
    };
    !has_selectable_text(dom, &trailing)
}

fn unselectable(dom: &dyn QuoteSelectionDom, el: Option<NodeId>, stop: NodeId) -> bool {
    let mut current = el;
    while let Some(node) = current {
        let display = dom.computed_style(node, "display");
        let user_select = dom.computed_style(node, "userSelect");
        let webkit_user_select = dom.computed_style(node, "-webkit-user-select");
        if display == "none" || user_select == "none" || webkit_user_select == "none" {
            return true;
        }
        if node == stop {
            break;
        }
        current = dom.parent_element(node);
    }
    false
}

fn has_selectable_text(dom: &dyn QuoteSelectionDom, range: &QuoteRange) -> bool {
    let root = dom.common_ancestor(range);
    let starts_at_text = dom.node_type(root) == 3;
    let nodes: Vec<NodeId> = if starts_at_text {
        vec![root]
    } else {
        dom.text_nodes(root)
    };
    for node in nodes {
        if dom.compare_point(range, node, 0) > 0 {
            break;
        }
        if !dom.intersects_node(range, node) {
            continue;
        }
        let data = dom.node_value(node);
        let data_length = data.encode_utf16().count();
        let from = if node == range.start_container {
            range.start_offset
        } else {
            0
        };
        let to = if node == range.end_container {
            range.end_offset
        } else {
            data_length
        };
        let from = from.min(data_length);
        let to = to.min(data_length);
        let segment = data.encode_utf16().collect::<Vec<_>>();
        let piece = String::from_utf16_lossy(&segment[from.min(to)..to]);
        if !piece.trim().is_empty() && !unselectable(dom, dom.parent_element(node), root) {
            return true;
        }
    }
    false
}

pub fn selectionOwnedByRoot(
    dom: &dyn QuoteSelectionDom,
    sel: Option<&QuoteSelection>,
    root: Option<NodeId>,
    event: Option<&QuotePointerEvent>,
) -> bool {
    let (Some(sel), Some(root)) = (sel, root) else {
        return false;
    };
    let Some(range) = selection_range(dom, sel, event) else {
        return false;
    };
    let Some(start) = to_element(dom, range.start_container) else {
        return false;
    };
    let Some(end) = to_element(dom, range.end_container) else {
        return false;
    };
    reaches_root(dom, start, root)
        && (reaches_root(dom, end, root) || ends_at_container_boundary(dom, &range, root))
}

pub fn isContextClick(event: &QuotePointerEvent) -> bool {
    event.button == 2
        || (event.button == 0
            && event.ctrl_key
            && crate::packages::app_core::src::lib::shortcut_keys::isApplePlatform())
}

pub fn selectionHitByPointer(
    dom: &dyn QuoteSelectionDom,
    sel: Option<&QuoteSelection>,
    event: &QuotePointerEvent,
) -> bool {
    let Some(sel) = sel else {
        return false;
    };
    let Some(range) = selection_range(dom, sel, Some(event)) else {
        return false;
    };
    let tree = dom.root_node(range.start_container);
    let target = event
        .composed_path
        .iter()
        .copied()
        .find(|node| dom.root_node(*node) == tree);
    let Some(target) = target else {
        return false;
    };
    if !dom.intersects_node(&range, target) {
        return false;
    }
    dom.range_client_rects(&range).into_iter().any(|rect| {
        event.client_x >= rect.left
            && event.client_x <= rect.right
            && event.client_y >= rect.top
            && event.client_y <= rect.bottom
    })
}

pub fn selectionQuoteAnchor(
    dom: &dyn QuoteSelectionDom,
    sel: Option<&QuoteSelection>,
    container_selector: &str,
) -> Option<SelectionQuoteAnchor> {
    let sel = sel?;
    if sel.is_collapsed || sel.range_count != 1 {
        return None;
    }
    let raw = sel.text.as_str();
    if raw.trim().is_empty() {
        return None;
    }
    let quote = raw.trim_matches('\n').to_string();
    let mut range = sel.primary_range()?;
    let start = to_element(dom, range.start_container);
    let end = to_element(dom, range.end_container);
    let shared = match (start, end) {
        (Some(start), Some(end)) => {
            sharedQuoteContainer(dom, Some(start), Some(end), container_selector)
        }
        _ => None,
    };
    if shared.is_none() {
        let container = match start {
            Some(start) => sharedQuoteContainer(dom, Some(start), Some(start), container_selector),
            None => None,
        };
        let container = container?;
        if !ends_at_container_boundary(dom, &range, container) {
            return None;
        }
        range.end_container = container;
        range.end_offset = dom.child_count(container);
    }
    let rect = dom.range_rect(&range);
    Some(SelectionQuoteAnchor {
        x: rect.left + rect.width / 2.0,
        y: rect.top,
        bottom: rect.bottom,
        quote,
        px: 0.0,
        py: 0.0,
    })
}

fn parse_js_int_prefix(raw: &str) -> Option<i64> {
    let trimmed = raw.trim_start();
    let (sign, rest) = if let Some(rest) = trimmed.strip_prefix('-') {
        (-1i64, rest)
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        (1i64, rest)
    } else {
        (1i64, trimmed)
    };
    let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i64>().ok().map(|value| sign * value)
}

fn is_row_gutter(dom: &dyn QuoteSelectionDom, node: NodeId) -> bool {
    dom.node_type(node) == 1
        && (dom.class_contains(node, "hl-gutter") || dom.tag_name(node) == "TH")
}

fn at_row_start(dom: &dyn QuoteSelectionDom, row: NodeId, node: NodeId) -> bool {
    let mut current = Some(node);
    while let Some(cur) = current {
        if cur == row {
            break;
        }
        let mut sibling = dom.prev_sibling(cur);
        while let Some(sib) = sibling {
            if !is_row_gutter(dom, sib) {
                break;
            }
            sibling = dom.prev_sibling(sib);
        }
        if sibling.is_some() {
            return false;
        }
        current = dom.parent_node(cur);
    }
    current == Some(row)
}

fn at_row_end(dom: &dyn QuoteSelectionDom, row: NodeId, node: NodeId, offset: usize) -> bool {
    let content_length = if dom.node_type(node) == 3 {
        dom.node_value(node).encode_utf16().count()
    } else if dom.node_type(node) == 1 {
        dom.child_count(node)
    } else {
        0
    };
    if offset != content_length {
        return false;
    }
    let mut current = Some(node);
    while let Some(cur) = current {
        if cur == row {
            break;
        }
        let mut sibling = dom.next_sibling(cur);
        while let Some(sib) = sibling {
            if !is_row_gutter(dom, sib) {
                break;
            }
            sibling = dom.next_sibling(sib);
        }
        if sibling.is_some() {
            return false;
        }
        current = dom.parent_node(cur);
    }
    current == Some(row)
}

pub fn captureQuoteSource(
    dom: &dyn QuoteSelectionDom,
    sel: Option<&QuoteSelection>,
    path: &str,
) -> Option<String> {
    let sel = sel?;
    if path.is_empty() || sel.is_collapsed || sel.range_count != 1 {
        return None;
    }
    let range = sel.primary_range()?;
    let line_of = |node: NodeId| -> Option<(i64, NodeId)> {
        let el = to_element(dom, node)?;
        let row = closest_crossing_shadow(dom, el, "[data-line]")?;
        if closest_crossing_shadow(dom, row, "[data-quote-display-lines]").is_some() {
            return None;
        }
        let attr = dom.get_attribute(row, "data-line").unwrap_or_default();
        let n = parse_js_int_prefix(&attr)?;
        Some((n, row))
    };
    let a = line_of(range.start_container);
    let b = line_of(range.end_container);
    let (Some(a), Some(b)) = (a, b) else {
        return Some(path.to_string());
    };
    let (start, end) = if a.0 <= b.0 { (a.0, b.0) } else { (b.0, a.0) };
    let adjusted_end =
        if range.end_offset == 0 && end > start && at_row_start(dom, b.1, range.end_container) {
            end - 1
        } else {
            end
        };
    let adjusted_start = if at_row_end(dom, a.1, range.start_container, range.start_offset)
        && start < adjusted_end
    {
        start + 1
    } else {
        start
    };
    Some(if adjusted_start == adjusted_end {
        format!("{path}:L{adjusted_start}")
    } else {
        format!("{path}:L{adjusted_start}-L{adjusted_end}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn clamps_axes_and_constrains_viewports() {
        assert_eq!(clamp_overlay_axis(50.0, 100.0, 400.0, 8.0, 0.0), 50.0);
        assert_eq!(clamp_overlay_axis(-10.0, 100.0, 400.0, 8.0, 0.0), 8.0);
        assert_eq!(clamp_overlay_axis(500.0, 100.0, 400.0, 8.0, 0.0), 292.0);
        // A viewport smaller than the extent collapses to the margin.
        assert_eq!(clamp_overlay_axis(500.0, 600.0, 400.0, 8.0, 0.0), 8.0);
        assert_eq!(clamp_overlay_axis(10.0, 100.0, 400.0, 8.0, 100.0), 108.0);

        let viewport = OverlayViewportRect {
            left: 10.0,
            top: 10.0,
            width: 200.0,
            height: 100.0,
        };
        assert_eq!(constrain_overlay_viewport(viewport.clone(), None), viewport);
        let boundary = OverlayBoundaryRect {
            left: 50.0,
            top: 0.0,
            right: 150.0,
            bottom: 60.0,
        };
        assert_eq!(
            constrain_overlay_viewport(viewport.clone(), Some(&boundary)),
            OverlayViewportRect {
                left: 50.0,
                top: 10.0,
                width: 100.0,
                height: 50.0
            }
        );
        let outside = OverlayBoundaryRect {
            left: 400.0,
            top: 400.0,
            right: 500.0,
            bottom: 500.0,
        };
        let constrained = constrain_overlay_viewport(viewport, Some(&outside));
        assert_eq!((constrained.width, constrained.height), (0.0, 0.0));
    }

    #[core::prelude::v1::test]
    fn cycles_menu_indices() {
        assert_eq!(next_menu_index(0, 1, 3), 1);
        assert_eq!(next_menu_index(2, 1, 3), 0);
        assert_eq!(next_menu_index(0, -1, 3), 2);
        assert_eq!(next_menu_index(-1, 1, 3), 0);
        assert_eq!(next_menu_index(-1, -1, 3), 2);
        assert_eq!(next_menu_index(0, 1, 0), -1);
    }

    #[core::prelude::v1::test]
    fn partitions_and_sweeps_pending_quotes() {
        let items = vec![(Some("a"), 1), (Some("b"), 2), (None, 3), (Some("a"), 4)];
        let partition = partition_pending_quotes(&items, |item| item.0, Some("a"));
        assert_eq!(
            partition.replay,
            vec![(Some("a"), 1), (None, 3), (Some("a"), 4)]
        );
        assert_eq!(partition.dropped, vec![(Some("b"), 2)]);
        let remaining =
            sweep_pending_quotes(&items, |item| item.0, Some("a"), |item| item.1 % 2 == 1);
        assert_eq!(remaining, vec![(Some("a"), 4)]);
    }

    #[core::prelude::v1::test]
    fn builds_quote_prompts() {
        assert_eq!(build_quote_lines("a\nb"), "> a\n> b");
        assert_eq!(build_quote_block("a"), "> a\n\n");
        assert_eq!(
            build_quote_prompt("a\nb", Some("  why  ")),
            "> a\n> b\n\nwhy"
        );
        assert_eq!(build_quote_prompt("a", None), "> a\n\n");
        assert_eq!(encode_quote_source_header("a%\nb"), "a%25%0Ab");
    }

    #[core::prelude::v1::test]
    fn rewrites_quote_links_into_quote_blocks() {
        let quoted = format!(
            "[q](kimi-code-composer://quote/{}?source=s1&comment=c1)",
            crate::packages::app_composer::src::model::wire_codec::encode_wire_component(
                "hello world"
            )
        );
        let text = format!("intro {quoted} tail");
        let rewritten = rewrite_quote_links(&text);
        eprintln!("REWRITTEN=[{}]", rewritten.replace('\n', "\\n"));
        assert!(rewritten.contains("intro"), "REWRITTEN=[{rewritten}]");
        assert!(rewritten.ends_with("tail"));
        assert_eq!(rewrite_quote_links("plain text"), "plain text");
        // Pasted-text expansion happens last.
        let pasted = format!("[x](kimi-code-composer://pasted-text/abc)");
        assert_eq!(rewrite_inline_links_for_submit(&pasted), "abc");
    }

    struct MockDom {
        node_type: std::collections::HashMap<NodeId, u8>,
        parent_element: std::collections::HashMap<NodeId, NodeId>,
        parent_node: std::collections::HashMap<NodeId, NodeId>,
        root: std::collections::HashMap<NodeId, NodeId>,
        shadow_host: std::collections::HashMap<NodeId, NodeId>,
        shadow_roots: std::collections::HashSet<NodeId>,
        closest: std::collections::HashMap<(NodeId, String), NodeId>,
        tags: std::collections::HashMap<NodeId, String>,
        classes: std::collections::HashMap<NodeId, Vec<String>>,
        attrs: std::collections::HashMap<(NodeId, String), String>,
        children: std::collections::HashMap<NodeId, Vec<NodeId>>,
        values: std::collections::HashMap<NodeId, String>,
        styles: std::collections::HashMap<(NodeId, String), String>,
        rect: DomRect,
    }

    impl Default for MockDom {
        fn default() -> Self {
            Self {
                node_type: Default::default(),
                parent_element: Default::default(),
                parent_node: Default::default(),
                root: Default::default(),
                shadow_host: Default::default(),
                shadow_roots: Default::default(),
                closest: Default::default(),
                tags: Default::default(),
                classes: Default::default(),
                attrs: Default::default(),
                children: Default::default(),
                values: Default::default(),
                styles: Default::default(),
                rect: DomRect {
                    left: 10.0,
                    top: 20.0,
                    right: 110.0,
                    bottom: 50.0,
                    width: 100.0,
                    height: 30.0,
                },
            }
        }
    }

    impl MockDom {
        fn add(&mut self, id: NodeId, node_type: u8, parent: Option<NodeId>) {
            self.node_type.insert(id, node_type);
            self.root.insert(id, 1);
            if let Some(parent) = parent {
                self.parent_node.insert(id, parent);
                self.children.entry(parent).or_default().push(id);
                if self.node_type.get(&parent) == Some(&1) {
                    self.parent_element.insert(id, parent);
                }
            }
        }
        fn map_root(&mut self, node: NodeId, root: NodeId) {
            self.root.insert(node, root);
        }
    }

    impl QuoteSelectionDom for MockDom {
        fn node_type(&self, node: NodeId) -> u8 {
            *self.node_type.get(&node).unwrap_or(&0)
        }
        fn parent_element(&self, node: NodeId) -> Option<NodeId> {
            self.parent_element.get(&node).copied()
        }
        fn parent_node(&self, node: NodeId) -> Option<NodeId> {
            self.parent_node.get(&node).copied()
        }
        fn root_node(&self, node: NodeId) -> NodeId {
            *self.root.get(&node).unwrap_or(&node)
        }
        fn shadow_host(&self, node: NodeId) -> Option<NodeId> {
            self.shadow_host.get(&node).copied()
        }
        fn is_shadow_root(&self, node: NodeId) -> bool {
            self.shadow_roots.contains(&node)
        }
        fn closest(&self, node: NodeId, selector: &str) -> Option<NodeId> {
            self.closest.get(&(node, selector.to_string())).copied()
        }
        fn tag_name(&self, node: NodeId) -> String {
            self.tags.get(&node).cloned().unwrap_or_default()
        }
        fn class_contains(&self, node: NodeId, class_name: &str) -> bool {
            self.classes
                .get(&node)
                .map(|c| c.iter().any(|x| x == class_name))
                .unwrap_or(false)
        }
        fn get_attribute(&self, node: NodeId, name: &str) -> Option<String> {
            self.attrs.get(&(node, name.to_string())).cloned()
        }
        fn child_count(&self, node: NodeId) -> usize {
            self.children.get(&node).map(Vec::len).unwrap_or(0)
        }
        fn prev_sibling(&self, node: NodeId) -> Option<NodeId> {
            let parent = self.parent_node.get(&node)?;
            let siblings = self.children.get(parent)?;
            let index = siblings.iter().position(|x| *x == node)?;
            if index == 0 {
                None
            } else {
                Some(siblings[index - 1])
            }
        }
        fn next_sibling(&self, node: NodeId) -> Option<NodeId> {
            let parent = self.parent_node.get(&node)?;
            let siblings = self.children.get(parent)?;
            let index = siblings.iter().position(|x| *x == node)?;
            siblings.get(index + 1).copied()
        }
        fn node_value(&self, node: NodeId) -> String {
            self.values.get(&node).cloned().unwrap_or_default()
        }
        fn computed_style(&self, node: NodeId, property: &str) -> String {
            self.styles
                .get(&(node, property.to_string()))
                .cloned()
                .unwrap_or_default()
        }
        fn range_rect(&self, _range: &QuoteRange) -> DomRect {
            self.rect
        }
        fn range_client_rects(&self, _range: &QuoteRange) -> Vec<DomRect> {
            vec![self.rect]
        }
        fn intersects_node(&self, range: &QuoteRange, node: NodeId) -> bool {
            node == range.start_container || node == range.end_container
        }
        fn compare_point(&self, range: &QuoteRange, node: NodeId, offset: usize) -> i32 {
            if node == range.end_container {
                if offset < range.end_offset {
                    -1
                } else if offset > range.end_offset {
                    1
                } else {
                    0
                }
            } else {
                -1
            }
        }
        fn text_nodes(&self, root: NodeId) -> Vec<NodeId> {
            let mut out = Vec::new();
            if let Some(children) = self.children.get(&root) {
                for child in children {
                    if self.node_type(*child) == 3 {
                        out.push(*child);
                    } else {
                        out.extend(self.text_nodes(*child));
                    }
                }
            }
            out
        }
        fn common_ancestor(&self, range: &QuoteRange) -> NodeId {
            if range.start_container == range.end_container {
                range.start_container
            } else {
                range.start_container
            }
        }
    }

    fn selection(range: QuoteRange, text: &str) -> QuoteSelection {
        QuoteSelection {
            is_collapsed: false,
            range_count: 1,
            ranges: vec![range],
            text: text.to_string(),
            composed_ranges: vec![],
        }
    }

    #[core::prelude::v1::test]
    fn shared_container_ownership_anchor_and_pointer_hit() {
        let mut dom = MockDom::default();
        dom.add(1, 9, None);
        dom.add(10, 1, Some(1));
        dom.add(11, 3, Some(10));
        dom.values.insert(11, "hello world".into());
        dom.closest.insert((10, ".a-msg .msg".into()), 10);
        dom.closest.insert((11, ".a-msg .msg".into()), 10);
        // Shadow DOM node reaches `.msg` through its shadow host 10.
        dom.add(2, 9, None);
        dom.map_root(2, 2);
        dom.shadow_roots.insert(2);
        dom.add(20, 1, Some(2));
        dom.map_root(20, 2);
        dom.shadow_host.insert(20, 10);
        dom.closest.insert((10, ".a-msg .msg".into()), 10);

        assert_eq!(
            sharedQuoteContainer(&dom, Some(11), Some(20), ".a-msg .msg"),
            Some(10)
        );
        assert_eq!(
            sharedQuoteContainer(&dom, Some(11), None, ".a-msg .msg"),
            None
        );
        assert_eq!(
            sharedQuoteContainer(&dom, None, Some(11), ".a-msg .msg"),
            None
        );

        let range = QuoteRange {
            start_container: 11,
            start_offset: 0,
            end_container: 11,
            end_offset: 5,
        };
        let sel = selection(range, "hello");
        assert!(selectionOwnedByRoot(&dom, Some(&sel), Some(10), None));
        assert!(!selectionOwnedByRoot(&dom, None, Some(10), None));
        assert!(!selectionOwnedByRoot(&dom, Some(&sel), None, None));
        assert!(!selectionOwnedByRoot(&dom, Some(&sel), Some(99), None));

        let anchor = selectionQuoteAnchor(&dom, Some(&sel), ".a-msg .msg").unwrap();
        assert_eq!(anchor.quote, "hello");
        assert_eq!((anchor.x, anchor.y, anchor.bottom), (60.0, 20.0, 50.0));
        let collapsed = QuoteSelection {
            is_collapsed: true,
            range_count: 1,
            text: "hello".into(),
            ranges: vec![range],
            composed_ranges: vec![],
        };
        assert!(selectionQuoteAnchor(&dom, Some(&collapsed), ".a-msg .msg").is_none());
        let blank = selection(range, "   ");
        assert!(selectionQuoteAnchor(&dom, Some(&blank), ".a-msg .msg").is_none());
        let trimmed = selection(range, "\n\nhi\n\n");
        assert_eq!(
            selectionQuoteAnchor(&dom, Some(&trimmed), ".a-msg .msg")
                .unwrap()
                .quote,
            "hi"
        );

        let hit_event = QuotePointerEvent {
            button: 2,
            ctrl_key: false,
            client_x: 50.0,
            client_y: 30.0,
            composed_path: vec![11],
        };
        assert!(isContextClick(&hit_event));
        assert!(selectionHitByPointer(&dom, Some(&sel), &hit_event));
        let miss = QuotePointerEvent {
            client_x: 500.0,
            ..hit_event.clone()
        };
        assert!(!selectionHitByPointer(&dom, Some(&sel), &miss));
        let outside_target = QuotePointerEvent {
            composed_path: vec![10],
            ..hit_event.clone()
        };
        assert!(!selectionHitByPointer(&dom, Some(&sel), &outside_target));
    }

    #[core::prelude::v1::test]
    fn capture_quote_source_lines_and_adjustments() {
        let mut dom = MockDom::default();
        dom.add(1, 9, None);
        dom.add(50, 1, Some(1));
        for (row, line, text_node, text) in [(30u64, "10", 31u64, "abc"), (40, "20", 41, "def")] {
            dom.add(row, 1, Some(50));
            dom.add(text_node, 3, Some(row));
            dom.attrs.insert((row, "data-line".into()), line.into());
            dom.values.insert(text_node, text.into());
        }
        dom.closest.insert((30, "[data-line]".into()), 30);
        dom.closest.insert((31, "[data-line]".into()), 30);
        dom.closest.insert((40, "[data-line]".into()), 40);
        dom.closest.insert((41, "[data-line]".into()), 40);

        let range = QuoteRange {
            start_container: 31,
            start_offset: 1,
            end_container: 41,
            end_offset: 2,
        };
        let sel = selection(range, "bcde");
        assert_eq!(
            captureQuoteSource(&dom, Some(&sel), "src/a.ts").as_deref(),
            Some("src/a.ts:L10-L20")
        );
        // End offset 0 at row start pulls the end line back by one.
        let range = QuoteRange {
            start_container: 31,
            start_offset: 1,
            end_container: 41,
            end_offset: 0,
        };
        assert_eq!(
            captureQuoteSource(&dom, Some(&selection(range, "x")), "src/a.ts").as_deref(),
            Some("src/a.ts:L10-L19")
        );
        // Start at the row end advances the start line by one.
        let range = QuoteRange {
            start_container: 31,
            start_offset: 3,
            end_container: 41,
            end_offset: 2,
        };
        assert_eq!(
            captureQuoteSource(&dom, Some(&selection(range, "x")), "src/a.ts").as_deref(),
            Some("src/a.ts:L11-L20")
        );
        // Same line collapses to a single L marker.
        let range = QuoteRange {
            start_container: 31,
            start_offset: 0,
            end_container: 31,
            end_offset: 1,
        };
        assert_eq!(
            captureQuoteSource(&dom, Some(&selection(range, "x")), "src/a.ts").as_deref(),
            Some("src/a.ts:L10")
        );
        // Missing path or line metadata falls back / rejects.
        assert_eq!(
            captureQuoteSource(&dom, Some(&selection(range, "x")), ""),
            None
        );
        let outside = QuoteRange {
            start_container: 1,
            start_offset: 0,
            end_container: 1,
            end_offset: 0,
        };
        assert_eq!(
            captureQuoteSource(&dom, Some(&selection(outside, "x")), "src/a.ts").as_deref(),
            Some("src/a.ts")
        );
        // Quoted-display lines are excluded from source capture.
        dom.add(60, 1, Some(50));
        dom.closest
            .insert((60, "[data-quote-display-lines]".into()), 60);
        dom.closest
            .insert((40, "[data-quote-display-lines]".into()), 60);
        let range = QuoteRange {
            start_container: 31,
            start_offset: 1,
            end_container: 41,
            end_offset: 2,
        };
        assert_eq!(
            captureQuoteSource(&dom, Some(&selection(range, "x")), "src/a.ts").as_deref(),
            Some("src/a.ts")
        );
    }
}
