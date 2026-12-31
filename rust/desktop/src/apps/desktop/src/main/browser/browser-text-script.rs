//! Port of `apps/desktop/src/main/browser/browser-text-script.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::renderer::screenshot::geometry::Rect;
use serde_json::{json, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-text-script.ts";
pub const TS_LINES: usize = 87;
pub const MAX_SCANNED_NODES: usize = 10_000;
pub const MAX_CHARACTERS: usize = 256_000;
pub const MAX_BLOCKS: usize = 2_000;
pub const BLOCK_PART_CHARS: usize = 512;

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserTextScope {
    pub kind: &'static str,
    pub snapshot_id: Option<String>,
    pub r#ref: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectedTextBlock {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub part: usize,
    pub continued: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CollectedBrowserText {
    pub blocks: Vec<CollectedTextBlock>,
    pub scan_truncated: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TextNode {
    Element { tag: String },
    Text(String),
}

pub trait BrowserTextDom {
    type Node: Copy + Eq;
    fn body(&self) -> Option<Self::Node>;
    fn lookup_element(&self, snapshot_id: &str, r#ref: &str, probe: bool) -> Option<Self::Node>;
    fn is_connected(&self, node: Self::Node) -> bool;
    fn node_id(&self, node: Self::Node) -> usize;
    fn parent_of(&self, node: Self::Node) -> Option<Self::Node>;
    fn assigned_slot(&self, node: Self::Node) -> Option<Self::Node>;
    fn root_host(&self, node: Self::Node) -> Option<Self::Node>;
    fn node(&self, node: Self::Node) -> TextNode;
    fn attribute(&self, node: Self::Node, name: &str) -> Option<String>;
    fn is_style_skipped(&self, node: Self::Node) -> bool;
    fn children(&self, node: Self::Node) -> Vec<Self::Node>;
    fn assigned_nodes(&self, node: Self::Node) -> Vec<Self::Node>;
    fn has_layout_rects(&self, node: Self::Node) -> bool;
    fn rect(&self, node: Self::Node) -> Rect;
    fn viewport(&self) -> Rect;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserTextDom {
    pub viewport_rect: Rect,
}

impl BrowserTextDom for DesktopBrowserTextDom {
    type Node = usize;
    fn body(&self) -> Option<Self::Node> { None }
    fn lookup_element(&self, _snapshot_id: &str, _ref_id: &str, _probe: bool) -> Option<Self::Node> { None }
    fn is_connected(&self, _node: Self::Node) -> bool { false }
    fn node_id(&self, node: Self::Node) -> usize { node }
    fn parent_of(&self, _node: Self::Node) -> Option<Self::Node> { None }
    fn assigned_slot(&self, _node: Self::Node) -> Option<Self::Node> { None }
    fn root_host(&self, _node: Self::Node) -> Option<Self::Node> { None }
    fn node(&self, _node: Self::Node) -> TextNode { TextNode::Text(String::new()) }
    fn attribute(&self, _node: Self::Node, _name: &str) -> Option<String> { None }
    fn is_style_skipped(&self, _node: Self::Node) -> bool { false }
    fn children(&self, _node: Self::Node) -> Vec<Self::Node> { Vec::new() }
    fn assigned_nodes(&self, _node: Self::Node) -> Vec<Self::Node> { Vec::new() }
    fn has_layout_rects(&self, _node: Self::Node) -> bool { false }
    fn rect(&self, _node: Self::Node) -> Rect { Rect::default() }
    fn viewport(&self) -> Rect { self.viewport_rect }
}

fn is_sensitive_autocomplete(value: &str) -> bool {
    value.to_lowercase().split_whitespace().any(|token| matches!(token, "current-password" | "new-password" | "one-time-code" | "cc-number" | "cc-csc"))
}

fn owner_of<D: BrowserTextDom>(dom: &D, root: D::Node, node: D::Node) -> (D::Node, &'static str) {
    let mut fallback = None;
    let mut parent = dom.parent_of(node);
    while let Some(current) = parent {
        if let TextNode::Element { tag } = dom.node(current) {
            let lower = tag.to_lowercase();
            if lower == "tr" { return (current, "table-row"); }
            if lower == "li" { return (current, "list-item"); }
            if lower.len() == 2 && lower.starts_with('h') && lower.as_bytes()[1].is_ascii_digit() && (b'1'..=b'6').contains(&lower.as_bytes()[1]) {
                return (current, "heading");
            }
            if fallback.is_none() && matches!(lower.as_str(), "p" | "pre" | "blockquote" | "div" | "section" | "article") {
                fallback = Some(current);
            }
            if current == root { break; }
        }
        parent = dom.parent_of(current);
    }
    (fallback.unwrap_or(root), "paragraph")
}

fn push_text_blocks(groups: &[(&str, String)], blocks: &mut Vec<CollectedTextBlock>, scan_truncated: &mut bool) {
    for (index, (kind, text)) in groups.iter().enumerate() {
        let id = format!("b{}", index + 1);
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() { continue; }
        let mut offset = 0usize;
        let mut part = 0usize;
        while offset < chars.len() {
            if blocks.len() >= MAX_BLOCKS {
                *scan_truncated = true;
                break;
            }
            let mut end = (offset + BLOCK_PART_CHARS).min(chars.len());
            if end < chars.len() {
                let unit = chars[end - 1] as u32;
                if (0xD800..=0xDBFF).contains(&unit) { end -= 1; }
            }
            part += 1;
            blocks.push(CollectedTextBlock { id: id.clone(), kind: (*kind).to_string(), text: chars[offset..end].iter().collect(), part, continued: end < chars.len() });
            offset = end;
        }
        if blocks.len() >= MAX_BLOCKS {
            *scan_truncated = *scan_truncated || index + 1 < groups.len() || offset < chars.len();
            break;
        }
    }
}

pub fn collect_browser_text<D: BrowserTextDom>(dom: &D, scope: &BrowserTextScope) -> Result<CollectedBrowserText, &'static str> {
    let root = if scope.kind == "element" {
        let snapshot = scope.snapshot_id.as_deref().unwrap_or("");
        let r#ref = scope.r#ref.as_deref().unwrap_or("");
        dom.lookup_element(snapshot, r#ref, false).or_else(|| dom.lookup_element(snapshot, r#ref, true))
    } else {
        dom.body()
    };
    let root = match root {
        Some(root) if dom.is_connected(root) => root,
        _ => return Err(if scope.kind == "element" { "STALE_ELEMENT: text scope is no longer available." } else { "PAGE_NOT_READY: text scope is no longer available." }),
    };
    struct Group { element: usize, kind: &'static str, pieces: String, last_rect: Option<Rect> }
    let mut groups: Vec<Group> = Vec::new();
    let mut scanned = 0usize;
    let mut characters = 0usize;
    let mut scan_truncated = false;
    let mut stack = vec![root];
    let viewport = dom.viewport();
    while let Some(node) = stack.pop() {
        scanned += 1;
        if scanned > MAX_SCANNED_NODES || characters >= MAX_CHARACTERS {
            scan_truncated = true;
            break;
        }
        match dom.node(node) {
            TextNode::Element { tag } => {
                let upper = tag.to_uppercase();
                if matches!(upper.as_str(), "SCRIPT" | "STYLE" | "NOSCRIPT" | "TEMPLATE" | "INPUT" | "TEXTAREA" | "SELECT") {
                    continue;
                }
                if is_sensitive_autocomplete(&dom.attribute(node, "autocomplete").unwrap_or_default()) {
                    continue;
                }
                if dom.is_style_skipped(node) {
                    continue;
                }
                let children = if upper == "SLOT" { dom.assigned_nodes(node) } else { dom.children(node) };
                for child in children.into_iter().rev() {
                    stack.push(child);
                }
            }
            TextNode::Text(value) => {
                if value.is_empty() { continue; }
                let Some(parent) = dom.parent_of(node) else { continue; };
                let _ = parent;
                if !dom.has_layout_rects(node) { continue; }
                let rect = dom.rect(node);
                if scope.kind == "viewport" && (rect.y + rect.height <= 0.0 || rect.x + rect.width <= 0.0 || rect.y >= viewport.height || rect.x >= viewport.width) {
                    continue;
                }
                let (owner, kind) = owner_of(dom, root, node);
                let owner_id = dom.node_id(owner);
                if groups.last().map(|g| g.element) != Some(owner_id) {
                    groups.push(Group { element: owner_id, kind, pieces: String::new(), last_rect: None });
                }
                let group = groups.last_mut().unwrap();
                let remaining = MAX_CHARACTERS - characters;
                let chars: Vec<char> = value.chars().collect();
                let take = chars.len().min(remaining);
                let sliced: String = chars[..take].iter().collect();
                if let Some(previous) = group.last_rect {
                    if rect.y >= previous.y + previous.height - 0.5 || rect.x > previous.x + previous.width + 1.0 {
                        group.pieces.push(' ');
                    }
                }
                group.pieces.push_str(&sliced);
                group.last_rect = Some(rect);
                characters += sliced.chars().count();
                if take < chars.len() {
                    scan_truncated = true;
                    break;
                }
            }
        }
    }
    let normalized: Vec<(&str, String)> = groups.iter().filter_map(|group| {
        let text = group.pieces.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() { None } else { Some((group.kind, text)) }
    }).collect();
    let mut blocks = Vec::new();
    push_text_blocks(&normalized, &mut blocks, &mut scan_truncated);
    Ok(CollectedBrowserText { blocks, scan_truncated })
}

pub fn collected_text_to_value(collected: &CollectedBrowserText) -> Value {
    json!({
        "blocks": collected.blocks.iter().map(|b| json!({ "id": b.id, "kind": b.kind, "text": b.text, "part": b.part, "continued": b.continued })).collect::<Vec<_>>(),
        "scanTruncated": collected.scan_truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dom { body: usize, nodes: std::collections::HashMap<usize, (TextNode, Option<usize>, Option<usize>, Vec<usize>)> }
    impl BrowserTextDom for Dom {
        type Node = usize;
        fn body(&self) -> Option<usize> { Some(self.body) }
        fn lookup_element(&self, _: &str, _: &str, _: bool) -> Option<usize> { None }
        fn is_connected(&self, _: usize) -> bool { true }
        fn node_id(&self, node: usize) -> usize { node }
        fn parent_of(&self, node: usize) -> Option<usize> { self.nodes.get(&node).and_then(|n| n.1) }
        fn assigned_slot(&self, _: usize) -> Option<usize> { None }
        fn root_host(&self, _: usize) -> Option<usize> { None }
        fn node(&self, node: usize) -> TextNode { self.nodes[&node].0.clone() }
        fn attribute(&self, _: usize, _: &str) -> Option<String> { None }
        fn is_style_skipped(&self, _: usize) -> bool { false }
        fn children(&self, node: usize) -> Vec<usize> { self.nodes[&node].3.clone() }
        fn assigned_nodes(&self, _: usize) -> Vec<usize> { vec![] }
        fn has_layout_rects(&self, _: usize) -> bool { true }
        fn rect(&self, node: usize) -> Rect { if node == 3 { Rect { x: 0.0, y: 0.0, width: 100.0, height: 10.0 } } else { Rect { x: 0.0, y: 20.0, width: 100.0, height: 10.0 } } }
        fn viewport(&self) -> Rect { Rect { x: 0.0, y: 0.0, width: 500.0, height: 500.0 } }
    }

    #[core::prelude::v1::test]
    fn collects_grouped_blocks_and_reports_stale_element() {
        let mut nodes = std::collections::HashMap::new();
        nodes.insert(1, (TextNode::Element { tag: "BODY".into() }, None, None, vec![2, 4]));
        nodes.insert(2, (TextNode::Element { tag: "P".into() }, Some(1), None, vec![3]));
        nodes.insert(3, (TextNode::Text("  Hello   world ".into()), Some(2), None, vec![]));
        nodes.insert(4, (TextNode::Element { tag: "LI".into() }, Some(1), None, vec![5]));
        nodes.insert(5, (TextNode::Text("item".into()), Some(4), None, vec![]));
        let dom = Dom { body: 1, nodes };
        let out = collect_browser_text(&dom, &BrowserTextScope { kind: "viewport", snapshot_id: None, r#ref: None }).unwrap();
        // Stack pops children in document order, matching TS traversal.
        assert_eq!(out.blocks.iter().map(|b| (b.id.as_str(), b.kind.as_str(), b.text.as_str(), b.part, b.continued)).collect::<Vec<_>>(), vec![
            ("b1", "paragraph", "Hello world", 1, false),
            ("b2", "list-item", "item", 1, false),
        ]);
        assert!(!out.scan_truncated);
        let stale = collect_browser_text(&dom, &BrowserTextScope { kind: "element", snapshot_id: Some("s".into()), r#ref: Some("e".into()) }).err().unwrap();
        assert_eq!(stale, "STALE_ELEMENT: text scope is no longer available.");
        assert_eq!(collected_text_to_value(&out)["blocks"][1]["text"], "item");
    }
}