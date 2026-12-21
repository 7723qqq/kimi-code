//! Port of packages/app-core/src/client/userMessageText.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::{HashMap, HashSet};

const INLINE_ATTACHMENT_DESTINATION: &str = "](kimi-code-composer://attachments/";

fn mask_image_spans(text: &str) -> String {
    if !text.contains("![") {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut brackets: Vec<usize> = Vec::new();
    let mut parentheses: Vec<usize> = Vec::new();
    let mut closes: HashMap<usize, usize> = HashMap::new();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' {
            i += 2;
            continue;
        }
        if ch == '[' {
            brackets.push(i);
        } else if ch == '(' {
            parentheses.push(i);
        } else if ch == ']' || ch == ')' {
            let start = if ch == ']' { brackets.pop() } else { parentheses.pop() };
            if let Some(start) = start {
                closes.insert(start, i);
            }
        }
        i += 1;
    }
    let mut parts: Vec<String> = Vec::new();
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] != '!' || chars.get(i + 1) != Some(&'[') {
            i += 1;
            continue;
        }
        let alt_close = match closes.get(&(i + 1)) {
            Some(v) => *v,
            None => {
                i += 1;
                continue;
            }
        };
        if chars.get(alt_close + 1) != Some(&'(') {
            i += 1;
            continue;
        }
        let dest_close = match closes.get(&(alt_close + 1)) {
            Some(v) => *v,
            None => {
                i += 1;
                continue;
            }
        };
        parts.push(chars[cursor..i].iter().collect());
        parts.push(" ".repeat(dest_close + 1 - i));
        cursor = dest_close + 1;
        i = dest_close + 1;
    }
    if cursor == 0 {
        text.to_string()
    } else {
        let mut out = parts.join("");
        out.extend(chars[cursor..].iter());
        out
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct InlineReferencedIndexes {
    pub files: HashSet<i64>,
    pub media: HashSet<i64>,
}

fn starts_with_at(chars: &[char], at: usize, pattern: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    at + p.len() <= chars.len() && chars[at..at + p.len()] == p[..]
}

pub fn inlineReferencedIndexes(text: &str) -> InlineReferencedIndexes {
    let mut result = InlineReferencedIndexes::default();
    if !text.contains(INLINE_ATTACHMENT_DESTINATION) {
        return result;
    }
    let masked = mask_image_spans(text);
    let chars: Vec<char> = masked.chars().collect();
    let dest_len = INLINE_ATTACHMENT_DESTINATION.chars().count();
    let mut label_start: i64 = -1;
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\n' {
            label_start = -1;
        } else if ch == '['
            && label_start == -1
            && (i == 0 || (chars[i - 1] != '!' && chars[i - 1] != '\\'))
        {
            label_start = i as i64;
        } else if ch == ']' {
            if label_start != -1
                && (i as i64) > label_start + 1
                && starts_with_at(&chars, i, INLINE_ATTACHMENT_DESTINATION)
            {
                let mut start = i + dest_len;
                let is_media = chars.get(start) == Some(&'m');
                if is_media {
                    start += 1;
                }
                let mut end = start;
                if chars.get(end).is_some_and(|c| ('1'..='9').contains(c)) {
                    loop {
                        end += 1;
                        if !chars.get(end).is_some_and(|c| c.is_ascii_digit()) {
                            break;
                        }
                    }
                    if chars.get(end) == Some(&')') {
                        let digits: String = chars[start..end].iter().collect();
                        if let Ok(n) = digits.parse::<i64>() {
                            if is_media {
                                result.media.insert(n);
                            } else {
                                result.files.insert(n);
                            }
                        }
                        i = end;
                    }
                }
            }
            label_start = -1;
        } else if ch == '\\' && chars.get(i + 1) != Some(&'\n') {
            i += 1;
        }
        i += 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn extracts_inline_attachment_indexes() {
        let text = "[file](kimi-code-composer://attachments/2) and [img](kimi-code-composer://attachments/m3) but ![img](kimi-code-composer://attachments/m9)";
        let r = inlineReferencedIndexes(text);
        assert!(r.files.contains(&2));
        assert!(r.media.contains(&3));
        assert!(!r.media.contains(&9));
        assert!(inlineReferencedIndexes("plain").files.is_empty());
    }
}