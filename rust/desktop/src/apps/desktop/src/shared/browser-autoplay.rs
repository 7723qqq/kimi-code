#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserAutoplay {
    Block,
    Allow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserSiteAutoplay {
    Default,
    Allow,
    Block,
}

impl BrowserSiteAutoplay {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Allow => "allow",
            Self::Block => "block",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserAutoplayPolicy {
    DocumentUserActivationRequired,
    UserGestureRequired,
    NoUserGestureRequired,
}

impl BrowserAutoplayPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DocumentUserActivationRequired => "document-user-activation-required",
            Self::UserGestureRequired => "user-gesture-required",
            Self::NoUserGestureRequired => "no-user-gesture-required",
        }
    }
}

pub fn is_browser_autoplay(value: &serde_json::Value) -> bool {
    matches!(value.as_str(), Some("block" | "allow"))
}

pub fn is_browser_site_autoplay(value: &serde_json::Value) -> bool {
    matches!(value.as_str(), Some("default" | "allow" | "block"))
}

pub fn resolve_browser_autoplay_policy(
    global: BrowserAutoplay,
    site: BrowserSiteAutoplay,
) -> BrowserAutoplayPolicy {
    if site == BrowserSiteAutoplay::Block {
        return BrowserAutoplayPolicy::UserGestureRequired;
    }
    if site == BrowserSiteAutoplay::Allow || global == BrowserAutoplay::Allow {
        BrowserAutoplayPolicy::NoUserGestureRequired
    } else {
        BrowserAutoplayPolicy::DocumentUserActivationRequired
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_autoplay_values() {
        assert!(is_browser_autoplay(&serde_json::json!("allow")));
        assert!(!is_browser_autoplay(&serde_json::json!("default")));
        assert!(is_browser_site_autoplay(&serde_json::json!("default")));
        assert!(!is_browser_site_autoplay(&serde_json::json!("muted")));
    }

    #[core::prelude::v1::test]
    fn resolves_site_override_policy() {
        assert_eq!(
            resolve_browser_autoplay_policy(BrowserAutoplay::Block, BrowserSiteAutoplay::Block),
            BrowserAutoplayPolicy::UserGestureRequired
        );
        assert_eq!(
            resolve_browser_autoplay_policy(BrowserAutoplay::Block, BrowserSiteAutoplay::Default),
            BrowserAutoplayPolicy::DocumentUserActivationRequired
        );
        assert_eq!(
            resolve_browser_autoplay_policy(BrowserAutoplay::Allow, BrowserSiteAutoplay::Default),
            BrowserAutoplayPolicy::NoUserGestureRequired
        );
        assert_eq!(
            resolve_browser_autoplay_policy(BrowserAutoplay::Block, BrowserSiteAutoplay::Allow).as_str(),
            "no-user-gesture-required"
        );
    }
}