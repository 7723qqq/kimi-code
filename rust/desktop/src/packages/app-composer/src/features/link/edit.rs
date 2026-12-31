//! Port of `packages/app-composer/src/features/link/edit.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use super::url::{bound_link_label, create_link_attrs, parse_http_url, LinkAttrs};

pub const TS_SOURCE: &str = "packages/app-composer/src/features/link/edit.ts";
pub const TS_LINES: usize = 56;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkEditorNode {
    pub node_type: &'static str,
    pub node_size: usize,
    pub attrs: LinkAttrs,
}

pub trait LinkEditorView {
    fn pos_at_dom(&self, pill_index: usize, offset: usize) -> Option<usize>;
    fn node_at(&self, pos: usize) -> Option<LinkEditorNode>;
    fn replace_with_text(&mut self, from: usize, to: usize, text: String);
    fn set_node_markup(&mut self, pos: usize, attrs: LinkAttrs);
    fn dispatch(&mut self);
    fn is_destroyed(&self) -> bool;
}

#[derive(Default)]
pub struct EmptyLinkEditorView {
    pub destroyed: bool,
}

impl LinkEditorView for EmptyLinkEditorView {
    fn pos_at_dom(&self, _pill_index: usize, _offset: usize) -> Option<usize> { None }
    fn node_at(&self, _pos: usize) -> Option<LinkEditorNode> { None }
    fn replace_with_text(&mut self, _from: usize, _to: usize, _text: String) {}
    fn set_node_markup(&mut self, _pos: usize, _attrs: LinkAttrs) {}
    fn dispatch(&mut self) {}
    fn is_destroyed(&self) -> bool { self.destroyed }
}

fn collapse_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn update_link_pill(
    view: &mut impl LinkEditorView,
    pill_index: usize,
    next: Option<LinkAttrs>,
    mut resolve_link_title: Option<&mut dyn FnMut(&str) -> Option<String>>,
) -> bool {
    let Some(pos) = view.pos_at_dom(pill_index, 0) else {
        return false;
    };
    let Some(node) = view.node_at(pos) else {
        return false;
    };
    if node.node_type != "link" {
        return false;
    }
    let Some(next) = next else {
        let href = node.attrs.href;
        view.replace_with_text(pos, pos + node.node_size, href);
        view.dispatch();
        return true;
    };
    let previous = node.attrs;
    let re_resolve = next.custom_label != Some(true) && next.href != previous.href;
    let applied = if re_resolve {
        create_link_attrs(&next.href, None)
    } else if parse_http_url(&next.href).is_none() || next.label.trim().is_empty() {
        None
    } else {
        Some(LinkAttrs {
            href: next.href.clone(),
            label: bound_link_label(next.label.trim()),
            kind: next.kind.clone(),
            custom_label: next.custom_label,
        })
    };
    let Some(applied) = applied else { return false };
    view.set_node_markup(pos, applied.clone());
    view.dispatch();
    if !re_resolve {
        return true;
    }
    let Some(resolver) = resolve_link_title.as_mut() else { return true };
    let raw_label = resolver(&applied.href);
    if view.is_destroyed() {
        return true;
    }
    let Some(raw_label) = raw_label else { return true };
    let trimmed = collapse_whitespace(&raw_label);
    if trimmed.is_empty() {
        return true;
    }
    let label = bound_link_label(&trimmed);
    let Some(current_pos) = view.pos_at_dom(pill_index, 0) else { return true };
    let Some(current) = view.node_at(current_pos) else { return true };
    if current.node_type != "link" {
        return true;
    }
    let attrs = current.attrs;
    if attrs.href != applied.href || attrs.label != applied.label || attrs.custom_label == Some(true) {
        return true;
    }
    view.set_node_markup(current_pos, LinkAttrs { label, ..attrs });
    view.dispatch();
    true
}

pub fn parse_edited_link(href: &str, label: &str) -> Option<LinkAttrs> {
    create_link_attrs(href.trim(), Some(label.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct View {
        pos: Option<usize>,
        node_type: &'static str,
        node_size: usize,
        attrs: LinkAttrs,
        replaced: Option<(usize, usize, String)>,
        markup: Vec<(usize, LinkAttrs)>,
        dispatches: usize,
        destroyed: bool,
    }

    impl Default for View {
        fn default() -> Self {
            Self {
                pos: Some(10),
                node_type: "link",
                node_size: 3,
                attrs: LinkAttrs {
                    href: "https://github.com/example-org/example-repo/pull/5501".into(),
                    label: "#5501 Add link pills".into(),
                    kind: "github".into(),
                    custom_label: None,
                },
                replaced: None,
                markup: Vec::new(),
                dispatches: 0,
                destroyed: false,
            }
        }
    }

    impl LinkEditorView for View {
        fn pos_at_dom(&self, _pill_index: usize, _offset: usize) -> Option<usize> {
            self.pos
        }
        fn node_at(&self, pos: usize) -> Option<LinkEditorNode> {
            Some(LinkEditorNode { node_type: self.node_type, node_size: self.node_size, attrs: self.attrs.clone() })
        }
        fn replace_with_text(&mut self, from: usize, to: usize, text: String) {
            self.replaced = Some((from, to, text));
        }
        fn set_node_markup(&mut self, pos: usize, attrs: LinkAttrs) {
            self.attrs = attrs.clone();
            self.markup.push((pos, attrs));
        }
        fn dispatch(&mut self) {
            self.dispatches += 1;
        }
        fn is_destroyed(&self) -> bool {
            self.destroyed
        }
    }

    #[core::prelude::v1::test]
    fn parses_edited_links() {
        let parsed = parse_edited_link(" https://example.com/next ", " Renamed ").unwrap();
        assert_eq!(parsed.href, "https://example.com/next");
        assert_eq!(parsed.label, "Renamed");
        assert_eq!(parsed.kind, "web");
        assert_eq!(parsed.custom_label, Some(true));
        assert_eq!(parse_edited_link("not a url", "x"), None);
        let default_label = parse_edited_link("https://github.com/o/r/pull/42", "").unwrap();
        assert_eq!(default_label.label, "#42");
        assert_eq!(default_label.custom_label, None);
    }

    #[core::prelude::v1::test]
    fn rejects_missing_pill_or_wrong_node() {
        let mut view = View::default();
        view.pos = None;
        assert!(!update_link_pill(&mut view, 0, None, None));
        let mut view = View { node_type: "text", ..Default::default() };
        assert!(!update_link_pill(&mut view, 0, None, None));
    }

    #[core::prelude::v1::test]
    fn removes_link_and_restores_text() {
        let mut view = View::default();
        assert!(update_link_pill(&mut view, 0, None, None));
        assert_eq!(view.replaced, Some((10, 13, "https://github.com/example-org/example-repo/pull/5501".into())));
        assert_eq!(view.dispatches, 1);
    }

    #[core::prelude::v1::test]
    fn re_resolves_new_href_and_applies_resolved_label() {
        let mut view = View::default();
        let next = LinkAttrs {
            href: "https://github.com/example-org/example-repo/pull/5502".into(),
            label: "ignored".into(),
            kind: "web".into(),
            custom_label: None,
        };
        let mut resolver = |href: &str| {
            assert_eq!(href, "https://github.com/example-org/example-repo/pull/5502");
            Some("  Fixed   title  ".into())
        };
        assert!(update_link_pill(&mut view, 0, Some(next), Some(&mut resolver)));
        assert_eq!(view.markup.len(), 2);
        assert_eq!(view.markup[0].1.label, "#5502");
        assert_eq!(view.markup[0].1.custom_label, None);
        assert_eq!(view.markup[1].1.label, "Fixed title");
        assert_eq!(view.dispatches, 2);
    }

    #[core::prelude::v1::test]
    fn keeps_label_when_custom_or_unchanged_and_validates_url() {
        let mut view = View::default();
        let same_href = LinkAttrs {
            href: view.attrs.href.clone(),
            label: "  My label ".into(),
            kind: "github".into(),
            custom_label: None,
        };
        let mut resolver = |_: &str| panic!("resolver should not run");
        assert!(update_link_pill(&mut view, 0, Some(same_href), Some(&mut resolver)));
        assert_eq!(view.markup[0].1.label, "My label");
        assert_eq!(view.dispatches, 1);

        let mut view = View::default();
        let custom = LinkAttrs {
            href: "https://example.com/custom".into(),
            label: "Custom".into(),
            kind: "web".into(),
            custom_label: Some(true),
        };
        assert!(update_link_pill(&mut view, 0, Some(custom.clone()), None));
        assert_eq!(view.markup[0].1.label, "Custom");
        assert_eq!(view.markup[0].1.custom_label, Some(true));

        let mut view = View::default();
        let invalid = LinkAttrs { href: "not a url".into(), label: "X".into(), kind: "web".into(), custom_label: None };
        assert!(!update_link_pill(&mut view, 0, Some(invalid), None));

        let mut view = View::default();
        let empty_label = LinkAttrs { href: view.attrs.href.clone(), label: "  ".into(), kind: "github".into(), custom_label: None };
        assert!(!update_link_pill(&mut view, 0, Some(empty_label), None));
    }
}
