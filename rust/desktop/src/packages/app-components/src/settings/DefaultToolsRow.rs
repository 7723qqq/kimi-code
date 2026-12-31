//! Port of `packages/app-components/src/settings/DefaultToolsRow.vue` (97 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::{AppToolCatalogEntry, AppToolsConfig};
use crate::packages::app_core::src::lib::defaultTools::is_default_tool_enabled;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/DefaultToolsRow.vue";
pub const TS_LINES: usize = 97;

pub const TS_FUNCTIONS: &[&str] = &["enabledCount", "open"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn hint_key(has_remote_hosts: bool) -> &'static str {
    if has_remote_hosts {
        "settings.defaultToolsEntryHintLocalOnly"
    } else {
        "settings.defaultToolsEntryHint"
    }
}

pub fn default_tools_row_el(label: &str, count_label: &str, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .px(px(10.))
        .py(px(8.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .text_size(px(12.))
        .child(div().text_color(th.text).child(label.to_string()))
        .child(div().text_size(px(11.)).text_color(th.faint).child(count_label.to_string()))
}

pub trait DefaultToolsRowHost {
    fn list_tool_catalog(&mut self) -> Result<Vec<AppToolCatalogEntry>, String>;
    fn tools_config(&self) -> Option<AppToolsConfig>;
    fn has_remote_hosts(&self) -> bool;
}

#[derive(Default)]
pub struct DesktopDefaultToolsRowHost;

impl DefaultToolsRowHost for DesktopDefaultToolsRowHost {
    fn list_tool_catalog(&mut self) -> Result<Vec<AppToolCatalogEntry>, String> { Ok(Vec::new()) }
    fn tools_config(&self) -> Option<AppToolsConfig> { None }
    fn has_remote_hosts(&self) -> bool { false }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DefaultToolsRowEvent {
    Open,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DefaultToolsRowState {
    pub tools: Vec<AppToolCatalogEntry>,
    pub loaded: bool,
    pub load_failed: bool,
    pub row_ref_connected: bool,
    pub events: Vec<DefaultToolsRowEvent>,
}

impl Default for DefaultToolsRowState {
    fn default() -> Self {
        Self {
            tools: Vec::new(),
            loaded: false,
            load_failed: false,
            row_ref_connected: true,
            events: Vec::new(),
        }
    }
}

impl DefaultToolsRowState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_mounted(&mut self, host: &mut dyn DefaultToolsRowHost) {
        match host.list_tool_catalog() {
            Ok(tools) => {
                self.tools = tools;
                self.load_failed = false;
            }
            Err(_) => {
                self.tools.clear();
                self.load_failed = true;
            }
        }
        self.loaded = true;
    }

    pub fn enabled_count(&self, host: &dyn DefaultToolsRowHost) -> usize {
        let config = host.tools_config();
        self.tools
            .iter()
            .filter(|tool| is_default_tool_enabled(config.as_ref(), &tool.name))
            .count()
    }

    pub fn has_remote_hosts(&self, host: &dyn DefaultToolsRowHost) -> bool {
        host.has_remote_hosts()
    }

    pub fn open(&mut self) -> bool {
        if !self.row_ref_connected {
            return false;
        }
        self.events.push(DefaultToolsRowEvent::Open);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::types::AppToolCatalogEntry;

    struct Host {
        catalog: Result<Vec<AppToolCatalogEntry>, String>,
        config: Option<AppToolsConfig>,
        remote: bool,
    }

    impl DefaultToolsRowHost for Host {
        fn list_tool_catalog(&mut self) -> Result<Vec<AppToolCatalogEntry>, String> {
            self.catalog.clone()
        }
        fn tools_config(&self) -> Option<AppToolsConfig> {
            self.config.clone()
        }
        fn has_remote_hosts(&self) -> bool {
            self.remote
        }
    }

    #[core::prelude::v1::test]
    fn switches_hint_when_remote_hosts_are_present() {
        assert_eq!(hint_key(true), "settings.defaultToolsEntryHintLocalOnly");
        assert_eq!(hint_key(false), "settings.defaultToolsEntryHint");
    }

    #[core::prelude::v1::test]
    fn loads_catalog_counts_enabled_tools_and_opens_subpage() {
        let mut host = Host {
            catalog: Ok(vec![
                AppToolCatalogEntry { name: "Read".into(), source: "builtin".into() },
                AppToolCatalogEntry { name: "Bash".into(), source: "builtin".into() },
            ]),
            config: Some(AppToolsConfig {
                enabled: None,
                disabled: Some(vec!["Read".into()]),
            }),
            remote: true,
        };
        let mut state = DefaultToolsRowState::new();
        state.on_mounted(&mut host);
        assert!(state.loaded);
        assert!(!state.load_failed);
        assert_eq!(state.enabled_count(&host), 1);
        assert!(state.has_remote_hosts(&host));
        assert!(state.open());
        assert_eq!(state.events, vec![DefaultToolsRowEvent::Open]);
        state.row_ref_connected = false;
        assert!(!state.open());

        host.catalog = Err("offline".into());
        state.on_mounted(&mut host);
        assert!(state.tools.is_empty());
        assert!(state.load_failed);
        assert_eq!(state.enabled_count(&host), 0);
    }
}
