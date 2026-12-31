//! Port of `packages/app-components/src/composer/ModelCapabilityInfo.vue` (88 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::lib::model_capabilities::{
    model_capability_items, CapabilityModel, ModelCapabilityItem,
};
use crate::packages::app_components::src::composer::model_menu_shared::model_capability_text;
use crate::packages::app_core::src::api::types::AppModel;
use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ModelCapabilityInfo.vue";
pub const TS_LINES: usize = 88;

pub const TS_FUNCTIONS: &[&str] = &["modelName"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn model_name<'a>(display_name: Option<&'a str>, model_id: &'a str) -> &'a str {
    display_name.filter(|s| !s.is_empty()).unwrap_or(model_id)
}

pub fn model_capability_info_el(name: &str, provider: &str, caps: &[String], th: Theme) -> Div {
    let mut card = div()
        .rounded(px(10.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text_strong).child(name.to_string()));
    if !provider.is_empty() {
        card = card.child(div().text_size(px(11.)).text_color(th.faint).child(provider.to_string()));
    }
    for cap in caps {
        card = card.child(div().text_size(px(11.)).text_color(th.muted).child(cap.clone()));
    }
    card
}


#[derive(Clone, Debug, PartialEq)]
pub struct ModelCapabilityInfoState {
    pub model: AppModel,
    pub provider_name: String,
    pub locale: Locale,
    pub model_name: String,
    pub capabilities: Vec<ModelCapabilityItem>,
}

impl ModelCapabilityInfoState {
    pub fn new(model: AppModel, provider_name: &str, locale: Locale) -> Self {
        let model_name = if !model.displayName.is_empty() {
            model.displayName.clone()
        } else {
            model.model.clone()
        };
        let capabilities = model_capability_items(&CapabilityModel {
            max_context_size: model.maxContextSize as i64,
            capabilities: model.capabilities.clone(),
        });
        Self {
            model,
            provider_name: provider_name.to_string(),
            locale,
            model_name,
            capabilities,
        }
    }

    pub fn capability_texts(&self) -> Vec<String> {
        self.capabilities
            .iter()
            .map(|item| model_capability_text(item, self.locale))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn prefers_display_name_over_model_id() {
        assert_eq!(model_name(Some("Kimi K2"), "k2"), "Kimi K2");
        assert_eq!(model_name(Some(""), "k2"), "k2");
        assert_eq!(model_name(None, "k2"), "k2");
    }
}
