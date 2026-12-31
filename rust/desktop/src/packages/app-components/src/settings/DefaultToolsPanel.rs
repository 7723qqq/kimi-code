//! Port of `packages/app-components/src/settings/DefaultToolsPanel.vue` (317 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::app_client::src::composables::useConfirmDialog::{
    ConfirmOptions, ConfirmVariant,
};
use crate::packages::app_core::src::api::types::{AppToolCatalogEntry, AppToolsConfig};
use crate::packages::app_core::src::lib::defaultTools::{
    is_default_tool_enabled, rebase_default_tools_config, set_default_tool_enabled,
};
use crate::packages::app_core::src::lib::tool_text::toolLabel;
use crate::packages::app_components::src::settings::defaultToolsCatalog::{
    default_tool_label_key, group_default_tools, DefaultToolGroup,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/DefaultToolsPanel.vue";
pub const TS_LINES: usize = 317;

pub const TS_FUNCTIONS: &[&str] = &[
    "cloneConfig",
    "configKey",
    "resetDraft",
    "applyStoreConfig",
    "load",
    "enabledFor",
    "displayLabel",
    "setEnabled",
    "save",
    "confirmDiscard",
    "requestBack",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn default_tools_panel_el(rows: Vec<AnyElement>, th: Theme) -> Div {
    let _ = th;
    let mut panel = div().flex().flex_col().gap(px(6.));
    for row in rows {
        panel = panel.child(row);
    }
    panel
}

pub fn config_key(enabled: Option<&[String]>, disabled: Option<&[String]>) -> String {
    let sort_opt = |slice: Option<&[String]>| -> Value {
        match slice {
            None => Value::Null,
            Some(items) => {
                let mut sorted = items.to_vec();
                sorted.sort();
                Value::Array(sorted.into_iter().map(Value::String).collect())
            }
        }
    };
    json!({
        "enabled": sort_opt(enabled),
        "disabled": sort_opt(disabled),
    })
    .to_string()
}

pub fn is_dirty(saved_key: &str, draft_key: &str) -> bool {
    saved_key != draft_key
}

pub fn config_key_of(config: &AppToolsConfig) -> String {
    config_key(config.enabled.as_deref(), config.disabled.as_deref())
}

pub fn clone_config(config: Option<&AppToolsConfig>) -> AppToolsConfig {
    AppToolsConfig {
        enabled: config.and_then(|config| config.enabled.clone()),
        disabled: config.and_then(|config| config.disabled.clone()),
    }
}

fn parse_tools_config(value: &Value) -> Option<AppToolsConfig> {
    let Some(object) = value.as_object() else {
        return None;
    };
    let parse_list = |key: &str| -> Option<Vec<String>> {
        object.get(key).and_then(Value::as_array).map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
    };
    Some(AppToolsConfig {
        enabled: parse_list("enabled"),
        disabled: parse_list("disabled"),
    })
}

pub fn config_tools(config: &Value) -> Option<AppToolsConfig> {
    if config.is_null() {
        return None;
    }
    match config.get("tools") {
        Some(tools) if !tools.is_null() => parse_tools_config(tools),
        _ => Some(AppToolsConfig::default()),
    }
}

pub trait DefaultToolsPanelHost {
    fn config(&self) -> Value;
    fn load_config(&mut self) -> bool;
    fn list_tool_catalog(&mut self) -> Result<Vec<AppToolCatalogEntry>, String>;
    fn update_config(&mut self, patch: &Value) -> bool;
    fn confirm_discard(&mut self, options: &ConfirmOptions) -> bool;
    fn has_remote_hosts(&self) -> bool;
}

pub struct DesktopDefaultToolsPanelHost<'a> {
    pub config_val: Value,
    pub confirm: &'a mut dyn FnMut(&ConfirmOptions) -> bool,
}

impl DefaultToolsPanelHost for DesktopDefaultToolsPanelHost<'_> {
    fn config(&self) -> Value { self.config_val.clone() }
    fn load_config(&mut self) -> bool {
        use crate::packages::app_components::src::composables::desktopHost as host;
        match host::call("getConfig", serde_json::json!([])) { Ok(config) => { self.config_val = config; true }, Err(error) => { host::warn(&error); false } }
    }
    fn list_tool_catalog(&mut self) -> Result<Vec<AppToolCatalogEntry>, String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::array(&host::call("listToolCatalog", serde_json::json!([]))?)?.iter().map(|value| Ok(AppToolCatalogEntry {
            name: value.get("name").and_then(Value::as_str).ok_or("tool catalog entry requires name")?.into(), source: host::string(value, "source"),
        })).collect()
    }
    fn update_config(&mut self, patch: &Value) -> bool {
        use crate::packages::app_components::src::composables::desktopHost as host;
        let store = crate::packages::app_client::src::stores::config::config_store();
        let mut store = store.borrow_mut();
        let saved = store.update_config_now(patch, &mut |patch| host::call("setConfig", serde_json::json!([patch])));
        if let Some(config) = &store.config { self.config_val = config.clone(); }
        saved
    }
    fn confirm_discard(&mut self, options: &ConfirmOptions) -> bool { (self.confirm)(options) }
    fn has_remote_hosts(&self) -> bool { !crate::packages::app_client::src::stores::hosts::hosts_store().hosts().is_empty() }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DefaultToolsPanelEvent {
    Back,
    Toast { title: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct DefaultToolsPanelState {
    pub tools: Vec<AppToolCatalogEntry>,
    pub loading: bool,
    pub load_failed: bool,
    pub saving: bool,
    pub save_failed: bool,
    pub saved_config: AppToolsConfig,
    pub draft_config: AppToolsConfig,
    pub events: Vec<DefaultToolsPanelEvent>,
}

impl Default for DefaultToolsPanelState {
    fn default() -> Self {
        Self {
            tools: Vec::new(),
            loading: true,
            load_failed: false,
            saving: false,
            save_failed: false,
            saved_config: AppToolsConfig::default(),
            draft_config: AppToolsConfig::default(),
            events: Vec::new(),
        }
    }
}

impl DefaultToolsPanelState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn grouped_tools(&self) -> Vec<DefaultToolGroup> {
        group_default_tools(&self.tools)
    }

    pub fn saved_key(&self) -> String {
        config_key_of(&self.saved_config)
    }

    pub fn draft_key(&self) -> String {
        config_key_of(&self.draft_config)
    }

    pub fn dirty(&self) -> bool {
        is_dirty(&self.saved_key(), &self.draft_key())
    }

    pub fn has_config(host: &dyn DefaultToolsPanelHost) -> bool {
        !host.config().is_null()
    }

    pub fn reset_draft(&mut self, config: Option<&AppToolsConfig>) {
        let cloned = clone_config(config);
        self.saved_config = cloned.clone();
        self.draft_config = cloned;
    }

    pub fn apply_store_config(&mut self, config: Option<&AppToolsConfig>) {
        if !self.dirty() {
            self.reset_draft(config);
            return;
        }
        self.draft_config = rebase_default_tools_config(
            Some(&self.saved_config),
            &self.draft_config,
            config,
        );
        self.saved_config = clone_config(config);
        self.save_failed = false;
    }

    pub fn watch_config(&mut self, host: &dyn DefaultToolsPanelHost) {
        let config = host.config();
        if config.is_null() || self.saving {
            return;
        }
        let tools = config_tools(&config);
        self.apply_store_config(tools.as_ref());
    }

    pub fn on_mounted(&mut self, host: &mut dyn DefaultToolsPanelHost) {
        self.load(host);
        self.watch_config(host);
    }

    pub fn load(&mut self, host: &mut dyn DefaultToolsPanelHost) {
        self.loading = true;
        self.load_failed = false;
        let catalog = host.list_tool_catalog();
        let loaded_config = host.load_config();
        match catalog {
            Ok(tools) if loaded_config && Self::has_config(host) => {
                self.tools = tools;
            }
            _ => {
                self.load_failed = true;
            }
        }
        self.loading = false;
    }

    pub fn enabled_for(&self, name: &str) -> bool {
        is_default_tool_enabled(Some(&self.draft_config), name)
    }

    pub fn display_label(&self, name: &str, locale: Locale) -> String {
        if let Some(key) = default_tool_label_key(name) {
            return t(locale, key).to_string();
        }
        let translator = |key: &str, _params: Option<&serde_json::Map<String, Value>>| {
            t(locale, key).to_string()
        };
        toolLabel(&translator, name, None)
    }

    pub fn set_enabled(&mut self, host: &dyn DefaultToolsPanelHost, name: &str, enabled: bool) {
        if self.saving || !Self::has_config(host) {
            return;
        }
        self.draft_config = set_default_tool_enabled(Some(&self.draft_config), name, enabled);
        self.save_failed = false;
    }

    pub fn save(&mut self, host: &mut dyn DefaultToolsPanelHost, locale: Locale) -> bool {
        if !self.dirty() || self.saving || !Self::has_config(host) {
            return false;
        }
        self.saving = true;
        self.save_failed = false;
        let before_config = host.config();
        let next = clone_config(Some(&self.draft_config));
        let saved = host.update_config(&json!({
            "tools": { "enabled": next.enabled, "disabled": next.disabled }
        }));
        self.saving = false;
        let latest_config = host.config();
        let latest_tools = config_tools(&latest_config);
        let before_tools = config_tools(&before_config);
        let updated_in_flight = !latest_config.is_null()
            && config_key_of(latest_tools.as_ref().unwrap_or(&AppToolsConfig::default()))
                != config_key_of(before_tools.as_ref().unwrap_or(&AppToolsConfig::default()));
        if saved {
            self.reset_draft(if updated_in_flight {
                latest_tools.as_ref()
            } else {
                Some(&next)
            });
            self.events.push(DefaultToolsPanelEvent::Toast {
                title: t(locale, "settings.defaultToolsSaved").to_string(),
            });
            true
        } else {
            if updated_in_flight {
                self.apply_store_config(latest_tools.as_ref());
            }
            self.save_failed = true;
            false
        }
    }

    pub fn confirm_discard(
        &mut self,
        host: &mut dyn DefaultToolsPanelHost,
        locale: Locale,
    ) -> bool {
        if self.saving {
            return false;
        }
        if !self.dirty() {
            return true;
        }
        let options = ConfirmOptions {
            title: t(locale, "settings.defaultToolsDiscardTitle").to_string(),
            message: Some(t(locale, "settings.defaultToolsDiscardMessage").to_string()),
            confirm_label: Some(t(locale, "settings.defaultToolsDiscardConfirm").to_string()),
            variant: Some(ConfirmVariant::Danger),
            initial_focus: Some("cancel".to_string()),
            ..ConfirmOptions::default()
        };
        host.confirm_discard(&options)
    }

    pub fn request_back(
        &mut self,
        host: &mut dyn DefaultToolsPanelHost,
        locale: Locale,
    ) -> bool {
        if !self.confirm_discard(host, locale) {
            return false;
        }
        self.draft_config = self.saved_config.clone();
        self.events.push(DefaultToolsPanelEvent::Back);
        true
    }

    pub fn has_remote_hosts(host: &dyn DefaultToolsPanelHost) -> bool {
        host.has_remote_hosts()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        config: Value,
        catalog: Result<Vec<AppToolCatalogEntry>, String>,
        load_ok: bool,
        update_ok: bool,
        confirm: bool,
        remote: bool,
        updates: Vec<Value>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                config: json!({"tools": {"disabled": ["Read"]}}),
                catalog: Ok(vec![
                    AppToolCatalogEntry { name: "Read".into(), source: "builtin".into() },
                    AppToolCatalogEntry { name: "Bash".into(), source: "builtin".into() },
                    AppToolCatalogEntry { name: "Custom".into(), source: "mcp".into() },
                ]),
                load_ok: true,
                update_ok: true,
                confirm: true,
                remote: false,
                updates: Vec::new(),
            }
        }
    }

    impl DefaultToolsPanelHost for Host {
        fn config(&self) -> Value {
            self.config.clone()
        }
        fn load_config(&mut self) -> bool {
            self.load_ok
        }
        fn list_tool_catalog(&mut self) -> Result<Vec<AppToolCatalogEntry>, String> {
            self.catalog.clone()
        }
        fn update_config(&mut self, patch: &Value) -> bool {
            self.updates.push(patch.clone());
            if self.update_ok {
                if let (Some(base), Some(patch_obj)) =
                    (self.config.as_object_mut(), patch.as_object())
                {
                    for (key, value) in patch_obj {
                        base.insert(key.clone(), value.clone());
                    }
                }
            }
            self.update_ok
        }
        fn confirm_discard(&mut self, _options: &ConfirmOptions) -> bool {
            self.confirm
        }
        fn has_remote_hosts(&self) -> bool {
            self.remote
        }
    }

    #[core::prelude::v1::test]
    fn normalizes_tool_config_order_for_dirty_detection() {
        let a = config_key(Some(&["b".into(), "a".into()]), None);
        let b = config_key(Some(&["a".into(), "b".into()]), None);
        assert!(!is_dirty(&a, &b));
        let c = config_key(Some(&["a".into()]), None);
        assert!(is_dirty(&a, &c));
        assert_eq!(config_tools(&Value::Null), None);
        assert_eq!(config_tools(&json!({})), Some(AppToolsConfig::default()));
        assert_eq!(
            config_tools(&json!({"tools": {"enabled": ["Read"]}}))
                .unwrap()
                .enabled,
            Some(vec!["Read".to_string()])
        );
    }

    #[core::prelude::v1::test]
    fn loads_manages_dirty_state_and_saves_with_rebase() {
        let mut host = Host::default();
        let mut state = DefaultToolsPanelState::new();
        state.on_mounted(&mut host);
        assert!(!state.loading && !state.load_failed);
        assert_eq!(state.tools.len(), 3);
        assert_eq!(state.grouped_tools().len(), 3);
        assert!(!state.enabled_for("Read"));
        assert!(state.enabled_for("Bash"));
        assert_eq!(
            state.display_label("Read", Locale::En),
            t(Locale::En, "settings.defaultToolsLabels.read")
        );
        assert_eq!(state.display_label("Custom", Locale::En), "Custom");

        state.set_enabled(&host, "Read", true);
        assert!(state.enabled_for("Read"));
        assert!(state.dirty());
        host.config = json!({"tools": {"disabled": ["Read", "Bash"]}});
        state.watch_config(&host);
        assert!(state.dirty());
        assert!(state.enabled_for("Read"));
        assert!(!state.enabled_for("Bash"));

        assert!(state.save(&mut host, Locale::En));
        assert!(!state.dirty());
        assert!(!state.saving);
        assert_eq!(host.updates.len(), 1);
        assert!(state.events.iter().any(|e| matches!(e, DefaultToolsPanelEvent::Toast { .. })));
        assert!(state.request_back(&mut host, Locale::En));
        assert!(matches!(state.events.last(), Some(DefaultToolsPanelEvent::Back)));

        host.catalog = Err("offline".into());
        state.load(&mut host);
        assert!(state.load_failed);
        assert!(!state.loading);
        host.catalog = Ok(Vec::new());
        host.load_ok = false;
        state.load(&mut host);
        assert!(state.load_failed);
        host.load_ok = true;
        host.config = Value::Null;
        state.load(&mut host);
        assert!(state.load_failed);
    }

    #[core::prelude::v1::test]
    fn confirms_discard_and_reports_save_failures() {
        let mut host = Host::default();
        let mut state = DefaultToolsPanelState::new();
        state.on_mounted(&mut host);
        state.set_enabled(&host, "Read", true);
        host.confirm = false;
        assert!(!state.confirm_discard(&mut host, Locale::En));
        assert!(!state.request_back(&mut host, Locale::En));
        host.confirm = true;
        assert!(state.confirm_discard(&mut host, Locale::En));

        host.update_ok = false;
        assert!(!state.save(&mut host, Locale::En));
        assert!(state.save_failed);
        assert!(state.dirty());
        assert!(!DefaultToolsPanelState::has_remote_hosts(&host));
        host.remote = true;
        assert!(DefaultToolsPanelState::has_remote_hosts(&host));
        assert!(!state.saved_key().is_empty());
    }
}
