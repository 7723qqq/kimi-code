//! Port of packages/app-core/src/modelSelectMenu.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::Value;

pub const TS_SOURCE: &str = "packages/app-core/src/modelSelectMenu.ts";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSelectMenuProvider {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSelectMenuOption {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub value: Option<String>,
    pub selected: Option<bool>,
    pub disabled: Option<bool>,
    pub placement: &'static str,
}

#[derive(Clone, Debug, Default)]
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
    pub effort_descriptions: Vec<(String, String)>,
    pub options: Option<Vec<ModelSelectMenuOption>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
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