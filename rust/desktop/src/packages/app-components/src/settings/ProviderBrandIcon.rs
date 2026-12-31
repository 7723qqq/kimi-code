//! Port of `packages/app-components/src/settings/ProviderBrandIcon.vue` (94 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppProvider;
use crate::packages::app_core::src::lib::provider_presets::{
    matchProviderPreset, matchProviderPresetByBaseUrl,
};
use crate::packages::app_core::src::lib::provider_form::MANAGED_KIMI_CODE_PROVIDER_ID;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/ProviderBrandIcon.vue";
pub const TS_LINES: usize = 94;

pub const TS_FUNCTIONS: &[&str] = &["fallbackLetter", "brandClass"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

const KIMI_SVG: &str = include_str!("../../../../../../../node_modules/@lobehub/icons-static-svg/icons/kimi.svg");
const ZAI_SVG: &str = include_str!("../../../../../../../node_modules/@lobehub/icons-static-svg/icons/zai.svg");
const ZHIPU_SVG: &str = include_str!("../../../../../../../node_modules/@lobehub/icons-static-svg/icons/zhipu.svg");
const DEEPSEEK_SVG: &str = include_str!("../../../../../../../node_modules/@lobehub/icons-static-svg/icons/deepseek.svg");
const MINIMAX_SVG: &str = include_str!("../../../../../../../node_modules/@lobehub/icons-static-svg/icons/minimax.svg");
const QWEN_SVG: &str = include_str!("../../../../../../../node_modules/@lobehub/icons-static-svg/icons/qwen.svg");

pub fn brand_svg(brand: &str) -> Option<&'static str> {
    match brand {
        "kimi" => Some(KIMI_SVG),
        "zai" => Some(ZAI_SVG),
        "zhipu" => Some(ZHIPU_SVG),
        "deepseek" => Some(DEEPSEEK_SVG),
        "minimax" => Some(MINIMAX_SVG),
        "qwen" => Some(QWEN_SVG),
        _ => None,
    }
}

pub fn fallback_letter(id: &str) -> String {
    id.trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".to_string())
}

pub fn provider_brand_icon_el(id: &str, th: Theme) -> Div {
    provider_brand_icon_with_brand_el(id, None, th)
}

pub fn provider_brand_icon_with_brand_el(id: &str, brand_icon: Option<&str>, th: Theme) -> Div {
    let brand_bg: Hsla = match brand_icon {
        Some("kimi") => Hsla::from(rgb(0x0b0b0e)),
        Some("zai") => Hsla::from(rgb(0x111111)),
        Some("zhipu") => Hsla::from(rgb(0x3859ff)),
        Some("deepseek") => Hsla::from(rgb(0x4d6bfe)),
        Some("minimax") => Hsla::from(rgb(0xe2167e)),
        Some("qwen") => Hsla::from(rgb(0x6336e7)),
        _ => th.subtle,
    };
    let fg = if brand_icon.is_some() {
        hsla(0.0, 0.0, 1.0, 1.0)
    } else {
        th.muted
    };
    div()
        .w(px(28.))
        .h(px(28.))
        .flex_none()
        .rounded(px(8.))
        .bg(brand_bg)
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(13.))
                .text_color(fg)
                .child(fallback_letter(id)),
        )
}

pub fn brand_class(brand: Option<&str>) -> String {
    match brand.filter(|s| !s.is_empty()) {
        Some(b) => format!("pbi-{b}"),
        None => "pbi-fallback".to_string(),
    }
}

pub trait ProviderBrandIconHost {
    fn providers(&self) -> Vec<AppProvider>;
    fn preset_catalog_providers(&self) -> Vec<Value>;
}

#[derive(Default)]
pub struct DesktopProviderBrandIconHost {
    pub list: Vec<AppProvider>,
    pub presets: Vec<Value>,
}

impl ProviderBrandIconHost for DesktopProviderBrandIconHost {
    fn providers(&self) -> Vec<AppProvider> { self.list.clone() }
    fn preset_catalog_providers(&self) -> Vec<Value> { self.presets.clone() }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderBrandIconState {
    pub id: String,
    pub size: String,
    pub brand: Option<&'static str>,
    pub svg: Option<&'static str>,
    pub letter: String,
    pub class_name: String,
}

impl ProviderBrandIconState {
    pub fn new(id: &str, size: &str) -> Self {
        let state = Self {
            id: id.to_string(),
            size: if size == "xs" || size == "sm" || size == "md" || size == "lg" {
                size.to_string()
            } else {
                "md".to_string()
            },
            brand: None,
            svg: None,
            letter: fallback_letter(id),
            class_name: brand_class(None),
        };
        state
    }

    pub fn sync(&mut self, host: &dyn ProviderBrandIconHost) {
        self.letter = fallback_letter(&self.id);
        if self.id == MANAGED_KIMI_CODE_PROVIDER_ID {
            self.brand = Some("kimi");
        } else {
            let providers = host.providers();
            let catalog = host.preset_catalog_providers();
            let provider = providers.iter().find(|provider| provider.id == self.id);
            let preset_icon = matchProviderPreset(&self.id, Some(&catalog))
                .map(|preset| preset.icon)
                .or_else(|| {
                    provider.and_then(|provider| {
                        matchProviderPresetByBaseUrl(Some(&provider.baseUrl), &catalog)
                            .map(|preset| preset.icon)
                    })
                });
            self.brand = preset_icon.filter(|icon| brand_svg(icon).is_some());
        }
        self.svg = self.brand.and_then(brand_svg);
        self.class_name = brand_class(self.brand);
    }

    pub fn sync_props(&mut self, host: &dyn ProviderBrandIconHost, id: &str, size: &str) {
        self.id = id.to_string();
        self.size = if size == "xs" || size == "sm" || size == "md" || size == "lg" {
            size.to_string()
        } else {
            "md".to_string()
        };
        self.sync(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Host {
        providers: Vec<AppProvider>,
        catalog: Vec<Value>,
    }

    impl ProviderBrandIconHost for Host {
        fn providers(&self) -> Vec<AppProvider> {
            self.providers.clone()
        }
        fn preset_catalog_providers(&self) -> Vec<Value> {
            self.catalog.clone()
        }
    }

    #[core::prelude::v1::test]
    fn derives_fallback_letter_and_brand_css_class() {
        assert_eq!(fallback_letter(" openai"), "O");
        assert_eq!(fallback_letter("   "), "?");
        assert_eq!(brand_class(Some("kimi")), "pbi-kimi");
        assert_eq!(brand_class(None), "pbi-fallback");
    }

    #[core::prelude::v1::test]
    fn resolves_brand_from_managed_id_preset_id_and_base_url() {
        let host = Host {
            providers: vec![AppProvider {
                id: "custom".into(),
                baseUrl: "https://api.deepseek.com/v1".into(),
                ..Default::default()
            }],
            catalog: vec![json!({
                "id": "deepseek",
                "baseUrl": "https://api.deepseek.com/v1"
            })],
        };
        let mut managed = ProviderBrandIconState::new(MANAGED_KIMI_CODE_PROVIDER_ID, "sm");
        managed.sync(&host);
        assert_eq!(managed.brand, Some("kimi"));
        assert!(managed.svg.unwrap().contains("<svg"));
        assert_eq!(managed.class_name, "pbi-kimi");
        assert_eq!(managed.size, "sm");

        let mut by_id = ProviderBrandIconState::new("deepseek", "lg");
        by_id.sync(&host);
        assert_eq!(by_id.brand, Some("deepseek"));
        assert_eq!(by_id.class_name, "pbi-deepseek");

        let mut by_base = ProviderBrandIconState::new("custom", "bad");
        by_base.sync(&host);
        assert_eq!(by_base.brand, Some("deepseek"));
        assert_eq!(by_base.size, "md");
        by_base.sync_props(&host, "unknown", "xs");
        assert_eq!(by_base.brand, None);
        assert_eq!(by_base.letter, "U");
        assert_eq!(by_base.class_name, "pbi-fallback");
    }
}
