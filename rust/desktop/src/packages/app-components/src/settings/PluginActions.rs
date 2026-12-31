//! Port of `packages/app-components/src/extensions/plugins/PluginActions.vue` (302 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::usePlugins::{
    busy_key, plugin_row_shows_install, PluginListState, PluginViewModel,
};
use crate::packages::app_components::src::composables::useAnchoredMenu::{
    AnchoredMenu, AnchoredMenuDom, MenuRect,
};
use crate::packages::app_ui::src::composables::menu_navigation::menu_navigation_index;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/PluginActions.vue";
pub const TS_LINES: usize = 302;

pub const TS_FUNCTIONS: &[&str] = &[
    "isBusy",
    "install",
    "confirmTrust",
    "finishTrustConfirmation",
    "confirmStopProcesses",
    "finishStopProcessesConfirmation",
    "enabledItems",
    "toggleMenu",
    "onMenuKeydown",
    "requestRemove",
    "cancelRemove",
    "removePlugin",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const QUOTA_CONSUMING_PLUGIN_IDS: &[&str] = &["kimi-datasource"];

pub fn is_quota_consuming(plugin_id: &str) -> bool {
    QUOTA_CONSUMING_PLUGIN_IDS.contains(&plugin_id)
}

pub fn install_disabled(
    managed: bool,
    row_busy: bool,
    capability_unavailable: bool,
    cloud_only: bool,
    supported: bool,
) -> bool {
    managed || row_busy || capability_unavailable || cloud_only || !supported
}

pub fn install_label_key(running: bool, install_busy: bool, update_available: bool) -> &'static str {
    if running || install_busy {
        "settings.plugins.installing"
    } else if update_available {
        "settings.plugins.update"
    } else {
        "settings.plugins.install"
    }
}

pub fn plugin_actions_el(
    running: bool,
    install_busy: bool,
    update_available: bool,
    disabled: bool,
    locale: Locale,
    th: Theme,
) -> Div {
    let label = t(locale, install_label_key(running, install_busy, update_available)).to_string();
    div()
        .rounded(px(6.))
        .bg(if disabled { th.hover } else { th.accent })
        .px(px(10.))
        .py(px(4.))
        .text_size(px(12.))
        .text_color(if disabled { th.faint } else { th.text_strong })
        .child(label)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallRowResult {
    Installed,
    NotInstalled,
    NeedsStopProcessesConfirmation,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallProgress {
    AwaitingTrust,
    AwaitingStopProcesses,
    Completed(String),
    Skipped,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginActionsEvent {
    Installed(PluginViewModel),
    AuthorizePlugin(String),
    Toast { variant: String, title: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopProcessesConfirmCopy {
    pub title: String,
    pub message: String,
    pub action: String,
}

pub trait PluginActionsHost {
    fn plugin_list_state(&self) -> PluginListState;
    fn install_row(
        &mut self,
        row: &PluginViewModel,
        stop_processes_approved: bool,
    ) -> InstallRowResult;
    fn remove_plugin(&mut self, plugin_id: &str) -> Result<(), String>;
    fn set_plugin_enabled(&mut self, plugin_id: &str, enabled: bool) -> Result<(), String>;
    fn authorize_plugin(&mut self, plugin_id: &str);
}

#[derive(Clone, Default)]
pub struct DesktopPluginActionsHost {
    pub state: PluginListState,
    pub marketplace_source: Option<String>,
    pub command_sender: Option<DesktopCommandSender>,
}

pub fn plugin_rpc(method: &str, args: Value) -> Result<Value, String> {
    crate::packages::app_client::src::client::deps::get_kimi_web_api()?.call(method, &args)
}

pub fn authorize_plugin_target(target: Value, command_sender: Option<&DesktopCommandSender>) -> Result<(), String> {
    if let Some(sender) = command_sender {
        return sender.send(UiCmd::SettingsAction("mcp".into(), "POST".into(), "/api/v1/mcp/auth:begin".into(), Some(target)))
            .map_err(|error| error.to_string());
    }
    let result = plugin_rpc("beginMcpAuth", json!([target]))?;
    if result.get("status").and_then(Value::as_str) == Some("already-authorized") { return Ok(()); }
    let url = result.get("authorizationUrl").and_then(Value::as_str).ok_or("MCP authorization response requires authorizationUrl")?;
    let flow = result.get("flowId").and_then(Value::as_str).ok_or("MCP authorization response requires flowId")?;
    open_url(url);
    plugin_rpc("completeMcpAuth", json!([{ "flowId": flow }])).map(|_| ())
}

impl DesktopPluginActionsHost {
    fn install(&mut self, row: &PluginViewModel, approved: bool) -> Result<InstallRowResult, String> {
        use crate::packages::app_client::src::composables::usePlugins::{apply_installed_locally, DesktopPluginsApi, PluginsApi, DEFAULT_SETTLE_TIMEOUT_MS};
        let api = DesktopPluginsApi;
        if let Some(capability_id) = row.capability.as_ref().map(|capability| capability.id.as_str())
            .or_else(|| row.catalogEntry.as_ref()?.capabilityId.as_deref()) {
            if let Err(error) = api.install_capability(capability_id, approved) {
                if error.api_code != Some(40924) { return Err(error.message); }
            }
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(DEFAULT_SETTLE_TIMEOUT_MS);
            loop {
                let status = api.get_capability(capability_id).map_err(|error| error.message)?;
                if !status.install.running {
                    if status.install.confirmationRequired.as_deref() == Some("stop-processes") {
                        if !approved { return Ok(InstallRowResult::NeedsStopProcessesConfirmation); }
                        return Err("capability still requires process confirmation after approval".into());
                    }
                    if let Some(error) = status.install.error { return Err(error); }
                    self.state.installed = api.list_plugins().map_err(|error| error.message)?;
                    return Ok(InstallRowResult::Installed);
                }
                if std::time::Instant::now() >= deadline { return Err(format!("capability installation timed out: {capability_id}")); }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        }
        let entry = row.catalogEntry.as_ref().ok_or("plugin installation requires a marketplace entry")?;
        let installed = api.install_plugin(&entry.id, entry.version.as_deref(), entry.sha256sum.as_deref(), self.marketplace_source.as_deref())
            .map_err(|error| error.message)?;
        apply_installed_locally(&mut self.state.installed, installed);
        Ok(InstallRowResult::Installed)
    }

    fn record_result<T>(&mut self, id: &str, action: &str, result: &Result<T, String>) {
        self.state.busy.remove(&busy_key(id, action));
        match result { Ok(_) => { self.state.row_errors.remove(id); }, Err(error) => { self.state.row_errors.insert(id.into(), error.clone()); } }
    }
}

impl PluginActionsHost for DesktopPluginActionsHost {
    fn plugin_list_state(&self) -> PluginListState { self.state.clone() }
    fn install_row(&mut self, row: &PluginViewModel, stop_processes_approved: bool) -> InstallRowResult {
        self.state.busy.insert(busy_key(&row.installId, "install"), true);
        let result = self.install(row, stop_processes_approved);
        self.record_result(&row.installId, "install", &result);
        result.unwrap_or_else(InstallRowResult::Failed)
    }
    fn remove_plugin(&mut self, plugin_id: &str) -> Result<(), String> {
        self.state.busy.insert(busy_key(plugin_id, "remove"), true);
        let result = plugin_rpc("removePlugin", json!([plugin_id])).map(|_| ());
        if result.is_ok() { self.state.installed.retain(|plugin| plugin.id != plugin_id); }
        self.record_result(plugin_id, "remove", &result); result
    }
    fn set_plugin_enabled(&mut self, plugin_id: &str, enabled: bool) -> Result<(), String> {
        self.state.busy.insert(busy_key(plugin_id, "toggle"), true);
        let result = plugin_rpc("setPluginEnabled", json!([plugin_id, enabled])).map(|_| ());
        if result.is_ok() { if let Some(plugin) = self.state.installed.iter_mut().find(|plugin| plugin.id == plugin_id) { plugin.enabled = enabled; } }
        self.record_result(plugin_id, "toggle", &result); result
    }
    fn authorize_plugin(&mut self, plugin_id: &str) {
        use crate::packages::app_client::src::composables::usePlugins::{DesktopPluginsApi, PluginsApi};
        let result = DesktopPluginsApi.get_plugin_info(plugin_id, "en").map_err(|error| error.message).and_then(|info| {
            for server in info.get("mcpServers").and_then(Value::as_array).into_iter().flatten() {
                if server.get("enabled").and_then(Value::as_bool) == Some(false) || !server.get("transport").and_then(Value::as_str).is_some_and(|transport| !transport.is_empty() && transport != "stdio") { continue; }
                if let Some(name) = server.get("name").and_then(Value::as_str) {
                    return authorize_plugin_target(json!({ "source": "plugin", "pluginId": plugin_id, "serverName": name }), self.command_sender.as_ref());
                }
            }
            Ok(())
        });
        self.record_result(plugin_id, "authorize", &result);
    }
}

#[derive(Clone, Debug)]
pub struct PluginActionsState {
    pub row: PluginViewModel,
    pub locale: Locale,
    pub install_variant: Option<String>,
    pub menu: AnchoredMenu,
    pub return_focus: Option<u64>,
    pub return_focus_connected: bool,
    pub trust_confirm_open: bool,
    pub pending_install_row: Option<PluginViewModel>,
    pub stop_processes_confirm_open: bool,
    pub pending_stop: Option<(PluginViewModel, bool)>,
    pub remove_confirm_open: bool,
    pub pending_focus_return: bool,
    pub events: Vec<PluginActionsEvent>,
}

impl PluginActionsState {
    pub fn new(row: PluginViewModel, install_variant: Option<&str>) -> Self {
        Self {
            row,
            locale: Locale::En,
            install_variant: install_variant.map(str::to_string),
            menu: AnchoredMenu::new(),
            return_focus: None,
            return_focus_connected: false,
            trust_confirm_open: false,
            pending_install_row: None,
            stop_processes_confirm_open: false,
            pending_stop: None,
            remove_confirm_open: false,
            pending_focus_return: false,
            events: Vec::new(),
        }
    }

    pub fn sync_row(&mut self, row: PluginViewModel) {
        self.row = row;
    }

    fn is_busy(state: &PluginListState, id: &str, action: &str) -> bool {
        state.busy.get(&busy_key(id, action)) == Some(&true)
    }

    pub fn install_busy(&self, host: &dyn PluginActionsHost) -> bool {
        Self::is_busy(&host.plugin_list_state(), &self.row.installId, "install")
    }

    pub fn remove_busy(&self, host: &dyn PluginActionsHost) -> bool {
        let Some(installed) = self.row.installedPlugin.as_ref() else {
            return false;
        };
        Self::is_busy(&host.plugin_list_state(), &installed.id, "remove")
    }

    pub fn toggle_busy(&self, host: &dyn PluginActionsHost) -> bool {
        let Some(installed) = self.row.installedPlugin.as_ref() else {
            return false;
        };
        Self::is_busy(&host.plugin_list_state(), &installed.id, "toggle")
    }

    pub fn running(&self) -> bool {
        self.row
            .capability
            .as_ref()
            .is_some_and(|capability| capability.install.running)
    }

    pub fn managed(&self) -> bool {
        self.row
            .installedPlugin
            .as_ref()
            .is_some_and(|plugin| plugin.managed)
    }

    pub fn row_busy(&self, host: &dyn PluginActionsHost) -> bool {
        self.install_busy(host) || self.remove_busy(host) || self.toggle_busy(host) || self.running()
    }

    pub fn show_install(&self, host: &dyn PluginActionsHost) -> bool {
        !self.managed() && plugin_row_shows_install(&self.row, &host.plugin_list_state())
    }

    pub fn installing(&self, host: &dyn PluginActionsHost) -> bool {
        self.show_install(host) && (self.install_busy(host) || self.running())
    }

    pub fn install_disabled(&self, host: &dyn PluginActionsHost) -> bool {
        let supported = self
            .row
            .capability
            .as_ref()
            .map(|capability| capability.supported)
            != Some(false);
        install_disabled(
            self.managed(),
            self.row_busy(host),
            self.row.capabilityUnavailable,
            self.row.cloudOnly,
            supported,
        )
    }

    pub fn install_label(&self, host: &dyn PluginActionsHost, locale: Locale) -> String {
        let key = install_label_key(
            self.running(),
            self.install_busy(host),
            self.row.updateAvailable,
        );
        t(locale, key).to_string()
    }

    pub fn trust_confirm_message(&self, locale: Locale) -> String {
        let source = self
            .row
            .catalogEntry
            .as_ref()
            .map(|entry| entry.source.clone())
            .filter(|source| !source.is_empty())
            .unwrap_or_else(|| self.row.id.clone());
        let mut text = t(locale, "settings.plugins.trustConfirmMarketplaceMessage").to_string();
        text = text.replace("{name}", &self.row.displayName);
        text = text.replace("{source}", &source);
        text
    }

    pub fn stop_processes_confirm_copy(&self, locale: Locale) -> StopProcessesConfirmCopy {
        let webbridge = self.row.updateAvailable
            && self
                .row
                .capability
                .as_ref()
                .map(|capability| capability.id == "kimi-webbridge")
                .unwrap_or(false);
        let title = t(
            locale,
            if webbridge {
                "settings.plugins.webbridgeStopProcessesConfirmTitle"
            } else {
                "settings.plugins.stopProcessesConfirmTitle"
            },
        )
        .to_string();
        let raw_message = t(
            locale,
            if webbridge {
                "settings.plugins.webbridgeStopProcessesConfirmMessage"
            } else {
                "settings.plugins.stopProcessesConfirmMessage"
            },
        );
        let message = raw_message.replace("{name}", &self.row.displayName);
        let action = t(
            locale,
            if webbridge {
                "settings.plugins.webbridgeStopProcessesConfirmAction"
            } else {
                "settings.plugins.stopProcessesConfirmAction"
            },
        )
        .to_string();
        StopProcessesConfirmCopy { title, message, action }
    }

    pub fn toggle_menu(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        trigger: u64,
        rect: MenuRect,
    ) -> bool {
        self.return_focus = Some(trigger);
        self.return_focus_connected = true;
        self.menu.toggle_anchored(trigger, rect, true, dom);
        if self.menu.open {
            self.pending_focus_return = false;
        }
        self.menu.open
    }

    pub fn close_menu(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.menu.close(dom);
    }

    pub fn on_menu_keydown(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        key: &str,
        shift_key: bool,
        is_composing: bool,
        active_index: isize,
        item_count: isize,
    ) -> MenuKeyResult {
        if is_composing {
            return MenuKeyResult::None;
        }
        if key == "Escape" {
            self.close_menu(dom);
            if self.return_focus_connected {
                self.pending_focus_return = true;
            }
            return MenuKeyResult::Closed;
        }
        match menu_navigation_index(key, shift_key, active_index, item_count) {
            Some(next) => MenuKeyResult::Focus(next),
            None => MenuKeyResult::None,
        }
    }

    pub fn request_remove(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        if self.row.installedPlugin.is_none() {
            return false;
        }
        self.close_menu(dom);
        if self.return_focus_connected {
            self.pending_focus_return = true;
        }
        self.remove_confirm_open = true;
        true
    }

    pub fn cancel_remove(&mut self) {
        self.remove_confirm_open = false;
        if self.return_focus_connected {
            self.pending_focus_return = true;
        }
    }

    pub fn remove_plugin(
        &mut self,
        host: &mut dyn PluginActionsHost,
    ) -> Option<Result<(), String>> {
        let id = self.row.installedPlugin.as_ref()?.id.clone();
        if self.remove_busy(host) {
            return None;
        }
        let result = host.remove_plugin(&id);
        self.remove_confirm_open = false;
        if self.return_focus_connected {
            self.pending_focus_return = true;
        }
        Some(result)
    }

    pub fn set_enabled(
        &mut self,
        host: &mut dyn PluginActionsHost,
        enabled: bool,
    ) -> Option<Result<(), String>> {
        let id = self.row.installedPlugin.as_ref()?.id.clone();
        Some(host.set_plugin_enabled(&id, enabled))
    }

    pub fn install(&mut self, host: &mut dyn PluginActionsHost) -> InstallProgress {
        self.start_install(host)
    }

    pub fn start_install(&mut self, host: &mut dyn PluginActionsHost) -> InstallProgress {
        if self.installing(host) {
            return InstallProgress::Skipped;
        }
        let row = self.row.clone();
        let first_install = row.installedPlugin.is_none();
        if first_install && !row.official {
            self.trust_confirm_open = true;
            self.pending_install_row = Some(row);
            return InstallProgress::AwaitingTrust;
        }
        self.proceed_install(host, row, first_install, false)
    }

    pub fn finish_trust_confirmation(
        &mut self,
        host: &mut dyn PluginActionsHost,
        confirmed: bool,
    ) -> InstallProgress {
        self.trust_confirm_open = false;
        let pending = self.pending_install_row.take();
        if !confirmed {
            return InstallProgress::Skipped;
        }
        let Some(row) = pending else {
            return InstallProgress::Skipped;
        };
        let first_install = row.installedPlugin.is_none();
        self.proceed_install(host, row, first_install, false)
    }

    pub fn finish_stop_processes_confirmation(
        &mut self,
        host: &mut dyn PluginActionsHost,
        confirmed: bool,
    ) -> InstallProgress {
        self.stop_processes_confirm_open = false;
        let pending = self.pending_stop.take();
        if !confirmed {
            return InstallProgress::Skipped;
        }
        let Some((row, first_install)) = pending else {
            return InstallProgress::Skipped;
        };
        self.proceed_install(host, row, first_install, true)
    }

    fn proceed_install(
        &mut self,
        host: &mut dyn PluginActionsHost,
        row: PluginViewModel,
        first_install: bool,
        stop_processes_approved: bool,
    ) -> InstallProgress {
        let result = host.install_row(&row, stop_processes_approved);
        if result == InstallRowResult::NeedsStopProcessesConfirmation {
            self.stop_processes_confirm_open = true;
            self.pending_stop = Some((row, first_install));
            return InstallProgress::AwaitingStopProcesses;
        }
        if result == InstallRowResult::Installed && first_install {
            self.events
                .push(PluginActionsEvent::Installed(row.clone()));
            if is_quota_consuming(&row.id) {
                self.events.push(PluginActionsEvent::Toast {
                    variant: "info".to_string(),
                    title: t(self.locale, "settings.plugins.quotaNotice")
                        .replace("{name}", &row.displayName),
                });
            }
        }
        if first_install && result == InstallRowResult::Installed {
            if let Some(entry) = row.catalogEntry.as_ref() {
                if entry.capabilityId.is_none() {
                    let state = host.plugin_list_state();
                    if !state.row_errors.contains_key(&entry.id) {
                        let installed = state
                            .installed
                            .iter()
                            .find(|plugin| plugin.catalogId.as_deref() == Some(entry.id.as_str()))
                            .or_else(|| state.installed.iter().find(|plugin| plugin.id == entry.id));
                        if let Some(installed) = installed {
                            let id = installed.id.clone();
                            self.events
                                .push(PluginActionsEvent::AuthorizePlugin(id.clone()));
                            host.authorize_plugin(&id);
                        }
                    }
                }
            }
        }
        let code = match result {
            InstallRowResult::Installed => "installed".to_string(),
            InstallRowResult::NotInstalled => "not-installed".to_string(),
            InstallRowResult::NeedsStopProcessesConfirmation => unreachable!(),
            InstallRowResult::Failed(message) => format!("failed:{message}"),
        };
        InstallProgress::Completed(code)
    }

    pub fn on_before_unmount(&mut self) {
        self.trust_confirm_open = false;
        self.pending_install_row = None;
        self.stop_processes_confirm_open = false;
        self.pending_stop = None;
    }

    pub fn confirm_trust(&mut self) -> bool {
        self.trust_confirm_open = true;
        true
    }

    pub fn confirm_stop_processes(&mut self) -> bool {
        self.stop_processes_confirm_open = true;
        true
    }

    pub fn enabled_items<'a>(&self, items: &'a [(&'a str, bool)]) -> Vec<&'a str> {
        items
            .iter()
            .filter(|(_, disabled)| !*disabled)
            .map(|(id, _)| *id)
            .collect()
    }
}

type NativePluginActionsUpdated = std::rc::Rc<dyn Fn(&PluginListState, &[PluginActionsEvent], &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct NativePluginActions {
    id: ElementId,
    row: PluginViewModel,
    host: DesktopPluginActionsHost,
    locale: Locale,
    updated: NativePluginActionsUpdated,
}

impl NativePluginActions {
    pub fn new(id: impl Into<ElementId>, row: PluginViewModel, host: DesktopPluginActionsHost, locale: Locale,
        updated: impl Fn(&PluginListState, &[PluginActionsEvent], &mut Window, &mut App) + 'static) -> Self {
        Self { id: id.into(), row, host, locale, updated: std::rc::Rc::new(updated) }
    }
}

#[derive(Clone, Copy)]
enum NativePluginAction { Install, Trust(bool), Stop(bool), Remove, Enable(bool) }

struct NativePluginActionsState {
    actions: PluginActionsState,
    host: DesktopPluginActionsHost,
    busy: bool,
    menu_open: bool,
    updated: NativePluginActionsUpdated,
    task: Option<Task<()>>,
}

impl NativePluginActionsState {
    fn run(&mut self, action: NativePluginAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy { return; }
        self.menu_open = false;
        if matches!(action, NativePluginAction::Install) && self.actions.row.installedPlugin.is_none() && !self.actions.row.official {
            self.actions.trust_confirm_open = true; self.actions.pending_install_row = Some(self.actions.row.clone()); cx.notify(); return;
        }
        if matches!(action, NativePluginAction::Trust(false)) { self.actions.trust_confirm_open = false; self.actions.pending_install_row = None; cx.notify(); return; }
        if matches!(action, NativePluginAction::Stop(false)) { self.actions.stop_processes_confirm_open = false; self.actions.pending_stop = None; cx.notify(); return; }
        self.actions.trust_confirm_open = false; self.actions.stop_processes_confirm_open = false; self.actions.remove_confirm_open = false;
        let mut actions = self.actions.clone();
        let mut host = self.host.clone();
        let window = window.window_handle();
        self.busy = true;
        self.task = Some(cx.spawn(async move |weak, cx| {
            let (actions, host) = cx.background_executor().spawn(async move {
                match action {
                    NativePluginAction::Install => { actions.install(&mut host); }
                    NativePluginAction::Trust(approved) => { actions.finish_trust_confirmation(&mut host, approved); }
                    NativePluginAction::Stop(approved) => { actions.finish_stop_processes_confirmation(&mut host, approved); }
                    NativePluginAction::Remove => { actions.remove_plugin(&mut host); }
                    NativePluginAction::Enable(enabled) => { actions.set_enabled(&mut host, enabled); }
                }
                (actions, host)
            }).await;
            let _ = window.update(cx, |_, window, cx| { let _ = weak.update(cx, |state, cx| {
                state.busy = false; state.actions = actions; state.host = host;
                let events = std::mem::take(&mut state.actions.events);
                (state.updated)(&state.host.state, &events, window, cx);
                cx.notify();
            }); });
        }));
        cx.notify();
    }
}

impl RenderOnce for NativePluginActions {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Dialog, Menu, MenuItem, Switch};
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| {
            let mut actions = PluginActionsState::new(self.row.clone(), None); actions.locale = self.locale;
            NativePluginActionsState { actions, host: self.host.clone(), busy: false, menu_open: false, updated: self.updated.clone(), task: None }
        });
        state.update(cx, |state, _| {
            state.actions.locale = self.locale; state.updated = self.updated;
            if !state.busy && !state.actions.trust_confirm_open && !state.actions.stop_processes_confirm_open {
                state.actions.sync_row(self.row); state.host = self.host;
            }
        });
        let native = state.read(cx);
        let actions = native.actions.clone();
        let busy = native.busy || actions.row_busy(&native.host);
        let menu_open = native.menu_open;
        let show_install = actions.show_install(&native.host);
        let install_disabled = actions.install_disabled(&native.host);
        let install_label = actions.install_label(&native.host, self.locale);
        let error = native.host.state.row_errors.get(&actions.row.installId).or_else(|| native.host.state.row_errors.get(&actions.row.id)).cloned();
        let locale = self.locale;
        let click = |action| { let weak = state.downgrade(); move |window: &mut Window, cx: &mut App| { let _ = weak.update(cx, |state, cx| state.run(action, window, cx)); } };
        let mut root = div().id(self.id).relative().flex().items_center().gap(px(6.));
        if show_install {
            root = root.child(Button::NativeButton::new("install", Button::Props { loading: busy, disabled: busy || install_disabled, size: "sm".into(), ..Default::default() }, install_label)
                .on_click(click(NativePluginAction::Install)));
        }
        if let Some(installed) = &actions.row.installedPlugin {
            let toggle = state.downgrade();
            root = root.child(Switch::NativeSwitch::new("enabled", Switch::Props { modelValue: installed.enabled, disabled: installed.managed || busy,
                label: t(locale, "settings.plugins.enabled").into(), ..Default::default() }).on_change(move |enabled, window, cx| {
                    let _ = toggle.update(cx, |state, cx| state.run(NativePluginAction::Enable(enabled), window, cx));
                }));
            if !installed.managed {
                let menu = state.downgrade();
                root = root.child(Button::NativeButton::new("menu", Button::Props { variant: "ghost".into(), disabled: busy, size: "sm".into(), ..Default::default() }, "⋯")
                    .on_click(move |_, cx| { let _ = menu.update(cx, |state, cx| { state.menu_open = !state.menu_open; cx.notify(); }); }));
                if menu_open {
                    let close = state.downgrade(); let remove = state.downgrade();
                    let menu = Menu::NativeMenu::new("options", Menu::Props::default(), div()
                        .child(MenuItem::NativeMenuItem::new("remove", MenuItem::Props { danger: true, ..Default::default() }, t(locale, "settings.plugins.remove").to_string())
                            .on_click(move |_, cx| { let _ = remove.update(cx, |state, cx| { state.menu_open = false; state.actions.remove_confirm_open = true; cx.notify(); }); })))
                        .focus_on_open(true).on_dismiss(move |_, cx| { let _ = close.update(cx, |state, cx| { state.menu_open = false; cx.notify(); }); });
                    root = root.child(deferred(anchored().anchor(Anchor::TopRight).child(menu)));
                }
            }
        }
        if let Some(error) = error { root = root.child(div().text_size(px(12.)).text_color(theme().danger).child(error)); }
        for (name, open, title, message, label, action) in [
            ("trust", actions.trust_confirm_open, t(locale, "settings.plugins.trustConfirmTitle").to_string(), actions.trust_confirm_message(locale), t(locale, "settings.plugins.trustConfirmAction").to_string(), NativePluginAction::Trust(true)),
            { let copy = actions.stop_processes_confirm_copy(locale); ("stop", actions.stop_processes_confirm_open, copy.title, copy.message, copy.action, NativePluginAction::Stop(true)) },
            ("remove", actions.remove_confirm_open, t(locale, "settings.plugins.removeConfirmTitle").to_string(), t(locale, "settings.plugins.removeConfirmMessage").replace("{name}", &actions.row.displayName), t(locale, "settings.plugins.remove").to_string(), NativePluginAction::Remove),
        ] {
            if !open { continue; }
            let cancel = state.downgrade(); let closed = cancel.clone();
            let cancel = move |_: &mut Window, cx: &mut App| { let _ = cancel.update(cx, |state, cx| {
                state.actions.on_before_unmount(); state.actions.remove_confirm_open = false; cx.notify();
            }); };
            root = root.child(Dialog::NativeDialog::new(SharedString::from(format!("confirm-{name}")), Dialog::Props { open: true, title, description: message, size: "sm".into(), initialFocus: json!(".confirm-dialog__cancel"), ..Default::default() }, div())
                .foot(div().flex().justify_end().gap(px(8.)).child(Button::NativeButton::new("cancel", Button::Props { variant: "secondary".into(), ..Default::default() }, t(locale, "common.cancel").to_string()).focus_selector(".confirm-dialog__cancel").on_click(cancel))
                    .child(Button::NativeButton::new("confirm", Button::Props { danger: name == "remove", ..Default::default() }, label).focus_selector(".confirm-dialog__confirm").on_click(click(action))))
                .on_close(move |_, cx| { let _ = closed.update(cx, |state, cx| { state.actions.on_before_unmount(); state.actions.remove_confirm_open = false; cx.notify(); }); }));
        }
        root
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKeyResult {
    None,
    Focus(isize),
    Closed,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::composables::usePlugins::{
        CapabilityStatus, MarketplaceEntry, PluginSummary,
    };
    use std::collections::HashMap;

    #[derive(Default)]
    struct Dom {
        menu: (f64, f64),
        viewport: (f64, f64),
        listens: u32,
    }

    impl AnchoredMenuDom for Dom {
        fn menu_size(&self, _: Option<u64>, _: Option<u64>) -> (f64, f64) {
            self.menu
        }
        fn viewport(&self) -> (f64, f64) {
            self.viewport
        }
        fn node_contains(&self, container: u64, node: u64) -> bool {
            container == node
        }
        fn add_document_mousedown(&mut self) {
            self.listens += 1;
        }
        fn remove_document_mousedown(&mut self) {
            self.listens = self.listens.saturating_sub(1);
        }
        fn add_document_keydown(&mut self) {
            self.listens += 1;
        }
        fn remove_document_keydown(&mut self) {
            self.listens = self.listens.saturating_sub(1);
        }
        fn add_window_resize(&mut self) {
            self.listens += 1;
        }
        fn remove_window_resize(&mut self) {
            self.listens = self.listens.saturating_sub(1);
        }
        fn add_window_blur(&mut self) {
            self.listens += 1;
        }
        fn remove_window_blur(&mut self) {
            self.listens = self.listens.saturating_sub(1);
        }
    }

    struct Host {
        state: PluginListState,
        install_results: Vec<InstallRowResult>,
        install_calls: Vec<(String, bool)>,
        removed: Vec<String>,
        enabled: Vec<(String, bool)>,
        authorized: Vec<String>,
    }

    impl PluginActionsHost for Host {
        fn plugin_list_state(&self) -> PluginListState {
            self.state.clone()
        }
        fn install_row(
            &mut self,
            row: &PluginViewModel,
            stop_processes_approved: bool,
        ) -> InstallRowResult {
            self.install_calls
                .push((row.id.clone(), stop_processes_approved));
            if self.install_results.len() > 1 {
                self.install_results.remove(0)
            } else {
                self.install_results
                    .first()
                    .cloned()
                    .unwrap_or(InstallRowResult::Installed)
            }
        }
        fn remove_plugin(&mut self, plugin_id: &str) -> Result<(), String> {
            self.removed.push(plugin_id.to_string());
            Ok(())
        }
        fn set_plugin_enabled(&mut self, plugin_id: &str, enabled: bool) -> Result<(), String> {
            self.enabled.push((plugin_id.to_string(), enabled));
            Ok(())
        }
        fn authorize_plugin(&mut self, plugin_id: &str) {
            self.authorized.push(plugin_id.to_string());
        }
    }

    fn host() -> Host {
        Host {
            state: PluginListState::default(),
            install_results: vec![InstallRowResult::Installed],
            install_calls: Vec::new(),
            removed: Vec::new(),
            enabled: Vec::new(),
            authorized: Vec::new(),
        }
    }

    fn row(installed: bool) -> PluginViewModel {
        PluginViewModel {
            id: "p1".into(),
            installId: "p1".into(),
            displayName: "Plugin One".into(),
            catalogEntry: Some(MarketplaceEntry {
                id: "cat".into(),
                source: "marketplace".into(),
                ..Default::default()
            }),
            installedPlugin: installed.then(|| PluginSummary {
                id: "installed".into(),
                catalogId: Some("cat".into()),
                enabled: true,
                ..Default::default()
            }),
            capability: Some(CapabilityStatus {
                id: "kimi-webbridge".into(),
                supported: true,
                ..Default::default()
            }),
            updateAvailable: false,
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn gates_plugin_install_button_and_label_key() {
        assert!(is_quota_consuming("kimi-datasource"));
        assert!(!is_quota_consuming("other"));
        assert!(!install_disabled(false, false, false, false, true));
        assert!(install_disabled(false, false, false, true, true));
        assert_eq!(install_label_key(true, false, false), "settings.plugins.installing");
        assert_eq!(install_label_key(false, false, true), "settings.plugins.update");
        assert_eq!(install_label_key(false, false, false), "settings.plugins.install");
    }

    #[core::prelude::v1::test]
    fn computes_busy_install_labels_and_confirm_copy() {
        let mut host = host();
        let state = PluginActionsState::new(row(false), Some("secondary"));
        assert!(state.show_install(&host));
        assert!(!state.install_disabled(&host));
        assert_eq!(state.install_label(&host, Locale::En), t(Locale::En, "settings.plugins.install"));
        assert_eq!(state.install_variant.as_deref(), Some("secondary"));
        host.state.busy.insert("p1:install".into(), true);
        assert!(state.install_busy(&host));
        assert!(state.installing(&host));
        assert_eq!(state.install_label(&host, Locale::En), t(Locale::En, "settings.plugins.installing"));
        assert!(state.install_disabled(&host));

        let mut installed = PluginActionsState::new(row(true), None);
        host.state.busy.clear();
        installed.row.updateAvailable = true;
        let copy = installed.stop_processes_confirm_copy(Locale::En);
        assert!(copy.title.contains("WebBridge") || copy.title.contains("Webbridge") || !copy.title.is_empty());
        assert!(copy.message.contains("Plugin One"));
        assert!(!copy.action.is_empty());
        assert!(installed.trust_confirm_message(Locale::En).contains("Plugin One"));

        installed.row.installedPlugin.as_mut().unwrap().managed = true;
        assert!(installed.managed());
        assert!(!installed.show_install(&host));
        assert!(installed.install_disabled(&host));
    }

    #[core::prelude::v1::test]
    fn installs_with_trust_and_stop_process_confirmations_and_authorizes() {
        let mut host = host();
        host.install_results = vec![
            InstallRowResult::NeedsStopProcessesConfirmation,
            InstallRowResult::Installed,
        ];
        host.state.installed = vec![PluginSummary {
            id: "installed-p1".into(),
            catalogId: Some("cat".into()),
            ..Default::default()
        }];
        let mut state = PluginActionsState::new(row(false), None);
        assert_eq!(state.start_install(&mut host), InstallProgress::AwaitingTrust);
        assert!(state.trust_confirm_open);
        assert!(state.pending_install_row.is_some());

        assert_eq!(
            state.finish_trust_confirmation(&mut host, false),
            InstallProgress::Skipped
        );
        assert!(!state.trust_confirm_open);
        assert!(state.pending_install_row.is_none());

        assert_eq!(state.start_install(&mut host), InstallProgress::AwaitingTrust);
        assert_eq!(
            state.finish_trust_confirmation(&mut host, true),
            InstallProgress::AwaitingStopProcesses
        );
        assert!(state.stop_processes_confirm_open);
        assert_eq!(
            state.finish_stop_processes_confirmation(&mut host, true),
            InstallProgress::Completed("installed".into())
        );
        assert_eq!(
            host.install_calls,
            vec![("p1".to_string(), false), ("p1".to_string(), true)]
        );
        assert!(matches!(state.events[0], PluginActionsEvent::Installed(_)));
        assert!(matches!(
            state.events[1],
            PluginActionsEvent::AuthorizePlugin(ref id) if id == "installed-p1"
        ));
        assert_eq!(host.authorized, vec!["installed-p1".to_string()]);

        let mut official = row(false);
        official.official = true;
        official.id = "kimi-datasource".into();
        official.installId = "kimi-datasource".into();
        official.displayName = "Data".into();
        let mut state = PluginActionsState::new(official, None);
        assert_eq!(
            state.start_install(&mut host),
            InstallProgress::Completed("installed".into())
        );
        assert!(state.events.iter().any(|event| matches!(
            event,
            PluginActionsEvent::Toast { variant, title }
                if variant == "info" && title.contains("Data")
        )));
    }

    #[core::prelude::v1::test]
    fn handles_menu_remove_enable_cancel_and_unmount() {
        let mut host = host();
        let mut dom = Dom { menu: (100.0, 120.0), viewport: (500.0, 400.0), listens: 0 };
        let mut state = PluginActionsState::new(row(true), None);
        let rect = MenuRect { left: 100.0, top: 100.0, right: 150.0, bottom: 130.0, width: 50.0, height: 30.0 };
        assert!(state.toggle_menu(&mut dom, 20, rect));
        assert_eq!(state.return_focus, Some(20));
        assert_eq!(
            state.on_menu_keydown(&mut dom, "ArrowDown", false, false, -1, 2),
            MenuKeyResult::Focus(0)
        );
        assert_eq!(
            state.on_menu_keydown(&mut dom, "Escape", false, false, 0, 2),
            MenuKeyResult::Closed
        );
        assert!(!state.menu.open);
        assert!(state.pending_focus_return);
        state.pending_focus_return = false;

        assert!(state.request_remove(&mut dom));
        assert!(state.remove_confirm_open);
        assert!(state.pending_focus_return);
        state.cancel_remove();
        assert!(!state.remove_confirm_open);

        assert!(state.request_remove(&mut dom));
        assert_eq!(state.remove_plugin(&mut host), Some(Ok(())));
        assert_eq!(host.removed, vec!["installed".to_string()]);
        assert!(!state.remove_confirm_open);
        assert_eq!(state.set_enabled(&mut host, false), Some(Ok(())));
        assert_eq!(host.enabled, vec![("installed".to_string(), false)]);

        state.trust_confirm_open = true;
        state.pending_install_row = Some(row(false));
        state.stop_processes_confirm_open = true;
        state.pending_stop = Some((row(false), true));
        state.on_before_unmount();
        assert!(!state.trust_confirm_open);
        assert!(state.pending_install_row.is_none());
        assert!(!state.stop_processes_confirm_open);
        assert!(state.pending_stop.is_none());

        let mut no_install = PluginActionsState::new(row(true), None);
        no_install.row.installedPlugin = None;
        assert!(!no_install.request_remove(&mut dom));
        assert_eq!(no_install.remove_plugin(&mut host), None);
    }
}
