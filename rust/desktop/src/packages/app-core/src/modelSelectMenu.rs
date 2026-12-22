//! Port of packages/app-core/src/modelSelectMenu.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::api::types::AppModel;

pub const TS_SOURCE: &str = "packages/app-core/src/modelSelectMenu.ts";
pub const TS_LINES: usize = 37;

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ModelSelectMenuProvider", "interface"),
    ("ModelSelectMenuOption", "interface"),
    ("ModelSelectMenuPayload", "interface"),
    ("ModelSelectMenuAction", "type"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSelectMenuProvider {
    pub id: String,
    pub label: String,
}

/// The TS `placement: 'top' | 'actions'` union.
pub const PLACEMENT_TOP: &str = "top";
pub const PLACEMENT_ACTIONS: &str = "actions";
pub const MODEL_SELECT_MENU_PLACEMENTS: &[&str] = &[PLACEMENT_TOP, PLACEMENT_ACTIONS];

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelSelectMenuPayload {
    pub models: Vec<AppModel>,
    pub recent_models: Vec<AppModel>,
    pub provider_models: Vec<AppModel>,
    pub providers: Vec<ModelSelectMenuProvider>,
    pub active_provider: String,
    pub active_provider_label: String,
    pub current_model_id: Option<String>,
    pub current_effort: Option<String>,
    pub default_model_id: Option<String>,
    pub effort_descriptions: Option<Vec<(String, String)>>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::types::AppModel;

    fn option(placement: &'static str) -> ModelSelectMenuOption {
        ModelSelectMenuOption {
            id: "effort-high".into(),
            label: "High".into(),
            description: Some("More thinking".into()),
            value: Some("high".into()),
            selected: Some(true),
            disabled: None,
            placement,
        }
    }

    fn model(id: &str) -> AppModel {
        AppModel { id: id.into(), provider: "moonshot".into(), model: id.into(), ..AppModel::default() }
    }

    #[core::prelude::v1::test]
    fn manifest_lists_every_ts_export() {
        assert_eq!(TS_SOURCE, "packages/app-core/src/modelSelectMenu.ts");
        assert_eq!(TS_LINES, 37);
        let names: Vec<&str> = TS_EXPORTS.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            ["ModelSelectMenuProvider", "ModelSelectMenuOption", "ModelSelectMenuPayload", "ModelSelectMenuAction"]
        );
        assert_eq!(TS_EXPORTS[3].1, "type");
    }

    #[core::prelude::v1::test]
    fn option_keeps_optional_flags_distinct_from_false() {
        let selected = option(PLACEMENT_TOP);
        let unset = ModelSelectMenuOption {
            selected: None,
            disabled: Some(false),
            description: None,
            value: None,
            ..selected.clone()
        };
        assert_eq!(selected.selected, Some(true));
        assert_eq!(unset.selected, None);
        assert_eq!(unset.disabled, Some(false));
        assert_eq!(unset.description, None);
        assert_ne!(selected, unset);
    }

    #[core::prelude::v1::test]
    fn placement_union_has_exactly_top_and_actions() {
        assert_eq!(MODEL_SELECT_MENU_PLACEMENTS, &["top", "actions"][..]);
        for &placement in MODEL_SELECT_MENU_PLACEMENTS {
            assert!(MODEL_SELECT_MENU_PLACEMENTS.contains(&option(placement).placement));
        }
    }

    #[core::prelude::v1::test]
    fn payload_defaults_every_optional_field_to_none() {
        let payload = ModelSelectMenuPayload::default();
        assert!(payload.models.is_empty());
        assert!(payload.recent_models.is_empty());
        assert!(payload.provider_models.is_empty());
        assert!(payload.providers.is_empty());
        assert_eq!(payload.active_provider, "");
        assert_eq!(payload.active_provider_label, "");
        assert_eq!(payload.current_model_id, None);
        assert_eq!(payload.current_effort, None);
        assert_eq!(payload.default_model_id, None);
        assert_eq!(payload.effort_descriptions, None);
        assert_eq!(payload.options, None);
    }

    #[core::prelude::v1::test]
    fn payload_holds_typed_models_and_effort_descriptions() {
        let payload = ModelSelectMenuPayload {
            models: vec![model("kimi-k2")],
            recent_models: vec![model("kimi-k2")],
            provider_models: vec![model("kimi-k2"), model("kimi-k1")],
            effort_descriptions: Some(vec![("high".into(), "More thinking".into())]),
            options: Some(vec![option(PLACEMENT_ACTIONS)]),
            ..ModelSelectMenuPayload::default()
        };
        assert_eq!(payload.models[0].id, "kimi-k2");
        assert_eq!(payload.provider_models.len(), 2);
        assert_eq!(payload.effort_descriptions.as_deref(), Some(&[("high".to_string(), "More thinking".to_string())][..]));
        assert_eq!(payload.options.as_deref(), Some(&[option(PLACEMENT_ACTIONS)][..]));
        assert_eq!(payload, payload.clone());
    }

    #[core::prelude::v1::test]
    fn action_variants_carry_their_ts_payload_fields() {
        let select = ModelSelectMenuAction::SelectModel {
            model_id: "kimi-k2".into(),
            effort: Some("high".into()),
            from_search: None,
        };
        let effort = ModelSelectMenuAction::SelectEffort { effort: "high".into() };
        let provider = ModelSelectMenuAction::SelectProvider { provider_id: "moonshot".into() };
        let option = ModelSelectMenuAction::SelectOption { option_id: "effort-high".into() };
        let default = ModelSelectMenuAction::SetDefaultModel { model_id: "kimi-k2".into() };
        assert_eq!(select, select.clone());
        assert_ne!(select, default);
        assert_ne!(effort, provider);
        assert_ne!(provider, option);
    }
}