//! Port of packages/app-components/src/settings/fontSettingsLabels.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::composables::default_font_families::font_family_kind;
use crate::packages::app_core::src::composables::default_font_families::FontFamilyKind;
use crate::packages::app_core::src::lib::bundled_fonts::{get_bundled_font, NOTO_SANS_SC_FAMILY};

pub fn font_title_key(target: &str) -> &'static str {
    match target {
        "transcript" => "settings.transcriptFont",
        "code" => "settings.codeFont",
        "terminal" => "settings.terminalFont",
        _ => "settings.uiFont",
    }
}

pub fn font_hint_key(target: &str) -> &'static str {
    match target {
        "transcript" => "settings.transcriptFontHint",
        "code" => "settings.codeFontHint",
        "terminal" => "settings.terminalFontHint",
        _ => "settings.uiFontHint",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontChipOrigin {
    System,
    Bundled,
    Installed,
    Manual,
}

impl FontChipOrigin {
    pub fn key(self) -> &'static str {
        match self {
            FontChipOrigin::System => "settings.fontOriginSystemDefault",
            FontChipOrigin::Bundled => "settings.fontOriginBuiltIn",
            FontChipOrigin::Installed => "settings.fontOriginInstalled",
            FontChipOrigin::Manual => "settings.fontOriginManual",
        }
    }

    pub fn variant(self) -> &'static str {
        match self {
            FontChipOrigin::System => "neutral",
            FontChipOrigin::Bundled => "info",
            FontChipOrigin::Installed => "success",
            FontChipOrigin::Manual => "warning",
        }
    }
}

pub fn font_chip_origin(
    family: &str,
    local_families: &[String],
    local_state: &str,
) -> Option<FontChipOrigin> {
    if font_family_kind(family) != FontFamilyKind::Font {
        return Some(FontChipOrigin::System);
    }
    if get_bundled_font(family).is_some() {
        return Some(FontChipOrigin::Bundled);
    }
    let name = family.to_lowercase();
    if local_families
        .iter()
        .any(|candidate| candidate.to_lowercase() == name)
    {
        return Some(FontChipOrigin::Installed);
    }
    if local_state == "idle" || local_state == "querying" {
        return None;
    }
    Some(FontChipOrigin::Manual)
}

/// Pure resolution of `useFontFamilyLabel`'s fallback chain. `translate`
/// resolves i18n keys and `metadata_text` is `fontMetadataText` for the family.
pub fn font_family_label<G>(
    family: &str,
    metadata_text: Option<&str>,
    translate: G,
) -> String
where
    G: Fn(&str) -> String,
{
    match font_family_kind(family) {
        FontFamilyKind::SystemUi => return translate("settings.fontSystemUi"),
        FontFamilyKind::SystemMono => return translate("settings.fontSystemMono"),
        _ => {}
    }
    if let Some(bundled) = get_bundled_font(family) {
        if bundled.family == NOTO_SANS_SC_FAMILY {
            return translate("settings.fontNotoSansSc");
        }
        return bundled.label.to_string();
    }
    if let Some(text) = metadata_text.filter(|text| !text.is_empty()) {
        return text.to_string();
    }
    family.to_string()
}

pub fn use_font_family_label<G>(family: &str, metadata_text: Option<&str>, translate: G) -> String
where
    G: Fn(&str) -> String,
{
    font_family_label(family, metadata_text, translate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_target_message_keys() {
        assert_eq!(font_title_key("ui"), "settings.uiFont");
        assert_eq!(font_title_key("transcript"), "settings.transcriptFont");
        assert_eq!(font_title_key("code"), "settings.codeFont");
        assert_eq!(font_title_key("terminal"), "settings.terminalFont");
        assert_eq!(font_hint_key("terminal"), "settings.terminalFontHint");
        assert_eq!(font_hint_key("unknown"), "settings.uiFontHint");
    }

    #[core::prelude::v1::test]
    fn classifies_chip_origins() {
        let locals = vec!["Inter".to_string(), "PingFang SC".to_string()];
        assert_eq!(font_chip_origin("system-ui", &locals, "idle"), Some(FontChipOrigin::System));
        assert_eq!(font_chip_origin("monospace", &locals, "idle"), Some(FontChipOrigin::System));
        assert_eq!(
            font_chip_origin("noto sans sc", &locals, "ready"),
            Some(FontChipOrigin::Bundled)
        );
        assert_eq!(
            font_chip_origin("inter", &locals, "ready"),
            Some(FontChipOrigin::Installed)
        );
        assert_eq!(font_chip_origin("Custom", &locals, "idle"), None);
        assert_eq!(font_chip_origin("Custom", &locals, "querying"), None);
        assert_eq!(
            font_chip_origin("Custom", &locals, "ready"),
            Some(FontChipOrigin::Manual)
        );
        assert_eq!(FontChipOrigin::Bundled.variant(), "info");
        assert_eq!(FontChipOrigin::Manual.key(), "settings.fontOriginManual");
    }

    #[core::prelude::v1::test]
    fn resolves_family_labels() {
        let translate = |key: &str| match key {
            "settings.fontSystemUi" => "System UI".to_string(),
            "settings.fontNotoSansSc" => "Noto Sans SC".to_string(),
            _ => key.to_string(),
        };
        assert_eq!(font_family_label("system-ui", None, translate), "System UI");
        assert_eq!(
            font_family_label("Noto Sans SC Variable", None, translate),
            "Noto Sans SC"
        );
        assert_eq!(
            font_family_label("JetBrains Mono Variable", None, translate),
            "JetBrains Mono"
        );
        assert_eq!(
            font_family_label("Inter", Some("Inter Display"), translate),
            "Inter Display"
        );
        assert_eq!(font_family_label("Inter", None, translate), "Inter");
    }
}