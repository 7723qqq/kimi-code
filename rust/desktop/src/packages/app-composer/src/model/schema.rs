//! Port of `packages/app-composer/src/model/schema.ts`.
//!
//! The TS file defines the ProseMirror schema and its six node constructors.
//! Rust models the same node set with the `PmInline` inline model from
//! `positionMapping`, so the constructors below build those values directly.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::model::positionMapping::PmInline;

pub const TS_SOURCE: &str = "packages/app-composer/src/model/schema.ts";
pub const TS_LINES: usize = 148;

pub const TS_FUNCTIONS: &[&str] = &["mentionNode", "attachmentNode", "quoteNode", "browserReferenceNode", "pastedTextNode", "linkNode"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("mentionNode", "function"),
    ("attachmentNode", "function"),
    ("quoteNode", "function"),
    ("browserReferenceNode", "function"),
    ("pastedTextNode", "function"),
    ("linkNode", "function"),
];

/// Schema node names in the TS declaration order.
pub const COMPOSER_NODE_NAMES: &[&str] = &[
    "doc",
    "paragraph",
    "text",
    "browser_reference",
    "mention",
    "attachment",
    "quote",
    "pasted_text",
    "link",
];

/// Inline atom node names (everything except doc/paragraph/text).
pub const COMPOSER_INLINE_ATOMS: &[&str] = &[
    "browser_reference",
    "mention",
    "attachment",
    "quote",
    "pasted_text",
    "link",
];

pub fn mention_node(kind: &str, name: &str, path: &str, raw_dest: Option<&str>) -> PmInline {
    PmInline::Mention {
        kind: kind.to_string(),
        name: name.to_string(),
        path: path.to_string(),
        raw_dest: raw_dest.map(str::to_string),
    }
}

pub fn attachment_node(att_id: &str, name: &str, kind: &str, comment: Option<&str>) -> PmInline {
    PmInline::Attachment {
        att_id: att_id.to_string(),
        name: name.to_string(),
        kind: kind.to_string(),
        comment: comment.map(str::to_string),
    }
}

pub fn quote_node(text: &str, comment: &str, source: &str) -> PmInline {
    PmInline::Quote {
        text: text.to_string(),
        comment: if comment.is_empty() { None } else { Some(comment.to_string()) },
        source: if source.is_empty() { None } else { Some(source.to_string()) },
    }
}

pub fn browser_reference_node(ref_id: &str, label: &str) -> PmInline {
    PmInline::BrowserReference { label: label.to_string(), ref_id: ref_id.to_string() }
}

pub fn pasted_text_node(text: &str) -> PmInline {
    PmInline::PastedText(text.to_string())
}

pub fn link_node(href: &str, label: &str) -> PmInline {
    let attrs = crate::packages::app_composer::src::features::link::url::create_link_attrs(href, Some(label));
    PmInline::Link {
        href: href.to_string(), label: label.to_string(),
        kind: attrs.as_ref().map(|attrs| attrs.kind.clone()).unwrap_or_else(|| "web".into()),
        custom_label: attrs.and_then(|attrs| attrs.custom_label),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_composer::src::model::positionMapping::{
        serialize_attachment, serialize_mention, serialize_quote,
    };
    use crate::packages::app_composer::src::model::wire_codec::{serialize_browser_reference_wire, serialize_pasted_text};

    #[core::prelude::v1::test]
    fn constructors_build_the_wire_nodes() {
        let mention = mention_node("file", "a.rs", "/repo/a.rs", None);
        assert_eq!(mention.serialized(), serialize_mention("file", "a.rs", "/repo/a.rs", None));
        assert_eq!(mention.node_size(), 1);

        let attachment = attachment_node("att1", "n.png", "image", Some("why"));
        assert_eq!(attachment.serialized(), serialize_attachment("att1", "n.png", Some("why")));

        let quote = quote_node("hello", "", "");
        assert_eq!(quote.serialized(), serialize_quote("hello", None, None));
        let quote_with_source = quote_node("hello", "c", "s");
        assert_eq!(quote_with_source.serialized(), serialize_quote("hello", Some("c"), Some("s")));

        let browser = browser_reference_node("r 1", "Page");
        assert_eq!(browser.serialized(), serialize_browser_reference_wire("Page", "r 1"));

        let pasted = pasted_text_node("x y");
        assert_eq!(pasted.serialized(), serialize_pasted_text("x y"));

        let link = link_node("https://example.com", "Example");
        assert_eq!(link.serialized(), "[Example](https://example.com)");
    }

    #[core::prelude::v1::test]
    fn node_tables_match_the_schema() {
        assert_eq!(COMPOSER_NODE_NAMES.len(), 9);
        assert_eq!(COMPOSER_INLINE_ATOMS.len(), 6);
        assert!(COMPOSER_NODE_NAMES.contains(&"doc"));
        assert!(COMPOSER_INLINE_ATOMS.contains(&"browser_reference"));
    }
}
