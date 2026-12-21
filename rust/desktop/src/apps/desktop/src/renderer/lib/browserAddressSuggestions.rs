//! Port of `apps/desktop/src/renderer/lib/browserAddressSuggestions.ts` (388 lines).
//! Full port of history grouping, matching, URL collapsing and display clipping.
//! All string indices follow JavaScript UTF-16 code units.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use super::browserTextHighlight::{
    browserQueryTerms, findBrowserTextMatch, foldBrowserText,
    graphemeBrowserTextBoundary as charBoundary, BrowserTextRange,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserAddressSuggestions.ts";
pub const TS_LINES: usize = 388;

pub const TS_FUNCTIONS: &[&str] = &[
    "normalizeBrowserSuggestionUrl",
    "groupBrowserHistorySuggestions",
    "matchBrowserHistorySuggestions",
    "browserSuggestionVisibleChars",
    "collapseBrowserSuggestionUrl",
    "clipBrowserSuggestionDisplay",
    "browserSuggestionDisplayDifference",
    "distinguishBrowserSuggestionUrls",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserAddressSuggestionGroup", "interface"),
    ("BrowserSuggestionClip", "interface"),
    ("BrowserAddressSuggestion", "interface"),
    ("normalizeBrowserSuggestionUrl", "function"),
    ("groupBrowserHistorySuggestions", "function"),
    ("matchBrowserHistorySuggestions", "function"),
    ("browserSuggestionVisibleChars", "function"),
    ("collapseBrowserSuggestionUrl", "function"),
    ("clipBrowserSuggestionDisplay", "function"),
    ("browserSuggestionDisplayDifference", "function"),
    ("distinguishBrowserSuggestionUrls", "function"),
];

const SUGGESTION_CHAR_WIDTH: f64 = 7.0;
const SUGGESTION_ROW_CHROME: f64 = 56.0;
const DIFFERENCE_MIN_VISIBLE: usize = 12;
const DIFFERENCE_CONTEXT: usize = 20;
const DIFFERENCE_FALLBACK_CONTEXT: usize = 8;
const HEAD_SHARE: f64 = 0.4;
const MATCH_CONTEXT: usize = 24;
const MATCH_TIGHT_CONTEXT: usize = 8;
const URL_DELIMITERS: &str = "/?&=#!,;+@:";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserSearchEntry {
    pub url: String,
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserAddressSuggestionGroup {
    pub key: String,
    pub entry: Value,
    pub urls: Vec<String>,
    pub titles: Vec<(String, Vec<String>)>,
    pub searches: Vec<BrowserSearchEntry>,
}

impl BrowserAddressSuggestionGroup {
    fn titles_get(&self, url: &str) -> Option<&Vec<String>> {
        self.titles.iter().find(|(key, _)| key == url).map(|(_, value)| value)
    }
    fn titles_set(&mut self, url: &str, value: Vec<String>) {
        if let Some(entry) = self.titles.iter_mut().find(|(key, _)| key == url) {
            entry.1 = value;
        } else {
            self.titles.push((url.to_string(), value));
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserSuggestionClip {
    pub display: String,
    pub elisions: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserAddressSuggestion {
    pub entry: Value,
    pub url: String,
    pub title: Option<String>,
}

fn utf16_units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn to_string16(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

fn slice16(text: &str, start: usize, end: usize) -> String {
    let units = utf16_units(text);
    let end = end.min(units.len());
    let start = start.min(end);
    to_string16(&units[start..end])
}

fn len16(text: &str) -> usize {
    text.encode_utf16().count()
}

fn unit_at(text: &str, index: usize) -> Option<u16> {
    utf16_units(text).get(index).copied()
}

pub fn normalizeBrowserSuggestionUrl(raw: &str) -> String {
    let Ok(mut url) = url::Url::parse(raw) else {
        return raw.to_string();
    };
    url.set_fragment(None);
    let host = url.host_str().unwrap_or("").to_string();
    if host.is_empty() {
        return url.to_string();
    }
    let username = url.username().to_string();
    let password = url.password().unwrap_or("").to_string();
    let credentials = if username.is_empty() && password.is_empty() {
        String::new()
    } else if password.is_empty() {
        format!("{}@", username)
    } else {
        format!("{}:{}@", username, password)
    };
    let pathname = url.path();
    let path = pathname.strip_suffix('/').unwrap_or(pathname).to_string();
    let mut host_port = host;
    if let Some(port) = url.port() {
        host_port = format!("{}:{}", host_port, port);
    }
    let search = match url.query() {
        Some(query) if !query.is_empty() => format!("?{}", query),
        _ => String::new(),
    };
    format!("{}://{}{}{}{}", url.scheme(), credentials, host_port, path, search)
}

fn foldSearchText(text: &str) -> String {
    foldBrowserText(text)
        .trim()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn entry_str(entry: &Value, key: &str) -> String {
    entry.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn entry_set_string(entry: &mut Value, key: &str, value: &str) {
    if let Some(object) = entry.as_object_mut() {
        object.insert(key.to_string(), Value::String(value.to_string()));
    }
}

fn entry_has_favicon(entry: &Value) -> bool {
    entry
        .get("favicon")
        .and_then(Value::as_str)
        .map(|value| !value.is_empty())
        .unwrap_or(false)
}

pub fn groupBrowserHistorySuggestions(history: &[Value]) -> Vec<BrowserAddressSuggestionGroup> {
    let mut groups: Vec<BrowserAddressSuggestionGroup> = Vec::new();
    for entry in history {
        let url = entry_str(entry, "url");
        let title = entry_str(entry, "title");
        let key = normalizeBrowserSuggestionUrl(&url);
        let Some(group) = groups.iter_mut().find(|group| group.key_matches(&key)) else {
            let mut titles = Vec::new();
            if !title.is_empty() {
                titles.push((url.clone(), vec![title.clone()]));
            }
            groups.push(BrowserAddressSuggestionGroup {
                key: key.clone(),
                entry: entry.clone(),
                urls: vec![url],
                titles,
                searches: Vec::new(),
            });
            continue;
        };
        if !group.urls.contains(&url) {
            group.urls.push(url.clone());
        }
        if !title.is_empty() {
            let mut titles = group.titles_get(&url).cloned().unwrap_or_default();
            if !titles.contains(&title) {
                titles.push(title.clone());
            }
            group.titles_set(&url, titles);
        }
        if entry_str(&group.entry, "title").is_empty() && !title.is_empty() {
            entry_set_string(&mut group.entry, "title", &title);
        }
        if !entry_has_favicon(&group.entry) && entry_has_favicon(entry) {
            if let Some(favicon) = entry.get("favicon").and_then(Value::as_str) {
                entry_set_string(&mut group.entry, "favicon", favicon);
            }
        }
    }
    for group in &mut groups {
        let entry_url = entry_str(&group.entry, "url");
        let mut urls = vec![entry_url.clone()];
        for url in group.urls.drain(..) {
            if url != entry_url {
                urls.push(url);
            }
        }
        group.urls = urls.clone();
        let mut searches = Vec::new();
        for url in &urls {
            let titles = group.titles_get(url).cloned().unwrap_or_default();
            if titles.is_empty() {
                searches.push(BrowserSearchEntry {
                    url: url.clone(),
                    title: String::new(),
                    text: foldSearchText(url),
                });
            } else {
                for title in titles {
                    searches.push(BrowserSearchEntry {
                        url: url.clone(),
                        title: title.clone(),
                        text: format!("{}\n{}", foldSearchText(&title), foldSearchText(url)),
                    });
                }
            }
        }
        group.searches = searches;
    }
    groups
}

impl BrowserAddressSuggestionGroup {
    fn key_matches(&self, key: &str) -> bool {
        self.key == key
    }
}

fn suggestion_of(group: &BrowserAddressSuggestionGroup, index: usize) -> BrowserAddressSuggestion {
    let search = &group.searches[index];
    let entry_title = entry_str(&group.entry, "title");
    let title = if !search.title.is_empty() && search.title != entry_title {
        Some(search.title.clone())
    } else {
        None
    };
    BrowserAddressSuggestion {
        entry: group.entry.clone(),
        url: search.url.clone(),
        title,
    }
}

pub fn matchBrowserHistorySuggestions(
    groups: &[BrowserAddressSuggestionGroup],
    query: &str,
    limit: usize,
) -> Vec<BrowserAddressSuggestion> {
    let folded = foldSearchText(query);
    let phrase = slice16(&folded, 0, 1024);
    let terms = browserQueryTerms(&phrase);
    let mut phrase_matches: Vec<BrowserAddressSuggestion> = Vec::new();
    let mut term_matches: Vec<BrowserAddressSuggestion> = Vec::new();
    let mut phrase_matched: Vec<usize> = Vec::new();
    for (group_index, group) in groups.iter().enumerate() {
        if let Some(phrase_index) = group.searches.iter().position(|search| search.text.contains(&phrase)) {
            phrase_matches.push(suggestion_of(group, phrase_index));
            phrase_matched.push(group_index);
            if phrase_matches.len() == limit {
                break;
            }
        }
    }
    for (group_index, group) in groups.iter().enumerate() {
        if phrase_matched.contains(&group_index) {
            continue;
        }
        if let Some(term_index) = group
            .searches
            .iter()
            .position(|search| terms.iter().all(|term| search.text.contains(term)))
        {
            term_matches.push(suggestion_of(group, term_index));
            if term_matches.len() == limit {
                break;
            }
        }
    }
    phrase_matches.extend(term_matches);
    phrase_matches.truncate(limit);
    phrase_matches
}

pub fn browserSuggestionVisibleChars(width: f64) -> f64 {
    ((width - SUGGESTION_ROW_CHROME) / SUGGESTION_CHAR_WIDTH).floor().max(1.0)
}

fn is_wide_glyph(ch: char) -> bool {
    let code = ch as u32;
    ch == 'W'
        || (0x1100..=0x115F).contains(&code)
        || (0x2E80..=0x303E).contains(&code)
        || (0x3041..=0x33FF).contains(&code)
        || (0x3400..=0x4DBF).contains(&code)
        || (0x4E00..=0x9FFF).contains(&code)
        || (0xA960..=0xA97F).contains(&code)
        || (0xAC00..=0xD7A3).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || (0xFE30..=0xFE4F).contains(&code)
        || (0xFF00..=0xFF60).contains(&code)
        || (0xFFE0..=0xFFE6).contains(&code)
        || (0x1F000..=0x1FAFF).contains(&code)
        || (0x20000..=0x3FFFD).contains(&code)
}

fn glyphColumns(text: &str) -> f64 {
    let mut columns = 0.0f64;
    for ch in text.chars() {
        columns += if ch.len_utf16() > 1 || is_wide_glyph(ch) {
            2.0
        } else if ch == 'M' {
            1.5
        } else {
            1.0
        };
    }
    columns
}

fn columnEnd(text: &str, start: usize, columns: f64) -> usize {
    let total = len16(text);
    let mut width = 0.0f64;
    let mut index = start;
    while index < total {
        let end = charBoundary(text, index + 1, 1);
        let next = width + glyphColumns(&slice16(text, index, end));
        if next > columns {
            break;
        }
        width = next;
        index = end;
    }
    index
}

fn commonPrefixLength(a: &str, b: &str) -> usize {
    let a = utf16_units(a);
    let b = utf16_units(b);
    let limit = a.len().min(b.len());
    let mut index = 0;
    while index < limit && a[index] == b[index] {
        index += 1;
    }
    index
}

fn pathStart(url: &str) -> Option<usize> {
    let units = utf16_units(url);
    let scheme = find_units(&units, &utf16_units("://"), 0)?;
    find_units(&units, &utf16_units("/"), scheme + 3)
}

fn find_units(haystack: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.is_empty() || from > haystack.len() || needle.len() > haystack.len() {
        return None;
    }
    (from..=haystack.len() - needle.len()).find(|&index| &haystack[index..index + needle.len()] == needle)
}

fn last_index_units(haystack: &[u16], needle: &[u16], from: Option<usize>) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    let max_start = match from {
        Some(position) if position < haystack.len() => position,
        Some(_) => return None,
        None => haystack.len() - needle.len(),
    };
    if haystack.len() < needle.len() {
        return None;
    }
    let last = max_start.min(haystack.len() - needle.len());
    (0..=last).rev().find(|&index| &haystack[index..index + needle.len()] == needle)
}

fn char_at_url(url: &str, index: usize) -> Option<char> {
    slice16(url, index, index + 1).chars().next()
}

struct Collapsed {
    head_end: usize,
    tail_start: usize,
}

fn collapseAt(url: &str, path: usize, tailStart: usize, headLimit: usize) -> Option<Collapsed> {
    let units = utf16_units(url);
    let min_tail = tailStart.min(headLimit);
    let slash = if min_tail > 0 {
        last_index_units(&units, &utf16_units("/"), Some(min_tail - 1))
    } else {
        None
    };
    let headEnd = path.max(slash.unwrap_or(0)) + 1;
    if tailStart <= headEnd + 1 {
        return None;
    }
    Some(Collapsed { head_end: headEnd, tail_start: tailStart })
}

fn boundaryBefore(url: &str, index: usize, floor: usize, context: usize) -> usize {
    if index - floor <= context {
        return floor;
    }
    let from = index - context;
    let units = utf16_units(url);
    if let Some(slash) = last_index_units(&units, &utf16_units("/"), Some(index)) {
        if slash >= from {
            return slash;
        }
    }
    let mut cursor = index;
    while cursor >= from {
        if let Some(ch) = char_at_url(url, cursor) {
            if URL_DELIMITERS.contains(ch) {
                return cursor;
            }
        }
        if cursor == 0 {
            break;
        }
        cursor -= 1;
    }
    index
}

fn boundaryAfter(url: &str, index: usize, ceiling: usize, context: usize) -> usize {
    if ceiling - index <= context {
        return ceiling;
    }
    let to = index + context;
    let units = utf16_units(url);
    if let Some(slash) = find_units(&units, &utf16_units("/"), index) {
        if slash >= index && slash <= to {
            return slash;
        }
    }
    let mut cursor = index;
    while cursor < to {
        if let Some(ch) = char_at_url(url, cursor) {
            if URL_DELIMITERS.contains(ch) {
                return cursor;
            }
        }
        cursor += 1;
    }
    index
}

fn composeCollapsed(
    url: &str,
    headEnd: usize,
    tailStart: usize,
    matches: &[BrowserTextRange],
    context: usize,
) -> String {
    let mut display = slice16(url, 0, headEnd);
    let mut cursor = headEnd;
    for m in matches {
        if m.end <= cursor {
            continue;
        }
        if m.start >= tailStart {
            break;
        }
        let keepStart = cursor.max(m.start).min(boundaryBefore(url, m.start, cursor, context));
        let keepEnd = tailStart.min(m.end).max(boundaryAfter(url, m.end, tailStart, context));
        if keepStart > cursor {
            display.push('…');
        }
        display.push_str(&slice16(url, keepStart, keepEnd));
        cursor = keepEnd;
    }
    let mut result = display;
    if cursor < tailStart {
        result.push('…');
    }
    result.push_str(&slice16(url, tailStart, len16(url)));
    result
}

fn displayCollapsed(
    url: &str,
    path: usize,
    collapsed: &Collapsed,
    matches: &[BrowserTextRange],
    difference: usize,
    visibleChars: f64,
) -> (String, bool) {
    let differenceEnd = charBoundary(url, difference + 1, 1);
    let mut display = String::new();
    let attempts: [(usize, usize); 3] = [
        (collapsed.head_end, MATCH_CONTEXT),
        (collapsed.head_end, MATCH_TIGHT_CONTEXT),
        (path + 1, MATCH_TIGHT_CONTEXT),
    ];
    for (head, context) in attempts {
        display = composeCollapsed(url, head, collapsed.tail_start, matches, context);
        if glyphColumns(&display) - glyphColumns(&slice16(url, differenceEnd, len16(url))) <= visibleChars {
            return (display, true);
        }
    }
    (display, false)
}

pub fn collapseBrowserSuggestionUrl(
    url: &str,
    shared: usize,
    visibleChars: f64,
    matches: &[BrowserTextRange],
    forceDifference: bool,
) -> String {
    if glyphColumns(url) <= visibleChars
        || glyphColumns(&slice16(url, 0, shared)) + DIFFERENCE_MIN_VISIBLE as f64 <= visibleChars
    {
        return url.to_string();
    }
    let total = len16(url);
    let Some(mut path) = pathStart(url) else {
        return url.to_string();
    };
    if shared <= path {
        let units = utf16_units(url);
        let Some(scheme) = find_units(&units, &utf16_units("://"), 0) else {
            return url.to_string();
        };
        if shared <= scheme + 2 {
            return url.to_string();
        }
        path = scheme + 2;
    }
    let anchor_index = path.max(shared.min(total.saturating_sub(DIFFERENCE_MIN_VISIBLE)));
    let anchor = charBoundary(url, anchor_index, -1);
    let floor = (path + 1).max(anchor.saturating_sub(DIFFERENCE_CONTEXT));
    let difference = charBoundary(url, shared.min(total.saturating_sub(1)), -1);
    let units = utf16_units(url);
    let mut candidates: Vec<usize> = Vec::new();
    if !forceDifference {
        if let Some(slash) = last_index_units(&units, &utf16_units("/"), Some(anchor)) {
            if slash >= floor {
                candidates.push(slash);
            }
        }
        for index in floor..=anchor {
            if let Some(ch) = char_at_url(url, index) {
                if URL_DELIMITERS.contains(ch) {
                    candidates.push(index);
                }
            }
        }
        candidates.push(charBoundary(url, anchor.saturating_sub(DIFFERENCE_FALLBACK_CONTEXT), -1));
        candidates.push(anchor);
    }
    candidates.push(difference);
    let differenceEnd = charBoundary(url, difference + 1, 1);
    let headLimit = (path + 1).max((visibleChars * HEAD_SHARE).floor().max(0.0) as usize);
    let mut fallback: Option<String> = None;
    for tailStart in &candidates {
        let Some(collapsed) = collapseAt(url, path, *tailStart, headLimit) else {
            continue;
        };
        if glyphColumns(&slice16(url, 0, collapsed.head_end))
            + 1.0
            + glyphColumns(&slice16(url, *tailStart, differenceEnd))
            > visibleChars
        {
            continue;
        }
        let (display, fits) = displayCollapsed(url, path, &collapsed, matches, difference, visibleChars);
        if fits {
            return display;
        }
        if fallback.is_none() {
            fallback = Some(display);
        }
    }
    if let Some(minimal) = collapseAt(url, path, anchor, path + 1) {
        let (display, fits) = displayCollapsed(url, path, &minimal, matches, difference, visibleChars);
        if fits {
            return display;
        }
        if fallback.is_none() {
            fallback = Some(display);
        }
    }
    fallback.unwrap_or_else(|| url.to_string())
}

fn joinClipWindows(
    text: &str,
    pins: &[BrowserTextRange],
    context: usize,
    limit: f64,
) -> Option<BrowserSuggestionClip> {
    let total = len16(text);
    let mut display = String::new();
    let mut elisions: Vec<usize> = Vec::new();
    let mut columns = 0.0f64;
    let mut cursor = 0usize;
    for pin in pins {
        if pin.end <= cursor {
            continue;
        }
        let start = cursor.max(charBoundary(text, pin.start.saturating_sub(context), 1));
        let end = total.min(charBoundary(text, pin.end + context, -1));
        let separator = if start > cursor { 1.0 } else { 0.0 };
        let added = separator + glyphColumns(&slice16(text, start, end));
        if columns + added > limit {
            return None;
        }
        if separator == 1.0 {
            elisions.push(len16(&display));
            display.push('…');
        }
        display.push_str(&slice16(text, start, end));
        columns += added;
        cursor = end;
    }
    if cursor < total {
        if columns + 1.0 > limit {
            return None;
        }
        let end = total.min(columnEnd(text, cursor, limit - columns - 1.0));
        display.push_str(&slice16(text, cursor, end));
        cursor = end;
        if cursor < total {
            elisions.push(len16(&display));
            display.push('…');
        }
    }
    Some(BrowserSuggestionClip { display, elisions })
}

fn clipHead(text: &str, limit: f64, unitCap: usize) -> String {
    let head = slice16(text, 0, columnEnd(text, 0, limit));
    if !head.is_empty() {
        return head;
    }
    let fallback = slice16(text, 0, charBoundary(text, 1, 1));
    if len16(&fallback) <= unitCap {
        fallback
    } else {
        slice16(&fallback, 0, unitCap)
    }
}

fn clipSpan(text: &str, limit: f64, from: usize, hitEnd: usize) -> Option<BrowserSuggestionClip> {
    let marker = if from == 0 { "" } else { "…" };
    let marker_len = len16(marker) as f64;
    let total = len16(text);
    let tail = if hitEnd < total { 1.0 } else { 0.0 };
    if glyphColumns(&slice16(text, from, hitEnd)) + marker_len + tail > limit {
        return None;
    }
    let budget = limit - marker_len;
    let end = hitEnd.max(columnEnd(text, from, budget - 1.0));
    let body = slice16(text, from, end);
    Some(clipWindow(marker, &body, glyphColumns(&body) < budget && end < total))
}

fn clipToFirstHit(
    text: &str,
    limit: f64,
    anchorPin: BrowserTextRange,
    matches: &[BrowserTextRange],
) -> Option<BrowserSuggestionClip> {
    let hit = matches.iter().find(|m| m.start >= anchorPin.end)?;
    let anchorStart = charBoundary(text, anchorPin.end.saturating_sub(1), -1);
    let hitEnd = charBoundary(text, hit.end, 1);
    let mut pins = vec![BrowserTextRange { start: anchorStart, end: anchorPin.end }];
    pins.extend_from_slice(matches);
    pins.sort_by_key(|range| range.start);
    clipSpan(text, limit, anchorStart, hitEnd)
        .or_else(|| joinClipWindows(text, &pins, 0, limit))
        .or_else(|| clipSpan(text, limit, charBoundary(text, hit.start, -1), hitEnd))
}

fn clipWindow(head: &str, body: &str, tail: bool) -> BrowserSuggestionClip {
    let mut elisions = Vec::new();
    if !head.is_empty() {
        elisions.push(0);
    }
    if tail {
        elisions.push(len16(head) + len16(body));
    }
    BrowserSuggestionClip {
        display: format!("{}{}{}", head, body, if tail { "…" } else { "" }),
        elisions,
    }
}

pub fn clipBrowserSuggestionDisplay(
    text: &str,
    limit: f64,
    query: &str,
    anchor: Option<usize>,
    unit_cap: Option<usize>,
) -> BrowserSuggestionClip {
    let unitCap = unit_cap.unwrap_or(256);
    if glyphColumns(text) <= limit {
        return BrowserSuggestionClip { display: text.to_string(), elisions: Vec::new() };
    }
    let matches = firstTermMatches(text, query);
    let fitsHead = |range: &BrowserTextRange| glyphColumns(&slice16(text, 0, range.end)) <= limit;
    let anchorPin: Option<BrowserTextRange> = match anchor {
        Some(anchor)
            if !matches.iter().any(|m| m.start <= anchor && m.end > anchor) =>
        {
            let anchorEnd = charBoundary(text, anchor + 1, 1);
            let headPin = BrowserTextRange { start: 0, end: anchorEnd };
            if fitsHead(&headPin) {
                Some(headPin)
            } else {
                Some(BrowserTextRange {
                    start: charBoundary(text, anchor.saturating_sub(MATCH_TIGHT_CONTEXT), 1),
                    end: anchorEnd,
                })
            }
        }
        _ => None,
    };
    let mut pins: Vec<BrowserTextRange> = match &anchorPin {
        Some(anchorPin) => {
            let mut pins = vec![anchorPin.clone()];
            pins.extend_from_slice(&matches);
            pins
        }
        None => matches.clone(),
    };
    pins.sort_by_key(|range| range.start);
    if (anchorPin.is_none() || anchorPin.as_ref().map(fitsHead).unwrap_or(false))
        && matches.iter().all(fitsHead)
    {
        return BrowserSuggestionClip { display: clipHead(text, limit, unitCap), elisions: Vec::new() };
    }
    for context in [MATCH_CONTEXT, MATCH_TIGHT_CONTEXT, 0] {
        if let Some(clip) = joinClipWindows(text, &pins, context, limit) {
            return clip;
        }
    }
    if pins.is_empty() {
        return BrowserSuggestionClip { display: clipHead(text, limit, unitCap), elisions: Vec::new() };
    }
    let first = pins[0].clone();
    if let Some(anchorPin) = &anchorPin {
        if first == *anchorPin {
            if let Some(hitWindow) = clipToFirstHit(text, limit, anchorPin.clone(), &matches) {
                return hitWindow;
            }
        }
    }
    let total = len16(text);
    let pinEnd = charBoundary(text, first.end, 1);
    let mut start = charBoundary(text, first.start.saturating_sub(MATCH_CONTEXT), 1);
    if first.end - first.start <= limit as usize
        && glyphColumns(&slice16(text, start, pinEnd)) > limit
    {
        start = charBoundary(text, pinEnd.saturating_sub(limit as usize), -1);
    }
    let span = glyphColumns(&slice16(text, start, pinEnd));
    if start > 0 && span <= limit && span > limit - 1.0 {
        start = start.max(charBoundary(text, first.start, -1));
    }
    let pinned = glyphColumns(&slice16(text, start, pinEnd));
    if pinned <= limit {
        let marker = if start == 0 || pinned > limit - 1.0 { "" } else { "…" };
        let budget = limit - len16(marker) as f64;
        let end = pinEnd.max(columnEnd(text, start, budget - 1.0));
        let body = slice16(text, start, end);
        return clipWindow(marker, &body, glyphColumns(&body) < budget && end < total);
    }
    let reserve = if start == 0 { 1.0 } else { 2.0 };
    let end = columnEnd(text, start, limit - reserve);
    clipWindow(if start == 0 { "" } else { "…" }, &slice16(text, start, end), end < total)
}

fn firstTermMatches(text: &str, query: &str) -> Vec<BrowserTextRange> {
    let mut matches = Vec::new();
    for term in browserQueryTerms(&foldBrowserText(query)) {
        if let Some(m) = findBrowserTextMatch(text, &term) {
            matches.push(BrowserTextRange {
                start: charBoundary(text, m.start, -1),
                end: charBoundary(text, m.end, 1),
            });
        }
    }
    matches.sort_by_key(|range| range.start);
    matches
}

pub fn browserSuggestionDisplayDifference(displays: &[String], index: usize) -> Option<usize> {
    if displays.len() < 2 {
        return None;
    }
    let display = &displays[index];
    let mut shared = 0usize;
    for (other_index, other) in displays.iter().enumerate() {
        if other_index != index {
            shared = shared.max(commonPrefixLength(display, other));
        }
    }
    if shared < len16(display) { Some(shared) } else { None }
}

pub fn distinguishBrowserSuggestionUrls(
    urls: &[String],
    visibleChars: f64,
    query: &str,
) -> Vec<String> {
    let shared: Vec<usize> = urls
        .iter()
        .enumerate()
        .map(|(index, url)| {
            let mut longest = 0usize;
            for (other_index, other) in urls.iter().enumerate() {
                if other_index != index {
                    longest = longest.max(commonPrefixLength(url, other));
                }
            }
            longest
        })
        .collect();
    let matches: Vec<Vec<BrowserTextRange>> = urls
        .iter()
        .map(|url| firstTermMatches(url, query))
        .collect();
    let mut displays: Vec<String> = urls
        .iter()
        .enumerate()
        .map(|(index, url)| {
            collapseBrowserSuggestionUrl(url, shared[index], visibleChars, &matches[index], false)
        })
        .collect();
    for _ in 0..urls.len() {
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for (index, display) in displays.iter().enumerate() {
            if let Some(group) = groups.iter_mut().find(|(key, _)| key == display) {
                group.1.push(index);
            } else {
                groups.push((display.clone(), vec![index]));
            }
        }
        let mut progressed = false;
        for (_, group) in groups {
            if group.len() < 2 {
                continue;
            }
            for &index in &group {
                let mut pairwise = shared[index];
                for &other in &group {
                    if other != index {
                        pairwise = pairwise.min(commonPrefixLength(&urls[index], &urls[other]));
                    }
                }
                let forced = collapseBrowserSuggestionUrl(
                    &urls[index],
                    pairwise,
                    visibleChars,
                    &matches[index],
                    true,
                );
                if forced != displays[index] {
                    displays[index] = forced;
                    progressed = true;
                }
            }
        }
        if !progressed {
            return displays;
        }
    }
    displays
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn normalize_group_and_match_history() {
        assert_eq!(
            normalizeBrowserSuggestionUrl("https://Example.com/a/b/#frag"),
            "https://example.com/a/b"
        );
        assert_eq!(
            normalizeBrowserSuggestionUrl("https://user:pw@example.com:8443/a/?q=1#x"),
            "https://user:pw@example.com:8443/a?q=1"
        );
        assert_eq!(normalizeBrowserSuggestionUrl("https://example.com/"), "https://example.com");
        assert_eq!(normalizeBrowserSuggestionUrl("not a url"), "not a url");
        assert_eq!(normalizeBrowserSuggestionUrl("mailto:someone@example.com#x"), "mailto:someone@example.com");

        let history = vec![
            json!({"id":"1","url":"https://a.com/x/","title":"","visitedAt":1}),
            json!({"id":"2","url":"https://a.com/x","title":"Alpha","favicon":"fav.ico","visitedAt":2}),
            json!({"id":"3","url":"https://a.com/x","title":"Beta","favicon":"other.ico","visitedAt":3}),
            json!({"id":"4","url":"https://b.com/","title":"","visitedAt":4}),
        ];
        let groups = groupBrowserHistorySuggestions(&history);
        assert_eq!(groups.len(), 2);
        let first = &groups[0];
        assert_eq!(first.entry["title"], "Alpha");
        assert_eq!(first.entry["favicon"], "fav.ico");
        assert_eq!(first.urls, vec!["https://a.com/x/", "https://a.com/x"]);
        assert_eq!(first.searches.len(), 3);
        assert_eq!(first.searches[0].url, "https://a.com/x/");
        assert_eq!(first.searches[0].title, "");
        assert_eq!(first.searches[0].text, "https://a.com/x/");
        assert_eq!(first.searches[1].text, "alpha\nhttps://a.com/x");
        assert_eq!(first.searches[2].text, "beta\nhttps://a.com/x");

        let matches = matchBrowserHistorySuggestions(&groups, "  ALPHA ", 10);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].url, "https://a.com/x");
        assert_eq!(matches[0].title, None);
        let beta = matchBrowserHistorySuggestions(&groups, "beta", 10);
        assert_eq!(beta.len(), 1);
        assert_eq!(beta[0].title.as_deref(), Some("Beta"));
        let term_matches = matchBrowserHistorySuggestions(&groups, "b.com alpha", 10);
        assert_eq!(term_matches.len(), 0);
        let b_matches = matchBrowserHistorySuggestions(&groups, " B.COM ", 10);
        assert_eq!(b_matches.len(), 1);
        assert_eq!(b_matches[0].url, "https://b.com/");
        assert_eq!(b_matches[0].title, None);
        let alpha_phrase = matchBrowserHistorySuggestions(&groups, "alpha beta", 10);
        assert_eq!(alpha_phrase.len(), 0);
        assert_eq!(browserSuggestionVisibleChars(56.0), 1.0);
        assert_eq!(browserSuggestionVisibleChars(126.0), 10.0);
    }

    #[core::prelude::v1::test]
    fn collapse_url_and_clip_display() {
        let url = "https://example.com/very/long/path/to/some/deeply/nested/document.html?query=value";
        assert!(glyphColumns(url) > 40.0);
        let short = collapseBrowserSuggestionUrl(url, 30, 40.0, &[], false);
        assert_ne!(short, url);
        assert!(short.contains('…'), "short={short}");
        assert!(short.starts_with("https://example.com/"));
        assert_eq!(collapseBrowserSuggestionUrl(url, 0, 40.0, &[], false), url);
        assert_eq!(collapseBrowserSuggestionUrl(url, 20, 40.0, &[], false), url);
        assert_eq!(collapseBrowserSuggestionUrl(url, 20, 500.0, &[], false), url);
        // Shared prefix leaves enough room -> unchanged.
        assert_eq!(collapseBrowserSuggestionUrl("https://a.com/x", 10, 20.0, &[], false), "https://a.com/x");

        let clipped = clipBrowserSuggestionDisplay("abcdefghijklmnopqrstuvwxyz", 10.0, "", None, None);
        assert_eq!(clipped.display, "abcdefghij");
        assert_eq!(clipped.elisions, Vec::<usize>::new());
        let full = clipBrowserSuggestionDisplay("short", 10.0, "", None, None);
        assert_eq!(full, BrowserSuggestionClip { display: "short".into(), elisions: vec![] });
        let hit = clipBrowserSuggestionDisplay("0123456789abcdefghijklmnopqrstuvwxyz", 12.0, "xyz", None, None);
        assert!(hit.display.contains("xyz"), "hit={hit:?}");
        assert!(glyphColumns(&hit.display) <= 12.0);
    }

    #[core::prelude::v1::test]
    fn differences_and_distinguishing_urls() {
        let displays = vec!["abc".to_string(), "abd".to_string()];
        assert_eq!(browserSuggestionDisplayDifference(&displays, 0), Some(2));
        assert_eq!(browserSuggestionDisplayDifference(&displays[..1], 0), None);
        assert_eq!(
            browserSuggestionDisplayDifference(&["abc".into(), "abc".into()], 0),
            None
        );
        let urls = vec![
            "https://example.com/docs/alpha".to_string(),
            "https://example.com/docs/alphabet".to_string(),
        ];
        let displays = distinguishBrowserSuggestionUrls(&urls, 30.0, "");
        assert_eq!(displays.len(), 2);
        assert_ne!(displays[0], displays[1]);
    }
}