//! Port of `packages/app-core/src/lib/transcriptScroll/anchor.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-core/src/lib/transcriptScroll/anchor.ts";
pub const TS_LINES: usize = 136;
pub const ROW_KEY_ATTRIBUTE: &str = "data-row-key";
pub const BLOCK_KEY_ATTRIBUTE: &str = "data-block-key";
pub const MARKDOWN_ROOT_SELECTOR: &str = ".markdown-renderer";

pub type ElementId = usize;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnchorPath { pub row: String, pub block: Option<String>, pub child: Option<usize> }

#[derive(Clone, Debug, PartialEq)]
pub struct AnchorCandidate { pub path: AnchorPath, pub el: ElementId, pub offset: f64, pub row_offset: Option<f64> }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PickOptions { pub row_only: bool }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnchorRect { pub top: f64, pub height: f64 }
impl AnchorRect { pub fn bottom(&self) -> f64 { self.top + self.height } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttrKind { Row, Block }

pub trait DomAnchorsHost {
    fn rows(&self) -> Vec<ElementId>;
    fn row_key(&self, el: ElementId) -> Option<String>;
    fn block_key(&self, el: ElementId) -> Option<String>;
    fn rect(&self, el: ElementId) -> AnchorRect;
    fn is_html_element(&self, el: ElementId) -> bool;
    fn contains(&self, root: ElementId, el: ElementId) -> bool;
    fn closest_row(&self, el: ElementId) -> Option<ElementId>;
    fn closest_block(&self, el: ElementId) -> Option<ElementId>;
    fn row_blocks(&self, row: ElementId) -> Vec<ElementId>;
    fn owned_children(&self, container: ElementId) -> Vec<ElementId>;
    fn find_by_attr(&self, root: ElementId, kind: AttrKind, value: &str) -> Option<ElementId>;
}

#[derive(Clone, Debug, Default)]
pub struct EmptyDomAnchorsHost;

impl DomAnchorsHost for EmptyDomAnchorsHost {
    fn rows(&self) -> Vec<ElementId> { Vec::new() }
    fn row_key(&self, _el: ElementId) -> Option<String> { None }
    fn block_key(&self, _el: ElementId) -> Option<String> { None }
    fn rect(&self, _el: ElementId) -> AnchorRect { AnchorRect { top: 0.0, height: 0.0 } }
    fn is_html_element(&self, _el: ElementId) -> bool { false }
    fn contains(&self, _root: ElementId, _el: ElementId) -> bool { false }
    fn closest_row(&self, _el: ElementId) -> Option<ElementId> { None }
    fn closest_block(&self, _el: ElementId) -> Option<ElementId> { None }
    fn row_blocks(&self, _row: ElementId) -> Vec<ElementId> { Vec::new() }
    fn owned_children(&self, _container: ElementId) -> Vec<ElementId> { Vec::new() }
    fn find_by_attr(&self, _root: ElementId, _kind: AttrKind, _value: &str) -> Option<ElementId> { None }
}

pub fn resolved_exactly<H: DomAnchorsHost>(host: &H, el: ElementId, path: &AnchorPath) -> bool {
    if path.child.is_some() {
        host.block_key(el).is_none() && host.row_key(el).is_none()
    } else if path.block.is_some() {
        host.row_key(el).is_none()
    } else {
        true
    }
}

pub fn same_anchor_path(a: Option<&AnchorPath>, b: Option<&AnchorPath>) -> bool {
    match (a, b) { (None, None) => true, (Some(a), Some(b)) => a == b, _ => false }
}

fn intersects(rect: AnchorRect, y: f64) -> bool {
    rect.height > 0.0 && rect.top <= y && y < rect.bottom()
}

fn row_of<H: DomAnchorsHost>(host: &H, root: ElementId, el: ElementId) -> Option<ElementId> {
    host.closest_row(el).filter(|row| host.contains(root, *row))
}

pub fn pick_anchor<H: DomAnchorsHost>(host: &H, root: ElementId, view_top: f64, options: PickOptions) -> Option<AnchorCandidate> {
    let mut row = None;
    let mut below = None;
    for candidate in host.rows() {
        let rect = host.rect(candidate);
        if intersects(rect, view_top) { row = Some(candidate); break; }
        if rect.height > 0.0 && rect.top > view_top { below = Some(candidate); break; }
    }
    let target = row.or(below)?;
    let row_key = host.row_key(target)?;
    let row_offset = host.rect(target).top - view_top;
    if row.is_none() || options.row_only {
        return Some(AnchorCandidate { path: AnchorPath { row: row_key, block: None, child: None }, el: target, offset: row_offset, row_offset: Some(row_offset) });
    }
    let row = row.unwrap();
    let mut block = None;
    for candidate in host.row_blocks(row) {
        if row_of(host, root, candidate) == Some(row) && intersects(host.rect(candidate), view_top) { block = Some(candidate); }
    }
    let container = block.unwrap_or(row);
    let mut path = AnchorPath { row: row_key, block: block.and_then(|b| host.block_key(b)), child: None };
    let mut el = container;
    for (index, child) in host.owned_children(container).into_iter().enumerate() {
        if host.is_html_element(child) && intersects(host.rect(child), view_top) {
            path.child = Some(index);
            el = child;
            break;
        }
    }
    let offset = host.rect(el).top - view_top;
    Some(AnchorCandidate { path, el, offset, row_offset: Some(row_offset) })
}

pub fn resolve_anchor<H: DomAnchorsHost>(host: &H, root: ElementId, path: &AnchorPath) -> Option<ElementId> {
    let row = host.find_by_attr(root, AttrKind::Row, &path.row)?;
    let mut container = row;
    if let Some(block_key) = &path.block {
        let Some(block) = host.find_by_attr(row, AttrKind::Block, block_key) else { return Some(row); };
        container = block;
    }
    let Some(child_index) = path.child else { return Some(container); };
    let children = host.owned_children(container);
    match children.get(child_index) {
        Some(child) if host.is_html_element(*child) => Some(*child),
        _ => Some(container),
    }
}

pub fn find_by_attribute<H: DomAnchorsHost>(
    host: &H,
    root: ElementId,
    kind: AttrKind,
    value: &str,
) -> Option<ElementId> {
    host.find_by_attr(root, kind, value)
}

pub struct DomAnchors<'a, H: DomAnchorsHost> {
    host: &'a H,
    root: ElementId,
}

impl<'a, H: DomAnchorsHost> DomAnchors<'a, H> {
    pub fn pick(&self, view_top: f64, options: PickOptions) -> Option<AnchorCandidate> {
        pick_anchor(self.host, self.root, view_top, options)
    }

    pub fn resolve(&self, path: &AnchorPath) -> Option<ElementId> {
        resolve_anchor(self.host, self.root, path)
    }

    pub fn path_of(&self, el: ElementId) -> Option<AnchorPath> {
        path_of_anchor(self.host, self.root, el)
    }
}

pub fn create_dom_anchors<H: DomAnchorsHost>(host: &H, root: ElementId) -> DomAnchors<'_, H> {
    DomAnchors { host, root }
}

pub fn path_of_anchor<H: DomAnchorsHost>(host: &H, root: ElementId, el: ElementId) -> Option<AnchorPath> {
    let row = row_of(host, root, el)?;
    let mut path = AnchorPath { row: host.row_key(row)?, block: None, child: None };
    let block = host.closest_block(el);
    let container = match block { Some(block) if host.contains(row, block) => block, _ => row };
    if container != row { path.block = host.block_key(container); }
    let children = host.owned_children(container);
    if let Some(index) = children.iter().position(|child| host.contains(*child, el)) { path.child = Some(index); }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Host { rows: Vec<ElementId>, row_keys: HashMap<usize, String>, block_keys: HashMap<usize, String>, rects: HashMap<usize, AnchorRect>, parents: HashMap<usize, ElementId>, children: HashMap<usize, Vec<ElementId>> }
    impl DomAnchorsHost for Host {
        fn rows(&self) -> Vec<ElementId> { self.rows.clone() }
        fn row_key(&self, el: ElementId) -> Option<String> { self.row_keys.get(&el).cloned() }
        fn block_key(&self, el: ElementId) -> Option<String> { self.block_keys.get(&el).cloned() }
        fn rect(&self, el: ElementId) -> AnchorRect { self.rects.get(&el).copied().unwrap_or_default() }
        fn is_html_element(&self, _: ElementId) -> bool { true }
        fn contains(&self, root: ElementId, mut el: ElementId) -> bool {
            loop { if el == root { return true; } match self.parents.get(&el) { Some(p) => el = *p, None => return false } }
        }
        fn closest_row(&self, mut el: ElementId) -> Option<ElementId> {
            loop { if self.row_keys.contains_key(&el) { return Some(el); } el = *self.parents.get(&el)?; }
        }
        fn closest_block(&self, mut el: ElementId) -> Option<ElementId> {
            loop { if self.block_keys.contains_key(&el) { return Some(el); } el = *self.parents.get(&el)?; }
        }
        fn row_blocks(&self, row: ElementId) -> Vec<ElementId> { self.block_keys.keys().copied().filter(|b| self.parents.get(b) == Some(&row)).collect() }
        fn owned_children(&self, container: ElementId) -> Vec<ElementId> { self.children.get(&container).cloned().unwrap_or_default() }
        fn find_by_attr(&self, root: ElementId, kind: AttrKind, value: &str) -> Option<ElementId> {
            let map = if kind == AttrKind::Row { &self.row_keys } else { &self.block_keys };
            let all: Vec<usize> = self.rects.keys().copied().chain(self.rows.iter().copied()).collect();
            for el in all { if map.get(&el).map(String::as_str) == Some(value) && self.contains(root, el) { return Some(el); } }
            None
        }
    }

    fn host() -> Host {
        let mut h = Host { rows: vec![10, 20], row_keys: HashMap::from([(10, "r1".into()), (20, "r2".into())]), block_keys: HashMap::from([(11, "b1".into()), (12, "b2".into())]), rects: HashMap::new(), parents: HashMap::new(), children: HashMap::new() };
        h.parents.insert(10, 1); h.parents.insert(20, 1); h.parents.insert(11, 10); h.parents.insert(12, 10); h.parents.insert(111, 11); h.parents.insert(112, 11);
        h.children.insert(11, vec![111, 112]);
        h.rects.insert(1, AnchorRect { top: 0.0, height: 1000.0 });
        h.rects.insert(10, AnchorRect { top: 50.0, height: 200.0 });
        h.rects.insert(20, AnchorRect { top: 300.0, height: 200.0 });
        h.rects.insert(11, AnchorRect { top: 60.0, height: 100.0 });
        h.rects.insert(12, AnchorRect { top: 170.0, height: 50.0 });
        h.rects.insert(111, AnchorRect { top: 65.0, height: 20.0 });
        h.rects.insert(112, AnchorRect { top: 90.0, height: 20.0 });
        h
    }

    #[core::prelude::v1::test]
    fn picks_resolves_and_maps_paths() {
        let h = host();
        let picked = pick_anchor(&h, 1, 95.0, PickOptions::default()).unwrap();
        assert_eq!(picked.path, AnchorPath { row: "r1".into(), block: Some("b1".into()), child: Some(1) });
        assert_eq!(picked.offset, -5.0);
        assert_eq!(picked.row_offset, Some(-45.0));
        assert_eq!(resolve_anchor(&h, 1, &picked.path), Some(112));
        assert_eq!(path_of_anchor(&h, 1, 112), Some(picked.path.clone()));
        let row_only = pick_anchor(&h, 1, 10.0, PickOptions::default()).unwrap();
        assert_eq!(row_only.el, 10);
        assert_eq!(row_only.path, AnchorPath { row: "r1".into(), block: None, child: None });
        let below = pick_anchor(&h, 1, 260.0, PickOptions::default()).unwrap();
        assert_eq!(below.path.row, "r2");
        assert_eq!(below.path.block, None);
        assert_eq!(below.offset, 40.0);
        assert!(pick_anchor(&h, 1, 600.0, PickOptions::default()).is_none());
        assert!(resolved_exactly(&h, 112, &picked.path));
        assert!(resolved_exactly(&h, 11, &AnchorPath { row: "r1".into(), block: Some("b1".into()), child: None }));
        assert!(!resolved_exactly(&h, 11, &picked.path));
        assert!(same_anchor_path(Some(&picked.path), Some(&picked.path.clone())));
    }
}