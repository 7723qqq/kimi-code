//! Port of `packages/app-markdown/src/lib/inlineMath.ts` (629 lines).
//!
//! Complete inline-math matcher: code-span / URL / raw-HTML / template-string
//! shielding, currency heuristics, `\(...\)` and `$...$` detection, markdown-it
//! inline rule, and parser configuration. JS UTF-16 indexing is preserved by
//! operating on UTF-16 code units.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_markdown::src::lib::taskListSpacing::configure_task_list_spacing;

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/inlineMath.ts";
pub const TS_LINES: usize = 629;

pub const TS_FUNCTIONS: &[&str] = &["createInlineMathMatcher", "mathInlineRule", "configureMarkdownIt"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("InlineMathMatch", "interface"),
    ("InlineMathMatcher", "type"),
    ("createInlineMathMatcher", "function"),
    ("mathInlineRule", "function"),
    ("configureMarkdownIt", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InlineMathMatch {
    pub content: String,
    pub end: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InlineMathToken {
    pub r#type: String,
    pub tag: String,
    pub nesting: i32,
    pub content: String,
    pub markup: String,
    pub raw: String,
    pub loading: bool,
}

#[derive(Clone, Debug, Default)]
pub struct InlineMathRuleState {
    pub src: String,
    pub pos: usize,
    pub pos_max: usize,
    pub content: String,
    pub markup: String,
    pub raw: String,
    pub loading: bool,
    pub tokens: Vec<InlineMathToken>,
    cache_src: String,
    cache: Option<InlineMathMatcher>,
    cache_last_end: isize,
}

impl InlineMathRuleState {
    pub fn push(&mut self, r#type: &str, tag: &str, nesting: i32) -> usize {
        self.tokens.push(InlineMathToken {
            r#type: r#type.to_string(),
            tag: tag.to_string(),
            nesting,
            content: String::new(),
            markup: String::new(),
            raw: String::new(),
            loading: false,
        });
        self.tokens.len() - 1
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkdownItState {
    pub id: String,
    pub typographer: bool,
    pub inline_rules: Vec<(String, String)>,
}

const NO_CLOSER: i32 = -1;
const FLAG_INVISIBLE: u8 = 1;
const FLAG_POISON: u8 = 2;
const FLAG_VALID_CLOSER: u8 = 3;

fn units(src: &str) -> Vec<u16> {
    src.encode_utf16().collect()
}

fn unit_at(src: &[u16], index: isize) -> Option<u16> {
    if index < 0 || index as usize >= src.len() {
        None
    } else {
        Some(src[index as usize])
    }
}

fn char_at_code_point(src: &[u16], index: isize) -> Option<char> {
    let unit = unit_at(src, index)?;
    if (0xD800..=0xDBFF).contains(&unit) {
        if let Some(low) = unit_at(src, index + 1) {
            if (0xDC00..=0xDFFF).contains(&low) {
                let cp = 0x10000 + (((unit as u32) - 0xD800) << 10) + ((low as u32) - 0xDC00);
                return char::from_u32(cp);
            }
        }
    }
    char::from_u32(unit as u32)
}

fn char_before(src: &[u16], index: isize) -> Option<char> {
    if index <= 0 {
        return None;
    }
    let code = unit_at(src, index - 1)?;
    let start = if (0xDC00..=0xDFFF).contains(&code) && index > 1 {
        index - 2
    } else {
        index - 1
    };
    char_at_code_point(src, start)
}

fn slice_utf16(src: &[u16], start: usize, end: usize) -> String {
    if start >= end || start >= src.len() {
        return String::new();
    }
    let end = end.min(src.len());
    String::from_utf16_lossy(&src[start..end])
}

fn is_escaped_at(src: &[u16], index: usize) -> bool {
    let mut backslashes = 0usize;
    let mut i = index as isize - 1;
    while i >= 0 && src[i as usize] == b'\\' as u16 {
        backslashes += 1;
        i -= 1;
    }
    backslashes % 2 == 1
}

fn is_whitespace_char(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n' | '\u{000b}' | '\u{000c}' | '\r' | ' '
            | '\u{00a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

fn is_whitespace(unit: Option<u16>) -> bool {
    unit.and_then(|u| char::from_u32(u as u32)).map(is_whitespace_char).unwrap_or(false)
}

fn is_whitespace_at(src: &[u16], index: isize) -> bool {
    match unit_at(src, index) {
        Some(u) => char::from_u32(u as u32).map(is_whitespace_char).unwrap_or(false),
        None => false,
    }
}

fn is_decimal_digit(ch: char) -> bool {
    let cp = ch as u32;
    const RANGES: &[(u32, u32)] = &[
        (0x0030, 0x0039), (0x0660, 0x0669), (0x06F0, 0x06F9), (0x07C0, 0x07C9),
        (0x0966, 0x096F), (0x09E6, 0x09EF), (0x0A66, 0x0A6F), (0x0AE6, 0x0AEF),
        (0x0B66, 0x0B6F), (0x0BE6, 0x0BEF), (0x0C66, 0x0C6F), (0x0CE6, 0x0CEF),
        (0x0D66, 0x0D6F), (0x0DE6, 0x0DEF), (0x0E50, 0x0E59), (0x0ED0, 0x0ED9),
        (0x0F20, 0x0F29), (0x1040, 0x1049), (0x1090, 0x1099), (0x17E0, 0x17E9),
        (0x1810, 0x1819), (0x1946, 0x194F), (0x19D0, 0x19D9), (0x1A80, 0x1A89),
        (0x1A90, 0x1A99), (0x1B50, 0x1B59), (0x1BB0, 0x1BB9), (0x1C40, 0x1C49),
        (0x1C50, 0x1C59), (0xA620, 0xA629), (0xA8D0, 0xA8D9), (0xA900, 0xA909),
        (0xA9D0, 0xA9D9), (0xA9F0, 0xA9F9), (0xAA50, 0xAA59), (0xABF0, 0xABF9),
        (0xFF10, 0xFF19), (0x104A0, 0x104A9), (0x10D30, 0x10D39), (0x11066, 0x1106F),
        (0x110F0, 0x110F9), (0x11136, 0x1113F), (0x111D0, 0x111D9), (0x112F0, 0x112F9),
        (0x11450, 0x11459), (0x114D0, 0x114D9), (0x11650, 0x11659), (0x116C0, 0x116C9),
        (0x11730, 0x11739), (0x118E0, 0x118E9), (0x11950, 0x11959), (0x11C50, 0x11C59),
        (0x11D50, 0x11D59), (0x11DA0, 0x11DA9), (0x16A60, 0x16A69), (0x16AC0, 0x16AC9),
        (0x16B50, 0x16B59), (0x1D7CE, 0x1D7FF), (0x1E140, 0x1E149), (0x1E2F0, 0x1E2F9),
        (0x1E4F0, 0x1E4F9), (0x1E950, 0x1E959),
    ];
    RANGES.iter().any(|(lo, hi)| cp >= *lo && cp <= *hi)
}

fn is_digit(unit: Option<u16>) -> bool {
    unit.and_then(|u| char::from_u32(u as u32)).map(is_decimal_digit).unwrap_or(false)
}

fn is_digit_code_point(src: &[u16], index: isize) -> bool {
    char_at_code_point(src, index).map(is_decimal_digit).unwrap_or(false)
}

fn is_letter(ch: char) -> bool {
    ch.is_alphabetic()
}

fn is_ascii_upper(unit: Option<u16>) -> bool {
    matches!(unit, Some(u) if (b'A' as u16..=b'Z' as u16).contains(&u))
}

const CURRENCY_PREFIXES: &[&str] = &[
    "AED", "AFN", "ALL", "AMD", "ANG", "AOA", "ARS", "AUD", "AWG", "AZN", "BAM", "BBD",
    "BDT", "BGN", "BHD", "BIF", "BMD", "BND", "BOB", "BRL", "BSD", "BTN", "BWP", "BYN",
    "BZD", "CAD", "CDF", "CHF", "CLF", "CLP", "CNY", "COP", "CRC", "CUC", "CUP", "CVE",
    "CZK", "DJF", "DKK", "DOP", "DZD", "EGP", "ERN", "ETB", "EUR", "FJD", "FKP", "GBP",
    "GEL", "GHS", "GIP", "GMD", "GNF", "GTQ", "GYD", "HKD", "HNL", "HRK", "HTG", "HUF",
    "IDR", "ILS", "INR", "IQD", "IRR", "ISK", "JMD", "JOD", "JPY", "KES", "KGS", "KHR",
    "KMF", "KPW", "KRW", "KWD", "KYD", "KZT", "LAK", "LBP", "LKR", "LRD", "LSL", "LYD",
    "MAD", "MDL", "MGA", "MKD", "MMK", "MNT", "MOP", "MRU", "MUR", "MVR", "MWK", "MXN",
    "MYR", "MZN", "NAD", "NGN", "NIO", "NOK", "NPR", "NZD", "OMR", "PAB", "PEN", "PGK",
    "PHP", "PKR", "PLN", "PYG", "QAR", "RON", "RSD", "RUB", "RWF", "SAR", "SBD", "SCR",
    "SDG", "SEK", "SGD", "SHP", "SLE", "SLL", "SOS", "SRD", "SSP", "STN", "SVC", "SYP",
    "SZL", "THB", "TJS", "TMT", "TND", "TOP", "TRY", "TTD", "TWD", "TZS", "UAH", "UGX",
    "USD", "UYU", "UZS", "VED", "VES", "VND", "VUV", "WST", "XAF", "XCD", "XOF", "XPF",
    "YER", "ZAR", "ZMW", "ZWL", "HK", "US", "SG", "AU", "CA", "NZ", "NT", "TW", "RMB",
    "MEX", "TT", "BZ", "EU", "UK",
];

fn is_currency_shaped(src: &[u16], pos: isize) -> bool {
    let ch = unit_at(src, pos + 1);
    if is_digit_code_point(src, pos + 1) {
        return true;
    }
    let sign = matches!(
        ch,
        Some(u) if u == b'-' as u16 || u == b'+' as u16 || u == b'.' as u16 || u == 0x2212 || u == 0xFF0B || u == 0xFF0D
    );
    sign && is_digit_code_point(src, pos + 2)
}

fn has_currency_prefix(src: &[u16], pos: isize) -> bool {
    if !is_ascii_upper(unit_at(src, pos - 1)) {
        return false;
    }
    let mut start = pos - 1;
    while start > 0 && is_ascii_upper(unit_at(src, start - 1)) {
        start -= 1;
    }
    let prefix = slice_utf16(src, start as usize, pos as usize);
    if CURRENCY_PREFIXES.contains(&prefix.as_str()) {
        return true;
    }
    if is_digit_code_point(src, pos + 1) {
        return true;
    }
    let prev_is_letter_or_digit = unit_at(src, start - 1)
        .and_then(|u| char::from_u32(u as u32))
        .map(|c| is_letter(c) || is_decimal_digit(c))
        .unwrap_or(false);
    let next_is_letter = char_at_code_point(src, pos + 1).map(is_letter).unwrap_or(false);
    pos - start <= 2 && !prev_is_letter_or_digit && !next_is_letter
}

fn is_composite_currency(src: &[u16], j: isize) -> bool {
    if !is_ascii_upper(unit_at(src, j - 1)) {
        return false;
    }
    let mut start = j - 1;
    while start > 0 && is_ascii_upper(unit_at(src, start - 1)) {
        start -= 1;
    }
    let prefix = slice_utf16(src, start as usize, j as usize);
    if CURRENCY_PREFIXES.contains(&prefix.as_str()) {
        return true;
    }
    let prev_is_letter_or_digit = unit_at(src, start - 1)
        .and_then(|u| char::from_u32(u as u32))
        .map(|c| is_letter(c) || is_decimal_digit(c))
        .unwrap_or(false);
    j - start <= 2 && !prev_is_letter_or_digit
}

fn is_range_connector(ch: u16) -> bool {
    matches!(
        ch,
        u if u == b'-' as u16 || u == 0x2013 || u == 0x2014 || u == b',' as u16 || u == 0xFF0C
            || u == 0x3001 || u == b';' as u16 || u == 0xFF1B || u == b':' as u16
            || u == 0xFF1A || u == b'~' as u16 || u == 0xFF5E || u == b'(' as u16
            || u == 0xFF08 || u == b'[' as u16 || u == 0x3010 || u == b'/' as u16
            || u == 0xFF0F
    )
}

fn is_signed_amount_closer(src: &[u16], j: isize) -> bool {
    let ch = unit_at(src, j + 1);
    if !matches!(ch, Some(u) if u == b'-' as u16 || u == b'+' as u16 || u == b'.' as u16) {
        return false;
    }
    if !is_digit_code_point(src, j + 2) {
        return false;
    }
    match unit_at(src, j - 1) {
        Some(prev) => is_range_connector(prev),
        None => false,
    }
}

fn is_conn_char(ch: char) -> bool {
    matches!(
        ch,
        '、' | ',' | '，' | ';' | '；' | ':' | '：' | '~' | '～' | '-' | '–' | '—' | '至' | '到'
            | '/' | '／' | '（' | '）' | '(' | ')' | '=' | '*' | '×' | '＝' | '和' | '跟' | '与'
            | '及' | '或'
    ) || is_whitespace_char(ch)
}

fn chars_start_with(chars: &[char], index: usize, word: &str) -> bool {
    let mut i = index;
    for w in word.chars() {
        if i >= chars.len() || chars[i] != w {
            return false;
        }
        i += 1;
    }
    true
}

fn consume_conn(chars: &[char], mut index: usize) -> usize {
    let start = index;
    while index < chars.len() {
        let ch = chars[index];
        if is_conn_char(ch) {
            index += 1;
        } else if chars_start_with(chars, index, "and") {
            index += 3;
        } else if chars_start_with(chars, index, "or") {
            index += 2;
        } else {
            break;
        }
    }
    if index > start { index } else { start }
}

fn strip_leading_conn(chars: &[char]) -> Vec<char> {
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if is_conn_char(ch) {
            index += 1;
        } else if chars_start_with(chars, index, "and") {
            index += 3;
        } else if chars_start_with(chars, index, "or") {
            index += 2;
        } else {
            break;
        }
    }
    chars[index..].to_vec()
}

fn strip_letters_conn(chars: &[char]) -> Vec<char> {
    let mut letter_end = 0usize;
    while letter_end < chars.len() && is_letter(chars[letter_end]) {
        letter_end += 1;
    }
    if letter_end == 0 {
        return chars.to_vec();
    }
    for split in (1..=letter_end).rev() {
        let end = consume_conn(chars, split);
        if end > split {
            return chars[end..].to_vec();
        }
    }
    chars.to_vec()
}

fn strip_letters_before_digit(chars: &[char]) -> Vec<char> {
    if chars.is_empty() || !is_letter(chars[0]) {
        return chars.to_vec();
    }
    let mut index = 1usize;
    while index < chars.len() && (is_letter(chars[index]) || chars[index] == ' ') {
        index += 1;
    }
    if index < chars.len() && is_decimal_digit(chars[index]) {
        chars[index..].to_vec()
    } else {
        chars.to_vec()
    }
}

fn is_trailing_currency_span(content: &str) -> bool {
    let mut rest: Vec<char> = content.chars().collect();
    rest = strip_leading_conn(&rest);
    loop {
        let next1 = strip_letters_conn(&rest);
        let next2 = strip_letters_before_digit(&next1);
        if next2 == rest {
            break;
        }
        rest = next2;
    }
    if !rest.iter().any(|c| is_decimal_digit(*c)) {
        return false;
    }
    const AMOUNT_START: u8 = 1;
    const AMOUNT_DIGITS: u8 = 2;
    const AFTER_SIGN: u8 = 4;
    const AMOUNT_UNIT: u8 = 8;
    const SEPARATOR: u8 = 16;
    let mut states = vec![0u8; rest.len() + 1];
    states[0] = AMOUNT_START;
    let mut i = 0usize;
    while i < rest.len() {
        let ch = rest[i];
        let next = i + 1;
        let state = states[i];
        let digit = is_decimal_digit(ch);
        let letter = is_letter(ch);
        if (state & (AMOUNT_START | AFTER_SIGN | SEPARATOR)) != 0 && digit {
            states[next] |= AMOUNT_DIGITS;
        }
        if (state & (AMOUNT_START | SEPARATOR)) != 0 && (ch == '-' || ch == '+') {
            states[next] |= AFTER_SIGN;
        }
        if (state & AMOUNT_DIGITS) != 0 && (digit || ",.'’".contains(ch)) {
            states[next] |= AMOUNT_DIGITS;
        }
        if (state & (AMOUNT_DIGITS | AMOUNT_UNIT)) != 0 && letter {
            states[next] |= AMOUNT_UNIT;
        }
        if (state & (AMOUNT_DIGITS | AMOUNT_UNIT | SEPARATOR)) != 0 {
            if is_conn_char(ch) {
                states[next] |= SEPARATOR;
            }
            for word in ["and", "or"] {
                if chars_start_with(&rest, i, word) {
                    states[i + word.len()] |= SEPARATOR;
                }
            }
        }
        i = next;
    }
    (states[rest.len()] & (AMOUNT_DIGITS | AMOUNT_UNIT)) != 0
}

#[derive(Clone, Debug)]
pub struct InlineMathMatcher {
    src: Vec<u16>,
    n: usize,
    flags: Vec<u8>,
    next_valid_closer: Vec<i32>,
    poison_prefix: Vec<i32>,
    backtick_prefix: Vec<i32>,
    paren_cache: Option<Vec<i32>>,
}

fn is_ascii_alnum_or_dollar(u: u16) -> bool {
    matches!(u, x if (b'A' as u16..=b'Z' as u16).contains(&x)
        || (b'a' as u16..=b'z' as u16).contains(&x)
        || (b'0' as u16..=b'9' as u16).contains(&x)
        || x == b'$' as u16)
}

fn is_url_continuation(u: u16) -> bool {
    if matches!(u, x if (b'A' as u16..=b'Z' as u16).contains(&x)
        || (b'a' as u16..=b'z' as u16).contains(&x)
        || (b'0' as u16..=b'9' as u16).contains(&x)
        || x == b'_' as u16) {
        return true;
    }
    let ch = char::from_u32(u as u32).unwrap_or('\0');
    matches!(ch, '/' | '?' | '#' | '@' | '~' | '.' | '+' | '&' | '=' | '%' | '-')
}

fn is_url_boundary(u: u16) -> bool {
    let Some(ch) = char::from_u32(u as u32) else { return false };
    matches!(
        ch,
        ' ' | '\t' | '\n' | '\r' | ')' | '。' | '，' | '、' | '；' | '：' | '！' | '？' | '"' | '<'
            | '>' | '`' | '「' | '」' | '『' | '』' | '【' | '】' | '〔' | '〕' | '（' | '）' | '*'
            | '—' | '–' | '“' | '”' | '‘' | '’'
    )
}

fn is_word_js(u: u16) -> bool {
    matches!(u, x if (b'A' as u16..=b'Z' as u16).contains(&x)
        || (b'a' as u16..=b'z' as u16).contains(&x)
        || (b'0' as u16..=b'9' as u16).contains(&x)
        || x == b'_' as u16)
}

fn is_email_local_char(u: u16) -> bool {
    is_word_js(u)
        || matches!(u, x if [b'.' as u16, b'!' as u16, b'#' as u16, b'$' as u16, b'%' as u16,
            b'&' as u16, b'\'' as u16, b'*' as u16, b'+' as u16, b'/' as u16, b'=' as u16,
            b'?' as u16, b'^' as u16, b'`' as u16, b'{' as u16, b'|' as u16, b'}' as u16,
            b'~' as u16, b'-' as u16].contains(&x))
}

fn starts_with_ascii(src: &[u16], index: usize, needle: &str) -> bool {
    let bytes = needle.as_bytes();
    if index + bytes.len() > src.len() {
        return false;
    }
    for (offset, expected) in bytes.iter().enumerate() {
        if src[index + offset] != *expected as u16 {
            return false;
        }
    }
    true
}

fn index_of_utf16(src: &[u16], needle: &str, from: usize) -> Option<usize> {
    let needle_units: Vec<u16> = needle.encode_utf16().collect();
    if needle_units.is_empty() || from + needle_units.len() > src.len() {
        return None;
    }
    (from..=src.len() - needle_units.len()).find(|&i| src[i..i + needle_units.len()] == needle_units[..])
}

fn is_host_like(host: &[u16]) -> bool {
    if host.is_empty() {
        return false;
    }
    let text = String::from_utf16_lossy(host);
    if text.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let segments: Vec<&str> = text.split('.').collect();
    let octets = segments.len() == 4
        && segments.iter().all(|s| (1..=3).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit()));
    if octets {
        return true;
    }
    if segments.len() < 2 {
        return false;
    }
    let last = segments[segments.len() - 1];
    if last.len() < 2 || !last.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    segments[..segments.len() - 1].iter().all(|s| {
        !s.is_empty()
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

fn is_relative_url_token(chars: &[char]) -> bool {
    if chars.is_empty() {
        return false;
    }
    let mut index = 0usize;
    if chars.get(0) == Some(&'.') {
        if chars.get(1) == Some(&'.') {
            index = 2;
        } else {
            index = 1;
        }
    }
    if chars.get(index) != Some(&'/') {
        return false;
    }
    index += 1;
    let is_seg_char = |c: char| is_letter(c) || is_decimal_digit(c) || c == '.' || c == '_' || c == '-';
    let start = index;
    while index < chars.len() && is_seg_char(chars[index]) {
        index += 1;
    }
    if index == start {
        return false;
    }
    while index < chars.len() {
        if chars[index] != '/' {
            return false;
        }
        index += 1;
        while index < chars.len() && is_seg_char(chars[index]) {
            index += 1;
        }
    }
    true
}

fn valid_angle_inner(inner: &str) -> bool {
    let chars: Vec<char> = inner.chars().collect();
    if chars.len() < 2 || chars[0] != '<' || *chars.last().unwrap() != '>' {
        return false;
    }
    let middle = &chars[1..chars.len() - 1];
    let mut i = 0usize;
    while i < middle.len() {
        let ch = middle[i];
        if ch == '\\' {
            if i + 1 >= middle.len() || (middle[i + 1] != '<' && middle[i + 1] != '>') {
                return false;
            }
            i += 2;
        } else if ch == '<' || ch == '>' {
            return false;
        } else {
            i += 1;
        }
    }
    true
}

fn valid_quoted_title(inner: &str) -> bool {
    let chars: Vec<char> = inner.chars().collect();
    let mut i = 0usize;
    while i < chars.len() && !is_whitespace_char(chars[i]) {
        i += 1;
    }
    if i == 0 || i >= chars.len() {
        return false;
    }
    while i < chars.len() && is_whitespace_char(chars[i]) {
        i += 1;
    }
    if i >= chars.len() {
        return false;
    }
    let open = chars[i];
    let close = match open {
        '"' => '"',
        '\'' => '\'',
        '(' => ')',
        _ => return false,
    };
    i += 1;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' {
            if i + 1 >= chars.len() {
                return false;
            }
            i += 2;
        } else if ch == close {
            return i + 1 == chars.len();
        } else if open == '(' && ch == '(' {
            return false;
        } else {
            i += 1;
        }
    }
    false
}

fn domain_label_len(chars: &[char], start: usize) -> Option<usize> {
    if start >= chars.len() || !chars[start].is_ascii_alphanumeric() {
        return None;
    }
    let mut end = start + 1;
    while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '-') {
        end += 1;
    }
    while end > start + 1 && chars[end - 1] == '-' {
        end -= 1;
    }
    Some(end - start)
}

fn formula_start_char(ch: char) -> bool {
    let cp = ch as u32;
    is_letter(ch)
        || is_decimal_digit(ch)
        || matches!(ch, '\\' | '|' | '{' | '(' | '[' | '+' | '.' | '^' | '_' | '<' | '>' | '=' | '-' | '¬' | '×' | '÷' | '′' | '″')
        || (0x00B0..=0x00B1).contains(&cp)
        || (0x2032..=0x2033).contains(&cp)
        || (0x2190..=0x21FF).contains(&cp)
        || (0x2200..=0x22FF).contains(&cp)
}

fn is_inner_prose_char(ch: char) -> bool {
    let cp = ch as u32;
    if is_whitespace_char(ch) {
        return false;
    }
    if (0x20..=0x7E).contains(&cp) {
        return false;
    }
    if (0x0370..=0x03FF).contains(&cp) {
        return false;
    }
    if (0x1D400..=0x1D7FF).contains(&cp) || is_decimal_digit(ch) {
        return false;
    }
    if ch == '¬' || (0x00B0..=0x00B1).contains(&cp) || ch == '×' || ch == '÷' || ch == '′' || ch == '″' {
        return false;
    }
    if (0x2190..=0x21FF).contains(&cp) || (0x2200..=0x22FF).contains(&cp) {
        return false;
    }
    true
}

fn has_inner_prose(text: &str) -> bool {
    text.chars().any(is_inner_prose_char)
}

fn prose_end_re(text: &str) -> bool {
    match text.chars().last() {
        Some(ch) => !(is_letter(ch) || is_decimal_digit(ch) || is_whitespace_char(ch)),
        None => false,
    }
}

fn ascii_prose_re(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i + 1 < chars.len() {
        let boundary = i == 0 || is_whitespace_char(chars[i - 1]);
        if boundary && chars[i].is_ascii_lowercase() && chars[i + 1].is_ascii_lowercase() {
            return true;
        }
        i += 1;
    }
    false
}

fn is_formula_content_trailing_punct(text: &str) -> bool {
    matches!(text.chars().last(), Some(',' | ';' | ':' | '!' | '?'))
}

fn is_all_ascii_lower_pairs(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    chars.len() >= 2 && chars.iter().all(|c| c.is_ascii_lowercase())
}

fn matches_braced_command(content: &str) -> bool {
    let chars: Vec<char> = content.chars().collect();
    if chars.len() < 2 || chars[0] != '{' {
        return false;
    }
    if !(chars[1].is_ascii_uppercase() || chars[1] == '_') {
        return false;
    }
    let mut i = 2usize;
    while i < chars.len() && (chars[i].is_ascii_uppercase() || chars[i].is_ascii_digit() || chars[i] == '_') {
        i += 1;
    }
    if i < chars.len() {
        if chars[i] == '}' {
            return i + 1 == chars.len();
        }
        if chars[i] == ':' || chars[i] == '-' {
            return true;
        }
    }
    false
}

fn matches_braced_env(content: &str) -> bool {
    let chars: Vec<char> = content.chars().collect();
    if chars.len() < 3 || chars[0] != '{' || *chars.last().unwrap() != '}' {
        return false;
    }
    if !(chars[1].is_ascii_alphabetic() || chars[1] == '_') {
        return false;
    }
    let mut i = 2usize;
    while i < chars.len() - 1 && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
        i += 1;
    }
    if i == chars.len() - 1 {
        return true;
    }
    if chars[i] != ':' && chars[i] != '-' {
        return false;
    }
    i += 1;
    while i < chars.len() - 1 {
        if chars[i] == '{' || chars[i] == '}' {
            return false;
        }
        i += 1;
    }
    true
}

impl InlineMathMatcher {
    pub fn new(src: &str) -> Self {
        let units = units(src);
        let n = units.len();
        let mut flags = vec![0u8; n];
        let mut next_valid_closer = vec![NO_CLOSER; n + 1];
        let mut poison_prefix = vec![0i32; n + 1];
        let mut backtick_prefix = vec![0i32; n + 1];

        let mut code_span_ranges: Vec<(usize, usize)> = Vec::new();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        {
            let mut j = 0usize;
            while j < n {
                if units[j] == b'`' as u16 {
                    if is_escaped_at(&units, j) {
                        j += 1;
                        continue;
                    }
                    let mut end = j + 1;
                    while end < n && units[end] == b'`' as u16 {
                        end += 1;
                    }
                    runs.push((j, end));
                    j = end;
                } else {
                    j += 1;
                }
            }
            let mut run_queues: Vec<(usize, Vec<usize>)> = Vec::new();
            for (i, (start, end)) in runs.iter().enumerate() {
                let len = end - start;
                if let Some((_, queue)) = run_queues.iter_mut().find(|(l, _)| *l == len) {
                    queue.push(i);
                } else {
                    run_queues.push((len, vec![i]));
                }
            }
            let mut pointers: Vec<(usize, usize)> = Vec::new();
            let mut k = 0usize;
            while k < runs.len() {
                let (start, end) = runs[k];
                let len = end - start;
                let queue = run_queues.iter().find(|(l, _)| *l == len).map(|(_, q)| q.clone()).unwrap_or_default();
                let mut ptr = pointers.iter().find(|(l, _)| *l == len).map(|(_, p)| *p).unwrap_or(0);
                while ptr < queue.len() && queue[ptr] <= k {
                    ptr += 1;
                }
                if let Some(entry) = pointers.iter_mut().find(|(l, _)| *l == len) {
                    entry.1 = ptr;
                } else {
                    pointers.push((len, ptr));
                }
                if ptr < queue.len() {
                    let close = queue[ptr];
                    code_span_ranges.push((start, runs[close].1));
                    k = close + 1;
                } else {
                    k += 1;
                }
            }
        }
        let mut code_cursor = 0usize;
        let mut in_code_span = |p: usize| -> bool {
            while code_cursor < code_span_ranges.len() && p >= code_span_ranges[code_cursor].1 {
                code_cursor += 1;
            }
            code_span_ranges.get(code_cursor).map(|(s, _)| p >= *s).unwrap_or(false)
        };

        let mut url_starts: Vec<usize> = Vec::new();
        for i in 0..n {
            let boundary = i == 0 || !is_word_js(units[i - 1]);
            if !boundary {
                continue;
            }
            if starts_with_ascii_ci(&units, i, "https://")
                || starts_with_ascii_ci(&units, i, "ftp://")
                || starts_with_ascii_ci(&units, i, "mailto:")
                || starts_with_ascii_ci(&units, i, "www.")
            {
                url_starts.push(i);
            }
        }
        {
            let mut i = 0usize;
            while i < n {
                if is_word_js(units[i]) || units[i] == b'.' as u16 || units[i] == b'-' as u16 {
                    let start = i;
                    while i < n && (is_word_js(units[i]) || units[i] == b'.' as u16 || units[i] == b'-' as u16) {
                        i += 1;
                    }
                    let end = i;
                    let next = unit_at(&units, end as isize);
                    let ok = match next {
                        None => false,
                        Some(u) if u == b'/' as u16 || u == b'?' as u16 => true,
                        Some(u) if u == b':' as u16 => is_digit(unit_at(&units, end as isize + 1)),
                        _ => false,
                    };
                    if !ok {
                        continue;
                    }
                    let mut host_start = start;
                    while host_start < end && units[host_start] == b'.' as u16 {
                        host_start += 1;
                    }
                    let host = &units[host_start..end];
                    if is_host_like(host) {
                        url_starts.push(end - host.len());
                    }
                } else {
                    i += 1;
                }
            }
        }
        {
            let seg_char = |u: u16| -> bool {
                if matches!(u, x if x == b'.' as u16 || x == b'_' as u16 || x == b'~' as u16 || x == b'/' as u16 || x == b'-' as u16) {
                    return true;
                }
                char::from_u32(u as u32).map(|c| is_letter(c) || is_decimal_digit(c)).unwrap_or(false)
            };
            let mut i = 0usize;
            while i < n {
                if seg_char(units[i]) {
                    let start = i;
                    while i < n && seg_char(units[i]) {
                        i += 1;
                    }
                    let end = i;
                    if unit_at(&units, end as isize) == Some(b'?' as u16) {
                        let chars: Vec<char> = slice_utf16(&units, start, end).chars().collect();
                        if is_relative_url_token(&chars) {
                            url_starts.push(start);
                        }
                    }
                } else {
                    i += 1;
                }
            }
        }
        url_starts.sort();
        let mut url_ranges: Vec<(usize, usize)> = Vec::new();
        let mut last_url_end: isize = -1;
        for start in url_starts {
            if (start as isize) < last_url_end {
                continue;
            }
            let mut j = start;
            let mut depth = 0i32;
            let mut bracket_depth = 0i32;
            let mut brace_depth = 0i32;
            while j < n {
                let c = units[j];
                if c == b'(' as u16 {
                    depth += 1;
                } else if c == b')' as u16 {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                } else if c == b'[' as u16 {
                    bracket_depth += 1;
                } else if c == b']' as u16 {
                    if bracket_depth == 0 {
                        break;
                    }
                    bracket_depth -= 1;
                } else if c == b'{' as u16 {
                    brace_depth += 1;
                } else if c == b'}' as u16 {
                    if brace_depth == 0 {
                        break;
                    }
                    brace_depth -= 1;
                } else if is_url_boundary(c) {
                    break;
                } else if (c == b',' as u16 || c == b';' as u16 || c == b'!' as u16 || c == b'?' as u16)
                    && !unit_at(&units, j as isize + 1).map(is_ascii_alnum_or_dollar).unwrap_or(false)
                {
                    break;
                } else if c == b':' as u16
                    && bracket_depth == 0
                    && j as isize > start as isize + 7
                    && !unit_at(&units, j as isize + 1).map(is_url_continuation).unwrap_or(false)
                {
                    break;
                }
                j += 1;
            }
            url_ranges.push((start, j));
            last_url_end = j as isize;
        }

        let mut html_ranges: Vec<(usize, usize)> = Vec::new();
        {
            let mut i = 0usize;
            while i < n {
                if units[i] != b'<' as u16 {
                    i += 1;
                    continue;
                }
                let next = unit_at(&units, i as isize + 1);
                let starts_ok = match next {
                    Some(u) => {
                        let c = char::from_u32(u as u32).unwrap_or('\0');
                        c.is_ascii_alphabetic() || c == '/'
                    }
                    None => false,
                };
                if !starts_ok {
                    i += 1;
                    continue;
                }
                let mut j = i + 1;
                let closing = units[j] == b'/' as u16;
                if closing {
                    j += 1;
                }
                if j >= n {
                    i += 1;
                    continue;
                }
                let first = char::from_u32(units[j] as u32).unwrap_or('\0');
                if !first.is_ascii_alphabetic() {
                    i += 1;
                    continue;
                }
                j += 1;
                while j < n {
                    let c = char::from_u32(units[j] as u32).unwrap_or('\0');
                    if c.is_ascii_alphanumeric() || c == '-' {
                        j += 1;
                    } else {
                        break;
                    }
                }
                let after = unit_at(&units, j as isize);
                let after_ok = match after {
                    Some(u) => is_whitespace(Some(u)) || u == b'/' as u16 || u == b'>' as u16,
                    None => false,
                };
                if !after_ok {
                    i += 1;
                    continue;
                }
                let mut k = j;
                let mut fail: i32 = NO_CLOSER;
                let mut close_end: i32 = NO_CLOSER;
                while k < n {
                    let c = units[k];
                    if c == b'>' as u16 {
                        close_end = k as i32;
                        break;
                    }
                    if !closing && c == b'/' as u16 && unit_at(&units, k as isize + 1) == Some(b'>' as u16) {
                        close_end = k as i32 + 1;
                        break;
                    }
                    if !is_whitespace(Some(c)) {
                        fail = k as i32;
                        break;
                    }
                    while k < n && is_whitespace(Some(units[k])) {
                        k += 1;
                    }
                    let d = match unit_at(&units, k as isize) {
                        Some(u) => u,
                        None => break,
                    };
                    if d == b'>' as u16 {
                        close_end = k as i32;
                        break;
                    }
                    if closing {
                        fail = k as i32;
                        break;
                    }
                    if d == b'/' as u16 && unit_at(&units, k as isize + 1) == Some(b'>' as u16) {
                        close_end = k as i32 + 1;
                        break;
                    }
                    let attr_ok = match char::from_u32(d as u32) {
                        Some(ch) => ch.is_ascii_alphabetic() || ch == '_' || ch == ':',
                        None => false,
                    };
                    if !attr_ok {
                        fail = k as i32;
                        break;
                    }
                    k += 1;
                    while k < n {
                        let Some(ch) = char::from_u32(units[k] as u32) else { break };
                        if is_word_js(units[k]) || ch == ':' || ch == '.' || ch == '-' {
                            k += 1;
                        } else {
                            break;
                        }
                    }
                    let mut m = k;
                    while m < n && is_whitespace(Some(units[m])) {
                        m += 1;
                    }
                    if unit_at(&units, m as isize) == Some(b'=' as u16) {
                        m += 1;
                        while m < n && is_whitespace(Some(units[m])) {
                            m += 1;
                        }
                        let q = unit_at(&units, m as isize);
                        if q == Some(b'"' as u16) || q == Some(b'\'' as u16) {
                            let quote = q.unwrap();
                            let mut end_quote: Option<usize> = None;
                            let mut t = m + 1;
                            while t < n {
                                if units[t] == quote {
                                    end_quote = Some(t);
                                    break;
                                }
                                t += 1;
                            }
                            match end_quote {
                                Some(end) => k = end + 1,
                                None => {
                                    fail = m as i32;
                                    break;
                                }
                            }
                        } else {
                            let mut t = m;
                            while t < n {
                                let ch = char::from_u32(units[t] as u32).unwrap_or('\0');
                                if is_whitespace_char(ch) || matches!(ch, '"' | '\'' | '=' | '<' | '>' | '`') {
                                    break;
                                }
                                t += 1;
                            }
                            if t == m {
                                fail = m as i32;
                                break;
                            }
                            k = t;
                        }
                    }
                }
                if close_end != NO_CLOSER {
                    html_ranges.push((i, close_end as usize + 1));
                    i = close_end as usize + 1;
                } else if fail != NO_CLOSER {
                    let next_lt = index_of_utf16(&units, "<", i + 1);
                    let target = match next_lt {
                        Some(lt) if lt < fail as usize => lt,
                        _ => fail as usize,
                    };
                    i = target;
                } else {
                    break;
                }
            }
        }
        let mut comment_live = true;
        let mut pi_live = true;
        let mut cdata_live = true;
        let mut decl_live = true;
        {
            let mut i = 0usize;
            while i < n {
                if units[i] != b'<' as u16 {
                    i += 1;
                    continue;
                }
                let c1 = unit_at(&units, i as isize + 1);
                let mut matched = false;
                if c1 == Some(b'?' as u16) && pi_live {
                    if let Some(end) = index_of_utf16(&units, "?>", i + 2) {
                        html_ranges.push((i, end + 2));
                        i = end + 1;
                        matched = true;
                    } else {
                        pi_live = false;
                    }
                } else if c1 == Some(b'!' as u16) {
                    if unit_at(&units, i as isize + 2) == Some(b'-' as u16)
                        && unit_at(&units, i as isize + 3) == Some(b'-' as u16)
                    {
                        if comment_live {
                            if let Some(end) = index_of_utf16(&units, "-->", i + 4) {
                                html_ranges.push((i, end + 3));
                                i = end + 2;
                                matched = true;
                            } else {
                                comment_live = false;
                            }
                        }
                    } else if starts_with_ascii(&units, i + 2, "[CDATA[") {
                        if cdata_live {
                            if let Some(end) = index_of_utf16(&units, "]]>", i + 9) {
                                html_ranges.push((i, end + 3));
                                i = end + 2;
                                matched = true;
                            } else {
                                cdata_live = false;
                            }
                        }
                    } else if decl_live
                        && unit_at(&units, i as isize + 2)
                            .and_then(|u| char::from_u32(u as u32))
                            .map(|c| c.is_ascii_uppercase())
                            .unwrap_or(false)
                    {
                        if let Some(end) = index_of_utf16(&units, ">", i + 3) {
                            html_ranges.push((i, end + 1));
                            i = end;
                            matched = true;
                        } else {
                            decl_live = false;
                        }
                    }
                }
                if matched {
                    i += 1;
                    continue;
                }
                if let Some(u) = c1 {
                    if char::from_u32(u as u32).map(|c| c.is_ascii_alphabetic()).unwrap_or(false) {
                        let scheme_end = {
                            let start = i + 1;
                            if start >= n || !char::from_u32(units[start] as u32).map(|c| c.is_ascii_alphabetic()).unwrap_or(false) {
                                None
                            } else {
                                let mut t = start + 1;
                                while t < n && t - (start + 1) < 32 {
                                    let ok = char::from_u32(units[t] as u32)
                                        .map(|c| c.is_ascii_alphanumeric() || c == '+' || c == '.' || c == '-')
                                        .unwrap_or(false);
                                    if !ok {
                                        break;
                                    }
                                    t += 1;
                                }
                                let mut found = None;
                                for end in (start + 1..=t).rev() {
                                    let count = end - (start + 1);
                                    if count >= 1 && count <= 31 && unit_at(&units, end as isize) == Some(b':' as u16) {
                                        found = Some(end + 1);
                                        break;
                                    }
                                }
                                found
                            }
                        };
                        if let Some(match_end) = scheme_end {
                            let mut k = match_end;
                            while k < n && units[k] != b'>' as u16 && units[k] != b'<' as u16 && !is_whitespace(Some(units[k])) {
                                k += 1;
                            }
                            if unit_at(&units, k as isize) == Some(b'>' as u16) {
                                html_ranges.push((i, k + 1));
                                i = k + 1;
                                continue;
                            }
                        }
                    }
                }
                let c1_ok = c1.map(is_email_local_char).unwrap_or(false);
                if !c1_ok {
                    i += 1;
                    continue;
                }
                let mut k = i + 1;
                while k < n && is_email_local_char(units[k]) {
                    k += 1;
                }
                if unit_at(&units, k as isize) != Some(b'@' as u16) {
                    i += 1;
                    continue;
                }
                k += 1;
                let rest_chars: Vec<char> = units[k..].iter().filter_map(|u| char::from_u32(*u as u32)).collect();
                let Some(label_len) = domain_label_len(&rest_chars, 0) else {
                    i += 1;
                    continue;
                };
                k += label_len;
                while unit_at(&units, k as isize) == Some(b'.' as u16) {
                    let after_dot: Vec<char> = units.get(k + 1..).unwrap_or(&[]).iter().filter_map(|u| char::from_u32(*u as u32)).collect();
                    match domain_label_len(&after_dot, 0) {
                        Some(len) => k += 1 + len,
                        None => break,
                    }
                }
                if unit_at(&units, k as isize) != Some(b'>' as u16) {
                    i += 1;
                    continue;
                }
                html_ranges.push((i, k + 1));
                i = k + 1;
            }
        }
        html_ranges.sort_by_key(|r| r.0);
        let mut merged_html: Vec<(usize, usize)> = Vec::new();
        for (start, end) in html_ranges {
            if let Some(last) = merged_html.last_mut() {
                if start <= last.1 {
                    last.1 = last.1.max(end);
                    continue;
                }
            }
            merged_html.push((start, end));
        }
        url_ranges.extend(merged_html.iter().copied());
        let mut html_cursor = 0usize;
        let mut in_raw_html = |p: usize| -> bool {
            while html_cursor < merged_html.len() && p >= merged_html[html_cursor].1 {
                html_cursor += 1;
            }
            merged_html.get(html_cursor).map(|(s, _)| p >= *s).unwrap_or(false)
        };

        let mut paren_stack: Vec<i32> = Vec::new();
        let mut title_quote: Option<u16> = None;
        let mut open_brackets = 0i32;
        let mut angle_target = false;
        {
            let mut j = 0usize;
            while j < n {
                let c = units[j];
                if c == b'\\' as u16 {
                    j += 2;
                    continue;
                }
                if angle_target {
                    if c == b'>' as u16 {
                        angle_target = false;
                    }
                } else if in_code_span(j) || in_raw_html(j) {
                } else if let Some(tq) = title_quote {
                    if c == tq {
                        title_quote = None;
                    }
                } else if !paren_stack.is_empty()
                    && (c == b'"' as u16 || c == b'\'' as u16)
                    && j > 0
                    && is_whitespace(Some(units[j - 1]))
                {
                    title_quote = Some(c);
                } else if c == b'[' as u16 {
                    open_brackets += 1;
                } else if c == b']' as u16 {
                    if open_brackets > 0 && unit_at(&units, j as isize + 1) == Some(b'(' as u16) {
                        paren_stack.push(j as i32);
                        angle_target = unit_at(&units, j as isize + 2) == Some(b'<' as u16);
                        j += 1;
                    }
                    open_brackets = (open_brackets - 1).max(0);
                } else if c == b'(' as u16 && !paren_stack.is_empty() {
                    paren_stack.push(-1);
                } else if c == b')' as u16 && !paren_stack.is_empty() {
                    if let Some(mark) = paren_stack.pop() {
                        if mark >= 0 {
                            let inner = slice_utf16(&units, mark as usize + 2, j);
                            let has_ws = inner.chars().any(is_whitespace_char);
                            let valid = !has_ws
                                || (inner.starts_with('<') && valid_angle_inner(&inner))
                                || valid_quoted_title(&inner);
                            if valid {
                                url_ranges.push((mark as usize, j + 1));
                            }
                        }
                    }
                }
                j += 1;
            }
        }
        url_ranges.sort_by_key(|r| r.0);
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (start, end) in url_ranges {
            if let Some(last) = merged.last_mut() {
                if start <= last.1 {
                    last.1 = last.1.max(end);
                    continue;
                }
            }
            merged.push((start, end));
        }
        let in_bare_url = |p: usize| -> bool {
            let mut lo = 0usize;
            let mut hi: isize = merged.len() as isize - 1;
            while lo as isize <= hi {
                let mid = ((lo as isize + hi) >> 1) as usize;
                let (start, end) = merged[mid];
                if p < start {
                    hi = mid as isize - 1;
                } else if p >= end {
                    lo = mid + 1;
                } else {
                    return true;
                }
            }
            false
        };

        let mut template_shield = vec![0u8; n];
        {
            let mut seg_start: isize = -1;
            let mut bare_dollar = false;
            let mut saw_placeholder = false;
            let mut brace_depth = 0i32;
            let mut j = 0usize;
            while j <= n {
                let at_backtick = j < n && units[j] == b'`' as u16;
                if j == n || at_backtick {
                    if at_backtick && seg_start != -1 && saw_placeholder && !bare_dollar && brace_depth == 0 {
                        for k in (seg_start as usize + 1)..j {
                            template_shield[k] = 1;
                        }
                    }
                    seg_start = j as isize;
                    bare_dollar = false;
                    saw_placeholder = false;
                    brace_depth = 0;
                    j += 1;
                    continue;
                }
                if seg_start == -1 {
                    j += 1;
                    continue;
                }
                let c = units[j];
                if c == b'$' as u16 {
                    if is_escaped_at(&units, j) {
                    } else if unit_at(&units, j as isize + 1) == Some(b'{' as u16) {
                        saw_placeholder = true;
                        brace_depth += 1;
                        j += 2;
                        continue;
                    } else if brace_depth == 0 {
                        bare_dollar = true;
                    }
                } else if brace_depth > 0 {
                    if c == b'{' as u16 {
                        brace_depth += 1;
                    } else if c == b'}' as u16 {
                        brace_depth -= 1;
                    }
                }
                j += 1;
            }
        }
        for j in 0..n {
            backtick_prefix[j + 1] = backtick_prefix[j]
                + if units[j] == b'`' as u16 && !is_escaped_at(&units, j) { 1 } else { 0 };
            if units[j] == b'$' as u16 {
                if is_escaped_at(&units, j) || in_bare_url(j) || template_shield[j] == 1 {
                    flags[j] = FLAG_INVISIBLE;
                } else if is_whitespace_at(&units, j as isize - 1)
                    || is_digit_code_point(&units, j as isize + 1)
                    || is_signed_amount_closer(&units, j as isize)
                {
                    flags[j] = FLAG_POISON;
                } else {
                    flags[j] = FLAG_VALID_CLOSER;
                }
            }
            poison_prefix[j + 1] = poison_prefix[j] + if flags[j] == FLAG_POISON { 1 } else { 0 };
        }
        let mut next = NO_CLOSER;
        for j in (0..n).rev() {
            if flags[j] == FLAG_VALID_CLOSER {
                next = j as i32;
            }
            next_valid_closer[j] = next;
        }

        Self {
            src: units,
            n,
            flags,
            next_valid_closer,
            poison_prefix,
            backtick_prefix,
            paren_cache: None,
        }
    }

    fn is_confirmed_opener(&self, dollar: usize, content: &str) -> bool {
        let ch = match char_at_code_point(&self.src, dollar as isize + 1) {
            Some(ch) => ch,
            None => return false,
        };
        if !formula_start_char(ch) {
            return false;
        }
        let inner = self.next_valid_closer.get(dollar + 1).copied().unwrap_or(NO_CLOSER);
        if inner != NO_CLOSER {
            let inner_index = inner as usize;
            let inner_span = slice_utf16(&self.src, dollar + 1, inner_index);
            let first_cp = inner_span.chars().next().map(|c| c as u32).unwrap_or(0);
            let single_char = inner_span.encode_utf16().count() == if first_cp > 0xFFFF { 2 } else { 1 };
            let prose = !single_char && has_inner_prose(&inner_span);
            if prose || is_formula_content_trailing_punct(&inner_span) || is_all_ascii_lower_pairs(&inner_span) {
                return false;
            }
            return (self.poison_prefix[inner_index] - self.poison_prefix[dollar + 1] == 0)
                && (self.backtick_prefix[inner_index] - self.backtick_prefix[dollar + 1] == 0);
        }
        prose_end_re(content) || has_inner_prose(content) || ascii_prose_re(content)
    }

    fn match_paren(&mut self, pos: usize) -> Option<InlineMathMatch> {
        if unit_at(&self.src, pos as isize + 1) != Some(b'(' as u16) || is_escaped_at(&self.src, pos) {
            return None;
        }
        if self.paren_cache.is_none() {
            let n = self.n;
            let mut cache = vec![NO_CLOSER; n + 1];
            let mut closer_at: i32 = NO_CLOSER;
            if n >= 2 {
                for j in (0..=n - 2).rev() {
                    if self.src[j] == b'\\' as u16
                        && self.src[j + 1] == b')' as u16
                        && !is_escaped_at(&self.src, j)
                    {
                        closer_at = j as i32;
                    }
                    cache[j] = closer_at;
                }
            }
            self.paren_cache = Some(cache);
        }
        let closer = self.paren_cache.as_ref().and_then(|c| c.get(pos + 2)).copied().unwrap_or(NO_CLOSER);
        if closer == NO_CLOSER {
            return None;
        }
        let closer_index = closer as usize;
        if self.backtick_prefix[closer_index] - self.backtick_prefix[pos + 2] > 0 {
            return None;
        }
        let content = slice_utf16(&self.src, pos + 2, closer_index)
            .trim_matches(is_whitespace_char)
            .to_string();
        if content.is_empty() {
            return None;
        }
        Some(InlineMathMatch { content, end: closer_index + 2 })
    }

    pub fn call(&mut self, pos: usize, prev_match_end: isize) -> Option<InlineMathMatch> {
        if pos >= self.n {
            return None;
        }
        let c = self.src[pos];
        if c == b'\\' as u16 {
            return self.match_paren(pos);
        }
        if c != b'$' as u16 {
            return None;
        }
        if self.flags[pos] == FLAG_INVISIBLE {
            return None;
        }
        if unit_at(&self.src, pos as isize + 1) == Some(b'$' as u16) {
            return None;
        }
        if unit_at(&self.src, pos as isize - 1) == Some(b'$' as u16) && prev_match_end != pos as isize {
            return None;
        }
        if has_currency_prefix(&self.src, pos as isize) {
            return None;
        }
        if pos + 1 >= self.n || is_whitespace_at(&self.src, pos as isize + 1) {
            return None;
        }
        let closer = self.next_valid_closer.get(pos + 1).copied().unwrap_or(NO_CLOSER);
        if closer == NO_CLOSER {
            return None;
        }
        let closer_index = closer as usize;
        if self.poison_prefix[closer_index] - self.poison_prefix[pos + 1] > 0 {
            return None;
        }
        if self.backtick_prefix[closer_index] - self.backtick_prefix[pos + 1] > 0 {
            return None;
        }
        let content = slice_utf16(&self.src, pos + 1, closer_index);
        if matches_braced_command(&content) {
            return None;
        }
        if unit_at(&self.src, closer as isize + 1) == Some(b'{' as u16) && matches_braced_env(&content) {
            return None;
        }
        if char_before(&self.src, pos as isize).map(is_decimal_digit).unwrap_or(false) && is_trailing_currency_span(&content) {
            return None;
        }
        if is_currency_shaped(&self.src, pos as isize) {
            if self.is_confirmed_opener(closer_index, &content) || is_composite_currency(&self.src, closer as isize) {
                return None;
            }
            let content_chars: Vec<char> = content.chars().collect();
            let last_is_digit = content_chars.last().map(|c| is_decimal_digit(*c)).unwrap_or(false);
            let has_operator = content_chars.iter().any(|c| {
                let cp = *c as u32;
                matches!(c, '+' | '-' | '*' | '/' | '^' | '=' | '_' | '<' | '>' | '|' | '\\' | '¬' | '×' | '÷' | '′' | '″')
                    || (0x00B0..=0x00B1).contains(&cp)
                    || (0x2032..=0x2033).contains(&cp)
                    || (0x2190..=0x21FF).contains(&cp)
                    || (0x2200..=0x22FF).contains(&cp)
            });
            if content_chars.iter().any(|c| is_whitespace_char(*c)) && last_is_digit && !has_operator {
                return None;
            }
            if unit_at(&self.src, closer as isize + 1) == Some(b'$' as u16)
                && !content_chars.iter().any(|c| is_letter(*c))
                && matches!(content_chars.last(), Some(c) if !is_letter(*c) && !is_decimal_digit(*c) && !is_whitespace_char(*c))
            {
                return None;
            }
        }
        Some(InlineMathMatch { content, end: closer_index + 1 })
    }
}

fn starts_with_ascii_ci(src: &[u16], index: usize, needle: &str) -> bool {
    let needle_units: Vec<u16> = needle.encode_utf16().collect();
    if index + needle_units.len() > src.len() {
        return false;
    }
    for (offset, expected) in needle_units.iter().enumerate() {
        let actual = src[index + offset];
        let lower = if (b'A' as u16..=b'Z' as u16).contains(&actual) { actual + 32 } else { actual };
        let exp_lower = if (b'A' as u16..=b'Z' as u16).contains(expected) { *expected + 32 } else { *expected };
        if lower != exp_lower {
            return false;
        }
    }
    true
}

pub fn create_inline_math_matcher(src: &str) -> InlineMathMatcher {
    InlineMathMatcher::new(src)
}

pub fn math_inline_rule(state: &mut InlineMathRuleState, silent: bool) -> bool {
    let src_units = units(&state.src);
    let opener = unit_at(&src_units, state.pos as isize);
    let opener_is_group = opener == Some(b'\\' as u16)
        && unit_at(&src_units, state.pos as isize + 1) == Some(b'(' as u16);
    if opener != Some(b'$' as u16) && !opener_is_group {
        return false;
    }
    if state.cache.is_none() || state.cache_src != state.src {
        state.cache = Some(InlineMathMatcher::new(&state.src));
        state.cache_src = state.src.clone();
        state.cache_last_end = -1;
    }
    let matched = state.cache.as_mut().unwrap().call(state.pos, state.cache_last_end);
    let Some(matched) = matched else { return false };
    if matched.end > state.pos_max {
        return false;
    }
    state.cache_last_end = matched.end as isize;
    if silent {
        state.pos = matched.end;
        return true;
    }
    let markup = if opener == Some(b'$' as u16) { "$".to_string() } else { "\\(\\)".to_string() };
    let raw = slice_utf16(&src_units, state.pos, matched.end);
    let index = state.push("math_inline", "math", 0);
    if let Some(token) = state.tokens.get_mut(index) {
        token.content = matched.content.clone();
        token.markup = markup.clone();
        token.raw = raw.clone();
        token.loading = false;
    }
    state.content = matched.content;
    state.markup = markup;
    state.raw = raw;
    state.loading = false;
    state.pos = matched.end;
    true
}

pub fn configure_markdown_it(md: &mut MarkdownItState) -> &mut MarkdownItState {
    configure_task_list_spacing(&md.id);
    md.typographer = false;
    if let Some(entry) = md.inline_rules.iter_mut().find(|(name, _)| name == "math") {
        entry.1 = "mathInlineRule".to_string();
    } else {
        md.inline_rules.push(("math".to_string(), "mathInlineRule".to_string()));
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str, pos: usize) -> Option<(String, usize)> {
        let mut m = create_inline_math_matcher(src);
        m.call(pos, -1).map(|x| (x.content, x.end))
    }

    #[core::prelude::v1::test]
    fn matches_inline_dollar_and_paren_math() {
        assert_eq!(run("$x + 1$", 0), Some(("x + 1".to_string(), 7)));
        assert_eq!(run("\\(a+b\\)", 0), Some(("a+b".to_string(), 7)));
        assert_eq!(run("$x$", 0), Some(("x".to_string(), 3)));
        assert_eq!(run("$5 and $10", 0), None);
        assert_eq!(run("$a `code` b$", 0), None);
        assert_eq!(run("$x", 0), None);
        assert_eq!(run("$ x$", 0), None);
        assert_eq!(run("price is $5", 9), None);
    }

    #[core::prelude::v1::test]
    fn shields_urls_html_and_escaped_dollars() {
        assert_eq!(run("see https://a.com/$x$", 16), None);
        assert_eq!(run("$a<b>$", 0), Some(("a<b>".to_string(), 6)));
        assert_eq!(run("\\$x$", 0), None);
        assert_eq!(run("$x\\$", 0), None);
        assert_eq!(run("$x$ and $y$", 0), Some(("x".to_string(), 3)));
        assert_eq!(run("${x} + ${y}", 0), None);
    }

    #[core::prelude::v1::test]
    fn rule_tokenizes_and_configures_parser() {
        let mut state = InlineMathRuleState {
            src: "a $x+1$ b".to_string(),
            pos: 2,
            pos_max: 9,
            ..InlineMathRuleState::default()
        };
        assert!(math_inline_rule(&mut state, false));
        assert_eq!(state.pos, 7);
        assert_eq!(state.tokens.len(), 1);
        assert_eq!(state.tokens[0].r#type, "math_inline");
        assert_eq!(state.tokens[0].content, "x+1");
        assert_eq!(state.tokens[0].markup, "$");
        assert_eq!(state.tokens[0].raw, "$x+1$");
        assert!(!state.tokens[0].loading);

        let mut md = MarkdownItState { id: "md-inline-math-test".to_string(), typographer: true, inline_rules: vec![] };
        configure_markdown_it(&mut md);
        assert!(!md.typographer);
        assert_eq!(md.inline_rules, vec![("math".to_string(), "mathInlineRule".to_string())]);
    }
}