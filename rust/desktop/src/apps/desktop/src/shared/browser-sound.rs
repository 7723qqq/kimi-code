#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserSound {
    Muted,
    On,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserSiteSound {
    Default,
    On,
    Muted,
}

impl BrowserSiteSound {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::On => "on",
            Self::Muted => "muted",
        }
    }
}

pub fn is_browser_sound(value: &serde_json::Value) -> bool {
    matches!(value.as_str(), Some("muted" | "on"))
}

pub fn is_browser_site_sound(value: &serde_json::Value) -> bool {
    matches!(value.as_str(), Some("default" | "on" | "muted"))
}

pub fn resolve_browser_sound_muted(global: BrowserSound, site: BrowserSiteSound) -> bool {
    let effective = match site {
        BrowserSiteSound::Default => global,
        BrowserSiteSound::On => BrowserSound::On,
        BrowserSiteSound::Muted => BrowserSound::Muted,
    };
    effective == BrowserSound::Muted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_sound_enum_values() {
        assert!(is_browser_sound(&serde_json::json!("muted")));
        assert!(!is_browser_sound(&serde_json::json!("default")));
        assert!(is_browser_site_sound(&serde_json::json!("default")));
        assert!(!is_browser_site_sound(&serde_json::json!(true)));
    }

    #[core::prelude::v1::test]
    fn site_setting_overrides_global_when_not_default() {
        assert!(resolve_browser_sound_muted(BrowserSound::Muted, BrowserSiteSound::Default));
        assert!(!resolve_browser_sound_muted(BrowserSound::Muted, BrowserSiteSound::On));
        assert!(resolve_browser_sound_muted(BrowserSound::On, BrowserSiteSound::Muted));
        assert!(!resolve_browser_sound_muted(BrowserSound::On, BrowserSiteSound::Default));
    }
}