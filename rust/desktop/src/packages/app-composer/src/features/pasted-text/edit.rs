//! Port of `packages/app-composer/src/features/pasted-text/edit.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-composer/src/features/pasted-text/edit.ts";
pub const TS_LINES: usize = 19;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastedTextNode {
    pub node_type: &'static str,
    pub node_size: usize,
    pub attrs: serde_json::Value,
}

pub trait PastedTextEditorView {
    fn pos_at_dom(&self, pill_index: usize, offset: usize) -> Option<usize>;
    fn node_at(&self, pos: usize) -> Option<PastedTextNode>;
    fn delete_range(&mut self, from: usize, to: usize);
    fn set_node_markup(&mut self, pos: usize, attrs: serde_json::Value);
    fn dispatch(&mut self);
}

#[derive(Default)]
pub struct EmptyPastedTextEditorView;

impl PastedTextEditorView for EmptyPastedTextEditorView {
    fn pos_at_dom(&self, _pill_index: usize, _offset: usize) -> Option<usize> { None }
    fn node_at(&self, _pos: usize) -> Option<PastedTextNode> { None }
    fn delete_range(&mut self, _from: usize, _to: usize) {}
    fn set_node_markup(&mut self, _pos: usize, _attrs: serde_json::Value) {}
    fn dispatch(&mut self) {}
}

pub fn normalize_pasted_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn update_pasted_text_pill(view: &mut impl PastedTextEditorView, pill_index: usize, text: &str) -> bool {
    let Some(pos) = view.pos_at_dom(pill_index, 0) else {
        return false;
    };
    let Some(node) = view.node_at(pos) else {
        return false;
    };
    if node.node_type != "pasted_text" {
        return false;
    }
    let normalized = normalize_pasted_text(text);
    if normalized.is_empty() {
        view.delete_range(pos, pos + node.node_size);
    } else {
        let mut attrs = node.attrs.clone();
        if let serde_json::Value::Object(ref mut map) = attrs {
            map.insert("text".to_string(), serde_json::Value::String(normalized));
        } else {
            let mut map = serde_json::Map::new();
            map.insert("text".to_string(), serde_json::Value::String(normalized));
            attrs = serde_json::Value::Object(map);
        }
        view.set_node_markup(pos, attrs);
    }
    view.dispatch();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Default)]
    struct View {
        pos: Option<usize>,
        node: Option<PastedTextNode>,
        deleted: Option<(usize, usize)>,
        markup: Option<(usize, serde_json::Value)>,
        dispatched: usize,
    }
    impl PastedTextEditorView for View {
        fn pos_at_dom(&self, _: usize, _: usize) -> Option<usize> { self.pos }
        fn node_at(&self, _: usize) -> Option<PastedTextNode> { self.node.clone() }
        fn delete_range(&mut self, from: usize, to: usize) { self.deleted = Some((from, to)); }
        fn set_node_markup(&mut self, pos: usize, attrs: serde_json::Value) { self.markup = Some((pos, attrs)); }
        fn dispatch(&mut self) { self.dispatched += 1; }
    }

    #[core::prelude::v1::test]
    fn updates_or_deletes_pill() {
        assert_eq!(normalize_pasted_text("a\r\nb\rc"), "a\nb\nc");
        let mut view = View::default();
        assert!(!update_pasted_text_pill(&mut view, 0, "x"));
        view.pos = Some(5);
        view.node = Some(PastedTextNode { node_type: "other", node_size: 2, attrs: json!({}) });
        assert!(!update_pasted_text_pill(&mut view, 0, "x"));
        view.node = Some(PastedTextNode { node_type: "pasted_text", node_size: 4, attrs: json!({"id": "p"}) });
        assert!(update_pasted_text_pill(&mut view, 0, "a\r\nb"));
        assert_eq!(view.markup, Some((5, json!({"id": "p", "text": "a\nb"}))));
        assert_eq!(view.dispatched, 1);
        assert!(update_pasted_text_pill(&mut view, 0, ""));
        assert_eq!(view.deleted, Some((5, 9)));
        assert_eq!(view.dispatched, 2);
    }
}