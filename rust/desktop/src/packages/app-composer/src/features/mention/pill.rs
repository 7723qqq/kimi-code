//! Port of `packages/app-composer/src/features/mention/pill.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::features::mention::icons::mention_icon_svg;
use crate::packages::app_composer::src::features::quote::pill::{PillChildSpec, PillSpec};
use crate::packages::app_composer::src::model::graphemes::{split_graphemes, truncate_graphemes};
use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/app-composer/src/features/mention/pill.ts";
pub const TS_LINES: usize = 42;
pub const MENTION_NAME_MAX: usize = 32;

pub use crate::packages::app_composer::src::model::graphemes::truncate_graphemes as export_truncate_graphemes;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MentionAttrs {
    pub kind: String,
    pub name: String,
    pub path: String,
}

pub fn truncate_mention_name_to(name: &str, cap: usize) -> String {
    let chars = split_graphemes(name);
    if chars.len() <= cap {
        return name.to_string();
    }
    let dot = name.rfind('.');
    let ext = match dot {
        Some(index) if index > 0 => split_graphemes(&name[index..]),
        _ => Vec::new(),
    };
    let tail = ext.len() + 4;
    let head = cap as isize - 1 - tail as isize;
    if head < 2 {
        return truncate_graphemes(name, cap);
    }
    let head = head as usize;
    let mut out: String = chars[..head].concat();
    out.push('…');
    out.push_str(&chars[chars.len() - tail..].concat());
    out
}

pub fn truncate_mention_name(name: &str) -> String {
    truncate_mention_name_to(name, MENTION_NAME_MAX)
}

pub fn build_mention_pill(attrs: &MentionAttrs) -> PillSpec {
    let mut datasets = BTreeMap::new();
    datasets.insert("mentionKind".to_string(), attrs.kind.clone());
    datasets.insert("mentionName".to_string(), attrs.name.clone());
    if !attrs.path.is_empty() {
        datasets.insert("mentionPath".to_string(), attrs.path.clone());
    }
    let mut icon_attributes = BTreeMap::new();
    icon_attributes.insert("aria-hidden".to_string(), "true".to_string());
    let children = vec![
        PillChildSpec {
            class_name: "mention-pill-icon".to_string(),
            attributes: icon_attributes,
            inner_html: Some(mention_icon_svg(&attrs.kind, &attrs.path, Some(&attrs.name))),
            text: None,
        },
        PillChildSpec {
            class_name: "mention-pill-name".to_string(),
            attributes: BTreeMap::new(),
            inner_html: None,
            text: Some(truncate_mention_name(&attrs.name)),
        },
    ];
    PillSpec {
        tag: "span",
        class_name: format!("mention-pill mention-{}", attrs.kind),
        datasets,
        attributes: BTreeMap::new(),
        children,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn truncates_names_and_builds_pill() {
        assert_eq!(truncate_mention_name("short.txt"), "short.txt");
        let long = "a".repeat(40) + ".verylongextension";
        let truncated = truncate_mention_name(&long);
        assert!(split_graphemes(&truncated).len() <= MENTION_NAME_MAX);
        assert!(truncated.contains('…'));
        let attrs = MentionAttrs { kind: "file".into(), name: "main.rs".into(), path: "/src/main.rs".into() };
        let spec = build_mention_pill(&attrs);
        assert_eq!(spec.class_name, "mention-pill mention-file");
        assert_eq!(spec.datasets.get("mentionPath").map(String::as_str), Some("/src/main.rs"));
        assert_eq!(spec.children.len(), 2);
        assert_eq!(spec.children[1].text.as_deref(), Some("main.rs"));
        let folder = build_mention_pill(&MentionAttrs { kind: "folder".into(), name: "src".into(), path: String::new() });
        assert!(!folder.datasets.contains_key("mentionPath"));
    }
}