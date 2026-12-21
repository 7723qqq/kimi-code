//! Port of packages/app-composer/src/model/quoteBlocks.ts.

use super::wire_codec::serialize_quote_wire;
use std::sync::atomic::{AtomicBool, Ordering};

static SELECTION_QUOTE_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn selection_quote_enabled() -> bool {
    SELECTION_QUOTE_ENABLED.load(Ordering::Relaxed)
}

pub fn set_selection_quote_enabled_for_tests(value: bool) {
    SELECTION_QUOTE_ENABLED.store(value, Ordering::Relaxed);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerTextBlock {
    Quote {
        text: String,
        source: Option<String>,
        comment: Option<String>,
        comment_sep: Option<String>,
    },
    Inline { text: String },
    Sep { text: String },
}

impl ComposerTextBlock {
    pub fn text(&self) -> &str {
        match self {
            Self::Quote { text, .. } => text,
            Self::Inline { text } => text,
            Self::Sep { text } => text,
        }
    }
}

pub fn encode_quote_source_header(source: &str) -> String {
    source.replace('%', "%25").replace('\n', "%0A").replace('\r', "%0D")
}

pub fn decode_quote_source_header(encoded: &str) -> String {
    encoded.replace("%0A", "\n").replace("%0D", "\r").replace("%25", "%")
}

fn quote_block_content(chunk: &str) -> Option<(String, Option<String>)> {
    let mut body = chunk;
    let mut source: Option<String> = None;
    let first_break = chunk.find('\n');
    let first_line = match first_break {
        Some(index) => &chunk[..index],
        None => chunk,
    };
    if let Some(rest) = first_line.strip_prefix("from: ") {
        if !rest.is_empty() {
            source = Some(decode_quote_source_header(rest));
            body = match first_break {
                Some(index) => &chunk[index + 1..],
                None => "",
            };
        }
    }
    let mut contents = Vec::new();
    for line in body.split('\n') {
        if let Some(rest) = line.strip_prefix("> ") {
            contents.push(rest);
            continue;
        }
        if line == ">" {
            contents.push("");
            continue;
        }
        return None;
    }
    Some((contents.join("\n"), source))
}

fn split_lines_keep_separators(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            let run_start = i;
            while i < bytes.len() && bytes[i] == b'\n' {
                i += 1;
            }
            if i - run_start >= 2 {
                parts.push(text[start..run_start].to_string());
                parts.push(text[run_start..i].to_string());
                start = i;
            }
        } else {
            i += 1;
        }
    }
    parts.push(text[start..].to_string());
    parts
}

fn is_separator_part(part: &str) -> bool {
    part.len() >= 2 && part.bytes().all(|byte| byte == b'\n')
}

fn has_composer_link(chunk: &str) -> bool {
    for (index, _) in chunk.match_indices("](") {
        let dest = &chunk[index + 2..];
        if dest.starts_with("kimi-code-composer://") || dest.starts_with("kimi-code://") {
            return true;
        }
    }
    false
}

fn is_plain_comment_chunk(chunk: &str) -> bool {
    !has_composer_link(chunk)
}

pub fn split_quote_blocks(text: &str) -> Vec<ComposerTextBlock> {
    let mut raw: Vec<ComposerTextBlock> = Vec::new();
    for part in split_lines_keep_separators(text) {
        if part.is_empty() {
            continue;
        }
        if is_separator_part(&part) {
            raw.push(ComposerTextBlock::Sep { text: part });
            continue;
        }
        let quote = if selection_quote_enabled() {
            quote_block_content(&part)
        } else {
            None
        };
        match quote {
            None => raw.push(ComposerTextBlock::Inline { text: part }),
            Some((quote_text, source)) => raw.push(ComposerTextBlock::Quote {
                text: quote_text,
                source,
                comment: None,
                comment_sep: None,
            }),
        }
    }
    let mut blocks = Vec::new();
    let mut i = 0usize;
    while i < raw.len() {
        let block = raw[i].clone();
        let merge = match &block {
            ComposerTextBlock::Quote { .. } => match (raw.get(i + 1), raw.get(i + 2)) {
                (
                    Some(ComposerTextBlock::Sep { text: sep }),
                    Some(ComposerTextBlock::Inline { text: comment }),
                ) if sep == "\n\n" && is_plain_comment_chunk(comment) => {
                    Some((sep.clone(), comment.clone()))
                }
                _ => None,
            },
            _ => None,
        };
        if let (
            ComposerTextBlock::Quote { text, source, .. },
            Some((sep, comment)),
        ) = (&block, merge)
        {
            blocks.push(ComposerTextBlock::Quote {
                text: text.clone(),
                source: source.clone(),
                comment: Some(comment),
                comment_sep: Some(sep),
            });
            i += 3;
            continue;
        }
        blocks.push(block);
        i += 1;
    }
    blocks
}

pub fn build_quote_wire_lines(text: &str) -> String {
    text.split('\n')
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn pad_quote_block_suffixes(text: &str) -> String {
    if !selection_quote_enabled() {
        return text.to_string();
    }
    let parts = split_lines_keep_separators(text);
    let mut has_content_after = vec![false; parts.len()];
    let mut seen_content = false;
    for i in (0..parts.len()).rev() {
        has_content_after[i] = seen_content;
        let part = &parts[i];
        if !part.is_empty() && !is_separator_part(part) {
            seen_content = true;
        }
    }
    let mut out = String::new();
    for i in 0..parts.len() {
        let part = &parts[i];
        if part.is_empty() {
            continue;
        }
        if is_separator_part(part) {
            let prev = parts.get(i.wrapping_sub(1)).map(String::as_str).unwrap_or("");
            if has_content_after[i] && part.len() < 3 && quote_block_content(prev).is_some() {
                out.push_str("\n\n\n");
            } else {
                out.push_str(part);
            }
            continue;
        }
        out.push_str(part);
    }
    out
}

pub fn revive_quote_block_links(text: &str) -> String {
    let blocks = split_quote_blocks(text);
    let mut fold_sep = vec![false; blocks.len()];
    for i in 0..blocks.len() {
        if let ComposerTextBlock::Sep { text: sep } = &blocks[i] {
            let prev_quote = matches!(blocks.get(i.wrapping_sub(1)), Some(ComposerTextBlock::Quote { .. }));
            let next_quote = matches!(blocks.get(i + 1), Some(ComposerTextBlock::Quote { .. }));
            if sep == "\n\n" && i > 0 && prev_quote && next_quote {
                fold_sep[i] = true;
            }
        }
    }
    let mut out = String::new();
    for (i, block) in blocks.iter().enumerate() {
        if fold_sep[i] {
            out.push(' ');
            continue;
        }
        match block {
            ComposerTextBlock::Quote { text, source, comment, .. } => {
                out.push_str(&serialize_quote_wire(
                    text,
                    comment.as_deref().unwrap_or(""),
                    source.as_deref().unwrap_or(""),
                ));
            }
            ComposerTextBlock::Inline { text } => out.push_str(text),
            ComposerTextBlock::Sep { text } => out.push_str(text),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn encodes_and_decodes_source_headers() {
        let source = "a%b\nc\r";
        let encoded = encode_quote_source_header(source);
        assert_eq!(encoded, "a%25b%0Ac%0D");
        assert_eq!(decode_quote_source_header(&encoded), source);
    }

    #[core::prelude::v1::test]
    fn splits_quote_and_comment_blocks() {
        let blocks = split_quote_blocks("> hello\n> world\n\nnice point\n\nplain");
        assert_eq!(blocks.len(), 3);
        assert_eq!(
            blocks[0],
            ComposerTextBlock::Quote {
                text: "hello\nworld".to_string(),
                source: None,
                comment: Some("nice point".to_string()),
                comment_sep: Some("\n\n".to_string()),
            }
        );
        assert_eq!(blocks[1], ComposerTextBlock::Sep { text: "\n\n".to_string() });
        assert_eq!(blocks[2], ComposerTextBlock::Inline { text: "plain".to_string() });
        let with_source = split_quote_blocks("from: a%25b%0Ac\n> q\n>");
        assert_eq!(
            with_source[0],
            ComposerTextBlock::Quote {
                text: "q\n".to_string(),
                source: Some("a%b\nc".to_string()),
                comment: None,
                comment_sep: None,
            }
        );
        let link_comment = split_quote_blocks("> q\n\nsee [x](kimi-code-composer://attachments/a1)");
        assert_eq!(link_comment.len(), 3);
        assert!(matches!(link_comment[0], ComposerTextBlock::Quote { comment: None, .. }));
        let inline_arrow = split_quote_blocks("plain text\nnot > quoted");
        assert!(matches!(inline_arrow[0], ComposerTextBlock::Inline { .. }));
    }

    #[core::prelude::v1::test]
    fn pads_and_builds_quote_lines() {
        assert_eq!(build_quote_wire_lines("a\nb"), "> a\n> b");
        assert_eq!(pad_quote_block_suffixes("> a\n\nb"), "> a\n\n\nb");
        assert_eq!(pad_quote_block_suffixes("> a\n\n"), "> a\n\n");
        assert_eq!(pad_quote_block_suffixes("plain\n\nb"), "plain\n\nb");
        assert_eq!(pad_quote_block_suffixes("> a\n\n\nb"), "> a\n\n\nb");
    }

    #[core::prelude::v1::test]
    fn revives_quote_links_and_folds_adjacent_separator() {
        let revived = revive_quote_block_links("> a\n\n> b");
        assert_eq!(revived.matches("kimi-code-composer://quote/").count(), 2);
        assert!(revived.contains(") ") || revived.contains(") ["));
        let single = revive_quote_block_links("> a\n\ncomment");
        assert!(single.starts_with("[a](kimi-code-composer://quote/"));
        assert!(single.contains("?comment=comment"));
        assert!(!single.contains("\n\ncomment"));
    }
}