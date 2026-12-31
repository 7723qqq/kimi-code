//! Port of `packages/app-components/src/sidebar/RcDeviceSwitcher.vue` (352 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::rc_devices::deviceUrl;
use crate::packages::app_i18n::src::i18n::{self, Locale};

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/sidebar/RcDeviceSwitcher.vue";
pub const TS_LINES: usize = 352;

pub const TS_FUNCTIONS: &[&str] = &[
    "onlineDevices",
    "offlineDevices",
    "currentLabel",
    "menuPlacement",
    "pickDeviceUrl",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RcDeviceEntry {
    pub device_id: String,
    pub alias: String,
    pub status: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuVerticalAnchor {
    Below,
    Above,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuPlacement {
    pub anchor: MenuVerticalAnchor,
    pub left: i64,
    pub width: i64,
    pub top_or_bottom: i64,
    pub max_height: i64,
}

pub fn online_devices<'a>(devices: &'a [RcDeviceEntry]) -> Vec<&'a RcDeviceEntry> {
    devices.iter().filter(|d| d.status == "online").collect()
}

pub fn offline_devices<'a>(devices: &'a [RcDeviceEntry]) -> Vec<&'a RcDeviceEntry> {
    devices.iter().filter(|d| d.status != "online").collect()
}

pub fn current_label(devices: &[RcDeviceEntry], current_device_id: Option<&str>) -> String {
    if let Some(id) = current_device_id {
        if let Some(dev) = devices.iter().find(|d| d.device_id == id) {
            if !dev.alias.is_empty() {
                return dev.alias.clone();
            }
        }
    }
    tr_en("sidebar.rcSelectDevice")
}

pub fn menu_placement(
    btn_left: f64,
    btn_width: f64,
    btn_top: f64,
    btn_bottom: f64,
    menu_height: f64,
    viewport_height: f64,
) -> MenuPlacement {
    let gap = 4.0;
    let margin = 8.0;
    let room_below = viewport_height - btn_bottom - gap - margin;
    let room_above = btn_top - gap - margin;
    if menu_height > room_below && room_above > room_below {
        MenuPlacement {
            anchor: MenuVerticalAnchor::Above,
            left: btn_left.round() as i64,
            width: btn_width.round() as i64,
            top_or_bottom: (viewport_height - btn_top + gap).round() as i64,
            max_height: room_above.round() as i64,
        }
    } else {
        MenuPlacement {
            anchor: MenuVerticalAnchor::Below,
            left: btn_left.round() as i64,
            width: btn_width.round() as i64,
            top_or_bottom: (btn_bottom + gap).round() as i64,
            max_height: room_below.round() as i64,
        }
    }
}

pub fn pick_device_url(device_id: &str, current_device_id: Option<&str>) -> Option<String> {
    if current_device_id == Some(device_id) {
        return None;
    }
    Some(deviceUrl(device_id))
}

pub fn rc_device_switcher_el(
    devices: &[RcDeviceEntry],
    current_device_id: Option<&str>,
    open: bool,
    th: Theme,
) -> Div {
    let label = current_label(devices, current_device_id);
    let mut root = div().flex().flex_col().gap(px(4.)).child(
        div()
            .rounded(px(8.))
            .border(px(1.))
            .border_color(if open { th.accent } else { th.line })
            .bg(th.surface)
            .px(px(10.))
            .py(px(5.))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .text_size(px(12.))
            .text_color(th.text)
            .child(label)
            .child(div().text_color(th.faint).child(if open { "▴" } else { "▾" })),
    );
    if open {
        let mut menu = div()
            .rounded(px(12.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.bg)
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.));
        for dev in devices {
            let online = dev.status == "online";
            let active = current_device_id == Some(dev.device_id.as_str());
            menu = menu.child(
                div()
                    .rounded(px(8.))
                    .bg(if active { th.selected } else { th.bg })
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .child(div().flex_none().text_color(if online { th.success } else { th.faint }).child("●"))
                    .child(div().flex_1().min_w_0().truncate().text_color(th.text).child(if dev.alias.is_empty() { dev.device_id.clone() } else { dev.alias.clone() })),
            );
        }
        root = root.child(menu);
    }
    root
}

use crate::packages::app_core::src::lib::rc_devices::{
    isRcLocation, withRcQuery,
};

#[derive(Clone, Debug, PartialEq)]
pub struct RcDeviceSwitcherHostRect {
    pub left: f64,
    pub width: f64,
    pub top: f64,
    pub bottom: f64,
}

pub trait RcDeviceSwitcherHost {
    fn is_mobile(&self) -> bool;
    fn location_search(&self) -> String;
    fn rc_mode(&self) -> bool;
    fn current_device_id(&self) -> Option<String>;
    fn fetch_rc_devices(&mut self) -> Result<(Vec<RcDeviceEntry>, Option<f64>), String>;
    fn trigger_rect(&self) -> Option<RcDeviceSwitcherHostRect>;
    fn menu_height(&self) -> Option<f64>;
    fn viewport_height(&self) -> f64;
    fn assign_location(&mut self, url: &str);
}

pub struct DesktopRcDeviceSwitcherHost<'a> {
    pub mobile: bool,
    pub search: String,
    pub pathname: String,
    pub stored_device_id: Option<String>,
    pub trigger: Option<RcDeviceSwitcherHostRect>,
    pub menu_height: Option<f64>,
    pub viewport_height: f64,
    pub transport: &'a dyn Fn(&str) -> Result<(u16, String), String>,
    pub navigate: &'a mut dyn FnMut(&str),
}

impl RcDeviceSwitcherHost for DesktopRcDeviceSwitcherHost<'_> {
    fn is_mobile(&self) -> bool { self.mobile }
    fn location_search(&self) -> String { self.search.clone() }
    fn rc_mode(&self) -> bool { isRcLocation(&self.search) }
    fn current_device_id(&self) -> Option<String> { crate::packages::app_core::src::lib::rc_devices::readRcDeviceId(&self.pathname, self.stored_device_id.as_deref()) }
    fn fetch_rc_devices(&mut self) -> Result<(Vec<RcDeviceEntry>, Option<f64>), String> {
        let response = crate::packages::app_core::src::lib::rcDevicesApi::fetch_rc_devices(self.transport).map_err(|error| error.to_string())?;
        Ok((response.devices.into_iter().map(|device| RcDeviceEntry { device_id: device.device_id, alias: device.alias, status: device.status }).collect(), response.max_devices))
    }
    fn trigger_rect(&self) -> Option<RcDeviceSwitcherHostRect> { self.trigger.clone() }
    fn menu_height(&self) -> Option<f64> { self.menu_height }
    fn viewport_height(&self) -> f64 { self.viewport_height }
    fn assign_location(&mut self, url: &str) { (self.navigate)(url); }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RcDeviceMenuStyle {
    pub left: i64,
    pub width: i64,
    pub top: Option<i64>,
    pub bottom: Option<i64>,
    pub max_height: i64,
    pub transform_origin: String,
    pub menu_pop_shift: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RcDeviceSwitcherState {
    pub locale: Locale,
    pub is_mobile: bool,
    pub rc_mode: bool,
    pub current_device_id: Option<String>,
    pub devices: Option<Vec<RcDeviceEntry>>,
    pub max_devices: Option<f64>,
    pub loading: bool,
    pub load_failed: bool,
    pub menu_open: bool,
    pub menu_style: RcDeviceMenuStyle,
    pub load_generation: u64,
    pub listeners_attached: bool,
    pub trigger_observer: bool,
    pub pending_position_menu: bool,
}

impl Default for RcDeviceSwitcherState {
    fn default() -> Self {
        Self::new(Locale::En)
    }
}

impl RcDeviceSwitcherState {
    pub fn new(locale: Locale) -> Self {
        Self {
            locale,
            is_mobile: false,
            rc_mode: false,
            current_device_id: None,
            devices: None,
            max_devices: None,
            loading: false,
            load_failed: false,
            menu_open: false,
            menu_style: RcDeviceMenuStyle::default(),
            load_generation: 0,
            listeners_attached: false,
            trigger_observer: false,
            pending_position_menu: false,
        }
    }

    pub fn on_mounted(&mut self, host: &mut dyn RcDeviceSwitcherHost) {
        self.is_mobile = host.is_mobile();
        self.rc_mode = host.rc_mode();
        self.current_device_id = host.current_device_id();
        if self.rc_mode {
            self.load_devices(host);
        }
    }

    pub fn online_devices(&self) -> Vec<&RcDeviceEntry> {
        online_devices(self.devices.as_deref().unwrap_or(&[]))
    }

    pub fn offline_devices(&self) -> Vec<&RcDeviceEntry> {
        offline_devices(self.devices.as_deref().unwrap_or(&[]))
    }

    pub fn current_label(&self) -> String {
        if let Some(id) = self.current_device_id.as_deref() {
            if let Some(dev) = self
                .devices
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .find(|dev| dev.device_id == id)
            {
                if !dev.alias.is_empty() {
                    return dev.alias.clone();
                }
            }
        }
        t(self.locale, "sidebar.rcSelectDevice").to_string()
    }

    pub fn load_devices(&mut self, host: &mut dyn RcDeviceSwitcherHost) {
        self.load_generation += 1;
        let generation = self.load_generation;
        if self.devices.is_none() {
            self.loading = true;
        }
        match host.fetch_rc_devices() {
            Ok((devices, max_devices)) => {
                if generation != self.load_generation {
                    return;
                }
                self.devices = Some(devices);
                self.max_devices = max_devices;
                self.load_failed = false;
            }
            Err(_) => {
                if generation != self.load_generation {
                    return;
                }
                if self.devices.is_none() {
                    self.load_failed = true;
                }
            }
        }
        if generation == self.load_generation {
            self.loading = false;
        }
        if self.menu_open {
            self.position_menu(host);
        }
    }

    pub fn toggle_menu(&mut self, host: &mut dyn RcDeviceSwitcherHost) -> bool {
        if self.menu_open {
            self.close_menu();
            return false;
        }
        self.menu_open = true;
        self.listeners_attached = true;
        self.load_devices(host);
        self.pending_position_menu = true;
        self.position_menu(host);
        if !host.is_mobile() && host.trigger_rect().is_some() {
            self.trigger_observer = true;
        }
        true
    }

    pub fn position_menu(&mut self, host: &dyn RcDeviceSwitcherHost) {
        if self.is_mobile {
            return;
        }
        let Some(rect) = host.trigger_rect() else {
            return;
        };
        let Some(menu_height) = host.menu_height() else {
            return;
        };
        let gap = 4.0;
        let margin = 8.0;
        let viewport_height = host.viewport_height();
        let room_below = viewport_height - rect.bottom - gap - margin;
        let room_above = rect.top - gap - margin;
        let left = rect.left.round() as i64;
        let width = rect.width.round() as i64;
        if menu_height > room_below && room_above > room_below {
            self.menu_style = RcDeviceMenuStyle {
                left,
                width,
                top: None,
                bottom: Some((viewport_height - rect.top + gap).round() as i64),
                max_height: room_above.round() as i64,
                transform_origin: "bottom left".into(),
                menu_pop_shift: "2px".into(),
            };
        } else {
            self.menu_style = RcDeviceMenuStyle {
                left,
                width,
                top: Some((rect.bottom + gap).round() as i64),
                bottom: None,
                max_height: room_below.round() as i64,
                transform_origin: "top left".into(),
                menu_pop_shift: "-2px".into(),
            };
        }
        self.pending_position_menu = false;
    }

    pub fn close_menu(&mut self) -> bool {
        if !self.menu_open {
            return false;
        }
        self.menu_open = false;
        self.trigger_observer = false;
        self.listeners_attached = false;
        true
    }

    pub fn on_doc_mousedown(&mut self, inside_menu_or_trigger: bool) -> bool {
        if inside_menu_or_trigger {
            return false;
        }
        self.close_menu()
    }

    pub fn on_doc_keydown(&mut self, key: &str) -> bool {
        if key != "Escape" {
            return false;
        }
        self.close_menu()
    }

    pub fn on_window_resize(&mut self) -> bool {
        self.close_menu()
    }

    pub fn on_pick(
        &mut self,
        host: &mut dyn RcDeviceSwitcherHost,
        device: &RcDeviceEntry,
    ) -> bool {
        if self.current_device_id.as_deref() == Some(device.device_id.as_str()) {
            return false;
        }
        let url = withRcQuery(&deviceUrl(&device.device_id), &host.location_search());
        host.assign_location(&url);
        true
    }

    pub fn on_before_unmount(&mut self) {
        self.close_menu();
        self.listeners_attached = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn splits_devices_places_menu_above_when_cramped_and_builds_url() {
        let devices = vec![
            RcDeviceEntry { device_id: "d1".into(), alias: "Mac".into(), status: "online".into() },
            RcDeviceEntry { device_id: "d2".into(), alias: "Win".into(), status: "offline".into() },
        ];
        assert_eq!(online_devices(&devices).len(), 1);
        assert_eq!(offline_devices(&devices).len(), 1);
        assert_eq!(current_label(&devices, Some("d1")), "Mac");
        let placement = menu_placement(10.0, 200.0, 500.0, 540.0, 220.0, 600.0);
        assert_eq!(placement.anchor, MenuVerticalAnchor::Above);
        assert_eq!(pick_device_url("d1", Some("d1")), None);
        assert!(pick_device_url("d2", Some("d1")).is_some());
    }
}
