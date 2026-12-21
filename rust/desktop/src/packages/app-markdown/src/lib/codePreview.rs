//! Port of packages/app-markdown/src/lib/codePreview.ts.

use super::code_fences::code_fences;

pub fn markdown_fence_sources(text: &str) -> Vec<String> {
    code_fences(text)
        .into_iter()
        .filter(|fence| is_markdown_info(&fence.info))
        .filter_map(|fence| {
            if fence.content_end <= text.len()
                && fence.content_start <= fence.content_end
                && text.is_char_boundary(fence.content_start)
                && text.is_char_boundary(fence.content_end)
            {
                Some(text[fence.content_start..fence.content_end].to_string())
            } else {
                None
            }
        })
        .collect()
}

fn is_markdown_info(info: &str) -> bool {
    let trimmed = info.trim().to_ascii_lowercase();
    if let Some(rest) = trimmed.strip_prefix("markdown") {
        return rest.is_empty() || rest.chars().next().is_some_and(char::is_whitespace);
    }
    if let Some(rest) = trimmed.strip_prefix("md") {
        return rest.is_empty() || rest.chars().next().is_some_and(char::is_whitespace);
    }
    false
}

pub fn is_markdown_code_header(title: Option<&str>, caption: Option<&str>) -> bool {
    let matches = |text: Option<&str>| {
        text.is_some_and(|value| {
            let trimmed = value.trim().to_ascii_lowercase();
            trimmed == "markdown" || trimmed == "md"
        })
    };
    matches(title) || matches(caption)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn extracts_markdown_fences_only() {
        let text = "```md\n# title\n```\n```ts\ncode\n```\n~~~markdown extra\nbody\n~~~";
        assert_eq!(markdown_fence_sources(text), vec!["# title".to_string(), "body".to_string()]);
        assert!(markdown_fence_sources("```ts\ncode\n```").is_empty());
    }

    #[core::prelude::v1::test]
    fn recognizes_markdown_code_headers() {
        assert!(is_markdown_code_header(Some("MD"), None));
        assert!(is_markdown_code_header(None, Some(" markdown ")));
        assert!(!is_markdown_code_header(Some("markdownx"), Some("js")));
        assert!(!is_markdown_code_header(None, None));
    }
}