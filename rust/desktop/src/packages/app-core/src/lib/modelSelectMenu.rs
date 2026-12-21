//! Ported from packages/app-core/src/modelSelectMenu.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::{json, Map, Value};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModelSelectMenuProvider {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModelSelectMenuOption {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub value: Option<String>,
    pub selected: bool,
    pub disabled: bool,
    pub placement: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModelSelectMenuPayload {
    pub models: Vec<Value>,
    pub recent_models: Vec<Value>,
    pub provider_models: Vec<Value>,
    pub providers: Vec<ModelSelectMenuProvider>,
    pub active_provider: String,
    pub active_provider_label: String,
    pub current_model_id: Option<String>,
    pub current_effort: Option<String>,
    pub default_model_id: Option<String>,
    pub effort_descriptions: Map<String, Value>,
    pub options: Vec<ModelSelectMenuOption>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ModelSelectMenuAction {
    SelectModel {
        model_id: String,
        effort: Option<String>,
        from_search: Option<bool>,
    },
    SelectEffort {
        effort: String,
    },
    SelectProvider {
        provider_id: String,
    },
    SelectOption {
        option_id: String,
    },
    SetDefaultModel {
        model_id: String,
    },
}

impl ModelSelectMenuAction {
    pub fn to_value(&self) -> Value {
        match self {
            Self::SelectModel {
                model_id,
                effort,
                from_search,
            } => json!({
                "type": "select-model",
                "modelId": model_id,
                "effort": effort,
                "fromSearch": from_search,
            }),
            Self::SelectEffort { effort } => json!({"type": "select-effort", "effort": effort}),
            Self::SelectProvider { provider_id } => {
                json!({"type": "select-provider", "providerId": provider_id})
            }
            Self::SelectOption { option_id } => {
                json!({"type": "select-option", "optionId": option_id})
            }
            Self::SetDefaultModel { model_id } => {
                json!({"type": "set-default-model", "modelId": model_id})
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn action_serializes_camel_case_payload() {
        let action = ModelSelectMenuAction::SelectModel {
            model_id: "k2".into(),
            effort: Some("high".into()),
            from_search: Some(true),
        };
        assert_eq!(action.to_value()["type"], "select-model");
        assert_eq!(action.to_value()["fromSearch"], true);
    }
}