#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthRegionSupport {
    Pending,
    Supported,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthLoginCardSpec {
    pub region: String,
    pub title_key: String,
    pub hint_key: Option<String>,
    pub domain: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthLoginCard {
    pub region: Option<String>,
    pub title_key: String,
    pub hint_key: Option<String>,
    pub domain: Option<String>,
    pub disabled: bool,
}

pub fn resolve_oauth_login_cards(
    support: OAuthRegionSupport,
    region_cards: &[OAuthLoginCardSpec],
    fallback_title_key: &str,
    fallback_hint_key: &str,
) -> Vec<OAuthLoginCard> {
    if support == OAuthRegionSupport::Unsupported {
        return vec![OAuthLoginCard {
            region: None,
            title_key: fallback_title_key.to_string(),
            hint_key: Some(fallback_hint_key.to_string()),
            domain: None,
            disabled: false,
        }];
    }
    region_cards
        .iter()
        .map(|card| OAuthLoginCard {
            region: Some(card.region.clone()),
            title_key: card.title_key.clone(),
            hint_key: card.hint_key.clone(),
            domain: card.domain.clone(),
            disabled: support == OAuthRegionSupport::Pending,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPlatformLoginOption {
    pub id: &'static str,
    pub name: &'static str,
    pub console_host: &'static str,
}

pub const OPEN_PLATFORM_LOGIN_OPTIONS: [OpenPlatformLoginOption; 3] = [
    OpenPlatformLoginOption {
        id: "moonshot-cn",
        name: "Kimi Platform (API key · platform.kimi.com)",
        console_host: "platform.kimi.com",
    },
    OpenPlatformLoginOption {
        id: "moonshot-ai",
        name: "Kimi Platform (API key · platform.kimi.ai)",
        console_host: "platform.kimi.ai",
    },
    OpenPlatformLoginOption {
        id: "google-aistudio",
        name: "Google AI Studio (API key · aistudio.google.com)",
        console_host: "aistudio.google.com",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn returns_fallback_for_unsupported_region_support() {
        let cards = resolve_oauth_login_cards(
            OAuthRegionSupport::Unsupported,
            &[OAuthLoginCardSpec {
                region: "cn".to_string(),
                title_key: "region.cn".to_string(),
                hint_key: None,
                domain: Some("kimi.com".to_string()),
            }],
            "fallback.title",
            "fallback.hint",
        );
        assert_eq!(cards.len(), 1);
        assert!(!cards[0].disabled);
        assert_eq!(cards[0].title_key, "fallback.title");
        assert_eq!(cards[0].hint_key.as_deref(), Some("fallback.hint"));
    }

    #[core::prelude::v1::test]
    fn marks_region_cards_disabled_while_pending() {
        let specs = vec![OAuthLoginCardSpec {
            region: "cn".to_string(),
            title_key: "region.cn".to_string(),
            hint_key: Some("region.cn.hint".to_string()),
            domain: Some("kimi.com".to_string()),
        }];
        let pending = resolve_oauth_login_cards(OAuthRegionSupport::Pending, &specs, "t", "h");
        assert!(pending[0].disabled);
        assert_eq!(pending[0].region.as_deref(), Some("cn"));
        let supported = resolve_oauth_login_cards(OAuthRegionSupport::Supported, &specs, "t", "h");
        assert!(!supported[0].disabled);
        assert_eq!(OPEN_PLATFORM_LOGIN_OPTIONS.len(), 3);
        assert_eq!(OPEN_PLATFORM_LOGIN_OPTIONS[2].console_host, "aistudio.google.com");
    }
}