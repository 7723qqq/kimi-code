//! Port of packages/app-core/src/composables/defaultFontFamilies.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontFamilyKind {
    Font,
    SystemUi,
    SystemMono,
    Generic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontScript {
    Latin,
    Cjk,
}

pub const SYSTEM_MONO_FAMILIES: &str =
    "ui-monospace, \"SF Mono\", SFMono-Regular, Menlo, \"Cascadia Mono\", Consolas";

const SYSTEM_UI_KEYWORDS: &[&str] = &["-apple-system", "blinkmacsystemfont", "system-ui", "ui-sans-serif"];
const SYSTEM_MONO_KEYWORDS: &[&str] = &["ui-monospace"];
const GENERIC_FAMILIES: &[&str] = &[
    "serif",
    "sans-serif",
    "monospace",
    "cursive",
    "fantasy",
    "ui-serif",
    "ui-rounded",
    "emoji",
    "math",
    "fangsong",
];

pub const PROBE_TEXT_LATIN: &str = "mmmmmmmmmmlli WQ@#0123";
pub const PROBE_TEXT_CJK: &str = "永和九年岁在癸丑暮春之初";

pub fn family_renders<F: FnMut(&str, FontScript) -> bool>(
    family: &str,
    script: FontScript,
    mut renders: F,
) -> bool {
    renders(family, script)
}

pub fn read_system_font_families(value: &str) -> Vec<String> {
    parse_font_family_list(value)
}

pub fn is_generic_font_family(family: &str) -> bool {
    let name = family.trim().to_lowercase();
    GENERIC_FAMILIES.contains(&name.as_str())
}

pub fn quote_font_family(family: &str) -> String {
    let name = family.to_lowercase();
    if name == "ui-monospace" {
        return SYSTEM_MONO_FAMILIES.to_string();
    }
    if SYSTEM_UI_KEYWORDS.contains(&name.as_str()) || GENERIC_FAMILIES.contains(&name.as_str()) {
        family.to_string()
    } else {
        format!("\"{family}\"")
    }
}

pub fn font_family_kind(family: &str) -> FontFamilyKind {
    let name = family.to_lowercase();
    if SYSTEM_UI_KEYWORDS.contains(&name.as_str()) {
        return FontFamilyKind::SystemUi;
    }
    if SYSTEM_MONO_KEYWORDS.contains(&name.as_str()) {
        return FontFamilyKind::SystemMono;
    }
    if is_generic_font_family(&name) {
        return FontFamilyKind::Generic;
    }
    FontFamilyKind::Font
}

fn strip_matching_quotes(part: &str) -> &str {
    let bytes = part.as_bytes();
    if bytes.len() >= 2 && (bytes[0] == b'"' || bytes[0] == b'\'') && bytes[bytes.len() - 1] == bytes[0] {
        &part[1..part.len() - 1]
    } else {
        part
    }
}

pub fn parse_font_family_list(value: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in value.split(',') {
        let family = strip_matching_quotes(part.trim()).trim().to_string();
        if !family.is_empty()
            && !out
                .iter()
                .any(|seen| seen.to_lowercase() == family.to_lowercase())
        {
            out.push(family);
        }
    }
    out
}

pub fn resolve_primary_font_families<F>(stack: &[String], mut renders: F) -> Vec<String>
where
    F: FnMut(&str, FontScript) -> bool,
{
    let candidates: Vec<&String> = stack
        .iter()
        .filter(|family| font_family_kind(family) != FontFamilyKind::Generic)
        .collect();
    let latin = candidates
        .iter()
        .find(|family| renders(family, FontScript::Latin))
        .map(|family| family.as_str());
    let cjk = candidates
        .iter()
        .find(|family| {
            font_family_kind(family) == FontFamilyKind::Font && renders(family, FontScript::Cjk)
        })
        .map(|family| family.as_str());
    let mut out: Vec<String> = Vec::new();
    if let Some(latin) = latin {
        out.push(latin.to_string());
    }
    if let Some(cjk) = cjk {
        if Some(cjk) != latin {
            out.push(cjk.to_string());
        }
    }
    out
}

pub fn system_stack_var(target: &str) -> &'static str {
    match target {
        "code" | "terminal" => "--font-mono-system",
        _ => "--font-ui-system",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn classifies_and_quotes_font_families() {
        assert_eq!(font_family_kind("system-ui"), FontFamilyKind::SystemUi);
        assert_eq!(font_family_kind("UI-Monospace"), FontFamilyKind::SystemMono);
        assert_eq!(font_family_kind("monospace"), FontFamilyKind::Generic);
        assert_eq!(font_family_kind("Inter"), FontFamilyKind::Font);
        assert!(is_generic_font_family("  SANS-SERIF "));
        assert_eq!(quote_font_family("ui-monospace"), SYSTEM_MONO_FAMILIES);
        assert_eq!(quote_font_family("system-ui"), "system-ui");
        assert_eq!(quote_font_family("Inter"), "\"Inter\"");
    }

    #[core::prelude::v1::test]
    fn parses_family_lists_with_quotes_and_dedupe() {
        assert_eq!(
            parse_font_family_list(" \"Segoe UI\", 'Inter', Inter,  , monospace "),
            vec!["Segoe UI", "Inter", "monospace"]
        );
        assert!(parse_font_family_list(" , ,").is_empty());
    }

    #[core::prelude::v1::test]
    fn resolves_latin_and_cjk_primary_fonts() {
        let stack: Vec<String> = ["Inter", "Noto Sans SC", "monospace"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let primary = resolve_primary_font_families(&stack, |family, script| {
            script == FontScript::Latin && family == "Inter"
                || script == FontScript::Cjk && family == "Noto Sans SC"
        });
        assert_eq!(primary, vec!["Inter", "Noto Sans SC"]);

        let same = resolve_primary_font_families(&stack, |_, _| true);
        assert_eq!(same, vec!["Inter"]);

        let ui_first: Vec<String> = vec!["system-ui".into(), "Noto Sans SC".into()];
        let mixed = resolve_primary_font_families(&ui_first, |_, _| true);
        assert_eq!(mixed, vec!["system-ui", "Noto Sans SC"]);

        let only_generic: Vec<String> = vec!["system-ui".into(), "monospace".into()];
        let none = resolve_primary_font_families(&only_generic, |_, _| false);
        assert!(none.is_empty());
    }
}