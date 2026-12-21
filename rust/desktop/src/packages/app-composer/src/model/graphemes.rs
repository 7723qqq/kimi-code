pub fn is_regional_indicator(ch: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&ch)
}

pub fn is_extend_char(ch: char) -> bool {
    let code = ch as u32;
    matches!(
        code,
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05BD
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0x1F3FB..=0x1F3FF
            | 0xE0020..=0xE007F
            | 0x200C
            | 0x200D
    )
}

pub fn split_graphemes(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut join_next = false;
    let mut regional_run = 0usize;
    for ch in text.chars() {
        if current.is_empty() {
            current.push(ch);
            regional_run = usize::from(is_regional_indicator(ch));
            join_next = ch == '\u{200D}';
            continue;
        }
        if join_next || is_extend_char(ch) {
            current.push(ch);
            if ch == '\u{200D}' {
                join_next = true;
            } else {
                join_next = false;
            }
            continue;
        }
        if is_regional_indicator(ch) && regional_run == 1 {
            current.push(ch);
            regional_run = 2;
            continue;
        }
        out.push(std::mem::take(&mut current));
        current.push(ch);
        regional_run = usize::from(is_regional_indicator(ch));
        join_next = ch == '\u{200D}';
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

pub fn truncate_graphemes(text: &str, max: usize) -> String {
    let chars = split_graphemes(text);
    if chars.len() <= max {
        return text.to_string();
    }
    let keep = if max == 0 { chars.len().saturating_sub(1) } else { max - 1 };
    let mut out: String = chars.into_iter().take(keep).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn splits_ascii_and_combining_marks() {
        assert_eq!(split_graphemes("abc"), vec!["a", "b", "c"]);
        let combining = "e\u{0301}x";
        assert_eq!(split_graphemes(combining), vec!["e\u{0301}", "x"]);
    }

    #[core::prelude::v1::test]
    fn splits_zwj_and_regional_flags() {
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(split_graphemes(family), vec![family]);
        let flag = "\u{1F1E8}\u{1F1F3}";
        assert_eq!(split_graphemes(&format!("{flag}a")), vec![flag, "a"]);
    }

    #[core::prelude::v1::test]
    fn truncates_on_grapheme_boundaries() {
        assert_eq!(truncate_graphemes("abcdef", 4), "abc…");
        assert_eq!(truncate_graphemes("e\u{0301}x", 1), "…");
        assert_eq!(truncate_graphemes("short", 10), "short");
    }
}