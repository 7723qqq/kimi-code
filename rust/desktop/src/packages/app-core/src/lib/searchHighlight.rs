//! Port of packages/app-core/src/lib/searchHighlight.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn path_search_key(value: &str) -> String {
    value.replace('\\', "/").to_lowercase()
}

fn head(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= n {
        s.to_string()
    } else {
        format!("{}…", chars[..n].iter().collect::<String>())
    }
}

pub fn snippet(text: &str, query: &str, radius: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return String::new();
    }
    let q = query.trim();
    if q.is_empty() {
        return head(&flat, radius * 2);
    }
    let chars: Vec<char> = flat.chars().collect();
    let qchars: Vec<char> = q.to_lowercase().chars().collect();
    let lower: Vec<char> = flat.to_lowercase().chars().collect();
    if qchars.len() > lower.len() {
        return head(&flat, radius * 2);
    }
    let idx = (0..=lower.len().saturating_sub(qchars.len()))
        .find(|start| lower[*start..*start + qchars.len()] == qchars[..]);
    let Some(idx) = idx else {
        return head(&flat, radius * 2);
    };
    let start = idx.saturating_sub(radius);
    let end = (idx + qchars.len() + radius).min(chars.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&chars[start..end]);
    if end < chars.len() {
        out.push('…');
    }
    out
}

pub fn highlight_html(text: &str, query: &str) -> String {
    let q = query.trim();
    if q.is_empty() {
        return escape_html(text);
    }
    let needle: Vec<char> = q.to_lowercase().chars().collect();
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut last = 0;
    while i + needle.len() <= chars.len() {
        let matches = (0..needle.len()).all(|k| {
            let a = chars[i + k].to_lowercase().next().unwrap_or('\0');
            let b = needle[k];
            a == b || ((a == '\\' || a == '/') && (b == '\\' || b == '/'))
        });
        if matches {
            out.push_str(&escape_html(&chars[last..i].iter().collect::<String>()));
            out.push_str("<mark>");
            out.push_str(&escape_html(&chars[i..i + needle.len()].iter().collect::<String>()));
            out.push_str("</mark>");
            i += needle.len();
            last = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&escape_html(&chars[last..].iter().collect::<String>()));
    out
}

pub fn escape_reg_exp(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '.' | '*' | '+' | '?' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn escapes_and_indexes_paths() {
        assert_eq!(escape_html("<a href=\"x\">&'</a>"), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;&lt;/a&gt;");
        assert_eq!(path_search_key("C:\\Repo\\Src"), "c:/repo/src");
    }

    #[core::prelude::v1::test]
    fn builds_snippet_and_highlight() {
        assert_eq!(snippet("hello   world", "", 5), "hello worl…");
        let s = snippet("0123456789 target 0123456789", "TARGET", 4);
        assert_eq!(s, "…789 target 012…");
        assert_eq!(highlight_html("a < b target", "target"), "a &lt; b <mark>target</mark>");
        assert_eq!(highlight_html("src\\a.ts", "src/a"), "<mark>src\\a</mark>.ts");
        assert_eq!(highlight_html("a&b", ""), "a&amp;b");
    }
}