//! Port of packages/app-markdown/src/lib/streamingLinkGuard.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_composer::src::model::link_codec::unescape_link_dest;
use crate::packages::app_composer::src::model::wire_codec::{
    classify_mention_href, mention_action_line, mention_action_path, mention_action_suffix,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamingLinkAction {
    OpenFile {
        path: String,
        line: Option<u64>,
        url_suffix: Option<String>,
    },
    OpenExternal {
        url: String,
    },
    Passthrough,
    Swallow,
}

pub fn streaming_link_action(href: &str, can_open_file: bool) -> StreamingLinkAction {
    if href.starts_with('#') {
        return StreamingLinkAction::Passthrough;
    }
    if let Some(kind) = classify_mention_href(href) {
        if kind == "file" && can_open_file {
            let line = mention_action_line(href);
            let url_suffix = mention_action_suffix(href);
            return StreamingLinkAction::OpenFile {
                path: unescape_link_dest(&mention_action_path(href), false),
                line,
                url_suffix: if url_suffix.is_empty() {
                    None
                } else {
                    Some(url_suffix)
                },
            };
        }
        return StreamingLinkAction::Swallow;
    }
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return StreamingLinkAction::OpenExternal {
            url: href.to_string(),
        };
    }
    StreamingLinkAction::Swallow
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn passes_anchors_and_opens_external_links() {
        assert_eq!(streaming_link_action("#top", true), StreamingLinkAction::Passthrough);
        assert_eq!(
            streaming_link_action("HTTPS://example.com/x", false),
            StreamingLinkAction::OpenExternal {
                url: "HTTPS://example.com/x".to_string()
            }
        );
        assert_eq!(streaming_link_action("mailto:a@b.c", true), StreamingLinkAction::Swallow);
    }

    #[core::prelude::v1::test]
    fn opens_file_mentions_with_line_and_suffix() {
        let action = streaming_link_action("src/a%20b.ts:12?view=diff", true);
        assert_eq!(
            action,
            StreamingLinkAction::OpenFile {
                path: "src/a b.ts".to_string(),
                line: Some(12),
                url_suffix: Some("?view=diff".to_string()),
            }
        );
        assert_eq!(
            streaming_link_action("src/dir/", true),
            StreamingLinkAction::Swallow
        );
        assert_eq!(
            streaming_link_action("src/dir/", false),
            StreamingLinkAction::Swallow
        );
    }

    #[core::prelude::v1::test]
    fn swallows_mentions_when_file_open_unavailable() {
        assert_eq!(
            streaming_link_action("src/a.ts:3", false),
            StreamingLinkAction::Swallow
        );
        assert_eq!(
            streaming_link_action("kimi-code://skill/demo?path=x", true),
            StreamingLinkAction::Swallow
        );
    }
}