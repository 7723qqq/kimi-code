#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionMatchSpan {
    pub text: String,
    pub hit: bool,
}

fn slice_units(text: &str, start: usize, end: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&units[start.min(units.len())..end.min(units.len())])
}

pub fn mention_match_spans(text: &str, positions: Option<&[usize]>, start: usize) -> Vec<MentionMatchSpan> {
    let length = text.encode_utf16().count();
    let Some(positions) = positions.filter(|positions| !positions.is_empty()) else {
        return vec![MentionMatchSpan { text: text.to_string(), hit: false }];
    };
    if length == 0 {
        return vec![MentionMatchSpan { text: text.to_string(), hit: false }];
    }
    let mut hits = std::collections::HashSet::new();
    for pos in positions {
        if *pos >= start {
            let index = pos - start;
            if index < length {
                hits.insert(index);
            }
        }
    }
    if hits.is_empty() {
        return vec![MentionMatchSpan { text: text.to_string(), hit: false }];
    }
    let mut spans = Vec::new();
    let mut run_start = 0usize;
    let mut run_hit = hits.contains(&0);
    for i in 1..length {
        let hit = hits.contains(&i);
        if hit != run_hit {
            spans.push(MentionMatchSpan { text: slice_units(text, run_start, i), hit: run_hit });
            run_start = i;
            run_hit = hit;
        }
    }
    spans.push(MentionMatchSpan { text: slice_units(text, run_start, length), hit: run_hit });
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn falls_back_to_single_unhit_span_without_positions() {
        assert_eq!(
            mention_match_spans("abc", None, 0),
            vec![MentionMatchSpan { text: "abc".to_string(), hit: false }]
        );
        assert_eq!(
            mention_match_spans("", Some(&[0]), 0),
            vec![MentionMatchSpan { text: String::new(), hit: false }]
        );
        assert_eq!(
            mention_match_spans("abc", Some(&[99]), 0),
            vec![MentionMatchSpan { text: "abc".to_string(), hit: false }]
        );
    }

    #[core::prelude::v1::test]
    fn groups_adjacent_hits_relative_to_start() {
        assert_eq!(
            mention_match_spans("kimi-code", Some(&[5, 6, 7, 8, 20]), 5),
            vec![
                MentionMatchSpan { text: "kimi".to_string(), hit: true },
                MentionMatchSpan { text: "-code".to_string(), hit: false },
            ]
        );
        assert_eq!(
            mention_match_spans("abcd", Some(&[0, 2]), 0),
            vec![
                MentionMatchSpan { text: "a".to_string(), hit: true },
                MentionMatchSpan { text: "b".to_string(), hit: false },
                MentionMatchSpan { text: "c".to_string(), hit: true },
                MentionMatchSpan { text: "d".to_string(), hit: false },
            ]
        );
    }
}