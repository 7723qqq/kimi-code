//! Port of `apps/desktop/src/renderer/internal-page/internalPage.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::model::positionMapping::serialize_mention;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/internal-page/internalPage.ts";
pub const TS_LINES: usize = 71;

pub const INTERNAL_SETTINGS_TABS: &[&str] = &["account", "general", "providers", "shortcuts", "lab"];
pub const INTERNAL_PLUGINS_VIEWS: &[&str] = &["marketplace", "installed"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewSessionOptions {
    pub prompt: Option<String>,
    pub model_id: Option<String>,
    pub skill_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InternalPage {
    Login,
    Settings { tab: String },
    Plugins { view: String },
    PluginDetail { plugin_id: String },
    NewSession(NewSessionOptions),
}

fn is_settings_tab(value: &str) -> bool {
    INTERNAL_SETTINGS_TABS.contains(&value)
}

fn query_params(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        let decode = |text: &str| {
            crate::packages::app_core::src::api::pathEncoding::percent_decode(&text.replace('+', " "))
        };
        out.push((decode(key), decode(value)));
    }
    out
}

fn param(params: &[(String, String)], key: &str) -> Option<String> {
    let value = params.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())?;
    if value.trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

pub fn parse_internal_page(link: &str) -> Option<InternalPage> {
    let trimmed = link.trim();
    let (path_part, query_part) = match trimmed.find('?') {
        Some(index) => (&trimmed[..index], &trimmed[index + 1..]),
        None => (trimmed, ""),
    };
    let path = path_part.trim_matches('/');
    let params = query_params(query_part);
    let segments: Vec<&str> = path.split('/').collect();
    if segments.len() != 2 {
        return None;
    }
    let (section, page) = (segments[0], segments[1]);
    if section == "auth" {
        return if page == "login" {
            Some(InternalPage::Login)
        } else {
            None
        };
    }
    if section == "settings" {
        return if is_settings_tab(page) {
            Some(InternalPage::Settings { tab: page.to_string() })
        } else {
            None
        };
    }
    if section == "plugins" {
        if page == "marketplace" || page == "installed" {
            return Some(InternalPage::Plugins { view: page.to_string() });
        }
        let plugin_id = if page == "detail" { param(&params, "id") } else { None };
        return plugin_id.map(|plugin_id| InternalPage::PluginDetail { plugin_id });
    }
    if section == "sessions" && page == "new" {
        return Some(InternalPage::NewSession(NewSessionOptions {
            prompt: param(&params, "prompt"),
            model_id: param(&params, "model_id"),
            skill_id: param(&params, "skill_id"),
        }));
    }
    None
}

pub fn new_session_composer_text(prompt: Option<&str>, skill: Option<(&str, &str)>) -> String {
    let pill = match skill {
        Some((name, path)) => format!("{} ", serialize_mention("skill", name, path, None)),
        None => String::new(),
    };
    format!("{pill}{}", prompt.unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_every_internal_page_kind() {
        assert_eq!(parse_internal_page("auth/login"), Some(InternalPage::Login));
        for tab in INTERNAL_SETTINGS_TABS {
            assert_eq!(
                parse_internal_page(&format!("settings/{tab}")),
                Some(InternalPage::Settings { tab: (*tab).to_string() })
            );
        }
        assert_eq!(
            parse_internal_page("plugins/marketplace"),
            Some(InternalPage::Plugins { view: "marketplace".into() })
        );
        assert_eq!(
            parse_internal_page("plugins/installed"),
            Some(InternalPage::Plugins { view: "installed".into() })
        );
        assert_eq!(
            parse_internal_page("plugins/detail?id=kimi-cu"),
            Some(InternalPage::PluginDetail { plugin_id: "kimi-cu".into() })
        );
        assert_eq!(
            parse_internal_page("sessions/new"),
            Some(InternalPage::NewSession(NewSessionOptions::default()))
        );
        assert_eq!(
            parse_internal_page("sessions/new?prompt=Review%20this%20PR"),
            Some(InternalPage::NewSession(NewSessionOptions { prompt: Some("Review this PR".into()), ..Default::default() }))
        );
        assert_eq!(
            parse_internal_page("sessions/new?model_id=kimi-code/k3.1-pro"),
            Some(InternalPage::NewSession(NewSessionOptions { model_id: Some("kimi-code/k3.1-pro".into()), ..Default::default() }))
        );
        assert_eq!(
            parse_internal_page("sessions/new?skill_id=code-review"),
            Some(InternalPage::NewSession(NewSessionOptions { skill_id: Some("code-review".into()), ..Default::default() }))
        );
        assert_eq!(
            parse_internal_page("sessions/new?prompt=%E5%AE%A1%E6%9F%A5&model_id=kimi-code/k3.1-pro&skill_id=code-review"),
            Some(InternalPage::NewSession(NewSessionOptions {
                prompt: Some("审查".into()),
                model_id: Some("kimi-code/k3.1-pro".into()),
                skill_id: Some("code-review".into()),
            }))
        );
    }

    #[core::prelude::v1::test]
    fn tolerates_slashes_and_ignores_empty_params() {
        assert_eq!(parse_internal_page(" /settings/account/ "), Some(InternalPage::Settings { tab: "account".into() }));
        assert_eq!(
            parse_internal_page("sessions/new?prompt=&model_id=%20&from=banner"),
            Some(InternalPage::NewSession(NewSessionOptions::default()))
        );
    }

    #[core::prelude::v1::test]
    fn rejects_unknown_or_malformed_links() {
        for link in [
            "",
            "settings",
            "settings/browser",
            "settings/account/extra",
            "auth/logout",
            "plugins/detail",
            "plugins/detail?id=",
            "sessions/open",
            "https://www.kimi.com/code",
        ] {
            assert_eq!(parse_internal_page(link), None, "link={link}");
        }
    }

    #[core::prelude::v1::test]
    fn builds_new_session_composer_text() {
        let skill = Some(("code-review", "/skills/code-review/SKILL.md"));
        let pill = serialize_mention("skill", "code-review", "/skills/code-review/SKILL.md", None);
        assert_eq!(new_session_composer_text(Some("Review this PR"), skill.clone()), format!("{pill} Review this PR"));
        assert_eq!(new_session_composer_text(Some("Review this PR"), None), "Review this PR");
        assert_eq!(new_session_composer_text(None, skill), format!("{pill} "));
        assert_eq!(new_session_composer_text(None, None), "");
    }
}
