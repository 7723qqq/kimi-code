//! Port of `packages/app-composer/src/features/browser-reference/pill.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::features::quote::pill::{PillChildSpec, PillSpec};
use crate::packages::app_composer::src::model::graphemes::truncate_graphemes;
use crate::packages::app_composer::src::shared::icons::icon_svg;
use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/app-composer/src/features/browser-reference/pill.ts";
pub const TS_LINES: usize = 26;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserReferenceAttrs {
    pub ref_id: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserReference {
    pub comment: Option<String>,
}

pub fn render_browser_reference_pill(attrs: &BrowserReferenceAttrs, reference: Option<&BrowserReference>) -> PillSpec {
    let comment = reference.and_then(|r| r.comment.as_ref()).filter(|c| !c.is_empty());
    let aria_label = match comment {
        Some(comment) => format!("{}\n{}", attrs.label, comment),
        None => attrs.label.clone(),
    };
    let mut datasets = BTreeMap::new();
    datasets.insert("browserRefId".to_string(), attrs.ref_id.clone());
    let mut attributes = BTreeMap::new();
    attributes.insert("role".to_string(), "button".to_string());
    attributes.insert("tabindex".to_string(), "0".to_string());
    attributes.insert("aria-label".to_string(), aria_label);
    let mut icon_attributes = BTreeMap::new();
    icon_attributes.insert("aria-hidden".to_string(), "true".to_string());
    let mut children = vec![
        PillChildSpec {
            class_name: "quote-pill-icon".to_string(),
            attributes: icon_attributes,
            inner_html: Some(icon_svg("browser", "sm")),
            text: None,
        },
        PillChildSpec {
            class_name: "quote-pill-name".to_string(),
            attributes: BTreeMap::new(),
            inner_html: None,
            text: Some(truncate_graphemes(&attrs.label, 32)),
        },
    ];
    if let Some(comment) = comment {
        children.push(PillChildSpec {
            class_name: "quote-pill-comment".to_string(),
            attributes: BTreeMap::new(),
            inner_html: None,
            text: Some(truncate_graphemes(comment, 32)),
        });
    }
    PillSpec { tag: "span", class_name: "quote-pill browser-reference-pill".to_string(), datasets, attributes, children }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn renders_browser_reference_pill() {
        let attrs = BrowserReferenceAttrs { ref_id: "r1".into(), label: "Example page".into() };
        let spec = render_browser_reference_pill(&attrs, Some(&BrowserReference { comment: Some("look here".into()) }));
        assert_eq!(spec.class_name, "quote-pill browser-reference-pill");
        assert_eq!(spec.datasets.get("browserRefId").map(String::as_str), Some("r1"));
        assert_eq!(spec.attributes.get("role").map(String::as_str), Some("button"));
        assert_eq!(spec.attributes.get("tabindex").map(String::as_str), Some("0"));
        assert_eq!(spec.attributes.get("aria-label").unwrap(), "Example page\nlook here");
        assert_eq!(spec.children.len(), 3);
        assert_eq!(spec.children[0].inner_html, Some(icon_svg("browser", "sm")));
        assert_eq!(spec.children[1].text.as_deref(), Some("Example page"));
        assert_eq!(spec.children[2].text.as_deref(), Some("look here"));
        let plain = render_browser_reference_pill(&attrs, None);
        assert_eq!(plain.attributes.get("aria-label").unwrap(), "Example page");
        assert_eq!(plain.children.len(), 2);
    }
}