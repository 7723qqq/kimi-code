//! Pure text helpers from packages/app-composer/src/model/clipboard.ts.

use super::quote_blocks::{build_quote_wire_lines, encode_quote_source_header};
use super::wire_codec::serialize_quote_wire;

pub fn parse_clipboard_text(text: &str) -> String {
    normalize_clipboard_text(text)
}

pub fn serialize_clipboard_slice(text: &str, comment: &str, source: &str) -> String {
    quote_wire_text_from_wire_fields(text, comment, source)
}

pub fn normalize_clipboard_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn quote_wire_text(text: &str, comment: &str, source: &str) -> String {
    let header = if !source.is_empty() {
        format!("from: {}\n", encode_quote_source_header(source))
    } else {
        String::new()
    };
    let comment_suffix = if !comment.is_empty() {
        format!("\n\n{comment}")
    } else {
        String::new()
    };
    format!("{header}{}{comment_suffix}", build_quote_wire_lines(text))
}

pub fn quote_wire_text_from_wire_fields(text: &str, comment: &str, source: &str) -> String {
    if comment.is_empty() && source.is_empty() {
        serialize_quote_wire(text, "", "")
    } else {
        quote_wire_text(text, comment, source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_crlf_and_cr() {
        assert_eq!(normalize_clipboard_text("a\r\nb\rc"), "a\nb\nc");
        assert_eq!(normalize_clipboard_text("plain"), "plain");
    }

    #[core::prelude::v1::test]
    fn serializes_quote_wire_text() {
        assert_eq!(quote_wire_text("a\nb", "note", "a%b"), "from: a%25b\n> a\n> b\n\nnote");
        assert_eq!(quote_wire_text("a", "", ""), "> a");
        assert_eq!(quote_wire_text("a", "", "src"), "from: src\n> a");
    }
}