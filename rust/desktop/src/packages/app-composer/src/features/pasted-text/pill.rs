//! Port of `packages/app-composer/src/features/pasted-text/pill.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::features::quote::pill::{PillChildSpec, PillSpec};
use crate::packages::app_composer::src::model::wire_codec::{pasted_text_line_count, pasted_text_pill_label};
use crate::packages::app_composer::src::shared::icons::icon_svg;
use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/app-composer/src/features/pasted-text/pill.ts";
pub const TS_LINES: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PastedTextAttrs {
    pub text: String,
}

pub type PastedTextMeta = Box<dyn Fn(usize) -> String>;

pub fn pasted_text_icon_svg() -> String {
    icon_svg("text", "sm")
}

pub fn build_pasted_text_pill(attrs: &PastedTextAttrs, meta: Option<&PastedTextMeta>) -> PillSpec {
    let mut datasets = BTreeMap::new();
    datasets.insert("pastedText".to_string(), attrs.text.clone());
    let label = pasted_text_pill_label(&attrs.text);
    let meta_text = meta.map(|m| m(pasted_text_line_count(&attrs.text)));
    let aria_label = match &meta_text {
        Some(meta) => format!("{label} · {meta}"),
        None => label.clone(),
    };
    let mut attributes = BTreeMap::new();
    attributes.insert("aria-label".to_string(), aria_label);
    let mut icon_attributes = BTreeMap::new();
    icon_attributes.insert("aria-hidden".to_string(), "true".to_string());
    let mut children = vec![
        PillChildSpec {
            class_name: "quote-pill-icon".to_string(),
            attributes: icon_attributes,
            inner_html: Some(pasted_text_icon_svg()),
            text: None,
        },
        PillChildSpec {
            class_name: "quote-pill-name".to_string(),
            attributes: BTreeMap::new(),
            inner_html: None,
            text: Some(label),
        },
    ];
    if let Some(meta_text) = meta_text {
        children.push(PillChildSpec {
            class_name: "quote-pill-comment".to_string(),
            attributes: BTreeMap::new(),
            inner_html: None,
            text: Some(meta_text),
        });
    }
    PillSpec { tag: "span", class_name: "quote-pill pasted-text-pill".to_string(), datasets, attributes, children }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_pill_with_meta() {
        let attrs = PastedTextAttrs { text: "line1\nline2\nline3".into() };
        let meta: PastedTextMeta = Box::new(|n| format!("{n} lines"));
        let spec = build_pasted_text_pill(&attrs, Some(&meta));
        assert_eq!(spec.class_name, "quote-pill pasted-text-pill");
        assert_eq!(spec.datasets.get("pastedText"), Some(&attrs.text));
        assert_eq!(pasted_text_line_count(&attrs.text), 3);
        assert!(spec.attributes.get("aria-label").unwrap().ends_with(" · 3 lines"));
        assert_eq!(spec.children.len(), 3);
        assert_eq!(spec.children[1].text.as_deref(), Some(pasted_text_pill_label(&attrs.text).as_str()));
        assert_eq!(spec.children[2].text.as_deref(), Some("3 lines"));
        let plain = build_pasted_text_pill(&attrs, None);
        assert_eq!(plain.children.len(), 2);
        assert_eq!(plain.attributes.get("aria-label").unwrap(), &pasted_text_pill_label(&attrs.text));
    }
}