//! Port of `apps/desktop/src/renderer/components/mobile/MobileDevicesView.vue` (401 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/mobile/MobileDevicesView.vue";
pub const TS_LINES: usize = 401;

pub const TS_FUNCTIONS: &[&str] = &["orderDevices", "canSwitchToDevice"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub controller: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MobileDeviceEntry {
    pub device_id: String,
    pub alias: String,
    pub status: String,
}

pub fn mobile_devices_view_el(devices: &[MobileDeviceEntry], th: Theme) -> Div {
    let mut list = div().flex().flex_col().gap(px(6.)).p(px(12.));
    for d in devices {
        list = list.child(
            div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.line)
                .bg(th.surface)
                .px(px(10.))
                .py(px(8.))
                .flex()
                .flex_row()
                .justify_between()
                .text_size(px(12.))
                .child(div().text_color(th.text).child(if d.alias.is_empty() { d.device_id.clone() } else { d.alias.clone() }))
                .child(div().text_color(if d.status == "online" { th.success } else { th.faint }).child(d.status.clone())),
        );
    }
    list
}

pub fn order_devices(
    devices: &[MobileDeviceEntry],
    status_device_id: Option<&str>,
    url_device_id: Option<&str>,
) -> Vec<MobileDeviceEntry> {
    let is_current = |id: &str| status_device_id == Some(id) || url_device_id == Some(id);
    let mut out = devices.to_vec();
    out.sort_by(|a, b| {
        let ca = if is_current(&a.device_id) { 1 } else { 0 };
        let cb = if is_current(&b.device_id) { 1 } else { 0 };
        cb.cmp(&ca)
            .then_with(|| {
                let oa = if a.status == "online" { 0 } else { 1 };
                let ob = if b.status == "online" { 0 } else { 1 };
                oa.cmp(&ob)
            })
            .then_with(|| a.alias.to_lowercase().cmp(&b.alias.to_lowercase()))
    });
    out
}

pub fn can_switch_to_device(device_status: &str, is_current: bool) -> bool {
    device_status == "online" && !is_current
}


use crate::packages::app_core::src::lib::rcDevicesApi::RcDevice;
use crate::packages::app_core::src::lib::rc_devices::{
    deviceUrl, readDeviceIdFromLocation, withRcQuery,
};
use crate::packages::app_core::src::api::types::RemoteControlStatus;
use crate::packages::app_i18n::src::i18n::t;

#[derive(Clone, Debug)]
pub struct MobileDevicesViewState {
    pub status: Option<RemoteControlStatus>,
    pub devices: Vec<RcDevice>,
    pub url_device_id: Option<String>,
    pub switch_sheet_open: bool,
    pub locale: Locale,
    pub events: Vec<MobileDevicesViewEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MobileDevicesViewEvent {
    OpenDevice(String),
    Navigate(String),
}

impl Default for MobileDevicesViewState {
    fn default() -> Self {
        Self {
            status: None,
            devices: Vec::new(),
            url_device_id: None,
            switch_sheet_open: false,
            locale: Locale::En,
            events: Vec::new(),
        }
    }
}

impl MobileDevicesViewState {
    pub fn from_location(status: Option<RemoteControlStatus>, devices: Vec<RcDevice>, pathname: &str) -> Self {
        Self {
            status,
            devices,
            url_device_id: readDeviceIdFromLocation(pathname),
            ..Self::default()
        }
    }

    pub fn is_current(&self, device_id: &str) -> bool {
        self.status
            .as_ref()
            .is_some_and(|status| status.device_id == device_id)
            || self.url_device_id.as_deref() == Some(device_id)
    }

    pub fn current_device(&self) -> Option<&RcDevice> {
        self.devices
            .iter()
            .find(|device| self.is_current(&device.device_id))
    }

    pub fn current_label(&self) -> String {
        if let Some(device) = self.current_device() {
            if !device.alias.is_empty() {
                return device.alias.clone();
            }
        }
        if let Some(status) = self.status.as_ref() {
            if !status.device_name.is_empty() {
                return status.device_name.clone();
            }
        }
        t(self.locale, "mobile.tabDevices").to_string()
    }

    pub fn current_online(&self) -> bool {
        self.current_device()
            .map(|device| device.status != "offline")
            .unwrap_or(true)
    }

    pub fn ordered_devices(&self) -> Vec<RcDevice> {
        let mut out = self.devices.clone();
        let status_id = self
            .status
            .as_ref()
            .map(|status| status.device_id.clone());
        out.sort_by(|a, b| {
            let ca = self.is_current(&a.device_id);
            let cb = self.is_current(&b.device_id);
            let _ = &status_id;
            cb.cmp(&ca)
                .then_with(|| {
                    let oa = a.status == "online";
                    let ob = b.status == "online";
                    ob.cmp(&oa)
                })
                .then_with(|| a.alias.to_lowercase().cmp(&b.alias.to_lowercase()))
        });
        out
    }

    pub fn switch_target(&self, device: &RcDevice, search: &str) -> Option<String> {
        if !can_switch_to_device(&device.status, self.is_current(&device.device_id)) {
            return None;
        }
        Some(withRcQuery(&deviceUrl(&device.device_id), search))
    }

    pub fn switch_to_device(&mut self, device: &RcDevice, search: &str) -> bool {
        let Some(url) = self.switch_target(device, search) else {
            return false;
        };
        self.switch_sheet_open = false;
        self.events.push(MobileDevicesViewEvent::Navigate(url));
        true
    }

    pub fn open_device(&mut self, device_id: &str) {
        self.events
            .push(MobileDevicesViewEvent::OpenDevice(device_id.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn sorts_current_then_online_then_alias() {
        let list = vec![
            MobileDeviceEntry { device_id: "3".into(), alias: "Zeta".into(), status: "offline".into() },
            MobileDeviceEntry { device_id: "2".into(), alias: "Beta".into(), status: "online".into() },
            MobileDeviceEntry { device_id: "1".into(), alias: "Alpha".into(), status: "offline".into() },
            MobileDeviceEntry { device_id: "4".into(), alias: "Gamma".into(), status: "online".into() },
        ];
        let ordered = order_devices(&list, Some("1"), None);
        let ids: Vec<&str> = ordered.iter().map(|d| d.device_id.as_str()).collect();
        assert_eq!(ids, vec!["1", "2", "4", "3"]);
        assert!(can_switch_to_device("online", false));
        assert!(!can_switch_to_device("online", true));
        assert!(!can_switch_to_device("offline", false));
    }
}
