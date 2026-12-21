//! Port of packages/app-markdown/src/lib/codeTheme.ts.
//!
//! Theme definition data; the actual Shiki theme registration is a renderer
//! concern. The Rust twin exposes the same theme names and definition so the
//! syntax highlighter can consume them.
#![allow(non_snake_case, non_uppercase_globals, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/codeTheme.ts";
pub const MARKDOWN_CODE_THEME: &str = "markdown-design";
pub const MARKDOWN_CODE_THEME_DARK: &str = "markdown-design-dark";

pub struct ThemeTokenRule {
    pub scopes: &'static [&'static str],
    pub foreground: &'static str,
    pub font_style: Option<&'static str>,
}

pub const MARKDOWN_CODE_THEME_TOKEN_COLORS: &[ThemeTokenRule] = &[
    ThemeTokenRule { scopes: &["markup.heading"], foreground: "var(--markdown-syntax-heading-color)", font_style: Some("bold") },
    ThemeTokenRule { scopes: &["markup.bold"], foreground: "var(--markdown-syntax-keyword-color)", font_style: Some("bold") },
    ThemeTokenRule { scopes: &["markup.italic"], foreground: "var(--markdown-syntax-keyword-color)", font_style: Some("italic") },
    ThemeTokenRule { scopes: &["markup.strikethrough"], foreground: "var(--markdown-syntax-comment-color)", font_style: Some("strikethrough") },
    ThemeTokenRule { scopes: &["string.other.link.title", "markup.underline.link"], foreground: "var(--markdown-link-color)", font_style: None },
    ThemeTokenRule { scopes: &["markup.inline.raw"], foreground: "var(--markdown-syntax-string-color)", font_style: None },
    ThemeTokenRule { scopes: &["markup.quote"], foreground: "var(--markdown-syntax-comment-color)", font_style: None },
    ThemeTokenRule {
        scopes: &[
            "punctuation.definition.list.begin.markdown",
            "punctuation.definition.markdown",
            "fenced_code.block.language.markdown",
            "punctuation.definition.link",
            "punctuation.definition.metadata.markdown",
        ],
        foreground: "var(--markdown-syntax-keyword-color)",
        font_style: None,
    },
    ThemeTokenRule { scopes: &["support.type.property-name.json"], foreground: "var(--markdown-syntax-property-color)", font_style: None },
    ThemeTokenRule { scopes: &["string.quoted.double.json"], foreground: "var(--markdown-syntax-string-color)", font_style: None },
    ThemeTokenRule { scopes: &["keyword", "storage"], foreground: "var(--markdown-syntax-keyword-color)", font_style: None },
    ThemeTokenRule { scopes: &["entity.name.function", "support.function"], foreground: "var(--markdown-syntax-function-color)", font_style: None },
    ThemeTokenRule { scopes: &["constant.numeric", "constant.language"], foreground: "var(--markdown-syntax-number-color)", font_style: None },
    ThemeTokenRule { scopes: &["comment"], foreground: "var(--markdown-syntax-comment-color)", font_style: None },
];

pub fn markdown_code_theme_definition(name: &str) -> Value {
    let token_colors: Vec<Value> = MARKDOWN_CODE_THEME_TOKEN_COLORS
        .iter()
        .map(|rule| {
            let mut settings = serde_json::Map::new();
            settings.insert("foreground".into(), json!(rule.foreground));
            if let Some(style) = rule.font_style {
                settings.insert("fontStyle".into(), json!(style));
            }
            json!({
                "scope": rule.scopes,
                "settings": Value::Object(settings),
            })
        })
        .collect();
    json!({
        "name": name,
        "type": "light",
        "colors": {
            "editor.background": "var(--markdown-code-background)",
            "editor.foreground": "var(--markdown-text-color)",
        },
        "tokenColors": token_colors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn definition_matches_ts_shape() {
        let def = markdown_code_theme_definition(MARKDOWN_CODE_THEME);
        assert_eq!(def["name"], MARKDOWN_CODE_THEME);
        assert_eq!(def["type"], "light");
        assert_eq!(def["tokenColors"].as_array().unwrap().len(), 14);
        assert_eq!(def["tokenColors"][0]["scope"][0], "markup.heading");
        assert_eq!(def["tokenColors"][0]["settings"]["fontStyle"], "bold");
        let dark = markdown_code_theme_definition(MARKDOWN_CODE_THEME_DARK);
        assert_eq!(dark["name"], MARKDOWN_CODE_THEME_DARK);
    }
}