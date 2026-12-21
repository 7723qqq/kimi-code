//! Port of packages/app-core/src/lib/placeholderHtml.ts.

use super::search_highlight::escape_html;

fn find_next_kbd(text: &str, from: usize) -> Option<(usize, usize, usize, &str)> {
    let rest = &text[from..];
    let open_rel = rest.find("<kbd>")?;
    let open = from + open_rel;
    let body_start = open + "<kbd>".len();
    let close_rel = text[body_start..].find("</kbd>")?;
    let close = body_start + close_rel;
    let end = close + "</kbd>".len();
    Some((open, body_start, end, &text[body_start..close]))
}

pub fn placeholder_html(text: &str) -> String {
    let mut out = String::new();
    let mut last = 0usize;
    let mut cursor = 0usize;
    while let Some((open, body_start, end, body)) = find_next_kbd(text, cursor) {
        if open < last {
            cursor = end;
            continue;
        }
        out.push_str(&escape_html(&text[last..open]));
        out.push_str("<kbd class=\"ui-kbd__key\">");
        out.push_str(&escape_html(body));
        out.push_str("</kbd>");
        let _ = body_start;
        last = end;
        cursor = end;
    }
    out.push_str(&escape_html(&text[last..]));
    out
}

pub fn placeholder_text(text: &str) -> String {
    let mut out = String::new();
    let mut last = 0usize;
    let mut cursor = 0usize;
    while let Some((open, _body_start, end, body)) = find_next_kbd(text, cursor) {
        if open < last {
            cursor = end;
            continue;
        }
        out.push_str(&text[last..open]);
        out.push_str(body);
        last = end;
        cursor = end;
    }
    out.push_str(&text[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn renders_kbd_pairs_and_escapes_other_text() {
        let input = "<kbd>Enter</kbd> & <kbd><x></kbd> done";
        assert_eq!(
            placeholder_html(input),
            "<kbd class=\"ui-kbd__key\">Enter</kbd> &amp; <kbd class=\"ui-kbd__key\">&lt;x&gt;</kbd> done"
        );
        assert_eq!(placeholder_text(input), "Enter & <x> done");
        assert_eq!(placeholder_html("plain & <"), "plain &amp; &lt;");
    }

    #[core::prelude::v1::test]
    fn leaves_unclosed_or_empty_markup_escaped() {
        assert_eq!(placeholder_html("<kbd>open"), "&lt;kbd&gt;open");
        assert_eq!(placeholder_html("<kbd></kbd>"), "<kbd class=\"ui-kbd__key\"></kbd>");
    }
}