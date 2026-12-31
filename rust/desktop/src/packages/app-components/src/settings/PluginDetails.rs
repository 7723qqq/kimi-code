//! Port of `packages/app-components/src/extensions/plugins/PluginDetails.vue` (599 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use crate::packages::app_client::src::composables::useMcpAuthorization::{
    McpAuthorizationTarget, McpAuthorizationViewState,
};
use crate::packages::app_client::src::composables::usePlugins::{
    is_kimi_cu_mac_capability, is_kimi_cu_permission_missing, is_web_bridge_extension_disconnected,
    plugin_uses_installed_capabilities, read_kimi_cu_permissions, PluginListState,
    PluginSummary, PluginViewModel,
};
use crate::packages::app_core::src::api::types::{
    AppPluginCapabilities, AppPluginInfo, AppPluginMcpServerInfo,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/PluginDetails.vue";
pub const TS_LINES: usize = 599;

pub const TS_FUNCTIONS: &[&str] = &[
    "authorLabel",
    "originLabelKey",
    "findFlag",
    "diagnosticVariant",
    "diagnosticLabel",
    "onToggleMcp",
    "loadCapabilities",
    "refreshAuthorizationStatuses",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn author_label(name: Option<&str>, email: Option<&str>) -> Option<String> {
    match (name.filter(|s| !s.is_empty()), email.filter(|s| !s.is_empty())) {
        (Some(n), Some(e)) => Some(format!("{n} <{e}>")),
        (Some(n), None) => Some(n.to_string()),
        (None, Some(e)) => Some(e.to_string()),
        (None, None) => None,
    }
}

pub fn plugin_details_el(
    title: &str,
    description: &str,
    author: Option<&str>,
    origin_label: &str,
    th: Theme,
    capabilities: Option<AnyElement>,
) -> Div {
    let mut card = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(12.))
        .rounded(px(12.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(title.to_string()))
                .child(div().text_size(px(11.)).text_color(th.faint).child(origin_label.to_string())),
        );
    if !description.is_empty() {
        card = card.child(div().text_size(px(12.)).text_color(th.muted).child(description.to_string()));
    }
    if let Some(a) = author.filter(|s| !s.is_empty()) {
        card = card.child(div().text_size(px(11.)).text_color(th.faint).child(a.to_string()));
    }
    if let Some(caps) = capabilities {
        card = card.child(caps);
    }
    card
}

pub fn origin_label_key(
    source_view: &str,
    installed_origin: Option<&str>,
    official: bool,
    has_catalog_entry: bool,
) -> &'static str {
    if source_view == "installed" && installed_origin == Some("custom") {
        return "settings.plugins.custom";
    }
    if official {
        return "settings.plugins.official";
    }
    if has_catalog_entry {
        return "settings.plugins.curated";
    }
    if installed_origin == Some("marketplace") {
        "settings.plugins.marketplaceGroup"
    } else {
        "settings.plugins.custom"
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginCapabilitiesPayload {
    Capabilities(AppPluginCapabilities),
    Info(AppPluginInfo),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginDetailsEvent {
    Back,
    Installed(PluginViewModel),
    OpenWebbridgeGuide,
    RequestCuPermissions,
    RevealInFolder(String),
    Authorize(McpAuthorizationTarget),
    CancelAuthorization(String),
    ResetAuthorization(McpAuthorizationTarget),
}

pub trait PluginDetailsHost {
    fn load_plugin_capabilities(
        &mut self,
        row: &PluginViewModel,
        source_view: &str,
    ) -> Result<PluginCapabilitiesPayload, String>;
    fn plugin_commands(&self) -> Vec<Value>;
    fn set_mcp_server_enabled(
        &mut self,
        plugin_id: &str,
        server_name: &str,
        enabled: bool,
    ) -> Option<bool>;
    fn plugin_list_state(&self) -> PluginListState;
    fn is_macos_desktop(&self) -> bool;
    fn authorization_states(&self) -> BTreeMap<String, McpAuthorizationViewState>;
    fn refresh_authorization(&mut self, plugin_id: &str) -> Result<(), String>;
    fn authorize_mcp(&mut self, target: &McpAuthorizationTarget);
    fn cancel_mcp(&mut self, runtime_name: &str);
    fn reset_mcp(&mut self, target: &McpAuthorizationTarget);
    fn reveal_in_folder(&mut self, path: &str);
}

#[derive(Clone, Default)]
pub struct DesktopPluginDetailsHost {
    pub state: PluginListState,
    pub marketplace_source: Option<String>,
    pub locale: Option<Locale>,
    pub commands: Vec<Value>,
    pub authorization: BTreeMap<String, McpAuthorizationViewState>,
    pub reveal_request: Option<String>,
}

impl DesktopPluginDetailsHost {
    fn begin_authorization(&mut self, target: &McpAuthorizationTarget) -> Result<Option<(String, String)>, String> {
        use crate::packages::app_client::src::composables::useMcpAuthorization::{DesktopMcpAuthorizationApi, McpAuthorizationApi};
        let result = DesktopMcpAuthorizationApi.begin_mcp_auth(&target.pluginId, &target.serverName)?;
        let state = self.authorization.entry(target.runtimeName.clone()).or_default();
        state.error = None; state.cancelled = None; state.openBlocked = None;
        if result.status == "already-authorized" {
            state.status = Some("oauth-authorized".into()); state.phase = "idle".into(); state.flowId = None; state.authorizationUrl = None;
            return Ok(None);
        }
        if result.flowId.is_empty() || !url::Url::parse(&result.authorizationUrl).is_ok_and(|url| matches!(url.scheme(), "http" | "https")) {
            if !result.flowId.is_empty() { if let Err(error) = DesktopMcpAuthorizationApi.cancel_mcp_auth(&result.flowId) {
                return Err(format!("MCP authorization response requires an HTTP(S) URL; cancel authorization: {error}"));
            } }
            return Err("MCP authorization response requires a flow id and an HTTP(S) URL".into());
        }
        state.status = Some("oauth-required".into()); state.phase = "waiting".into();
        state.flowId = Some(result.flowId.clone()); state.authorizationUrl = Some(result.authorizationUrl.clone());
        Ok(Some((result.flowId, result.authorizationUrl)))
    }

    fn authorization_error(&mut self, runtime: &str, error: String) {
        let state = self.authorization.entry(runtime.into()).or_default();
        state.error = Some(error); state.phase = "idle".into();
    }

    fn settle_authorization(&mut self, flow: &str, result: &Result<(), String>) {
        for state in self.authorization.values_mut().filter(|state| state.flowId.as_deref() == Some(flow)) {
            state.phase = "idle".into(); state.flowId = None; state.authorizationUrl = None;
            match result { Ok(()) => { state.status = Some("oauth-authorized".into()); state.cancelled = None; state.error = None; }, Err(error) => state.error = Some(error.clone()) }
        }
    }
}

impl PluginDetailsHost for DesktopPluginDetailsHost {
    fn load_plugin_capabilities(&mut self, row: &PluginViewModel, source_view: &str) -> Result<PluginCapabilitiesPayload, String> {
        use crate::packages::app_client::src::composables::usePlugins::{DesktopPluginsApi, PluginsShelfState};
        use crate::packages::app_components::src::composables::desktopHost as desktop_host;
        let shelf = PluginsShelfState { marketplace_source: self.marketplace_source.clone(), ..Default::default() };
        let value = shelf.load_plugin_capabilities(&DesktopPluginsApi, row, source_view, self.locale.unwrap_or(Locale::En).as_str()).map_err(|error| error.message)?;
        if value.get("diagnostics").is_some() { desktop_host::plugin_info(&value).map(PluginCapabilitiesPayload::Info) }
        else { desktop_host::plugin_capabilities(&value).map(PluginCapabilitiesPayload::Capabilities) }
    }
    fn plugin_commands(&self) -> Vec<Value> { self.commands.clone() }
    fn set_mcp_server_enabled(&mut self, plugin_id: &str, server_name: &str, enabled: bool) -> Option<bool> {
        match super::PluginActions::plugin_rpc("setPluginMcpServerEnabled", json!([plugin_id, server_name, enabled])) {
            Ok(_) => { self.state.row_errors.remove(plugin_id); Some(true) }
            Err(error) => { self.state.row_errors.insert(plugin_id.into(), error); Some(false) }
        }
    }
    fn plugin_list_state(&self) -> PluginListState { self.state.clone() }
    fn is_macos_desktop(&self) -> bool { cfg!(target_os = "macos") }
    fn authorization_states(&self) -> BTreeMap<String, McpAuthorizationViewState> { self.authorization.clone() }
    fn refresh_authorization(&mut self, plugin_id: &str) -> Result<(), String> {
        use crate::packages::app_client::src::composables::useMcpAuthorization::{DesktopMcpAuthorizationApi, McpAuthorization};
        let (_, statuses) = McpAuthorization::inspect_plugin_authorization(&mut DesktopMcpAuthorizationApi, plugin_id)?;
        for status in statuses {
            let state = self.authorization.entry(status.name).or_default();
            state.status = Some(status.authStatus); state.discoveryError = None;
            if state.phase.is_empty() { state.phase = "idle".into(); }
        }
        Ok(())
    }
    fn authorize_mcp(&mut self, target: &McpAuthorizationTarget) {
        use crate::packages::app_client::src::composables::useMcpAuthorization::{DesktopMcpAuthorizationApi, McpAuthorizationApi, AUTHORIZATION_TIMEOUT_MS};
        match self.begin_authorization(target) {
            Ok(Some((flow, url))) => { open_url(&url); let result = DesktopMcpAuthorizationApi.complete_mcp_auth(&flow, AUTHORIZATION_TIMEOUT_MS); self.settle_authorization(&flow, &result); }
            Ok(None) => {}
            Err(error) => self.authorization_error(&target.runtimeName, error),
        }
    }
    fn cancel_mcp(&mut self, runtime_name: &str) {
        use crate::packages::app_client::src::composables::useMcpAuthorization::{DesktopMcpAuthorizationApi, McpAuthorizationApi};
        let flow = self.authorization.get(runtime_name).and_then(|state| state.flowId.clone());
        if let Some(flow) = flow {
            if let Err(error) = DesktopMcpAuthorizationApi.cancel_mcp_auth(&flow) {
                let state = self.authorization.entry(runtime_name.into()).or_default();
                state.error = Some(error); state.phase = "waiting".into(); return;
            }
            for state in self.authorization.values_mut().filter(|state| state.flowId.as_deref() == Some(&flow)) {
                state.phase = "idle".into(); state.flowId = None; state.authorizationUrl = None; state.error = None; state.cancelled = Some(true);
            }
        }
    }
    fn reset_mcp(&mut self, target: &McpAuthorizationTarget) {
        use crate::packages::app_client::src::composables::useMcpAuthorization::{DesktopMcpAuthorizationApi, McpAuthorizationApi};
        match DesktopMcpAuthorizationApi.reset_mcp_auth(&target.pluginId, &target.serverName) {
            Ok(()) => { self.authorization.insert(target.runtimeName.clone(), McpAuthorizationViewState { status: Some("oauth-required".into()), phase: "idle".into(), cancelled: Some(true), ..Default::default() }); }
            Err(error) => self.authorization_error(&target.runtimeName, error),
        }
    }
    fn reveal_in_folder(&mut self, path: &str) { self.reveal_request = Some(path.into()); }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginDetailsState {
    pub row: PluginViewModel,
    pub source_view: String,
    pub cu_permission_waiting: bool,
    pub locale: Locale,
    pub capabilities: Option<PluginCapabilitiesPayload>,
    pub capabilities_loading: bool,
    pub capabilities_error: Option<String>,
    pub mcp_busy: HashMap<String, bool>,
    pub capabilities_generation: u64,
    pub authorization: BTreeMap<String, McpAuthorizationViewState>,
    pub authorization_refresh_error: Option<String>,
    pub plugin_list_state: PluginListState,
    pub is_macos_desktop: bool,
    pub capabilities_key: String,
    pub authorization_key: String,
    pub events: Vec<PluginDetailsEvent>,
}

impl PluginDetailsState {
    pub fn new(
        row: PluginViewModel,
        source_view: &str,
        cu_permission_waiting: bool,
        locale: Locale,
    ) -> Self {
        Self {
            row,
            source_view: source_view.to_string(),
            cu_permission_waiting,
            locale,
            capabilities: None,
            capabilities_loading: false,
            capabilities_error: None,
            mcp_busy: HashMap::new(),
            capabilities_generation: 0,
            authorization: BTreeMap::new(),
            authorization_refresh_error: None,
            plugin_list_state: PluginListState::default(),
            is_macos_desktop: false,
            capabilities_key: String::new(),
            authorization_key: String::new(),
            events: Vec::new(),
        }
    }

    fn translate(&self, key: &str, params: &[(&str, String)]) -> String {
        let mut text = t(self.locale, key).to_string();
        for (name, value) in params {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    }

    pub fn plugin_info(&self) -> Option<&AppPluginInfo> {
        match self.capabilities.as_ref()? {
            PluginCapabilitiesPayload::Info(info) => Some(info),
            PluginCapabilitiesPayload::Capabilities(_) => None,
        }
    }

    pub fn capabilities_view(&self) -> Option<AppPluginCapabilities> {
        match self.capabilities.as_ref()? {
            PluginCapabilitiesPayload::Capabilities(capabilities) => Some(capabilities.clone()),
            PluginCapabilitiesPayload::Info(info) => Some(AppPluginCapabilities {
                skills: info.skills.clone(),
                mcpServers: info.mcpServers.clone(),
            }),
        }
    }

    pub fn effective_homepage(&self) -> Option<String> {
        self.row
            .catalogEntry
            .as_ref()
            .map(|entry| entry.homepage.clone())
            .filter(|homepage| !homepage.is_empty())
            .or_else(|| {
                self.plugin_info()
                    .map(|info| info.homepage.clone())
                    .filter(|homepage| !homepage.is_empty())
            })
    }

    pub fn author_label(&self) -> Option<String> {
        let info = self.plugin_info()?;
        author_label(
            (!info.author.name.is_empty()).then_some(info.author.name.as_str()),
            (!info.author.email.is_empty()).then_some(info.author.email.as_str()),
        )
    }

    pub fn origin_label_key_value(&self) -> &'static str {
        let installed_origin = self
            .row
            .installedPlugin
            .as_ref()
            .map(|plugin| plugin.origin.as_str())
            .filter(|origin| !origin.is_empty());
        origin_label_key(
            &self.source_view,
            installed_origin,
            self.row.official,
            self.row.catalogEntry.is_some(),
        )
    }

    pub fn origin_label(&self) -> String {
        t(self.locale, self.origin_label_key_value()).to_string()
    }

    pub fn breadcrumb_parent(&self) -> String {
        if self.source_view == "installed" {
            t(self.locale, "settings.plugins.myPlugins").to_string()
        } else {
            t(self.locale, "settings.plugins.marketplaceGroup").to_string()
        }
    }

    pub fn official_badge(&self) -> bool {
        self.origin_label() == t(self.locale, "settings.plugins.official")
    }

    pub fn show_web_bridge_badge(&self) -> bool {
        is_web_bridge_extension_disconnected(&self.row, &self.plugin_list_state)
    }

    pub fn show_cu_waiting_badge(&self) -> bool {
        self.cu_permission_waiting
            && is_kimi_cu_mac_capability(&self.row, self.is_macos_desktop)
            && self
                .row
                .installedPlugin
                .as_ref()
                .map(|plugin| plugin.enabled)
                == Some(true)
            && !read_kimi_cu_permissions(&self.row).granted
    }

    pub fn show_cu_permission_badge(&self) -> bool {
        !self.show_cu_waiting_badge()
            && is_kimi_cu_permission_missing(
                &self.row,
                self.is_macos_desktop,
                &self.plugin_list_state,
            )
    }

    pub fn plugin_id(&self) -> Option<String> {
        if plugin_uses_installed_capabilities(&self.row, &self.source_view) {
            self.row.installedPlugin.as_ref().map(|plugin| plugin.id.clone())
        } else {
            None
        }
    }

    pub fn commands_for_plugin(&self, host: &dyn PluginDetailsHost) -> Vec<Value> {
        let Some(id) = self.plugin_id() else {
            return Vec::new();
        };
        host.plugin_commands()
            .into_iter()
            .filter(|command| {
                command.get("pluginId").and_then(Value::as_str) == Some(id.as_str())
            })
            .collect()
    }

    fn github_summary(github: &crate::packages::app_core::src::api::types::AppPluginGithubMetadata) -> Option<String> {
        if github.owner.is_empty() && github.repo.is_empty() {
            return None;
        }
        let kind = github
            .r#ref
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("");
        let value = github
            .r#ref
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or("");
        Some(format!("{}/{} ({}: {})", github.owner, github.repo, kind, value))
    }

    pub fn source_summary(&self) -> Option<String> {
        if let Some(info) = self.plugin_info() {
            if let Some(github) = Self::github_summary(&info.github) {
                return Some(github);
            }
            let source = if info.originalSource.is_empty() {
                info.source.clone()
            } else {
                info.originalSource.clone()
            };
            return (!source.is_empty()).then_some(source);
        }
        let installed: &PluginSummary = self.row.installedPlugin.as_ref()?;
        if let Some(github) = installed.github.as_ref() {
            if let Some(summary) = Self::github_summary(github) {
                return Some(summary);
            }
        }
        let source = match installed.originalSource.as_deref() {
            Some(original) if !original.is_empty() => original.to_string(),
            Some(original) => original.to_string(),
            None => installed.source.clone(),
        };
        (!source.is_empty()).then_some(source)
    }

    pub fn summary_counts(&self) -> Vec<String> {
        let (hooks, commands) = if let Some(info) = self.plugin_info() {
            (info.hookCount, info.commandCount)
        } else if let Some(installed) = self.row.installedPlugin.as_ref() {
            (installed.hookCount, installed.commandCount)
        } else {
            return Vec::new();
        };
        let mut parts = Vec::new();
        if hooks > 0.0 {
            parts.push(self.translate(
                "settings.plugins.hooksCount",
                &[("count", format!("{}", hooks as i64))],
            ));
        }
        if commands > 0.0 {
            parts.push(self.translate(
                "settings.plugins.commandsCount",
                &[("count", format!("{}", commands as i64))],
            ));
        }
        parts
    }

    pub fn diagnostic_variant(severity: &str) -> &'static str {
        match severity {
            "error" => "danger",
            "warn" => "warning",
            _ => "info",
        }
    }

    pub fn diagnostic_label(&self, severity: &str) -> String {
        let key = match severity {
            "error" => "settings.plugins.diagnosticError",
            "warn" => "settings.plugins.diagnosticWarn",
            _ => "settings.plugins.diagnosticInfo",
        };
        t(self.locale, key).to_string()
    }

    pub fn mcp_busy(&self, server_name: &str) -> bool {
        self.mcp_busy.get(server_name) == Some(&true)
    }

    pub fn on_toggle_mcp(
        &mut self,
        host: &mut dyn PluginDetailsHost,
        server_name: &str,
        enabled: bool,
    ) -> Option<bool> {
        let id = self.plugin_id()?;
        self.mcp_busy.insert(server_name.to_string(), true);
        let result = host.set_mcp_server_enabled(&id, server_name, enabled);
        if let Some(ok) = result {
            if ok {
                if let Some(payload) = self.capabilities.as_mut() {
                    let servers = match payload {
                        PluginCapabilitiesPayload::Capabilities(capabilities) => {
                            &mut capabilities.mcpServers
                        }
                        PluginCapabilitiesPayload::Info(info) => &mut info.mcpServers,
                    };
                    if let Some(server) = servers.iter_mut().find(|server| server.name == server_name)
                    {
                        server.enabled = enabled;
                    }
                }
            }
        }
        self.mcp_busy.remove(server_name);
        result
    }

    pub fn capabilities_key_for(
        row: &PluginViewModel,
        source_view: &str,
        locale: Locale,
    ) -> String {
        let installed = row.installedPlugin.as_ref();
        let installed_id = installed.map(|p| p.id.as_str()).unwrap_or("");
        let version = installed.and_then(|p| p.version.as_deref()).unwrap_or("");
        let installed_at = installed.and_then(|p| p.installedAt.as_deref()).unwrap_or("");
        let installed_sha = installed
            .and_then(|p| p.github.as_ref())
            .map(|github| github.installedSha.as_str())
            .unwrap_or("");
        let catalog_version = row
            .catalogEntry
            .as_ref()
            .and_then(|entry| entry.version.as_deref())
            .unwrap_or("");
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}",
            row.id,
            installed_id,
            version,
            installed_at,
            installed_sha,
            catalog_version,
            source_view,
            locale.as_str()
        )
    }

    pub fn authorization_key_for(&self) -> String {
        let installed = self.row.installedPlugin.as_ref();
        let version = installed.and_then(|p| p.version.as_deref()).unwrap_or("");
        let installed_at = installed.and_then(|p| p.installedAt.as_deref()).unwrap_or("");
        format!(
            "{}:{}:{}",
            self.plugin_id().unwrap_or_else(|| self.row.id.clone()),
            version,
            installed_at
        )
    }

    pub fn load_capabilities(&mut self, host: &mut dyn PluginDetailsHost) {
        self.capabilities_generation += 1;
        let generation = self.capabilities_generation;
        self.capabilities_loading = true;
        self.capabilities_error = None;
        self.capabilities = None;
        let result = host.load_plugin_capabilities(&self.row, &self.source_view);
        if generation != self.capabilities_generation {
            return;
        }
        match result {
            Ok(payload) => self.capabilities = Some(payload),
            Err(error) => self.capabilities_error = Some(error),
        }
        self.capabilities_loading = false;
    }

    pub fn authorization_error(&self) -> Option<String> {
        if self.authorization_refresh_error.is_some() {
            return self.authorization_refresh_error.clone();
        }
        self.plugin_id().and_then(|id| {
            self.authorization
                .get(&id)
                .and_then(|state| state.discoveryError.clone())
        })
    }

    pub fn authorization_for_server(
        &self,
        server: &AppPluginMcpServerInfo,
    ) -> Option<&McpAuthorizationViewState> {
        self.authorization.get(&server.runtimeName)
    }

    pub fn refresh_authorization_statuses(&mut self, host: &mut dyn PluginDetailsHost) {
        self.authorization_refresh_error = None;
        self.authorization = host.authorization_states();
        let Some(id) = self.plugin_id() else {
            return;
        };
        if let Err(error) = host.refresh_authorization(&id) {
            self.authorization_refresh_error = Some(error);
        }
        self.authorization = host.authorization_states();
    }

    pub fn on_mounted(&mut self, host: &mut dyn PluginDetailsHost) {
        self.plugin_list_state = host.plugin_list_state();
        self.is_macos_desktop = host.is_macos_desktop();
        self.capabilities_key =
            Self::capabilities_key_for(&self.row, &self.source_view, self.locale);
        self.load_capabilities(host);
        self.authorization_key = self.authorization_key_for();
        self.refresh_authorization_statuses(host);
    }

    pub fn on_props_changed(
        &mut self,
        host: &mut dyn PluginDetailsHost,
        row: PluginViewModel,
        source_view: &str,
        cu_permission_waiting: bool,
        locale: Locale,
    ) -> bool {
        self.row = row;
        self.source_view = source_view.to_string();
        self.cu_permission_waiting = cu_permission_waiting;
        self.locale = locale;
        self.plugin_list_state = host.plugin_list_state();
        self.is_macos_desktop = host.is_macos_desktop();
        let mut reloaded = false;
        let key = Self::capabilities_key_for(&self.row, &self.source_view, self.locale);
        if key != self.capabilities_key {
            self.capabilities_key = key;
            self.load_capabilities(host);
            reloaded = true;
        }
        let auth_key = self.authorization_key_for();
        if auth_key != self.authorization_key {
            self.authorization_key = auth_key;
            self.refresh_authorization_statuses(host);
        }
        reloaded
    }

    pub fn authorize_server(
        &mut self,
        host: &mut dyn PluginDetailsHost,
        server: &AppPluginMcpServerInfo,
    ) -> Option<McpAuthorizationTarget> {
        let plugin_id = self.plugin_id()?;
        let target = McpAuthorizationTarget {
            pluginId: plugin_id,
            serverName: server.name.clone(),
            runtimeName: server.runtimeName.clone(),
        };
        host.authorize_mcp(&target);
        self.authorization = host.authorization_states();
        self.events
            .push(PluginDetailsEvent::Authorize(target.clone()));
        Some(target)
    }

    pub fn cancel_authorization(
        &mut self,
        host: &mut dyn PluginDetailsHost,
        runtime_name: &str,
    ) {
        host.cancel_mcp(runtime_name);
        self.authorization = host.authorization_states();
        self.events
            .push(PluginDetailsEvent::CancelAuthorization(runtime_name.to_string()));
    }

    pub fn reset_server_authorization(
        &mut self,
        host: &mut dyn PluginDetailsHost,
        server: &AppPluginMcpServerInfo,
    ) -> Option<McpAuthorizationTarget> {
        let plugin_id = self.plugin_id()?;
        let target = McpAuthorizationTarget {
            pluginId: plugin_id,
            serverName: server.name.clone(),
            runtimeName: server.runtimeName.clone(),
        };
        host.reset_mcp(&target);
        self.authorization = host.authorization_states();
        self.events
            .push(PluginDetailsEvent::ResetAuthorization(target.clone()));
        Some(target)
    }

    pub fn retry_authorization(&mut self, host: &mut dyn PluginDetailsHost) {
        self.refresh_authorization_statuses(host);
    }

    pub fn retry_capabilities(&mut self, host: &mut dyn PluginDetailsHost) {
        self.load_capabilities(host);
    }

    pub fn reveal_root(&mut self, host: &mut dyn PluginDetailsHost) -> bool {
        let Some(root) = self
            .plugin_info()
            .map(|info| info.root.clone())
            .filter(|root| !root.is_empty())
        else {
            return false;
        };
        host.reveal_in_folder(&root);
        self.events.push(PluginDetailsEvent::RevealInFolder(root));
        true
    }

    pub fn go_back(&mut self) {
        self.events.push(PluginDetailsEvent::Back);
    }

    pub fn open_webbridge_guide(&mut self) {
        self.events.push(PluginDetailsEvent::OpenWebbridgeGuide);
    }

    pub fn request_cu_permissions(&mut self) {
        self.events.push(PluginDetailsEvent::RequestCuPermissions);
    }

    pub fn find_flag<'a>(&self, flags: &'a [Value], id: &str) -> Option<&'a Value> {
        flags
            .iter()
            .find(|flag| flag.get("id").and_then(Value::as_str) == Some(id))
    }
}

type NativeDetailsUpdated = std::rc::Rc<dyn Fn(&PluginListState, &[PluginDetailsEvent], &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct NativePluginDetails {
    id: ElementId, plugin_id: String, source_view: String, marketplace_source: Option<String>, revision: String,
    locale: Locale, sender: DesktopCommandSender, updated: NativeDetailsUpdated,
}
impl NativePluginDetails {
    pub fn new(id: impl Into<ElementId>, plugin_id: String, source_view: &str, marketplace_source: Option<String>, revision: String,
        locale: Locale, sender: DesktopCommandSender, updated: impl Fn(&PluginListState, &[PluginDetailsEvent], &mut Window, &mut App) + 'static) -> Self {
        Self { id: id.into(), plugin_id, source_view: source_view.into(), marketplace_source, revision, locale, sender, updated: std::rc::Rc::new(updated) }
    }
}

struct NativePluginDetailsState {
    key: String, generation: u64, loading: bool, error: Option<String>, details: Option<PluginDetailsState>,
    host: DesktopPluginDetailsHost, task: Option<Task<()>>, refresh: Option<Task<()>>, actions: HashMap<String, Task<()>>,
    flows: HashMap<String, (String, Task<()>)>, updated: NativeDetailsUpdated,
    guide_open: bool, guide_checking: bool, permission_deadline: Option<std::time::Instant>,
    guide_first_shown_at: Option<std::time::Instant>, last_webbridge_connected: Option<bool>,
    last_webbridge_focus: Option<std::time::Instant>, last_cu_focus: Option<std::time::Instant>, pending_install: bool,
    activation: Subscription, visibility: Subscription,
}

impl NativePluginDetailsState {
    fn begin_permission_watch(&mut self, entry: &str) -> bool {
        use super::usePluginCapabilityGuides as guides;
        let Some(details) = &mut self.details else { return false; };
        if self.permission_deadline.is_some() || !is_kimi_cu_mac_capability(&details.row, details.is_macos_desktop) { return false; }
        self.permission_deadline = Some(std::time::Instant::now() + Duration::from_millis(guides::CU_PERMISSION_TIMEOUT_MS as u64));
        details.cu_permission_waiting = true;
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(guides::CU_PERMISSION_CLICK_EVENT, json!({ "plugin_id": guides::KIMI_CU_PLUGIN_ID, "entry": entry }));
        true
    }

    fn finish_permission_watch(&mut self) {
        use super::usePluginCapabilityGuides as guides;
        if self.permission_deadline.take().is_none() { return; }
        let snapshot = self.details.as_ref().map(|details| read_kimi_cu_permissions(&details.row)).unwrap_or_default();
        if let Some(details) = &mut self.details { details.cu_permission_waiting = false; }
        let result = if snapshot.granted { "granted" } else if snapshot.accessibility || snapshot.screenRecording { "partial" } else { "cancelled" };
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(guides::CU_PERMISSION_RESULT_EVENT, json!({
            "plugin_id": guides::KIMI_CU_PLUGIN_ID, "accessibility_granted": snapshot.accessibility, "screen_granted": snapshot.screenRecording, "result": result,
        }));
    }

    fn open_guide(&mut self, entry: &str, cx: &mut Context<Self>) {
        use super::usePluginCapabilityGuides as guides;
        if self.guide_open || !self.details.as_ref().is_some_and(PluginDetailsState::show_web_bridge_badge) { return; }
        self.guide_first_shown_at.get_or_insert_with(std::time::Instant::now);
        self.guide_open = true;
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(guides::WEBBRIDGE_GUIDE_SHOW_EVENT, json!({ "plugin_id": guides::WEBBRIDGE_PLUGIN_ID, "entry": entry }));
        if !self.loading { self.poll_capability(cx); }
    }

    fn sync_guides(&mut self, cx: &mut Context<Self>) {
        use super::usePluginCapabilityGuides as guides;
        let connected = self.details.as_ref().and_then(|details| {
            details.row.installedPlugin.as_ref()?;
            let capability = details.row.capability.as_ref()?;
            if capability.id != guides::WEBBRIDGE_PLUGIN_ID || !capability.supported || capability.install.running { return None; }
            Some(capability.steps.iter().any(|step| step.id == guides::WEBBRIDGE_EXTENSION_STEP_ID && step.state == "ok"))
        });
        if let (Some(previous), Some(next)) = (self.last_webbridge_connected, connected) {
            if previous != next {
                let mut properties = json!({ "plugin_id": guides::WEBBRIDGE_PLUGIN_ID, "connected": next });
                if next { if let Some(shown) = self.guide_first_shown_at.take() { properties["duration_ms"] = json!(shown.elapsed().as_millis() as u64); } }
                crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(guides::WEBBRIDGE_CONNECT_RESULT_EVENT, properties);
            }
        }
        self.last_webbridge_connected = connected;
        if self.permission_deadline.is_some() && (self.details.as_ref().is_none_or(|details| read_kimi_cu_permissions(&details.row).granted)
            || self.permission_deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline)) { self.finish_permission_watch(); }
        if self.pending_install && self.details.as_ref().is_some_and(|details| details.row.installedPlugin.is_some()) {
            self.pending_install = false;
            if self.details.as_ref().is_some_and(PluginDetailsState::show_web_bridge_badge) { self.open_guide("install", cx); }
            else if self.details.as_ref().is_some_and(PluginDetailsState::show_cu_permission_badge) { self.begin_permission_watch("install"); }
        }
    }

    fn on_window_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use super::usePluginCapabilityGuides as guides;
        if !window.is_window_active() || self.loading || !self.actions.is_empty() { return; }
        let webbridge = self.details.as_ref().is_some_and(PluginDetailsState::show_web_bridge_badge)
            && self.last_webbridge_focus.is_none_or(|last| last.elapsed().as_millis() as f64 >= guides::WEBBRIDGE_FOCUS_THROTTLE_MS);
        let cu = self.permission_deadline.is_some()
            && self.last_cu_focus.is_none_or(|last| last.elapsed().as_millis() as f64 >= guides::CU_FOCUS_THROTTLE_MS);
        if webbridge { self.last_webbridge_focus = Some(std::time::Instant::now()); }
        if cu { self.last_cu_focus = Some(std::time::Instant::now()); }
        if webbridge || cu { self.poll_capability(cx); }
    }

    fn load(&mut self, plugin: String, source: String, marketplace: Option<String>, locale: Locale, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1); let generation = self.generation;
        self.loading = true; self.error = None;
        self.task = Some(cx.spawn(async move |weak, cx| {
            let result = cx.background_executor().spawn(async move {
                use crate::packages::app_client::src::composables::usePlugins::{DesktopPluginsApi, PluginsShelfState};
                let mut shelf = PluginsShelfState { marketplace_source: marketplace.clone(), ..PluginsShelfState::new() };
                shelf.refresh(&DesktopPluginsApi, true);
                if let Some(error) = &shelf.error { return Err(error.clone()); }
                let row = shelf.rows(locale.as_str(), cfg!(target_os = "macos")).into_iter()
                    .find(|row| row.id == plugin || row.installedPlugin.as_ref().is_some_and(|installed| installed.id == plugin) || row.catalogEntry.as_ref().is_some_and(|entry| entry.id == plugin))
                    .ok_or_else(|| format!("plugin is unavailable: {plugin}"))?;
                let mut host = DesktopPluginDetailsHost { state: shelf.list_state_view(), marketplace_source: marketplace, locale: Some(locale), commands: shelf.plugin_commands, ..Default::default() };
                let mut details = PluginDetailsState::new(row, &source, false, locale); details.on_mounted(&mut host);
                Ok((details, host))
            }).await;
            let _ = weak.update(cx, |state, cx| {
                if state.generation != generation { return; }
                state.loading = false; state.task = None;
                match result {
                    Ok((mut details, mut host)) => {
                        for (runtime, authorization) in &state.host.authorization {
                            if state.flows.contains_key(runtime) || authorization.error.is_some() || authorization.cancelled == Some(true) { host.authorization.insert(runtime.clone(), authorization.clone()); }
                        }
                        details.authorization = host.authorization.clone();
                        details.cu_permission_waiting = state.permission_deadline.is_some();
                        state.details = Some(details); state.host = host;
                        state.sync_guides(cx);
                    }
                    Err(error) => state.error = Some(error),
                }
                cx.notify();
            });
        }));
    }

    fn poll_capability(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.details.as_ref().and_then(|details| details.row.capability.as_ref()).map(|capability| capability.id.clone()) else { return; };
        let generation = self.generation; self.loading = true;
        self.task = Some(cx.spawn(async move |weak, cx| {
            let result = cx.background_executor().spawn(async move {
                use crate::packages::app_client::src::composables::usePlugins::{DesktopPluginsApi, PluginsApi};
                DesktopPluginsApi.get_capability(&id)
            }).await;
            let _ = weak.update(cx, |state, cx| {
                if state.generation != generation { return; }
                state.loading = false; state.task = None;
                if let Some(details) = &mut state.details {
                    match result { Ok(capability) => details.row.capability = Some(capability), Err(error) => crate::packages::app_components::src::composables::desktopHost::warn(&error.message) }
                }
                state.sync_guides(cx);
                cx.notify();
            });
        }));
    }

    fn detail_event(&mut self, event: PluginDetailsEvent, window: &mut Window, cx: &mut Context<Self>) {
        use super::usePluginCapabilityGuides as guides;
        match &event {
            PluginDetailsEvent::OpenWebbridgeGuide => self.open_guide("detail", cx),
            PluginDetailsEvent::RequestCuPermissions => {
                if !self.begin_permission_watch("detail") { return; }
                let Some(details) = &self.details else { return; };
                let Some(capability) = &details.row.capability else { return; };
                let id = capability.id.clone(); let locale = details.locale; let generation = self.generation;
                self.error = None;
                let task = cx.spawn(async move |weak, cx| {
                    let (status, failed) = cx.background_executor().spawn(async move {
                        use crate::packages::app_client::src::composables::usePlugins::{DesktopPluginsApi, PluginsShelfState};
                        PluginsShelfState::new().request_capability_permissions(&DesktopPluginsApi, &id)
                    }).await;
                    let _ = weak.update(cx, |state, cx| {
                        state.actions.remove("permissions");
                        if state.generation != generation { return; }
                        if let Some(details) = &mut state.details { if let Some(status) = status { details.row.capability = Some(status); } }
                        state.sync_guides(cx);
                        if failed && state.permission_deadline.take().is_some() {
                            if let Some(details) = &mut state.details { details.cu_permission_waiting = false; }
                            state.error = Some(format!("{}: {}", t(locale, guides::CU_PERMISSION_FAILED_TITLE_KEY), t(locale, guides::CU_PERMISSION_FAILED_MESSAGE_KEY)));
                        }
                        cx.notify();
                    });
                });
                self.actions.insert("permissions".into(), task);
            }
            _ => {}
        }
        (self.updated)(&self.host.state, &[event], window, cx); cx.notify();
    }

    fn guide_event(&mut self, event: super::WebBridgeGuideDialog::WebBridgeGuideDialogEvent, window: &mut Window, cx: &mut Context<Self>) {
        use super::WebBridgeGuideDialog::WebBridgeGuideDialogEvent as Event;
        use super::usePluginCapabilityGuides as guides;
        use super::web_bridge_extension::{webbridge_extension_link, WebBridgeBrowser};
        let connected = self.details.as_ref().and_then(|details| details.row.capability.as_ref())
            .is_some_and(|capability| capability.steps.iter().any(|step| step.id == guides::WEBBRIDGE_EXTENSION_STEP_ID && step.state == "ok"));
        match event {
            Event::SelectBrowser(browser) => {
                crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(guides::WEBBRIDGE_GUIDE_CLICK_EVENT, json!({ "plugin_id": guides::WEBBRIDGE_PLUGIN_ID, "action": if browser == WebBridgeBrowser::Chrome { "chrome" } else { "edge" }, "connected": connected }));
                open_url(webbridge_extension_link(browser).url);
            }
            Event::Later => {
                if self.guide_checking { return; }
                self.guide_open = false;
                crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(guides::WEBBRIDGE_GUIDE_CLICK_EVENT, json!({ "plugin_id": guides::WEBBRIDGE_PLUGIN_ID, "action": "later", "connected": connected }));
            }
            Event::Done => {
                if self.guide_checking { return; }
                self.guide_checking = true;
                let window = window.window_handle();
                let task = cx.spawn(async move |weak, cx| {
                    let result = cx.background_executor().spawn(async move {
                        use crate::packages::app_client::src::composables::usePlugins::{DesktopPluginsApi, PluginsApi};
                        DesktopPluginsApi.get_capability(guides::WEBBRIDGE_PLUGIN_ID)
                    }).await;
                    let _ = window.update(cx, |_, window, cx| { let _ = weak.update(cx, |state, cx| {
                        state.actions.remove("guide"); state.guide_open = false; state.guide_checking = false;
                        let connected = result.as_ref().map(|status| status.steps.iter().any(|step| step.id == guides::WEBBRIDGE_EXTENSION_STEP_ID && step.state == "ok")).unwrap_or(connected);
                        if let (Some(details), Ok(status)) = (&mut state.details, result) { details.row.capability = Some(status); }
                        state.sync_guides(cx);
                        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(guides::WEBBRIDGE_GUIDE_CLICK_EVENT, json!({ "plugin_id": guides::WEBBRIDGE_PLUGIN_ID, "action": "done", "connected": connected }));
                        (state.updated)(&state.host.state, &[], window, cx); cx.notify();
                    }); });
                });
                self.actions.insert("guide".into(), task);
            }
        }
        cx.notify();
    }

    fn capability_event(&mut self, event: super::PluginCapabilities::PluginCapabilitiesEvent, window: &mut Window, cx: &mut Context<Self>) {
        use super::PluginCapabilities::PluginCapabilitiesEvent as Event;
        use crate::packages::app_client::src::composables::useMcpAuthorization::{DesktopMcpAuthorizationApi, McpAuthorizationApi, AUTHORIZATION_TIMEOUT_MS};
        let Some(details) = &self.details else { return; };
        let plugin = details.plugin_id(); let generation = self.generation;
        let key = match &event { Event::ToggleMcp { server_name, .. } => format!("toggle:{server_name}"), Event::Authorize(target) | Event::Reset(target) => target.runtimeName.clone(),
            Event::Cancel(runtime) => format!("cancel:{runtime}"), Event::Retry => "retry-auth".into(), Event::RetryCapabilities => "retry-capabilities".into() };
        if self.actions.contains_key(&key) { return; }
        if let Event::Authorize(target) = &event { if self.flows.contains_key(&target.runtimeName) { return; } }
        if let Some(details) = &mut self.details {
            match &event {
                Event::ToggleMcp { server_name, .. } => { details.mcp_busy.insert(server_name.clone(), true); }
                Event::Authorize(target) => { details.authorization.entry(target.runtimeName.clone()).or_default().phase = "starting".into(); }
                Event::Reset(target) => { details.authorization.entry(target.runtimeName.clone()).or_default().phase = "resetting".into(); }
                Event::Cancel(runtime) => { details.authorization.entry(runtime.clone()).or_default().phase = "cancelling".into(); }
                Event::RetryCapabilities => { details.capabilities_loading = true; details.capabilities_error = None; }
                Event::Retry => {}
            }
        }
        let mut host = self.host.clone();
        let details = self.details.clone();
        let window = window.window_handle(); let action_key = key.clone();
        let task = cx.spawn(async move |weak, cx| {
            let worker_event = event.clone();
            let (host, payload, flow, error) = cx.background_executor().spawn(async move {
                let mut payload = None; let mut flow = None; let mut error = None;
                match worker_event {
                    Event::ToggleMcp { server_name, enabled } => { if let Some(plugin) = &plugin { host.set_mcp_server_enabled(plugin, &server_name, enabled); } }
                    Event::Authorize(target) => match host.begin_authorization(&target) { Ok(next) => flow = next, Err(message) => host.authorization_error(&target.runtimeName, message) },
                    Event::Cancel(runtime) => host.cancel_mcp(&runtime),
                    Event::Reset(target) => host.reset_mcp(&target),
                    Event::Retry => { if let Some(plugin) = &plugin { error = host.refresh_authorization(plugin).err(); } }
                    Event::RetryCapabilities => { if let Some(details) = &details { match host.load_plugin_capabilities(&details.row, &details.source_view) { Ok(value) => payload = Some(value), Err(message) => error = Some(message) } } }
                }
                (host, payload, flow, error)
            }).await;
            let cleanup_flow = flow.as_ref().map(|(flow, _)| flow.clone());
            let applied = window.update(cx, |_, window, cx| weak.update(cx, |state, cx| {
                state.actions.remove(&action_key);
                if state.generation != generation { return false; }
                if let Event::ToggleMcp { .. } = &event {
                    if let Some(plugin) = state.details.as_ref().and_then(PluginDetailsState::plugin_id) {
                        if let Some(error) = host.state.row_errors.get(&plugin) { state.host.state.row_errors.insert(plugin, error.clone()); }
                        else { state.host.state.row_errors.remove(&plugin); }
                    }
                }
                if let Some(details) = &mut state.details {
                    match &event {
                        Event::ToggleMcp { server_name, enabled } => {
                            details.mcp_busy.remove(server_name);
                            if !state.host.state.row_errors.contains_key(&details.plugin_id().unwrap_or_default()) {
                                if let Some(payload) = &mut details.capabilities {
                                    let servers = match payload { PluginCapabilitiesPayload::Capabilities(value) => &mut value.mcpServers, PluginCapabilitiesPayload::Info(value) => &mut value.mcpServers };
                                    if let Some(server) = servers.iter_mut().find(|server| server.name == *server_name) { server.enabled = *enabled; }
                                }
                            }
                        }
                        Event::RetryCapabilities => { details.capabilities_loading = false; details.capabilities = payload; details.capabilities_error = error; }
                        Event::Retry => {
                            details.authorization_refresh_error = error;
                            for (runtime, auth) in host.authorization {
                                if !state.flows.contains_key(&runtime) && !state.actions.contains_key(&runtime) { state.host.authorization.insert(runtime, auth); }
                            }
                        }
                        Event::Authorize(target) | Event::Reset(target) => {
                            if let Some(auth) = host.authorization.get(&target.runtimeName) {
                                if auth.cancelled == Some(true) { state.flows.remove(&target.runtimeName); }
                                state.host.authorization.insert(target.runtimeName.clone(), auth.clone());
                            }
                        }
                        Event::Cancel(runtime) => { if let Some(auth) = host.authorization.get(runtime) { state.host.authorization.insert(runtime.clone(), auth.clone()); }
                            if state.host.authorization.get(runtime).is_some_and(|auth| auth.cancelled == Some(true)) { state.flows.remove(runtime); }
                        }
                    }
                    details.authorization = state.host.authorization.clone();
                }
                if let (Event::Authorize(target), Some((flow, url))) = (&event, flow) {
                    open_url(&url);
                    let flow_id = flow.clone(); let state_flow_id = flow.clone(); let runtime = target.runtimeName.clone(); let target_runtime = runtime.clone();
                    let handle = window.window_handle();
                    let completion = cx.spawn(async move |weak, cx| {
                        let result = cx.background_executor().spawn(async move { DesktopMcpAuthorizationApi.complete_mcp_auth(&flow_id, AUTHORIZATION_TIMEOUT_MS) }).await;
                        let _ = handle.update(cx, |_, window, cx| { let _ = weak.update(cx, |state, cx| {
                            if state.flows.get(&target_runtime).map(|(id, _)| id.as_str()) != Some(flow.as_str()) { return; }
                            state.flows.remove(&target_runtime); state.host.settle_authorization(&flow, &result);
                            if let Some(details) = &mut state.details { details.authorization = state.host.authorization.clone(); }
                            (state.updated)(&state.host.state, &[], window, cx); cx.notify();
                        }); });
                    });
                    state.flows.insert(runtime, (state_flow_id, completion));
                }
                (state.updated)(&state.host.state, &[], window, cx); cx.notify(); true
            }));
            if !matches!(applied, Ok(Ok(true))) {
                if let Some(flow) = cleanup_flow {
                    cx.background_executor().spawn(async move {
                        if let Err(error) = DesktopMcpAuthorizationApi.cancel_mcp_auth(&flow) { crate::packages::app_components::src::composables::desktopHost::warn(&error); }
                    }).await;
                }
            }
        });
        self.actions.insert(key, task); cx.notify();
    }
}

impl RenderOnce for NativePluginDetails {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Link, Spinner};
        use super::PluginActions::{DesktopPluginActionsHost, NativePluginActions};
        let state = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let activation = cx.observe_window_activation(window, |state: &mut NativePluginDetailsState, window, cx| state.on_window_focus(window, cx));
            let visibility = cx.observe_window_visibility(window, |state: &mut NativePluginDetailsState, _, window, cx| state.on_window_focus(window, cx));
            cx.on_release(|state: &mut NativePluginDetailsState, cx| {
                let flows: Vec<_> = state.flows.drain().map(|(_, (flow, _))| flow).collect();
                cx.background_executor().spawn(async move {
                    use crate::packages::app_client::src::composables::useMcpAuthorization::{DesktopMcpAuthorizationApi, McpAuthorizationApi};
                    for flow in flows { if let Err(error) = DesktopMcpAuthorizationApi.cancel_mcp_auth(&flow) { crate::packages::app_components::src::composables::desktopHost::warn(&error); } }
                }).detach();
            }).detach();
            NativePluginDetailsState { key: String::new(), generation: 0, loading: false, error: None,
                details: None, host: DesktopPluginDetailsHost::default(), task: None, refresh: None, actions: HashMap::new(), flows: HashMap::new(),
                updated: self.updated.clone(), guide_open: false, guide_checking: false, permission_deadline: None,
                guide_first_shown_at: None, last_webbridge_connected: None, last_webbridge_focus: None, last_cu_focus: None, pending_install: false,
                activation, visibility }
        });
        let key = json!([self.plugin_id, self.source_view, self.marketplace_source, self.locale.as_str(), self.revision]).to_string();
        state.update(cx, |state, cx| {
            state.updated = self.updated.clone();
            if state.key != key && state.actions.is_empty() && state.flows.is_empty() {
                state.refresh = None;
                state.key = key; state.load(self.plugin_id.clone(), self.source_view.clone(), self.marketplace_source.clone(), self.locale, cx);
            }
            let watching = (state.guide_open && state.details.as_ref().is_some_and(PluginDetailsState::show_web_bridge_badge)) || state.permission_deadline.is_some()
                || state.details.as_ref().and_then(|details| details.row.capability.as_ref()).is_some_and(|capability| capability.install.running);
            if !watching { state.refresh = None; }
            else if state.refresh.is_none() {
                state.refresh = Some(cx.spawn(async move |weak, cx| { loop {
                    cx.background_executor().timer(Duration::from_millis(super::usePluginCapabilityGuides::GUIDE_POLL_INTERVAL_MS)).await;
                    if weak.update(cx, |state, cx| {
                        let watching = (state.guide_open && state.details.as_ref().is_some_and(PluginDetailsState::show_web_bridge_badge)) || state.permission_deadline.is_some()
                            || state.details.as_ref().and_then(|details| details.row.capability.as_ref()).is_some_and(|capability| capability.install.running);
                        if !watching || state.loading || !state.actions.is_empty() { return; }
                        state.poll_capability(cx);
                    }).is_err() { break; }
                } }));
            }
        });
        let native = state.read(cx); let th = theme(); let locale = self.locale;
        let mut root = div().id(self.id).flex().flex_col().gap(px(12.));
        if let Some(error) = &native.error {
            let retry = state.downgrade(); let plugin = self.plugin_id.clone(); let source = self.source_view.clone(); let market = self.marketplace_source.clone();
            root = root.child(div().id("details-error").role(Role::Alert).text_color(th.danger).child(error.clone()))
                .child(Button::NativeButton::new("retry-details", Button::Props { size: "sm".into(), ..Default::default() }, t(locale, "settings.plugins.retry").to_string())
                    .on_click(move |_, cx| { let _ = retry.update(cx, |state, cx| state.load(plugin.clone(), source.clone(), market.clone(), locale, cx)); }));
        }
        let Some(details) = &native.details else { return root.child(Spinner::Props::default().spinner_el(locale)); };
        let row = details.row.clone();
        let back = state.downgrade();
        root = root.child(div().flex().items_center().gap(px(8.))
            .child(Button::NativeButton::new("back", Button::Props { variant: "ghost".into(), size: "sm".into(), icon: "arrow-left".into(), ..Default::default() }, t(locale, "settings.plugins.back").to_string())
                .on_click(move |window, cx| { let _ = back.update(cx, |state, cx| state.detail_event(PluginDetailsEvent::Back, window, cx)); }))
            .child(div().text_color(th.muted).child(format!("{} / {}", details.breadcrumb_parent(), row.displayName))));
        let mut identity = div().flex_1().min_w_0().flex().flex_col().gap(px(6.))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(16.)).child(row.displayName.clone()))
            .child(div().text_size(px(11.)).text_color(th.muted).child(details.origin_label()));
        if !row.shortDescription.is_empty() { identity = identity.child(div().text_color(th.muted).text_size(px(12.)).child(row.shortDescription.clone())); }
        if row.installedPlugin.as_ref().is_some_and(|plugin| plugin.managed) { identity = identity.child(div().text_color(th.accent).child(t(locale, "settings.plugins.managed").to_string())); }
        if details.show_web_bridge_badge() {
            let guide = state.downgrade();
            identity = identity.child(Button::NativeButton::new("webbridge-status", Button::Props { variant: "ghost".into(), size: "xs".into(), ..Default::default() }, t(locale, "settings.plugins.webbridgeDisconnected").to_string())
                .on_click(move |window, cx| { let _ = guide.update(cx, |state, cx| state.detail_event(PluginDetailsEvent::OpenWebbridgeGuide, window, cx)); }));
        } else if details.show_cu_waiting_badge() {
            identity = identity.child(div().flex().items_center().gap(px(5.)).child(Spinner::Props { size: "sm".into(), ..Default::default() }.spinner_el(locale)).child(t(locale, "settings.plugins.cuPermissionWaiting").to_string()));
        } else if details.show_cu_permission_badge() {
            let permissions = state.downgrade();
            identity = identity.child(Button::NativeButton::new("cu-permissions", Button::Props { variant: "ghost".into(), size: "xs".into(), ..Default::default() }, t(locale, "settings.plugins.cuPermissionMissing").to_string())
                .on_click(move |window, cx| { let _ = permissions.update(cx, |state, cx| state.detail_event(PluginDetailsEvent::RequestCuPermissions, window, cx)); }));
        }
        root = root.child(div().flex().items_start().gap(px(12.)).child(super::PluginIcon::NativePluginIcon::new("plugin-icon", row.iconUrl.clone(), "lg", "◇")).child(identity));
        if let Some(description) = row.longDescription.as_ref().filter(|description| !description.is_empty()) {
            root = root.child(div().text_size(px(12.)).child(description.clone()));
        }
        let actions_state = state.downgrade(); let updated = self.updated.clone();
        root = root.child(NativePluginActions::new("actions", row.clone(), DesktopPluginActionsHost { state: native.host.state.clone(), marketplace_source: self.marketplace_source.clone(), command_sender: Some(self.sender) }, locale,
            move |list, events, window, cx| {
                let installed = events.iter().any(|event| matches!(event, super::PluginActions::PluginActionsEvent::Installed(_)));
                let _ = actions_state.update(cx, |state, cx| {
                    state.host.state = list.clone(); state.pending_install |= installed;
                    if let Some(details) = &mut state.details { details.plugin_list_state = list.clone(); }
                    state.key.clear(); cx.notify();
                });
                let events: Vec<_> = events.iter().filter_map(|event| if let super::PluginActions::PluginActionsEvent::Installed(row) = event { Some(PluginDetailsEvent::Installed(row.clone())) } else { None }).collect();
                updated(list, &events, window, cx);
            }));
        let plugin_status = super::PluginStatus::PluginStatusState::new(row.clone(), native.host.state.row_errors.clone(), locale);
        if let Some(error) = plugin_status.error() { root = root.child(super::PluginStatus::plugin_status_el(&error, true, th)); }
        let managed = row.installedPlugin.as_ref().is_some_and(|plugin| plugin.managed);
        let event_state = state.downgrade();
        root = root.child(super::PluginCapabilities::NativePluginCapabilities::new("capabilities", super::PluginCapabilities::PluginCapabilitiesProps {
            capabilities: details.capabilities_view(), loading: details.capabilities_loading, error: details.capabilities_error.clone(), plugin_id: details.plugin_id(), managed,
            mcp_busy: details.mcp_busy.clone(), authorization: details.authorization.clone().into_iter().collect(), authorization_error: details.authorization_error(),
        }, locale, move |event, window, cx| { let _ = event_state.update(cx, |state, cx| state.capability_event(event, window, cx)); }));
        if let Some(homepage) = details.effective_homepage() {
            root = root.child(Link::NativeLink::new("homepage", Link::Props { href: homepage, external: true, variant: "muted".into(), ..Default::default() }, t(locale, "settings.plugins.homepage").to_string()));
        }
        if let Some(source) = details.source_summary() { root = root.child(div().text_size(px(11.)).text_color(th.muted).child(source)); }
        if let Some(author) = details.author_label() { root = root.child(div().text_size(px(11.)).text_color(th.muted).child(author)); }
        for label in details.summary_counts() { root = root.child(div().text_size(px(11.)).text_color(th.muted).child(label)); }
        for command in details.commands_for_plugin(&native.host) {
            root = root.child(div().text_size(px(12.)).child(format!("/{}:{} {}", command["pluginId"].as_str().unwrap_or_default(), command["name"].as_str().unwrap_or_default(), command["description"].as_str().unwrap_or_default())));
        }
        if let Some(info) = details.plugin_info() {
            for hook in &info.hooks { root = root.child(div().text_size(px(11.)).child(format!("{} {} {}", hook.event, hook.matcher, hook.command))); }
            for agent in &info.agents { root = root.child(div().text_size(px(11.)).child(agent.clone())); }
            for diagnostic in &info.diagnostics { root = root.child(super::PluginStatus::plugin_status_el(&format!("{}: {}", details.diagnostic_label(&diagnostic.severity), diagnostic.message), diagnostic.severity == "error", th)); }
            for (key, value) in [("settings.plugins.licenseLabel", &info.license), ("settings.plugins.manifestPathLabel", &info.manifestPath), ("settings.plugins.shadowedManifestLabel", &info.shadowedManifestPath)] {
                if !value.is_empty() { root = root.child(div().text_size(px(11.)).text_color(th.muted).child(format!("{}: {value}", t(locale, key)))); }
            }
            if !info.root.is_empty() {
                let path = info.root.clone();
                root = root.child(div().text_size(px(11.)).text_color(th.muted).child(info.root.clone()))
                    .child(Button::NativeButton::new("open-folder", Button::Props { size: "xs".into(), variant: "ghost".into(), ..Default::default() }, t(locale, "settings.plugins.openFolder").to_string())
                        .on_click(move |_, cx| cx.reveal_path(std::path::Path::new(&path))));
            }
        }
        if native.guide_open {
            let guide = state.downgrade();
            root = root.child(super::WebBridgeGuideDialog::NativeWebBridgeGuideDialog::new("webbridge-guide", super::WebBridgeGuideDialog::Props { open: true, checking: native.guide_checking }, locale,
                move |event, window, cx| { let _ = guide.update(cx, |state, cx| state.guide_event(event, window, cx)); }));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::composables::usePlugins::{
        CapabilityStatus, MarketplaceEntry,
    };
    use crate::packages::app_core::src::api::types::{AppPluginGithubMetadata, AppPluginSkillInfo};

    struct Host {
        payload: PluginCapabilitiesPayload,
        commands: Vec<Value>,
        list_state: PluginListState,
        macos: bool,
        authorization: BTreeMap<String, McpAuthorizationViewState>,
        refresh_error: Option<String>,
        toggled: Vec<(String, String, bool)>,
        revealed: Vec<String>,
        authorized: Vec<McpAuthorizationTarget>,
        cancelled: Vec<String>,
        resets: Vec<McpAuthorizationTarget>,
    }

    impl PluginDetailsHost for Host {
        fn load_plugin_capabilities(
            &mut self,
            _row: &PluginViewModel,
            _source_view: &str,
        ) -> Result<PluginCapabilitiesPayload, String> {
            Ok(self.payload.clone())
        }
        fn plugin_commands(&self) -> Vec<Value> {
            self.commands.clone()
        }
        fn set_mcp_server_enabled(
            &mut self,
            plugin_id: &str,
            server_name: &str,
            enabled: bool,
        ) -> Option<bool> {
            self.toggled
                .push((plugin_id.to_string(), server_name.to_string(), enabled));
            Some(true)
        }
        fn plugin_list_state(&self) -> PluginListState {
            self.list_state.clone()
        }
        fn is_macos_desktop(&self) -> bool {
            self.macos
        }
        fn authorization_states(&self) -> BTreeMap<String, McpAuthorizationViewState> {
            self.authorization.clone()
        }
        fn refresh_authorization(&mut self, _plugin_id: &str) -> Result<(), String> {
            self.refresh_error.clone().map_or(Ok(()), Err)
        }
        fn authorize_mcp(&mut self, target: &McpAuthorizationTarget) {
            self.authorized.push(target.clone());
        }
        fn cancel_mcp(&mut self, runtime_name: &str) {
            self.cancelled.push(runtime_name.to_string());
        }
        fn reset_mcp(&mut self, target: &McpAuthorizationTarget) {
            self.resets.push(target.clone());
        }
        fn reveal_in_folder(&mut self, path: &str) {
            self.revealed.push(path.to_string());
        }
    }

    fn summary() -> PluginSummary {
        PluginSummary {
            id: "p1".into(),
            catalogId: Some("cat".into()),
            origin: "marketplace".into(),
            version: Some("1.0.0".into()),
            enabled: true,
            source: "github".into(),
            hookCount: 2.0,
            commandCount: 3.0,
            github: Some(AppPluginGithubMetadata {
                owner: "o".into(),
                repo: "r".into(),
                r#ref: serde_json::json!({"kind": "tag", "value": "v1"}),
                installedSha: "abc".into(),
            }),
            ..Default::default()
        }
    }

    fn row() -> PluginViewModel {
        PluginViewModel {
            id: "cat".into(),
            installId: "cat".into(),
            catalogEntry: Some(MarketplaceEntry {
                id: "cat".into(),
                version: Some("1.0.0".into()),
                homepage: "https://home".into(),
                ..Default::default()
            }),
            installedPlugin: Some(summary()),
            displayName: "Plugin".into(),
            official: false,
            ..Default::default()
        }
    }

    fn payload() -> PluginCapabilitiesPayload {
        PluginCapabilitiesPayload::Info(AppPluginInfo {
            id: "p1".into(),
            root: "/tmp/p1".into(),
            homepage: "https://info".into(),
            hookCount: 2.0,
            commandCount: 3.0,
            source: "github".into(),
            github: AppPluginGithubMetadata {
                owner: "owner".into(),
                repo: "repo".into(),
                r#ref: serde_json::json!({"kind": "branch", "value": "main"}),
                installedSha: "sha".into(),
            },
            author: crate::packages::app_core::src::api::types::AppPluginAuthor {
                name: "Alice".into(),
                email: "a@b.c".into(),
            },
            skills: vec![AppPluginSkillInfo { name: "s".into(), ..Default::default() }],
            mcpServers: vec![AppPluginMcpServerInfo {
                name: "srv".into(),
                runtimeName: "rt".into(),
                enabled: true,
                transport: "stdio".into(),
                ..Default::default()
            }],
            ..Default::default()
        })
    }

    fn host() -> Host {
        Host {
            payload: payload(),
            commands: vec![
                serde_json::json!({"pluginId": "p1", "name": "a"}),
                serde_json::json!({"pluginId": "p2", "name": "b"}),
            ],
            list_state: PluginListState::default(),
            macos: false,
            authorization: BTreeMap::new(),
            refresh_error: None,
            toggled: Vec::new(),
            revealed: Vec::new(),
            authorized: Vec::new(),
            cancelled: Vec::new(),
            resets: Vec::new(),
        }
    }

    #[core::prelude::v1::test]
    fn authorization_completion_only_settles_the_current_flow() {
        let mut host = DesktopPluginDetailsHost::default();
        host.authorization.insert("runtime".into(), McpAuthorizationViewState { phase: "waiting".into(), flowId: Some("current".into()), authorizationUrl: Some("https://auth.example/".into()), ..Default::default() });
        host.settle_authorization("old", &Err("stale failure".into()));
        assert_eq!(host.authorization["runtime"].phase, "waiting");
        assert!(host.authorization["runtime"].error.is_none());
        host.settle_authorization("current", &Ok(()));
        let settled = &host.authorization["runtime"];
        assert_eq!(settled.phase, "idle");
        assert_eq!(settled.status.as_deref(), Some("oauth-authorized"));
        assert!(settled.flowId.is_none());
        assert!(settled.authorizationUrl.is_none());
    }

    #[core::prelude::v1::test]
    fn formats_plugin_author_and_origin_label_key() {
        assert_eq!(author_label(Some("Bob"), Some("b@x.io")), Some("Bob <b@x.io>".into()));
        assert_eq!(author_label(None, None), None);
        assert_eq!(origin_label_key("marketplace", None, true, true), "settings.plugins.official");
        assert_eq!(origin_label_key("installed", Some("custom"), false, false), "settings.plugins.custom");
    }

    #[core::prelude::v1::test]
    fn loads_capabilities_info_and_derives_details() {
        let mut host = host();
        let mut state = PluginDetailsState::new(row(), "marketplace", false, Locale::En);
        state.on_mounted(&mut host);
        assert!(!state.capabilities_loading);
        assert!(state.capabilities_error.is_none());
        assert_eq!(state.capabilities_key, "cat:p1:1.0.0::abc:1.0.0:marketplace:en");
        assert_eq!(state.effective_homepage().as_deref(), Some("https://home"));
        assert_eq!(state.author_label().as_deref(), Some("Alice <a@b.c>"));
        assert_eq!(state.origin_label_key_value(), "settings.plugins.curated");
        assert_eq!(state.breadcrumb_parent(), t(Locale::En, "settings.plugins.marketplaceGroup"));
        assert!(!state.official_badge());
        assert_eq!(state.source_summary().as_deref(), Some("owner/repo (branch: main)"));
        assert_eq!(state.summary_counts().len(), 2);
        assert_eq!(PluginDetailsState::diagnostic_variant("error"), "danger");
        assert_eq!(PluginDetailsState::diagnostic_variant("warn"), "warning");
        assert_eq!(PluginDetailsState::diagnostic_variant("info"), "info");
        assert_eq!(
            state.diagnostic_label("warn"),
            t(Locale::En, "settings.plugins.diagnosticWarn")
        );
        assert_eq!(state.plugin_id().as_deref(), Some("p1"));
        let commands = state.commands_for_plugin(&host);
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0]["name"], "a");
        assert!(state.reveal_root(&mut host));
        assert_eq!(host.revealed, vec!["/tmp/p1".to_string()]);
    }

    #[core::prelude::v1::test]
    fn toggles_mcp_updates_payload_and_tracks_busy() {
        let mut host = host();
        let mut state = PluginDetailsState::new(row(), "installed", false, Locale::En);
        state.on_mounted(&mut host);
        assert_eq!(state.on_toggle_mcp(&mut host, "srv", false), Some(true));
        assert_eq!(
            host.toggled,
            vec![("p1".to_string(), "srv".to_string(), false)]
        );
        assert!(!state.mcp_busy("srv"));
        let capabilities = state.capabilities_view().unwrap();
        assert!(!capabilities.mcpServers[0].enabled);

        let mut no_id = PluginViewModel { installedPlugin: None, ..Default::default() };
        let mut state = PluginDetailsState::new(no_id, "marketplace", false, Locale::En);
        assert_eq!(state.on_toggle_mcp(&mut host, "srv", true), None);
        no_id = state.row.clone();
        let _ = no_id;
    }

    #[core::prelude::v1::test]
    fn tracks_authorization_events_and_refresh_errors() {
        let mut host = host();
        host.refresh_error = Some("offline".into());
        let mut state = PluginDetailsState::new(row(), "installed", false, Locale::En);
        state.on_mounted(&mut host);
        assert_eq!(state.authorization_refresh_error.as_deref(), Some("offline"));
        assert_eq!(state.authorization_error().as_deref(), Some("offline"));

        host.refresh_error = None;
        state.retry_authorization(&mut host);
        assert!(state.authorization_error().is_none());

        let server = match &host.payload {
            PluginCapabilitiesPayload::Info(info) => info.mcpServers[0].clone(),
            _ => unreachable!(),
        };
        let target = state.authorize_server(&mut host, &server).unwrap();
        assert_eq!(target.runtimeName, "rt");
        assert_eq!(host.authorized.len(), 1);
        assert!(matches!(state.events.last().unwrap(), PluginDetailsEvent::Authorize(_)));

        state.cancel_authorization(&mut host, "rt");
        assert_eq!(host.cancelled, vec!["rt".to_string()]);
        assert!(matches!(
            state.events.last().unwrap(),
            PluginDetailsEvent::CancelAuthorization(_)
        ));

        let reset = state.reset_server_authorization(&mut host, &server).unwrap();
        assert_eq!(reset.serverName, "srv");
        assert_eq!(host.resets.len(), 1);

        state.go_back();
        state.open_webbridge_guide();
        state.request_cu_permissions();
        assert!(matches!(state.events.last().unwrap(), PluginDetailsEvent::RequestCuPermissions));
    }

    #[core::prelude::v1::test]
    fn reloads_on_props_change_and_updates_list_state() {
        let mut host = host();
        let mut state = PluginDetailsState::new(row(), "installed", false, Locale::En);
        state.on_mounted(&mut host);
        assert!(!state.on_props_changed(&mut host, row(), "installed", false, Locale::En));

        host.payload = PluginCapabilitiesPayload::Capabilities(AppPluginCapabilities::default());
        let mut next = row();
        next.installedPlugin.as_mut().unwrap().version = Some("2.0.0".into());
        assert!(state.on_props_changed(&mut host, next, "installed", true, Locale::En));
        assert!(state.plugin_info().is_none());
        assert!(state.capabilities_view().unwrap().mcpServers.is_empty());
        assert!(state.authorization_key.starts_with("p1:2.0.0:"));
        assert!(state.cu_permission_waiting);
        let _ = state.show_cu_waiting_badge();
        let _ = state.show_cu_permission_badge();
        let _ = state.show_web_bridge_badge();
    }
}
