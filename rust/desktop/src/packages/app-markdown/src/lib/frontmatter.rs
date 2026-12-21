//! Port of packages/app-markdown/src/lib/frontmatter.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontmatterSplit {
    pub frontmatter: Option<String>,
    pub body: String,
}

fn opening_fence_len(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("---")?;
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if rest[i..].starts_with("\r\n") {
        Some(3 + i + 2)
    } else if rest[i..].starts_with('\n') {
        Some(3 + i + 1)
    } else {
        None
    }
}

fn is_closing_fence(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("---") else { return false };
    rest.bytes().all(|b| b == b' ' || b == b'\t')
}

pub fn split_frontmatter(text: &str) -> FrontmatterSplit {
    let Some(open_len) = opening_fence_len(text) else {
        return FrontmatterSplit { frontmatter: None, body: text.to_string() };
    };
    let mut pos = open_len;
    let content_start = pos;
    while pos <= text.len() {
        let mut line_end = text[pos..].find('\n').map(|i| pos + i).unwrap_or(text.len());
        let mut line = &text[pos..line_end];
        if let Some(stripped) = line.strip_suffix('\r') {
            line = stripped;
        }
        if is_closing_fence(line) {
            let frontmatter = &text[content_start..pos];
            if frontmatter.is_empty() {
                return FrontmatterSplit { frontmatter: None, body: text.to_string() };
            }
            let body = if line_end < text.len() {
                line_end += 1;
                text[line_end..].to_string()
            } else {
                String::new()
            };
            return FrontmatterSplit { frontmatter: Some(frontmatter.to_string()), body };
        }
        if line_end == text.len() {
            break;
        }
        pos = line_end + 1;
    }
    FrontmatterSplit { frontmatter: None, body: text.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn splits_valid_frontmatter() {
        let split = split_frontmatter("---\ntitle: Hi\n---\nBody\n");
        assert_eq!(split.frontmatter.as_deref(), Some("title: Hi\n"));
        assert_eq!(split.body, "Body\n");
    }

    #[core::prelude::v1::test]
    fn ignores_unclosed_empty_or_inline_fences() {
        let text = "---\ntitle: Hi\n";
        assert_eq!(split_frontmatter(text), FrontmatterSplit { frontmatter: None, body: text.to_string() });
        let empty = "---\n---\nbody";
        assert_eq!(split_frontmatter(empty), FrontmatterSplit { frontmatter: None, body: empty.to_string() });
        let inline = "--- title\nbody";
        assert_eq!(split_frontmatter(inline), FrontmatterSplit { frontmatter: None, body: inline.to_string() });
    }
}