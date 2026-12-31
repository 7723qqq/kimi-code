//! Port of `packages/app-composer/src/features/link/pill.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

use super::url::{
    is_link_kind, parse_http_url, LinkAttrs, MAX_LINK_LABEL_LENGTH,
};
use crate::packages::app_composer::src::features::quote::pill::{PillChildSpec, PillSpec};
use crate::packages::app_composer::src::shared::icons::icon_svg;

pub const TS_SOURCE: &str = "packages/app-composer/src/features/link/pill.ts";
pub const TS_LINES: usize = 40;

pub fn link_icon_svg(kind: &str) -> String {
    icon_svg(if kind == "web" { "link" } else { kind }, "sm")
}

pub fn update_link_pill_element(pill: &mut PillSpec, attrs: &LinkAttrs) {
    pill.datasets.insert("linkHref".to_string(), attrs.href.clone());
    pill.datasets.insert("linkLabel".to_string(), attrs.label.clone());
    pill.datasets.insert("linkKind".to_string(), attrs.kind.clone());
    if attrs.custom_label == Some(true) {
        pill.datasets.insert("linkCustomLabel".to_string(), "true".to_string());
    } else {
        pill.datasets.remove("linkCustomLabel");
    }
    pill.attributes
        .insert("aria-label".to_string(), format!("{} ({})", attrs.label, attrs.href));
    for child in pill.children.iter_mut() {
        if child.class_name == "mention-pill-icon" {
            child.inner_html = Some(link_icon_svg(&attrs.kind));
        }
        if child.class_name == "mention-pill-name" {
            child.text = Some(attrs.label.clone());
        }
    }
}

pub fn build_link_pill(attrs: &LinkAttrs) -> PillSpec {
    let mut icon_attributes = BTreeMap::new();
    icon_attributes.insert("aria-hidden".to_string(), "true".to_string());
    let mut pill = PillSpec {
        tag: "span",
        class_name: "mention-pill link-pill".to_string(),
        datasets: BTreeMap::new(),
        attributes: BTreeMap::new(),
        children: vec![
            PillChildSpec {
                class_name: "mention-pill-icon".to_string(),
                attributes: icon_attributes,
                inner_html: None,
                text: None,
            },
            PillChildSpec {
                class_name: "mention-pill-name".to_string(),
                attributes: BTreeMap::new(),
                inner_html: None,
                text: None,
            },
        ],
    };
    update_link_pill_element(&mut pill, attrs);
    pill
}

pub fn link_attrs_from_element(pill: &PillSpec) -> Option<LinkAttrs> {
    let href = pill.datasets.get("linkHref")?;
    let label = pill.datasets.get("linkLabel")?;
    let kind = pill.datasets.get("linkKind")?;
    if href.is_empty()
        || parse_http_url(href).is_none()
        || label.is_empty()
        || label.encode_utf16().count() > MAX_LINK_LABEL_LENGTH
        || !is_link_kind(Some(kind.as_str()))
    {
        return None;
    }
    Some(LinkAttrs {
        href: href.clone(),
        label: label.clone(),
        kind: kind.clone(),
        custom_label: (pill.datasets.get("linkCustomLabel").map(String::as_str) == Some("true")).then_some(true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attrs(kind: &str) -> LinkAttrs {
        LinkAttrs {
            href: "https://github.com/example-org/example-repo/pull/5501".into(),
            label: "#5501 Add link pills".into(),
            kind: kind.into(),
            custom_label: None,
        }
    }

    #[core::prelude::v1::test]
    fn builds_and_reads_back_link_pills() {
        for (kind, icon) in [("web", "link"), ("github", "github"), ("gitlab", "gitlab")] {
            let attrs = attrs(kind);
            let pill = build_link_pill(&attrs);
            assert_eq!(pill.tag, "span");
            assert_eq!(pill.class_name, "mention-pill link-pill");
            assert_eq!(pill.datasets.get("linkHref").map(String::as_str), Some(attrs.href.as_str()));
            assert_eq!(pill.datasets.get("linkLabel").map(String::as_str), Some(attrs.label.as_str()));
            assert_eq!(pill.datasets.get("linkKind").map(String::as_str), Some(kind));
            assert!(!pill.datasets.contains_key("linkCustomLabel"));
            assert_eq!(
                pill.attributes.get("aria-label").map(String::as_str),
                Some(format!("{} ({})", attrs.label, attrs.href).as_str())
            );
            assert_eq!(pill.children[0].attributes.get("aria-hidden").map(String::as_str), Some("true"));
            assert_eq!(pill.children[0].inner_html.as_deref(), Some(link_icon_svg(kind).as_str()));
            assert_eq!(pill.children[1].text.as_deref(), Some(attrs.label.as_str()));
            assert_eq!(link_icon_svg(kind), icon_svg(icon, "sm"));
            assert_eq!(link_attrs_from_element(&pill), Some(attrs));
        }
        let mut custom = attrs("web");
        custom.custom_label = Some(true);
        let pill = build_link_pill(&custom);
        assert_eq!(pill.datasets.get("linkCustomLabel").map(String::as_str), Some("true"));
        assert_eq!(link_attrs_from_element(&pill), Some(custom));
    }

    #[core::prelude::v1::test]
    fn updates_existing_pills_and_rejects_invalid_datasets() {
        let mut pill = build_link_pill(&attrs("web"));
        let mut next = attrs("github");
        next.label = "Renamed".into();
        next.custom_label = Some(true);
        update_link_pill_element(&mut pill, &next);
        assert_eq!(pill.datasets.get("linkCustomLabel").map(String::as_str), Some("true"));
        assert_eq!(pill.children[1].text.as_deref(), Some("Renamed"));
        assert_eq!(pill.children[0].inner_html.as_deref(), Some(link_icon_svg("github").as_str()));
        update_link_pill_element(&mut pill, &attrs("web"));
        assert!(!pill.datasets.contains_key("linkCustomLabel"));

        let mut invalid = build_link_pill(&attrs("web"));
        invalid.datasets.insert("linkHref".into(), "not a url".into());
        assert_eq!(link_attrs_from_element(&invalid), None);
        let mut wrong_kind = build_link_pill(&attrs("web"));
        wrong_kind.datasets.insert("linkKind".into(), "unknown".into());
        assert_eq!(link_attrs_from_element(&wrong_kind), None);
        let mut no_label = build_link_pill(&attrs("web"));
        no_label.datasets.remove("linkLabel");
        assert_eq!(link_attrs_from_element(&no_label), None);
    }
}
