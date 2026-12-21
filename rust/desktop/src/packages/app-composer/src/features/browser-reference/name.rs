use crate::packages::app_composer::src::model::graphemes::{split_graphemes, truncate_graphemes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserTargetNameKind {
    Button,
    Input,
    Image,
    Link,
    Heading,
    Element,
    Region,
}

impl BrowserTargetNameKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Input => "input",
            Self::Image => "image",
            Self::Link => "link",
            Self::Heading => "heading",
            Self::Element => "element",
            Self::Region => "region",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BrowserCaptureTarget {
    pub kind: String,
    pub tag_name: String,
    pub role: Option<String>,
    pub accessible_name: Option<String>,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserTargetName {
    pub kind: BrowserTargetNameKind,
    pub name: Option<String>,
}

fn collapse_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn browser_target_name(target: &BrowserCaptureTarget) -> BrowserTargetName {
    if target.kind == "region" {
        return BrowserTargetName { kind: BrowserTargetNameKind::Region, name: None };
    }
    let tag = target.tag_name.to_lowercase();
    let role = target.role.as_deref().unwrap_or("").to_lowercase();
    let kind = if role == "button" || tag == "button" {
        BrowserTargetNameKind::Button
    } else if role == "img" || tag == "img" {
        BrowserTargetNameKind::Image
    } else if role == "link" || tag == "a" {
        BrowserTargetNameKind::Link
    } else if role == "heading"
        || (tag.len() == 2
            && tag.starts_with('h')
            && matches!(tag.as_bytes()[1], b'1'..=b'6'))
    {
        BrowserTargetNameKind::Heading
    } else if matches!(
        role.as_str(),
        "textbox" | "searchbox" | "combobox" | "checkbox" | "radio" | "switch" | "slider"
    ) || matches!(tag.as_str(), "input" | "textarea" | "select")
    {
        BrowserTargetNameKind::Input
    } else {
        BrowserTargetNameKind::Element
    };
    if let Some(raw) = target.accessible_name.as_deref() {
        let accessible = collapse_whitespace(raw);
        if !accessible.is_empty() {
            return BrowserTargetName { kind, name: Some(truncate_graphemes(&accessible, 32)) };
        }
    }
    if let Some(raw_text) = target.text.as_deref() {
        let visible = raw_text.trim();
        if !visible.is_empty()
            && (kind != BrowserTargetNameKind::Element || matches!(tag.as_str(), "span" | "p" | "label"))
            && !visible.contains('\r')
            && !visible.contains('\n')
            && split_graphemes(visible).len() <= 64
        {
            return BrowserTargetName {
                kind,
                name: Some(truncate_graphemes(&collapse_whitespace(visible), 32)),
            };
        }
    }
    BrowserTargetName { kind, name: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(kind: &str, tag: &str, role: Option<&str>, accessible: Option<&str>, text: Option<&str>) -> BrowserCaptureTarget {
        BrowserCaptureTarget {
            kind: kind.to_string(),
            tag_name: tag.to_string(),
            role: role.map(str::to_string),
            accessible_name: accessible.map(str::to_string),
            text: text.map(str::to_string),
        }
    }

    #[core::prelude::v1::test]
    fn classifies_region_and_named_controls() {
        let region = target("region", "div", None, Some("ignored"), None);
        let named = browser_target_name(&region);
        assert_eq!(named.kind, BrowserTargetNameKind::Region);
        assert_eq!(named.name, None);

        let button = target("element", "DIV", Some("button"), Some("  Save   changes  "), None);
        let named = browser_target_name(&button);
        assert_eq!(named.kind, BrowserTargetNameKind::Button);
        assert_eq!(named.name.as_deref(), Some("Save changes"));
    }

    #[core::prelude::v1::test]
    fn falls_back_to_visible_text_only_for_eligible_tags() {
        let heading = target("element", "h2", None, None, Some("Release notes"));
        let named = browser_target_name(&heading);
        assert_eq!(named.kind, BrowserTargetNameKind::Heading);
        assert_eq!(named.name.as_deref(), Some("Release notes"));

        let div = target("element", "div", None, None, Some("plain div"));
        assert_eq!(browser_target_name(&div).name, None);

        let multiline = target("element", "p", None, None, Some("line1\nline2"));
        assert_eq!(browser_target_name(&multiline).name, None);
    }
}