//! Port of `apps/desktop/src/renderer/components/mobile/MobileDeviceDetail.vue` (473 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/mobile/MobileDeviceDetail.vue";
pub const TS_LINES: usize = 473;
pub const DEVICE_ALIAS_MAX_LEN: usize = 50;

pub const TS_FUNCTIONS: &[&str] = &["isCurrentDevice", "validateAlias", "showSwitchFooter"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub controller: Value,
    pub deviceId: String,
}

pub fn is_current_device(
    device_id: &str,
    status_device_id: Option<&str>,
    url_device_id: Option<&str>,
) -> bool {
    status_device_id == Some(device_id) || url_device_id == Some(device_id)
}

pub fn validate_alias(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let len = trimmed.encode_utf16().count();
    if len == 0 || len > DEVICE_ALIAS_MAX_LEN {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn show_switch_footer(is_current: bool, status: &str) -> bool {
    !is_current && status == "online"
}

pub fn mobile_device_detail_el(alias: &str, status: &str, th: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(14.))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(alias.to_string()))
        .child(div().text_size(px(12.)).text_color(if status == "online" { th.success } else { th.faint }).child(status.to_string()))
}

pub fn danger_action_label_key(status: &str) -> &'static str {
    if status == "offline" {
        "remoteControl.delete"
    } else {
        "remoteControl.deactivate"
    }
}


use crate::packages::app_core::src::api::types::RemoteControlStatus;
use crate::packages::app_core::src::lib::format_zoned_date_time::format_zoned_date_time;
use crate::packages::app_core::src::lib::rcDevicesApi::RcDevice;
use crate::packages::app_core::src::lib::rc_devices::{
    deviceUrl, readDeviceIdFromLocation, withRcQuery,
};
use crate::packages::app_i18n::src::i18n::t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MobileDeviceDetailEvent {
    Closed,
    ConfirmDanger(MobileDangerRequest),
    Navigate(String),
    CopyLink(String),
    RenameDevice { device_id: String, alias: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MobileDangerRequest {
    pub device_id: String,
    pub offline: bool,
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub cancel_label: String,
}

#[derive(Clone, Debug)]
pub struct MobileDeviceDetailState {
    pub device_id: String,
    pub status: Option<RemoteControlStatus>,
    pub devices: Vec<RcDevice>,
    pub url_device_id: Option<String>,
    pub qr_data_url: Option<String>,
    pub qr_generation: u64,
    pub copied: bool,
    pub copied_deadline: Option<f64>,
    pub renaming: bool,
    pub rename_value: String,
    pub rename_busy: bool,
    pub rename_failed: bool,
    pub danger_busy: bool,
    pub action_error: String,
    pub locale: Locale,
    pub events: Vec<MobileDeviceDetailEvent>,
}

impl Default for MobileDeviceDetailState {
    fn default() -> Self {
        Self {
            device_id: String::new(),
            status: None,
            devices: Vec::new(),
            url_device_id: None,
            qr_data_url: None,
            qr_generation: 0,
            copied: false,
            copied_deadline: None,
            renaming: false,
            rename_value: String::new(),
            rename_busy: false,
            rename_failed: false,
            danger_busy: false,
            action_error: String::new(),
            locale: Locale::En,
            events: Vec::new(),
        }
    }
}

impl MobileDeviceDetailState {
    pub fn new(
        status: Option<RemoteControlStatus>,
        devices: Vec<RcDevice>,
        device_id: &str,
        pathname: &str,
        locale: Locale,
    ) -> Self {
        Self {
            device_id: device_id.to_string(),
            status,
            devices,
            url_device_id: readDeviceIdFromLocation(pathname),
            locale,
            ..Self::default()
        }
    }

    pub fn device(&self) -> Option<&RcDevice> {
        self.devices
            .iter()
            .find(|device| device.device_id == self.device_id)
    }

    pub fn is_current(&self, device: &RcDevice) -> bool {
        is_current_device(
            &device.device_id,
            self.status.as_ref().map(|status| status.device_id.as_str()),
            self.url_device_id.as_deref(),
        )
    }

    pub fn share_url(&self, origin: &str) -> String {
        let Some(device) = self.device() else {
            return String::new();
        };
        if let Some(status) = self.status.as_ref() {
            if !status.url.is_empty()
                && (status.device_id == device.device_id || self.is_current(device))
            {
                return status.url.clone();
            }
        }
        let path = withRcQuery(&deviceUrl(&device.device_id), "?rc=1");
        format!("{}{}", origin.trim_end_matches('/'), path)
    }

    pub fn begin_qr_generation(&mut self) -> (u64, String) {
        self.qr_generation += 1;
        self.qr_data_url = None;
        let url = self.share_url("");
        (self.qr_generation, url)
    }

    pub fn apply_qr_result(&mut self, generation: u64, next: Option<String>) -> bool {
        if generation != self.qr_generation {
            return false;
        }
        self.qr_data_url = next;
        true
    }

    pub fn on_copy_link(&mut self, ok: bool, now_ms: f64) -> bool {
        if !self.copied && !ok {
            return false;
        }
        let url = self.share_url("");
        if !ok {
            return false;
        }
        self.copied = true;
        self.copied_deadline = Some(now_ms + 2000.0);
        self.events.push(MobileDeviceDetailEvent::CopyLink(url));
        true
    }

    pub fn tick(&mut self, now_ms: f64) -> bool {
        if self
            .copied_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.copied = false;
            self.copied_deadline = None;
            return true;
        }
        false
    }

    pub fn start_rename(&mut self) -> bool {
        let Some(alias) = self.device().map(|device| device.alias.clone()) else {
            return false;
        };
        self.renaming = true;
        self.rename_value = alias;
        self.rename_failed = false;
        true
    }

    pub fn begin_submit_rename(&mut self) -> Option<(String, String)> {
        let device = self.device()?;
        if self.rename_busy {
            return None;
        }
        let alias = match validate_alias(&self.rename_value) {
            Some(alias) => alias,
            None => {
                self.rename_failed = true;
                return None;
            }
        };
        let id = device.device_id.clone();
        self.rename_busy = true;
        self.rename_failed = false;
        self.events
            .push(MobileDeviceDetailEvent::RenameDevice {
                device_id: id.clone(),
                alias: alias.clone(),
            });
        Some((id, alias))
    }

    pub fn finish_submit_rename(&mut self, ok: bool) {
        self.rename_busy = false;
        if ok {
            self.renaming = false;
        } else {
            self.rename_failed = true;
        }
    }

    pub fn request_danger_action(&mut self) -> Option<MobileDangerRequest> {
        let device = self.device()?.clone();
        if self.danger_busy || self.is_current(&device) {
            return None;
        }
        self.action_error.clear();
        let offline = device.status == "offline";
        let name = device.alias.clone();
        let title = t(
            self.locale,
            if offline {
                "remoteControl.deleteTitle"
            } else {
                "remoteControl.deactivateTitle"
            },
        )
        .replace("{name}", &name);
        let message = t(
            self.locale,
            if offline {
                "remoteControl.deleteHint"
            } else {
                "remoteControl.deactivateHint"
            },
        )
        .replace("{name}", &name);
        let confirm_label = t(
            self.locale,
            danger_action_label_key(&device.status),
        )
        .to_string();
        let cancel_label = t(self.locale, "remoteControl.cancel").to_string();
        self.danger_busy = true;
        let request = MobileDangerRequest {
            device_id: device.device_id.clone(),
            offline,
            title,
            message,
            confirm_label,
            cancel_label,
        };
        self.events
            .push(MobileDeviceDetailEvent::ConfirmDanger(request.clone()));
        Some(request)
    }

    pub fn finish_danger_action(&mut self, confirmed: bool, error: Option<&str>) {
        self.danger_busy = false;
        if let Some(error) = error {
            self.action_error = crate::apps::desktop::src::renderer::composables::useRemoteControl::remoteControlErrorText(
                Some(error),
                t(self.locale, "remoteControl.actionFailed"),
            );
            return;
        }
        if confirmed {
            self.events.push(MobileDeviceDetailEvent::Closed);
        }
    }

    pub fn switch_here(&mut self, search: &str) -> Option<String> {
        let device = self.device()?;
        if device.status != "online" {
            return None;
        }
        let url = withRcQuery(&deviceUrl(&device.device_id), search);
        self.events.push(MobileDeviceDetailEvent::Navigate(url.clone()));
        Some(url)
    }

    pub fn format_time(&self, iso: &str) -> String {
        if iso.is_empty() {
            return "—".to_string();
        }
        let locale = match self.locale {
            Locale::Zh => "zh",
            Locale::En => "en",
        };
        format_zoned_date_time(locale, iso)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn evaluates_current_device_alias_and_danger_action() {
        assert!(is_current_device("d1", Some("d1"), None));
        assert!(is_current_device("d2", None, Some("d2")));
        assert!(!is_current_device("d3", Some("d1"), Some("d2")));
        assert!(validate_alias(" ").is_none());
        assert!(validate_alias(&"x".repeat(51)).is_none());
        assert_eq!(validate_alias(" Phone ").as_deref(), Some("Phone"));
        assert!(show_switch_footer(false, "online"));
        assert!(!show_switch_footer(true, "online"));
        assert!(!show_switch_footer(false, "offline"));
        assert_eq!(danger_action_label_key("offline"), "remoteControl.delete");
        assert_eq!(danger_action_label_key("online"), "remoteControl.deactivate");
    }
}
