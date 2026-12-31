//! Port of packages/app-core/src/lib/transcriptSearch.ts (pure search helpers).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindKeyEventLike {
    pub key: String,
    pub code: Option<String>,
    pub meta_key: bool,
    pub ctrl_key: bool,
    pub alt_key: bool,
    pub shift_key: bool,
    pub default_prevented: bool,
}

pub fn is_find_key_event(event: &FindKeyEventLike, apple: bool) -> bool {
    let find_modifier = if apple {
        event.meta_key && !event.ctrl_key
    } else {
        event.ctrl_key && !event.meta_key
    };
    find_modifier
        && !event.alt_key
        && !event.shift_key
        && (event.code.as_deref() == Some("KeyF") || event.key.to_lowercase() == "f")
        && !event.default_prevented
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhitespaceMode {
    Collapse,
    PreLine,
    Preserve,
}

pub fn whitespace_mode_of(computed_white_space: &str) -> WhitespaceMode {
    match computed_white_space {
        "pre" | "pre-wrap" | "break-spaces" => WhitespaceMode::Preserve,
        "pre-line" => WhitespaceMode::PreLine,
        _ => WhitespaceMode::Collapse,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollapsedText {
    pub text: String,
    pub map: Vec<usize>,
}

pub fn collapse_whitespace_with_map(text: &str, mode: WhitespaceMode) -> CollapsedText {
    let units: Vec<u16> = text.encode_utf16().collect();
    if mode == WhitespaceMode::Preserve {
        return CollapsedText {
            text: text.to_string(),
            map: (0..units.len()).collect(),
        };
    }
    let mut out: Vec<u16> = Vec::new();
    let mut map: Vec<usize> = Vec::new();
    let mut in_run = false;
    for (index, unit) in units.into_iter().enumerate() {
        let collapsible = match mode {
            WhitespaceMode::Collapse => matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x20),
            WhitespaceMode::PreLine => matches!(unit, 0x09 | 0x20),
            WhitespaceMode::Preserve => false,
        };
        if collapsible {
            if !in_run {
                out.push(0x20);
                map.push(index);
                in_run = true;
            }
        } else {
            out.push(unit);
            map.push(index);
            in_run = false;
        }
    }
    CollapsedText {
        text: String::from_utf16(&out).unwrap_or_default(),
        map,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldMapEntry {
    pub start: usize,
    pub length: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldedCaseText {
    pub folded: String,
    pub map: Vec<FoldMapEntry>,
}

fn casefold_supplement(lowered: &str) -> &str {
    match lowered {
        "ς" => "σ",
        "ß" => "ss",
        "ſ" => "s",
        "ﬀ" => "ff",
        "ﬁ" => "fi",
        "ﬂ" => "fl",
        "ﬃ" => "ffi",
        "ﬄ" => "ffl",
        "ﬅ" => "st",
        "ﬆ" => "st",
        "ŉ" => "ʼn",
        "µ" => "μ",
        "K" => "k",
        "Å" => "å",
        "Ω" => "ω",
        _ => lowered,
    }
}

pub fn fold_case_with_map(text: &str) -> FoldedCaseText {
    let mut folded = String::new();
    let mut map = Vec::new();
    let mut offset = 0usize;
    for ch in text.chars() {
        let lowered = ch.to_lowercase().collect::<String>();
        let folded_cp = casefold_supplement(&lowered);
        folded.push_str(folded_cp);
        for _ in 0..folded_cp.encode_utf16().count() {
            map.push(FoldMapEntry {
                start: offset,
                length: ch.len_utf16(),
            });
        }
        offset += ch.len_utf16();
    }
    FoldedCaseText { folded, map }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentText {
    pub text: String,
    pub gap_before: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SegmentMatch {
    pub start_seg: usize,
    pub start_offset: usize,
    pub end_seg: usize,
    pub end_offset: usize,
}

fn is_pattern_space(ch: char) -> bool {
    ch.is_whitespace() || ch == '\u{FEFF}'
}

fn is_escaped_special(ch: char) -> bool {
    matches!(
        ch,
        '.' | '*' | '+' | '?' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\'
    )
}

pub fn needle_pattern(folded_query: &str) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    let chars: Vec<char> = folded_query.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if is_pattern_space(chars[i]) {
            while i < chars.len() && is_pattern_space(chars[i]) {
                i += 1;
            }
            parts.push("\\s+".to_string());
            continue;
        }
        let mut literal = String::new();
        while i < chars.len() && !is_pattern_space(chars[i]) {
            let ch = chars[i];
            if is_escaped_special(ch) {
                literal.push('\\');
            }
            literal.push(ch);
            i += 1;
        }
        parts.push(literal);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.concat())
    }
}

enum NeedlePart {
    Literal(Vec<u16>),
    WhitespaceRun,
}

fn needle_parts(folded_query: &str) -> Vec<NeedlePart> {
    let mut parts = Vec::new();
    let chars: Vec<char> = folded_query.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if is_pattern_space(chars[i]) {
            while i < chars.len() && is_pattern_space(chars[i]) {
                i += 1;
            }
            parts.push(NeedlePart::WhitespaceRun);
            continue;
        }
        let mut literal = String::new();
        while i < chars.len() && !is_pattern_space(chars[i]) {
            literal.push(chars[i]);
            i += 1;
        }
        parts.push(NeedlePart::Literal(literal.encode_utf16().collect()));
    }
    parts
}

fn is_haystack_space(unit: u16) -> bool {
    matches!(
        unit,
        0x09 | 0x0A | 0x0B | 0x0C | 0x0D | 0x20 | 0xA0 | 0x1680 | 0x2028 | 0x2029 | 0x202F
            | 0x205F | 0x3000 | 0xFEFF
    ) || (0x2000..=0x200A).contains(&unit)
}

fn match_needle_at(haystack: &[u16], start: usize, parts: &[NeedlePart]) -> Option<usize> {
    let mut pos = start;
    for part in parts {
        match part {
            NeedlePart::Literal(literal) => {
                if pos + literal.len() > haystack.len() {
                    return None;
                }
                if &haystack[pos..pos + literal.len()] != literal.as_slice() {
                    return None;
                }
                pos += literal.len();
            }
            NeedlePart::WhitespaceRun => {
                let begin = pos;
                while pos < haystack.len() && is_haystack_space(haystack[pos]) {
                    pos += 1;
                }
                if pos == begin {
                    return None;
                }
            }
        }
    }
    Some(pos)
}

pub fn match_segments(segments: &[SegmentText], query: &str) -> Vec<SegmentMatch> {
    if query.is_empty() || segments.is_empty() {
        return Vec::new();
    }
    let folds: Vec<FoldedCaseText> = segments
        .iter()
        .map(|segment| fold_case_with_map(&segment.text))
        .collect();
    let mut haystack: Vec<u16> = Vec::new();
    let mut seg_fold_start: Vec<usize> = Vec::with_capacity(segments.len());
    for (index, segment) in segments.iter().enumerate() {
        if index > 0 && segment.gap_before {
            haystack.push(0);
        }
        seg_fold_start.push(haystack.len());
        haystack.extend(folds[index].folded.encode_utf16());
    }
    let folded_query = fold_case_with_map(query).folded;
    let parts = needle_parts(&folded_query);
    if parts.is_empty() {
        return Vec::new();
    }
    let locate = |position: usize| -> usize {
        let mut lo = 0usize;
        let mut hi = seg_fold_start.len() - 1;
        let mut answer = 0usize;
        while lo <= hi {
            let mid = (lo + hi) / 2;
            if seg_fold_start[mid] <= position {
                answer = mid;
                lo = mid + 1;
            } else if mid == 0 {
                break;
            } else {
                hi = mid - 1;
            }
        }
        answer
    };
    let mut matches = Vec::new();
    let mut previous: Option<SegmentMatch> = None;
    let mut pos = 0usize;
    while pos < haystack.len() {
        let Some(end) = match_needle_at(&haystack, pos, &parts) else {
            pos += 1;
            continue;
        };
        let hit = pos;
        let end_pos = end - 1;
        let start_seg = locate(hit);
        let end_seg = locate(end_pos);
        let start_map = folds[start_seg].map[hit - seg_fold_start[start_seg]];
        let end_map = folds[end_seg].map[end_pos - seg_fold_start[end_seg]];
        let candidate = SegmentMatch {
            start_seg,
            start_offset: start_map.start,
            end_seg,
            end_offset: end_map.start + end_map.length,
        };
        if previous != Some(candidate) {
            previous = Some(candidate);
            matches.push(candidate);
        }
        pos = end;
    }
    matches
}

pub const MAX_MATCHES: usize = 1000;

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: &str, code: Option<&str>) -> FindKeyEventLike {
        FindKeyEventLike {
            key: key.to_string(),
            code: code.map(str::to_string),
            meta_key: false,
            ctrl_key: false,
            alt_key: false,
            shift_key: false,
            default_prevented: false,
        }
    }

    #[core::prelude::v1::test]
    fn detects_platform_find_shortcuts() {
        let mut event = key("f", Some("KeyF"));
        event.meta_key = true;
        assert!(is_find_key_event(&event, true));
        assert!(!is_find_key_event(&event, false));
        event.ctrl_key = true;
        assert!(!is_find_key_event(&event, true));
        let mut ctrl = key("F", None);
        ctrl.ctrl_key = true;
        assert!(is_find_key_event(&ctrl, false));
        ctrl.shift_key = true;
        assert!(!is_find_key_event(&ctrl, false));
        ctrl.shift_key = false;
        ctrl.default_prevented = true;
        assert!(!is_find_key_event(&ctrl, false));
    }

    #[core::prelude::v1::test]
    fn collapses_whitespace_and_maps_offsets() {
        assert_eq!(whitespace_mode_of("pre-wrap"), WhitespaceMode::Preserve);
        assert_eq!(whitespace_mode_of("pre-line"), WhitespaceMode::PreLine);
        assert_eq!(whitespace_mode_of("normal"), WhitespaceMode::Collapse);
        let collapsed = collapse_whitespace_with_map(" a\t\n b", WhitespaceMode::Collapse);
        assert_eq!(collapsed.text, " a b");
        assert_eq!(collapsed.map, vec![0, 1, 2, 5]);
        let preserved = collapse_whitespace_with_map("a\n b", WhitespaceMode::Preserve);
        assert_eq!(preserved.text, "a\n b");
        assert_eq!(preserved.map, vec![0, 1, 2, 3]);
        let pre_line = collapse_whitespace_with_map("a\t\nb", WhitespaceMode::PreLine);
        assert_eq!(pre_line.text, "a \nb");
        assert_eq!(pre_line.map, vec![0, 1, 2, 3]);
    }

    #[core::prelude::v1::test]
    fn casefolds_with_utf16_maps() {
        let folded = fold_case_with_map("Straße");
        assert_eq!(folded.folded, "strasse");
        assert_eq!(folded.map.len(), 7);
        assert_eq!(folded.map[4].start, 4);
        assert_eq!(folded.map[4].length, 1);
        assert_eq!(folded.map[5].start, 4);
        assert_eq!(folded.map[6].start, 5);
        assert_eq!(needle_pattern("a.b  c").as_deref(), Some("a\\.b\\s+c"));
        assert_eq!(needle_pattern(" \t"), Some("\\s+".to_string()));
        assert_eq!(needle_pattern(""), None);
    }

    #[core::prelude::v1::test]
    fn matches_inside_and_across_adjacent_segments() {
        let segments = vec![
            SegmentText { text: "Straße".to_string(), gap_before: false },
            SegmentText { text: "welt".to_string(), gap_before: false },
            SegmentText { text: "foo".to_string(), gap_before: true },
            SegmentText { text: "bar".to_string(), gap_before: false },
        ];
        assert_eq!(
            match_segments(&segments, "STRASSE"),
            vec![SegmentMatch { start_seg: 0, start_offset: 0, end_seg: 0, end_offset: 6 }]
        );
        assert_eq!(
            match_segments(&segments, "wel"),
            vec![SegmentMatch { start_seg: 1, start_offset: 0, end_seg: 1, end_offset: 3 }]
        );
        assert_eq!(
            match_segments(&segments, "foo"),
            vec![SegmentMatch { start_seg: 2, start_offset: 0, end_seg: 2, end_offset: 3 }]
        );
        assert_eq!(
            match_segments(&segments, "foobar"),
            vec![SegmentMatch { start_seg: 2, start_offset: 0, end_seg: 3, end_offset: 3 }]
        );
        assert!(match_segments(&segments, "welt foo").is_empty());
        assert!(match_segments(&segments, "foo bar").is_empty());
        let adjacent = vec![
            SegmentText { text: "hel".to_string(), gap_before: false },
            SegmentText { text: "lo".to_string(), gap_before: false },
        ];
        assert_eq!(
            match_segments(&adjacent, "hello"),
            vec![SegmentMatch { start_seg: 0, start_offset: 0, end_seg: 1, end_offset: 2 }]
        );
        assert!(match_segments(&adjacent, "").is_empty());
    }
}

pub const MAX_SEARCH_MATCHES: usize = 1000;

pub fn is_block_level(tag_name: &str, display: &str) -> bool {
    const BLOCK_TAGS: &[&str] = &[
        "ADDRESS", "ARTICLE", "ASIDE", "BLOCKQUOTE", "BR", "DD", "DIV", "DL", "DT",
        "FIELDSET", "FIGCAPTION", "FIGURE", "FOOTER", "FORM", "H1", "H2", "H3", "H4",
        "H5", "H6", "HEADER", "HR", "LI", "MAIN", "NAV", "OL", "P", "PRE", "SECTION",
        "TABLE", "TBODY", "TD", "TFOOT", "TH", "THEAD", "TR", "UL",
    ];
    const INLINE_DISPLAYS: &[&str] = &[
        "inline", "inline-block", "inline-flex", "inline-grid", "inline-table",
        "contents", "ruby",
    ];
    let upper = tag_name.to_ascii_uppercase();
    BLOCK_TAGS.contains(&upper.as_str()) || !INLINE_DISPLAYS.contains(&display)
}

pub fn block_ancestor(chain: &[(&str, &str)]) -> usize {
    for (idx, (tag, display)) in chain.iter().enumerate() {
        if is_block_level(tag, display) {
            return idx;
        }
    }
    chain.len().saturating_sub(1)
}

pub fn locate(seg_starts: &[usize], pos: usize) -> usize {
    if seg_starts.is_empty() {
        return 0;
    }
    let mut lo = 0usize;
    let mut hi = seg_starts.len() - 1;
    let mut ans = 0usize;
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        if seg_starts[mid] <= pos {
            ans = mid;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    ans
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchHighlightsRegistry {
    pub active_ranges: Vec<SegmentMatch>,
    pub current_index: Option<usize>,
    pub supported: bool,
}

pub fn highlight_ctor(supported: bool) -> bool {
    supported
}

pub fn highlights_registry(registry: &SearchHighlightsRegistry) -> Option<&[SegmentMatch]> {
    registry.supported.then_some(registry.active_ranges.as_slice())
}

pub fn collect_match_ranges(segments: &[SegmentText], query: &str) -> (Vec<SegmentMatch>, bool) {
    if query.is_empty() || segments.is_empty() {
        return (Vec::new(), false);
    }
    let all = match_segments(segments, query);
    if all.len() > MAX_SEARCH_MATCHES {
        (all.into_iter().take(MAX_SEARCH_MATCHES).collect(), true)
    } else {
        (all, false)
    }
}

pub fn clear_search_highlights(registry: &mut SearchHighlightsRegistry) {
    registry.active_ranges.clear();
    registry.current_index = None;
}

pub fn set_search_highlights(
    registry: &mut SearchHighlightsRegistry,
    ranges: Vec<SegmentMatch>,
    current_index: Option<usize>,
) {
    if !registry.supported {
        return;
    }
    registry.active_ranges = ranges;
    registry.current_index = current_index.filter(|i| *i < registry.active_ranges.len());
}