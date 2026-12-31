//! Port of `packages/app-core/src/lib/modelDisplay.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::packages::app_core::src::api::types::{
    AppModel, AppProvider, MANAGED_KIMI_CODE_PROVIDER_ID,
};

pub fn norm_localized(raw: &Value) -> Option<Value> {
    if !raw.is_object() {
        return None;
    }
    let en = raw.get("en");
    let zh = raw.get("zh");
    if en.map(|v| !v.is_string()).unwrap_or(false) {
        return None;
    }
    if zh.map(|v| !v.is_string()).unwrap_or(false) {
        return None;
    }
    let mut out = json!({});
    if let Some(v) = en.and_then(Value::as_str) {
        out["en"] = Value::String(v.to_string());
    }
    if let Some(v) = zh.and_then(Value::as_str) {
        out["zh"] = Value::String(v.to_string());
    }
    Some(out)
}

pub fn model_display_name(alias: Option<&str>, models: Option<&[AppModel]>) -> Option<String> {
    let alias = alias.filter(|alias| !alias.is_empty())?;
    let matched = models.and_then(|models| {
        models
            .iter()
            .find(|m| m.id == alias)
            .or_else(|| models.iter().find(|m| m.model == alias))
    });
    if let Some(matched) = matched {
        if !matched.displayName.is_empty() {
            return Some(matched.displayName.clone());
        }
        if !matched.model.is_empty() {
            return Some(matched.model.clone());
        }
    }
    if let Some((_, tail)) = alias.rsplit_once('/') {
        Some(tail.to_string())
    } else {
        Some(alias.to_string())
    }
}

pub fn subagent_effort_suffix(effort: Option<&str>) -> Option<String> {
    let effort = effort.filter(|value| !value.is_empty())?;
    if effort == "off" || effort == "on" {
        return None;
    }
    Some(effort_label(effort))
}

pub fn provider_display_name(
    provider_id: &str,
    t: &dyn Fn(&str) -> String,
    providers: Option<&[AppProvider]>,
) -> String {
    if let Some(provider) = providers
        .and_then(|providers| providers.iter().find(|provider| provider.id == provider_id))
    {
        if !provider.displayName.is_empty() {
            return provider.displayName.clone();
        }
    }
    if provider_id == MANAGED_KIMI_CODE_PROVIDER_ID {
        return t("providers.kimiSubscription");
    }
    provider_id.to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelDisplayOption {
    pub id: String,
    pub label: String,
    pub provider: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelsByProviderGroup {
    pub provider: String,
    pub options: Vec<ModelDisplayOption>,
}

pub trait ModelOptionLike {
    fn option_id(&self) -> &str;
    fn option_label(&self) -> &str;
    fn option_provider(&self) -> &str;
}

impl ModelOptionLike for ModelDisplayOption {
    fn option_id(&self) -> &str {
        &self.id
    }

    fn option_label(&self) -> &str {
        &self.label
    }

    fn option_provider(&self) -> &str {
        &self.provider
    }
}

fn locale_compare(a: &str, b: &str) -> std::cmp::Ordering {
    let lower_a = a.to_lowercase();
    let lower_b = b.to_lowercase();
    match lower_a.cmp(&lower_b) {
        std::cmp::Ordering::Equal => a.cmp(b),
        other => other,
    }
}

pub fn group_models_by_provider<T: ModelOptionLike + Clone>(
    options: &[T],
    t: &dyn Fn(&str) -> String,
    providers: Option<&[AppProvider]>,
) -> Vec<ModelsByProviderGroup> {
    let mut groups: Vec<(String, Vec<ModelDisplayOption>)> = Vec::new();
    let push_group = |groups: &mut Vec<(String, Vec<ModelDisplayOption>)>, provider: &str| {
        if !provider.is_empty() && !groups.iter().any(|(id, _)| id == provider) {
            groups.push((provider.to_string(), Vec::new()));
        }
    };
    if let Some(providers) = providers {
        for provider in providers {
            push_group(&mut groups, &provider.id);
        }
    }
    for option in options {
        if let Some((_, list)) = groups.iter_mut().find(|(id, _)| id == option.option_provider()) {
            list.push(ModelDisplayOption {
                id: option.option_id().to_string(),
                label: option.option_label().to_string(),
                provider: option.option_provider().to_string(),
            });
        } else {
            groups.push((
                option.option_provider().to_string(),
                vec![ModelDisplayOption {
                    id: option.option_id().to_string(),
                    label: option.option_label().to_string(),
                    provider: option.option_provider().to_string(),
                }],
            ));
        }
    }
    for (_, list) in groups.iter_mut() {
        list.sort_by(|a, b| locale_compare(&a.label, &b.label));
    }
    groups.sort_by(|(a, _), (b, _)| {
        if a == MANAGED_KIMI_CODE_PROVIDER_ID {
            if b == MANAGED_KIMI_CODE_PROVIDER_ID {
                std::cmp::Ordering::Equal
            } else {
                std::cmp::Ordering::Less
            }
        } else if b == MANAGED_KIMI_CODE_PROVIDER_ID {
            std::cmp::Ordering::Greater
        } else {
            let name_a = provider_display_name(a, t, providers);
            let name_b = provider_display_name(b, t, providers);
            locale_compare(&name_a, &name_b)
        }
    });
    groups
        .into_iter()
        .map(|(provider, options)| ModelsByProviderGroup { provider, options })
        .collect()
}

pub fn provider_registry_host(url: &str) -> String {
    let trimmed = url.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return url.to_string();
    };
    let scheme_lower = scheme.to_ascii_lowercase();
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    if host_port.is_empty() {
        return url.to_string();
    }
    let (host, port) = if host_port.starts_with('[') {
        match host_port.find(']') {
            Some(close) => {
                let host = &host_port[..=close];
                let port = host_port
                    .get(close + 1..)
                    .and_then(|rest| rest.strip_prefix(':'))
                    .unwrap_or("");
                (host.to_string(), port.to_string())
            }
            None => return url.to_string(),
        }
    } else if let Some((host, port)) = host_port.rsplit_once(':') {
        (host.to_string(), port.to_string())
    } else {
        (host_port.to_string(), String::new())
    };
    if host.is_empty() || host.contains(char::is_whitespace) {
        return url.to_string();
    }
    let host = host.to_ascii_lowercase();
    let default_port = if port.is_empty() {
        None
    } else if !port.chars().all(|c| c.is_ascii_digit()) || port.parse::<u32>().is_err() {
        return url.to_string();
    } else {
        Some(port.as_str())
    };
    let keep_port = match (scheme_lower.as_str(), default_port) {
        (_, None) => false,
        ("http" | "ws", Some("80")) | ("https" | "wss", Some("443")) | ("ftp", Some("21")) => false,
        _ => true,
    };
    if keep_port {
        format!("{host}:{}", default_port.unwrap_or(""))
    } else {
        host
    }
}

pub fn resolve_localized(v: &Value, locale: Locale) -> Option<String> {
    match locale {
        Locale::Zh => v
            .get("zh")
            .and_then(Value::as_str)
            .or_else(|| v.get("en").and_then(Value::as_str)),
        Locale::En => v.get("en").and_then(Value::as_str),
    }
    .map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::types::{AppModel, AppProvider};

    fn catalog() -> Vec<AppModel> {
        vec![
            AppModel {
                id: "k2-cheap".to_string(),
                provider: "managed:kimi-code".to_string(),
                model: "kimi-k2-cheap".to_string(),
                displayName: "Kimi K2 Cheap".to_string(),
                maxContextSize: 100_000.0,
                ..Default::default()
            },
            AppModel {
                id: "k2".to_string(),
                provider: "managed:kimi-code".to_string(),
                model: "kimi-k2".to_string(),
                maxContextSize: 250_000.0,
                ..Default::default()
            },
        ]
    }

    fn provider(id: &str, display_name: &str) -> AppProvider {
        AppProvider {
            id: id.to_string(),
            displayName: display_name.to_string(),
            ..Default::default()
        }
    }

    fn option(id: &str, label: &str, provider: &str) -> ModelDisplayOption {
        ModelDisplayOption {
            id: id.to_string(),
            label: label.to_string(),
            provider: provider.to_string(),
        }
    }

    #[core::prelude::v1::test]
    fn resolves_model_display_names_and_prefixes() {
        let models = catalog();
        assert_eq!(
            model_display_name(Some("k2-cheap"), Some(&models)).as_deref(),
            Some("Kimi K2 Cheap")
        );
        assert_eq!(
            model_display_name(Some("k2"), Some(&models)).as_deref(),
            Some("kimi-k2")
        );
        assert_eq!(
            model_display_name(Some("kimi-k2-cheap"), Some(&models)).as_deref(),
            Some("Kimi K2 Cheap")
        );
        assert_eq!(
            model_display_name(Some("provider/moonshot-v1-128k"), Some(&models)).as_deref(),
            Some("moonshot-v1-128k")
        );
        assert_eq!(
            model_display_name(Some("k2.5"), Some(&models)).as_deref(),
            Some("k2.5")
        );
        assert_eq!(model_display_name(None, Some(&models)), None);
        assert_eq!(model_display_name(Some(""), Some(&models)), None);
        assert_eq!(
            model_display_name(Some("k2-cheap"), None).as_deref(),
            Some("k2-cheap")
        );
    }

    #[core::prelude::v1::test]
    fn derives_subagent_effort_suffix() {
        assert_eq!(subagent_effort_suffix(None), None);
        assert_eq!(subagent_effort_suffix(Some("")), None);
        assert_eq!(subagent_effort_suffix(Some("off")), None);
        assert_eq!(subagent_effort_suffix(Some("on")), None);
        assert_eq!(subagent_effort_suffix(Some("low")).as_deref(), Some("Low"));
        assert_eq!(subagent_effort_suffix(Some("high")).as_deref(), Some("High"));
        assert_eq!(subagent_effort_suffix(Some("max")).as_deref(), Some("Max"));
    }

    #[core::prelude::v1::test]
    fn resolves_provider_display_names() {
        let t = |key: &str| format!("t:{key}");
        assert_eq!(
            provider_display_name("managed:kimi-code", &t, None),
            "t:providers.kimiSubscription"
        );
        let providers = vec![provider("openai", "My Gateway"), provider("blank", "")];
        assert_eq!(
            provider_display_name("openai", &t, Some(&providers)),
            "My Gateway"
        );
        assert_eq!(provider_display_name("blank", &t, Some(&providers)), "blank");
        assert_eq!(provider_display_name("other", &t, Some(&providers)), "other");
        assert_eq!(provider_display_name("openai", &t, None), "openai");
        assert_eq!(provider_display_name("managed:other", &t, None), "managed:other");
    }

    #[core::prelude::v1::test]
    fn groups_models_pinned_managed_and_sorted_display_names() {
        let t = |key: &str| {
            if key == "providers.kimiSubscription" {
                "Kimi 订阅".to_string()
            } else {
                key.to_string()
            }
        };
        let options = vec![
            option("z/2", "Zeta 2", "zeta"),
            option("m/2", "Kimi K2 Highspeed", "managed:kimi-code"),
            option("a/1", "Alpha 1", "alpha"),
            option("m/1", "Kimi K2", "managed:kimi-code"),
            option("b/1", "Beta 1", "beta"),
        ];
        let providers = vec![
            provider("zeta", "Zeta"),
            provider("beta", "A Beta Gateway"),
            provider("alpha", "Alpha"),
        ];
        let groups = group_models_by_provider(&options, &t, Some(&providers));
        let ids: Vec<&str> = groups.iter().map(|group| group.provider.as_str()).collect();
        assert_eq!(ids, vec!["managed:kimi-code", "beta", "alpha", "zeta"]);
        let labels: Vec<&str> = groups[0]
            .options
            .iter()
            .map(|item| item.label.as_str())
            .collect();
        assert_eq!(labels, vec!["Kimi K2", "Kimi K2 Highspeed"]);

        let groups = group_models_by_provider(&options, &t, None);
        let ids: Vec<&str> = groups.iter().map(|group| group.provider.as_str()).collect();
        assert_eq!(ids, vec!["managed:kimi-code", "alpha", "beta", "zeta"]);

        let subset = vec![options[0].clone(), options[2].clone()];
        let groups = group_models_by_provider(&subset, &t, None);
        let ids: Vec<&str> = groups.iter().map(|group| group.provider.as_str()).collect();
        assert_eq!(ids, vec!["alpha", "zeta"]);
    }

    #[core::prelude::v1::test]
    fn keeps_registered_providers_without_models_as_empty_groups() {
        let t = |key: &str| {
            if key == "providers.kimiSubscription" {
                "Kimi 订阅".to_string()
            } else {
                key.to_string()
            }
        };
        let options = vec![
            option("z/2", "Zeta 2", "zeta"),
            option("m/2", "Kimi K2 Highspeed", "managed:kimi-code"),
            option("a/1", "Alpha 1", "alpha"),
            option("m/1", "Kimi K2", "managed:kimi-code"),
            option("b/1", "Beta 1", "beta"),
        ];
        let providers = vec![
            provider("zeta", "Zeta"),
            provider("beta", "A Beta Gateway"),
            provider("alpha", "Alpha"),
            provider("managed:kimi-code", ""),
            provider("a-empty", "A Empty Gateway"),
        ];
        let groups = group_models_by_provider(&options, &t, Some(&providers));
        let ids: Vec<&str> = groups.iter().map(|group| group.provider.as_str()).collect();
        assert_eq!(
            ids,
            vec!["managed:kimi-code", "beta", "a-empty", "alpha", "zeta"]
        );
        assert!(groups[2].options.is_empty());
    }

    #[core::prelude::v1::test]
    fn parses_registry_host_and_keeps_invalid_url_unchanged() {
        assert_eq!(
            provider_registry_host("https://registry.example.com:8443/v1/index"),
            "registry.example.com:8443"
        );
        assert_eq!(
            provider_registry_host("https://registry.example.com:443/v1"),
            "registry.example.com"
        );
        assert_eq!(
            provider_registry_host("http://user@Example.COM:80/path"),
            "example.com"
        );
        assert_eq!(
            provider_registry_host("http://[::1]:8080/x"),
            "[::1]:8080"
        );
        assert_eq!(provider_registry_host("not a url"), "not a url");
        assert_eq!(provider_registry_host(""), "");
    }
}
