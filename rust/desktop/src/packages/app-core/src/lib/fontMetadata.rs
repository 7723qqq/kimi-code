//! Port of packages/app-core/src/lib/fontMetadata.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use encoding_rs::{BIG5, EUC_KR, GB18030, SHIFT_JIS, UTF_16BE};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontNameRecord {
    pub id: u16,
    pub language: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontMetadata {
    pub names: Vec<FontNameRecord>,
}

fn language_of(platform: u16, id: u16) -> &'static str {
    if platform == 3 {
        if matches!(id, 0x0804 | 0x1004) {
            return "zh-Hans";
        }
        if matches!(id, 0x0404 | 0x0c04 | 0x1404) {
            return "zh-Hant";
        }
        return match id & 0x3ff {
            9 => "en",
            17 => "ja",
            18 => "ko",
            7 => "de",
            12 => "fr",
            10 => "es",
            16 => "it",
            25 => "ru",
            1 => "ar",
            _ => "und",
        };
    }
    if platform == 1 {
        return match id {
            0 => "en",
            1 => "fr",
            2 => "de",
            11 => "ja",
            19 => "zh-Hant",
            23 => "ko",
            33 => "zh-Hans",
            _ => "und",
        };
    }
    "und"
}

fn be_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

const MAC_ROMAN_HIGH: [char; 128] = [
    'Ä', 'Å', 'Ç', 'É', 'Ñ', 'Ö', 'Ü', 'á', 'à', 'â', 'ä', 'ã', 'å', 'ç', 'é', 'è',
    'ê', 'ë', 'í', 'ì', 'î', 'ï', 'ñ', 'ó', 'ò', 'ô', 'ö', 'õ', 'ú', 'ù', 'û', 'ü',
    '†', '°', '¢', '£', '§', '•', '¶', 'ß', '®', '©', '™', '´', '¨', '≠', 'Æ', 'Ø',
    '∞', '±', '≤', '≥', '¥', 'µ', '∂', '∑', '∏', 'π', '∫', 'ª', 'º', 'Ω', 'æ', 'ø',
    '¿', '¡', '¬', '√', 'ƒ', '≈', '∆', '«', '»', '…', '\u{00a0}', 'À', 'Ã', 'Õ', 'Œ', 'œ',
    '–', '—', '“', '”', '‘', '’', '÷', '◊', 'ÿ', 'Ÿ', '⁄', '€', '‹', '›', 'ﬁ', 'ﬂ',
    '‡', '·', '‚', '„', '‰', 'Â', 'Ê', 'Á', 'Ë', 'È', 'Í', 'Î', 'Ï', 'Ì', 'Ó', 'Ô',
    '\u{f8ff}', 'Ò', 'Ú', 'Û', 'Ù', 'ı', 'ˆ', '˜', '¯', '˘', '˙', '˚', '¸', '˝', '˛', 'ˇ',
];

fn decode_mac_roman(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&byte| {
            if byte < 0x80 {
                byte as char
            } else {
                MAC_ROMAN_HIGH[(byte - 0x80) as usize]
            }
        })
        .collect()
}

fn normalize_font_text(decoded: &str) -> String {
    let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned: String = collapsed
        .chars()
        .filter(|ch| !ch.is_control() && !matches!(*ch as u32, 0x202a..=0x202e | 0x2066..=0x2069))
        .collect();
    cleaned.trim().to_string()
}

fn decode_font_text(bytes: &[u8], encoding: &str) -> String {
    if encoding == "macintosh" {
        return normalize_font_text(&decode_mac_roman(bytes));
    }
    let codec = match encoding {
        "utf-16be" => UTF_16BE,
        "shift_jis" => SHIFT_JIS,
        "big5" => BIG5,
        "euc-kr" => EUC_KR,
        "gb18030" => GB18030,
        _ => return String::new(),
    };
    let (decoded, _, had_errors) = codec.decode(bytes);
    if had_errors {
        return String::new();
    }
    normalize_font_text(&decoded)
}

fn truncate_utf16_units(text: &str, limit: usize) -> String {
    let mut units = 0usize;
    let mut out = String::new();
    for ch in text.chars() {
        let len = ch.len_utf16();
        if units + len > limit {
            break;
        }
        units += len;
        out.push(ch);
    }
    out
}

pub fn parse_font_names(buffer: &[u8]) -> Vec<FontNameRecord> {
    if buffer.len() < 6 {
        return Vec::new();
    }
    let Some(format) = be_u16(buffer, 0) else {
        return Vec::new();
    };
    if format > 1 {
        return Vec::new();
    }
    let Some(count) = be_u16(buffer, 2) else {
        return Vec::new();
    };
    let Some(storage) = be_u16(buffer, 4).map(usize::from) else {
        return Vec::new();
    };
    if 6 + count as usize * 12 > storage || storage > buffer.len() {
        return Vec::new();
    }
    let decode = |offset: usize, length: usize, encoding: &str| -> String {
        if offset < storage || offset.saturating_add(length) > buffer.len() {
            return String::new();
        }
        decode_font_text(&buffer[offset..offset + length], encoding)
    };
    let mut tags: Vec<String> = Vec::new();
    let tag_start = 6 + count as usize * 12;
    if format == 1 && tag_start + 2 <= buffer.len() {
        let Some(tag_count) = be_u16(buffer, tag_start).map(usize::from) else {
            return Vec::new();
        };
        if tag_start + 2 + tag_count * 4 > storage {
            return Vec::new();
        }
        for i in 0..tag_count {
            let p = tag_start + 2 + i * 4;
            let length = be_u16(buffer, p).map(usize::from).unwrap_or(0);
            let offset = be_u16(buffer, p + 2).map(usize::from).unwrap_or(0);
            tags.push(decode(storage + offset, length, "utf-16be"));
        }
    }
    let mut names: Vec<FontNameRecord> = Vec::new();
    for i in 0..count as usize {
        let p = 6 + i * 12;
        let Some(platform) = be_u16(buffer, p) else { continue };
        let Some(encoding_id) = be_u16(buffer, p + 2) else { continue };
        let Some(language_id) = be_u16(buffer, p + 4) else { continue };
        let Some(id) = be_u16(buffer, p + 6) else { continue };
        if !matches!(id, 1 | 6 | 16 | 19) {
            continue;
        }
        let language: Option<String> = if language_id >= 0x8000 {
            tags.get((language_id - 0x8000) as usize).cloned()
        } else {
            Some(language_of(platform, language_id).to_string())
        };
        let Some(language) = language else { continue };
        if language.is_empty() {
            continue;
        }
        let encoding: Option<&str> = if platform == 0
            || (platform == 3 && matches!(encoding_id, 0 | 1 | 10))
        {
            Some("utf-16be")
        } else if platform == 1 {
            match encoding_id {
                0 => Some("macintosh"),
                1 => Some("shift_jis"),
                2 => Some("big5"),
                3 => Some("euc-kr"),
                25 => Some("gb18030"),
                _ => None,
            }
        } else {
            None
        };
        let Some(encoding) = encoding else { continue };
        let length = be_u16(buffer, p + 8).map(usize::from).unwrap_or(0);
        let offset = be_u16(buffer, p + 10).map(usize::from).unwrap_or(0);
        let text = decode(storage + offset, length, encoding);
        if !text.is_empty() {
            let limit = if id == 19 { 240 } else { 160 };
            names.push(FontNameRecord {
                id,
                language,
                text: truncate_utf16_units(&text, limit),
            });
        }
    }
    names
}

fn locale_score(language: &str, locale: &str) -> i32 {
    let wanted = locale.to_lowercase().replace('_', "-");
    let candidate = language.to_lowercase();
    if candidate == wanted {
        return 100;
    }
    if wanted.starts_with("zh") {
        let script = if ["hant", "tw", "hk", "mo"]
            .iter()
            .any(|needle| wanted.contains(needle))
        {
            "hant"
        } else {
            "hans"
        };
        if candidate.contains(script) {
            return 95;
        }
    }
    if candidate.split('-').next() == wanted.split('-').next() {
        return 80;
    }
    if candidate.starts_with("en") {
        return 20;
    }
    if candidate == "und" {
        return 10;
    }
    0
}

pub fn fontMetadataText(metadata: Option<&FontMetadata>, locale: &str, kind: &str) -> String {
    let ids: &[u16] = if kind == "sample" { &[19] } else { &[16, 1] };
    let Some(metadata) = metadata else {
        return String::new();
    };
    let mut filtered: Vec<(usize, &FontNameRecord)> = metadata
        .names
        .iter()
        .enumerate()
        .filter(|(_, record)| ids.contains(&record.id))
        .collect();
    filtered.sort_by(|(ia, a), (ib, b)| {
        let score_b = locale_score(&b.language, locale);
        let score_a = locale_score(&a.language, locale);
        score_b
            .cmp(&score_a)
            .then_with(|| {
                let index_of = |id: u16| ids.iter().position(|candidate| *candidate == id).unwrap_or(usize::MAX);
                index_of(a.id).cmp(&index_of(b.id))
            })
            .then(ia.cmp(ib))
    });
    filtered
        .first()
        .map(|(_, record)| record.text.clone())
        .unwrap_or_default()
}

fn read_range(data: &[u8], offset: usize, length: usize) -> Result<&[u8], String> {
    let end = offset
        .checked_add(length)
        .ok_or_else(|| "Invalid font table bounds".to_string())?;
    data.get(offset..end)
        .ok_or_else(|| "Invalid font table bounds".to_string())
}

pub fn read_font_metadata(data: &[u8], postscript_name: Option<&str>) -> Result<FontMetadata, String> {
    let header = read_range(data, 0, 12)?;
    let mut offsets: Vec<usize> = vec![0];
    if be_u32(header, 0) == Some(0x74746366) {
        let count = be_u32(header, 8).unwrap_or(0) as usize;
        if count == 0 || count > 1024 {
            return Err("Invalid font collection".to_string());
        }
        let entries = read_range(data, 12, count.checked_mul(4).ok_or_else(|| "Invalid font table bounds".to_string())?)?;
        offsets = (0..count)
            .map(|i| be_u32(entries, i * 4).unwrap_or(0) as usize)
            .collect();
        if postscript_name.is_none() && count > 1 {
            return Err("Font collection face is required".to_string());
        }
    }
    for offset in &offsets {
        let offset = *offset;
        let face = read_range(data, offset, 12)?;
        let magic = be_u32(face, 0).unwrap_or(0);
        if !matches!(magic, 0x00010000 | 0x4f54544f | 0x74727565) {
            return Err("Unsupported font container".to_string());
        }
        let count = be_u16(face, 4).unwrap_or(0) as usize;
        let entries = read_range(
            data,
            offset + 12,
            count.checked_mul(16).ok_or_else(|| "Invalid font table bounds".to_string())?,
        )?;
        let mut tables: std::collections::HashMap<String, (usize, usize)> = std::collections::HashMap::new();
        for i in 0..count {
            let p = i * 16;
            let tag_bytes = read_range(entries, p, 4)?;
            let tag: String = tag_bytes.iter().map(|&b| b as char).collect();
            let table_offset = be_u32(entries, p + 8).unwrap_or(0) as usize;
            let table_length = be_u32(entries, p + 12).unwrap_or(0) as usize;
            tables.insert(tag, (table_offset, table_length));
        }
        let Some(&(name_offset, name_length)) = tables.get("name") else {
            return Err("Invalid font name table".to_string());
        };
        if name_length > 2 * 1024 * 1024 {
            return Err("Invalid font name table".to_string());
        }
        let names = parse_font_names(read_range(data, name_offset, name_length)?);
        if offsets.len() > 1
            && !names
                .iter()
                .any(|record| record.id == 6 && Some(record.text.as_str()) == postscript_name)
        {
            continue;
        }
        return Ok(FontMetadata { names });
    }
    Err("Font collection face not found".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name_record(platform: u16, encoding: u16, lang: u16, id: u16, text: &str) -> Vec<u8> {
        let utf16: Vec<u8> = text.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        let mut out = Vec::new();
        out.extend_from_slice(&platform.to_be_bytes());
        out.extend_from_slice(&encoding.to_be_bytes());
        out.extend_from_slice(&lang.to_be_bytes());
        out.extend_from_slice(&id.to_be_bytes());
        out.extend_from_slice(&(utf16.len() as u16).to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend(utf16);
        out
    }

    fn build_name_table(records: &[Vec<u8>]) -> Vec<u8> {
        let storage = 6 + records.len() * 12;
        let mut table = Vec::new();
        table.extend_from_slice(&0u16.to_be_bytes());
        table.extend_from_slice(&(records.len() as u16).to_be_bytes());
        table.extend_from_slice(&(storage as u16).to_be_bytes());
        let mut cursor = 0usize;
        for record in records {
            let r = record.clone();
            let platform = u16::from_be_bytes([r[0], r[1]]);
            let encoding = u16::from_be_bytes([r[2], r[3]]);
            let lang = u16::from_be_bytes([r[4], r[5]]);
            let id = u16::from_be_bytes([r[6], r[7]]);
            let length = u16::from_be_bytes([r[8], r[9]]);
            table.extend_from_slice(&platform.to_be_bytes());
            table.extend_from_slice(&encoding.to_be_bytes());
            table.extend_from_slice(&lang.to_be_bytes());
            table.extend_from_slice(&id.to_be_bytes());
            table.extend_from_slice(&length.to_be_bytes());
            table.extend_from_slice(&(cursor as u16).to_be_bytes());
            cursor += length as usize;
        }
        for record in records {
            table.extend_from_slice(&record[12..]);
        }
        table
    }

    #[core::prelude::v1::test]
    fn parses_utf16_names_and_dedupes_whitespace() {
        let records = vec![
            name_record(3, 1, 0x0409, 1, "  Hello \t Font  "),
            name_record(3, 1, 0x0804, 16, "字体中文"),
            name_record(3, 1, 0x0409, 6, "HelloFont-Regular"),
        ];
        let names = parse_font_names(&build_name_table(&records));
        assert_eq!(names.len(), 3);
        assert_eq!(names[0].text, "Hello Font");
        assert_eq!(names[0].language, "en");
        assert_eq!(names[1].language, "zh-Hans");
        assert_eq!(names[1].id, 16);
        assert_eq!(names[2].text, "HelloFont-Regular");
    }

    #[core::prelude::v1::test]
    fn selects_metadata_text_by_locale_priority() {
        let metadata = FontMetadata {
            names: vec![
                FontNameRecord { id: 1, language: "en".into(), text: "Latin Name".into() },
                FontNameRecord { id: 16, language: "zh-Hant".into(), text: "繁體名".into() },
                FontNameRecord { id: 1, language: "zh-Hans".into(), text: "简体名".into() },
                FontNameRecord { id: 19, language: "ja".into(), text: "サンプル".into() },
            ],
        };
        assert_eq!(fontMetadataText(Some(&metadata), "zh-TW", "name"), "繁體名");
        assert_eq!(fontMetadataText(Some(&metadata), "zh-CN", "name"), "简体名");
        assert_eq!(fontMetadataText(Some(&metadata), "fr-FR", "name"), "Latin Name");
        assert_eq!(fontMetadataText(Some(&metadata), "ja-JP", "sample"), "サンプル");
        assert_eq!(fontMetadataText(None, "en", "name"), "");
    }

    #[core::prelude::v1::test]
    fn decodes_mac_roman_legacy_names() {
        let mut table = Vec::new();
        table.extend_from_slice(&0u16.to_be_bytes());
        table.extend_from_slice(&1u16.to_be_bytes());
        table.extend_from_slice(&18u16.to_be_bytes());
        table.extend_from_slice(&1u16.to_be_bytes());
        table.extend_from_slice(&0u16.to_be_bytes());
        table.extend_from_slice(&0u16.to_be_bytes());
        table.extend_from_slice(&1u16.to_be_bytes());
        table.extend_from_slice(&1u16.to_be_bytes());
        table.extend_from_slice(&0u16.to_be_bytes());
        table.extend_from_slice(&[0x8e]);
        let names = parse_font_names(&table);
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].language, "en");
        assert_eq!(names[0].text, "é");
    }

    #[core::prelude::v1::test]
    fn reads_name_table_from_sfnt_container() {
        let records = vec![name_record(3, 1, 0x0409, 1, "Container Font")];
        let name_table = build_name_table(&records);
        let mut font = Vec::new();
        font.extend_from_slice(&0x00010000u32.to_be_bytes());
        font.extend_from_slice(&1u16.to_be_bytes());
        font.extend_from_slice(&0u16.to_be_bytes());
        font.extend_from_slice(&0u16.to_be_bytes());
        font.extend_from_slice(&0u16.to_be_bytes());
        // single table record: 'name'
        font.extend_from_slice(b"name");
        font.extend_from_slice(&0u32.to_be_bytes());
        font.extend_from_slice(&28u32.to_be_bytes());
        font.extend_from_slice(&(name_table.len() as u32).to_be_bytes());
        font.extend_from_slice(&name_table);
        let metadata = read_font_metadata(&font, None).unwrap();
        assert_eq!(metadata.names[0].text, "Container Font");
        assert!(read_font_metadata(&font[..10], None).is_err());
    }
}