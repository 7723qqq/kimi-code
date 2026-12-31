//! Port of `packages/app-components/src/extensions/plugins/PluginCapabilities.vue` (442 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

use crate::packages::app_client::src::composables::useMcpAuthorization::{
    McpAuthorizationTarget, McpAuthorizationViewState,
};
use crate::packages::app_core::src::api::types::{
    AppPluginCapabilities, AppPluginMcpServerInfo, AppPluginSkillInfo,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/PluginCapabilities.vue";
pub const TS_LINES: usize = 442;

pub const TS_FUNCTIONS: &[&str] = &[
    "hasMcpServers",
    "hasSkills",
    "isVisible",
    "showMcpIcon",
    "markMcpIconFailed",
    "authState",
    "authVisible",
    "authorize",
    "formatCommandLine",
    "reset",
    "confirmReset",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginCapabilitiesProps {
    pub capabilities: Option<AppPluginCapabilities>,
    pub loading: bool,
    pub error: Option<String>,
    pub plugin_id: Option<String>,
    pub managed: bool,
    pub mcp_busy: HashMap<String, bool>,
    pub authorization: HashMap<String, McpAuthorizationViewState>,
    pub authorization_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginCapabilitiesEvent {
    Authorize(McpAuthorizationTarget),
    Cancel(String),
    Reset(McpAuthorizationTarget),
    Retry,
    RetryCapabilities,
    ToggleMcp { server_name: String, enabled: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginCapabilitiesState {
    pub props: PluginCapabilitiesProps,
    pub failed_mcp_icon_urls: HashSet<String>,
    pub reset_target: Option<AppPluginMcpServerInfo>,
    pub events: Vec<PluginCapabilitiesEvent>,
}

impl Default for PluginCapabilitiesState {
    fn default() -> Self {
        Self::new(PluginCapabilitiesProps::default())
    }
}

impl PluginCapabilitiesState {
    pub fn new(props: PluginCapabilitiesProps) -> Self {
        Self {
            props,
            failed_mcp_icon_urls: HashSet::new(),
            reset_target: None,
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, props: PluginCapabilitiesProps) {
        if props.capabilities != self.props.capabilities {
            self.failed_mcp_icon_urls.clear();
        }
        self.props = props;
    }

    pub fn servers(&self) -> &[AppPluginMcpServerInfo] {
        self.props
            .capabilities
            .as_ref()
            .map(|capabilities| capabilities.mcpServers.as_slice())
            .unwrap_or(&[])
    }

    pub fn skills(&self) -> &[AppPluginSkillInfo] {
        self.props
            .capabilities
            .as_ref()
            .map(|capabilities| capabilities.skills.as_slice())
            .unwrap_or(&[])
    }

    pub fn has_mcp_servers(&self) -> bool {
        !self.servers().is_empty()
    }

    pub fn has_skills(&self) -> bool {
        !self.skills().is_empty()
    }
}

pub fn plugin_capabilities_el(
    capabilities: Option<&AppPluginCapabilities>,
    error: Option<&str>,
    th: Theme,
) -> Div {
    let mut root = div().flex().flex_col().gap(px(8.));
    if let Some(err) = error.filter(|s| !s.is_empty()) {
        root = root.child(div().text_size(px(11.)).text_color(th.danger).child(err.to_string()));
    }
    if let Some(caps) = capabilities {
        for srv in &caps.mcpServers {
            root = root.child(
                div()
                    .rounded(px(6.))
                    .bg(th.sunken)
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(srv.name.clone()),
            );
        }
        for skill in &caps.skills {
            root = root.child(
                div()
                    .rounded(px(6.))
                    .bg(th.sunken)
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(skill.name.clone()),
            );
        }
    }
    root
}

impl PluginCapabilitiesState {

    pub fn is_visible(
        loading: bool,
        has_error: bool,
        has_auth_error: bool,
        mcp_count: usize,
        skill_count: usize,
    ) -> bool {
        loading || has_error || has_auth_error || mcp_count > 0 || skill_count > 0
    }

    pub fn visible(&self) -> bool {
        Self::is_visible(
            self.props.loading,
            self.props.error.is_some(),
            self.props.authorization_error.is_some(),
            self.servers().len(),
            self.skills().len(),
        )
    }

    pub fn show_mcp_icon(&self, server: &AppPluginMcpServerInfo) -> bool {
        !server.iconUrl.is_empty() && !self.failed_mcp_icon_urls.contains(&server.iconUrl)
    }

    pub fn mark_mcp_icon_failed(&mut self, server: &AppPluginMcpServerInfo) {
        if server.iconUrl.is_empty() {
            return;
        }
        self.failed_mcp_icon_urls.insert(server.iconUrl.clone());
    }

    pub fn auth_state(&self, server: &AppPluginMcpServerInfo) -> Option<&McpAuthorizationViewState> {
        self.props.plugin_id.as_ref()?;
        self.props.authorization.get(&server.runtimeName)
    }

    pub fn auth_visible(&self, server: &AppPluginMcpServerInfo) -> bool {
        if self.props.plugin_id.is_none() {
            return false;
        }
        let Some(state) = self.auth_state(server) else {
            return false;
        };
        matches!(
            state.status.as_deref(),
            Some("oauth-required") | Some("oauth-expired") | Some("oauth-authorized")
        ) || state.phase != "idle"
            || state.error.is_some()
            || state.cancelled == Some(true)
    }

    pub fn authorize(&mut self, server: &AppPluginMcpServerInfo) -> Option<McpAuthorizationTarget> {
        let plugin_id = self.props.plugin_id.clone()?;
        let target = McpAuthorizationTarget {
            pluginId: plugin_id,
            serverName: server.name.clone(),
            runtimeName: server.runtimeName.clone(),
        };
        self.events
            .push(PluginCapabilitiesEvent::Authorize(target.clone()));
        Some(target)
    }

    pub fn cancel_auth(&mut self, runtime_name: &str) {
        self.events
            .push(PluginCapabilitiesEvent::Cancel(runtime_name.to_string()));
    }

    pub fn format_command_line(server: &AppPluginMcpServerInfo) -> Option<String> {
        format_command_line(
            &server.transport,
            (!server.command.is_empty()).then_some(server.command.as_str()),
            &server.args,
        )
    }

    pub fn reset(&mut self, server: &AppPluginMcpServerInfo) {
        self.reset_target = Some(server.clone());
    }

    pub fn confirm_reset(&mut self) -> Option<McpAuthorizationTarget> {
        let server = self.reset_target.clone()?;
        let plugin_id = self.props.plugin_id.clone()?;
        self.reset_target = None;
        let target = McpAuthorizationTarget {
            pluginId: plugin_id,
            serverName: server.name.clone(),
            runtimeName: server.runtimeName.clone(),
        };
        self.events
            .push(PluginCapabilitiesEvent::Reset(target.clone()));
        Some(target)
    }

    pub fn cancel_reset(&mut self) {
        self.reset_target = None;
    }

    pub fn retry(&mut self) {
        self.events.push(PluginCapabilitiesEvent::Retry);
    }

    pub fn retry_capabilities(&mut self) {
        self.events.push(PluginCapabilitiesEvent::RetryCapabilities);
    }

    pub fn toggle_mcp(&mut self, server: &AppPluginMcpServerInfo, enabled: bool) {
        self.events.push(PluginCapabilitiesEvent::ToggleMcp {
            server_name: server.name.clone(),
            enabled,
        });
    }

    pub fn server_busy(&self, server: &AppPluginMcpServerInfo) -> bool {
        self.props.mcp_busy.get(&server.name) == Some(&true)
    }
}

pub fn format_command_line(transport: &str, command: Option<&str>, args: &[String]) -> Option<String> {
    if transport != "stdio" {
        return None;
    }
    let cmd = command?;
    let mut parts = vec![cmd.to_string()];
    parts.extend(args.iter().cloned());
    Some(parts.join(" "))
}

type NativeCapabilitiesCallback = std::rc::Rc<dyn Fn(PluginCapabilitiesEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct NativePluginCapabilities {
    id: ElementId,
    props: PluginCapabilitiesProps,
    locale: crate::packages::app_i18n::src::i18n::Locale,
    event: NativeCapabilitiesCallback,
}
impl NativePluginCapabilities {
    pub fn new(id: impl Into<ElementId>, props: PluginCapabilitiesProps, locale: crate::packages::app_i18n::src::i18n::Locale,
        event: impl Fn(PluginCapabilitiesEvent, &mut Window, &mut App) + 'static) -> Self { Self { id: id.into(), props, locale, event: std::rc::Rc::new(event) } }
}
impl RenderOnce for NativePluginCapabilities {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Dialog, Link, Spinner, Switch, Tooltip};
        use crate::packages::app_i18n::src::i18n::t;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| PluginCapabilitiesState::new(self.props.clone()));
        state.update(cx, |state, _| state.sync_props(self.props));
        let native = state.read(cx);
        let locale = self.locale; let th = theme();
        let mut root = div().id(self.id).flex().flex_col().gap(px(10.));
        if !native.visible() { return root; }
        root = root.child(div().font_weight(FontWeight::MEDIUM).child(t(locale, "settings.plugins.capabilities").to_string()));
        if let Some(error) = &native.props.authorization_error {
            let event = self.event.clone();
            root = root.child(div().flex().flex_col().gap(px(6.)).child(div().id("authorization-error").role(Role::Alert).text_color(th.danger).child(error.clone()))
                .child(Button::NativeButton::new("retry-auth", Button::Props { size: "xs".into(), variant: "secondary".into(), ..Default::default() }, t(locale, "settings.plugins.retryAuthorizationStatus").to_string())
                    .on_click(move |window, cx| event(PluginCapabilitiesEvent::Retry, window, cx))));
        }
        if native.props.loading { return root.child(Spinner::Props::default().spinner_el(locale)); }
        if let Some(error) = &native.props.error {
            let event = self.event.clone();
            return root.child(div().id("authorization-error").role(Role::Alert).text_color(th.danger).child(error.clone()))
                .child(Button::NativeButton::new("retry-capabilities", Button::Props { size: "xs".into(), variant: "secondary".into(), ..Default::default() }, t(locale, "settings.plugins.retry").to_string())
                    .on_click(move |window, cx| event(PluginCapabilitiesEvent::RetryCapabilities, window, cx)));
        }
        if native.has_mcp_servers() { root = root.child(div().text_color(th.muted).child(t(locale, "settings.plugins.applications").to_string())); }
        for server in native.servers() {
            let name = if server.displayName.is_empty() { &server.name } else { &server.displayName };
            let mut body = div().flex_1().min_w_0().flex().flex_col().gap(px(5.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(name.clone()));
            if !server.description.is_empty() { body = body.child(div().text_color(th.muted).child(server.description.clone())); }
            for (key, value, variable) in [
                ("settings.plugins.mcpTransportStdio", PluginCapabilitiesState::format_command_line(server).unwrap_or_default(), "command"),
                ("settings.plugins.mcpTransportUrl", server.url.clone(), "url"), ("settings.plugins.mcpCwd", server.cwd.clone(), "cwd"),
                ("settings.plugins.mcpEnvKeys", server.envKeys.join(", "), "keys"), ("settings.plugins.mcpHeaderKeys", server.headerKeys.join(", "), "keys"),
            ] { if !value.is_empty() { body = body.child(div().text_size(px(11.)).text_color(th.muted).child(t(locale, key).replace(&format!("{{{variable}}}"), &value))); } }
            let mut controls = div().flex().items_center().gap(px(6.));
            if native.auth_visible(server) {
                let auth = native.auth_state(server).cloned().unwrap_or_default();
                let target = McpAuthorizationTarget { pluginId: native.props.plugin_id.clone().unwrap_or_default(), serverName: server.name.clone(), runtimeName: server.runtimeName.clone() };
                if auth.status.as_deref() == Some("oauth-authorized") && auth.phase == "idle" {
                    controls = controls.child(div().text_color(th.accent).child(t(locale, "settings.plugins.authorized").to_string()));
                    let reset = state.downgrade(); let server = server.clone();
                    controls = controls.child(Button::NativeButton::new("reset", Button::Props { size: "xs".into(), variant: "secondary".into(), ..Default::default() }, t(locale, "settings.plugins.cancelAuthorization").to_string())
                        .on_click(move |_, cx| { let _ = reset.update(cx, |state, cx| { state.reset(&server); cx.notify(); }); }));
                } else if auth.phase == "waiting" {
                    let event = self.event.clone(); let runtime = server.runtimeName.clone();
                    controls = controls.child(Spinner::Props { size: "sm".into(), ..Default::default() }.spinner_el(locale))
                        .child(div().child(t(locale, "settings.plugins.authorizing").to_string()))
                        .child(Button::NativeButton::new("cancel", Button::Props { size: "xs".into(), variant: "secondary".into(), ..Default::default() }, t(locale, "settings.plugins.cancelAuthorization").to_string())
                            .on_click(move |window, cx| event(PluginCapabilitiesEvent::Cancel(runtime.clone()), window, cx)));
                } else if auth.phase.is_empty() || auth.phase == "idle" {
                    let event = self.event.clone();
                    controls = controls.child(Button::NativeButton::new("authorize", Button::Props { size: "xs".into(), variant: "secondary".into(), ..Default::default() },
                        t(locale, if auth.error.is_some() { "settings.plugins.retryAuthorization" } else { "settings.plugins.authorize" }).to_string())
                        .on_click(move |window, cx| event(PluginCapabilitiesEvent::Authorize(target.clone()), window, cx)));
                } else { controls = controls.child(Spinner::Props { size: "sm".into(), ..Default::default() }.spinner_el(locale)); }
                if auth.openBlocked == Some(true) {
                    if let Some(url) = auth.authorizationUrl {
                        body = body.child(Link::NativeLink::new("authorization-url", Link::Props { href: url, external: true, ..Default::default() }, t(locale, "settings.plugins.openAuthorizationLink").to_string()));
                    }
                }
                if let Some(error) = auth.error {
                    body = body.child(Tooltip::Props { text: Value::String(error), ..Default::default() }.tooltip_el(div().id("authorization-error").role(Role::Alert).text_color(th.danger).child(t(locale, "settings.plugins.authorizationFailed").to_string())));
                }
            }
            if native.props.plugin_id.is_some() {
                let event = self.event.clone(); let server_name = server.name.clone();
                controls = controls.child(Switch::NativeSwitch::new("mcp-toggle", Switch::Props { modelValue: server.enabled, disabled: native.props.managed || native.props.mcp_busy.get(&server.name) == Some(&true),
                    label: t(locale, "settings.plugins.mcpToggleLabel").replace("{name}", name), ..Default::default() })
                    .on_change(move |enabled, window, cx| event(PluginCapabilitiesEvent::ToggleMcp { server_name: server_name.clone(), enabled }, window, cx)));
            }
            root = root.child(div().id(SharedString::from(format!("mcp:{}", server.runtimeName))).flex().gap(px(10.))
                .child(super::PluginIcon::NativePluginIcon::new("icon", (!server.iconUrl.is_empty()).then(|| server.iconUrl.clone()), "md", "MCP"))
                .child(body.child(controls)));
        }
        if native.has_skills() { root = root.child(div().text_color(th.muted).child(t(locale, "settings.plugins.skills").to_string())); }
        for skill in native.skills() {
            root = root.child(div().id(SharedString::from(format!("skill:{}", skill.name))).flex().gap(px(10.))
                .child(super::PluginIcon::NativePluginIcon::new("icon", None, "md", "◇"))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).child(if skill.displayName.is_empty() { skill.name.clone() } else { skill.displayName.clone() })
                    .child(div().text_color(th.muted).child(if skill.description.is_empty() { t(locale, "settings.plugins.skillGuide").to_string() } else { skill.description.clone() }))));
        }
        if let Some(server) = &native.reset_target {
            let name = if server.displayName.is_empty() { &server.name } else { &server.displayName };
            let cancel = state.downgrade(); let close = cancel.clone(); let confirm = cancel.clone(); let event = self.event;
            root = root.child(Dialog::NativeDialog::new("reset-auth-confirm", Dialog::Props { open: true, size: "sm".into(), title: t(locale, "settings.plugins.cancelAuthorization").to_string(),
                description: t(locale, "settings.plugins.resetAuthorizationConfirmMessage").replace("{name}", name), initialFocus: serde_json::json!(".confirm-dialog__cancel"), ..Default::default() }, div())
                .foot(div().flex().justify_end().gap(px(8.))
                    .child(Button::NativeButton::new("cancel", Button::Props { variant: "secondary".into(), ..Default::default() }, t(locale, "common.cancel").to_string()).focus_selector(".confirm-dialog__cancel")
                        .on_click(move |_, cx| { let _ = cancel.update(cx, |state, cx| { state.cancel_reset(); cx.notify(); }); }))
                    .child(Button::NativeButton::new("confirm", Button::Props { danger: true, ..Default::default() }, t(locale, "settings.plugins.cancelAuthorization").to_string())
                        .on_click(move |window, cx| { let target = confirm.update(cx, |state, cx| { let target = state.confirm_reset(); cx.notify(); target }).ok().flatten();
                            if let Some(target) = target { event(PluginCapabilitiesEvent::Reset(target), window, cx); }
                        })))
                .on_close(move |_, cx| { let _ = close.update(cx, |state, cx| { state.cancel_reset(); cx.notify(); }); }));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> AppPluginMcpServerInfo {
        AppPluginMcpServerInfo {
            name: "mcp".into(),
            displayName: "MCP".into(),
            description: "desc".into(),
            iconUrl: "https://icon".into(),
            runtimeName: "rt".into(),
            enabled: true,
            transport: "stdio".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "tool".into()],
            ..Default::default()
        }
    }

    fn props() -> PluginCapabilitiesProps {
        PluginCapabilitiesProps {
            capabilities: Some(AppPluginCapabilities {
                skills: vec![AppPluginSkillInfo { name: "s".into(), ..Default::default() }],
                mcpServers: vec![server()],
            }),
            plugin_id: Some("p1".into()),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn determines_capabilities_visibility_and_stdio_command_line() {
        assert!(!PluginCapabilitiesState::is_visible(false, false, false, 0, 0));
        assert!(PluginCapabilitiesState::is_visible(false, false, false, 1, 0));
        assert_eq!(
            format_command_line("stdio", Some("npx"), &["-y".into(), "mcp".into()]),
            Some("npx -y mcp".into())
        );
        assert_eq!(format_command_line("http", Some("npx"), &[]), None);
        let state = PluginCapabilitiesState::new(props());
        assert!(state.visible());
        assert!(state.has_mcp_servers());
        assert!(state.has_skills());
        assert_eq!(
            PluginCapabilitiesState::format_command_line(&server()),
            Some("npx -y tool".into())
        );
        let mut no_caps = PluginCapabilitiesState::new(PluginCapabilitiesProps::default());
        assert!(!no_caps.visible());
        no_caps.sync_props(PluginCapabilitiesProps { loading: true, ..Default::default() });
        assert!(no_caps.visible());
    }

    #[core::prelude::v1::test]
    fn tracks_failed_icons_and_resets_on_capability_change() {
        let mut state = PluginCapabilitiesState::new(props());
        let srv = server();
        assert!(state.show_mcp_icon(&srv));
        state.mark_mcp_icon_failed(&srv);
        assert!(!state.show_mcp_icon(&srv));
        let mut without_icon = srv.clone();
        without_icon.iconUrl = String::new();
        state.mark_mcp_icon_failed(&without_icon);
        assert!(!state.failed_mcp_icon_urls.contains(""));
        let mut next = props();
        next.capabilities.as_mut().unwrap().skills.clear();
        state.sync_props(next);
        assert!(state.show_mcp_icon(&srv));
    }

    #[core::prelude::v1::test]
    fn computes_authorization_visibility_and_emits_events() {
        let mut p = props();
        p.authorization.insert(
            "rt".into(),
            McpAuthorizationViewState {
                phase: "waiting".into(),
                ..Default::default()
            },
        );
        let mut state = PluginCapabilitiesState::new(p);
        let srv = server();
        assert!(state.auth_visible(&srv));
        let target = state.authorize(&srv).unwrap();
        assert_eq!(target.pluginId, "p1");
        assert_eq!(target.serverName, "mcp");
        assert_eq!(target.runtimeName, "rt");
        assert!(matches!(state.events[0], PluginCapabilitiesEvent::Authorize(_)));

        state.reset(&srv);
        assert!(state.reset_target.is_some());
        let reset = state.confirm_reset().unwrap();
        assert_eq!(reset.runtimeName, "rt");
        assert!(state.reset_target.is_none());
        assert!(matches!(state.events[1], PluginCapabilitiesEvent::Reset(_)));

        state.cancel_auth("rt");
        state.retry();
        state.retry_capabilities();
        state.toggle_mcp(&srv, false);
        assert!(matches!(state.events[2], PluginCapabilitiesEvent::Cancel(_)));
        assert!(matches!(state.events[3], PluginCapabilitiesEvent::Retry));
        assert!(matches!(state.events[4], PluginCapabilitiesEvent::RetryCapabilities));
        assert!(matches!(state.events[5], PluginCapabilitiesEvent::ToggleMcp { .. }));

        let mut no_plugin = PluginCapabilitiesState::new(PluginCapabilitiesProps::default());
        assert!(no_plugin.authorize(&srv).is_none());
        no_plugin.reset(&srv);
        assert!(no_plugin.confirm_reset().is_none());
        assert!(!no_plugin.auth_visible(&srv));
    }
}
