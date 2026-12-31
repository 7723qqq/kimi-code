//! Port of `apps/desktop/src/renderer/components/remote-control/RemoteControlPanel.vue` (394 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/remote-control/RemoteControlPanel.vue";
pub const TS_LINES: usize = 394;

pub const TS_FUNCTIONS: &[&str] = &[
    "panelViewState",
    "switchAction",
    "deviceActionKind",
    "deviceActionTarget",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub controller: Value,
    pub signedIn: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteControlViewState {
    pub enabled: bool,
    pub opening: bool,
    pub closing: bool,
    pub initial_loading: bool,
    pub initial_error: bool,
    pub switch_disabled: bool,
    pub restore_disabled: bool,
}

pub fn panel_view_state(
    has_status: bool,
    status_enabled: bool,
    status_state: Option<&str>,
    status_loading: bool,
    has_status_error: bool,
    enabling: bool,
    disabling: bool,
    restore_loading: bool,
    restore_saving: bool,
) -> RemoteControlViewState {
    let enabled = has_status && status_enabled;
    let opening = enabling || status_state == Some("starting");
    let closing = disabling || status_state == Some("stopping");
    let initial_loading = status_loading && !has_status;
    let initial_error = !has_status && has_status_error;
    let switch_disabled = initial_loading || opening || closing;
    let restore_disabled = switch_disabled || restore_loading || restore_saving;
    RemoteControlViewState {
        enabled,
        opening,
        closing,
        initial_loading,
        initial_error,
        switch_disabled,
        restore_disabled,
    }
}

pub fn switch_action(next_value: bool, signed_in: bool) -> &'static str {
    if next_value {
        if signed_in { "enable" } else { "login_required" }
    } else {
        "disable"
    }
}

pub fn device_action_kind(device_status: &str) -> &'static str {
    if device_status == "offline" { "delete" } else { "deactivate" }
}

pub fn device_action_target(device_id: &str, current_device_id: Option<&str>) -> &'static str {
    if current_device_id == Some(device_id) {
        "current_device"
    } else {
        "other_device"
    }
}


use crate::apps::desktop::src::renderer::composables::useRemoteControl::RemoteControlConflictHolder;
use crate::packages::app_core::src::api::types::RemoteControlStatus;
use crate::packages::app_core::src::lib::rcDevicesApi::RcDevice;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteControlPanelEvent {
    Open,
    Login,
    RefreshDevices,
    ToggleEnable(bool),
    ToggleRestore(bool),
    ConfirmDevice(String),
    RenameDevice { device_id: String, alias: String },
    Track { name: String, payload: Value },
}

#[derive(Clone, Debug)]
pub struct RemoteControlPanelState {
    pub signed_in: bool,
    pub status: Option<RemoteControlStatus>,
    pub status_error: Option<String>,
    pub status_loading: bool,
    pub enabling: bool,
    pub disabling: bool,
    pub conflict: Option<RemoteControlConflictHolder>,
    pub toggle_error: Option<String>,
    pub devices: Option<Vec<RcDevice>>,
    pub devices_loading: bool,
    pub devices_refreshing: bool,
    pub devices_error: Option<String>,
    pub restore_enabled: bool,
    pub restore_state_loading: bool,
    pub restore_state_saving: bool,
    pub restore_state_error: Option<String>,
    pub events: Vec<RemoteControlPanelEvent>,
}

impl Default for RemoteControlPanelState {
    fn default() -> Self {
        Self {
            signed_in: false,
            status: None,
            status_error: None,
            status_loading: false,
            enabling: false,
            disabling: false,
            conflict: None,
            toggle_error: None,
            devices: None,
            devices_loading: false,
            devices_refreshing: false,
            devices_error: None,
            restore_enabled: false,
            restore_state_loading: false,
            restore_state_saving: false,
            restore_state_error: None,
            events: Vec::new(),
        }
    }
}

impl RemoteControlPanelState {
    pub fn view_state(&self) -> RemoteControlViewState {
        panel_view_state(
            self.status.is_some(),
            self.status.as_ref().map(|s| s.enabled).unwrap_or(false),
            self.status.as_ref().map(|s| s.state.as_str()),
            self.status_loading,
            self.status_error.is_some(),
            self.enabling,
            self.disabling,
            self.restore_state_loading,
            self.restore_state_saving,
        )
    }

    pub fn enabled(&self) -> bool {
        self.status.as_ref().map(|s| s.enabled).unwrap_or(false)
    }

    pub fn opening(&self) -> bool {
        self.enabling || self.status.as_ref().map(|s| s.state.as_str()) == Some("starting")
    }

    pub fn closing(&self) -> bool {
        self.disabling || self.status.as_ref().map(|s| s.state.as_str()) == Some("stopping")
    }

    pub fn refresh_error(&self) -> Option<&str> {
        if self.status.is_some() {
            self.status_error.as_deref()
        } else {
            None
        }
    }

    pub fn toggle_error(&self) -> Option<String> {
        if let Some(error) = &self.toggle_error {
            return Some(error.clone());
        }
        if self.conflict.is_none() {
            return self.status.as_ref().and_then(|status| {
                (!status.error.is_empty()).then(|| status.error.clone())
            });
        }
        None
    }

    pub fn on_mounted(&mut self) {
        self.events.push(RemoteControlPanelEvent::Open);
    }

    pub fn on_signed_in_change(&mut self, signed_in: bool) {
        if signed_in && !self.signed_in {
            self.events.push(RemoteControlPanelEvent::RefreshDevices);
        }
        self.signed_in = signed_in;
    }

    pub fn on_toggle(&mut self, next_value: bool) -> &'static str {
        let action = switch_action(next_value, self.signed_in);
        if action == "login_required" {
            self.events.push(RemoteControlPanelEvent::Login);
        } else if action == "enable" {
            self.events
                .push(RemoteControlPanelEvent::ToggleEnable(true));
        } else {
            self.events
                .push(RemoteControlPanelEvent::ToggleEnable(false));
        }
        action
    }

    pub fn on_restore_toggle(&mut self, next_value: bool) {
        self.events
            .push(RemoteControlPanelEvent::ToggleRestore(next_value));
    }

    pub fn refresh_devices(&mut self) {
        self.events.push(RemoteControlPanelEvent::RefreshDevices);
    }

    pub fn confirm_device(&mut self, device: &RcDevice) {
        let kind = device_action_kind(&device.status);
        let target = device_action_target(
            &device.device_id,
            self.status.as_ref().map(|s| s.device_id.as_str()),
        );
        self.events.push(RemoteControlPanelEvent::Track {
            name: "remote_control_action".into(),
            payload: json!({
                "action": kind,
                "target": target,
            }),
        });
        let _ = kind;
        self.events
            .push(RemoteControlPanelEvent::ConfirmDevice(device.device_id.clone()));
    }

    pub fn rename_device(&mut self, device_id: &str, alias: &str) {
        self.events.push(RemoteControlPanelEvent::RenameDevice {
            device_id: device_id.to_string(),
            alias: alias.to_string(),
        });
    }
}

pub fn close_conflict_dialog(
    state: &mut RemoteControlPanelState,
    takeover_settled: &mut bool,
    taking_over: bool,
) {
    if !*takeover_settled && !taking_over {
        state.events.push(RemoteControlPanelEvent::Track {
            name: "remote_control_action".to_string(),
            payload: json!({ "action": "takeover", "outcome": "cancelled" }),
        });
    }
    *takeover_settled = false;
    state.conflict = None;
}

pub fn on_takeover(state: &mut RemoteControlPanelState, ok: bool, has_conflict: bool) {
    let outcome = if ok && !has_conflict { "ok" } else { "error" };
    state.events.push(RemoteControlPanelEvent::Track {
        name: "remote_control_action".to_string(),
        payload: json!({ "action": "takeover", "outcome": outcome }),
    });
    if outcome == "ok" {
        state.conflict = None;
    }
}

pub fn on_switch(state: &mut RemoteControlPanelState, value: bool) -> &'static str {
    state.on_toggle(value)
}

pub fn enable(state: &mut RemoteControlPanelState, has_conflict: bool, has_error: bool) {
    let outcome = if has_conflict {
        "conflict"
    } else if has_error {
        "error"
    } else {
        "ok"
    };
    state.events.push(RemoteControlPanelEvent::Track {
        name: "remote_control_action".to_string(),
        payload: json!({ "action": "enable", "outcome": outcome }),
    });
}

pub fn disable(state: &mut RemoteControlPanelState, has_error: bool) {
    let outcome = if has_error { "error" } else { "ok" };
    state.events.push(RemoteControlPanelEvent::Track {
        name: "remote_control_action".to_string(),
        payload: json!({ "action": "disable", "outcome": outcome }),
    });
}

pub fn track_device_action(
    state: &mut RemoteControlPanelState,
    action: &str,
    outcome: &str,
    target: &str,
) {
    state.events.push(RemoteControlPanelEvent::Track {
        name: "remote_control_action".to_string(),
        payload: json!({
            "action": action,
            "outcome": outcome,
            "target": target,
        }),
    });
}

pub fn request_confirm(state: &mut RemoteControlPanelState, device: &RcDevice) {
    state.confirm_device(device);
}

pub fn remote_control_panel_el(state: &RemoteControlPanelState) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let vs = state.view_state();
    let mut panel = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(12.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_sm().text_color(th.text_strong).child("Remote Control"))
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(999.0))
                        .bg(if vs.enabled { th.success_soft } else { th.surface })
                        .text_xs()
                        .text_color(if vs.enabled { th.success } else { th.muted })
                        .child(if vs.opening {
                            "Starting…"
                        } else if vs.closing {
                            "Stopping…"
                        } else if vs.enabled {
                            "On"
                        } else {
                            "Off"
                        }),
                ),
        );
    if let Some(err) = state.toggle_error() {
        panel = panel.child(div().text_xs().text_color(th.danger).child(err));
    }
    panel.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_remote_control_switch_and_device_actions() {
        let s = panel_view_state(false, false, None, true, false, false, false, false, false);
        assert!(s.initial_loading);
        assert!(s.switch_disabled);
        let ready = panel_view_state(true, true, Some("running"), false, false, false, false, false, false);
        assert!(ready.enabled);
        assert!(!ready.switch_disabled);
        assert!(!ready.restore_disabled);
        assert_eq!(switch_action(true, false), "login_required");
        assert_eq!(switch_action(true, true), "enable");
        assert_eq!(switch_action(false, true), "disable");
        assert_eq!(device_action_kind("offline"), "delete");
        assert_eq!(device_action_kind("online"), "deactivate");
        assert_eq!(device_action_target("d1", Some("d1")), "current_device");
        assert_eq!(device_action_target("d2", Some("d1")), "other_device");
    }
}
