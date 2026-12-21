//! Port of `apps/desktop/src/renderer/lib/browserTextHighlight.ts` (326 lines).
//! Full port of browser find-in-page text folding, matching and highlight
//! splitting. Offsets follow JavaScript UTF-16 code-unit indexing.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use unicode_segmentation::UnicodeSegmentation;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserTextHighlight.ts";
pub const TS_LINES: usize = 326;

pub const TS_FUNCTIONS: &[&str] = &[
    "graphemeBrowserTextBoundary",
    "foldBrowserText",
    "browserQueryTerms",
    "findBrowserTextMatch",
    "findBrowserTextMatches",
    "findBrowserCommonRange",
    "splitBrowserTextHighlights",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserTextRange", "interface"),
    ("BrowserTextSegment", "interface"),
    ("graphemeBrowserTextBoundary", "function"),
    ("foldBrowserText", "function"),
    ("browserQueryTerms", "function"),
    ("findBrowserTextMatch", "function"),
    ("findBrowserTextMatches", "function"),
    ("findBrowserCommonRange", "function"),
    ("splitBrowserTextHighlights", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTextRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTextSegment {
    pub text: String,
    pub r#match: bool,
}

const CASELESS_EQUIVALENTS: &[(&str, &str)] = &[
    ("µ", "μ"),
    ("ß", "ss"),
    ("ŉ", "ʼn"),
    ("ſ", "s"),
    ("ǰ", "ǰ"),
    ("ͅ", "ι"),
    ("ΐ", "ΐ"),
    ("ΰ", "ΰ"),
    ("ς", "σ"),
    ("ϐ", "β"),
    ("ϑ", "θ"),
    ("ϕ", "φ"),
    ("ϖ", "π"),
    ("ϰ", "κ"),
    ("ϱ", "ρ"),
    ("ϵ", "ε"),
    ("և", "եւ"),
    ("ᏸ", "Ᏸ"),
    ("ᏹ", "Ᏹ"),
    ("ᏺ", "Ᏺ"),
    ("ᏻ", "Ᏻ"),
    ("ᏼ", "Ᏼ"),
    ("ᏽ", "Ᏽ"),
    ("ᲀ", "в"),
    ("ᲁ", "д"),
    ("ᲂ", "о"),
    ("ᲃ", "с"),
    ("ᲄ", "т"),
    ("ᲅ", "т"),
    ("ᲆ", "ъ"),
    ("ᲇ", "ѣ"),
    ("ᲈ", "ꙋ"),
    ("ẖ", "ẖ"),
    ("ẗ", "ẗ"),
    ("ẘ", "ẘ"),
    ("ẙ", "ẙ"),
    ("ẚ", "aʾ"),
    ("ẛ", "ṡ"),
    ("ὐ", "ὐ"),
    ("ὒ", "ὒ"),
    ("ὔ", "ὔ"),
    ("ὖ", "ὖ"),
    ("ᾀ", "ἀι"),
    ("ᾁ", "ἁι"),
    ("ᾂ", "ἂι"),
    ("ᾃ", "ἃι"),
    ("ᾄ", "ἄι"),
    ("ᾅ", "ἅι"),
    ("ᾆ", "ἆι"),
    ("ᾇ", "ἇι"),
    ("ᾐ", "ἠι"),
    ("ᾑ", "ἡι"),
    ("ᾒ", "ἢι"),
    ("ᾓ", "ἣι"),
    ("ᾔ", "ἤι"),
    ("ᾕ", "ἥι"),
    ("ᾖ", "ἦι"),
    ("ᾗ", "ἧι"),
    ("ᾠ", "ὠι"),
    ("ᾡ", "ὡι"),
    ("ᾢ", "ὢι"),
    ("ᾣ", "ὣι"),
    ("ᾤ", "ὤι"),
    ("ᾥ", "ὥι"),
    ("ᾦ", "ὦι"),
    ("ᾧ", "ὧι"),
    ("ᾲ", "ὰι"),
    ("ᾳ", "αι"),
    ("ᾴ", "άι"),
    ("ᾶ", "ᾶ"),
    ("ᾷ", "ᾶι"),
    ("ι", "ι"),
    ("ῂ", "ὴι"),
    ("ῃ", "ηι"),
    ("ῄ", "ήι"),
    ("ῆ", "ῆ"),
    ("ῇ", "ῆι"),
    ("ῒ", "ῒ"),
    ("ΐ", "ΐ"),
    ("ῖ", "ῖ"),
    ("ῗ", "ῗ"),
    ("ῢ", "ῢ"),
    ("ΰ", "ΰ"),
    ("ῤ", "ῤ"),
    ("ῦ", "ῦ"),
    ("ῧ", "ῧ"),
    ("ῲ", "ὼι"),
    ("ῳ", "ωι"),
    ("ῴ", "ώι"),
    ("ῶ", "ῶ"),
    ("ῷ", "ῶι"),
    ("꟝", "ɷ"),
    ("꟢", "ɼ"),
    ("꭬", "ꭋ"),
    ("꭭", "ꭌ"),
    ("ꭰ", "Ꭰ"),
    ("ꭱ", "Ꭱ"),
    ("ꭲ", "Ꭲ"),
    ("ꭳ", "Ꭳ"),
    ("ꭴ", "Ꭴ"),
    ("ꭵ", "Ꭵ"),
    ("ꭶ", "Ꭶ"),
    ("ꭷ", "Ꭷ"),
    ("ꭸ", "Ꭸ"),
    ("ꭹ", "Ꭹ"),
    ("ꭺ", "Ꭺ"),
    ("ꭻ", "Ꭻ"),
    ("ꭼ", "Ꭼ"),
    ("ꭽ", "Ꭽ"),
    ("ꭾ", "Ꭾ"),
    ("ꭿ", "Ꭿ"),
    ("ꮀ", "Ꮀ"),
    ("ꮁ", "Ꮁ"),
    ("ꮂ", "Ꮂ"),
    ("ꮃ", "Ꮃ"),
    ("ꮄ", "Ꮄ"),
    ("ꮅ", "Ꮅ"),
    ("ꮆ", "Ꮆ"),
    ("ꮇ", "Ꮇ"),
    ("ꮈ", "Ꮈ"),
    ("ꮉ", "Ꮉ"),
    ("ꮊ", "Ꮊ"),
    ("ꮋ", "Ꮋ"),
    ("ꮌ", "Ꮌ"),
    ("ꮍ", "Ꮍ"),
    ("ꮎ", "Ꮎ"),
    ("ꮏ", "Ꮏ"),
    ("ꮐ", "Ꮐ"),
    ("ꮑ", "Ꮑ"),
    ("ꮒ", "Ꮒ"),
    ("ꮓ", "Ꮓ"),
    ("ꮔ", "Ꮔ"),
    ("ꮕ", "Ꮕ"),
    ("ꮖ", "Ꮖ"),
    ("ꮗ", "Ꮗ"),
    ("ꮘ", "Ꮘ"),
    ("ꮙ", "Ꮙ"),
    ("ꮚ", "Ꮚ"),
    ("ꮛ", "Ꮛ"),
    ("ꮜ", "Ꮜ"),
    ("ꮝ", "Ꮝ"),
    ("ꮞ", "Ꮞ"),
    ("ꮟ", "Ꮟ"),
    ("ꮠ", "Ꮠ"),
    ("ꮡ", "Ꮡ"),
    ("ꮢ", "Ꮢ"),
    ("ꮣ", "Ꮣ"),
    ("ꮤ", "Ꮤ"),
    ("ꮥ", "Ꮥ"),
    ("ꮦ", "Ꮦ"),
    ("ꮧ", "Ꮧ"),
    ("ꮨ", "Ꮨ"),
    ("ꮩ", "Ꮩ"),
    ("ꮪ", "Ꮪ"),
    ("ꮫ", "Ꮫ"),
    ("ꮬ", "Ꮬ"),
    ("ꮭ", "Ꮭ"),
    ("ꮮ", "Ꮮ"),
    ("ꮯ", "Ꮯ"),
    ("ꮰ", "Ꮰ"),
    ("ꮱ", "Ꮱ"),
    ("ꮲ", "Ꮲ"),
    ("ꮳ", "Ꮳ"),
    ("ꮴ", "Ꮴ"),
    ("ꮵ", "Ꮵ"),
    ("ꮶ", "Ꮶ"),
    ("ꮷ", "Ꮷ"),
    ("ꮸ", "Ꮸ"),
    ("ꮹ", "Ꮹ"),
    ("ꮺ", "Ꮺ"),
    ("ꮻ", "Ꮻ"),
    ("ꮼ", "Ꮼ"),
    ("ꮽ", "Ꮽ"),
    ("ꮾ", "Ꮾ"),
    ("ꮿ", "Ꮿ"),
    ("ﬀ", "ff"),
    ("ﬁ", "fi"),
    ("ﬂ", "fl"),
    ("ﬃ", "ffi"),
    ("ﬄ", "ffl"),
    ("ﬅ", "st"),
    ("ﬆ", "st"),
    ("ﬓ", "մն"),
    ("ﬔ", "մե"),
    ("ﬕ", "մի"),
    ("ﬖ", "վն"),
    ("ﬗ", "մխ"),
    ("𝽀", "𝽁"),
    ("𝽈", "𝽉"),
    ("𝽊", "𝽋"),
    ("𝽍", "𝽎"),
    ("𝽑", "𝽒"),
    ("𝽨", "𝽩"),
    ("𝽪", "𝽫"),
    ("𝽬", "𝽭"),
    ("𝽮", "𝽯"),
    ("𝽲", "𝽳"),
    ("𝽴", "𝽵"),
    ("𝽶", "𝽷"),
    ("𝽸", "𝽹"),
    ("𝽺", "𝽻"),
    ("𝽼", "𝽽"),
    ("𝽾", "𝽿"),
    ("𝾕", "ss"),
];

fn caseless_equivalent(lower: &str) -> Option<&'static str> {
    CASELESS_EQUIVALENTS
        .iter()
        .find(|(key, _)| *key == lower)
        .map(|(_, value)| *value)
}

fn fold_browser_char(ch: char) -> String {
    let lower: String = ch.to_lowercase().collect();
    match caseless_equivalent(&lower) {
        Some(equivalent) => equivalent.to_string(),
        None => lower,
    }
}

fn has_non_ascii(text: &str) -> bool {
    text.chars().any(|ch| ch as u32 > 0x7f)
}

pub fn foldBrowserText(text: &str) -> String {
    if !has_non_ascii(text) {
        return text.to_ascii_lowercase();
    }
    let mut folded = String::new();
    for ch in text.chars() {
        let lower: String = ch.to_lowercase().collect();
        match caseless_equivalent(&lower) {
            Some(equivalent) => folded.push_str(equivalent),
            None => folded.push_str(&lower),
        }
    }
    folded
}

struct FoldedText {
    folded: Vec<u16>,
    starts: Vec<usize>,
    ends: Vec<usize>,
}

fn fold_with_offsets(text: &str) -> FoldedText {
    let mut folded: Vec<u16> = Vec::new();
    let mut starts: Vec<usize> = Vec::new();
    let mut ends: Vec<usize> = Vec::new();
    let mut index = 0usize;
    for ch in text.chars() {
        let char_units = ch.len_utf16();
        let fold = fold_browser_char(ch);
        let fold_units: Vec<u16> = fold.encode_utf16().collect();
        for _ in 0..fold_units.len() {
            starts.push(index);
            ends.push(index + char_units);
        }
        folded.extend(fold_units);
        index += char_units;
    }
    FoldedText { folded, starts, ends }
}

pub fn browserQueryTerms(query: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for term in query.trim().split_whitespace() {
        if term.is_empty() {
            continue;
        }
        if !terms.iter().any(|existing| existing == term) {
            terms.push(term.to_string());
        }
    }
    terms
}

fn index_of_units(haystack: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.is_empty() || from > haystack.len() {
        return None;
    }
    if needle.len() > haystack.len() {
        return None;
    }
    (from..=haystack.len() - needle.len()).find(|&index| &haystack[index..index + needle.len()] == needle)
}

fn utf16_slice(text: &str, start: usize, end: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let end = end.min(units.len());
    let start = start.min(end);
    String::from_utf16_lossy(&units[start..end])
}

pub fn graphemeBrowserTextBoundary(text: &str, index: usize, direction: i32) -> usize {
    let length = text.encode_utf16().count();
    if index == 0 || index >= length {
        return index;
    }
    let mut previous = 0usize;
    for (byte_index, segment) in text.grapheme_indices(true) {
        let segment_index = text[..byte_index].encode_utf16().count();
        let _ = segment;
        if segment_index == index {
            return index;
        }
        if segment_index > index {
            return if direction == 1 { segment_index } else { previous };
        }
        previous = segment_index;
    }
    if direction == 1 { length } else { previous }
}

pub fn findBrowserTextMatch(text: &str, term: &str) -> Option<BrowserTextRange> {
    let folded = fold_with_offsets(text);
    let folded_term: Vec<u16> = foldBrowserText(term).encode_utf16().collect();
    if folded_term.is_empty() {
        return None;
    }
    let index = index_of_units(&folded.folded, &folded_term, 0)?;
    Some(BrowserTextRange {
        start: *folded.starts.get(index)?,
        end: *folded.ends.get(index + folded_term.len() - 1)?,
    })
}

pub fn findBrowserTextMatches(text: &str, query: &str) -> Vec<BrowserTextRange> {
    let folded = fold_with_offsets(text);
    let mut ranges: Vec<BrowserTextRange> = Vec::new();
    for term in browserQueryTerms(&foldBrowserText(query)) {
        let units: Vec<u16> = term.encode_utf16().collect();
        let mut from = 0usize;
        while let Some(index) = index_of_units(&folded.folded, &units, from) {
            if let (Some(&start), Some(&end)) = (
                folded.starts.get(index),
                folded.ends.get(index + units.len() - 1),
            ) {
                ranges.push(BrowserTextRange { start, end });
            }
            from = index + 1;
        }
    }
    ranges.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    let mut merged: Vec<BrowserTextRange> = Vec::new();
    for range in ranges {
        let snapped = BrowserTextRange {
            start: graphemeBrowserTextBoundary(text, range.start, -1),
            end: graphemeBrowserTextBoundary(text, range.end, 1),
        };
        if let Some(last) = merged.last_mut() {
            if snapped.start <= last.end {
                last.end = last.end.max(snapped.end);
                continue;
            }
        }
        merged.push(snapped);
    }
    merged
}

pub fn findBrowserCommonRange(text: &str, query: &str) -> Option<BrowserTextRange> {
    let folded = fold_with_offsets(text);
    let folded_query: Vec<u16> = foldBrowserText(query).encode_utf16().collect();
    let mut lengths = vec![0usize; folded_query.len() + 1];
    let mut best_start = 0usize;
    let mut best_length = 0usize;
    for index in 0..folded.folded.len() {
        for other in (1..=folded_query.len()).rev() {
            lengths[other] = if folded.folded[index] == folded_query[other - 1] {
                lengths[other - 1] + 1
            } else {
                0
            };
            if lengths[other] > best_length {
                best_length = lengths[other];
                best_start = index + 1 - best_length;
            }
        }
    }
    if best_length == 0 {
        return None;
    }
    let start = *folded.starts.get(best_start)?;
    let end = *folded.ends.get(best_start + best_length - 1)?;
    Some(BrowserTextRange {
        start: graphemeBrowserTextBoundary(text, start, -1),
        end: graphemeBrowserTextBoundary(text, end, 1),
    })
}

pub fn splitBrowserTextHighlights(
    text: &str,
    ranges: Option<&[BrowserTextRange]>,
) -> Vec<BrowserTextSegment> {
    let length = text.encode_utf16().count();
    let mut segments: Vec<BrowserTextSegment> = Vec::new();
    let mut cursor = 0usize;
    if let Some(ranges) = ranges {
        for range in ranges {
            let (start, end) = (range.start, range.end);
            if start < cursor || end <= start || end > length {
                continue;
            }
            if start > cursor {
                segments.push(BrowserTextSegment {
                    text: utf16_slice(text, cursor, start),
                    r#match: false,
                });
            }
            segments.push(BrowserTextSegment {
                text: utf16_slice(text, start, end),
                r#match: true,
            });
            cursor = end;
        }
    }
    if cursor < length || segments.is_empty() {
        segments.push(BrowserTextSegment {
            text: utf16_slice(text, cursor, length),
            r#match: false,
        });
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn grapheme_boundaries_and_folding_match_js_semantics() {
        let text = "a😀e\u{0301}b";
        assert_eq!(text.encode_utf16().count(), 6);
        assert_eq!(graphemeBrowserTextBoundary(text, 0, 1), 0);
        assert_eq!(graphemeBrowserTextBoundary(text, 6, -1), 6);
        assert_eq!(graphemeBrowserTextBoundary(text, 1, -1), 1);
        assert_eq!(graphemeBrowserTextBoundary(text, 2, 1), 3);
        assert_eq!(graphemeBrowserTextBoundary(text, 2, -1), 1);
        assert_eq!(graphemeBrowserTextBoundary(text, 3, 1), 3);
        // Inside e + combining acute -> snapped to cluster boundaries.
        assert_eq!(graphemeBrowserTextBoundary(text, 4, 1), 5);
        assert_eq!(graphemeBrowserTextBoundary(text, 4, -1), 3);
        assert_eq!(foldBrowserText("ABC"), "abc");
        assert_eq!(foldBrowserText("Straße"), "strasse");
        assert_eq!(foldBrowserText("ΜΆΙΟΣ"), "μάιοσ");
        assert_eq!(foldBrowserText("ﬁle"), "file");
        assert_eq!(browserQueryTerms("  foo\tbar  foo\nbaz "), vec!["foo", "bar", "baz"]);
    }

    #[core::prelude::v1::test]
    fn single_and_multi_term_matches() {
        let text = "Hello WORLD, hello";
        assert_eq!(findBrowserTextMatch(text, "world"), Some(BrowserTextRange { start: 6, end: 11 }));
        assert_eq!(findBrowserTextMatch(text, "missing"), None);
        assert_eq!(findBrowserTextMatch(text, "   "), None);
        let matches = findBrowserTextMatches(text, "hello");
        assert_eq!(matches, vec![
            BrowserTextRange { start: 0, end: 5 },
            BrowserTextRange { start: 13, end: 18 },
        ]);
        // Overlapping terms merge; sorting keeps longest end first.
        let merged = findBrowserTextMatches("abcdef", "abc bcd");
        assert_eq!(merged, vec![BrowserTextRange { start: 0, end: 4 }]);
        // Combining marks snap to grapheme boundaries.
        let combining = "e\u{0301}x";
        let m = findBrowserTextMatches(combining, "e");
        assert_eq!(m, vec![BrowserTextRange { start: 0, end: 2 }]);
    }

    #[core::prelude::v1::test]
    fn common_range_and_highlight_segments() {
        let common = findBrowserCommonRange("xxABCDz", "zzABCDq");
        assert_eq!(common, Some(BrowserTextRange { start: 2, end: 6 }));
        assert_eq!(findBrowserCommonRange("abc", "xyz"), None);
        assert_eq!(findBrowserCommonRange("abc", ""), None);
        let text = "one two three";
        let ranges = vec![
            BrowserTextRange { start: 4, end: 7 },
            BrowserTextRange { start: 8, end: 13 },
        ];
        let segments = splitBrowserTextHighlights(text, Some(&ranges));
        assert_eq!(segments, vec![
            BrowserTextSegment { text: "one ".into(), r#match: false },
            BrowserTextSegment { text: "two".into(), r#match: true },
            BrowserTextSegment { text: " ".into(), r#match: false },
            BrowserTextSegment { text: "three".into(), r#match: true },
        ]);
        assert_eq!(splitBrowserTextHighlights("abc", None), vec![BrowserTextSegment { text: "abc".into(), r#match: false }]);
        // Invalid/overlapping ranges are skipped; tail preserved.
        let bad = vec![
            BrowserTextRange { start: 1, end: 3 },
            BrowserTextRange { start: 2, end: 3 },
            BrowserTextRange { start: 3, end: 3 },
            BrowserTextRange { start: 3, end: 99 },
        ];
        assert_eq!(splitBrowserTextHighlights("abcd", Some(&bad)), vec![
            BrowserTextSegment { text: "a".into(), r#match: false },
            BrowserTextSegment { text: "bc".into(), r#match: true },
            BrowserTextSegment { text: "d".into(), r#match: false },
        ]);
    }
}