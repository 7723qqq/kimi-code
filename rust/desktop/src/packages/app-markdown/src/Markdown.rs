//! Markdown and inline rendering
//! (renderer/lib/markdown.ts, app-markdown).

use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;

#[path = "nativeRuntime.rs"]
pub mod native_runtime;

pub fn percent_unescape_rendered(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let decoded = match (bytes[i + 1], bytes[i + 2]) {
                (b'0', b'A') => Some('\n'),
                (b'0', b'D') => Some('\r'),
                (b'2', b'6') => Some('&'),
                (b'3', b'C') => Some('<'),
                (b'3', b'E') => Some('>'),
                (b'2', b'5') => Some('%'),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                i += 3;
                continue;
            }
        }
        let ch_len = value[i..].chars().next().map(char::len_utf8).unwrap_or(1);
        out.push_str(&value[i..i + ch_len]);
        i += ch_len;
    }
    out
}

pub fn named_html_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{00A0}',
        "copy" => '\u{00A9}',
        "reg" => '\u{00AE}',
        "trade" => '\u{2122}',
        "hellip" => '\u{2026}',
        "mdash" => '\u{2014}',
        "ndash" => '\u{2013}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201C}',
        "rdquo" => '\u{201D}',
        "laquo" => '\u{00AB}',
        "raquo" => '\u{00BB}',
        "deg" => '\u{00B0}',
        "plusmn" => '\u{00B1}',
        "times" => '\u{00D7}',
        "divide" => '\u{00F7}',
        "middot" => '\u{00B7}',
        "bull" => '\u{2022}',
        "euro" => '\u{20AC}',
        "pound" => '\u{00A3}',
        "yen" => '\u{00A5}',
        "cent" => '\u{00A2}',
        _ => return None,
    })
}

pub fn absorb_inline(
    sub: (
        String,
        Vec<(std::ops::Range<usize>, HighlightStyle)>,
        Vec<(std::ops::Range<usize>, SharedString)>,
    ),
    base: usize,
    clean: &mut String,
    highlights: &mut Vec<(std::ops::Range<usize>, HighlightStyle)>,
    overrides: &mut Vec<(std::ops::Range<usize>, SharedString)>,
) {
    clean.push_str(&sub.0);
    for (range, style) in sub.1 {
        highlights.push(((base + range.start)..(base + range.end), style));
    }
    for (range, font) in sub.2 {
        overrides.push(((base + range.start)..(base + range.end), font));
    }
}

pub fn parse_inline_inner(
    raw: &str,
    th: Theme,
    depth: usize,
) -> (
    String,
    Vec<(std::ops::Range<usize>, HighlightStyle)>,
    Vec<(std::ops::Range<usize>, SharedString)>,
) {
    let chars: Vec<(usize, char)> = raw.char_indices().collect();
    let n = chars.len();
    let mut clean = String::new();
    let mut highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
    let mut overrides: Vec<(std::ops::Range<usize>, SharedString)> = Vec::new();
    let byte_at = |idx: usize| -> usize {
        if idx < n {
            chars[idx].0
        } else {
            raw.len()
        }
    };
    let mut i = 0usize;
    while i < n {
        let c = chars[i].1;
        if c == '\\'
            && i + 1 < n
            && chars[i + 1].1.is_ascii_punctuation()
        {
            clean.push(chars[i + 1].1);
            i += 2;
            continue;
        }
        if depth > 0 && c == '`' {
            let mut run_end = i;
            while run_end < n && chars[run_end].1 == '`' {
                run_end += 1;
            }
            let run = run_end - i;
            let mut close: Option<(usize, usize)> = None;
            let mut k = run_end;
            while k < n {
                if chars[k].1 == '`' {
                    let mut e = k;
                    while e < n && chars[e].1 == '`' {
                        e += 1;
                    }
                    if e - k == run {
                        close = Some((k, e));
                        break;
                    }
                    k = e;
                } else {
                    k += 1;
                }
            }
            if let Some((cs, ce)) = close {
                let mut content: Vec<char> = raw[byte_at(i + run)..byte_at(cs)]
                    .chars()
                    .map(|ch| if ch == '\n' { ' ' } else { ch })
                    .collect();
                if content.len() >= 2
                    && content[0] == ' '
                    && content[content.len() - 1] == ' '
                    && content.iter().any(|&ch| ch != ' ')
                {
                    content.remove(0);
                    content.pop();
                }
                let start = clean.len();
                for ch in content {
                    clean.push(ch);
                }
                let end = clean.len();
                if end > start {
                    highlights.push((
                        start..end,
                        HighlightStyle {
                            background_color: Some(th.surface),
                            color: Some(th.text),
                            ..Default::default()
                        },
                    ));
                    overrides.push((start..end, "Consolas".into()));
                }
                i = ce;
                continue;
            }
        }
        if depth > 0 && c == '[' {
            let mut label_end: Option<usize> = None;
            let mut k = i + 1;
            while k < n {
                if chars[k].1 == '\\' {
                    k += 2;
                    continue;
                }
                if chars[k].1 == ']' {
                    label_end = Some(k);
                    break;
                }
                k += 1;
            }
            let mut handled = false;
            if let Some(j) = label_end {
                if j + 1 < n && chars[j + 1].1 == '(' {
                    let mut paren_depth = 0usize;
                    let mut close_paren: Option<usize> = None;
                    let mut m = j + 2;
                    while m < n {
                        match chars[m].1 {
                            '\\' => {
                                m += 2;
                                continue;
                            }
                            '(' => paren_depth += 1,
                            ')' => {
                                if paren_depth == 0 {
                                    close_paren = Some(m);
                                    break;
                                }
                                paren_depth -= 1;
                            }
                            _ => {}
                        }
                        m += 1;
                    }
                    if let Some(k2) = close_paren {
                        if i > 0 && chars[i - 1].1 == '!' && clean.ends_with('!') {
                            clean.truncate(clean.len() - 1);
                        }
                        let sub_raw = &raw[byte_at(i + 1)..byte_at(j)];
                        let (mut sub_clean, sub_hl, sub_ov) =
                            parse_inline_inner(sub_raw, th, depth - 1);
                        sub_clean = percent_unescape_rendered(&sub_clean);
                        let start = clean.len();
                        clean.push_str(&sub_clean);
                        let end = clean.len();
                        if end > start {
                            highlights.push((
                                start..end,
                                HighlightStyle {
                                    color: Some(th.link),
                                    underline: None,
                                    ..Default::default()
                                },
                            ));
                        }
                        let inner_base = start;
                        for (range, style) in sub_hl {
                            if inner_base + range.end <= end {
                                highlights.push((
                                    (inner_base + range.start)..(inner_base + range.end),
                                    style,
                                ));
                            }
                        }
                        for (range, font) in sub_ov {
                            if inner_base + range.end <= end {
                                overrides.push((
                                    (inner_base + range.start)..(inner_base + range.end),
                                    font,
                                ));
                            }
                        }
                        i = k2 + 1;
                        handled = true;
                    }
                }
            }
            if handled {
                continue;
            }
        }
        if depth > 0
            && ((c == '*' && i + 1 < n && chars[i + 1].1 == '*')
                || (c == '_'
                    && i + 1 < n
                    && chars[i + 1].1 == '_'
                    && (i == 0 || !chars[i - 1].1.is_alphanumeric()))
                || (c == '~' && i + 1 < n && chars[i + 1].1 == '~'))
            && i + 2 < n
            && !chars[i + 2].1.is_whitespace()
        {
            let mut close: Option<usize> = None;
            let mut k = i + 2;
            while k + 1 < n {
                if chars[k].1 == '\\' {
                    k += 2;
                    continue;
                }
                if chars[k].1 == c && chars[k + 1].1 == c && !chars[k - 1].1.is_whitespace() {
                    close = Some(k);
                    break;
                }
                k += 1;
            }
            if let Some(k) = close {
                let sub_raw = &raw[byte_at(i + 2)..byte_at(k)];
                let start = clean.len();
                absorb_inline(
                    parse_inline_inner(sub_raw, th, depth - 1),
                    start,
                    &mut clean,
                    &mut highlights,
                    &mut overrides,
                );
                let end = clean.len();
                if end > start {
                    let style = if c == '~' {
                        HighlightStyle {
                            strikethrough: Some(gpui::StrikethroughStyle {
                                thickness: px(1.),
                                color: None,
                            }),
                            ..Default::default()
                        }
                    } else if c == '_' || (c == '*' && i + 1 < n && chars[i + 1].1 == '*') {
                        HighlightStyle {
                            font_weight: Some(FontWeight::BOLD),
                            ..Default::default()
                        }
                    } else {
                        HighlightStyle {
                            font_weight: Some(FontWeight::BOLD),
                            ..Default::default()
                        }
                    };
                    highlights.push((start..end, style));
                }
                i = k + 2;
                continue;
            }
        }
        if depth > 0 && (c == '*' || c == '_') {
            let prev_ok = if c == '*' {
                i + 1 < n && !chars[i + 1].1.is_whitespace()
            } else {
                i + 1 < n
                    && !chars[i + 1].1.is_whitespace()
                    && (i == 0
                        || chars[i - 1].1.is_whitespace()
                        || chars[i - 1].1.is_ascii_punctuation())
            };
            if prev_ok {
                let mut close: Option<usize> = None;
                let mut k = i + 1;
                while k < n {
                    if chars[k].1 == '\\' {
                        k += 2;
                        continue;
                    }
                    if chars[k].1 == c
                        && !chars[k - 1].1.is_whitespace()
                        && (c == '*'
                            || k + 1 >= n
                            || !chars[k + 1].1.is_alphanumeric())
                    {
                        close = Some(k);
                        break;
                    }
                    k += 1;
                }
                if let Some(j) = close {
                    if j > i + 1 {
                        let sub_raw = &raw[byte_at(i + 1)..byte_at(j)];
                        let start = clean.len();
                        absorb_inline(
                            parse_inline_inner(sub_raw, th, depth - 1),
                            start,
                            &mut clean,
                            &mut highlights,
                            &mut overrides,
                        );
                        let end = clean.len();
                        if end > start {
                            highlights.push((
                                start..end,
                                HighlightStyle {
                                    font_style: Some(FontStyle::Italic),
                                    ..Default::default()
                                },
                            ));
                        }
                        i = j + 1;
                        continue;
                    }
                }
            }
        }
        if c == '&' {
            let mut semi: Option<usize> = None;
            let mut k = i + 1;
            while k < n && k - i <= 32 {
                if chars[k].1 == ';' {
                    semi = Some(k);
                    break;
                }
                if !(chars[k].1.is_ascii_alphanumeric() || chars[k].1 == '#') {
                    break;
                }
                k += 1;
            }
            let decoded: Option<char>;
            if let Some(s) = semi {
                let body = &raw[byte_at(i + 1)..byte_at(s)];
                if let Some(num) = body.strip_prefix('#') {
                    let value = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        num.parse::<u32>().ok()
                    };
                    decoded = value.map(|v| {
                        if v == 0 {
                            '\u{FFFD}'
                        } else {
                            char::from_u32(v).unwrap_or('\u{FFFD}')
                        }
                    });
                } else {
                    decoded = named_html_entity(body);
                }
                if let Some(ch) = decoded {
                    clean.push(ch);
                    i = s + 1;
                    continue;
                }
            }
        }
        if depth > 0 && c == '<' {
            let mut gt: Option<usize> = None;
            let mut k = i + 1;
            while k < n {
                if chars[k].1 == '>' {
                    gt = Some(k);
                    break;
                }
                if chars[k].1.is_whitespace() || chars[k].1 == '<' {
                    break;
                }
                k += 1;
            }
            if let Some(g) = gt {
                if g > i + 1 {
                    let inner = &raw[byte_at(i + 1)..byte_at(g)];
                    let scheme_ok = inner.contains("://")
                        || inner
                            .split(':')
                            .next()
                            .map(|s| {
                                !s.is_empty()
                                    && s.chars().next().map(|ch| ch.is_ascii_alphabetic()).unwrap_or(false)
                                    && s.chars()
                                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
                            })
                            .unwrap_or(false);
                    let email_ok = inner.contains('@')
                        && inner.rsplit('@').next().map(|d| d.contains('.')).unwrap_or(false);
                    if scheme_ok || email_ok {
                        let start = clean.len();
                        clean.push_str(inner);
                        let end = clean.len();
                        highlights.push((
                            start..end,
                            HighlightStyle {
                                color: Some(th.link),
                                underline: None,
                                ..Default::default()
                            },
                        ));
                        i = g + 1;
                        continue;
                    }
                }
            }
        }
        if depth > 0
            && (i == 0 || !chars[i - 1].1.is_alphanumeric())
            && (raw[byte_at(i)..].starts_with("http://")
                || raw[byte_at(i)..].starts_with("https://"))
        {
            let mut k = i;
            while k < n
                && !chars[k].1.is_whitespace()
                && chars[k].1 != '<'
            {
                k += 1;
            }
            let mut url_end = byte_at(k);
            let url_text = &raw[byte_at(i)..url_end];
            let trailing_trim = url_text
                .chars()
                .rev()
                .take_while(|ch| matches!(ch, '.' | ',' | ';' | ':' | '!' | '?'))
                .map(char::len_utf8)
                .sum::<usize>();
            url_end -= trailing_trim;
            let mut trimmed = &raw[byte_at(i)..url_end];
            while trimmed.ends_with(')')
                && trimmed.matches(')').count() > trimmed.matches('(').count()
            {
                trimmed = &trimmed[..trimmed.len() - 1];
                url_end -= 1;
            }
            if !trimmed.is_empty() {
                let (link_action, _preview_path, _rel_candidate) =
                    markdown_classify_link(trimmed, true);
                let start = clean.len();
                clean.push_str(trimmed);
                let end = clean.len();
                if !matches!(
                    link_action,
                    crate::packages::app_markdown::src::lib::streaming_link_guard::StreamingLinkAction::Swallow
                ) {
                    highlights.push((
                        start..end,
                        HighlightStyle {
                            color: Some(th.link),
                            underline: None,
                            ..Default::default()
                        },
                    ));
                }
                i += raw[byte_at(i)..url_end].chars().count();
                continue;
            }
        }
        clean.push(c);
        i += 1;
    }
    (clean, highlights, overrides)
}

pub fn parse_inline(
    raw: &str,
    th: Theme,
) -> (
    String,
    Vec<(std::ops::Range<usize>, HighlightStyle)>,
    Vec<(std::ops::Range<usize>, SharedString)>,
) {
    parse_inline_inner(raw, th, 6)
}

pub fn ui_font_scale_factor() -> f32 {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<Option<(std::time::Instant, f32)>>> = OnceLock::new();
    let cell = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cell.lock() {
        if let Some((at, f)) = *guard {
            if at.elapsed() < Duration::from_secs(2) {
                return f;
            }
        }
    }
    let raw = read_local_json_for_init();
    let v = raw
        .get("fontScale")
        .or_else(|| raw.get("font_scale"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            crate::apps::desktop::src::renderer::uiPreferencesBoot::cached_boot_preferences()
                .map(|p| p.font_scale.clone())
        })
        .unwrap_or_else(|| "medium".to_string());
    let f = match v.as_str() {
        "small" => 12.0 / 14.0,
        "large" => 16.0 / 14.0,
        "xlarge" | "xxlarge" => 18.0 / 14.0,
        _ => 1.0,
    };
    if let Ok(mut guard) = cell.lock() {
        *guard = Some((std::time::Instant::now(), f));
    }
    f
}

#[derive(Clone)]
struct NativeTextRowContext {
    row: String,
    block: std::rc::Rc<std::cell::Cell<usize>>,
    position: Vec<usize>,
    cursor: std::rc::Rc<std::cell::Cell<usize>>,
    selection: crate::packages::app_components::src::chat::SelectionActionBubble::SharedNativeSelection,
    desktop: WeakEntity<Desktop>,
    focus: FocusHandle,
    table: Option<NativeTableCellContext>,
}

impl NativeTextRowContext {
    fn branch(&self) -> Self {
        let mut next = self.clone();
        let cursor = self.cursor.get();
        self.cursor.set(cursor + 1);
        next.position.push(cursor);
        next.cursor = Default::default();
        next
    }
}

#[derive(Clone)]
struct NativeTableCellContext {
    block: usize,
    cells: std::rc::Rc<Vec<Vec<String>>>,
    row: usize,
    column: usize,
}

thread_local! {
    static NATIVE_TEXT_ROW: std::cell::RefCell<Option<NativeTextRowContext>> = const { std::cell::RefCell::new(None) };
}

struct NativeTextRowGuard(Option<NativeTextRowContext>);
impl Drop for NativeTextRowGuard {
    fn drop(&mut self) { NATIVE_TEXT_ROW.with(|current| *current.borrow_mut() = self.0.take()); }
}

pub fn with_native_transcript_text<R>(row: &str,
    selection: crate::packages::app_components::src::chat::SelectionActionBubble::SharedNativeSelection,
    desktop: WeakEntity<Desktop>, focus: FocusHandle, render: impl FnOnce() -> R) -> R {
    selection.borrow_mut().begin_rendered_branch(row, &[]);
    let previous = NATIVE_TEXT_ROW.with(|current| current.replace(Some(NativeTextRowContext {
        row: row.to_string(), block: Default::default(), position: Vec::new(), cursor: Default::default(), selection, desktop, focus, table: None,
    })));
    let _guard = NativeTextRowGuard(previous);
    let result = render();
    let context = NATIVE_TEXT_ROW.with(|current| current.borrow().clone());
    if let Some(context) = context {
        context.selection.borrow_mut().retain_rendered_row(row);
    }
    result
}

pub fn native_selection_runs(text: &str, style: &TextStyle,
    highlights: &[(std::ops::Range<usize>, HighlightStyle)],
    selected: std::ops::Range<usize>, color: Hsla) -> Vec<TextRun> {
    let mut edges = vec![0, text.len(), selected.start, selected.end];
    for (range, _) in highlights { edges.extend([range.start, range.end]); }
    edges.retain(|byte| *byte <= text.len() && text.is_char_boundary(*byte));
    edges.sort_unstable();
    edges.dedup();
    edges.windows(2).filter_map(|range| {
        let (start, end) = (range[0], range[1]);
        if start == end { return None; }
        let mut style = style.clone();
        for (range, highlight) in highlights {
            if range.contains(&start) { style = style.highlight(highlight.clone()); }
        }
        if selected.contains(&start) {
            style = style.highlight(HighlightStyle { background_color: Some(color), ..Default::default() });
        }
        Some(style.to_run(end - start))
    }).collect()
}

pub fn native_styled_text(text: String, style: &TextStyle,
    highlights: Vec<(std::ops::Range<usize>, HighlightStyle)>,
    overrides: Vec<(std::ops::Range<usize>, SharedString)>, th: Theme) -> AnyElement {
    let context = NATIVE_TEXT_ROW.with(|current| current.borrow().clone());
    let Some(context) = context else {
        let mut styled = StyledText::new(text).with_default_highlights(style, highlights);
        if !overrides.is_empty() { styled = styled.with_font_family_overrides(overrides); }
        return styled.into_any_element();
    };
    let mut position = context.position.clone();
    let cursor = context.cursor.get();
    context.cursor.set(cursor + 1);
    position.push(cursor);
    let block = context.selection.borrow_mut().segment_id(&context.row, position);
    let selected = context.selection.borrow().range_for(&context.row, block, &text);
    let runs = native_selection_runs(&text, style, &highlights, selected, th.accent_soft);
    let mut styled = StyledText::new(text.clone()).with_runs(runs);
    if !overrides.is_empty() { styled = styled.with_font_family_overrides(overrides); }
    let layout = styled.layout().clone();
    {
        use crate::packages::app_components::src::chat::SelectionActionBubble::NativeTextSegment;
        let mut selection = context.selection.borrow_mut();
        let generation = selection.generation;
        selection.segments.insert((context.row.clone(), block), NativeTextSegment { text: text.clone(), layout: None, generation });
        if NATIVE_INLINE_FLOW.with(std::cell::Cell::get) { selection.inline_flows.insert((context.row.clone(), block), context.position.clone()); }
        else { selection.inline_flows.remove(&(context.row.clone(), block)); }
    }
    let down = context.clone();
    let right = context.clone();
    let paint = context;
    let hit_layout = layout.clone();
    let right_layout = layout.clone();
    div().id(SharedString::from(format!("selection-text-{}-{block}", down.row)))
        .cursor_text().child(styled)
        .child(canvas(move |_, _, _| {
            let mut selection = paint.selection.borrow_mut();
            if let Some(segment) = selection.segments.get_mut(&(paint.row.clone(), block)) {
                segment.layout = Some(layout.clone());
            }
        }, |_, (), _, _| {}).absolute().size_0())
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if event.modifiers.alt {
                if let Some(table) = &down.table {
                    down.selection.borrow_mut().start_table(&down.row, table.block, table.cells.as_ref().clone(),
                        (table.row, table.column), "cell", event.modifiers.shift);
                }
            } else {
                use crate::packages::app_components::src::chat::SelectionActionBubble::{NativeTextPoint, text_boundary};
                let byte = hit_layout.index_for_position(event.position).unwrap_or_else(|index| index);
                down.selection.borrow_mut().start(NativeTextPoint { row: down.row.clone(), block,
                    byte: text_boundary(&text, byte) }, event.modifiers.shift, event.click_count);
            }
            down.selection.borrow_mut().pointer = Some(event.position);
            window.focus(&down.focus, cx);
            let _ = down.desktop.update(cx, |this, cx| {
                this.at_bottom = false;
                this.transcript.list.pause_following_tail();
                cx.notify();
            });
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            let mut selection = right.selection.borrow_mut();
            if let Some(table) = &right.table {
                if selection.table.as_ref().is_none_or(|selected| selected.row != right.row || selected.block != table.block) {
                    selection.start_table(&right.row, table.block, table.cells.as_ref().clone(), (table.row, table.column), "cell", false);
                }
            } else if selection.text().is_empty() {
                let _ = right_layout.index_for_position(event.position);
                return;
            }
            selection.pointer = Some(event.position);
            selection.finish();
            drop(selection);
            window.focus(&right.focus, cx);
            let _ = right.desktop.update(cx, |_, cx| cx.notify());
            cx.stop_propagation();
        }).into_any_element()
}

pub fn native_code_text(text: String, th: Theme, base: &TextStyle, size: f32, line_height: f32, color: Hsla) -> AnyElement {
    let mut style = base.clone();
    style.font_family = code_font_name().into();
    native_plain_text(text, th, &style, size, line_height, color)
}

pub fn native_plain_text(text: String, th: Theme, base: &TextStyle, size: f32, line_height: f32, color: Hsla) -> AnyElement {
    let mut style = base.clone();
    style.font_size = px(size).into();
    style.line_height = px(line_height).into();
    style.color = color;
    native_styled_text(text, &style, Vec::new(), Vec::new(), th)
}

thread_local! { static NATIVE_INLINE_FLOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
struct NativeInlineFlowGuard(bool);
impl Drop for NativeInlineFlowGuard { fn drop(&mut self) { NATIVE_INLINE_FLOW.with(|flow| flow.set(self.0)); } }

fn native_semantic_node(text: String, element: AnyElement) -> AnyElement {
    use crate::packages::app_components::src::chat::SelectionActionBubble::{NativeTextPoint, NativeTextSegment};
    let context = NATIVE_TEXT_ROW.with(|current| current.borrow().clone());
    let Some(context) = context else { return element; };
    let mut position = context.position.clone();
    let cursor = context.cursor.get(); context.cursor.set(cursor + 1); position.push(cursor);
    let mut selection = context.selection.borrow_mut();
    let block = selection.segment_id(&context.row, position);
    let generation = selection.generation;
    let selected = !selection.range_for(&context.row, block, &text).is_empty();
    selection.segments.insert((context.row.clone(), block), NativeTextSegment { text: text.clone(), layout: None, generation });
    if NATIVE_INLINE_FLOW.with(std::cell::Cell::get) { selection.inline_flows.insert((context.row.clone(), block), context.position.clone()); }
    else { selection.inline_flows.remove(&(context.row.clone(), block)); }
    drop(selection);
    let paint = context.clone();
    let down = context;
    div().id(SharedString::from(format!("semantic-text-{}-{block}", down.row))).relative().max_w_full()
        .when(selected, |element| element.bg(theme().accent_soft)).child(element)
        .child(canvas(move |bounds, _, _| { paint.selection.borrow_mut().semantic_bounds.insert((paint.row.clone(), block), bounds); }, |_, (), _, _| {}).absolute().size_full())
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            let mut selection = down.selection.borrow_mut();
            selection.start(NativeTextPoint { row: down.row.clone(), block, byte: 0 }, event.modifiers.shift, event.click_count);
            selection.head = Some(NativeTextPoint { row: down.row.clone(), block, byte: text.len() });
            selection.pointer = Some(event.position);
            drop(selection);
            window.focus(&down.focus, cx);
            let _ = down.desktop.update(cx, |_, cx| cx.notify());
            cx.stop_propagation();
        }).into_any_element()
}

fn native_math_node(id: impl Into<ElementId>, source: &str, display: bool, size: f32, dark: bool) -> AnyElement {
    let text = if display { format!("$$\n{source}\n$$") } else { format!("${source}$") };
    native_semantic_node(text, native_runtime::NativeMath::new(id, source, display, size, dark).into_any_element())
}

#[derive(Clone, Debug, PartialEq)]
enum NativeInlineFragment {
    Image { start: usize, end: usize, source: String, alt: String, title: Option<String> },
    Math { start: usize, end: usize, content: String },
}
impl NativeInlineFragment {
    fn range(&self) -> std::ops::Range<usize> { match self { Self::Image { start, end, .. } | Self::Math { start, end, .. } => *start..*end } }
}

fn native_attribute_text(text: &str) -> String {
    let mut output = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\\' && characters.peek().is_some_and(char::is_ascii_punctuation) {
            if let Some(character) = characters.next() { output.push(character); }
        } else if character == '&' {
            let remaining: String = characters.clone().take(32).collect();
            let decoded = remaining.split_once(';').and_then(|(body, _)| {
                if let Some(hex) = body.strip_prefix("#x").or_else(|| body.strip_prefix("#X")) { u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) }
                else if let Some(number) = body.strip_prefix('#') { number.parse::<u32>().ok().and_then(char::from_u32) }
                else { named_html_entity(body) }
            });
            if let Some(decoded) = decoded {
                output.push(decoded);
                for character in characters.by_ref() { if character == ';' { break; } }
            } else { output.push(character); }
        } else { output.push(character); }
    }
    output
}

fn native_image_suffix(text: &str, source_end: usize) -> Option<(usize, Option<String>)> {
    let mut cursor = source_end;
    if text.as_bytes().get(cursor) == Some(&b'>') { cursor += 1; }
    while text.as_bytes().get(cursor).is_some_and(u8::is_ascii_whitespace) { cursor += 1; }
    if text.as_bytes().get(cursor) == Some(&b')') { return Some((cursor + 1, None)); }
    let opening = *text.as_bytes().get(cursor)?;
    let closing = match opening { b'\'' | b'"' => opening, b'(' => b')', _ => return None };
    let start = cursor + 1;
    cursor = start;
    while cursor < text.len() {
        if text.as_bytes()[cursor] == b'\\' { cursor += 1; cursor += text[cursor..].chars().next()?.len_utf8(); continue; }
        if text.as_bytes()[cursor] == closing {
            let title = native_attribute_text(&text[start..cursor]);
            cursor += 1;
            while text.as_bytes().get(cursor).is_some_and(u8::is_ascii_whitespace) { cursor += 1; }
            return (text.as_bytes().get(cursor) == Some(&b')')).then_some((cursor + 1, Some(title)));
        }
        cursor += text[cursor..].chars().next()?.len_utf8();
    }
    None
}

fn native_image_tag(text: &str, start: usize) -> Option<(usize, String, Option<String>)> {
    let mut cursor = start + 4;
    let mut alt = String::new();
    let mut title = None;
    while cursor < text.len() {
        while text.as_bytes().get(cursor).is_some_and(u8::is_ascii_whitespace) { cursor += 1; }
        if text.as_bytes().get(cursor) == Some(&b'>') { return Some((cursor + 1, alt, title)); }
        if text.as_bytes().get(cursor..cursor + 2) == Some(b"/>") { return Some((cursor + 2, alt, title)); }
        let name_start = cursor;
        while text.as_bytes().get(cursor).is_some_and(|byte| !byte.is_ascii_whitespace() && !matches!(*byte, b'=' | b'>' | b'/')) { cursor += 1; }
        if cursor == name_start { return None; }
        let name = text[name_start..cursor].to_ascii_lowercase();
        while text.as_bytes().get(cursor).is_some_and(u8::is_ascii_whitespace) { cursor += 1; }
        if text.as_bytes().get(cursor) != Some(&b'=') { continue; }
        cursor += 1;
        while text.as_bytes().get(cursor).is_some_and(u8::is_ascii_whitespace) { cursor += 1; }
        let quote = text.as_bytes().get(cursor).copied().filter(|byte| matches!(*byte, b'\'' | b'"'));
        if quote.is_some() { cursor += 1; }
        let value_start = cursor;
        while let Some(byte) = text.as_bytes().get(cursor) {
            if quote.map_or_else(|| byte.is_ascii_whitespace() || *byte == b'>', |quote| *byte == quote) { break; }
            cursor += 1;
        }
        let value = native_attribute_text(&text[value_start..cursor]);
        if name == "alt" { alt = value; } else if name == "title" { title = Some(value); }
        if quote.is_some() { if text.as_bytes().get(cursor) != quote.as_ref() { return None; } cursor += 1; }
    }
    None
}

fn native_inline_fragments(text: &str) -> Vec<NativeInlineFragment> {
    let mut units = 0;
    let mut offsets = vec![0];
    for (index, character) in text.char_indices() {
        for _ in 0..character.len_utf16() { units += 1; offsets.push(index + character.len_utf8()); }
    }
    let mut code_spans = Vec::new();
    let mut cursor = 0;
    while cursor < text.len() {
        if text.as_bytes()[cursor] != b'`' { cursor += 1; continue; }
        let run = text[cursor..].bytes().take_while(|byte| *byte == b'`').count();
        let marker = "`".repeat(run);
        if let Some(close) = text[cursor + run..].find(&marker) { let end = cursor + run + close + run; code_spans.push(cursor..end); cursor = end; } else { cursor += run; }
    }
    let mut fragments = Vec::new();
    for image in crate::packages::app_markdown::src::lib::image_sources::image_sources(text) {
        let (Some(&source_start), Some(&source_end)) = (offsets.get(image.start), offsets.get(image.end)) else { continue; };
        let prefix = &text[..source_start];
        let markdown = prefix.rfind("!["); let html = prefix.to_ascii_lowercase().rfind("<img");
        let candidate = match (markdown, html) {
            (Some(start), html) if html.is_none_or(|html| start > html) => {
                let Some(label_end) = text[start + 2..source_start].find(']') else { continue; };
                let Some((end, title)) = native_image_suffix(text, source_end) else { continue; };
                (start, end, native_attribute_text(&text[start + 2..start + 2 + label_end]), title)
            }
            (_, Some(start)) => { let Some((end, alt, title)) = native_image_tag(text, start) else { continue; }; (start, end, alt, title) }
            _ => continue,
        };
        if candidate.1 <= source_end || code_spans.iter().any(|span| span.contains(&candidate.0)) { continue; }
        let escaped = text[..candidate.0].bytes().rev().take_while(|byte| *byte == b'\\').count() % 2 == 1;
        if !escaped { fragments.push(NativeInlineFragment::Image { start: candidate.0, end: candidate.1, source: native_attribute_text(&image.src), alt: candidate.2, title: candidate.3 }); }
    }
    let mut matcher = crate::packages::app_markdown::src::lib::inlineMath::create_inline_math_matcher(text);
    let mut position = 0; let mut previous = -1;
    while position < units {
        if let Some(found) = matcher.call(position, previous) {
            if let (Some(&start), Some(&end)) = (offsets.get(position), offsets.get(found.end)) {
                if !fragments.iter().any(|fragment| fragment.range().contains(&start)) { fragments.push(NativeInlineFragment::Math { start, end, content: found.content }); }
            }
            position = found.end; previous = position as isize;
        } else { position += 1; }
    }
    fragments.sort_by_key(|fragment| fragment.range().start);
    fragments
}

#[derive(IntoElement)]
struct NativeRichInline {
    id: ElementId, text: String, fragments: Vec<NativeInlineFragment>, th: Theme, base: TextStyle,
    size: f32, line_height: f32, color: Hsla, weight: Option<FontWeight>, context: Option<NativeTextRowContext>,
}

impl RenderOnce for NativeRichInline {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let previous = NATIVE_TEXT_ROW.with(|current| current.replace(self.context.clone())); let _guard = NativeTextRowGuard(previous);
        let _flow = NativeInlineFlowGuard(NATIVE_INLINE_FLOW.with(|flow| flow.replace(true)));
        if let Some(context) = &self.context { context.selection.borrow_mut().begin_rendered_branch(&context.row, &context.position); }
        let mut root = div().id(self.id).flex().flex_wrap().items_start().min_w_0().max_w_full();
        let mut position = 0;
        for (index, fragment) in self.fragments.iter().enumerate() {
            let range = fragment.range(); if range.start < position { continue; }
            if position < range.start { root = root.child(md_inline_plain(&self.text[position..range.start], self.th, &self.base, self.size, self.line_height, self.color, self.weight)); }
            match fragment {
                NativeInlineFragment::Math { content, .. } => {
                    root = root.child(native_math_node(("inline-math", index), content, false, self.size * ui_font_scale_factor(), self.th.bg.l < 0.5));
                }
                NativeInlineFragment::Image { source, alt, title, .. } => {
                    let context = self.context.as_ref();
                    let desktop = context.and_then(|context| context.desktop.upgrade());
                    let origin = desktop.as_ref().map(|desktop| desktop.read(cx).transcript_media_origin());
                    let scope = format!("{}:{}:{}", origin.as_ref().map(AttachmentOrigin::scope_key).unwrap_or_default(), context.map(|context| context.row.as_str()).unwrap_or("markdown"), context.map(|context| format!("{:?}", context.position)).unwrap_or_default());
                    let session = origin.as_ref().and_then(|origin| origin.session_id.clone());
                    let workspace = origin.as_ref().map(|origin| origin.workspace_root.clone()).unwrap_or_else(workspace_root);
                    let mut image = crate::packages::app_markdown::src::MarkdownImage::NativeMarkdownImage::new(("inline-image", index),
                        crate::packages::app_markdown::src::MarkdownImage::Props { src: source.clone(), alt: Some(alt.clone()), title: title.clone() }, scope, &self.text, session, workspace).origin(origin.clone());
                    if let Some(desktop) = desktop {
                        let desktop = desktop.downgrade();
                        image = image.on_open(move |path, _, cx| { let _ = desktop.update(cx, |desktop, cx| {
                            if origin.as_ref().is_some_and(|origin| !desktop.transcript_media_origin().accepts(origin)) { return; }
                            desktop.media_viewer = Some((vec![path.to_string()], 0)); desktop.media_ctx_menu = None; cx.notify();
                        }); });
                    }
                    root = root.child(native_semantic_node(alt.clone(), image.into_any_element()));
                }
            }
            position = range.end;
        }
        if position < self.text.len() { root = root.child(md_inline_plain(&self.text[position..], self.th, &self.base, self.size, self.line_height, self.color, self.weight)); }
        if let Some(context) = &self.context { context.selection.borrow_mut().retain_rendered_branch(&context.row, &context.position); }
        root
    }
}

pub fn md_inline(text: &str, th: Theme, base: &TextStyle, size: f32, lh: f32, color: Hsla, weight: Option<FontWeight>) -> AnyElement {
    let fragments = native_inline_fragments(text);
    if fragments.is_empty() { return md_inline_plain(text, th, base, size, lh, color, weight); }
    let context = NATIVE_TEXT_ROW.with(|current| current.borrow().as_ref().map(NativeTextRowContext::branch));
    if let Some(context) = &context { context.selection.borrow_mut().defer_branch(&context.row, context.position.clone()); }
    let id = SharedString::from(format!("inline-rich:{}:{:?}", context.as_ref().map(|context| context.row.as_str()).unwrap_or("markdown"), context.as_ref().map(|context| &context.position)));
    NativeRichInline { id: id.into(), text: text.into(), fragments, th, base: base.clone(), size, line_height: lh, color, weight, context }.into_any_element()
}

fn md_inline_plain(
    text: &str,
    th: Theme,
    base: &TextStyle,
    size: f32,
    lh: f32,
    color: Hsla,
    weight: Option<FontWeight>,
) -> AnyElement {
    let fs = ui_font_scale_factor();
    let size = size * fs;
    let lh = lh * fs;
    let (clean, highlights, overrides) = parse_inline(text, th);
    let mut style = base.clone();
    style.color = color;
    style.font_size = px(size).into();
    style.line_height = px(lh).into();
    if let Some(w) = weight {
        style.font_weight = w;
    }
    let styled = native_styled_text(clean, &style, highlights, overrides, th);
    let mut d = div()
        .text_size(px(size))
        .line_height(px(lh))
        .text_color(color)
        .child(styled);
    if let Some(f) = transcript_font_name() {
        d = d.font_family(f);
    }
    if let Some(w) = weight {
        d = d.font_weight(w);
    }
    d.into_any_element()
}

pub fn tool_structured_el(line: &TurnLine, key: &str, th: Theme) -> Option<AnyElement> {
    let input: Value = serde_json::from_str(&line.tool_input_json).ok()?;
    let pick = |fields: &[&str]| -> String {
        for f in fields {
            if let Some(s) = input.get(*f).and_then(Value::as_str) {
                if !s.is_empty() {
                    return s.to_string();
                }
            }
        }
        String::new()
    };
    let block = |inner: gpui_kit::Div| inner.into_any_element();
    match key {
        "bash" => {
            let command = pick(&["command", "cmd"]);
            if command.is_empty() {
                return None;
            }
            let description = pick(&["description"]);
            let mut col = div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .font_family(code_font_name())
                                .font_weight(FontWeight::BOLD)
                                .text_color(th.accent)
                                .child("$"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.))
                                .line_height(px(19.))
                                .font_family(code_font_name())
                                .text_color(th.text)
                                .child(command),
                        ),
                );
            if !description.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(description),
                );
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(col),
            ))
        }
        "edit" => {
            let path = pick(&["path", "file_path", "filename"]);
            let old_string = pick(&["old_string", "oldString"]);
            let new_string = pick(&["new_string", "newString"]);
            if path.is_empty() && old_string.is_empty() && new_string.is_empty() {
                return None;
            }
            let mut col = div().flex().flex_col().gap(px(4.));
            if !path.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .font_family(code_font_name())
                        .text_color(th.muted)
                        .child(path),
                );
            }
            let diff_row = |prefix: &'static str, text: String, bg: Hsla, fg: Hsla| {
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(6.))
                    .rounded(px(4.))
                    .bg(bg)
                    .px(px(6.))
                    .py(px(2.))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .font_family(code_font_name())
                            .text_color(fg)
                            .child(prefix),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .font_family(code_font_name())
                            .text_color(th.text)
                            .child(text),
                    )
            };
            for l in old_string.lines() {
                col = col.child(diff_row("−", l.to_string(), th.danger_soft, th.danger));
            }
            for l in new_string.lines() {
                col = col.child(diff_row("+", l.to_string(), th.success_soft, th.success));
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(col),
            ))
        }
        "write" => {
            let path = pick(&["path", "file_path", "filename"]);
            let content = pick(&["content", "text"]);
            if path.is_empty() && content.is_empty() {
                return None;
            }
            let mut col = div().flex().flex_col().gap(px(4.));
            if !path.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .font_family(code_font_name())
                        .text_color(th.muted)
                        .child(path),
                );
            }
            for l in content.lines().take(80) {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .font_family(code_font_name())
                        .text_color(th.text)
                        .child(l.to_string()),
                );
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(col),
            ))
        }
        "read" => {
            let path = pick(&["path", "file_path", "filename"]);
            if path.is_empty() {
                return None;
            }
            let offset = input.get("offset").and_then(Value::as_i64);
            let limit = input.get("limit").and_then(Value::as_i64);
            let header = match (offset, limit) {
                (Some(o), Some(l)) => format!("{path} · L{o}+{l}"),
                (Some(o), None) => format!("{path} · L{o}"),
                (None, Some(l)) => format!("{path} · {l} lines"),
                (None, None) => path,
            };
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_family(code_font_name())
                            .text_color(th.muted)
                            .child(header),
                    ),
            ))
        }
        "grep" | "search" => {
            let pattern = pick(&["pattern", "query"]);
            if pattern.is_empty() {
                return None;
            }
            let scope = pick(&["path", "include", "glob"]);
            let mut col = div().flex().flex_col().gap(px(4.));
            col = col.child(
                div()
                    .text_size(px(13.))
                    .font_family(code_font_name())
                    .text_color(th.text)
                    .child(pattern),
            );
            if !scope.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .font_family(code_font_name())
                        .text_color(th.muted)
                        .child(scope),
                );
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(col),
            ))
        }
        "glob" | "ls" => {
            let pattern = pick(&["pattern", "path", "file_path"]);
            if pattern.is_empty() {
                return None;
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_family(code_font_name())
                            .text_color(th.muted)
                            .child(pattern),
                    ),
            ))
        }
        "webfetch" | "web_fetch" => {
            let url = pick(&["url", "href"]);
            if url.is_empty() {
                return None;
            }
            let prompt = pick(&["prompt", "question"]);
            let mut col = div().flex().flex_col().gap(px(4.));
            col = col.child(
                div()
                    .text_size(px(12.))
                    .font_family(code_font_name())
                    .text_color(th.link)
                    .child(url),
            );
            if !prompt.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(prompt.lines().next().unwrap_or("").to_string()),
                );
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(col),
            ))
        }
        "todo" => {
            let items = input
                .get("todos")
                .or_else(|| input.get("items"))
                .or_else(|| input.get("tasks"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if items.is_empty() {
                return None;
            }
            let mut col = div().flex().flex_col().gap(px(3.));
            for item in items.iter().take(12) {
                let text = pick_str_pub(item, &["content", "text", "title"]);
                if text.is_empty() {
                    continue;
                }
                let status = pick_str_pub(item, &["status", "state"]);
                let (glyph, color) = match status.as_str() {
                    "completed" | "done" | "complete" => ("☑", th.muted),
                    "in_progress" | "running" | "active" => ("◐", th.accent),
                    _ => ("○", th.muted),
                };
                col = col.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .text_color(color)
                                .child(glyph),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.))
                                .text_color(th.text)
                                .child(text),
                        ),
                );
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(col),
            ))
        }
        "task" => {
            let description = pick(&["description", "title"]);
            let agent_type = pick(&["subagent_type", "agent_type", "type"]);
            let prompt = pick(&["prompt"]);
            let heading = if !description.is_empty() {
                description
            } else {
                agent_type.clone()
            };
            if heading.is_empty() && prompt.is_empty() {
                return None;
            }
            let mut col = div().flex().flex_col().gap(px(4.));
            if !heading.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.text)
                        .child(if agent_type.is_empty() || agent_type == heading {
                            heading.clone()
                        } else {
                            format!("{heading} · {agent_type}")
                        }),
                );
            }
            for l in prompt.lines().take(3) {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(l.to_string()),
                );
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(col),
            ))
        }
        "skill" => {
            let name = pick(&["name", "skill", "id"]);
            if name.is_empty() {
                return None;
            }
            let args = pick(&["args", "arguments"]);
            let mut col = div().flex().flex_col().gap(px(2.));
            col = col.child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.text)
                    .child(name),
            );
            if !args.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .font_family(code_font_name())
                        .text_color(th.muted)
                        .child(args),
                );
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(col),
            ))
        }
        "multiedit" => {
            let edits = input
                .get("edits")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if edits.is_empty() {
                return None;
            }
            let diff_row = |prefix: &'static str, text: String, bg: Hsla, fg: Hsla| {
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(6.))
                    .rounded(px(4.))
                    .bg(bg)
                    .px(px(6.))
                    .py(px(2.))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .font_family(code_font_name())
                            .text_color(fg)
                            .child(prefix),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .font_family(code_font_name())
                            .text_color(th.text)
                            .child(text),
                    )
            };
            let mut col = div().flex().flex_col().gap(px(6.));
            for edit in edits.iter().take(3) {
                let path = pick_str_pub(edit, &["path", "file_path", "filename"]);
                if !path.is_empty() {
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .font_family(code_font_name())
                            .text_color(th.muted)
                            .child(path),
                    );
                }
                let old_string = pick_str_pub(edit, &["old_string", "oldString"]);
                let new_string = pick_str_pub(edit, &["new_string", "newString"]);
                for l in old_string.lines().take(20) {
                    col = col.child(diff_row("−", l.to_string(), th.danger_soft, th.danger));
                }
                for l in new_string.lines().take(20) {
                    col = col.child(diff_row("+", l.to_string(), th.success_soft, th.success));
                }
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(col),
            ))
        }
        "croncreate" | "croncreateonce" => {
            let cron = pick(&["cron", "schedule", "expression"]);
            let prompt = pick(&["prompt", "message", "text"]);
            if cron.is_empty() && prompt.is_empty() {
                return None;
            }
            let first = prompt.lines().next().unwrap_or("").to_string();
            let header = if cron.is_empty() {
                first
            } else if first.is_empty() {
                cron
            } else {
                format!("{cron} · {first}")
            };
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_family(code_font_name())
                            .text_color(th.muted)
                            .child(header),
                    ),
            ))
        }
        "crondelete" => {
            let id = pick(&["id", "task_id", "taskId"]);
            if id.is_empty() {
                return None;
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_family(code_font_name())
                            .text_color(th.muted)
                            .child(id),
                    ),
            ))
        }
        "waitfor" => {
            let desc = pick(&["description", "condition", "prompt", "message"]);
            let timeout = input
                .get("timeout_seconds")
                .or_else(|| input.get("timeout"))
                .and_then(Value::as_i64);
            if desc.is_empty() && timeout.is_none() {
                return None;
            }
            let header = match timeout {
                Some(t) if desc.is_empty() => format!("⏳ {t}s"),
                Some(t) => format!("{desc} · {t}s"),
                None => desc,
            };
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(header),
                    ),
            ))
        }
        "taskoutput" | "taskstop" => {
            let id = pick(&["task_id", "taskId", "id"]);
            if id.is_empty() {
                return None;
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_family(code_font_name())
                            .text_color(th.muted)
                            .child(id),
                    ),
            ))
        }
        "selecttools" => {
            let list_text = |field: &str| -> String {
                input
                    .get(field)
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default()
            };
            let enable = list_text("enable");
            let disable = list_text("disable");
            let tools = list_text("tools");
            let mut lines: Vec<String> = Vec::new();
            if !enable.is_empty() {
                lines.push(tr_fmt_named(initial_locale(), "启用: {enable}", &[("enable", (enable).to_string())]));
            }
            if !disable.is_empty() {
                lines.push(tr_fmt_named(initial_locale(), "停用: {disable}", &[("disable", (disable).to_string())]));
            }
            if !tools.is_empty() {
                lines.push(tools);
            }
            if lines.is_empty() {
                return None;
            }
            let mut col = div().flex().flex_col().gap(px(2.));
            for l in lines {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .font_family(code_font_name())
                        .text_color(th.muted)
                        .child(l),
                );
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(col),
            ))
        }
        "notifyuser" => {
            let message = pick(&["message", "text", "title"]);
            if message.is_empty() {
                return None;
            }
            Some(block(
                div()
                    .w_full()
                    .border_l(px(2.))
                    .border_color(th.accent)
                    .bg(th.accent_soft)
                    .rounded(px(6.))
                    .px(px(10.))
                    .py(px(8.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .text_color(th.text)
                            .child(message),
                    ),
            ))
        }
        "creategoal" => {
            let objective = pick(&["objective", "goal", "text"]);
            if objective.is_empty() {
                return None;
            }
            let criterion = pick(&["completion_criterion", "completionCriterion"]);
            let mut col = div().flex().flex_col().gap(px(4.));
            col = col.child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.text)
                    .child(objective),
            );
            if !criterion.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(criterion),
                );
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(col),
            ))
        }
        "updategoal" => {
            let status = pick(&["status"]);
            let objective = pick(&["objective"]);
            if status.is_empty() && objective.is_empty() {
                return None;
            }
            let header = if objective.is_empty() {
                status
            } else if status.is_empty() {
                objective
            } else {
                format!("{status} · {objective}")
            };
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(header),
                    ),
            ))
        }
        _ if key.starts_with("browser") => {
            let action = pick(&["action", "op", "operation"]);
            let url = pick(&["url", "href"]);
            let title = pick(&["title", "name"]);
            let mut parts: Vec<String> = Vec::new();
            if !action.is_empty() {
                parts.push(action);
            }
            if !url.is_empty() {
                parts.push(url);
            } else if !title.is_empty() {
                parts.push(title);
            }
            if parts.is_empty() {
                return None;
            }
            Some(block(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_family(code_font_name())
                            .text_color(th.muted)
                            .child(parts.join(" · ")),
                    ),
            ))
        }
        _ => None,
    }
}

pub fn pick_str_pub(obj: &Value, fields: &[&str]) -> String {
    for f in fields {
        if let Some(s) = obj.get(*f).and_then(Value::as_str) {
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    String::new()
}

pub fn mermaid_enabled() -> bool {
    read_local_json_for_init()
        .get("mermaid")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

pub fn render_mermaid_block(source: &str, th: Theme) -> Option<AnyElement> {
    fn skip_ws(s: &str, mut pos: usize) -> usize {
        let bytes = s.as_bytes();
        while pos < bytes.len() && (bytes[pos] as char).is_whitespace() {
            pos += 1;
        }
        pos
    }
    fn parse_node(s: &str, mut pos: usize) -> Option<(String, Option<String>, usize)> {
        pos = skip_ws(s, pos);
        let bytes = s.as_bytes();
        let start = pos;
        while pos < bytes.len()
            && ((bytes[pos] as char).is_ascii_alphanumeric() || bytes[pos] == b'_' || bytes[pos] == b'-')
        {
            pos += 1;
        }
        if pos == start {
            return None;
        }
        let id = &s[start..pos];
        let mut label: Option<String> = None;
        let rest = s[pos..].trim_start();
        let rest_off = s.len() - rest.len();
        for (open, close) in [
            ("((", "))"),
            ("[\"", "\"]"),
            ("[", "]"),
            ("(", ")"),
            ("{", "}"),
            ("\"", "\""),
        ] {
            if let Some(inner) = rest.strip_prefix(open) {
                if let Some(end) = inner.find(close) {
                    label = Some(inner[..end].trim().trim_matches('"').to_string());
                    pos = rest_off + open.len() + end + close.len();
                    break;
                }
            }
        }
        Some((id.to_string(), label, pos))
    }
    #[derive(Clone)]
    struct MNode {
        id: String,
        label: String,
    }
    let mut nodes: Vec<MNode> = Vec::new();
    let mut edges: Vec<(String, String, Option<String>)> = Vec::new();
    let ensure_node = |nodes: &mut Vec<MNode>, id: &str, label: Option<String>| {
        if let Some(existing) = nodes.iter_mut().find(|n| n.id == id) {
            if let Some(l) = label {
                if !l.is_empty() && existing.label == existing.id {
                    existing.label = l;
                }
            }
        } else {
            nodes.push(MNode {
                id: id.to_string(),
                label: label.filter(|l| !l.is_empty()).unwrap_or_else(|| id.to_string()),
            });
        }
    };
    let mut direction = "TD".to_string();
    for raw_line in source.lines() {
        for stmt in raw_line.split(';') {
            let line = stmt.trim();
            if line.is_empty() {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            if lower.starts_with("flowchart") || lower.starts_with("graph") {
                let mut parts = line.split_whitespace();
                let _ = parts.next();
                if let Some(d) = parts.next() {
                    direction = d.to_ascii_uppercase();
                }
                continue;
            }
            if lower.starts_with("subgraph") || lower == "end" {
                continue;
            }
            let mut pos = 0usize;
            let Some((mut prev_id, prev_label, next_pos)) = parse_node(line, pos) else {
                continue;
            };
            ensure_node(&mut nodes, &prev_id, prev_label);
            pos = next_pos;
            loop {
                pos = skip_ws(line, pos);
                if pos >= line.len() {
                    break;
                }
                let rest = &line[pos..];
                let (op_len, labelled) = if rest.starts_with("-.->") {
                    (4, false)
                } else if rest.starts_with("-->") || rest.starts_with("==>") {
                    (3, false)
                } else if rest.starts_with("---") {
                    (3, false)
                } else if rest.starts_with("--") {
                    (2, true)
                } else if rest.starts_with("==") {
                    (2, true)
                } else {
                    break;
                };
                pos += op_len;
                let mut edge_label: Option<String> = None;
                if labelled {
                    let tail = &line[pos..];
                    let end = tail.find("-->").or_else(|| tail.find("==>"));
                    match end {
                        Some(e) => {
                            let text = tail[..e].trim().trim_start_matches('-').trim();
                            if !text.is_empty() {
                                edge_label = Some(text.to_string());
                            }
                            pos += e + 3;
                        }
                        None => break,
                    }
                } else {
                    let tail = line[pos..].trim_start();
                    if let Some(inner) = tail.strip_prefix('|') {
                        if let Some(end) = inner.find('|') {
                            edge_label = Some(inner[..end].trim().to_string());
                            pos = line.len() - tail.len() + 1 + end + 1;
                        }
                    }
                }
                let Some((next_id, next_label, next_pos2)) = parse_node(line, pos) else {
                    break;
                };
                ensure_node(&mut nodes, &next_id, next_label);
                edges.push((prev_id.clone(), next_id.clone(), edge_label));
                prev_id = next_id;
                pos = next_pos2;
            }
        }
    }
    if nodes.is_empty() {
        return None;
    }
    let idx_of = |id: &str| nodes.iter().position(|n| n.id == id).unwrap_or(0);
    let mut level: Vec<usize> = vec![0; nodes.len()];
    for _ in 0..nodes.len() {
        let mut changed = false;
        for (a, b, _) in &edges {
            let (ia, ib) = (idx_of(a), idx_of(b));
            if ia != ib && level[ib] < level[ia] + 1 {
                level[ib] = level[ia] + 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let max_level = level.iter().copied().max().unwrap_or(0);
    let mut levels: Vec<Vec<MNode>> = vec![Vec::new(); max_level + 1];
    for (i, node) in nodes.iter().enumerate() {
        levels[level[i]].push(node.clone());
    }
    let horizontal = direction == "LR" || direction == "RL";
    let reversed = direction == "BT" || direction == "RL";
    let make_box = |label: &str| {
        div()
            .flex_none()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(8.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.sidebar_bg)
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(th.text)
                    .child(label.to_string()),
            )
    };
    let edge_labels_between = |from_level: usize, to_level: usize| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (a, b, label) in &edges {
            if level[idx_of(a)] == from_level
                && level[idx_of(b)] == to_level
                && a != b
            {
                if let Some(l) = label {
                    if !l.is_empty() && !out.contains(l) {
                        out.push(l.clone());
                    }
                }
            }
        }
        out
    };
    let container = div()
        .w_full()
        .rounded(px(12.))
        .border(px(1.))
        .border_color(th.line)
        .px(px(12.))
        .py(px(10.));
    if horizontal {
        let mut order: Vec<usize> = (0..=max_level).collect();
        if reversed {
            order.reverse();
        }
        let mut row = div().flex().flex_row().items_center().justify_center().gap(px(4.));
        for (oi, li) in order.iter().enumerate() {
            if oi > 0 {
                let prev = order[oi - 1];
                let labels = edge_labels_between(prev, *li);
                let mut conn = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(2.))
                    .flex_none();
                if !labels.is_empty() {
                    conn = conn.child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(labels.join(" · ")),
                    );
                }
                conn = conn.child(div().h(px(2.)).w(px(16.)).bg(th.line_strong));
                row = row.child(conn);
            }
            let mut col = div().flex().flex_col().items_center().gap(px(8.));
            for node in &levels[*li] {
                col = col.child(make_box(&node.label));
            }
            row = row.child(col);
        }
        Some(container.child(row).into_any_element())
    } else {
        let mut order: Vec<usize> = (0..=max_level).collect();
        if reversed {
            order.reverse();
        }
        let mut col = div().flex().flex_col().items_center().gap(px(4.));
        for (oi, li) in order.iter().enumerate() {
            if oi > 0 {
                let prev = order[oi - 1];
                let labels = edge_labels_between(prev, *li);
                let mut conn = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.));
                if !labels.is_empty() {
                    conn = conn.child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(labels.join(" · ")),
                    );
                }
                conn = conn.child(div().w(px(2.)).h(px(14.)).bg(th.line_strong));
                col = col.child(conn);
            }
            let mut row = div().flex().flex_row().justify_center().gap(px(10.));
            for node in &levels[*li] {
                row = row.child(make_box(&node.label));
            }
            col = col.child(row);
        }
        Some(container.child(col).into_any_element())
    }
}

pub fn markdown_classify_link(
    href: &str,
    can_open_file: bool,
) -> (
    crate::packages::app_markdown::src::lib::streaming_link_guard::StreamingLinkAction,
    Option<String>,
    bool,
) {
    let action = crate::packages::app_markdown::src::lib::streaming_link_guard::streaming_link_action(
        href,
        can_open_file,
    );
    let preview_path = crate::packages::app_markdown::src::lib::local_html_links::local_file_preview_path(href);
    let rel_candidate = crate::packages::app_markdown::src::lib::filePathLinks::isRelativeLinkCandidate(href);
    (action, preview_path, rel_candidate)
}

pub fn markdown_render_diagnostics(text: &str) -> (usize, usize, usize, usize, bool, String, Value) {
    let fences = crate::packages::app_markdown::src::lib::code_preview::markdown_fence_sources(text);
    let tables = crate::packages::app_markdown::src::lib::tableSource::markdown_table_sources(text);
    let images = crate::packages::app_markdown::src::lib::image_sources::image_sources(text);
    let mut math_matcher = crate::packages::app_markdown::src::lib::inlineMath::create_inline_math_matcher(text);
    let mut math_matches = 0usize;
    let mut pos = 0usize;
    let mut prev_end = -1isize;
    let max_pos = text.encode_utf16().count();
    while pos < max_pos {
        if let Some(m) = math_matcher.call(pos, prev_end) {
            math_matches += 1;
            prev_end = m.end as isize;
            pos = m.end.max(pos + 1);
        } else {
            pos += 1;
        }
    }
    let workers_ready = crate::packages::app_markdown::src::lib::markdownWorkers::markdown_workers_initialized();
    let marker_w = crate::packages::app_markdown::src::lib::list_marker_width::list_marker_width(1, &[], false);
    let theme_def = crate::packages::app_markdown::src::lib::codeTheme::markdown_code_theme_definition("default");
    (fences.len(), tables.len(), images.len(), math_matches, workers_ready, marker_w, theme_def)
}

pub fn markdown_table_wide_transition(
    host: &mut dyn crate::packages::app_markdown::src::lib::tableWide::TableWideDom,
) -> f64 {
    crate::packages::app_markdown::src::lib::tableWide::table_width_transition_ms(host)
}

fn native_markdown_table(cells: Vec<Vec<String>>, th: Theme, base: &TextStyle) -> AnyElement {
    let context = NATIVE_TEXT_ROW.with(|current| current.borrow().clone());
    let table_context = context.as_ref().map(NativeTextRowContext::branch);
    let table_block = table_context.as_ref().map(|context| {
        let mut position = context.position.clone(); position.push(usize::MAX);
        context.selection.borrow_mut().register_table(&context.row, position)
    }).unwrap_or(0);
    let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
    let plain_cells: Vec<Vec<String>> = cells.iter().map(|row| row.iter().map(|cell| parse_inline(cell, th).0).collect()).collect();
    if let Some(context) = &context {
        let mut selection = context.selection.borrow_mut();
        if let Some(table) = &mut selection.table {
            if table.row == context.row && table.block == table_block {
                table.cells = plain_cells.clone();
                let rows = table.cells.len();
                table.state.selected.retain(|key| {
                    crate::packages::app_markdown::src::lib::tableSelection::table_selection_logic::parse_point(key)
                        .is_some_and(|(row, column)| row < rows && column < columns)
                });
                table.state.sync_visual_state();
            }
        }
    }
    let plain_cells = std::rc::Rc::new(plain_cells);
    let cells = std::rc::Rc::new(cells);
    let mut table = div().flex().flex_col().min_w_full();
    for (row, values) in cells.iter().enumerate() {
        let mut row_el = div().flex().flex_row().min_w_full().border_b_1().border_color(th.line)
            .when(row == 0, |d| d.bg(th.surface));
        for column in 0..columns {
            let value = values.get(column).map(String::as_str).unwrap_or_default();
            let selected = context.as_ref().is_some_and(|context| {
                let selection = context.selection.borrow();
                selection.table.as_ref().is_some_and(|table| table.row == context.row && table.block == table_block
                    && table.state.selected.contains(&format!("{row}:{column}")))
            });
            let previous = NATIVE_TEXT_ROW.with(|current| {
                let mut next = table_context.clone();
                if let Some(context) = &mut next {
                    context.position.extend([row, column]);
                    context.cursor = Default::default();
                    context.table = Some(NativeTableCellContext { block: table_block, cells: plain_cells.clone(), row, column });
                }
                current.replace(next)
            });
            let text = {
                let _guard = NativeTextRowGuard(previous);
                md_inline(value, th, base, 13., 20., th.text, (row == 0).then_some(FontWeight::SEMIBOLD))
            };
            let mut cell = div().id(SharedString::from(format!("table-cell-{}-{table_block}-{row}-{column}", context.as_ref().map(|context| context.row.as_str()).unwrap_or_default())))
                .relative().min_w(px(120.)).flex_1().px(px(8.)).py(px(6.))
                .border_r_1().border_color(th.line).when(selected, |d| d.bg(th.accent_soft)).child(text);
            if let Some(context) = &context {
                let paint = context.clone();
                let click = context.clone();
                let right = context.clone();
                let data = plain_cells.clone();
                let right_data = data.clone();
                cell = cell.child(canvas(move |bounds, _, _| {
                    paint.selection.borrow_mut().table_cells.insert((paint.row.clone(), table_block, row, column), bounds);
                }, |_, (), _, _| {}).absolute().inset_0())
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    click.selection.borrow_mut().start_table(&click.row, table_block, data.as_ref().clone(), (row, column), "cell", event.modifiers.shift);
                    click.selection.borrow_mut().pointer = Some(event.position);
                    window.focus(&click.focus, cx);
                    let _ = click.desktop.update(cx, |this, cx| { this.at_bottom = false; this.transcript.list.pause_following_tail(); cx.notify(); });
                    cx.stop_propagation();
                }).on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    let mut selection = right.selection.borrow_mut();
                    if selection.table.as_ref().is_none_or(|table| table.row != right.row || table.block != table_block) {
                        selection.start_table(&right.row, table_block, right_data.as_ref().clone(), (row, column), "cell", false);
                    }
                    selection.pointer = Some(event.position);
                    selection.finish();
                    drop(selection);
                    window.focus(&right.focus, cx);
                    let _ = right.desktop.update(cx, |_, cx| cx.notify());
                    cx.stop_propagation();
                });
                if row == 0 {
                    let header = context.clone();
                    let data = plain_cells.clone();
                    cell = cell.child(div().id(SharedString::from(format!("table-column-{}-{table_block}-{column}", context.row)))
                        .absolute().right(px(2.)).top(px(2.)).px(px(3.)).cursor_pointer()
                        .text_size(px(10.)).text_color(th.muted).child("▾")
                        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                            header.selection.borrow_mut().start_table(&header.row, table_block, data.as_ref().clone(), (row, column), "column", event.modifiers.shift);
                            header.selection.borrow_mut().pointer = Some(event.position);
                            window.focus(&header.focus, cx);
                            let _ = header.desktop.update(cx, |_, cx| cx.notify());
                            cx.stop_propagation();
                        }));
                }
            }
            row_el = row_el.child(cell);
        }
        table = table.child(row_el);
    }
    div().id(SharedString::from(format!("markdown-table-{}-{table_block}", context.map(|c| c.row).unwrap_or_default())))
        .w_full().overflow_x_scroll().border_1().border_color(th.line).rounded(px(6.)).child(table).into_any_element()
}

#[derive(Default)]
struct NativeCodeState {
    wrap: bool,
    numbers: bool,
    preview: bool,
    copied: bool,
    reset_copy: Option<Task<()>>,
    highlight_key: Option<(String, String, bool)>,
    tokens: Option<Vec<Vec<native_runtime::NativeSyntaxToken>>>,
    highlight_error: Option<String>,
    highlight_task: Option<Task<()>>,
}

#[derive(IntoElement)]
struct NativeCodeBlock {
    id: ElementId,
    source: String,
    language: String,
    th: Theme,
    base: TextStyle,
    text_context: Option<NativeTextRowContext>,
}

impl NativeCodeBlock {
    fn new(index: usize, source: String, language: String, th: Theme, base: &TextStyle) -> Self {
        let context = NATIVE_TEXT_ROW.with(|current| current.borrow().as_ref().map(NativeTextRowContext::branch));
        let row = context.as_ref().map(|context| context.row.as_str()).unwrap_or("markdown");
        let position = context.as_ref().map(|context| context.position.clone()).unwrap_or_default();
        if let Some(context) = &context { context.selection.borrow_mut().defer_branch(&context.row, context.position.clone()); }
        Self { id: SharedString::from(format!("code-block:{row}:{position:?}:{index}")).into(), source, language, th, base: base.clone(),
            text_context: context }
    }
}

impl RenderOnce for NativeCodeBlock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Icon, ScrollArea, Tooltip};
        let runtime = native_runtime::initialize_syntax_runtime(window, cx);
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| NativeCodeState::default());
        let key = (self.source.clone(), self.language.clone(), self.th.bg.l < 0.5);
        state.update(cx, |state, cx| {
            if state.highlight_key.as_ref() == Some(&key) { return; }
            state.highlight_key = Some(key); state.tokens = None; state.highlight_error = runtime.err();
            if state.highlight_task.is_some() || state.highlight_error.is_some() { return; }
            state.highlight_task = Some(cx.spawn(async move |weak, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(200)).await;
                    let Some(key) = weak.update(cx, |state, _| state.highlight_key.clone()).ok().flatten() else { break; };
                    let work = key.clone();
                    let result = cx.background_executor().spawn(async move {
                        native_runtime::syntax_tokens(&work.0, &work.1, if work.2 { "github-dark" } else { "github-light" })
                    }).await;
                    let finished = weak.update(cx, |state, cx| {
                        if state.highlight_key.as_ref() != Some(&key) { return false; }
                        match result { Ok(tokens) => state.tokens = Some(tokens), Err(error) => state.highlight_error = Some(error) }
                        state.highlight_task = None;
                        cx.notify();
                        true
                    }).unwrap_or(true);
                    if finished { break; }
                }
            }));
        });
        let native = state.read(cx);
        let (wrap, numbers, preview, copied) = (native.wrap, native.numbers, native.preview, native.copied);
        let tokens = native.tokens.clone();
        let highlight_error = native.highlight_error.clone();
        let th = self.th;
        let fs = ui_font_scale_factor();
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let toggle_wrap = state.downgrade();
        let toggle_numbers = state.downgrade();
        let copy = state.downgrade();
        let toggle_preview = state.downgrade();
        let copy_source = self.source.clone();
        let wrap_label = t(locale, if wrap { "conversation.unwrapCode" } else { "conversation.wrapCode" }).to_string();
        let nums_label = t(locale, if numbers { "conversation.hideLineNumbers" } else { "conversation.showLineNumbers" }).to_string();
        let copy_label = t(locale, if copied { "filePreview.copied" } else { "filePreview.copyCode" }).to_string();
        let action = |id: &'static str, icon: &str, label: &str, selected: bool, handler: Button::ActionCallback| {
            let child = Button::NativeButton::new(id, Button::Props { variant: if selected { "secondary".into() } else { "ghost".into() }, size: "xs".into(), ..Default::default() },
                Icon::native_icon(icon, 14., th.muted).unwrap_or_else(|| div().into_any_element())).label(label).selected(selected)
                .on_click(move |window, cx| handler(window, cx));
            let target = format!("code-action:{:?}:{id}", self.id);
            Tooltip::NativeTooltip::new((ElementId::from("tip"), id), Tooltip::Props { text: Value::String(label.into()), ..Default::default() },
                Tooltip::NativeTooltipTarget::new(format!("{target}:first"), child).delegate(target.clone())).delegate(target)
        };
        let mut header = div().flex_none().flex().items_center().gap(px(2.)).px(px(8.)).py(px(4.))
            .border_b_1().border_color(th.line).text_size(px(11.)).text_color(th.muted)
            .child(div().flex_1().min_w_0().child(self.language.clone()))
            .child(action("numbers", "list-numbers", &nums_label, numbers, std::rc::Rc::new(move |_, cx| {
                let _ = toggle_numbers.update(cx, |this, cx| { this.numbers = !this.numbers; cx.notify(); });
            })))
            .child(action("wrap", if wrap { "text-wrap-disabled" } else { "text-wrap" }, &wrap_label, wrap, std::rc::Rc::new(move |_, cx| {
                let _ = toggle_wrap.update(cx, |this, cx| { this.wrap = !this.wrap; cx.notify(); });
            })))
            .child(action("copy", if copied { "check" } else { "copy" }, &copy_label, false, std::rc::Rc::new(move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy_source.clone()));
                let _ = copy.update(cx, |this, cx| {
                    this.copied = true;
                    this.reset_copy = Some(cx.spawn(async move |weak, cx| {
                        cx.background_executor().timer(Duration::from_millis(2000)).await;
                        let _ = weak.update(cx, |this, cx| { this.copied = false; cx.notify(); });
                    }));
                    cx.notify();
                });
            })));
        if crate::packages::app_markdown::src::lib::code_preview::is_markdown_code_header(Some(&self.language), None) {
            header = header.child(Button::NativeButton::new("preview", Button::Props { variant: "ghost".into(), size: "xs".into(), ..Default::default() },
                t(locale, if preview { "filePreview.source" } else { "panel.launcher" }).to_string())
                .on_click(move |_, cx| { let _ = toggle_preview.update(cx, |this, cx| { this.preview = !this.preview; cx.notify(); }); }));
        }
        let branch = self.text_context.clone();
        let text_context = self.text_context.map(|mut context| {
            context.selection.borrow_mut().begin_rendered_branch(&context.row, &context.position);
            context.position.push(usize::from(preview)); context.cursor = Default::default(); context
        });
        let previous = NATIVE_TEXT_ROW.with(|current| current.replace(text_context));
        let _guard = NativeTextRowGuard(previous);
        let body = if preview {
            div().flex().flex_col().gap(px(8.)).p(px(12.)).children(markdown_blocks(&self.source, th, &self.base)).into_any_element()
        } else {
            let rows: Vec<_> = self.source.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).collect();
            let gutter_width = ((rows.len().max(1).to_string().len() + 1).max(4) as f32) * 7.8 * fs;
            let mut content = div().min_w_full().flex().flex_col().py(px(8.));
            for (index, raw) in rows.iter().enumerate() {
                let row = if self.language == "diff" { MarkdownViewController::diff_lines(raw).into_iter().next().unwrap_or_default() }
                    else { MarkdownDiffRow { text: if self.language == "ansi" { tokens.as_ref().and_then(|rows| rows.get(index)).map(|tokens| tokens.iter().map(|token| token.content.as_str()).collect()).unwrap_or_else(|| (*raw).into()) } else { (*raw).into() }, ..Default::default() } };
                let color = match row.kind.as_str() { "add" => th.success, "del" => th.danger, "hunk" => th.muted, _ => th.text };
                let mut line = div().flex().items_start().min_w_full().min_h(px(20. * fs)).px(px(12.))
                    .when(row.kind == "add", |el| el.bg(th.success_soft)).when(row.kind == "del", |el| el.bg(th.danger_soft));
                if numbers { line = line.child(div().flex_none().w(px(gutter_width)).pr(px(8.)).text_right()
                    .font_family(code_font_name()).text_size(px(12. * fs)).line_height(px(20. * fs)).text_color(th.faint).child((index + 1).to_string())); }
                if self.language == "diff" { line = line.child(div().w(px(14.)).flex_none().text_color(color).child(row.sign)); }
                let mut style = self.base.clone(); style.font_family = code_font_name().into(); style.font_size = px(13. * fs).into();
                style.line_height = px(20. * fs).into(); style.color = color;
                let prefix = if self.language == "diff" { raw.len().saturating_sub(row.text.len()) } else { 0 };
                let highlights = tokens.as_ref().and_then(|rows| rows.get(index)).map(|tokens| native_runtime::syntax_highlights(tokens).into_iter()
                    .filter_map(|(range, style)| (range.end > prefix).then(|| (range.start.saturating_sub(prefix)..range.end.saturating_sub(prefix), style))).collect()).unwrap_or_default();
                line = line.child(div().when(wrap, |el| el.flex_1().min_w_0()).when(!wrap, |el| el.whitespace_nowrap().flex_none())
                    .child(native_styled_text(row.text, &style, highlights, Vec::new(), th)));
                content = content.child(line);
            }
            let body_height = (rows.len().max(1) as f32 * 20. * fs + 16.).min(480.);
            div().h(px(body_height)).w_full().min_w_0().child(ScrollArea::ScrollArea::new("code-scroll", ScrollArea::Props {
                orientation: Value::String(if wrap { "vertical" } else { "both" }.into()), overscroll: "auto".into(), ..Default::default()
            }, content)).into_any_element()
        };
        if let Some(context) = branch { context.selection.borrow_mut().retain_rendered_branch(&context.row, &context.position); }
        div().id(self.id).w_full().min_w_0().flex().flex_col().rounded(px(8.)).border_1().border_color(th.line)
            .bg(th.surface).overflow_hidden().child(header)
            .children(highlight_error.map(|error| div().px(px(12.)).py(px(4.)).text_size(px(11.)).text_color(th.danger).child(error)))
            .child(body)
    }
}

pub fn markdown_blocks(text: &str, th: Theme, base: &TextStyle) -> Vec<AnyElement> {
    let fenced_text = crate::packages::app_markdown::src::lib::json_fences::fence_bare_json_blocks(text);
    let render_plan = crate::packages::app_markdown::src::lib::markdown_performance::markdown_render_plan(&fenced_text);
    let mut blocks: Vec<AnyElement> = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut fence_char = '`';
    let mut fence_len = 3usize;
    let mut code_buf: Vec<String> = Vec::new();
    let mut code_index = 0usize;
    let mut para_buf: Vec<String> = Vec::new();
    let mut quote_buf: Vec<String> = Vec::new();
    let mut math_buffer: Option<(String, Vec<String>)> = None;
    let mut math_index = 0usize;
    let mut table_buf: Vec<Vec<String>> = Vec::new();
    let all_lines: Vec<&str> = fenced_text.lines().collect();
    let mut fm_skip = 0usize;
    let is_fm_fence = |l: &str| l.trim_end() == "---" && !l.starts_with(|c: char| c.is_whitespace());
    if all_lines.first().map(|l| is_fm_fence(l)) == Some(true) {
        if let Some(close_idx) = (2..all_lines.len()).find(|&i| is_fm_fence(all_lines[i])) {
            let fm_text = all_lines[1..close_idx].join("\n");
            let fs = ui_font_scale_factor();
            let fm_display = if crate::packages::app_markdown::src::Frontmatter::should_render_source_fallback(&fm_text) {
                fm_text.clone()
            } else {
                crate::packages::app_markdown::src::Frontmatter::parsed_entries(&fm_text)
                    .map(|entries| {
                        entries
                            .into_iter()
                            .map(|e| format!("{}: {}", e.key, e.value))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_else(|| fm_text.clone())
            };
            blocks.push(
                div()
                    .w_full()
                    .bg(th.surface)
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .mb(px(8.))
                    .child(
                        div()
                            .text_size(px(13.0 * fs))
                            .line_height(px(20.0 * fs))
                            .font_family(code_font_name())
                            .text_color(th.muted)
                            .child(native_code_text(fm_display, th, base, 13.0 * fs, 20.0 * fs, th.muted)),
                    )
                    .into_any_element(),
            );
            fm_skip = close_idx + 1;
        }
    }
    if render_plan.render_code_blocks_as_pre && all_lines.is_empty() {
        return blocks;
    }
    for line in all_lines.iter().skip(fm_skip) {
        let line = *line;
        let trimmed = line.trim();
        let lstripped = line.trim_start();
        if let Some((closing, mut content)) = math_buffer.take() {
            if let Some(end) = trimmed.strip_suffix(&closing) {
                if !end.trim().is_empty() { content.push(end.to_string()); }
                blocks.push(div().id(("display-math", math_index)).w_full().min_w_0().flex().justify_center()
                    .child(native_math_node("formula", &content.join("\n"), true, 14. * ui_font_scale_factor(), th.bg.l < 0.5)).into_any_element());
                math_index += 1;
            } else { content.push(line.into()); math_buffer = Some((closing, content)); }
            continue;
        }
        if !in_code {
            if let Some((rest, closing)) = trimmed.strip_prefix("$$").map(|rest| (rest, "$$")).or_else(|| trimmed.strip_prefix("\\[").map(|rest| (rest, "\\]"))) {
                if !table_buf.is_empty() { blocks.push(native_markdown_table(std::mem::take(&mut table_buf), th, base)); }
                if !para_buf.is_empty() { blocks.push(md_inline(&std::mem::take(&mut para_buf).join("\n"), th, base, 14., 22., th.text, Some(FontWeight::MEDIUM))); }
                if !quote_buf.is_empty() { blocks.push(div().border_l_2().border_color(th.line).pl(px(12.)).child(md_inline(&std::mem::take(&mut quote_buf).join("\n"), th, base, 14., 22., th.muted, None)).into_any_element()); }
                if let Some(content) = rest.strip_suffix(closing) {
                    blocks.push(div().id(("display-math", math_index)).w_full().min_w_0().flex().justify_center()
                        .child(native_math_node("formula", content, true, 14. * ui_font_scale_factor(), th.bg.l < 0.5)).into_any_element());
                    math_index += 1;
                } else { math_buffer = Some((closing.into(), if rest.is_empty() { Vec::new() } else { vec![rest.into()] })); }
                continue;
            }
        }
        if !in_code && !table_buf.is_empty() && !(trimmed.contains('|') && (trimmed.starts_with('|') || trimmed.ends_with('|')) && trimmed.len() > 1) {
            blocks.push(native_markdown_table(std::mem::take(&mut table_buf), th, base));
        }
        if in_code {
            let fence_run = lstripped.chars().take_while(|&ch| ch == fence_char).count();
            let is_close =
                fence_run >= fence_len && lstripped[fence_run..].trim().is_empty();
            if is_close {
                let rendered = if code_lang == "mermaid" && mermaid_enabled() {
                    render_mermaid_block(&code_buf.join("\n"), th)
                } else {
                    None
                };
                match rendered {
                    Some(el) => blocks.push(el),
                    None => {
                        blocks.push(NativeCodeBlock::new(code_index, code_buf.join("\n"), code_lang.clone(), th, base).into_any_element());
                    }
                }
                code_index += 1;
                code_buf.clear();
                code_lang.clear();
                in_code = false;
            } else {
                code_buf.push(line.to_string());
            }
            continue;
        }
        let open_char = lstripped
            .chars()
            .next()
            .filter(|ch| *ch == '`' || *ch == '~');
        let open_run = open_char
            .map(|ch| lstripped.chars().take_while(|&c| c == ch).count())
            .unwrap_or(0);
        let open_info = if open_run > 0 {
            lstripped[open_run..].trim()
        } else {
            ""
        };
        let is_open_fence =
            open_run >= 3 && (open_char != Some('`') || !open_info.contains('`'));
        if is_open_fence {
            if !para_buf.is_empty() {
                let joined = para_buf.join("\n");
                para_buf.clear();
                blocks.push(md_inline(&joined, th, base, 14., 22., th.text, Some(FontWeight::MEDIUM)));
            }
            if !quote_buf.is_empty() {
                let joined = quote_buf.join("\n");
                quote_buf.clear();
                blocks.push(
                    div()
                        .border_l_2()
                        .border_color(th.line)
                        .pl(px(12.))
                        .child(md_inline(&joined, th, base, 14., 22., th.muted, None))
                        .into_any_element(),
                );
            }
            code_lang = open_info
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            fence_char = open_char.unwrap_or('`');
            fence_len = open_run;
            in_code = true;
            continue;
        }
        if trimmed.is_empty() {
            if !para_buf.is_empty() {
                let joined = para_buf.join("\n");
                para_buf.clear();
                blocks.push(md_inline(&joined, th, base, 14., 22., th.text, Some(FontWeight::MEDIUM)));
            }
            if !quote_buf.is_empty() {
                let joined = quote_buf.join("\n");
                quote_buf.clear();
                blocks.push(
                    div()
                        .border_l_2()
                        .border_color(th.line)
                        .pl(px(12.))
                        .child(md_inline(&joined, th, base, 14., 22., th.muted, None))
                        .into_any_element(),
                );
            }
            continue;
        }
        let setext_level = if !para_buf.is_empty()
            && !trimmed.is_empty()
            && trimmed.chars().all(|c| c == '=')
        {
            Some(1)
        } else if !para_buf.is_empty()
            && !trimmed.is_empty()
            && trimmed.chars().all(|c| c == '-')
        {
            Some(2)
        } else {
            None
        };
        if let Some(level) = setext_level {
            let joined = para_buf.join("\n");
            para_buf.clear();
            let size = if level == 1 { 18. } else { 16. };
            blocks.push(md_inline(
                &joined,
                th,
                base,
                size,
                size + 8.,
                th.text,
                Some(FontWeight::SEMIBOLD),
            ));
            continue;
        }
        let hr_compact: String = trimmed
            .chars()
            .filter(|c| *c != ' ' && *c != '\t')
            .collect();
        if hr_compact.len() >= 3
            && matches!(hr_compact.chars().next(), Some('-' | '*' | '_'))
            && hr_compact
                .chars()
                .all(|c| Some(c) == hr_compact.chars().next())
        {
            if !para_buf.is_empty() {
                let joined = para_buf.join("\n");
                para_buf.clear();
                blocks.push(md_inline(&joined, th, base, 14., 22., th.text, Some(FontWeight::MEDIUM)));
            }
            if !quote_buf.is_empty() {
                let joined = quote_buf.join("\n");
                quote_buf.clear();
                blocks.push(
                    div()
                        .border_l_2()
                        .border_color(th.line)
                        .pl(px(12.))
                        .child(md_inline(&joined, th, base, 14., 22., th.muted, None))
                        .into_any_element(),
                );
            }
            blocks.push(div().h(px(1.)).w_full().bg(th.line).my_2().into_any_element());
            continue;
        }
        let hash_count = lstripped.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&hash_count) && lstripped[hash_count..].starts_with(' ') {
            if !para_buf.is_empty() {
                let joined = para_buf.join("\n");
                para_buf.clear();
                blocks.push(md_inline(&joined, th, base, 14., 22., th.text, Some(FontWeight::MEDIUM)));
            }
            if !quote_buf.is_empty() {
                let joined = quote_buf.join("\n");
                quote_buf.clear();
                blocks.push(
                    div()
                        .border_l_2()
                        .border_color(th.line)
                        .pl(px(12.))
                        .child(md_inline(&joined, th, base, 14., 22., th.muted, None))
                        .into_any_element(),
                );
            }
            let mut content = lstripped[hash_count..].trim_start().trim_end();
            if content.ends_with('#') {
                let stripped = content.trim_end_matches('#');
                if stripped.is_empty() || stripped.ends_with(' ') || stripped.ends_with('\t') {
                    content = stripped.trim_end();
                }
            }
            let size = match hash_count {
                1 => 18.,
                2 => 16.,
                3 => 15.,
                _ => 14.,
            };
            blocks.push(md_inline(content, th, base, size, size + 8., th.text, Some(FontWeight::SEMIBOLD)));
            continue;
        }
        if trimmed.contains('|')
            && (trimmed.starts_with('|') || trimmed.ends_with('|'))
            && trimmed.len() > 1
        {
            if !para_buf.is_empty() {
                let joined = para_buf.join("\n");
                para_buf.clear();
                blocks.push(md_inline(&joined, th, base, 14., 22., th.text, Some(FontWeight::MEDIUM)));
            }
            if !quote_buf.is_empty() {
                let joined = quote_buf.join("\n");
                quote_buf.clear();
                blocks.push(
                    div()
                        .border_l_2()
                        .border_color(th.line)
                        .pl(px(12.))
                        .child(md_inline(&joined, th, base, 14., 22., th.muted, None))
                        .into_any_element(),
                );
            }
            let inner = trimmed.strip_prefix('|').unwrap_or(trimmed);
            let inner = inner.strip_suffix('|').unwrap_or(inner);
            let inner_owned = inner.replace("\\|", "\u{1}");
            let cells: Vec<String> = inner_owned
                .split('|')
                .map(|c| c.trim().replace('\u{1}', "|"))
                .collect();
            let is_sep = !cells.is_empty()
                && cells
                    .iter()
                    .all(|c| !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ':'))
                && cells.iter().any(|c| c.contains('-'));
            if !is_sep { table_buf.push(cells); }
            continue;
        }
        if lstripped.starts_with("> ") || lstripped == ">" {
            if !para_buf.is_empty() {
                let joined = para_buf.join("\n");
                para_buf.clear();
                blocks.push(md_inline(&joined, th, base, 14., 22., th.text, Some(FontWeight::MEDIUM)));
            }
            let content = if lstripped.starts_with("> ") {
                &lstripped[2..]
            } else {
                ""
            };
            quote_buf.push(content.to_string());
            continue;
        }
        let mut list_item: Option<(String, String)> = None;
        if let Some(rest) = lstripped.strip_prefix("- ") {
            list_item = Some(("•".to_string(), rest.to_string()));
        } else if let Some(rest) = lstripped.strip_prefix("* ") {
            list_item = Some(("•".to_string(), rest.to_string()));
        } else if let Some(rest) = lstripped.strip_prefix("+ ") {
            list_item = Some(("•".to_string(), rest.to_string()));
        } else {
            let digit_len = lstripped.chars().take_while(|c| c.is_ascii_digit()).count();
            if digit_len > 0 && lstripped[digit_len..].starts_with(". ") {
                list_item = Some((
                    format!("{}.", &lstripped[..digit_len]),
                    lstripped[digit_len + 2..].to_string(),
                ));
            } else if digit_len > 0 && lstripped[digit_len..].starts_with(") ") {
                list_item = Some((
                    format!("{})", &lstripped[..digit_len]),
                    lstripped[digit_len + 2..].to_string(),
                ));
            }
        }
        if let Some((mut bullet, mut content)) = list_item {
            if let Some(rest) = content.strip_prefix("[ ] ") {
                bullet = "☐".to_string();
                content = rest.to_string();
            } else if let Some(rest) = content
                .strip_prefix("[x] ")
                .or_else(|| content.strip_prefix("[X] "))
            {
                bullet = "☑".to_string();
                content = rest.to_string();
            }
            if !para_buf.is_empty() {
                let joined = para_buf.join("\n");
                para_buf.clear();
                blocks.push(md_inline(&joined, th, base, 14., 22., th.text, Some(FontWeight::MEDIUM)));
            }
            if !quote_buf.is_empty() {
                let joined = quote_buf.join("\n");
                quote_buf.clear();
                blocks.push(
                    div()
                        .border_l_2()
                        .border_color(th.line)
                        .pl(px(12.))
                        .child(md_inline(&joined, th, base, 14., 22., th.muted, None))
                        .into_any_element(),
                );
            }
            blocks.push(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .child(
                        div()
                            .w(px(20.))
                            .flex_none()
                            .text_size(px(14.))
                            .line_height(px(22.))
                            .text_color(th.muted)
                            .child(bullet),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(md_inline(&content, th, base, 14., 22., th.text, Some(FontWeight::MEDIUM))),
                    )
                    .into_any_element(),
            );
            continue;
        }
        if !quote_buf.is_empty() {
            quote_buf.push(line.to_string());
            continue;
        }
        para_buf.push(line.to_string());
    }
    if let Some((_, content)) = math_buffer {
        blocks.push(div().id(("display-math", math_index)).w_full().min_w_0().flex().justify_center()
            .child(native_math_node("formula", &content.join("\n"), true, 14. * ui_font_scale_factor(), th.bg.l < 0.5)).into_any_element());
    }
    if !table_buf.is_empty() { blocks.push(native_markdown_table(table_buf, th, base)); }
    if in_code {
        blocks.push(NativeCodeBlock::new(code_index, code_buf.join("\n"), code_lang, th, base).into_any_element());
    }
    if !para_buf.is_empty() {
        let joined = para_buf.join("\n");
        blocks.push(md_inline(&joined, th, base, 14., 22., th.text, Some(FontWeight::MEDIUM)));
    }
    if !quote_buf.is_empty() {
        let joined = quote_buf.join("\n");
        blocks.push(
            div()
                .border_l_2()
                .border_color(th.line)
                .pl(px(12.))
                .child(md_inline(&joined, th, base, 14., 22., th.muted, None))
                .into_any_element(),
        );
    }
    blocks.into_iter().enumerate().map(|(index, block)| div().id(("markdown-block", index)).w_full().min_w_0().child(block).into_any_element()).collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownDiffRow {
    pub kind: String,
    pub sign: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownFilePreviewTarget {
    pub path: String,
    pub line: Option<usize>,
    pub url_suffix: Option<String>,
    pub assumed: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkdownWindowState {
    pub code_wrap: Vec<(bool, bool)>,
    pub tables_wide: Vec<bool>,
    pub details_open: Vec<bool>,
    pub scroll: Vec<(f64, f64)>,
}

pub trait MarkdownViewHost {
    fn streaming(&self) -> bool;
    fn enable_mermaid(&mut self);
    fn disable_mermaid(&mut self);
    fn sync_transcript_scroll(&mut self);
    fn open_file(&mut self, target: &MarkdownFilePreviewTarget);
    fn resolve_file_path(&self, raw_path: &str) -> Option<(String, bool)>;
    fn copy_text(&mut self, text: &str) -> bool;
    fn pin_scroll(&mut self, el_id: &str);
    fn sync_code_scrollbars(&mut self);
    fn translate(&self, key: &str) -> String;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopMarkdownViewHost {
    pub is_streaming: bool,
    pub mermaid_enabled: bool,
    pub last_copied: Option<String>,
    pub pinned_el: Option<String>,
}

impl MarkdownViewHost for DesktopMarkdownViewHost {
    fn streaming(&self) -> bool { self.is_streaming }
    fn enable_mermaid(&mut self) { self.mermaid_enabled = true; }
    fn disable_mermaid(&mut self) { self.mermaid_enabled = false; }
    fn sync_transcript_scroll(&mut self) {}
    fn open_file(&mut self, _target: &MarkdownFilePreviewTarget) {}
    fn resolve_file_path(&self, raw_path: &str) -> Option<(String, bool)> {
        let p = std::path::Path::new(raw_path);
        if p.exists() {
            Some((raw_path.to_string(), p.is_dir()))
        } else {
            None
        }
    }
    fn copy_text(&mut self, text: &str) -> bool {
        self.last_copied = Some(text.to_string());
        true
    }
    fn pin_scroll(&mut self, el_id: &str) {
        self.pinned_el = Some(el_id.to_string());
    }
    fn sync_code_scrollbars(&mut self) {}
    fn translate(&self, key: &str) -> String {
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let app_locale = match locale.as_str() {
            "zh-CN" | "zh" => crate::packages::app_i18n::src::i18n::Locale::Zh,
            _ => crate::packages::app_i18n::src::i18n::Locale::En,
        };
        crate::packages::app_i18n::src::i18n::t(app_locale, key).to_string()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkdownViewController {
    pub mermaid_epoch: u64,
    pub streamed: bool,
    pub window_state: MarkdownWindowState,
    pub resolved_images: std::collections::BTreeMap<String, String>,
    pub pending_images: std::collections::BTreeSet<String>,
    pub image_resolution_epoch: u64,
    pub previewed_code: std::collections::BTreeSet<usize>,
    pub copied_diff: Option<usize>,
    pub wrapped_diffs: std::collections::BTreeSet<String>,
    pub numbered_diffs: std::collections::BTreeSet<String>,
    pub diff_keys: Vec<String>,
    pub file_link_processing_pending: bool,
    pub streaming_sync_scheduled: bool,
}

impl MarkdownViewController {
    pub fn apply_mermaid_preference(&self, host: &mut dyn MarkdownViewHost, enabled: bool) {
        if enabled {
            host.enable_mermaid();
        } else {
            host.disable_mermaid();
        }
    }

    pub fn open_file_target(&self, host: &mut dyn MarkdownViewHost, target: &MarkdownFilePreviewTarget) {
        host.open_file(target);
    }

    pub fn history_nodes(count: usize) -> Vec<usize> {
        (0..count).collect()
    }

    pub fn scroll_surfaces(count: usize) -> Vec<usize> {
        (0..count).collect()
    }

    pub fn save_window_state(&mut self, state: MarkdownWindowState) {
        self.window_state = state;
    }

    pub fn restore_window_state(&self) -> MarkdownWindowState {
        self.window_state.clone()
    }

    pub fn on_render_final(&mut self, host: &mut dyn MarkdownViewHost) {
        if !self.streamed {
            return;
        }
        self.streamed = false;
        host.sync_transcript_scroll();
    }

    pub fn is_direct_image(url: &str) -> bool {
        let lower = url.to_ascii_lowercase();
        lower.starts_with("blob:")
            || (lower.starts_with("data:image/") && lower.contains(";base64,"))
    }

    pub fn is_local_image_src(src: &str) -> bool {
        let lower = src.to_ascii_lowercase();
        !(lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("data:")
            || lower.starts_with("blob:"))
    }

    pub fn decode_image_src(src: &str) -> String {
        let mut out = Vec::with_capacity(src.len()); let bytes = src.as_bytes(); let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'%' && index + 2 < bytes.len() {
                if let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3]) {
                    if let Ok(value) = u8::from_str_radix(hex, 16) { out.push(value); index += 3; continue; }
                }
            }
            out.push(bytes[index]); index += 1;
        }
        String::from_utf8(out).unwrap_or_else(|_| src.to_string())
    }

    pub fn queue_image_resolution(&mut self, srcs: &[String]) {
        for src in srcs {
            if src.is_empty() || !Self::is_local_image_src(src) {
                continue;
            }
            if self.resolved_images.contains_key(src) || self.pending_images.contains(src) {
                continue;
            }
            self.pending_images.insert(src.clone());
        }
    }

    pub fn rewrite_image_srcs(&self, text: &str) -> String {
        let mut out: Vec<u16> = text.encode_utf16().collect();
        let sources = crate::packages::app_markdown::src::lib::image_sources::image_sources(text);
        for source in sources.into_iter().rev() {
            if let Some(resolved) = self.resolved_images.get(&source.src).filter(|resolved| !resolved.is_empty()) {
                if Self::is_local_image_src(&source.src) && source.start <= source.end && source.end <= out.len() {
                    out.splice(source.start..source.end, resolved.encode_utf16());
                }
            }
        }
        String::from_utf16_lossy(&out)
    }

    pub fn image_source_of(&self, src: &str) -> (String, bool) {
        for (orig, resolved) in &self.resolved_images {
            if resolved == src {
                return (orig.clone(), false);
            }
        }
        (src.to_string(), self.pending_images.contains(src))
    }

    pub fn local_image_path(src: &str) -> Option<String> {
        if !Self::is_local_image_src(src) {
            return None;
        }
        let decoded = Self::decode_image_src(src);
        if decoded == "~" || decoded.starts_with("~/") {
            return None;
        }
        Some(decoded)
    }

    pub fn resolve_candidate(&self, host: &dyn MarkdownViewHost, raw_path: &str) -> Option<(String, bool)> {
        host.resolve_file_path(raw_path)
    }

    pub fn resolved_open_target(&self, host: &dyn MarkdownViewHost, raw_path: &str, line: Option<usize>) -> MarkdownFilePreviewTarget {
        match self.resolve_candidate(host, raw_path) {
            Some((path, assumed)) => MarkdownFilePreviewTarget {
                path: if assumed { raw_path.to_string() } else { path },
                line,
                url_suffix: None,
                assumed,
            },
            None => MarkdownFilePreviewTarget {
                path: raw_path.to_string(),
                line,
                url_suffix: None,
                assumed: false,
            },
        }
    }

    pub fn file_link_title(&self, host: &dyn MarkdownViewHost, raw_path: &str, line: Option<usize>) -> String {
        let base = self
            .resolve_candidate(host, raw_path)
            .map(|(p, _)| p)
            .unwrap_or_else(|| raw_path.to_string());
        match line {
            Some(l) => format!("{base}:{l}"),
            None => base,
        }
    }

    pub fn refresh_file_link_resolutions(&self, host: &dyn MarkdownViewHost, raw_paths: &[String]) -> Vec<String> {
        raw_paths
            .iter()
            .map(|raw| self.resolved_open_target(host, raw, None).path)
            .collect()
    }

    pub fn process_file_links(&self, host: &dyn MarkdownViewHost) -> bool {
        !host.streaming()
    }

    pub fn process_markdown_links(&self, host: &dyn MarkdownViewHost) -> bool {
        !host.streaming()
    }

    pub fn on_local_file_link_click(&self, host: &mut dyn MarkdownViewHost, href: &str) -> bool {
        if href.is_empty() {
            return false;
        }
        let target = MarkdownFilePreviewTarget {
            path: href.to_string(),
            line: None,
            url_suffix: None,
            assumed: false,
        };
        self.open_file_target(host, &target);
        true
    }

    pub fn on_streaming_link_click(&self, host: &mut dyn MarkdownViewHost, href: &str) -> bool {
        if !host.streaming() || href.is_empty() {
            return false;
        }
        let target = self.resolved_open_target(host, href, None);
        self.open_file_target(host, &target);
        true
    }

    pub fn activate(&self, host: &mut dyn MarkdownViewHost, raw_path: &str, line: Option<usize>) {
        let target = self.resolved_open_target(host, raw_path, line);
        self.open_file_target(host, &target);
    }

    pub fn table_wide_labels(host: &dyn MarkdownViewHost) -> (String, String, String) {
        (
            host.translate("conversation.widenTable"),
            host.translate("conversation.restoreTableWidth"),
            host.translate("conversation.copyTable"),
        )
    }

    pub fn table_selection_labels(host: &dyn MarkdownViewHost) -> String {
        host.translate("conversation.selectTableColumn")
    }

    pub fn resolve_table_source(sources: &[String], index: usize) -> Option<String> {
        sources.get(index).cloned()
    }

    pub fn resolve_table_copy(selection_text: Option<&str>, source: Option<&str>) -> Option<String> {
        selection_text.or(source).map(str::to_string)
    }

    pub fn process_table_wide_toggles(&self, host: &dyn MarkdownViewHost) -> bool {
        !host.streaming()
    }

    pub fn process_table_selections(&self, host: &dyn MarkdownViewHost) -> bool {
        !host.streaming()
    }

    pub fn code_block_toggle_labels(host: &dyn MarkdownViewHost) -> Vec<String> {
        vec![
            host.translate("conversation.wrapCode"),
            host.translate("conversation.unwrapCode"),
            host.translate("conversation.showLineNumbers"),
            host.translate("conversation.hideLineNumbers"),
            host.translate("filePreview.copyCode"),
        ]
    }

    pub fn process_code_block_toggles(&self, host: &dyn MarkdownViewHost) -> bool {
        !host.streaming()
    }

    pub fn process_code_copy_tooltips(&self) -> bool {
        true
    }

    pub fn process_code_previews(&mut self, host: &dyn MarkdownViewHost) {
        if host.streaming() {
            self.previewed_code.clear();
        }
    }

    pub fn set_code_preview(&mut self, source_index: usize, value: &str) {
        if value == "preview" {
            self.previewed_code.insert(source_index);
        } else {
            self.previewed_code.remove(&source_index);
        }
    }

    pub fn process_inline_punctuation(text: &str) -> bool {
        let trimmed = text.trim();
        !trimmed.is_empty()
            && trimmed.chars().all(|c| {
                matches!(
                    c,
                    '、' | '。' | '，' | '；' | '：' | '！' | '？' | '（' | '）' | '「' | '」' | '『'
                        | '』' | '【' | '】' | '《' | '》' | '〈' | '〉' | '〔' | '〕' | '［' | '］'
                        | '｛' | '｝'
                )
            })
    }

    pub fn process_ordered_list_markers(count: usize) -> String {
        let digits = count.max(1).to_string().len();
        format!("{}ch", digits + 1)
    }

    pub fn position_all_table_actions(&self, host: &dyn MarkdownViewHost) -> bool {
        !host.streaming()
    }

    pub fn flush_file_link_processing(&mut self, host: &mut dyn MarkdownViewHost) {
        if self.file_link_processing_pending {
            return;
        }
        self.file_link_processing_pending = true;
        host.sync_code_scrollbars();
        self.file_link_processing_pending = false;
    }

    pub fn schedule_file_link_processing(&mut self, host: &mut dyn MarkdownViewHost) {
        if host.streaming() {
            self.streaming_sync_scheduled = true;
            return;
        }
        self.streaming_sync_scheduled = false;
        self.flush_file_link_processing(host);
    }

    pub fn on_table_toggle(&self, host: &mut dyn MarkdownViewHost, el_id: &str) {
        host.pin_scroll(el_id);
    }

    pub fn diff_lines(code: &str) -> Vec<MarkdownDiffRow> {
        code.split('\n')
            .map(|line| {
                if line.starts_with("@@") {
                    MarkdownDiffRow { kind: "hunk".into(), sign: String::new(), text: line.into() }
                } else if line.starts_with('+') && !line.starts_with("+++") {
                    MarkdownDiffRow { kind: "add".into(), sign: "+".into(), text: line[1..].into() }
                } else if line.starts_with('-') && !line.starts_with("---") {
                    MarkdownDiffRow { kind: "del".into(), sign: "-".into(), text: line[1..].into() }
                } else if let Some(rest) = line.strip_prefix(' ') {
                    MarkdownDiffRow { kind: "ctx".into(), sign: String::new(), text: rest.into() }
                } else {
                    MarkdownDiffRow { kind: "ctx".into(), sign: String::new(), text: line.into() }
                }
            })
            .collect()
    }

    pub fn copy_diff(&mut self, host: &mut dyn MarkdownViewHost, code: &str, idx: usize) {
        if host.copy_text(code) {
            self.copied_diff = Some(idx);
        }
    }

    pub fn is_diff_wrapped(&self, idx: usize) -> bool {
        self.diff_keys
            .get(idx)
            .is_some_and(|k| self.wrapped_diffs.contains(k))
    }

    pub fn toggle_diff_wrap(&mut self, idx: usize) {
        if let Some(key) = self.diff_keys.get(idx) {
            if !self.wrapped_diffs.remove(key) {
                self.wrapped_diffs.insert(key.clone());
            }
        }
    }

    pub fn is_diff_numbered(&self, idx: usize) -> bool {
        self.diff_keys
            .get(idx)
            .is_some_and(|k| self.numbered_diffs.contains(k))
    }

    pub fn toggle_diff_nums(&mut self, idx: usize) {
        if let Some(key) = self.diff_keys.get(idx) {
            if !self.numbered_diffs.remove(key) {
                self.numbered_diffs.insert(key.clone());
            }
        }
    }
}

#[cfg(test)]
mod native_selection_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn inline_images_keep_titles_and_quoted_html_boundaries() {
        let text = "👩‍💻 ![图\\!](img(1).png \"a ) b\") <img alt='x > y' src='a.png' title='a &amp; b'> 尾";
        let fragments = native_inline_fragments(text);
        assert_eq!(fragments.len(), 2);
        let NativeInlineFragment::Image { start, end, source, alt, title } = &fragments[0] else { panic!("image"); };
        assert_eq!(&text[*start..*end], "![图\\!](img(1).png \"a ) b\")");
        assert_eq!(source, "img(1).png");
        assert_eq!(alt, "图!");
        assert_eq!(title.as_deref(), Some("a ) b"));
        let NativeInlineFragment::Image { start, end, alt, title, .. } = &fragments[1] else { panic!("html image"); };
        assert_eq!(&text[*start..*end], "<img alt='x > y' src='a.png' title='a &amp; b'>");
        assert_eq!(alt, "x > y");
        assert_eq!(title.as_deref(), Some("a & b"));
        assert!(native_inline_fragments("`![code](a.png)` \\![escaped](b.png)").is_empty());
        assert_eq!(native_image_suffix("a.png (title)) tail", 5), Some((14, Some("title".into()))));
    }

    #[core::prelude::v1::test]
    fn selected_runs_preserve_markdown_weight_color_and_unicode_boundaries() {
        let style = TextStyle::default();
        let accent = hsla(0.55, 0.6, 0.5, 1.);
        let selected = hsla(0.55, 0.5, 0.4, 0.35);
        let text = "a中文z";
        let runs = native_selection_runs(text, &style, &[(1..7, HighlightStyle {
            font_weight: Some(FontWeight::BOLD), color: Some(accent), ..Default::default()
        })], 4..7, selected);
        assert_eq!(runs.iter().map(|run| run.len).collect::<Vec<_>>(), vec![1, 3, 3, 1]);
        assert_eq!(runs[1].font.weight, FontWeight::BOLD);
        assert_eq!(runs[2].font.weight, FontWeight::BOLD);
        assert_eq!(runs[2].color, accent);
        assert_eq!(runs[2].background_color, Some(selected));
        assert_eq!(runs[3].background_color, style.background_color);
    }

    #[core::prelude::v1::test]
    fn selection_run_partition_preserves_all_utf8_bytes_with_overlapping_styles() {
        let text = "x👩‍💻y";
        let style = TextStyle::default();
        let runs = native_selection_runs(text, &style, &[(0..text.len(), HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD), ..Default::default()
        })], 1..text.len() - 1, hsla(0.5, 0.5, 0.5, 0.5));
        assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), text.len());
        let mut byte = 0;
        for run in runs {
            assert!(text.is_char_boundary(byte));
            byte += run.len;
            assert!(text.is_char_boundary(byte));
            assert_eq!(run.font.weight, FontWeight::SEMIBOLD);
        }
    }
}
