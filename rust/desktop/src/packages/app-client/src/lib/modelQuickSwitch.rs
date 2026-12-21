//! Port of packages/app-client/src/lib/modelQuickSwitch.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const RECENT_MODELS_MENU_LIMIT: usize = 3;
pub const MOBILE_RECENT_MODELS_MENU_LIMIT: usize = 3;
pub const MANAGED_KIMI_CODE_PROVIDER_ID: &str = "managed:kimi-code";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickSwitchModel {
    pub id: String,
    pub provider: String,
}

pub fn recent_models_for_menu(
    models: &[QuickSwitchModel],
    recent_ids: &[String],
    current_model_id: Option<&str>,
) -> Vec<QuickSwitchModel> {
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    let mut ordered: Vec<&str> = Vec::new();
    if let Some(current) = current_model_id {
        ordered.push(current);
    }
    ordered.extend(recent_ids.iter().map(|s| s.as_str()));
    for id in ordered {
        if !seen.insert(id) {
            continue;
        }
        if let Some(model) = models.iter().find(|m| m.id == id) {
            result.push(model.clone());
            if result.len() == RECENT_MODELS_MENU_LIMIT {
                break;
            }
        }
    }
    result
}

pub fn ordered_model_providers(models: &[QuickSwitchModel]) -> Vec<String> {
    let mut providers: Vec<String> = Vec::new();
    for model in models {
        if !providers.contains(&model.provider) {
            providers.push(model.provider.clone());
        }
    }
    if providers.iter().any(|p| p == MANAGED_KIMI_CODE_PROVIDER_ID) {
        let mut out = vec![MANAGED_KIMI_CODE_PROVIDER_ID.to_string()];
        out.extend(providers.into_iter().filter(|p| p != MANAGED_KIMI_CODE_PROVIDER_ID));
        out
    } else {
        providers
    }
}

pub fn provider_models_for_menu(
    models: &[QuickSwitchModel],
    provider: &str,
    current_model_id: Option<&str>,
) -> Vec<QuickSwitchModel> {
    let catalog: Vec<QuickSwitchModel> = models.iter().filter(|m| m.provider == provider).cloned().collect();
    match catalog.iter().find(|m| Some(m.id.as_str()) == current_model_id) {
        None => catalog,
        Some(selected) => {
            let mut out = vec![selected.clone()];
            out.extend(catalog.into_iter().filter(|m| Some(m.id.as_str()) != current_model_id));
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, p: &str) -> QuickSwitchModel {
        QuickSwitchModel { id: id.to_string(), provider: p.to_string() }
    }

    #[core::prelude::v1::test]
    fn orders_recent_providers_and_current_model() {
        let models = vec![m("a", "other"), m("b", MANAGED_KIMI_CODE_PROVIDER_ID), m("c", "other")];
        let recent = recent_models_for_menu(&models, &["c".into(), "b".into(), "a".into()], Some("a"));
        assert_eq!(recent.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), vec!["a", "c", "b"]);
        assert_eq!(ordered_model_providers(&models), vec![MANAGED_KIMI_CODE_PROVIDER_ID, "other"]);
        let provider = provider_models_for_menu(&models, "other", Some("c"));
        assert_eq!(provider.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), vec!["c", "a"]);
    }
}