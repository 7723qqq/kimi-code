//! Port of packages/app-components/src/composer/modelMenuShared.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_client::src::lib::model_menu_search::ModelSearchTextRange;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHighlightPart {
    pub text: String,
    pub matched: bool,
}

fn utf16_slice(units: &[u16], start: usize, end: usize) -> String {
    if start >= end || start >= units.len() {
        return String::new();
    }
    let end = end.min(units.len());
    String::from_utf16_lossy(&units[start..end])
}

pub fn highlight_search_text(text: &str, ranges: &[ModelSearchTextRange]) -> Vec<SearchHighlightPart> {
    if ranges.is_empty() {
        return vec![SearchHighlightPart {
            text: text.to_string(),
            matched: false,
        }];
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut parts: Vec<SearchHighlightPart> = Vec::new();
    let mut cursor = 0usize;
    for range in ranges {
        if range.start > cursor {
            let slice = utf16_slice(&units, cursor, range.start);
            if !slice.is_empty() {
                parts.push(SearchHighlightPart {
                    text: slice,
                    matched: false,
                });
            }
        }
        parts.push(SearchHighlightPart {
            text: utf16_slice(&units, range.start, range.end),
            matched: true,
        });
        cursor = range.end;
    }
    if cursor < units.len() {
        parts.push(SearchHighlightPart {
            text: utf16_slice(&units, cursor, units.len()),
            matched: false,
        });
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::lib::model_menu_search::ModelSearchTextRange;

    #[core::prelude::v1::test]
    fn returns_single_unmatched_part_without_ranges() {
        assert_eq!(
            highlight_search_text("Kimi Pro", &[]),
            vec![SearchHighlightPart {
                text: "Kimi Pro".to_string(),
                matched: false,
            }]
        );
    }

    #[core::prelude::v1::test]
    fn splits_text_around_ranges() {
        let ranges = vec![
            ModelSearchTextRange { start: 0, end: 4 },
            ModelSearchTextRange { start: 5, end: 8 },
        ];
        assert_eq!(
            highlight_search_text("Kimi Pro Max", &ranges),
            vec![
                SearchHighlightPart { text: "Kimi".into(), matched: true },
                SearchHighlightPart { text: " ".into(), matched: false },
                SearchHighlightPart { text: "Pro".into(), matched: true },
                SearchHighlightPart { text: " Max".into(), matched: false },
            ]
        );
    }

    #[core::prelude::v1::test]
    fn slices_ranges_by_utf16_code_units() {
        let ranges = vec![ModelSearchTextRange { start: 2, end: 6 }];
        assert_eq!(
            highlight_search_text("😀Kimi", &ranges),
            vec![
                SearchHighlightPart { text: "😀".into(), matched: false },
                SearchHighlightPart { text: "Kimi".into(), matched: true },
            ]
        );
    }
}