//! Port of packages/app-core/src/lib/bundledFonts.ts.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BundledFontKind {
    Sans,
    Mono,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BundledFont {
    pub family: &'static str,
    pub label: &'static str,
    pub aliases: &'static [&'static str],
    pub kind: BundledFontKind,
    pub weight: (u32, u32),
}

pub const NOTO_SANS_SC_FAMILY: &str = "Noto Sans SC Variable";

pub const BUNDLED_FONTS: [BundledFont; 3] = [
    BundledFont {
        family: "Schibsted Grotesk Variable",
        label: "Schibsted Grotesk",
        aliases: &["Schibsted Grotesk Variable", "Schibsted Grotesk"],
        kind: BundledFontKind::Sans,
        weight: (400, 900),
    },
    BundledFont {
        family: NOTO_SANS_SC_FAMILY,
        label: "Noto Sans SC",
        aliases: &["Noto Sans SC Variable", "Noto Sans SC"],
        kind: BundledFontKind::Sans,
        weight: (100, 900),
    },
    BundledFont {
        family: "JetBrains Mono Variable",
        label: "JetBrains Mono",
        aliases: &["JetBrains Mono Variable", "JetBrains Mono"],
        kind: BundledFontKind::Mono,
        weight: (100, 800),
    },
];

pub fn get_bundled_font(family: &str) -> Option<&'static BundledFont> {
    let name = family.trim().to_lowercase();
    BUNDLED_FONTS
        .iter()
        .find(|font| font.aliases.iter().any(|alias| alias.to_lowercase() == name))
}

pub fn bundled_fonts_of_kind(kind: BundledFontKind) -> Vec<&'static str> {
    BUNDLED_FONTS
        .iter()
        .filter(|font| font.kind == kind)
        .map(|font| font.family)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_fonts_by_alias_case_insensitively() {
        let font = get_bundled_font("  noto sans sc  ").unwrap();
        assert_eq!(font.family, NOTO_SANS_SC_FAMILY);
        assert_eq!(get_bundled_font("jetbrains mono").unwrap().weight, (100, 800));
        assert!(get_bundled_font("missing").is_none());
        assert_eq!(
            bundled_fonts_of_kind(BundledFontKind::Sans),
            vec!["Schibsted Grotesk Variable", NOTO_SANS_SC_FAMILY]
        );
        assert_eq!(bundled_fonts_of_kind(BundledFontKind::Mono), vec!["JetBrains Mono Variable"]);
    }
}