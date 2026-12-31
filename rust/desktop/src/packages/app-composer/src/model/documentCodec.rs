//! Port of `packages/app-composer/src/model/documentCodec.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-composer/src/model/documentCodec.ts";
pub const TS_LINES: usize = 39;

#[derive(Clone, Debug, PartialEq)]
pub enum InlineSegment {
    Mention { attrs: Value, raw_dest: String },
    Attachment(Value),
    Quote(Value),
    BrowserReference(Value),
    PastedText(Value),
    Link(Value),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ComposerDocNode {
    Doc { content: Vec<ComposerDocNode> },
    Paragraph { content: Vec<ComposerDocNode> },
    Text(String),
    Mention { attrs: Value, raw_dest: Option<String> },
    Attachment(Value),
    Quote(Value),
    BrowserReference(Value),
    PastedText(Value),
    Link(Value),
}

#[derive(Clone, Debug, Default)]
pub struct TextToDocOptions {
    pub revive_mentions: bool,
}

pub trait InlineCodecHost {
    fn split_inline_segments(&self, line: &str) -> Vec<InlineSegment>;
    fn mention_action_path(&self, raw_dest: &str) -> String;
}

pub fn line_to_inline_nodes(line: &str, host: &impl InlineCodecHost) -> Vec<ComposerDocNode> {
    if line.is_empty() {
        return vec![];
    }
    host.split_inline_segments(line)
        .into_iter()
        .map(|segment| match segment {
            InlineSegment::Mention { attrs, raw_dest } => {
                let kind = attrs.get("kind").and_then(Value::as_str).unwrap_or("");
                let raw = if kind != "skill" && host.mention_action_path(&raw_dest) != raw_dest {
                    Some(raw_dest)
                } else {
                    None
                };
                ComposerDocNode::Mention { attrs, raw_dest: raw }
            }
            InlineSegment::Attachment(attrs) => ComposerDocNode::Attachment(attrs),
            InlineSegment::Quote(attrs) => ComposerDocNode::Quote(attrs),
            InlineSegment::BrowserReference(attrs) => ComposerDocNode::BrowserReference(attrs),
            InlineSegment::PastedText(attrs) => ComposerDocNode::PastedText(attrs),
            InlineSegment::Link(attrs) => ComposerDocNode::Link(attrs),
            InlineSegment::Text(value) => ComposerDocNode::Text(value),
        })
        .collect()
}

pub fn text_to_doc_with(text: &str, opts: &TextToDocOptions, host: &impl InlineCodecHost) -> ComposerDocNode {
    let content = text
        .split('\n')
        .map(|line| {
            if line.is_empty() {
                ComposerDocNode::Paragraph { content: vec![] }
            } else {
                ComposerDocNode::Paragraph {
                    content: if opts.revive_mentions {
                        line_to_inline_nodes(line, host)
                    } else {
                        vec![ComposerDocNode::Text(line.to_string())]
                    },
                }
            }
        })
        .collect();
    ComposerDocNode::Doc { content }
}

fn collect_text(node: &ComposerDocNode, out: &mut String) {
    match node {
        ComposerDocNode::Doc { content } => {
            for (i, child) in content.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                collect_text(child, out);
            }
        }
        ComposerDocNode::Paragraph { content } => {
            for child in content { collect_text(child, out); }
        }
        ComposerDocNode::Text(text) => out.push_str(text),
        ComposerDocNode::Mention { attrs, raw_dest } => out.push_str(&crate::packages::app_composer::src::model::positionMapping::serialize_mention(
            attrs.get("kind").and_then(Value::as_str).unwrap_or("file"),
            attrs.get("name").and_then(Value::as_str).unwrap_or(""),
            attrs.get("path").and_then(Value::as_str).unwrap_or(""),
            raw_dest.as_deref().or_else(|| attrs.get("rawDest").and_then(Value::as_str)),
        )),
        ComposerDocNode::Attachment(attrs) => out.push_str(&crate::packages::app_composer::src::model::positionMapping::serialize_attachment(
            attrs.get("attId").and_then(Value::as_str).unwrap_or(""),
            attrs.get("name").and_then(Value::as_str).unwrap_or(""),
            attrs.get("comment").and_then(Value::as_str),
        )),
        ComposerDocNode::Quote(attrs) => out.push_str(&crate::packages::app_composer::src::model::positionMapping::serialize_quote(
            attrs.get("text").and_then(Value::as_str).unwrap_or(""),
            attrs.get("comment").and_then(Value::as_str),
            attrs.get("source").and_then(Value::as_str),
        )),
        ComposerDocNode::BrowserReference(attrs) => out.push_str(&crate::packages::app_composer::src::model::wire_codec::serialize_browser_reference_wire(
            attrs.get("label").and_then(Value::as_str).unwrap_or(""),
            attrs.get("refId").and_then(Value::as_str).unwrap_or(""),
        )),
        ComposerDocNode::PastedText(attrs) => out.push_str(&crate::packages::app_composer::src::model::wire_codec::serialize_pasted_text(attrs.get("text").and_then(Value::as_str).unwrap_or(""))),
        ComposerDocNode::Link(attrs) => out.push_str(&crate::packages::app_composer::src::model::positionMapping::serialize_link(
            attrs.get("href").and_then(Value::as_str).unwrap_or(""),
            attrs.get("label").and_then(Value::as_str).unwrap_or(""),
        )),
    }
}

pub fn text_to_doc(text: &str) -> ComposerDocNode {
    struct IdentityHost;
    impl InlineCodecHost for IdentityHost {
        fn split_inline_segments(&self, line: &str) -> Vec<InlineSegment> { vec![InlineSegment::Text(line.to_string())] }
        fn mention_action_path(&self, raw_dest: &str) -> String { raw_dest.to_string() }
    }
    text_to_doc_with(text, &TextToDocOptions::default(), &IdentityHost)
}

pub fn doc_to_text(doc: &ComposerDocNode) -> String {
    let mut out = String::new();
    collect_text(doc, &mut out);
    out
}

/// Production host for `text_to_doc_with`: splits lines with the real
/// `inlineLinks::split_inline_segments` and normalizes mention destinations
/// through `wireCodec::mention_action_path`, mirroring the TS
/// `lineToInlineNodes` + `textToDoc` pair.
pub struct InlineLinksCodecHost {
    pub attachment_kinds: Option<crate::packages::app_composer::src::model::inlineLinks::AttachmentKindSource>,
}

impl InlineLinksCodecHost {
    pub fn new() -> Self {
        Self { attachment_kinds: None }
    }
}

impl Default for InlineLinksCodecHost {
    fn default() -> Self {
        Self::new()
    }
}

impl InlineCodecHost for InlineLinksCodecHost {
    fn split_inline_segments(&self, line: &str) -> Vec<InlineSegment> {
        crate::packages::app_composer::src::model::inlineLinks::split_inline_segments(
            line,
            self.attachment_kinds.as_ref(),
        )
        .into_iter()
        .map(|segment| match segment {
            crate::packages::app_composer::src::model::inlineLinks::InlineSegment::Mention { attrs, raw_dest } => {
                InlineSegment::Mention { attrs, raw_dest }
            }
            crate::packages::app_composer::src::model::inlineLinks::InlineSegment::Attachment { attrs, .. } => {
                InlineSegment::Attachment(attrs)
            }
            crate::packages::app_composer::src::model::inlineLinks::InlineSegment::Quote { attrs, .. } => {
                InlineSegment::Quote(attrs)
            }
            crate::packages::app_composer::src::model::inlineLinks::InlineSegment::BrowserReference { attrs, .. } => {
                InlineSegment::BrowserReference(attrs)
            }
            crate::packages::app_composer::src::model::inlineLinks::InlineSegment::PastedText { attrs, .. } => {
                InlineSegment::PastedText(attrs)
            }
            crate::packages::app_composer::src::model::inlineLinks::InlineSegment::Link { attrs, .. } => {
                let mut value = serde_json::json!({ "href": attrs.href, "label": attrs.label, "kind": attrs.kind });
                if let Some(custom) = attrs.custom_label { value["customLabel"] = serde_json::json!(custom); }
                InlineSegment::Link(value)
            }
            crate::packages::app_composer::src::model::inlineLinks::InlineSegment::Text(value) => {
                InlineSegment::Text(value)
            }
        })
        .collect()
    }

    fn mention_action_path(&self, raw_dest: &str) -> String {
        crate::packages::app_composer::src::model::wire_codec::mention_action_path(raw_dest)
    }
}

/// TS `textToDoc(text, { reviveMentions: true })` through the real inline-link host.
pub fn text_to_doc_revived(text: &str) -> ComposerDocNode {
    text_to_doc_with(
        text,
        &TextToDocOptions { revive_mentions: true },
        &InlineLinksCodecHost::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Links;
    impl InlineCodecHost for Links {
        fn split_inline_segments(&self, line: &str) -> Vec<InlineSegment> {
            if let Some(rest) = line.strip_prefix("[m]") {
                vec![InlineSegment::Mention { attrs: json!({"kind": "file"}), raw_dest: rest.to_string() }]
            } else {
                vec![InlineSegment::Text(line.to_string())]
            }
        }
        fn mention_action_path(&self, raw_dest: &str) -> String { format!("normalized:{raw_dest}") }
    }

    #[core::prelude::v1::test]
    fn builds_paragraphs_and_round_trips_text() {
        let doc = text_to_doc("hello\n\nworld");
        assert_eq!(doc, ComposerDocNode::Doc { content: vec![
            ComposerDocNode::Paragraph { content: vec![ComposerDocNode::Text("hello".into())] },
            ComposerDocNode::Paragraph { content: vec![] },
            ComposerDocNode::Paragraph { content: vec![ComposerDocNode::Text("world".into())] },
        ]});
        assert_eq!(doc_to_text(&doc), "hello\n\nworld");
        let revived = text_to_doc_with("a\n[m]/x\nb", &TextToDocOptions { revive_mentions: true }, &Links);
        if let ComposerDocNode::Doc { content } = &revived {
            match &content[1] {
                ComposerDocNode::Paragraph { content } => {
                    assert_eq!(content[0], ComposerDocNode::Mention { attrs: json!({"kind": "file"}), raw_dest: Some("/x".into()) });
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(doc_to_text(&revived), "a\n[](/x)\nb");
    }

    #[core::prelude::v1::test]
    fn revives_real_inline_links_through_the_production_host() {
        let doc = text_to_doc_revived("see [Page](kimi-code-composer://browser-references/r1) and [f](kimi-code-composer://attachments/a1)");
        let ComposerDocNode::Doc { content } = &doc else {
            panic!("unexpected {doc:?}");
        };
        let ComposerDocNode::Paragraph { content: inline } = &content[0] else {
            panic!("unexpected {content:?}");
        };
        assert!(matches!(&inline[0], ComposerDocNode::Text(t) if t == "see "));
        match &inline[1] {
            ComposerDocNode::BrowserReference(attrs) => assert_eq!(attrs["refId"], json!("r1")),
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(&inline[2], ComposerDocNode::Text(t) if t == " and "));
        match &inline[3] {
            ComposerDocNode::Attachment(attrs) => {
                assert_eq!(attrs["attId"], json!("a1"));
                assert_eq!(attrs["kind"], json!("file"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}