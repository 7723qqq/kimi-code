//! Port of `apps/desktop/src/renderer/components/remote-control/RemoteControlDeviceList.vue` (441 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/remote-control/RemoteControlDeviceList.vue";
pub const TS_LINES: usize = 441;
pub const DEVICE_ALIAS_MAX_LEN: usize = 50;

pub const TS_FUNCTIONS: &[&str] = &[
    "deviceMeta",
    "startRename",
    "resetRename",
    "cancelRename",
    "validateRenameAlias",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub devices: Value,
    pub loading: bool,
    pub refreshing: bool,
    pub error: Value,
    pub currentDeviceId: String,
    pub refresh: Value,
    pub rename: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceRenameState {
    pub renaming_id: Option<String>,
    pub value: String,
    pub submitting: bool,
    pub failed: bool,
}

impl DeviceRenameState {
    pub fn start(&mut self, device_id: &str, current_alias: &str) {
        self.renaming_id = Some(device_id.to_string());
        self.value = current_alias.to_string();
        self.failed = false;
    }

    pub fn reset(&mut self) {
        self.renaming_id = None;
        self.value.clear();
        self.failed = false;
    }

    pub fn begin_submit(&mut self) -> Option<String> {
        if self.submitting {
            return None;
        }
        let Some(alias) = validate_rename_alias(&self.value) else {
            self.failed = true;
            return None;
        };
        self.submitting = true;
        self.failed = false;
        Some(alias)
    }

    pub fn finish_submit(&mut self, ok: bool) {
        self.submitting = false;
        if ok {
            self.reset();
        } else {
            self.failed = true;
        }
    }
}

pub fn validate_rename_alias(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let len = trimmed.encode_utf16().count();
    if len == 0 || len > DEVICE_ALIAS_MAX_LEN {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn device_meta(platform: &str, client_version: &str) -> String {
    [platform, client_version]
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceListView {
    Loading,
    LoadError,
    Empty,
    List,
}

pub fn device_list_view(has_devices: bool, device_count: usize, loading: bool, has_error: bool) -> DeviceListView {
    if !has_devices {
        if loading {
            DeviceListView::Loading
        } else if has_error {
            DeviceListView::LoadError
        } else {
            DeviceListView::Empty
        }
    } else if device_count == 0 {
        DeviceListView::Empty
    } else {
        DeviceListView::List
    }
}


use crate::packages::app_components::src::composables::useAnchoredMenu::{
    AnchoredMenu, AnchoredMenuDom, MenuRect,
};
use crate::packages::app_core::src::lib::rcDevicesApi::RcDevice;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteControlDeviceListEvent {
    Refresh,
    Confirm(String),
    Rename { device_id: String, alias: String },
    Track { name: String, payload: Value },
}

#[derive(Clone, Debug)]
pub struct RemoteControlDeviceListState {
    pub devices: Option<Vec<RcDevice>>,
    pub loading: bool,
    pub refreshing: bool,
    pub error: Option<String>,
    pub current_device_id: Option<String>,
    pub menu: AnchoredMenu,
    pub menu_device: Option<RcDevice>,
    pub rename: DeviceRenameState,
    pub events: Vec<RemoteControlDeviceListEvent>,
}

impl Default for RemoteControlDeviceListState {
    fn default() -> Self {
        Self {
            devices: None,
            loading: false,
            refreshing: false,
            error: None,
            current_device_id: None,
            menu: AnchoredMenu::new(),
            menu_device: None,
            rename: DeviceRenameState::default(),
            events: Vec::new(),
        }
    }
}

impl RemoteControlDeviceListState {
    pub fn toggle_menu(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        device: RcDevice,
        trigger: u64,
        rect: MenuRect,
    ) -> bool {
        if self.menu.open
            && self
                .menu_device
                .as_ref()
                .is_some_and(|current| current.device_id == device.device_id)
        {
            self.close_menu(dom);
            return false;
        }
        self.menu_device = Some(device);
        self.menu.show_anchored(trigger, rect, true, dom);
        self.menu.open
    }

    pub fn close_menu(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        let was_open = self.menu.open;
        self.menu.close(dom);
        self.menu_device = None;
        was_open
    }

    pub fn on_refresh(&mut self) {
        self.events.push(RemoteControlDeviceListEvent::Track {
            name: "remote_control_action".into(),
            payload: json!({ "action": "refresh_devices" }),
        });
        self.events.push(RemoteControlDeviceListEvent::Refresh);
    }

    pub fn start_rename(&mut self, dom: &mut dyn AnchoredMenuDom, device: &RcDevice) {
        self.close_menu(dom);
        self.rename.start(&device.device_id, &device.alias);
    }

    pub fn cancel_rename(&mut self) {
        self.events.push(RemoteControlDeviceListEvent::Track {
            name: "remote_control_action".into(),
            payload: json!({ "action": "rename", "outcome": "cancelled" }),
        });
        self.rename.reset();
    }

    pub fn begin_submit_rename(&mut self) -> Option<(String, String)> {
        let device_id = self.rename.renaming_id.clone()?;
        let alias = self.rename.begin_submit()?;
        Some((device_id, alias))
    }

    pub fn finish_submit_rename(&mut self, ok: bool) {
        self.rename.finish_submit(ok);
        self.events.push(RemoteControlDeviceListEvent::Track {
            name: "remote_control_action".into(),
            payload: json!({
                "action": "rename",
                "outcome": if ok { "ok" } else { "error" },
            }),
        });
        if ok {
            if let Some(device_id) = self.rename.renaming_id.clone() {
                let _ = device_id;
            }
        }
    }

    pub fn submit_rename(&mut self, device_id: &str, alias: &str) {
        self.events.push(RemoteControlDeviceListEvent::Rename {
            device_id: device_id.to_string(),
            alias: alias.to_string(),
        });
    }

    pub fn request_confirm(&mut self, dom: &mut dyn AnchoredMenuDom, device: &RcDevice) {
        self.close_menu(dom);
        self.events
            .push(RemoteControlDeviceListEvent::Confirm(device.device_id.clone()));
    }

    pub fn device_meta(device: &RcDevice) -> String {
        device_meta(&device.platform, &device.client_version)
    }

    pub fn view(&self) -> DeviceListView {
        device_list_view(
            self.devices.is_some(),
            self.devices.as_ref().map(|d| d.len()).unwrap_or(0),
            self.loading,
            self.error.is_some(),
        )
    }
}

pub fn remote_control_device_list_el(state: &RemoteControlDeviceListState) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    match state.view() {
        DeviceListView::Loading => div().text_xs().text_color(th.muted).child("Loading devices…").into_any_element(),
        DeviceListView::LoadError => div()
            .text_xs()
            .text_color(th.danger)
            .child(state.error.clone().unwrap_or_else(|| "Failed to load devices".to_string()))
            .into_any_element(),
        DeviceListView::Empty => div().text_xs().text_color(th.faint).child("No devices").into_any_element(),
        DeviceListView::List => div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(state.devices.iter().flatten().map(|dev| {
                let meta = RemoteControlDeviceListState::device_meta(dev);
                div()
                    .p(px(8.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(th.line)
                    .bg(th.bg)
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().text_xs().text_color(th.text_strong).child(dev.alias.clone()))
                    .child(div().text_xs().text_color(th.muted).child(meta))
            }))
            .into_any_element(),
    }
}

pub fn reset_rename(state: &mut DeviceRenameState) {
    *state = DeviceRenameState::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_rename_state_and_derives_view_and_meta() {
        let mut rename = DeviceRenameState::default();
        rename.start("dev-1", "My PC");
        assert_eq!(rename.renaming_id.as_deref(), Some("dev-1"));
        rename.value = "   ".into();
        assert_eq!(rename.begin_submit(), None);
        assert!(rename.failed);
        rename.value = "a".repeat(DEVICE_ALIAS_MAX_LEN + 1);
        assert_eq!(rename.begin_submit(), None);
        rename.value = " Work Laptop ".into();
        assert_eq!(rename.begin_submit().as_deref(), Some("Work Laptop"));
        assert!(rename.submitting);
        assert_eq!(rename.begin_submit(), None);
        rename.finish_submit(false);
        assert!(!rename.submitting);
        assert!(rename.failed);
        assert!(rename.begin_submit().is_some());
        rename.finish_submit(true);
        assert!(rename.renaming_id.is_none());

        assert_eq!(device_meta("Windows", "2.11.0"), "Windows · 2.11.0");
        assert_eq!(device_meta("macOS", "  "), "macOS");
        assert_eq!(device_list_view(false, 0, true, false), DeviceListView::Loading);
        assert_eq!(device_list_view(false, 0, false, true), DeviceListView::LoadError);
        assert_eq!(device_list_view(true, 0, false, false), DeviceListView::Empty);
        assert_eq!(device_list_view(true, 2, false, true), DeviceListView::List);
    }
}
