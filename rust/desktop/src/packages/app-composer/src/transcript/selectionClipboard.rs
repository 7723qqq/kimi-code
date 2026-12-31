//! Port of `packages/app-composer/src/transcript/selectionClipboard.ts` (125 lines).
//!
//! `renderedComposerSlice` walks a live DOM fragment and `composerSelectionRange`
//! reads a live Selection, so both keep their decision logic here over small
//! host traits (`ComposerFragmentDom`, `ComposerSelectionDom`) that a webview
//! implements. `copyComposerSlice` and `copyComposerSnapshot` are pure and
//! reuse the slice / clipboard model from `features/attachment/clipboard.rs`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

use crate::prelude::*;

use crate::packages::app_composer::src::features::attachment::clipboard::{
    build_composer_clipboard_copy, fragment_from_array, message_copy_entry_for,
    message_copy_target_for, BrowserReferenceInventoryState, ComposerClipboardCopy,
    MessageCopyTarget, SliceJson, SliceNode,
};
use crate::packages::app_composer::src::features::attachment::entry::AttachmentEntry;
use crate::packages::app_composer::src::features::link::url::{
    is_link_kind, parse_http_url, LinkAttrs, MAX_LINK_LABEL_LENGTH,
};
use crate::packages::app_composer::src::model::snapshot::{
    composer_snapshot_document, ComposerDocumentSnapshot,
};

pub const TS_SOURCE: &str = "packages/app-composer/src/transcript/selectionClipboard.ts";
pub const TS_LINES: usize = 125;

pub const TS_FUNCTIONS: &[&str] = &["renderedComposerSlice", "copyComposerSlice", "copyComposerSnapshot", "composerSelectionRange"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("renderedComposerSlice", "function"),
    ("copyComposerSlice", "function"),
    ("copyComposerSnapshot", "function"),
    ("composerSelectionRange", "function"),
];

/// Selector `composerSelectionRange` grows a selection to.
pub const PILL_SELECTOR: &str = ".quote-pill, .mention-pill, .attachment-pill";

/// Selector the rendered `q-sep` separator must sit between.
pub const QUOTE_OR_COMMENT_SELECTOR: &str = ".quote-pill, [data-attachment-comment]";

/// `Node.ELEMENT_NODE`.
pub const ELEMENT_NODE: u16 = 1;
/// `Node.TEXT_NODE`.
pub const TEXT_NODE: u16 = 3;
/// `Node.DOCUMENT_FRAGMENT_NODE`.
pub const DOCUMENT_FRAGMENT_NODE: u16 = 11;

/// Opaque host id for one DOM node.
pub type DomNodeId = usize;

// ---------------------------------------------------------------------------
// Rendered fragment -> composer slice
// ---------------------------------------------------------------------------

/// The read-only DOM surface `renderedComposerSlice` uses on a DocumentFragment.
///
/// Every method mirrors one DOM API: `nodeType`, `textContent`, `childNodes`,
/// `classList.contains`, `getAttribute`, `tagName`, `querySelector`,
/// `previousSibling`, `nextSibling` and `Element.matches`.
pub trait ComposerFragmentDom {
    fn node_type(&self, node: DomNodeId) -> u16;
    fn text_content(&self, node: DomNodeId) -> Option<String>;
    fn child_nodes(&self, node: DomNodeId) -> Vec<DomNodeId>;
    fn class_contains(&self, node: DomNodeId, class_name: &str) -> bool;
    fn get_attribute(&self, node: DomNodeId, name: &str) -> Option<String>;
    fn tag_name(&self, node: DomNodeId) -> String;
    fn query_selector(&self, node: DomNodeId, selector: &str) -> Option<DomNodeId>;
    fn previous_sibling(&self, node: DomNodeId) -> Option<DomNodeId>;
    fn next_sibling(&self, node: DomNodeId) -> Option<DomNodeId>;
    fn matches(&self, node: DomNodeId, selector: &str) -> bool;
}

#[derive(Default)]
pub struct EmptyComposerFragmentDom;

impl ComposerFragmentDom for EmptyComposerFragmentDom {
    fn node_type(&self, _node: DomNodeId) -> u16 { 0 }
    fn text_content(&self, _node: DomNodeId) -> Option<String> { None }
    fn child_nodes(&self, _node: DomNodeId) -> Vec<DomNodeId> { Vec::new() }
    fn class_contains(&self, _node: DomNodeId, _class_name: &str) -> bool { false }
    fn get_attribute(&self, _node: DomNodeId, _name: &str) -> Option<String> { None }
    fn tag_name(&self, _node: DomNodeId) -> String { String::new() }
    fn query_selector(&self, _node: DomNodeId, _selector: &str) -> Option<DomNodeId> { None }
    fn previous_sibling(&self, _node: DomNodeId) -> Option<DomNodeId> { None }
    fn next_sibling(&self, _node: DomNodeId) -> Option<DomNodeId> { None }
    fn matches(&self, _node: DomNodeId, _selector: &str) -> bool { false }
}

/// TS `linkAttrsFromElement` from `features/link/pill.ts`: read the link pill
/// dataset and validate it.
pub fn link_attrs_from_element(dom: &dyn ComposerFragmentDom, pill: DomNodeId) -> Option<LinkAttrs> {
    let href = dom.get_attribute(pill, "data-link-href").filter(|href| !href.is_empty())?;
    if parse_http_url(&href).is_none() {
        return None;
    }
    let label = dom.get_attribute(pill, "data-link-label").filter(|label| {
        !label.is_empty() && label.encode_utf16().count() <= MAX_LINK_LABEL_LENGTH
    })?;
    let kind = dom.get_attribute(pill, "data-link-kind");
    if !is_link_kind(kind.as_deref()) {
        return None;
    }
    let custom_label = if dom.get_attribute(pill, "data-link-custom-label").as_deref() == Some("true") {
        Some(true)
    } else {
        None
    };
    Some(LinkAttrs { href, label, kind: kind.unwrap_or_default(), custom_label })
}

/// One element's slice-mapping result: a node pushed into the current
/// paragraph, or a request to flush / descend.
enum ElementVisit {
    Consumed,
    SpaceSeparator,
    LineBreak,
    Descend,
}

struct FragmentCollector<'a> {
    dom: &'a dyn ComposerFragmentDom,
    snapshot: Option<&'a ComposerDocumentSnapshot>,
    paragraphs: Vec<SliceNode>,
    inline: Vec<SliceNode>,
}

impl<'a> FragmentCollector<'a> {
    /// `flush`: push the pending inline run as a paragraph and start a new one.
    fn flush(&mut self) {
        let inline = std::mem::take(&mut self.inline);
        self.paragraphs.push(SliceNode::Paragraph { children: fragment_from_array(inline) });
    }

    /// `addText`: split on newlines, flushing before every line but the first
    /// and dropping empty lines.
    fn add_text(&mut self, text: &str) {
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                self.flush();
            }
            if !line.is_empty() {
                self.inline.push(SliceNode::Text(line.to_string()));
            }
        }
    }

    /// `visit`: text nodes feed `addText`, elements/doc fragments map their
    /// pill children and otherwise descend.
    fn visit(&mut self, node: DomNodeId) {
        let node_type = self.dom.node_type(node);
        if node_type == TEXT_NODE {
            let text = self.dom.text_content(node).unwrap_or_default();
            self.add_text(&text);
            return;
        }
        if node_type != ELEMENT_NODE && node_type != DOCUMENT_FRAGMENT_NODE {
            return;
        }
        if node_type == ELEMENT_NODE {
            match self.visit_element(node) {
                ElementVisit::Consumed => return,
                ElementVisit::SpaceSeparator => {
                    self.add_text(" ");
                    return;
                }
                ElementVisit::LineBreak => {
                    self.flush();
                    return;
                }
                ElementVisit::Descend => {}
            }
        }
        let children = self.dom.child_nodes(node);
        for child in children {
            self.visit(child);
        }
    }

    /// The element branch of `visit`, in the TS `else if` chain order.
    fn visit_element(&mut self, node: DomNodeId) -> ElementVisit {
        if self.dom.class_contains(node, "browser-reference-pill") {
            if let Some(ref_id) = self.dom.get_attribute(node, "data-browser-ref-id") {
                let label = match self.dom.get_attribute(node, "data-browser-ref-label") {
                    Some(label) => label,
                    None => self
                        .dom
                        .query_selector(node, ".quote-pill-name")
                        .and_then(|name| self.dom.text_content(name))
                        .unwrap_or_default(),
                };
                self.inline.push(SliceNode::BrowserReference { ref_id, label });
                return ElementVisit::Consumed;
            }
        } else if self.dom.class_contains(node, "pasted-text-pill") {
            if let Some(text) = self.dom.get_attribute(node, "data-pasted-text").filter(|text| !text.is_empty()) {
                self.inline.push(SliceNode::PastedText { text });
                return ElementVisit::Consumed;
            }
        } else if self.dom.class_contains(node, "quote-pill") {
            let text = self
                .dom
                .get_attribute(node, "data-quote-text")
                .or_else(|| self.dom.text_content(node))
                .unwrap_or_default();
            let comment = self.dom.get_attribute(node, "data-quote-comment").unwrap_or_default();
            let source = self.dom.get_attribute(node, "data-quote-source").unwrap_or_default();
            self.inline.push(SliceNode::Quote { text, comment, source });
            return ElementVisit::Consumed;
        } else if self.dom.class_contains(node, "link-pill") {
            if let Some(attrs) = link_attrs_from_element(self.dom, node) {
                // `linkNode(attrs)` keeps the whole `LinkAttrs`, including
                // `kind` and `customLabel`.
                self.inline.push(SliceNode::Link {
                    href: attrs.href,
                    label: attrs.label,
                    kind: attrs.kind,
                    custom_label: attrs.custom_label,
                });
                return ElementVisit::Consumed;
            }
        } else if self.dom.class_contains(node, "mention-pill") {
            let kind = self.dom.get_attribute(node, "data-mention-kind").unwrap_or_default();
            if matches!(kind.as_str(), "file" | "folder" | "skill") {
                let name = self.dom.get_attribute(node, "data-mention-name").unwrap_or_default();
                let path = self.dom.get_attribute(node, "data-mention-path").unwrap_or_default();
                let raw_dest = self.dom.get_attribute(node, "data-mention-raw-dest");
                self.inline.push(SliceNode::Mention { kind, name, path, raw_dest });
                return ElementVisit::Consumed;
            }
        } else if self.dom.class_contains(node, "attachment-pill") {
            let kind = self.dom.get_attribute(node, "data-attachment-kind").unwrap_or_default();
            if let Some(att_id) = self.dom.get_attribute(node, "data-attachment-id") {
                if matches!(kind.as_str(), "file" | "folder" | "image" | "video") {
                    let name = self
                        .dom
                        .get_attribute(node, "data-attachment-name")
                        .or_else(|| self.dom.text_content(node))
                        .unwrap_or_default();
                    let comment = self
                        .dom
                        .get_attribute(node, "data-attachment-comment")
                        .filter(|comment| !comment.is_empty());
                    self.inline.push(SliceNode::Attachment { att_id, name, kind, comment });
                    return ElementVisit::Consumed;
                }
            }
        } else if self.snapshot.is_none() && self.is_quote_separator(node) {
            return ElementVisit::SpaceSeparator;
        }
        if self.dom.tag_name(node) == "BR" {
            return ElementVisit::LineBreak;
        }
        ElementVisit::Descend
    }

    /// The `q-sep` clause: a `\n\n` separator between two quote/comment pills
    /// becomes a single space when the rendered text is not backed by a
    /// snapshot.
    fn is_quote_separator(&self, node: DomNodeId) -> bool {
        if !self.dom.class_contains(node, "q-sep") || self.dom.text_content(node).as_deref() != Some("\n\n") {
            return false;
        }
        let Some(previous) = self.dom.previous_sibling(node) else {
            return false;
        };
        let Some(next) = self.dom.next_sibling(node) else {
            return false;
        };
        self.dom.node_type(previous) == ELEMENT_NODE
            && self.dom.node_type(next) == ELEMENT_NODE
            && self.dom.matches(previous, QUOTE_OR_COMMENT_SELECTOR)
            && self.dom.matches(next, QUOTE_OR_COMMENT_SELECTOR)
    }
}

/// TS `renderedComposerSlice`: turn the rendered composer DOM fragment back
/// into a composer slice, one paragraph per rendered line.
pub fn rendered_composer_slice(
    dom: &dyn ComposerFragmentDom,
    fragment: DomNodeId,
    snapshot: Option<&ComposerDocumentSnapshot>,
) -> SliceJson {
    let mut collector = FragmentCollector { dom, snapshot, paragraphs: Vec::new(), inline: Vec::new() };
    collector.visit(fragment);
    collector.flush();
    SliceJson::max_open(collector.paragraphs)
}

// ---------------------------------------------------------------------------
// Slice / snapshot copy
// ---------------------------------------------------------------------------

/// TS `copyComposerSlice`: build the plain text and clipboard flavor for a
/// slice, resolving each attachment entry from the snapshot first and from the
/// slice attrs plus the turn attachments otherwise.
pub fn copy_composer_slice(
    slice: &SliceJson,
    snapshot: Option<&ComposerDocumentSnapshot>,
    attachments: Option<&[MessageCopyTarget]>,
) -> Option<ComposerClipboardCopy> {
    let mut attrs: HashMap<String, SliceNode> = HashMap::new();
    slice.descendants(&mut |node| {
        if let SliceNode::Attachment { att_id, .. } = node {
            attrs.insert(att_id.clone(), node.clone());
        }
        true
    });
    let mut entries: HashMap<String, AttachmentEntry> = HashMap::new();
    if let Some(snapshot) = snapshot {
        for entry in &snapshot.attachments {
            entries.insert(entry.att_id.clone(), entry.clone());
        }
    }
    // Snapshot entries win; otherwise the slice attrs plus the positional
    // turn attachment target build the entry.
    let lookup = |att_id: &str| -> Option<AttachmentEntry> {
        match entries.get(att_id) {
            Some(entry) => Some(entry.clone()),
            None => attrs
                .get(att_id)
                .map(|attr| message_copy_entry_for(attr, message_copy_target_for(att_id, attachments))),
        }
    };
    let references = snapshot
        .map(|snapshot| snapshot.browserReferences.iter().map(|entry| (entry.id.clone(), entry.clone())).collect())
        .unwrap_or_default();
    let captures = snapshot
        .map(|snapshot| snapshot.browserCaptures.iter().map(|entry| (entry.id.clone(), entry.clone())).collect())
        .unwrap_or_default();
    build_composer_clipboard_copy(
        slice,
        &lookup,
        Some(&BrowserReferenceInventoryState { references, captures }),
    )
}

/// TS `copyComposerSnapshot`: copy the whole document of a snapshot as a
/// max-open slice.
///
/// `composerSnapshotDocument` is `nodeFromJSON`, which throws on an invalid
/// document in the TS; here an invalid document yields `None` instead.
pub fn copy_composer_snapshot(snapshot: &ComposerDocumentSnapshot) -> Option<ComposerClipboardCopy> {
    let document = composer_snapshot_document(snapshot);
    let slice = SliceJson::from_json(&json!({ "content": document.content }))?;
    copy_composer_slice(&SliceJson::max_open(slice.content), Some(snapshot), None)
}

// ---------------------------------------------------------------------------
// Selection range
// ---------------------------------------------------------------------------

/// Which side of a live range is being expanded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SelectionSide {
    Start,
    End,
}

/// The boundary facts of `Selection.getRangeAt(0)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveRange {
    pub start_container: DomNodeId,
    pub start_offset: usize,
    pub end_container: DomNodeId,
    pub end_offset: usize,
    pub common_ancestor_container: DomNodeId,
}

/// The DOM surface `composerSelectionRange` uses on a root element and the
/// live Selection.
pub trait ComposerSelectionDom {
    /// `selection.isCollapsed`.
    fn is_collapsed(&self) -> bool;
    /// `selection.rangeCount`.
    fn range_count(&self) -> usize;
    /// `selection.getRangeAt(index)`.
    fn get_range_at(&self, index: usize) -> Option<LiveRange>;
    /// `root.contains(node)`.
    fn root_contains(&self, node: DomNodeId) -> bool;
    /// `node.nodeType`.
    fn node_type(&self, node: DomNodeId) -> u16;
    /// `node.parentElement`.
    fn parent_element(&self, node: DomNodeId) -> Option<DomNodeId>;
    /// `element.closest(selector)`.
    fn closest(&self, node: DomNodeId, selector: &str) -> Option<DomNodeId>;
    /// `probe = liveRange.cloneRange(); probe.selectNodeContents(pill);
    /// probe.setStart/setEnd(container, offset); probe.toString()`.
    fn probe_text(&self, pill: DomNodeId, side: SelectionSide, container: DomNodeId, offset: usize) -> String;
}

#[derive(Default)]
pub struct EmptyComposerSelectionDom;

impl ComposerSelectionDom for EmptyComposerSelectionDom {
    fn is_collapsed(&self) -> bool { true }
    fn range_count(&self) -> usize { 0 }
    fn get_range_at(&self, _index: usize) -> Option<LiveRange> { None }
    fn root_contains(&self, _node: DomNodeId) -> bool { false }
    fn node_type(&self, _node: DomNodeId) -> u16 { 0 }
    fn parent_element(&self, _node: DomNodeId) -> Option<DomNodeId> { None }
    fn closest(&self, _node: DomNodeId, _selector: &str) -> Option<DomNodeId> { None }
    fn probe_text(&self, _pill: DomNodeId, _side: SelectionSide, _container: DomNodeId, _offset: usize) -> String { String::new() }
}

/// One edge of the planned range: the original live point, or a move around a
/// pill (`setStartBefore` / `setEndAfter`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RangeBoundary {
    Point { container: DomNodeId, offset: usize },
    BeforeNode(DomNodeId),
    AfterNode(DomNodeId),
}

/// The range a host should apply to its live selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedSelectionRange {
    pub start: RangeBoundary,
    pub end: RangeBoundary,
}

/// `pillAt(node)`: `(nodeType === 1 ? node : node.parentElement)?.closest(...)`.
fn pill_at(dom: &dyn ComposerSelectionDom, node: DomNodeId) -> Option<DomNodeId> {
    let element = if dom.node_type(node) == ELEMENT_NODE {
        Some(node)
    } else {
        dom.parent_element(node)
    };
    element.and_then(|element| dom.closest(element, PILL_SELECTOR))
}

/// TS `composerSelectionRange`: clone the live range, then grow each edge to
/// cover a pill when the edge sits inside a pill with selected content.
pub fn composer_selection_range(root: DomNodeId, dom: &dyn ComposerSelectionDom) -> Option<PlannedSelectionRange> {
    if dom.is_collapsed() || dom.range_count() == 0 {
        return None;
    }
    let live = dom.get_range_at(0)?;
    if !dom.root_contains(live.common_ancestor_container) {
        return None;
    }
    let expand = |side: SelectionSide| -> Option<DomNodeId> {
        let (container, offset) = match side {
            SelectionSide::Start => (live.start_container, live.start_offset),
            SelectionSide::End => (live.end_container, live.end_offset),
        };
        let pill = pill_at(dom, container)?;
        if !dom.root_contains(pill) {
            return None;
        }
        if dom.probe_text(pill, side, container, offset).is_empty() {
            return None;
        }
        Some(pill)
    };
    let start_pill = expand(SelectionSide::Start);
    let end_pill = expand(SelectionSide::End);
    Some(PlannedSelectionRange {
        start: match start_pill {
            Some(pill) => RangeBoundary::BeforeNode(pill),
            None => RangeBoundary::Point { container: live.start_container, offset: live.start_offset },
        },
        end: match end_pill {
            Some(pill) => RangeBoundary::AfterNode(pill),
            None => RangeBoundary::Point { container: live.end_container, offset: live.end_offset },
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::packages::app_composer::src::features::attachment::clipboard::parse_composer_clipboard_payload;
    use crate::packages::app_composer::src::features::attachment::entry::AttachmentKind;
    use crate::packages::app_composer::src::model::snapshot::ComposerNodeJson;

    // -----------------------------------------------------------------------
    // Fake fragment DOM
    // -----------------------------------------------------------------------

    #[derive(Clone, Default)]
    struct FakeNode {
        node_type: u16,
        text: Option<String>,
        tag: String,
        classes: Vec<String>,
        attrs: HashMap<String, String>,
        children: Vec<DomNodeId>,
        previous_sibling: Option<DomNodeId>,
        next_sibling: Option<DomNodeId>,
    }

    #[derive(Default)]
    struct FakeFragmentDom {
        nodes: Vec<FakeNode>,
    }

    impl FakeFragmentDom {
        fn push(&mut self, node: FakeNode) -> DomNodeId {
            self.nodes.push(node);
            self.nodes.len() - 1
        }

        fn text(&mut self, text: &str) -> DomNodeId {
            self.push(FakeNode { node_type: TEXT_NODE, text: Some(text.to_string()), ..Default::default() })
        }

        fn element(&mut self, tag: &str, classes: &[&str]) -> DomNodeId {
            self.push(FakeNode {
                node_type: ELEMENT_NODE,
                tag: tag.to_string(),
                classes: classes.iter().map(|class| class.to_string()).collect(),
                ..Default::default()
            })
        }

        fn attr(&mut self, node: DomNodeId, name: &str, value: &str) {
            self.nodes[node].attrs.insert(name.to_string(), value.to_string());
        }

        fn children(&mut self, node: DomNodeId, children: Vec<DomNodeId>) {
            self.nodes[node].children = children;
        }

        fn fragment(&mut self, children: Vec<DomNodeId>) -> DomNodeId {
            self.push(FakeNode { node_type: DOCUMENT_FRAGMENT_NODE, children, ..Default::default() })
        }

        fn siblings(&mut self, previous: DomNodeId, next: DomNodeId) {
            self.nodes[previous].next_sibling = Some(next);
            self.nodes[next].previous_sibling = Some(previous);
        }
    }

    fn text_content(nodes: &[FakeNode], node: DomNodeId) -> String {
        let entry = &nodes[node];
        if entry.node_type == TEXT_NODE {
            return entry.text.clone().unwrap_or_default();
        }
        entry.children.iter().map(|child| text_content(nodes, *child)).collect()
    }

    fn find_by_class(nodes: &[FakeNode], node: DomNodeId, class_name: &str) -> Option<DomNodeId> {
        for child in &nodes[node].children {
            if nodes[*child].classes.iter().any(|class| class == class_name) {
                return Some(*child);
            }
            if let Some(found) = find_by_class(nodes, *child, class_name) {
                return Some(found);
            }
        }
        None
    }

    impl ComposerFragmentDom for FakeFragmentDom {
        fn node_type(&self, node: DomNodeId) -> u16 {
            self.nodes[node].node_type
        }
        fn text_content(&self, node: DomNodeId) -> Option<String> {
            Some(text_content(&self.nodes, node))
        }
        fn child_nodes(&self, node: DomNodeId) -> Vec<DomNodeId> {
            self.nodes[node].children.clone()
        }
        fn class_contains(&self, node: DomNodeId, class_name: &str) -> bool {
            self.nodes[node].classes.iter().any(|class| class == class_name)
        }
        fn get_attribute(&self, node: DomNodeId, name: &str) -> Option<String> {
            self.nodes[node].attrs.get(name).cloned()
        }
        fn tag_name(&self, node: DomNodeId) -> String {
            self.nodes[node].tag.clone()
        }
        fn query_selector(&self, node: DomNodeId, selector: &str) -> Option<DomNodeId> {
            selector.strip_prefix('.').and_then(|class_name| find_by_class(&self.nodes, node, class_name))
        }
        fn previous_sibling(&self, node: DomNodeId) -> Option<DomNodeId> {
            self.nodes[node].previous_sibling
        }
        fn next_sibling(&self, node: DomNodeId) -> Option<DomNodeId> {
            self.nodes[node].next_sibling
        }
        fn matches(&self, node: DomNodeId, selector: &str) -> bool {
            selector.split(',').map(str::trim).any(|part| {
                if let Some(class_name) = part.strip_prefix('.') {
                    self.nodes[node].classes.iter().any(|class| class == class_name)
                } else if let Some(attr) = part.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
                    self.nodes[node].attrs.contains_key(attr)
                } else {
                    false
                }
            })
        }
    }

    // -----------------------------------------------------------------------
    // Fake selection DOM
    // -----------------------------------------------------------------------

    #[derive(Clone)]
    struct FakeSelectionDom {
        collapsed: bool,
        range_count: usize,
        live: LiveRange,
        contained: Vec<DomNodeId>,
        pills: HashMap<DomNodeId, DomNodeId>,
        probe: HashMap<(DomNodeId, SelectionSide), String>,
    }

    impl Default for FakeSelectionDom {
        fn default() -> Self {
            Self {
                collapsed: false,
                range_count: 1,
                live: LiveRange {
                    start_container: 1,
                    start_offset: 0,
                    end_container: 2,
                    end_offset: 0,
                    common_ancestor_container: 0,
                },
                contained: vec![0, 1, 2],
                pills: HashMap::new(),
                probe: HashMap::new(),
            }
        }
    }

    impl ComposerSelectionDom for FakeSelectionDom {
        fn is_collapsed(&self) -> bool {
            self.collapsed
        }
        fn range_count(&self) -> usize {
            self.range_count
        }
        fn get_range_at(&self, index: usize) -> Option<LiveRange> {
            if index == 0 { Some(self.live.clone()) } else { None }
        }
        fn root_contains(&self, node: DomNodeId) -> bool {
            self.contained.contains(&node)
        }
        fn node_type(&self, _node: DomNodeId) -> u16 {
            ELEMENT_NODE
        }
        fn parent_element(&self, _node: DomNodeId) -> Option<DomNodeId> {
            None
        }
        fn closest(&self, node: DomNodeId, selector: &str) -> Option<DomNodeId> {
            assert_eq!(selector, PILL_SELECTOR);
            self.pills.get(&node).copied()
        }
        fn probe_text(&self, pill: DomNodeId, side: SelectionSide, _container: DomNodeId, _offset: usize) -> String {
            self.probe.get(&(pill, side)).cloned().unwrap_or_default()
        }
    }

    // -----------------------------------------------------------------------
    // renderedComposerSlice
    // -----------------------------------------------------------------------

    #[core::prelude::v1::test]
    fn walks_text_and_splits_paragraphs_on_newlines() {
        let mut dom = FakeFragmentDom::default();
        let first = dom.text("hello\nworld");
        let br = dom.element("BR", &[]);
        let second = dom.text("\n\nend");
        let fragment = dom.fragment(vec![first, br, second]);
        let slice = rendered_composer_slice(&dom, fragment, None);
        assert_eq!(
            slice.content,
            vec![
                SliceNode::Paragraph { children: vec![SliceNode::Text("hello".into())] },
                SliceNode::Paragraph { children: vec![SliceNode::Text("world".into())] },
                SliceNode::Paragraph { children: vec![] },
                SliceNode::Paragraph { children: vec![] },
                SliceNode::Paragraph { children: vec![SliceNode::Text("end".into())] },
            ]
        );
        assert_eq!(slice.open_start, 1.0);
        assert_eq!(slice.open_end, 1.0);
    }

    #[core::prelude::v1::test]
    fn joins_adjacent_text_nodes_of_one_line() {
        let mut dom = FakeFragmentDom::default();
        let a = dom.text("a");
        let b = dom.text("b");
        let fragment = dom.fragment(vec![a, b]);
        let slice = rendered_composer_slice(&dom, fragment, None);
        assert_eq!(slice.content, vec![SliceNode::Paragraph { children: vec![SliceNode::Text("ab".into())] }]);
        // An empty fragment still renders one empty paragraph.
        let empty = dom.fragment(vec![]);
        let slice = rendered_composer_slice(&dom, empty, None);
        assert_eq!(slice.content, vec![SliceNode::Paragraph { children: vec![] }]);
    }

    #[core::prelude::v1::test]
    fn maps_pill_elements_to_slice_nodes() {
        let mut dom = FakeFragmentDom::default();
        let browser = dom.element("span", &["browser-reference-pill"]);
        dom.attr(browser, "data-browser-ref-id", "r 1");
        let name = dom.element("span", &["quote-pill-name"]);
        let name_text = dom.text("Page title");
        dom.children(name, vec![name_text]);
        dom.children(browser, vec![name]);

        let labeled = dom.element("span", &["browser-reference-pill"]);
        dom.attr(labeled, "data-browser-ref-id", "r2");
        dom.attr(labeled, "data-browser-ref-label", "");

        let pasted = dom.element("span", &["pasted-text-pill"]);
        dom.attr(pasted, "data-pasted-text", "long text");

        let empty_pasted = dom.element("span", &["pasted-text-pill"]);
        let fallback = dom.text("fallback");
        dom.children(empty_pasted, vec![fallback]);

        let quote = dom.element("span", &["quote-pill"]);
        dom.attr(quote, "data-quote-text", "quoted");
        dom.attr(quote, "data-quote-comment", "why");
        dom.attr(quote, "data-quote-source", "a.ts");

        let mention = dom.element("span", &["mention-pill"]);
        dom.attr(mention, "data-mention-kind", "file");
        dom.attr(mention, "data-mention-name", "a.rs");
        let unsupported_mention = dom.element("span", &["mention-pill"]);
        dom.attr(unsupported_mention, "data-mention-kind", "session");

        let attachment = dom.element("span", &["attachment-pill"]);
        dom.attr(attachment, "data-attachment-id", "a1");
        dom.attr(attachment, "data-attachment-kind", "image");
        dom.attr(attachment, "data-attachment-comment", "note");
        let att_text = dom.text("photo.png");
        dom.children(attachment, vec![att_text]);

        let fragment = dom.fragment(vec![
            browser,
            labeled,
            pasted,
            empty_pasted,
            quote,
            mention,
            unsupported_mention,
            attachment,
        ]);
        let slice = rendered_composer_slice(&dom, fragment, None);
        let SliceNode::Paragraph { children } = &slice.content[0] else {
            panic!("expected a paragraph");
        };
        assert_eq!(children[0], SliceNode::BrowserReference { ref_id: "r 1".into(), label: "Page title".into() });
        // An empty data-browser-ref-label is present, so querySelector is not used.
        assert_eq!(children[1], SliceNode::BrowserReference { ref_id: "r2".into(), label: "".into() });
        assert_eq!(children[2], SliceNode::PastedText { text: "long text".into() });
        // A pasted-text pill without data-pasted-text falls through to its children.
        assert_eq!(children[3], SliceNode::Text("fallback".into()));
        assert_eq!(children[4], SliceNode::Quote { text: "quoted".into(), comment: "why".into(), source: "a.ts".into() });
        assert_eq!(children[5], SliceNode::Mention { kind: "file".into(), name: "a.rs".into(), path: "".into(), raw_dest: None });
        // Only file/folder/skill mention kinds map; others descend into no children.
        assert_eq!(children.len(), 7);
        assert_eq!(children[6], SliceNode::Attachment { att_id: "a1".into(), name: "photo.png".into(), kind: "image".into(), comment: Some("note".into()) });
    }

    #[core::prelude::v1::test]
    fn inserts_a_space_between_quote_pills_only_without_a_snapshot() {
        let mut dom = FakeFragmentDom::default();
        let quote = dom.element("span", &["quote-pill"]);
        dom.attr(quote, "data-quote-text", "q");
        let separator = dom.element("span", &["q-sep"]);
        let separator_text = dom.text("\n\n");
        dom.children(separator, vec![separator_text]);
        let commented = dom.element("span", &["attachment-pill"]);
        dom.attr(commented, "data-attachment-id", "a1");
        dom.attr(commented, "data-attachment-kind", "file");
        dom.attr(commented, "data-attachment-comment", "why");
        dom.attr(commented, "data-attachment-name", "a.ts");
        dom.siblings(quote, separator);
        dom.siblings(separator, commented);
        let fragment = dom.fragment(vec![quote, separator, commented]);

        let slice = rendered_composer_slice(&dom, fragment, None);
        let SliceNode::Paragraph { children } = &slice.content[0] else {
            panic!("expected a paragraph");
        };
        assert_eq!(children.len(), 3);
        assert_eq!(children[1], SliceNode::Text(" ".into()));

        let snapshot = ComposerDocumentSnapshot::default();
        let slice = rendered_composer_slice(&dom, fragment, Some(&snapshot));
        // With a snapshot the separator is ordinary text: its "\n\n" flushes paragraphs.
        assert_eq!(slice.content.len(), 3);
        assert_eq!(slice.content[0], SliceNode::Paragraph { children: vec![SliceNode::Quote { text: "q".into(), comment: "".into(), source: "".into() }] });
        assert_eq!(slice.content[1], SliceNode::Paragraph { children: vec![] });

        // A separator whose next sibling is not an element gets no space either.
        let mut dom = FakeFragmentDom::default();
        let quote = dom.element("span", &["quote-pill"]);
        dom.attr(quote, "data-quote-text", "q");
        let separator = dom.element("span", &["q-sep"]);
        let separator_text = dom.text("\n\n");
        dom.children(separator, vec![separator_text]);
        let trailing = dom.text("done");
        dom.siblings(quote, separator);
        dom.siblings(separator, trailing);
        let fragment = dom.fragment(vec![quote, separator, trailing]);
        let slice = rendered_composer_slice(&dom, fragment, None);
        assert_eq!(slice.content.len(), 3);
    }

    #[core::prelude::v1::test]
    fn converts_link_pills_from_dataset_attributes() {
        let mut dom = FakeFragmentDom::default();
        let link = dom.element("a", &["link-pill"]);
        dom.attr(link, "data-link-href", "https://example.com/a");
        dom.attr(link, "data-link-label", "Example");
        dom.attr(link, "data-link-kind", "web");
        dom.attr(link, "data-link-custom-label", "true");
        let invalid = dom.element("a", &["link-pill"]);
        dom.attr(invalid, "data-link-href", "not a url");
        let fallback = dom.text("fallback");
        dom.children(invalid, vec![fallback]);
        let fragment = dom.fragment(vec![link, invalid]);
        let slice = rendered_composer_slice(&dom, fragment, None);
        let SliceNode::Paragraph { children } = &slice.content[0] else {
            panic!("expected a paragraph");
        };
        assert_eq!(
            children[0],
            SliceNode::Link {
                href: "https://example.com/a".into(),
                label: "Example".into(),
                kind: "web".into(),
                custom_label: Some(true),
            }
        );
        // An invalid link pill falls through to its children.
        assert_eq!(children[1], SliceNode::Text("fallback".into()));
    }

    #[core::prelude::v1::test]
    fn link_pill_attrs_validate_dataset_values() {
        let mut dom = FakeFragmentDom::default();
        let pill = dom.element("a", &["link-pill"]);
        assert_eq!(link_attrs_from_element(&dom, pill), None);
        dom.attr(pill, "data-link-href", "https://example.com");
        dom.attr(pill, "data-link-label", "Example");
        dom.attr(pill, "data-link-kind", "web");
        assert_eq!(
            link_attrs_from_element(&dom, pill),
            Some(LinkAttrs { href: "https://example.com".into(), label: "Example".into(), kind: "web".into(), custom_label: None })
        );
        dom.attr(pill, "data-link-kind", "unknown-kind");
        assert_eq!(link_attrs_from_element(&dom, pill), None);
        dom.attr(pill, "data-link-kind", "web");
        dom.attr(pill, "data-link-label", &"x".repeat(MAX_LINK_LABEL_LENGTH + 1));
        assert_eq!(link_attrs_from_element(&dom, pill), None);
        dom.attr(pill, "data-link-label", &"x".repeat(MAX_LINK_LABEL_LENGTH));
        assert!(link_attrs_from_element(&dom, pill).is_some());
        dom.attr(pill, "data-link-href", "no scheme");
        assert_eq!(link_attrs_from_element(&dom, pill), None);
    }

    // -----------------------------------------------------------------------
    // copyComposerSlice / copyComposerSnapshot
    // -----------------------------------------------------------------------

    #[core::prelude::v1::test]
    fn copies_a_slice_resolving_entries_from_snapshot_then_targets() {
        let slice = SliceJson {
            content: vec![SliceNode::Paragraph {
                children: vec![
                    SliceNode::Attachment { att_id: "a1".into(), name: "one.ts".into(), kind: "file".into(), comment: None },
                    SliceNode::Attachment { att_id: "1".into(), name: "two.ts".into(), kind: "file".into(), comment: None },
                ],
            }],
            open_start: 1.0,
            open_end: 1.0,
        };
        let mut snapshot_entry = AttachmentEntry::new("a1", "blob:a1", AttachmentKind::File, "one.ts");
        snapshot_entry.path = Some("/w/one.ts".into());
        let snapshot = ComposerDocumentSnapshot::new(
            ComposerNodeJson::default(),
            vec![snapshot_entry],
            vec![],
            vec![],
            vec![],
        );
        let targets = vec![MessageCopyTarget { kind: "file".into(), file_id: Some("f2".into()), ..Default::default() }];
        let copy = copy_composer_slice(&slice, Some(&snapshot), Some(targets.as_slice())).unwrap();
        let parsed = parse_composer_clipboard_payload(&copy.flavor).unwrap();
        assert_eq!(parsed.attachments.len(), 2);
        assert_eq!(parsed.attachments[0].key, "blob:a1");
        assert_eq!(parsed.attachments[0].path.as_deref(), Some("/w/one.ts"));
        // No snapshot entry: the slice attrs plus the positional target are used.
        assert_eq!(parsed.attachments[1].key, "blob:f2");
        assert_eq!(parsed.attachments[1].error, None);

        // Without a target the entry is unsendable but still copied.
        let copy = copy_composer_slice(&slice, None, None).unwrap();
        let parsed = parse_composer_clipboard_payload(&copy.flavor).unwrap();
        assert_eq!(parsed.attachments[0].key, "blob:a1");
        assert_eq!(parsed.attachments[0].error.as_deref(), Some("upload-interrupted"));
    }

    #[core::prelude::v1::test]
    fn copies_a_snapshot_document() {
        let doc = ComposerNodeJson {
            r#type: "doc".into(),
            attrs: Value::Null,
            content: json!([{ "type": "paragraph", "content": [
                { "type": "text", "text": "hi " },
                { "type": "attachment", "attrs": { "attId": "a1", "name": "a.ts", "kind": "file" } }
            ] }]),
            text: String::new(),
        };
        let snapshot = ComposerDocumentSnapshot::new(
            doc,
            vec![AttachmentEntry::new("a1", "blob:a1", AttachmentKind::File, "a.ts")],
            vec!["a1".into()],
            vec![],
            vec![],
        );
        let copy = copy_composer_snapshot(&snapshot).unwrap();
        assert_eq!(copy.plain, "hi a.ts");
        let parsed = parse_composer_clipboard_payload(&copy.flavor).unwrap();
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.slice.open_start, 1.0);
        assert_eq!(parsed.slice.open_end, 1.0);

        // An empty document copies nothing.
        assert!(copy_composer_snapshot(&ComposerDocumentSnapshot::default()).is_none());
    }

    // -----------------------------------------------------------------------
    // composerSelectionRange
    // -----------------------------------------------------------------------

    #[core::prelude::v1::test]
    fn selection_range_requires_a_non_collapsed_contained_range() {
        let root = 0;
        let mut dom = FakeSelectionDom::default();
        assert_eq!(
            composer_selection_range(root, &dom),
            Some(PlannedSelectionRange {
                start: RangeBoundary::Point { container: 1, offset: 0 },
                end: RangeBoundary::Point { container: 2, offset: 0 },
            })
        );
        dom.collapsed = true;
        assert_eq!(composer_selection_range(root, &dom), None);
        dom.collapsed = false;
        dom.range_count = 0;
        assert_eq!(composer_selection_range(root, &dom), None);
        dom.range_count = 1;
        dom.contained.clear();
        assert_eq!(composer_selection_range(root, &dom), None);
    }

    #[core::prelude::v1::test]
    fn selection_range_expands_pills_with_selected_content() {
        let root = 0;
        let mut dom = FakeSelectionDom::default();
        dom.pills.insert(1, 10);
        dom.pills.insert(2, 11);
        dom.contained.extend([10, 11]);
        dom.probe.insert((10, SelectionSide::Start), "quoted".into());
        dom.probe.insert((11, SelectionSide::End), "".into());
        // The end probe is empty: the end stays at the live point.
        assert_eq!(
            composer_selection_range(root, &dom),
            Some(PlannedSelectionRange {
                start: RangeBoundary::BeforeNode(10),
                end: RangeBoundary::Point { container: 2, offset: 0 },
            })
        );
        dom.probe.insert((11, SelectionSide::End), "more".into());
        assert_eq!(
            composer_selection_range(root, &dom),
            Some(PlannedSelectionRange {
                start: RangeBoundary::BeforeNode(10),
                end: RangeBoundary::AfterNode(11),
            })
        );
        // A pill outside the root is not expanded.
        dom.contained.retain(|node| *node != 10);
        assert_eq!(
            composer_selection_range(root, &dom),
            Some(PlannedSelectionRange {
                start: RangeBoundary::Point { container: 1, offset: 0 },
                end: RangeBoundary::AfterNode(11),
            })
        );
    }
}
