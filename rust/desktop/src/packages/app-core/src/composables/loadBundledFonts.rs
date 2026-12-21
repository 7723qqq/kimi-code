//! Port of packages/app-core/src/composables/loadBundledFonts.ts.
//! The TS module lazily imports CSS bundles and dedupes in-flight loads. Rust
//! mirrors the loader table and the loading lifecycle without a DOM.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BundledFontAsset {
    SchibstedGroteskWght,
    SchibstedGroteskWghtItalic,
    NotoSansScWght,
    JetBrainsMonoWght,
    JetBrainsMonoWghtItalic,
}

pub fn bundled_font_assets(family: &str) -> Option<&'static [BundledFontAsset]> {
    match family {
        "Schibsted Grotesk Variable" => Some(&[
            BundledFontAsset::SchibstedGroteskWght,
            BundledFontAsset::SchibstedGroteskWghtItalic,
        ]),
        "Noto Sans SC Variable" => Some(&[BundledFontAsset::NotoSansScWght]),
        "JetBrains Mono Variable" => Some(&[
            BundledFontAsset::JetBrainsMonoWght,
            BundledFontAsset::JetBrainsMonoWghtItalic,
        ]),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundledFontStatus {
    Loading,
    Loaded,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundledFontBegin {
    /// No loader exists for the family: TS resolves immediately.
    Unknown,
    /// A load is already in flight (or finished); callers share the promise.
    Existing(u64),
    /// A new load was started with this token.
    Started(u64),
}

#[derive(Clone, Debug, Default)]
pub struct BundledFontLoader {
    tokens: HashMap<String, u64>,
    statuses: HashMap<String, BundledFontStatus>,
    next_token: u64,
}

impl BundledFontLoader {
    pub fn new() -> Self {
        Self::default()
    }

    /// `loadBundledFont(family)`: unknown families resolve immediately; an
    /// existing pending promise (including a previously succeeded load, as in
    /// TS where `loading` keeps resolved entries) is reused.
    pub fn begin(&mut self, family: &str) -> BundledFontBegin {
        if bundled_font_assets(family).is_none() {
            return BundledFontBegin::Unknown;
        }
        if let Some(token) = self.tokens.get(family) {
            if self.status(family) != Some(&BundledFontStatus::Failed) {
                return BundledFontBegin::Existing(*token);
            }
        }
        self.next_token += 1;
        let token = self.next_token;
        self.tokens.insert(family.to_string(), token);
        self.statuses
            .insert(family.to_string(), BundledFontStatus::Loading);
        BundledFontBegin::Started(token)
    }

    /// Completion of the dynamic import + document.fonts.load. On failure TS
    /// removes the `loading` entry so the next call retries; on success it
    /// stays cached forever.
    pub fn complete(&mut self, family: &str, token: u64, success: bool) {
        if self.tokens.get(family).copied() != Some(token) {
            return;
        }
        if success {
            self.statuses
                .insert(family.to_string(), BundledFontStatus::Loaded);
        } else {
            self.tokens.remove(family);
            self.statuses
                .insert(family.to_string(), BundledFontStatus::Failed);
        }
    }

    pub fn status(&self, family: &str) -> Option<&BundledFontStatus> {
        self.statuses.get(family)
    }

    pub fn is_pending(&self, family: &str) -> bool {
        self.status(family) == Some(&BundledFontStatus::Loading)
    }

    pub fn is_loaded(&self, family: &str) -> bool {
        self.status(family) == Some(&BundledFontStatus::Loaded)
    }
}

/// `loadBundledFonts(families)`: fire-and-forget distinct family loads.
pub fn load_bundled_fonts(loader: &mut BundledFontLoader, families: &[String]) -> Vec<(String, u64)> {
    let mut started = Vec::new();
    for family in families {
        if let BundledFontBegin::Started(token) = loader.begin(family) {
            started.push((family.clone(), token));
        }
    }
    started
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn exposes_bundled_font_asset_lists() {
        assert_eq!(bundled_font_assets("Noto Sans SC Variable").unwrap().len(), 1);
        assert_eq!(bundled_font_assets("JetBrains Mono Variable").unwrap().len(), 2);
        assert!(bundled_font_assets("Missing").is_none());
    }

    #[core::prelude::v1::test]
    fn dedupes_concurrent_loads_and_retries_failures() {
        let mut loader = BundledFontLoader::new();
        assert_eq!(loader.begin("Missing"), BundledFontBegin::Unknown);
        let BundledFontBegin::Started(token) = loader.begin("Noto Sans SC Variable") else {
            panic!("expected start");
        };
        assert_eq!(loader.begin("Noto Sans SC Variable"), BundledFontBegin::Existing(token));
        assert!(loader.is_pending("Noto Sans SC Variable"));

        loader.complete("Noto Sans SC Variable", token, false);
        assert_eq!(loader.status("Noto Sans SC Variable"), Some(&BundledFontStatus::Failed));
        assert!(!loader.is_pending("Noto Sans SC Variable"));
        let BundledFontBegin::Started(retry) = loader.begin("Noto Sans SC Variable") else {
            panic!("expected retry");
        };
        assert_ne!(retry, token);

        loader.complete("Noto Sans SC Variable", retry, true);
        assert!(loader.is_loaded("Noto Sans SC Variable"));
        assert_eq!(
            loader.begin("Noto Sans SC Variable"),
            BundledFontBegin::Existing(retry)
        );
    }

    #[core::prelude::v1::test]
    fn starts_family_list_in_order_without_dom() {
        let mut loader = BundledFontLoader::new();
        let started = load_bundled_fonts(
            &mut loader,
            &[
                "JetBrains Mono Variable".to_string(),
                "Unknown".to_string(),
                "Noto Sans SC Variable".to_string(),
            ],
        );
        assert_eq!(started.len(), 2);
        assert_eq!(started[0].0, "JetBrains Mono Variable");
        assert_eq!(started[1].0, "Noto Sans SC Variable");
    }
}