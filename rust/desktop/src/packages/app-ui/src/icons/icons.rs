//! Port of `packages/app-ui/src/icons/icons.ts` (1029 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/icons/icons.ts";
pub const TS_LINES: usize = 1029;

pub const TS_FUNCTIONS: &[&str] = &["getIcon", "iconSvg"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("IconEntry", "interface"),
    ("IconName", "type"),
    ("getIcon", "function"),
    ("iconSvg", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IconEntry {
    pub component: Value,
    pub svg: String,
}
pub type IconName = Value;

use crate::packages::app_ui::src::icon_resolver::IconSize;

/// TS `applySize`: strip existing width/height attributes from the opening
/// `<svg>` tag, then add the `kw-icon` class and the requested pixel size.
pub fn apply_size(svg: &str, px: f64) -> String {
    let Some(tag_end) = svg.find('>') else {
        return svg.to_string();
    };
    let (tag, rest) = svg.split_at(tag_end);
    if !tag.starts_with("<svg") {
        return svg.to_string();
    }
    let stripped: String = strip_size_attributes(tag);
    let px = if px.fract() == 0.0 { format!("{}", px as i64) } else { format!("{px}") };
    let attributes = format!(" class=\"kw-icon\" width=\"{px}\" height=\"{px}\" aria-hidden=\"true\"");
    // TS replaces `^<svg\b` with `<svg ...attrs`, so the new attributes precede
    // whatever the opening tag already carried.
    let body = stripped.strip_prefix("<svg").unwrap_or(&stripped);
    format!("<svg{attributes}{body}{rest}")
}

/// Removes every ` width="..."` / ` height="..."` attribute (preceded by
/// whitespace) from the opening tag.
fn strip_size_attributes(tag: &str) -> String {
    let mut out = String::new();
    let bytes = tag.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let is_size_attr = bytes[i] == b' '
            && (tag[i + 1..].starts_with("width=\"") || tag[i + 1..].starts_with("height=\""));
        if is_size_attr {
            if let Some(eq) = tag[i..].find('=') {
                let value_start = i + eq + 1;
                if tag[value_start..].starts_with('"') {
                    if let Some(close) = tag[value_start + 1..].find('"') {
                        i = value_start + 1 + close + 1;
                        continue;
                    }
                }
            }
        }
        let ch = tag[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// TS `iconSvg`: an unknown name yields an empty string, otherwise the raw SVG
/// is resized. `lookup` returns the raw svg for a name.
pub fn icon_svg(lookup: impl Fn(&str) -> Option<String>, name: &str, size: IconSize) -> String {
    match lookup(name) {
        Some(svg) => apply_size(&svg, size.px()),
        None => String::new(),
    }
}

#[cfg(test)]
mod icon_registry_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resizes_raw_svg_markup() {
        let svg = "<svg width=\"24\" height=\"24\" viewBox=\"0 0 24 24\"><path d=\"M0 0\"/></svg>";
        assert_eq!(
            apply_size(svg, 16.0),
            "<svg class=\"kw-icon\" width=\"16\" height=\"16\" aria-hidden=\"true\" viewBox=\"0 0 24 24\"><path d=\"M0 0\"/></svg>"
        );
        // Only the opening tag is touched.
        let with_inner_size = "<svg viewBox=\"0 0 1 1\"><rect width=\"1\" height=\"1\"/></svg>";
        let resized = apply_size(with_inner_size, 14.5);
        assert!(resized.contains("width=\"14.5\""));
        assert!(resized.contains("<rect width=\"1\" height=\"1\"/>"));
        // Non-svg input passes through unchanged.
        assert_eq!(apply_size("not svg", 16.0), "not svg");
        assert_eq!(apply_size("<svg", 16.0), "<svg");
    }

    #[core::prelude::v1::test]
    fn looks_up_and_sizes_icons() {
        let lookup = |name: &str| match name {
            "check" => Some("<svg width=\"24\"><path/></svg>".to_string()),
            _ => None,
        };
        assert!(icon_svg(lookup, "missing", IconSize::Md).is_empty());
        let sized = icon_svg(lookup, "check", IconSize::Sm);
        assert!(sized.contains("width=\"14\""));
        assert!(sized.contains("class=\"kw-icon\""));
    }
}
