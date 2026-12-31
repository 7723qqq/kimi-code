//! Port of packages/app-core/src/lib/sessionEmoji.ts.
//!
//! The TS implementation uses `Intl.Segmenter`; this port implements the
//! subset needed for leading emoji clusters (ZWJ sequences, variation
//! selectors, skin-tone modifiers, keycaps and regional-indicator pairs).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionEmojiSplit {
    pub emoji: Option<String>,
    pub rest: String,
}

fn is_regional_indicator(ch: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&ch)
}

fn is_emoji_presentation(ch: char) -> bool {
    matches!(ch as u32,
        0x231A..=0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE |
        0x2614..=0x2615 | 0x2648..=0x2653 | 0x267F | 0x2693 | 0x26A1 | 0x26AA..=0x26AB |
        0x26BD..=0x26BE | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2..=0x26F3 |
        0x26F5 | 0x26FA | 0x26FD | 0x2705 | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E |
        0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797 | 0x27B0 | 0x27BF | 0x2B1B..=0x2B1C |
        0x2B50 | 0x2B55 | 0x1F004 | 0x1F0CF | 0x1F18E | 0x1F191..=0x1F19A |
        0x1F201..=0x1F202 | 0x1F21A | 0x1F22F | 0x1F232..=0x1F23A | 0x1F250..=0x1F251 |
        0x1F300..=0x1FAFF)
}

fn is_extended_pictographic(ch: char) -> bool {
    is_emoji_presentation(ch) || ('\u{2600}'..='\u{27BF}').contains(&ch) || ('\u{1F000}'..='\u{1FAFF}').contains(&ch)
}

fn is_cluster_extender(ch: char) -> bool {
    matches!(ch as u32,
        0xFE0E | 0xFE0F | 0x200D | 0x20E3 |
        0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F |
        0x0300..=0x036F)
}

fn first_cluster_len(chars: &[char]) -> usize {
    if chars.is_empty() {
        return 0;
    }
    let first = chars[0];
    let mut len = 1;
    if is_regional_indicator(first) {
        if chars.get(1).is_some_and(|ch| is_regional_indicator(*ch)) {
            len = 2;
        }
        return len;
    }
    if !is_extended_pictographic(first) {
        return len;
    }
    while len < chars.len() {
        let ch = chars[len];
        if ch == '\u{200D}' {
            len += 1;
            if len < chars.len() {
                len += 1;
            }
            continue;
        }
        if is_cluster_extender(ch) {
            len += 1;
            continue;
        }
        break;
    }
    len
}

fn is_emoji_cluster(cluster: &[char]) -> bool {
    match cluster.first() {
        None => false,
        Some(first) => {
            is_emoji_presentation(*first)
                || is_regional_indicator(*first)
                || (is_extended_pictographic(*first) && cluster.contains(&'\u{FE0F}'))
        }
    }
}

pub fn split_session_emoji(title: &str) -> SessionEmojiSplit {
    let chars: Vec<char> = title.chars().collect();
    let len = first_cluster_len(&chars);
    if len == 0 || !is_emoji_cluster(&chars[..len]) {
        return SessionEmojiSplit { emoji: None, rest: title.to_string() };
    }
    let emoji: String = chars[..len].iter().collect();
    let rest: String = chars[len..].iter().collect();
    let rest = rest.trim_start().to_string();
    SessionEmojiSplit { emoji: Some(emoji), rest }
}

pub fn apply_session_emoji(title: &str, emoji: Option<&str>) -> String {
    let split = split_session_emoji(title);
    let next = emoji.unwrap_or("").trim();
    if next.is_empty() {
        return split.rest;
    }
    if split.rest.is_empty() {
        next.to_string()
    } else {
        format!("{} {}", next, split.rest)
    }
}

fn graphemes(title: &str) -> Vec<&str> {
    title.char_indices().map(|(i, ch)| &title[i..i + ch.len_utf8()]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn splits_and_replaces_leading_emoji() {
        let split = split_session_emoji("🚀 Fix tests");
        assert_eq!(split.emoji.as_deref(), Some("🚀"));
        assert_eq!(split.rest, "Fix tests");
        assert_eq!(apply_session_emoji("🚀 Fix tests", Some("🐛")), "🐛 Fix tests");
        assert_eq!(apply_session_emoji("🚀 Fix tests", None), "Fix tests");
        assert_eq!(apply_session_emoji("Fix tests", Some("✨")), "✨ Fix tests");
    }

    #[core::prelude::v1::test]
    fn keeps_zwj_and_regional_clusters_whole() {
        let family = split_session_emoji("👨‍👩‍👧 family");
        assert_eq!(family.emoji.as_deref(), Some("👨‍👩‍👧"));
        assert_eq!(family.rest, "family");
        let flag = split_session_emoji("🇨🇳 home");
        assert_eq!(flag.emoji.as_deref(), Some("🇨🇳"));
        assert_eq!(flag.rest, "home");
        let plain = split_session_emoji("hello");
        assert_eq!(plain.emoji, None);
        assert_eq!(plain.rest, "hello");
    }
}