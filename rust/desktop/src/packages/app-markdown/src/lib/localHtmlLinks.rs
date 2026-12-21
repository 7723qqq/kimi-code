//! Port of packages/app-markdown/src/lib/localHtmlLinks.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::lib::file_url_path::file_url_path;

pub fn local_html_file_url(href: &str) -> Option<String> {
    if !href.to_ascii_lowercase().starts_with("file:") {
        return None;
    }
    let path_part = href.split(['?', '#']).next().unwrap_or(href);
    let lower = path_part.to_ascii_lowercase();
    if lower.ends_with(".html") || lower.ends_with(".htm") {
        Some(href.to_string())
    } else {
        None
    }
}

pub fn local_file_preview_path(href: &str) -> Option<String> {
    if !href.to_ascii_lowercase().starts_with("file:") || local_html_file_url(href).is_some() {
        return None;
    }
    file_url_path(href)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn classifies_file_urls() {
        assert_eq!(local_html_file_url("file:///tmp/a.HTML"), Some("file:///tmp/a.HTML".to_string()));
        assert_eq!(local_html_file_url("file:///tmp/a.txt"), None);
        assert_eq!(local_file_preview_path("file:///tmp/a.txt"), Some("/tmp/a.txt".to_string()));
        assert_eq!(local_file_preview_path("file:///tmp/a.html"), None);
        assert_eq!(local_file_preview_path("https://x.test/a.txt"), None);
    }
}