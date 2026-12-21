//! Port of packages/app-markdown/src/lib/markdownPerformance.ts.

use super::code_fences::code_fences;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownRenderPlan {
    pub render_code_blocks_as_pre: bool,
    pub code_fence_count: usize,
    pub code_chars: usize,
}

const HEAVY_TEXT_CHARS: usize = 120_000;
const HEAVY_CODE_CHARS: usize = 60_000;
const HEAVY_CODE_FENCES: usize = 32;
const HEAVY_SINGLE_FENCE_CHARS: usize = 30_000;

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

pub fn markdown_render_plan(text: &str) -> MarkdownRenderPlan {
    let mut code_fence_count = 0usize;
    let mut code_chars = 0usize;
    let mut longest_fence = 0usize;
    for fence in code_fences(text) {
        let length = if fence.content_end >= fence.content_start
            && fence.content_end <= text.len()
            && text.is_char_boundary(fence.content_start)
            && text.is_char_boundary(fence.content_end)
        {
            utf16_len(&text[fence.content_start..fence.content_end])
        } else {
            0
        };
        code_fence_count += 1;
        code_chars += length;
        longest_fence = longest_fence.max(length);
    }
    let heavy = utf16_len(text) >= HEAVY_TEXT_CHARS
        || code_chars >= HEAVY_CODE_CHARS
        || code_fence_count >= HEAVY_CODE_FENCES
        || longest_fence >= HEAVY_SINGLE_FENCE_CHARS;
    MarkdownRenderPlan {
        render_code_blocks_as_pre: heavy,
        code_fence_count,
        code_chars,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn plans_light_documents() {
        let plan = markdown_render_plan("hello\n```ts\nconst a = 1;\n```\nworld");
        assert_eq!(plan.code_fence_count, 1);
        assert_eq!(plan.code_chars, 12);
        assert!(!plan.render_code_blocks_as_pre);
        assert!(!markdown_render_plan("plain").render_code_blocks_as_pre);
    }

    #[core::prelude::v1::test]
    fn marks_heavy_documents() {
        let text = format!("```\n{}\n```", "a".repeat(30_000));
        let plan = markdown_render_plan(&text);
        assert!(plan.render_code_blocks_as_pre);
        assert_eq!(plan.code_chars, 30_000);
        let many: String = (0..32).map(|_| "```\nx\n```\n").collect();
        assert!(markdown_render_plan(&many).render_code_blocks_as_pre);
        assert!(markdown_render_plan(&"x".repeat(HEAVY_TEXT_CHARS)).render_code_blocks_as_pre);
    }
}