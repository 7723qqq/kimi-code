#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextReplacement {
    pub start: usize,
    pub end: usize,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceMappedText {
    pub source: String,
    pub text: String,
    pub starts: Vec<usize>,
    pub ends: Vec<usize>,
}

pub fn replace_with_source_map(source: &str, replacements: &[TextReplacement]) -> SourceMappedText {
    let source_units: Vec<u16> = source.encode_utf16().collect();
    let mut out_units: Vec<u16> = Vec::new();
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    let keep = |from: usize, to: usize, out: &mut Vec<u16>, starts: &mut Vec<usize>, ends: &mut Vec<usize>| {
        for i in from..to {
            out.push(source_units[i]);
            starts.push(i);
            ends.push(i + 1);
        }
    };
    let mut ordered: Vec<&TextReplacement> = replacements.iter().collect();
    ordered.sort_by_key(|replacement| replacement.start);
    let mut cursor = 0usize;
    for replacement in ordered {
        let start = replacement.start.max(cursor).min(source_units.len());
        let end = replacement.end.max(start).min(source_units.len());
        keep(cursor, start, &mut out_units, &mut starts, &mut ends);
        if let Some(inserted) = &replacement.text {
            for unit in inserted.encode_utf16() {
                out_units.push(unit);
                starts.push(start);
                ends.push(end);
            }
        }
        cursor = end;
    }
    keep(cursor, source_units.len(), &mut out_units, &mut starts, &mut ends);
    SourceMappedText {
        source: source.to_string(),
        text: String::from_utf16_lossy(&out_units),
        starts,
        ends,
    }
}

pub fn trim_spans(source: &str) -> Vec<TextReplacement> {
    let total = source.encode_utf16().count();
    let trimmed_start = source.trim_start();
    let start = total - trimmed_start.encode_utf16().count();
    let end = start.max(source.trim_end().encode_utf16().count());
    vec![
        TextReplacement { start: 0, end: start, text: None },
        TextReplacement { start: end, end: total, text: None },
    ]
}

pub fn source_offset_at(mapped: &SourceMappedText, offset: usize) -> usize {
    if offset < mapped.starts.len() {
        return mapped.starts[offset];
    }
    mapped
        .ends
        .last()
        .copied()
        .unwrap_or_else(|| mapped.source.encode_utf16().count())
}

pub fn source_offset_after(mapped: &SourceMappedText, offset: usize) -> usize {
    if offset > 0 && offset <= mapped.ends.len() {
        return mapped.ends[offset - 1];
    }
    if offset == 0 {
        source_offset_at(mapped, 0)
    } else {
        mapped.source.encode_utf16().count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_replacements_and_offsets_back_to_source() {
        let mapped = replace_with_source_map(
            "hello world",
            &[
                TextReplacement { start: 6, end: 11, text: Some("there".to_string()) },
                TextReplacement { start: 0, end: 5, text: None },
            ],
        );
        assert_eq!(mapped.text, " there");
        assert_eq!(mapped.starts, vec![5, 6, 6, 6, 6, 6]);
        assert_eq!(mapped.ends, vec![6, 11, 11, 11, 11, 11]);
        assert_eq!(source_offset_at(&mapped, 0), 5);
        assert_eq!(source_offset_at(&mapped, 99), 11);
        assert_eq!(source_offset_after(&mapped, 1), 6);
        assert_eq!(source_offset_after(&mapped, 2), 11);
        assert_eq!(source_offset_after(&mapped, 0), 5);
    }

    #[core::prelude::v1::test]
    fn trims_spans_using_js_utf16_length() {
        assert_eq!(
            trim_spans("  hi  "),
            vec![
                TextReplacement { start: 0, end: 2, text: None },
                TextReplacement { start: 4, end: 6, text: None },
            ]
        );
        let mapped = replace_with_source_map("a", &[TextReplacement { start: 0, end: 1, text: Some("xy".to_string()) }]);
        assert_eq!(mapped.text, "xy");
        assert_eq!(mapped.starts, vec![0, 0]);
        assert_eq!(mapped.ends, vec![1, 1]);
    }
}