//! Port of packages/app-markdown/src/lib/imageSources.ts using UTF-16 offsets.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageSource {
    pub start: usize,
    pub end: usize,
    pub src: String,
}

fn js_whitespace(unit: u16) -> bool {
    unit == 0xFEFF || char::from_u32(unit as u32).is_some_and(char::is_whitespace)
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn slice_string(units: &[u16], start: usize, end: usize) -> String {
    String::from_utf16_lossy(&units[start..end])
}

fn find_unit(units: &[u16], target: u16, from: usize) -> Option<usize> {
    if from >= units.len() {
        return None;
    }
    units[from..]
        .iter()
        .position(|unit| *unit == target)
        .map(|index| from + index)
}

fn is_ascii_word(unit: u16) -> bool {
    (unit as u8 as char).is_ascii_alphanumeric() && unit <= 0x7F || unit == b'_' as u16
}

fn starts_with_ascii_ci(units: &[u16], at: usize, needle: &str) -> Option<bool> {
    let bytes = needle.as_bytes();
    if at + bytes.len() > units.len() {
        return None;
    }
    let mut matched = true;
    for (offset, byte) in bytes.iter().enumerate() {
        let unit = units[at + offset];
        if unit > 0x7F || (unit as u8).to_ascii_lowercase() != byte.to_ascii_lowercase() {
            matched = false;
            break;
        }
    }
    Some(matched)
}

fn is_local_image_path(units: &[u16], start: usize) -> bool {
    let limit = (start + 12).min(units.len());
    let Some(prefix_units) = units.get(start..limit) else {
        return false;
    };
    let text = String::from_utf16_lossy(prefix_units).to_ascii_lowercase();
    if text.starts_with('/') {
        return true;
    }
    if text.starts_with('~') {
        return text.len() == 1 || text.as_bytes().get(1) == Some(&b'/');
    }
    let bytes = text.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    if text.starts_with("\\\\") || text.starts_with("file://") {
        return true;
    }
    false
}

fn is_local_image_ext(candidate: &str) -> bool {
    let lower = candidate.to_ascii_lowercase();
    let Some(dot) = lower.rfind('.') else {
        return false;
    };
    matches!(
        &lower[dot..],
        ".avif" | ".bmp" | ".gif" | ".ico" | ".jpg" | ".jpeg" | ".png" | ".svg" | ".tif"
            | ".tiff" | ".webp"
    )
}

fn line_closing_paren(units: &[u16], from: usize, line_end: usize) -> isize {
    let mut depth = 0usize;
    let mut cursor = from;
    while cursor < line_end && cursor < units.len() {
        let ch = units[cursor];
        if ch == b'\\' as u16 {
            cursor += 2;
            continue;
        }
        if ch == b'(' as u16 {
            depth += 1;
        } else if ch == b')' as u16 {
            if depth == 0 {
                return cursor as isize;
            }
            depth -= 1;
        }
        cursor += 1;
    }
    -1
}

fn bare_image_destination(units: &[u16], start: usize, line_end: usize) -> Option<(usize, usize)> {
    let mut depth = 0usize;
    let mut cursor = start;
    while cursor < line_end && !js_whitespace(units[cursor]) {
        let ch = units[cursor];
        if ch == b'\\' as u16 {
            cursor += 2;
            continue;
        }
        if ch == b'(' as u16 {
            depth += 1;
        } else if ch == b')' as u16 {
            if depth == 0 {
                return Some((cursor, cursor));
            }
            depth -= 1;
        }
        cursor += 1;
    }
    if cursor == start {
        return None;
    }
    let end = cursor.min(line_end);
    let spaced = cursor < line_end;
    while cursor < units.len() && js_whitespace(units[cursor]) {
        cursor += 1;
    }
    if units.get(cursor) == Some(&(b')' as u16)) {
        return Some((end, cursor));
    }
    let quote = *units.get(cursor)?;
    if quote == b'"' as u16 || quote == b'\'' as u16 {
        let mut quote_end = cursor + 1;
        while quote_end < units.len() && units[quote_end] != quote {
            if units[quote_end] == b'\\' as u16 {
                quote_end += 1;
            }
            quote_end += 1;
        }
        let close = if quote_end < units.len() {
            find_unit(units, b')' as u16, quote_end + 1)
        } else {
            None
        };
        let close = close?;
        return Some((end, close));
    }
    let close = line_closing_paren(units, end, line_end);
    if close == -1 {
        return None;
    }
    let close = close as usize;
    if spaced && is_local_image_path(units, start) {
        let mut candidate_len = close.saturating_sub(start);
        while candidate_len > 0 && js_whitespace(units[start + candidate_len - 1]) {
            candidate_len -= 1;
        }
        let candidate = slice_string(units, start, start + candidate_len);
        if is_local_image_ext(&candidate) && !candidate.contains('"') && !candidate.contains('\'') {
            return Some((start + candidate_len, close));
        }
    }
    Some((end, close))
}

pub fn image_sources(text: &str) -> Vec<ImageSource> {
    let has_markdown = text.contains("![");
    let units_value = units(text);
    let has_html = (0..units_value.len()).any(|index| match_img_tag(&units_value, index).is_some());
    if !has_markdown && !has_html {
        return Vec::new();
    }
    let units = units_value;
    let len = units.len();
    let mut sources: Vec<ImageSource> = Vec::new();
    let angle_closes: Vec<usize> = units
        .iter()
        .enumerate()
        .filter(|(_, unit)| **unit == b'>' as u16)
        .map(|(index, _)| index)
        .collect();
    let line_ends: Vec<usize> = units
        .iter()
        .enumerate()
        .filter(|(_, unit)| **unit == b'\n' as u16)
        .map(|(index, _)| index)
        .collect();
    let mut angle_cursor = 0usize;
    let mut line_cursor = 0usize;
    let mut label_close: isize = -1;
    let mut destination_close: isize = -1;
    let mut i: isize = 0;
    while (i as usize) < len {
        let index = i as usize;
        if units[index] != b'!' as u16 || units.get(index + 1) != Some(&(b'[' as u16)) {
            i += 1;
            continue;
        }
        if label_close < (index + 2) as isize {
            label_close = find_unit(&units, b']' as u16, index + 2)
                .map(|value| value as isize)
                .unwrap_or(-1);
        }
        if label_close == -1 {
            break;
        }
        let label_close_usize = label_close as usize;
        if units.get(label_close_usize + 1) != Some(&(b'(' as u16)) {
            i = label_close;
            i += 1;
            continue;
        }
        let mut start = label_close_usize + 2;
        if destination_close < start as isize {
            destination_close = find_unit(&units, b')' as u16, start)
                .map(|value| value as isize)
                .unwrap_or(-1);
        }
        if destination_close == -1 {
            break;
        }
        let destination_close_usize = destination_close as usize;
        while start < destination_close_usize && js_whitespace(units[start]) {
            start += 1;
        }
        let end: usize;
        while angle_cursor < angle_closes.len() && angle_closes[angle_cursor] <= start {
            angle_cursor += 1;
        }
        while line_cursor < line_ends.len() && line_ends[line_cursor] < start {
            line_cursor += 1;
        }
        let angle_close: isize = if units.get(start) == Some(&(b'<' as u16)) {
            angle_closes
                .get(angle_cursor)
                .map(|value| *value as isize)
                .unwrap_or(-1)
        } else {
            -1
        };
        let line_end = line_ends.get(line_cursor).copied().unwrap_or(len);
        if angle_close != -1 && (angle_close as usize) < line_end {
            let angle_close_usize = angle_close as usize;
            let Some(close) = find_unit(&units, b')' as u16, angle_close_usize + 1) else {
                break;
            };
            destination_close = close as isize;
            start += 1;
            end = angle_close_usize;
        } else {
            let has_space_or_quote = units[start..line_end.min(len)]
                .iter()
                .any(|unit| js_whitespace(*unit) || *unit == b'"' as u16 || *unit == b'\'' as u16);
            if destination_close_usize > line_end && !has_space_or_quote {
                i = line_end as isize;
                i += 1;
                continue;
            }
            let Some((bare_end, bare_close)) = bare_image_destination(&units, start, line_end)
            else {
                i = destination_close;
                i += 1;
                continue;
            };
            end = bare_end;
            destination_close = bare_close as isize;
        }
        if end > start {
            sources.push(ImageSource {
                start,
                end,
                src: slice_string(&units, start, end),
            });
        }
        i = destination_close;
        i += 1;
    }

    let mut html_sources: Vec<ImageSource> = Vec::new();
    let mut tag_end: isize = -1;
    let mut search_from = 0usize;
    while let Some(tag_start) = find_img_tag_from(&units, search_from) {
        let after_tag = tag_start + 4;
        if tag_end < after_tag as isize {
            tag_end = find_unit(&units, b'>' as u16, after_tag)
                .map(|value| value as isize)
                .unwrap_or(-1);
        }
        if tag_end == -1 {
            break;
        }
        let tag_end_usize = tag_end as usize;
        let mut src_search = after_tag;
        while let Some(src_start) =
            find_src_quote(&units, src_search, tag_end_usize)
        {
            let start = src_start + 5;
            let Some(end) = find_unit(&units, b'"' as u16, start) else {
                break;
            };
            if end == start {
                src_search = start;
                continue;
            }
            html_sources.push(ImageSource {
                start,
                end,
                src: slice_string(&units, start, end),
            });
            if end as isize > tag_end {
                tag_end = end as isize;
            }
            break;
        }
        let next = tag_end + 1;
        if next <= after_tag as isize {
            break;
        }
        search_from = next as usize;
    }

    let mut merged = Vec::with_capacity(sources.len() + html_sources.len());
    let mut markdown_index = 0usize;
    let mut html_index = 0usize;
    while markdown_index < sources.len() || html_index < html_sources.len() {
        let markdown = sources.get(markdown_index);
        let html = html_sources.get(html_index);
        match (markdown, html) {
            (Some(markdown), Some(html)) if markdown.start <= html.start => {
                merged.push(markdown.clone());
                markdown_index += 1;
            }
            (Some(markdown), None) => {
                merged.push(markdown.clone());
                markdown_index += 1;
            }
            (_, Some(html)) => {
                merged.push(html.clone());
                html_index += 1;
            }
            (None, None) => break,
        }
    }
    merged
}

fn match_img_tag(units: &[u16], at: usize) -> Option<usize> {
    if starts_with_ascii_ci(units, at, "<img") != Some(true) {
        return None;
    }
    let after = at + 4;
    if after < units.len() && is_ascii_word(units[after]) {
        return None;
    }
    Some(after)
}

fn find_img_tag_from(units: &[u16], from: usize) -> Option<usize> {
    let mut index = from;
    while index < units.len() {
        if let Some(_) = match_img_tag(units, index) {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn find_src_quote(units: &[u16], from: usize, to: usize) -> Option<usize> {
    let mut index = from;
    while index + 4 <= to {
        let boundary = index == 0 || !is_ascii_word(units[index - 1]);
        if boundary && starts_with_ascii_ci(units, index, "src=\"") == Some(true) {
            return Some(index);
        }
        index += 1;
    }
    None
}

pub fn rewrite_image_sources(
    text: &str,
    sources: &[ImageSource],
    mut resolve: impl FnMut(&str) -> Option<String>,
) -> String {
    let units = units(text);
    let mut parts: Vec<u16> = Vec::with_capacity(units.len());
    let mut cursor = 0usize;
    for source in sources {
        if source.start < cursor {
            continue;
        }
        let Some(next) = resolve(&source.src) else {
            continue;
        };
        if source.end > units.len() || source.start > source.end {
            continue;
        }
        parts.extend_from_slice(&units[cursor..source.start]);
        parts.extend(next.encode_utf16());
        cursor = source.end;
    }
    parts.extend_from_slice(&units[cursor.min(units.len())..]);
    String::from_utf16_lossy(&parts)
}

fn character_positions(text: &str, character: char) -> Vec<usize> {
    text.chars()
        .enumerate()
        .filter_map(|(i, ch)| if ch == character { Some(i) } else { None })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn scans_markdown_and_html_sources() {
        let sources = image_sources("![a](x.png) and <IMG SRC=\"https://e/x.png\">");
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0], ImageSource { start: 5, end: 10, src: "x.png".to_string() });
        assert_eq!(sources[1].src, "https://e/x.png");
        assert!(image_sources("plain text").is_empty());
    }

    #[core::prelude::v1::test]
    fn handles_angle_and_local_bare_destinations() {
        let angle = image_sources("![alt](<my image.png> \"title\")");
        assert_eq!(angle.len(), 1);
        assert_eq!(angle[0].src, "my image.png");
        let local = image_sources("![alt](/tmp/my image.png)");
        assert_eq!(local.len(), 1);
        assert_eq!(local[0].src, "/tmp/my image.png");
        let parens = image_sources("![alt](a(1).png)");
        assert_eq!(parens[0].src, "a(1).png");
    }

    #[core::prelude::v1::test]
    fn uses_utf16_offsets_and_skips_non_images() {
        let text = "😀 ![alt](图.png) ![x]() <img data-x=\"no\" src=\"b.png\">";
        let sources = image_sources(text);
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].src, "图.png");
        assert_eq!(sources[1].src, "b.png");
        let units: Vec<u16> = text.encode_utf16().collect();
        let extracted: String = String::from_utf16(&units[sources[0].start..sources[0].end]).unwrap();
        assert_eq!(extracted, "图.png");
    }

    #[core::prelude::v1::test]
    fn rewrites_selected_sources() {
        let text = "![a](x.png) ![b](y.png)";
        let sources = image_sources(text);
        let rewritten = rewrite_image_sources(text, &sources, |src| {
            if src == "x.png" {
                Some("z.png".to_string())
            } else {
                None
            }
        });
        assert_eq!(rewritten, "![a](z.png) ![b](y.png)");
        let overlapping = vec![
            ImageSource { start: 0, end: 3, src: "a".to_string() },
            ImageSource { start: 2, end: 5, src: "b".to_string() },
        ];
        assert_eq!(
            rewrite_image_sources("abcdef", &overlapping, |_| Some("X".to_string())),
            "Xdef"
        );
    }
}