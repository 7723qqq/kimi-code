//! Port of packages/app-client/src/lib/modelCapabilities.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::lib::formatTokens::formatTokens;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelCapabilityItem {
    Context { size: String },
    Image,
    Tool,
    Thinking,
    AlwaysThinking,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilityModel {
    pub max_context_size: i64,
    pub capabilities: Vec<String>,
}

pub fn model_capability_items(model: &CapabilityModel) -> Vec<ModelCapabilityItem> {
    let mut items = Vec::new();
    if model.max_context_size > 0 {
        items.push(ModelCapabilityItem::Context { size: formatTokens(model.max_context_size).to_uppercase() });
    }
    if model.capabilities.iter().any(|c| c == "image_in") {
        items.push(ModelCapabilityItem::Image);
    }
    if model.capabilities.iter().any(|c| c == "tool_use") {
        items.push(ModelCapabilityItem::Tool);
    }
    if model.capabilities.iter().any(|c| c == "always_thinking") {
        items.push(ModelCapabilityItem::AlwaysThinking);
    } else if model.capabilities.iter().any(|c| c == "thinking") {
        items.push(ModelCapabilityItem::Thinking);
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn lists_capabilities_in_ts_order() {
        let model = CapabilityModel {
            max_context_size: 262_144,
            capabilities: vec!["thinking".into(), "always_thinking".into(), "tool_use".into(), "image_in".into()],
        };
        assert_eq!(
            model_capability_items(&model),
            vec![
                ModelCapabilityItem::Context { size: "256K".to_string() },
                ModelCapabilityItem::Image,
                ModelCapabilityItem::Tool,
                ModelCapabilityItem::AlwaysThinking,
            ]
        );
        let minimal = CapabilityModel { max_context_size: 0, capabilities: vec!["thinking".into()] };
        assert_eq!(model_capability_items(&minimal), vec![ModelCapabilityItem::Thinking]);
    }
}