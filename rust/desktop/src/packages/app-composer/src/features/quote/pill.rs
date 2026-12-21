//! Port of `packages/app-composer/src/features/quote/pill.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::shared::icons::icon_svg;
use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/app-composer/src/features/quote/pill.ts";
pub const TS_LINES: usize = 31;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuoteAttrs {
    pub text: String,
    pub source: Option<String>,
    pub comment: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PillChildSpec {
    pub class_name: String,
    pub attributes: BTreeMap<String, String>,
    pub inner_html: Option<String>,
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PillSpec {
    pub tag: &'static str,
    pub class_name: String,
    pub datasets: BTreeMap<String, String>,
    pub attributes: BTreeMap<String, String>,
    pub children: Vec<PillChildSpec>,
}

pub fn quote_icon_svg() -> String {
    icon_svg("quote", "sm")
}

pub fn build_quote_pill(attrs: &QuoteAttrs) -> PillSpec {
    let mut datasets = BTreeMap::new();
    datasets.insert("quoteText".to_string(), attrs.text.clone());
    if let Some(source) = attrs.source.as_ref().filter(|s| !s.is_empty()) {
        datasets.insert("quoteSource".to_string(), source.clone());
    }
    let comment_text = attrs.comment.as_ref().filter(|c| !c.is_empty());
    let aria_label = match comment_text {
        Some(comment) => format!("{}\n{}", attrs.text, comment),
        None => attrs.text.clone(),
    };
    let mut attributes = BTreeMap::new();
    attributes.insert("aria-label".to_string(), aria_label);

    let mut icon_attributes = BTreeMap::new();
    icon_attributes.insert("aria-hidden".to_string(), "true".to_string());
    let mut children = vec![
        PillChildSpec {
            class_name: "quote-pill-icon".to_string(),
            attributes: icon_attributes,
            inner_html: Some(quote_icon_svg()),
            text: None,
        },
        PillChildSpec {
            class_name: "quote-pill-name".to_string(),
            attributes: BTreeMap::new(),
            inner_html: None,
            text: Some(crate::packages::app_composer::src::model::wire_codec::quote_pill_label(&attrs.text)),
        },
    ];
    if let Some(comment) = comment_text {
        datasets.insert("quoteComment".to_string(), comment.clone());
        children.push(PillChildSpec {
            class_name: "quote-pill-comment".to_string(),
            attributes: BTreeMap::new(),
            inner_html: None,
            text: Some(crate::packages::app_composer::src::model::wire_codec::quote_pill_label(comment)),
        });
    }
    PillSpec { tag: "span", class_name: "quote-pill".to_string(), datasets, attributes, children }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_quote_pill_with_comment_and_source() {
        let spec = build_quote_pill(&QuoteAttrs {
            text: "hello".into(),
            source: Some("chat".into()),
            comment: Some("note".into()),
        });
        assert_eq!(spec.class_name, "quote-pill");
        assert_eq!(spec.datasets.get("quoteText").map(String::as_str), Some("hello"));
        assert_eq!(spec.datasets.get("quoteSource").map(String::as_str), Some("chat"));
        assert_eq!(spec.datasets.get("quoteComment").map(String::as_str), Some("note"));
        assert_eq!(spec.attributes.get("aria-label").unwrap(), "hello\nnote");
        assert_eq!(spec.children.len(), 3);
        assert_eq!(spec.children[0].inner_html, Some(quote_icon_svg()));
        assert_eq!(spec.children[2].text.as_deref(), Some("note"));
        let plain = build_quote_pill(&QuoteAttrs { text: "x".into(), source: Some(String::new()), comment: None });
        assert!(!plain.datasets.contains_key("quoteSource"));
        assert_eq!(plain.attributes.get("aria-label").unwrap(), "x");
        assert_eq!(plain.children.len(), 2);
    }
}