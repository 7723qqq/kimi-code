//! Port of `packages/app-markdown/src/Frontmatter.vue` (77 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_markdown::src::lib::frontmatter_metadata::{
    frontmatter_metadata, FrontmatterEntry,
};

pub const TS_SOURCE: &str = "packages/app-markdown/src/Frontmatter.vue";
pub const TS_LINES: usize = 77;

pub const TS_FUNCTIONS: &[&str] = &["parsedEntries", "shouldRenderSourceFallback"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub source: String,
}

pub fn parsed_entries(source: &str) -> Option<Vec<FrontmatterEntry>> {
    frontmatter_metadata(source)
}

pub fn should_render_source_fallback(source: &str) -> bool {
    frontmatter_metadata(source).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_frontmatter_entries_or_falls_back_to_source() {
        let entries = parsed_entries("title: Hello\ntags: [a, b]");
        assert!(entries.is_some());
        assert!(!should_render_source_fallback("title: Hello"));
        assert!(should_render_source_fallback("not: [valid"));
    }
}
