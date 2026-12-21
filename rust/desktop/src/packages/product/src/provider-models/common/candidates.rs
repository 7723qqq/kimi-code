//! Port of packages/product/src/provider-models/common/candidates.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "packages/product/src/provider-models/common/candidates.ts";

const KNOWN_COMPAT_SUFFIXES: &[&str] = &[
    "/api/claudecode",
    "/api/anthropic",
    "/apps/anthropic",
    "/api/coding",
    "/claudecode",
    "/anthropic",
    "/step_plan",
    "/coding",
    "/claude",
];

fn ends_with_version_segment(url: &str) -> bool {
    let last = match url.rfind('/') {
        Some(idx) => &url[idx + 1..],
        None => url,
    };
    let mut chars = last.chars();
    match chars.next() {
        Some('v') => {
            let rest: String = chars.collect();
            !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
        }
        _ => false,
    }
}

fn strip_compat_suffix(base_url: &str) -> Option<&str> {
    for suffix in KNOWN_COMPAT_SUFFIXES {
        if let Some(stripped) = base_url.strip_suffix(suffix) {
            return Some(stripped);
        }
    }
    None
}

pub fn build_models_url_candidates(base_url: &str, r#type: &str) -> Vec<String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() || r#type == "vertexai" {
        return Vec::new();
    }
    if r#type == "google-genai" {
        return vec![format!("{trimmed}/v1beta/models")];
    }
    let mut candidates: Vec<String> = Vec::new();
    if ends_with_version_segment(trimmed) {
        candidates.push(format!("{trimmed}/models"));
        if !trimmed.ends_with("/v1") {
            candidates.push(format!("{trimmed}/v1/models"));
        }
    } else {
        candidates.push(format!("{trimmed}/v1/models"));
    }
    if let Some(stripped) = strip_compat_suffix(trimmed) {
        let root = stripped.trim_end_matches('/');
        if !root.is_empty() && root.contains("://") {
            candidates.push(format!("{root}/v1/models"));
            candidates.push(format!("{root}/models"));
        }
    }
    let mut out: Vec<String> = Vec::new();
    for c in candidates {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{TS_SOURCE, build_models_url_candidates};

    #[core::prelude::v1::test]
    fn version_segment_and_compat_suffix() {
        assert_eq!(
            build_models_url_candidates("https://api.openai.com/v1/", "openai"),
            vec!["https://api.openai.com/v1/models"]
        );
        assert_eq!(
            build_models_url_candidates("https://api.anthropic.com", "anthropic"),
            vec!["https://api.anthropic.com/v1/models"]
        );
        // wait: anthropic has no compat suffix; root candidates only from suffix strip
        assert!(build_models_url_candidates("  ", "openai").is_empty());
        assert!(build_models_url_candidates("https://x", "vertexai").is_empty());
        assert_eq!(
            build_models_url_candidates("https://x/v1beta", "google-genai"),
            vec!["https://x/v1beta/v1beta/models"]
        );
    }

    #[core::prelude::v1::test]
    fn compat_suffix_adds_root_candidates() {
        assert_eq!(
            build_models_url_candidates("https://api.moonshot.cn/anthropic", "anthropic"),
            vec![
                "https://api.moonshot.cn/anthropic/v1/models",
                "https://api.moonshot.cn/v1/models",
                "https://api.moonshot.cn/models"
            ]
        );
    }
}