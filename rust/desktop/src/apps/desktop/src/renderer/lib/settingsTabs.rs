//! Port of `apps/desktop/src/renderer/lib/settingsTabs.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/settingsTabs.ts";
pub const TS_LINES: usize = 54;

pub type SettingsTab = String;
pub type IconName = String;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsTabDef {
    pub id: SettingsTab,
    pub label_key: String,
    pub icon: IconName,
}

fn tab(id: &str, label_key: &str, icon: &str) -> SettingsTabDef {
    SettingsTabDef { id: id.to_string(), label_key: label_key.to_string(), icon: icon.to_string() }
}

pub fn settings_tabs() -> Vec<SettingsTabDef> {
    vec![
        tab("general", "settings.tabs.general", "sliders"),
        tab("account", "settings.tabs.account", "user"),
        tab("agent", "settings.tabs.agent", "robot"),
        tab("mcp", "settings.tabs.mcp", "mcp"),
        tab("providers", "settings.tabs.providers", "bolt"),
        tab("hosts", "settings.tabs.hosts", "server"),
        tab("remoteControl", "settings.tabs.remoteControl", "device-mobile"),
        tab("browser", "settings.tabs.browser", "browser"),
        tab("worktrees", "worktreeManage.tabLabel", "git-fork"),
        tab("plugins", "settings.tabs.plugins", "plugin"),
        tab("superagent", "settings.tabs.superagent", "sparkles"),
        tab("shortcuts", "settings.tabs.shortcuts", "keyboard"),
        tab("advanced", "settings.tabs.advanced", "info"),
        tab("lab", "settings.tabs.lab", "flask"),
        tab("archived", "settings.tabs.archived", "archive"),
    ]
}

pub fn visible_settings_tabs(desktop_bridge: bool, plugins_unsupported: bool) -> Vec<SettingsTabDef> {
    settings_tabs()
        .into_iter()
        .filter(|t| {
            (t.id != "plugins" || !plugins_unsupported)
                && (desktop_bridge || (t.id != "browser" && t.id != "shortcuts"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn filters_plugins_and_desktop_only_tabs() {
        let all = visible_settings_tabs(true, false);
        assert!(all.iter().any(|t| t.id == "plugins"));
        assert!(all.iter().any(|t| t.id == "browser"));
        let web = visible_settings_tabs(false, true);
        assert!(!web.iter().any(|t| t.id == "plugins"));
        assert!(!web.iter().any(|t| t.id == "browser"));
        assert!(!web.iter().any(|t| t.id == "shortcuts"));
        assert_eq!(web.len(), 12);
    }
}