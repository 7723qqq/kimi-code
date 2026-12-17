// Markdown rendering (packages/app-markdown).

fn percent_unescape_rendered(value: &str) -> String {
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

fn named_html_entity(name: &str) -> Option<char> {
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

fn absorb_inline(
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

fn parse_inline_inner(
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
            let mut decoded: Option<char> = None;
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
                let start = clean.len();
                clean.push_str(trimmed);
                let end = clean.len();
                highlights.push((
                    start..end,
                    HighlightStyle {
                        color: Some(th.link),
                        underline: None,
                        ..Default::default()
                    },
                ));
                i += raw[byte_at(i)..url_end].chars().count();
                continue;
            }
        }
        clean.push(c);
        i += 1;
    }
    (clean, highlights, overrides)
}

fn parse_inline(
    raw: &str,
    th: Theme,
) -> (
    String,
    Vec<(std::ops::Range<usize>, HighlightStyle)>,
    Vec<(std::ops::Range<usize>, SharedString)>,
) {
    parse_inline_inner(raw, th, 6)
}

fn ui_font_scale_factor() -> f32 {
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
    let v = read_local_json_for_init()
        .get("fontScale")
        .and_then(Value::as_str)
        .unwrap_or("medium")
        .to_string();
    let f = match v.as_str() {
        "small" => 12.0 / 14.0,
        "large" => 16.0 / 14.0,
        "xlarge" => 18.0 / 14.0,
        _ => 1.0,
    };
    if let Ok(mut guard) = cell.lock() {
        *guard = Some((std::time::Instant::now(), f));
    }
    f
}

fn md_inline(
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
    let mut styled = StyledText::new(clean).with_default_highlights(&style, highlights);
    if !overrides.is_empty() {
        styled = styled.with_font_family_overrides(overrides);
    }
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

fn pick_str_pub(obj: &Value, fields: &[&str]) -> String {
    for f in fields {
        if let Some(s) = obj.get(*f).and_then(Value::as_str) {
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    String::new()
}

fn mermaid_enabled() -> bool {
    read_local_json_for_init()
        .get("mermaid")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

fn render_mermaid_block(source: &str, th: Theme) -> Option<AnyElement> {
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
    let mut ensure_node = |nodes: &mut Vec<MNode>, id: &str, label: Option<String>| {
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
            .border(px(0.5))
            .border_color(th.line)
            .bg(th.surface)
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
        .rounded(px(8.))
        .border(px(0.5))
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

fn markdown_blocks(text: &str, th: Theme, base: &TextStyle) -> Vec<AnyElement> {
    let mut blocks: Vec<AnyElement> = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut fence_char = '`';
    let mut fence_len = 3usize;
    let mut code_buf: Vec<String> = Vec::new();
    let mut para_buf: Vec<String> = Vec::new();
    let mut quote_buf: Vec<String> = Vec::new();
    let all_lines: Vec<&str> = text.lines().collect();
    let mut fm_skip = 0usize;
    let is_fm_fence = |l: &str| l.trim_end() == "---" && !l.starts_with(|c: char| c.is_whitespace());
    if all_lines.first().map(|l| is_fm_fence(l)) == Some(true) {
        if let Some(close_idx) = (2..all_lines.len()).find(|&i| is_fm_fence(all_lines[i])) {
            let fm_text = all_lines[1..close_idx].join("\n");
            let fs = ui_font_scale_factor();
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
                            .child(fm_text),
                    )
                    .into_any_element(),
            );
            fm_skip = close_idx + 1;
        }
    }
    for line in all_lines.iter().skip(fm_skip) {
        let line = *line;
        let trimmed = line.trim();
        let lstripped = line.trim_start();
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
                        let fs = ui_font_scale_factor();
                        if code_lang == "diff" {
                            let mut col = div()
                                .w_full()
                                .bg(th.surface)
                                .rounded(px(8.))
                                .px(px(12.))
                                .py(px(10.))
                                .flex()
                                .flex_col();
                            for dline in code_buf.iter() {
                                let (sign, body, color) = if dline.starts_with("@@") {
                                    ("", dline.as_str(), th.muted)
                                } else if dline.starts_with('+') && !dline.starts_with("++") {
                                    ("+", &dline[1..], th.success)
                                } else if dline.starts_with('-') && !dline.starts_with("--") {
                                    ("-", &dline[1..], th.danger)
                                } else if let Some(rest) = dline.strip_prefix(' ') {
                                    ("", rest, th.text)
                                } else {
                                    ("", dline.as_str(), th.text)
                                };
                                col = col.child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(6.))
                                        .font_family(code_font_name())
                                        .text_size(px(13.0 * fs))
                                        .line_height(px(20.0 * fs))
                                        .child(
                                            div()
                                                .w(px(14.))
                                                .flex_none()
                                                .text_center()
                                                .text_color(color)
                                                .child(sign.to_string()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_color(color)
                                                .child(body.to_string()),
                                        ),
                                );
                            }
                            blocks.push(col.into_any_element());
                        } else {
                            blocks.push(
                                div()
                                    .w_full()
                                    .bg(th.surface)
                                    .rounded(px(8.))
                                    .px(px(12.))
                                    .py(px(10.))
                                    .child(
                                        div()
                                            .text_size(px(13.0 * fs))
                                            .line_height(px(20.0 * fs))
                                            .font_family(code_font_name())
                                            .text_color(th.text)
                                            .child(code_buf.join("\n")),
                                    )
                                    .into_any_element(),
                            );
                        }
                    }
                }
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
            if !is_sep {
                let joined = cells.join(" · ");
                blocks.push(md_inline(&joined, th, base, 13., 20., th.text, None));
            }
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
    if in_code {
        blocks.push(
            div()
                .w_full()
                .bg(th.surface)
                .rounded(px(8.))
                .px(px(12.))
                .py(px(10.))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .font_family(code_font_name())
                        .text_color(th.text)
                        .child(code_buf.join("\n")),
                )
                .into_any_element(),
        );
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
    blocks

}
fn percent_unescape_rendered(value: &str) -> String {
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

fn named_html_entity(name: &str) -> Option<char> {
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

fn absorb_inline(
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

fn parse_inline_inner(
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
            let mut decoded: Option<char> = None;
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
                let start = clean.len();
                clean.push_str(trimmed);
                let end = clean.len();
                highlights.push((
                    start..end,
                    HighlightStyle {
                        color: Some(th.link),
                        underline: None,
                        ..Default::default()
                    },
                ));
                i += raw[byte_at(i)..url_end].chars().count();
                continue;
            }
        }
        clean.push(c);
        i += 1;
    }
    (clean, highlights, overrides)
}

fn parse_inline(
    raw: &str,
    th: Theme,
) -> (
    String,
    Vec<(std::ops::Range<usize>, HighlightStyle)>,
    Vec<(std::ops::Range<usize>, SharedString)>,
) {
    parse_inline_inner(raw, th, 6)
}

fn ui_font_scale_factor() -> f32 {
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
    let v = read_local_json_for_init()
        .get("fontScale")
        .and_then(Value::as_str)
        .unwrap_or("medium")
        .to_string();
    let f = match v.as_str() {
        "small" => 12.0 / 14.0,
        "large" => 16.0 / 14.0,
        "xlarge" => 18.0 / 14.0,
        _ => 1.0,
    };
    if let Ok(mut guard) = cell.lock() {
        *guard = Some((std::time::Instant::now(), f));
    }
    f
}

fn md_inline(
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
    let mut styled = StyledText::new(clean).with_default_highlights(&style, highlights);
    if !overrides.is_empty() {
        styled = styled.with_font_family_overrides(overrides);
    }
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

fn pick_str_pub(obj: &Value, fields: &[&str]) -> String {
    for f in fields {
        if let Some(s) = obj.get(*f).and_then(Value::as_str) {
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    String::new()
}

fn mermaid_enabled() -> bool {
    read_local_json_for_init()
        .get("mermaid")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

fn render_mermaid_block(source: &str, th: Theme) -> Option<AnyElement> {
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
    let mut ensure_node = |nodes: &mut Vec<MNode>, id: &str, label: Option<String>| {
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
            .border(px(0.5))
            .border_color(th.line)
            .bg(th.surface)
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
        .rounded(px(8.))
        .border(px(0.5))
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

fn markdown_blocks(text: &str, th: Theme, base: &TextStyle) -> Vec<AnyElement> {
    let mut blocks: Vec<AnyElement> = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut fence_char = '`';
    let mut fence_len = 3usize;
    let mut code_buf: Vec<String> = Vec::new();
    let mut para_buf: Vec<String> = Vec::new();
    let mut quote_buf: Vec<String> = Vec::new();
    let all_lines: Vec<&str> = text.lines().collect();
    let mut fm_skip = 0usize;
    let is_fm_fence = |l: &str| l.trim_end() == "---" && !l.starts_with(|c: char| c.is_whitespace());
    if all_lines.first().map(|l| is_fm_fence(l)) == Some(true) {
        if let Some(close_idx) = (2..all_lines.len()).find(|&i| is_fm_fence(all_lines[i])) {
            let fm_text = all_lines[1..close_idx].join("\n");
            let fs = ui_font_scale_factor();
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
                            .child(fm_text),
                    )
                    .into_any_element(),
            );
            fm_skip = close_idx + 1;
        }
    }
    for line in all_lines.iter().skip(fm_skip) {
        let line = *line;
        let trimmed = line.trim();
        let lstripped = line.trim_start();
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
                        let fs = ui_font_scale_factor();
                        if code_lang == "diff" {
                            let mut col = div()
                                .w_full()
                                .bg(th.surface)
                                .rounded(px(8.))
                                .px(px(12.))
                                .py(px(10.))
                                .flex()
                                .flex_col();
                            for dline in code_buf.iter() {
                                let (sign, body, color) = if dline.starts_with("@@") {
                                    ("", dline.as_str(), th.muted)
                                } else if dline.starts_with('+') && !dline.starts_with("++") {
                                    ("+", &dline[1..], th.success)
                                } else if dline.starts_with('-') && !dline.starts_with("--") {
                                    ("-", &dline[1..], th.danger)
                                } else if let Some(rest) = dline.strip_prefix(' ') {
                                    ("", rest, th.text)
                                } else {
                                    ("", dline.as_str(), th.text)
                                };
                                col = col.child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(6.))
                                        .font_family(code_font_name())
                                        .text_size(px(13.0 * fs))
                                        .line_height(px(20.0 * fs))
                                        .child(
                                            div()
                                                .w(px(14.))
                                                .flex_none()
                                                .text_center()
                                                .text_color(color)
                                                .child(sign.to_string()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_color(color)
                                                .child(body.to_string()),
                                        ),
                                );
                            }
                            blocks.push(col.into_any_element());
                        } else {
                            blocks.push(
                                div()
                                    .w_full()
                                    .bg(th.surface)
                                    .rounded(px(8.))
                                    .px(px(12.))
                                    .py(px(10.))
                                    .child(
                                        div()
                                            .text_size(px(13.0 * fs))
                                            .line_height(px(20.0 * fs))
                                            .font_family(code_font_name())
                                            .text_color(th.text)
                                            .child(code_buf.join("\n")),
                                    )
                                    .into_any_element(),
                            );
                        }
                    }
                }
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
            if !is_sep {
                let joined = cells.join(" · ");
                blocks.push(md_inline(&joined, th, base, 13., 20., th.text, None));
            }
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
    if in_code {
        blocks.push(
            div()
                .w_full()
                .bg(th.surface)
                .rounded(px(8.))
                .px(px(12.))
                .py(px(10.))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .font_family(code_font_name())
                        .text_color(th.text)
                        .child(code_buf.join("\n")),
                )
                .into_any_element(),
        );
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
    blocks

}
