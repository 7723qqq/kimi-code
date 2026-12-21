//! Port of packages/app-core/src/lib/textElements.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::HashMap;

pub fn textAttributes(raw: &str, allow: &dyn Fn(char) -> bool) -> HashMap<String, String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut attributes = HashMap::new();
    let mut i = 0;
    while i < chars.len() {
        if !allow(chars[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && allow(chars[i]) {
            i += 1;
        }
        if i >= chars.len() || chars[i] != '=' || i + 1 >= chars.len() || chars[i + 1] != '"' {
            continue;
        }
        let value_start = i + 2;
        let Some(rel_end) = chars[value_start..].iter().position(|c| *c == '"') else {
            break;
        };
        let end = value_start + rel_end;
        let name: String = chars[start..i].iter().collect();
        let value: String = chars[value_start..end].iter().collect();
        attributes.insert(name, value);
        i = end + 1;
    }
    attributes
}

pub fn firstDelimitedText(text: &str, opening: &str, closing: &str) -> Option<String> {
    let start = text.find(opening)?;
    let content_start = start + opening.len();
    let end_rel = text[content_start..].find(closing)?;
    Some(text[content_start..content_start + end_rel].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_attributes_and_delimited_text() {
        let attrs = textAttributes(" a=\"1\" b=\"2\"", &|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        assert_eq!(attrs.get("a").map(String::as_str), Some("1"));
        assert_eq!(attrs.get("b").map(String::as_str), Some("2"));
        assert_eq!(firstDelimitedText("x<summary>hi</summary>y", "<summary>", "</summary>").as_deref(), Some("hi"));
        assert!(firstDelimitedText("none", "<a>", "</a>").is_none());
    }
}