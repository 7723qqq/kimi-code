use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEnvFlags {
    pub is_desktop: bool,
    pub platform: Option<String>,
    pub native_title_bar: bool,
}

impl DesktopEnvFlags {
    pub fn is_macos_desktop(&self) -> bool {
        self.is_desktop && self.platform.as_deref() == Some("darwin")
    }
    pub fn is_windows_desktop(&self) -> bool {
        self.is_desktop && self.platform.as_deref() == Some("win32")
    }
    pub fn is_linux_desktop(&self) -> bool {
        self.is_desktop && self.platform.as_deref() == Some("linux")
    }
    pub fn has_custom_title_bar(&self) -> bool {
        self.is_windows_desktop() || (self.is_linux_desktop() && !self.native_title_bar)
    }
}

pub const QUERY_KEY: &str = "kimi_desktop";
pub const PLATFORM_KEY: &str = "platform";
pub const NATIVE_TITLEBAR_KEY: &str = "kimi_native_titlebar";
pub const STORAGE_KEY: &str = "kimi-desktop";
pub const PLATFORM_STORAGE_KEY: &str = "kimi-desktop-platform";
pub const NATIVE_TITLEBAR_STORAGE_KEY: &str = "kimi-native-titlebar";

fn has_desktop_bridge(available: bool) -> bool {
    available
}

fn detect(
    initial_desktop: bool,
    query: &HashMap<String, String>,
    storage: &mut HashMap<String, String>,
) -> DesktopEnvFlags {
    detect_desktop_env(initial_desktop, query, storage)
}

pub fn session_links_supported(flags: &DesktopEnvFlags) -> bool {
    !flags.is_desktop
}

pub fn detect_desktop_env(
    initial_desktop: bool,
    query: &HashMap<String, String>,
    storage: &mut HashMap<String, String>,
) -> DesktopEnvFlags {
    let mut desktop = initial_desktop;
    if query.contains_key(QUERY_KEY) {
        storage.insert(STORAGE_KEY.to_string(), "1".to_string());
        desktop = true;
    } else {
        desktop = desktop || storage.get(STORAGE_KEY).map(|v| v == "1").unwrap_or(false);
    }
    let platform = if let Some(q_platform) = query.get(PLATFORM_KEY).filter(|v| !v.is_empty()) {
        storage.insert(PLATFORM_STORAGE_KEY.to_string(), q_platform.clone());
        Some(q_platform.clone())
    } else {
        storage.get(PLATFORM_STORAGE_KEY).cloned()
    };
    let native_title_bar = if let Some(q_titlebar) = query.get(NATIVE_TITLEBAR_KEY).filter(|v| !v.is_empty()) {
        storage.insert(NATIVE_TITLEBAR_STORAGE_KEY.to_string(), q_titlebar.clone());
        q_titlebar == "1"
    } else {
        storage
            .get(NATIVE_TITLEBAR_STORAGE_KEY)
            .map(|v| v == "1")
            .unwrap_or(false)
    };
    DesktopEnvFlags { is_desktop: desktop, platform, native_title_bar }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[core::prelude::v1::test]
    fn query_flags_write_session_storage_and_win_over_initial() {
        let mut query = HashMap::new();
        query.insert("kimi_desktop".to_string(), "".to_string());
        query.insert("platform".to_string(), "win32".to_string());
        query.insert("kimi_native_titlebar".to_string(), "0".to_string());
        let mut storage = HashMap::new();
        let flags = detect_desktop_env(false, &query, &mut storage);
        assert!(flags.is_desktop);
        assert!(flags.is_windows_desktop());
        assert!(flags.has_custom_title_bar());
        assert!(!flags.native_title_bar);
        assert_eq!(storage.get("kimi-desktop").map(String::as_str), Some("1"));
        assert_eq!(storage.get("kimi-desktop-platform").map(String::as_str), Some("win32"));
    }

    #[core::prelude::v1::test]
    fn stored_flags_are_reused_without_query() {
        let mut storage = HashMap::new();
        storage.insert("kimi-desktop".to_string(), "1".to_string());
        storage.insert("kimi-desktop-platform".to_string(), "linux".to_string());
        storage.insert("kimi-native-titlebar".to_string(), "1".to_string());
        let flags = detect_desktop_env(false, &HashMap::new(), &mut storage);
        assert!(flags.is_linux_desktop());
        assert!(flags.native_title_bar);
        assert!(!flags.has_custom_title_bar());
        assert!(!DesktopEnvFlags { is_desktop: false, platform: None, native_title_bar: false }.has_custom_title_bar());
    }
}