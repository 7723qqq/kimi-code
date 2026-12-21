//! Port of packages/app-composer/src/transcript/snapshotBlocks.ts.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum SnapshotInlineSegment {
    Text {
        value: String,
    },
    Mention {
        attrs: Value,
        raw_dest: String,
    },
    Attachment {
        attrs: Value,
        raw_dest: String,
    },
    BrowserReference {
        attrs: Value,
        raw_dest: String,
    },
    PastedText {
        attrs: Value,
        raw_dest: String,
    },
}

impl SnapshotInlineSegment {
    pub fn is_attachment(&self) -> bool {
        matches!(self, Self::Attachment { .. })
    }

    pub fn attrs(&self) -> Option<&Value> {
        match self {
            Self::Text { .. } => None,
            Self::Mention { attrs, .. }
            | Self::Attachment { attrs, .. }
            | Self::BrowserReference { attrs, .. }
            | Self::PastedText { attrs, .. } => Some(attrs),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ComposerRenderBlock {
    Quote {
        text: String,
        comment: Option<String>,
        source: Option<String>,
    },
    Sep {
        text: String,
    },
    Inline {
        text: String,
        segments: Vec<SnapshotInlineSegment>,
        annotation: bool,
    },
}

fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().map(|n| n != 0.0).unwrap_or(false),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

pub fn snapshot_render_blocks(snapshot: &Value) -> Vec<ComposerRenderBlock> {
    let mut blocks = Vec::new();
    let Some(paragraphs) = snapshot
        .get("doc")
        .and_then(|doc| doc.get("content"))
        .and_then(Value::as_array)
    else {
        return blocks;
    };
    for (index, paragraph) in paragraphs.iter().enumerate() {
        if index > 0 {
            blocks.push(ComposerRenderBlock::Sep { text: "\n".to_string() });
        }
        let mut segments: Vec<SnapshotInlineSegment> = Vec::new();
        if let Some(nodes) = paragraph.get("content").and_then(Value::as_array) {
            for node in nodes {
                let Some(node_type) = node.get("type").and_then(Value::as_str) else {
                    continue;
                };
                let attrs = node.get("attrs").cloned().unwrap_or(Value::Null);
                match node_type {
                    "text" => segments.push(SnapshotInlineSegment::Text {
                        value: node
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                    }),
                    "mention" => {
                        let raw_dest = attrs
                            .get("rawDest")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        segments.push(SnapshotInlineSegment::Mention { attrs, raw_dest });
                    }
                    "attachment" => segments.push(SnapshotInlineSegment::Attachment {
                        attrs,
                        raw_dest: String::new(),
                    }),
                    "browser_reference" => {
                        segments.push(SnapshotInlineSegment::BrowserReference {
                            attrs,
                            raw_dest: String::new(),
                        });
                    }
                    "pasted_text" => segments.push(SnapshotInlineSegment::PastedText {
                        attrs,
                        raw_dest: String::new(),
                    }),
                    "quote" => {
                        flush_segments(&mut blocks, &mut segments);
                        blocks.push(ComposerRenderBlock::Quote {
                            text: attrs
                                .get("text")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            comment: attrs
                                .get("comment")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                            source: attrs
                                .get("source")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                        });
                    }
                    _ => {}
                }
            }
        }
        flush_segments(&mut blocks, &mut segments);
    }
    blocks
}

fn flush_segments(blocks: &mut Vec<ComposerRenderBlock>, segments: &mut Vec<SnapshotInlineSegment>) {
    if segments.is_empty() {
        return;
    }
    let annotation = if segments.len() == 1 && segments[0].is_attachment() {
        segments[0]
            .attrs()
            .and_then(|attrs| attrs.get("comment"))
            .map(|comment| js_truthy(Some(comment)))
            .unwrap_or(false)
    } else {
        false
    };
    blocks.push(ComposerRenderBlock::Inline {
        text: String::new(),
        segments: std::mem::take(segments),
        annotation,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn renders_paragraphs_separators_and_inline_segments() {
        let snapshot = json!({
            "doc": {
                "type": "doc",
                "content": [
                    {
                        "type": "paragraph",
                        "content": [
                            {"type": "text", "text": "hi "},
                            {"type": "mention", "attrs": {"kind": "file", "name": "a", "path": "/a", "rawDest": "raw"}},
                            {"type": "attachment", "attrs": {"attId": "a1", "name": "x", "kind": "file", "comment": "note"}},
                            {"type": "browser_reference", "attrs": {"refId": "r1", "label": "L"}},
                            {"type": "pasted_text", "attrs": {"text": "long"}}
                        ]
                    },
                    {
                        "type": "paragraph",
                        "content": [
                            {"type": "quote", "attrs": {"text": "q", "comment": "c", "source": "src"}},
                            {"type": "attachment", "attrs": {"attId": "a2", "name": "y", "kind": "image"}}
                        ]
                    },
                    {"type": "paragraph", "content": []}
                ]
            }
        });
        let blocks = snapshot_render_blocks(&snapshot);
        assert_eq!(blocks.len(), 5);
        assert!(matches!(blocks[0], ComposerRenderBlock::Inline { annotation: false, .. }));
        if let ComposerRenderBlock::Inline { segments, annotation, .. } = &blocks[0] {
            assert_eq!(segments.len(), 5);
            assert!(!annotation);
            assert!(matches!(&segments[0], SnapshotInlineSegment::Text { value } if value == "hi "));
            assert!(matches!(&segments[1], SnapshotInlineSegment::Mention { raw_dest, .. } if raw_dest == "raw"));
            assert!(matches!(&segments[2], SnapshotInlineSegment::Attachment { raw_dest, .. } if raw_dest.is_empty()));
            assert!(matches!(&segments[3], SnapshotInlineSegment::BrowserReference { .. }));
            assert!(matches!(&segments[4], SnapshotInlineSegment::PastedText { .. }));
        }
        assert_eq!(blocks[1], ComposerRenderBlock::Sep { text: "\n".to_string() });
        assert_eq!(
            blocks[2],
            ComposerRenderBlock::Quote {
                text: "q".to_string(),
                comment: Some("c".to_string()),
                source: Some("src".to_string()),
            }
        );
        assert!(matches!(&blocks[3], ComposerRenderBlock::Inline { annotation: false, segments, .. } if segments.len() == 1));
        assert_eq!(blocks[4], ComposerRenderBlock::Sep { text: "\n".to_string() });
    }

    #[core::prelude::v1::test]
    fn marks_single_attachment_segment_with_truthy_comment() {
        let snapshot = json!({
            "doc": {"content": [
                {"type": "paragraph", "content": [
                    {"type": "attachment", "attrs": {"attId": "a", "name": "n", "kind": "file", "comment": "note"}}
                ]},
                {"type": "paragraph", "content": [
                    {"type": "attachment", "attrs": {"attId": "b", "name": "n", "kind": "file", "comment": ""}}
                ]}
            ]}
        });
        let blocks = snapshot_render_blocks(&snapshot);
        assert!(matches!(&blocks[0], ComposerRenderBlock::Inline { annotation: true, .. }));
        assert!(matches!(&blocks[2], ComposerRenderBlock::Inline { annotation: false, .. }));
        assert!(snapshot_render_blocks(&json!({})).is_empty());
    }
}