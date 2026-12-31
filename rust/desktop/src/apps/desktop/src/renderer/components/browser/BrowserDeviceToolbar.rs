//! Browser device emulation toolbar, viewport requests and device menus.
//!
//! Behaviour follows `apps/desktop/src/renderer/components/browser/BrowserDeviceToolbar.vue`
//! and `shared/browser-device.ts`. The GPUI viewport is sized to the emulated
//! CSS viewport; display scale keeps the device frame inside the host view.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::main::browser::browser_view::create_device_state;
use crate::apps::desktop::src::renderer::lib::browserDeviceMenu::browser_device_menu_items;
use crate::apps::desktop::src::shared::browser_bounds::BrowserBounds;
use crate::apps::desktop::src::shared::browser_device::{
    as_browser_device_mode_request, get_browser_device_profile, BrowserDeviceState,
    BrowserDeviceViewRect, BROWSER_DEVICE_DIMENSION_MAX, BROWSER_DEVICE_DIMENSION_MIN,
    BROWSER_DEVICE_PROFILES, BROWSER_DEVICE_SCALE_OPTIONS,
};
use crate::apps::desktop::src::shared::browser_overlay::{
    browser_overlay_item, BrowserOverlayEntryData,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser/BrowserDeviceToolbar.vue";
pub const TS_LINES: usize = 483;

pub const TS_FUNCTIONS: &[&str] = &["normalizeDeviceDimension"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn browser_t(locale: Locale, key: &str) -> String {
    crate::packages::app_i18n::src::createKimiI18n::create_default_kimi_i18n(Some(locale.as_str()))
        .t(key, None)
}

pub const DEVICE_BACKGROUND_AUTO: &str = "auto";
pub const DEVICE_BACKGROUND_LIGHT: &str = "#ffffff";
pub const DEVICE_BACKGROUND_DARK: &str = "#1f1f1f";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub browserId: String,
    pub device: Value,
    pub background: String,
    pub updateDeviceMode: Value,
}

pub fn normalized_device_dimension(value: &str, fallback: i64) -> i64 {
    let parsed = value.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    match parsed {
        Some(number) => (number.round() as i64)
            .max(BROWSER_DEVICE_DIMENSION_MIN)
            .min(BROWSER_DEVICE_DIMENSION_MAX),
        None => fallback
            .max(BROWSER_DEVICE_DIMENSION_MIN)
            .min(BROWSER_DEVICE_DIMENSION_MAX),
    }
}

pub fn device_background_value(value: &str) -> Option<String> {
    if value == DEVICE_BACKGROUND_AUTO {
        return Some(value.to_string());
    }
    let bytes = value.as_bytes();
    if bytes.len() == 7
        && bytes[0] == b'#'
        && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
    {
        Some(value.to_ascii_lowercase())
    } else {
        None
    }
}

pub fn device_request_value(
    enabled: bool,
    profile_id: Option<&str>,
    orientation: Option<&str>,
    width: Option<i64>,
    height: Option<i64>,
    scale_mode: Option<&str>,
    scale: Option<f64>,
) -> Value {
    if !enabled {
        return json!({ "enabled": false });
    }
    let mut map = serde_json::Map::new();
    map.insert("enabled".to_string(), json!(true));
    if let Some(profile_id) = profile_id {
        map.insert("profileId".to_string(), json!(profile_id));
    }
    if let Some(orientation) = orientation {
        map.insert("orientation".to_string(), json!(orientation));
    }
    if let Some(width) = width {
        map.insert("width".to_string(), json!(width));
    }
    if let Some(height) = height {
        map.insert("height".to_string(), json!(height));
    }
    if let Some(scale_mode) = scale_mode {
        map.insert("scaleMode".to_string(), json!(scale_mode));
    }
    if let Some(scale) = scale {
        map.insert("scale".to_string(), json!(scale));
    }
    let value = Value::Object(map);
    as_browser_device_mode_request(&value).unwrap_or(json!({ "enabled": false }))
}

pub fn device_toggle_request(has_device: bool) -> Value {
    if has_device {
        device_request_value(false, None, None, None, None, None, None)
    } else {
        device_request_value(
            true,
            Some("responsive"),
            Some("portrait"),
            Some(393),
            Some(852),
            Some("fit"),
            None,
        )
    }
}

pub fn next_device_state(
    host: BrowserDeviceViewRect,
    request: &Value,
) -> Option<BrowserDeviceState> {
    let request = as_browser_device_mode_request(request)?;
    if request.get("enabled").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let profile_id = request.get("profileId").and_then(Value::as_str)?;
    let orientation = request.get("orientation").and_then(Value::as_str)?;
    let scale_mode = request.get("scaleMode").and_then(Value::as_str)?;
    let width = request.get("width").and_then(Value::as_i64);
    let height = request.get("height").and_then(Value::as_i64);
    let scale = request.get("scale").and_then(Value::as_f64);
    let bounds = BrowserBounds {
        x: host.x,
        y: host.y,
        width: host.width,
        height: host.height,
    };
    create_device_state(&bounds, profile_id, orientation, width, height, scale_mode, scale)
}

pub fn device_profile_request(
    device: &BrowserDeviceState,
    profile_id: &str,
    last_responsive_width: i64,
    last_responsive_height: i64,
    last_responsive_orientation: &str,
) -> Option<Value> {
    let profile = get_browser_device_profile(profile_id)?;
    let responsive = profile_id == "responsive";
    let current_orientation = if responsive && last_responsive_orientation != device.orientation {
        last_responsive_orientation
    } else {
        device.orientation.as_str()
    };
    let orientation = if profile.mobile {
        current_orientation
    } else {
        "landscape"
    };
    let orientation_changed = responsive && last_responsive_orientation != device.orientation;
    let width = if responsive {
        Some(if orientation_changed {
            last_responsive_height
        } else {
            last_responsive_width
        })
    } else {
        None
    };
    let height = if responsive {
        Some(if orientation_changed {
            last_responsive_width
        } else {
            last_responsive_height
        })
    } else {
        None
    };
    let scale_mode = if device.scale_mode == "fixed" { "fixed" } else { "fit" };
    let scale = if scale_mode == "fixed" {
        Some(device.requested_scale)
    } else {
        None
    };
    let _ = profile;
    Some(device_request_value(
        true,
        Some(profile_id),
        Some(orientation),
        width,
        height,
        Some(scale_mode),
        scale,
    ))
}

pub fn device_scale_request(
    device: &BrowserDeviceState,
    scale_mode: &str,
    scale: Option<f64>,
) -> Value {
    let responsive = device.profile_id == "responsive";
    device_request_value(
        true,
        Some(&device.profile_id),
        Some(&device.orientation),
        responsive.then_some(device.width),
        responsive.then_some(device.height),
        Some(if scale_mode == "fixed" { "fixed" } else { "fit" }),
        if scale_mode == "fixed" { scale } else { None },
    )
}

pub fn device_rotate_request(
    device: &BrowserDeviceState,
    width_draft: i64,
    height_draft: i64,
) -> Value {
    if device.profile_id == "responsive" {
        let width = height_draft;
        let height = width_draft;
        let orientation = if width <= height { "portrait" } else { "landscape" };
        return device_request_value(
            true,
            Some("responsive"),
            Some(orientation),
            Some(width),
            Some(height),
            Some(if device.scale_mode == "fixed" { "fixed" } else { "fit" }),
            if device.scale_mode == "fixed" { Some(device.requested_scale) } else { None },
        );
    }
    let orientation = if device.orientation == "portrait" {
        "landscape"
    } else {
        "portrait"
    };
    device_request_value(
        true,
        Some(&device.profile_id),
        Some(orientation),
        None,
        None,
        Some(if device.scale_mode == "fixed" { "fixed" } else { "fit" }),
        if device.scale_mode == "fixed" { Some(device.requested_scale) } else { None },
    )
}

pub fn device_dimensions_request(
    device: &BrowserDeviceState,
    width: i64,
    height: i64,
) -> Option<Value> {
    if device.profile_id != "responsive" {
        return None;
    }
    let width = width.clamp(BROWSER_DEVICE_DIMENSION_MIN, BROWSER_DEVICE_DIMENSION_MAX);
    let height = height.clamp(BROWSER_DEVICE_DIMENSION_MIN, BROWSER_DEVICE_DIMENSION_MAX);
    let orientation = if width <= height { "portrait" } else { "landscape" };
    Some(device_request_value(
        true,
        Some("responsive"),
        Some(orientation),
        Some(width),
        Some(height),
        Some(if device.scale_mode == "fixed" { "fixed" } else { "fit" }),
        if device.scale_mode == "fixed" { Some(device.requested_scale) } else { None },
    ))
}

pub fn device_profile_menu_items(
    device: &BrowserDeviceState,
    translate: &impl Fn(&str) -> String,
) -> Vec<BrowserOverlayEntryData> {
    browser_device_menu_items(&device.profile_id, translate)
        .into_iter()
        .map(|item| match item.kind.as_str() {
            "section" => BrowserOverlayEntryData::Section { id: item.id, label: item.label },
            _ => {
                let mut entry = browser_overlay_item(&item.id, &item.label, "device-desktop");
                if let BrowserOverlayEntryData::Item {
                    selected, metrics, ..
                } = &mut entry
                {
                    *selected = Some(item.selected);
                    *metrics = item.metrics;
                }
                entry
            }
        })
        .collect()
}

pub fn device_scale_menu_items(device: &BrowserDeviceState, translate: &impl Fn(&str) -> String) -> Vec<BrowserOverlayEntryData> {
    let mut items = vec![{
        let mut entry = browser_overlay_item("fit", &translate("browser.device.fitToWindow"), "device-desktop");
        if let BrowserOverlayEntryData::Item { selected, .. } = &mut entry {
            *selected = Some(device.scale_mode == "fit");
        }
        entry
    }];
    items.push(BrowserOverlayEntryData::Separator);
    for &scale in BROWSER_DEVICE_SCALE_OPTIONS.iter().rev() {
        let id = format!("scale-{scale}");
        let mut entry = browser_overlay_item(&id, &format!("{}%", (scale * 100.0).round() as i64), "device-desktop");
        if let BrowserOverlayEntryData::Item {
            selected, disabled, ..
        } = &mut entry
        {
            *selected = Some(device.scale_mode == "fixed" && (device.requested_scale - scale).abs() < 0.001);
            *disabled = scale > device.max_display_scale + 0.001;
        }
        items.push(entry);
    }
    items
}

pub fn device_background_menu_items(background: &str, translate: &impl Fn(&str) -> String) -> Vec<BrowserOverlayEntryData> {
    [
        ("auto", "browser.device.backgroundAuto"),
        ("ffffff", "browser.device.backgroundLight"),
        ("1f1f1f", "browser.device.backgroundDark"),
    ]
    .into_iter()
    .map(|(id, key)| {
        let value = if id == "auto" { id.to_string() } else { format!("#{id}") };
        let mut entry = browser_overlay_item(id, &translate(key), "device-desktop");
        if let BrowserOverlayEntryData::Item { selected, .. } = &mut entry {
            *selected = Some(background == value);
        }
        entry
    })
    .collect()
}

impl Desktop {
    pub fn browser_device_host_rect(&mut self, cx: &mut Context<Self>) -> BrowserDeviceViewRect {
        let (x, y, width, height) = if self
            .browser_tabs
            .get(self.browser_active_tab)
            .and_then(|tab| tab.device.as_ref())
            .is_none()
        {
            if let Some(view) = self.browser_view.clone() {
                let bounds = view.read(cx).bounds();
                let rect = (
                    f32::from(bounds.origin.x) as f64,
                    f32::from(bounds.origin.y) as f64,
                    f32::from(bounds.size.width) as f64,
                    f32::from(bounds.size.height) as f64,
                );
                if rect.2 > 1.0 && rect.3 > 1.0 {
                    self.browser_host_bounds = (rect.2, rect.3);
                    rect
                } else {
                    let (w, h) = self.browser_host_bounds;
                    (0.0, 0.0, w, h)
                }
            } else {
                let (w, h) = self.browser_host_bounds;
                (0.0, 0.0, w, h)
            }
        } else {
            let (w, h) = self.browser_host_bounds;
            (0.0, 0.0, w, h)
        };
        BrowserDeviceViewRect { x, y, width, height }
    }

    pub fn browser_device_apply_request(&mut self, request: Value, cx: &mut Context<Self>) {
        let tab_id = self
            .browser_tabs
            .get(self.browser_active_tab)
            .map(|tab| tab.id.clone());
        if tab_id.is_none() {
            return;
        }
        let Some(request) = as_browser_device_mode_request(&request) else {
            return;
        };
        let host = self.browser_device_host_rect(cx);
        let next = if request.get("enabled").and_then(Value::as_bool) == Some(true) {
            next_device_state(host, &request)
        } else {
            None
        };
        if let Some(tab) = self.browser_tabs.get_mut(self.browser_active_tab) {
            tab.device = next.clone();
        }
        if let Some(device) = next {
            if device.profile_id == "responsive" {
                self.browser_device_last_responsive_width = device.width;
                self.browser_device_last_responsive_height = device.height;
                self.browser_device_last_responsive_orientation = device.orientation.clone();
            }
            self.browser_device_dims_pending =
                Some((device.width.to_string(), device.height.to_string()));
            self.browser_error = None;
        } else {
            self.browser_error = None;
        }
        cx.notify();
    }

    pub fn browser_device_toggle(&mut self, cx: &mut Context<Self>) {
        let has_device = self
            .browser_tabs
            .get(self.browser_active_tab)
            .and_then(|tab| tab.device.as_ref())
            .is_some();
        self.browser_device_apply_request(device_toggle_request(has_device), cx);
    }

    pub fn browser_device_commit_dimensions(&mut self, cx: &mut Context<Self>) {
        let width_raw = self.browser_device_width_in.read(cx).value().to_string();
        let height_raw = self.browser_device_height_in.read(cx).value().to_string();
        let device = self
            .browser_tabs
            .get(self.browser_active_tab)
            .and_then(|tab| tab.device.clone());
        let Some(device) = device else {
            return;
        };
        if device.profile_id != "responsive" {
            return;
        }
        let width = normalized_device_dimension(&width_raw, device.width);
        let height = normalized_device_dimension(&height_raw, device.height);
        let changed = width != device.width || height != device.height;
        self.browser_device_dims_pending =
            Some((width.to_string(), height.to_string()));
        if !changed {
            return;
        }
        if let Some(request) = device_dimensions_request(&device, width, height) {
            self.browser_device_apply_request(request, cx);
        }
    }

    pub fn browser_device_rotate(&mut self, cx: &mut Context<Self>) {
        let device = self
            .browser_tabs
            .get(self.browser_active_tab)
            .and_then(|tab| tab.device.clone());
        let Some(device) = device else {
            return;
        };
        let width_raw = self.browser_device_width_in.read(cx).value().to_string();
        let height_raw = self.browser_device_height_in.read(cx).value().to_string();
        let width = normalized_device_dimension(&width_raw, device.width);
        let height = normalized_device_dimension(&height_raw, device.height);
        let request = device_rotate_request(&device, width, height);
        self.browser_device_apply_request(request, cx);
    }

    pub fn browser_device_set_profile(&mut self, profile_id: &str, cx: &mut Context<Self>) {
        let Some(device) = self
            .browser_tabs
            .get(self.browser_active_tab)
            .and_then(|tab| tab.device.clone())
        else {
            return;
        };
        if let Some(request) = device_profile_request(
            &device,
            profile_id,
            self.browser_device_last_responsive_width,
            self.browser_device_last_responsive_height,
            &self.browser_device_last_responsive_orientation,
        ) {
            self.browser_device_apply_request(request, cx);
        }
    }

    pub fn browser_device_set_scale(&mut self, scale_mode: &str, scale: Option<f64>, cx: &mut Context<Self>) {
        let Some(device) = self
            .browser_tabs
            .get(self.browser_active_tab)
            .and_then(|tab| tab.device.clone())
        else {
            return;
        };
        let request = device_scale_request(&device, scale_mode, scale);
        self.browser_device_apply_request(request, cx);
    }

    pub fn browser_toggle_focus_emulation(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.browser_tabs.get_mut(self.browser_active_tab) else {
            return;
        };
        let enabled = !tab.emulate_focus;
        tab.emulate_focus = enabled;
        let view = tab.view.clone();
        if let Some(view) = view {
            let script = if enabled {
                "(function(){try{window.__kimiFocusEmulation=true;if(!window.__kimiOrigHasFocus){window.__kimiOrigHasFocus=document.hasFocus.bind(document);}document.hasFocus=function(){return true;};window.__kimiFocusEmuBlur=function(e){e.stopImmediatePropagation();};window.addEventListener('blur',window.__kimiFocusEmuBlur,true);window.dispatchEvent(new Event('focus'));}catch(e){}})()"
            } else {
                "(function(){try{window.__kimiFocusEmulation=false;if(window.__kimiOrigHasFocus){document.hasFocus=window.__kimiOrigHasFocus;}if(window.__kimiFocusEmuBlur){window.removeEventListener('blur',window.__kimiFocusEmuBlur,true);}}catch(e){}})()"
            };
            view.update(cx, |wv, _cx| {
                let _ = wv.raw().evaluate_script(script);
            });
        }
        cx.notify();
    }

    pub fn browser_device_set_background(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(value) = device_background_value(value) else {
            return;
        };
        self.browser_device_background = value;
        cx.notify();
    }

    pub fn browser_device_profile_menu_data(
        &self,
        anchor: (f32, f32, f32, f32),
    ) -> Option<BrowserOverlayMenuData> {
        let tab = self.browser_tabs.get(self.browser_active_tab)?;
        let device = tab.device.as_ref()?;
        let loc = self.locale();
        let translate = |key: &str| browser_t(loc, key);
        Some(BrowserOverlayMenuData {
            menu_id: format!("browser.device.profile.{}", tab.id),
            anchor,
            placement: "bottom-start".to_string(),
            offset: 4.0,
            width: 460.0,
            max_height: None,
            auto_width: false,
            preserve_focus: false,
            initial_focus_first: false,
            items: device_profile_menu_items(device, &translate),
            footer_start: None,
            query: String::new(),
        })
    }

    pub fn browser_device_scale_menu_data(
        &self,
        anchor: (f32, f32, f32, f32),
    ) -> Option<BrowserOverlayMenuData> {
        let tab = self.browser_tabs.get(self.browser_active_tab)?;
        let device = tab.device.as_ref()?;
        let loc = self.locale();
        let translate = |key: &str| browser_t(loc, key);
        Some(BrowserOverlayMenuData {
            menu_id: format!("browser.device.scale.{}", tab.id),
            anchor,
            placement: "bottom-start".to_string(),
            offset: 4.0,
            width: 200.0,
            max_height: None,
            auto_width: false,
            preserve_focus: false,
            initial_focus_first: false,
            items: device_scale_menu_items(device, &translate),
            footer_start: None,
            query: String::new(),
        })
    }

    pub fn browser_device_background_menu_data(
        &self,
        anchor: (f32, f32, f32, f32),
    ) -> Option<BrowserOverlayMenuData> {
        let tab = self.browser_tabs.get(self.browser_active_tab)?;
        let loc = self.locale();
        let translate = |key: &str| browser_t(loc, key);
        Some(BrowserOverlayMenuData {
            menu_id: format!("browser.device.background.{}", tab.id),
            anchor,
            placement: "bottom-start".to_string(),
            offset: 4.0,
            width: 180.0,
            max_height: None,
            auto_width: true,
            preserve_focus: false,
            initial_focus_first: false,
            items: device_background_menu_items(&self.browser_device_background, &translate),
            footer_start: None,
            query: String::new(),
        })
    }

    pub fn browser_device_menu_action(&mut self, menu_id: &str, item_id: &str, cx: &mut Context<Self>) -> bool {
        if menu_id.starts_with("browser.device.profile.") {
            if item_id == "responsive" || BROWSER_DEVICE_PROFILES.iter().any(|p| p.id == item_id) {
                self.browser_device_set_profile(item_id, cx);
            }
            return true;
        }
        if menu_id.starts_with("browser.device.scale.") {
            if item_id == "fit" {
                self.browser_device_set_scale("fit", None, cx);
            } else if let Some(scale) = item_id.strip_prefix("scale-").and_then(|s| s.parse::<f64>().ok()) {
                if BROWSER_DEVICE_SCALE_OPTIONS.iter().any(|option| (option - scale).abs() < f64::EPSILON) {
                    self.browser_device_set_scale("fixed", Some(scale), cx);
                }
            }
            return true;
        }
        if menu_id.starts_with("browser.device.background.") {
            let value = if item_id == "auto" { "auto".to_string() } else { format!("#{item_id}") };
            self.browser_device_set_background(&value, cx);
            return true;
        }
        false
    }

    pub fn browser_device_toolbar_el(&mut self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = self.browser_tabs.get(self.browser_active_tab)?;
        let device = tab.device.clone()?;
        let tab_id = tab.id.clone();
        let loc = self.locale();
        let label_key = crate::apps::desktop::src::renderer::lib::browserDeviceMenu::profile_label_key(&device.profile_id)
            .unwrap_or("browser.device.responsive");
        let profile_label = browser_t(loc, label_key);
        let scale_label = format!("{}%", (device.display_scale * 100.0).round() as i64);
        let button = |id: &'static str,
                      label: String,
                      cx: &mut Context<Self>,
                      on_click: Box<dyn Fn(&mut Desktop, &MouseDownEvent, &mut Window, &mut Context<Desktop>)>| {
            div()
                .id(id)
                .h(px(24.))
                .px(px(8.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .text_size(px(12.))
                .text_color(th.muted)
                .child(label)
                .child(div().text_size(px(10.)).child("▾"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev, window, cx| {
                        cx.stop_propagation();
                        on_click(this, ev, window, cx);
                    }),
                )
        };
        let mut bar = div()
            .id("browser-device-toolbar")
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .px(px(8.))
            .py(px(4.))
            .border_b(px(1.))
            .border_color(th.line)
            .bg(th.surface)
            .text_size(px(12.))
            .text_color(th.muted);
        bar = bar.child(div().text_color(th.text).child(browser_t(loc, "browser.device.dimensions")));
        {
            let tab_id_c = tab_id.clone();
            bar = bar.child(button(
                "browser-device-profile-btn",
                profile_label.to_string(),
                cx,
                Box::new(move |this, ev, window, cx| {
                    let pos = ev.position;
                    let anchor = (f32::from(pos.x), f32::from(pos.y) + 18.0, 1.0, 1.0);
                    let Some(data) = this.browser_device_profile_menu_data(anchor) else { return };
                    let _ = &tab_id_c;
                    this.browser_overlay_open_menu(data, window, cx);
                }),
            ));
        }
        bar = bar.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .w(px(64.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.line_strong)
                        .px(px(4.))
                        .child(Textarea::new(&self.browser_device_width_in).appearance(false).bordered(false).w_full()),
                )
                .child(div().child("×"))
                .child(
                    div()
                        .w(px(64.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.line_strong)
                        .px(px(4.))
                        .child(Textarea::new(&self.browser_device_height_in).appearance(false).bordered(false).w_full()),
                ),
        );
        bar = bar.child(
            div()
                .id("browser-device-rotate")
                .w(px(26.))
                .h(px(24.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .child("⟳")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        cx.stop_propagation();
                        this.browser_device_rotate(cx);
                    }),
                ),
        );
        {
            let label = browser_t(loc, "browser.device.background");
            bar = bar.child(button(
                "browser-device-background-btn",
                label,
                cx,
                Box::new(move |this, ev, window, cx| {
                    let pos = ev.position;
                    let anchor = (f32::from(pos.x), f32::from(pos.y) + 18.0, 1.0, 1.0);
                    let Some(data) = this.browser_device_background_menu_data(anchor) else { return };
                    this.browser_overlay_open_menu(data, window, cx);
                }),
            ));
        }
        bar = bar.child(div().w(px(16.)).h(px(16.)).rounded(px(3.)).border(px(1.)).border_color(th.line).bg(if self.browser_device_background == "auto" {
            th.bg
        } else {
            let bytes = self.browser_device_background.as_bytes();
            if bytes.len() == 7 {
                let rgb_value = u32::from_str_radix(&self.browser_device_background[1..7], 16).unwrap_or(0);
                Hsla::from(rgb(rgb_value))
            } else {
                th.bg
            }
        }));
        {
            bar = bar.child(button(
                "browser-device-scale-btn",
                scale_label,
                cx,
                Box::new(move |this, ev, window, cx| {
                    let pos = ev.position;
                    let anchor = (f32::from(pos.x), f32::from(pos.y) + 18.0, 1.0, 1.0);
                    let Some(data) = this.browser_device_scale_menu_data(anchor) else { return };
                    this.browser_overlay_open_menu(data, window, cx);
                }),
            ));
        }
        bar = bar.child(div().flex_1());
        bar = bar.child(
            div()
                .id("browser-device-close")
                .w(px(26.))
                .h(px(24.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .child("✕")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        cx.stop_propagation();
                        this.browser_device_apply_request(device_toggle_request(true), cx);
                    }),
                ),
        );
        Some(bar.into_any_element())
    }
}

/// `normalizeDeviceDimension`: parses and clamps a device viewport dimension string.
pub fn normalize_device_dimension(raw: &str, min: u32, max: u32) -> Option<u32> {
    let parsed = raw.trim().parse::<u32>().ok()?;
    Some(parsed.clamp(min, max))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::shared::browser_device::BrowserDeviceState;

    fn responsive() -> BrowserDeviceState {
        BrowserDeviceState {
            profile_id: "responsive".to_string(),
            orientation: "portrait".to_string(),
            width: 393,
            height: 852,
            device_scale_factor: 2.0,
            mobile: true,
            touch: true,
            scale_mode: "fit".to_string(),
            requested_scale: 1.0,
            display_scale: 0.5,
            max_display_scale: 0.5,
        }
    }

    #[core::prelude::v1::test]
    fn normalizes_dimensions_and_validates_backgrounds() {
        assert_eq!(normalized_device_dimension(" 420 ", 393), 420);
        assert_eq!(normalized_device_dimension("bad", 393), 393);
        assert_eq!(normalized_device_dimension("1", 393), 50);
        assert_eq!(normalized_device_dimension("20000", 393), 9999);
        assert_eq!(device_background_value("auto").as_deref(), Some("auto"));
        assert_eq!(device_background_value("#A1B2C3").as_deref(), Some("#a1b2c3"));
        assert!(device_background_value("#12345").is_none());
        assert!(device_background_value("blue").is_none());
    }

    #[core::prelude::v1::test]
    fn builds_toggle_profile_scale_rotate_and_dimension_requests() {
        let toggle_on = device_toggle_request(false);
        assert_eq!(toggle_on["enabled"], json!(true));
        assert_eq!(toggle_on["profileId"], json!("responsive"));
        assert_eq!(toggle_on["width"], json!(393));
        assert_eq!(toggle_on["height"], json!(852));
        assert_eq!(device_toggle_request(true), json!({ "enabled": false }));

        let device = responsive();
        let switched = device_profile_request(&device, "iphone-16", 393, 852, "portrait").unwrap();
        assert_eq!(switched["profileId"], json!("iphone-16"));
        assert_eq!(switched["orientation"], json!("portrait"));
        assert!(switched.get("width").is_none());

        let scaled = device_scale_request(&device, "fixed", Some(0.75));
        assert_eq!(scaled["scaleMode"], json!("fixed"));
        assert_eq!(scaled["scale"], json!(0.75));
        assert_eq!(scaled["width"], json!(393));

        let rotated = device_rotate_request(&device, 393, 852);
        assert_eq!(rotated["width"], json!(852));
        assert_eq!(rotated["height"], json!(393));
        assert_eq!(rotated["orientation"], json!("landscape"));

        let dimensions = device_dimensions_request(&device, 500, 400).unwrap();
        assert_eq!(dimensions["orientation"], json!("landscape"));
        assert_eq!(dimensions["width"], json!(500));
        assert_eq!(dimensions["height"], json!(400));

        let preset = BrowserDeviceState {
            profile_id: "desktop-1280".to_string(),
            orientation: "landscape".to_string(),
            width: 1280,
            height: 800,
            device_scale_factor: 1.0,
            mobile: false,
            touch: false,
            scale_mode: "fit".to_string(),
            requested_scale: 1.0,
            display_scale: 0.4,
            max_display_scale: 0.4,
        };
        assert!(device_dimensions_request(&preset, 500, 400).is_none());
        let landscape = device_rotate_request(&preset, 1280, 800);
        assert_eq!(landscape["orientation"], json!("portrait"));
        assert!(landscape.get("width").is_none());
    }

    #[core::prelude::v1::test]
    fn builds_profile_scale_and_background_menu_items() {
        let device = responsive();
        let tr = |key: &str| key.to_string();
        let profile = device_profile_menu_items(&device, &tr);
        assert!(profile.iter().any(|entry| matches!(entry, BrowserOverlayEntryData::Item { id, selected: Some(true), .. } if id == "responsive")));
        assert!(profile.iter().any(|entry| matches!(entry, BrowserOverlayEntryData::Section { id, .. } if id == "phones")));
        let scales = device_scale_menu_items(&device, &tr);
        assert!(matches!(&scales[0], BrowserOverlayEntryData::Item { id, selected: Some(true), .. } if id == "fit"));
        assert!(scales.iter().any(|entry| matches!(entry, BrowserOverlayEntryData::Item { id, disabled: true, .. } if id == "scale-1")));
        let backgrounds = device_background_menu_items("#ffffff", &tr);
        assert!(matches!(&backgrounds[1], BrowserOverlayEntryData::Item { id, selected: Some(true), .. } if id == "ffffff"));
    }
}

pub trait BrowserDeviceToolbarHost {
    fn device(&self) -> crate::apps::desktop::src::shared::browser_device::BrowserDeviceState;
    fn update_device_mode(&mut self, request: &Value) -> Result<(), String>;
    fn toggle_device_menu(&mut self);
    fn toggle_scale_menu(&mut self);
    fn dimensions_group_has_focus(&self) -> bool;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDeviceToolbarState {
    pub width_draft: String,
    pub height_draft: String,
    pub last_responsive_width: i64,
    pub last_responsive_height: i64,
    pub last_responsive_orientation: String,
    pub pending_updates: usize,
    pub latest_request: Option<Value>,
    pub syncing_drafts: bool,
    pub width_dirty: bool,
    pub height_dirty: bool,
    pub synced_profile_id: String,
}

impl BrowserDeviceToolbarState {
    pub fn normalized_dimension(value: &str, fallback: i64) -> i64 {
        normalized_device_dimension(value, fallback)
    }

    pub fn set_dimension_drafts(&mut self, width: i64, height: i64) {
        self.syncing_drafts = true;
        self.width_draft = width.to_string();
        self.height_draft = height.to_string();
        self.syncing_drafts = false;
    }

    pub fn sync_device_drafts(&mut self, host: &dyn BrowserDeviceToolbarHost) {
        if self.pending_updates > 0 {
            return;
        }
        let device = host.device();
        if self.synced_profile_id != device.profile_id {
            self.width_dirty = false;
            self.height_dirty = false;
        }
        self.synced_profile_id = device.profile_id.clone();
        self.syncing_drafts = true;
        if !self.width_dirty {
            self.width_draft = device.width.to_string();
        }
        if !self.height_dirty {
            self.height_draft = device.height.to_string();
        }
        self.syncing_drafts = false;
        if device.profile_id == "responsive" {
            self.last_responsive_width = device.width;
            self.last_responsive_height = device.height;
            self.last_responsive_orientation = device.orientation;
        }
    }

    pub fn current_profile_id(&self, host: &dyn BrowserDeviceToolbarHost) -> String {
        self.latest_request
            .as_ref()
            .and_then(|r| r.get("profileId"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| host.device().profile_id)
    }

    pub fn current_orientation(&self, host: &dyn BrowserDeviceToolbarHost) -> String {
        self.latest_request
            .as_ref()
            .and_then(|r| r.get("orientation"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| host.device().orientation)
    }

    pub fn current_scale_request(&self, host: &dyn BrowserDeviceToolbarHost) -> (String, Option<f64>) {
        if let Some(ref req) = self.latest_request {
            if req.get("scaleMode").and_then(Value::as_str) == Some("fit") {
                return ("fit".to_string(), None);
            }
            return (
                "fixed".to_string(),
                req.get("scale").and_then(Value::as_f64),
            );
        }
        let d = host.device();
        if d.scale_mode == "fit" {
            ("fit".to_string(), None)
        } else {
            ("fixed".to_string(), Some(d.requested_scale))
        }
    }

    pub fn profile_request(
        &self,
        host: &dyn BrowserDeviceToolbarHost,
        profile_id: &str,
        scale_override: Option<(&str, Option<f64>)>,
    ) -> Option<Value> {
        let device = host.device();
        let orientation = self.current_orientation(host);
        let changed = profile_id == "responsive" && self.last_responsive_orientation != orientation;
        let w = if changed { self.last_responsive_height } else { self.last_responsive_width };
        let h = if changed { self.last_responsive_width } else { self.last_responsive_height };
        let mut req = device_profile_request(&device, profile_id, w, h, &orientation)?;
        let (mode, scale) = match scale_override {
            Some((m, s)) => (m.to_string(), s),
            None => self.current_scale_request(host),
        };
        if let Some(obj) = req.as_object_mut() {
            obj.insert("scaleMode".to_string(), json!(mode));
            if let Some(s) = scale {
                obj.insert("scale".to_string(), json!(s));
            } else {
                obj.remove("scale");
            }
        }
        Some(req)
    }

    pub fn submit(&mut self, host: &mut dyn BrowserDeviceToolbarHost, request: Value) {
        self.pending_updates += 1;
        let enabled = request.get("enabled").and_then(Value::as_bool) == Some(true);
        self.latest_request = enabled.then(|| request.clone());
        if enabled && request.get("profileId").and_then(Value::as_str) == Some("responsive") {
            if let Some(w) = request.get("width").and_then(Value::as_i64) {
                self.last_responsive_width = w;
            }
            if let Some(h) = request.get("height").and_then(Value::as_i64) {
                self.last_responsive_height = h;
            }
            if let Some(o) = request.get("orientation").and_then(Value::as_str) {
                self.last_responsive_orientation = o.to_string();
            }
        }
        let _ = host.update_device_mode(&request);
        self.pending_updates = self.pending_updates.saturating_sub(1);
        if self.pending_updates == 0 {
            self.latest_request = None;
        }
        self.sync_device_drafts(host);
    }

    pub fn toggle_device_menu(&self, host: &mut dyn BrowserDeviceToolbarHost) {
        host.toggle_device_menu();
    }

    pub fn toggle_scale_menu(&self, host: &mut dyn BrowserDeviceToolbarHost) {
        host.toggle_scale_menu();
    }

    pub fn commit_dimensions(&mut self, host: &mut dyn BrowserDeviceToolbarHost) {
        if self.current_profile_id(host) != "responsive" {
            return;
        }
        let device = host.device();
        let width = Self::normalized_dimension(&self.width_draft, device.width);
        let height = Self::normalized_dimension(&self.height_draft, device.height);
        let orientation = if width <= height { "portrait" } else { "landscape" };
        let changed = self.width_dirty
            || self.height_dirty
            || width != device.width
            || height != device.height;
        self.set_dimension_drafts(width, height);
        self.width_dirty = false;
        self.height_dirty = false;
        if !changed {
            return;
        }
        self.last_responsive_width = width;
        self.last_responsive_height = height;
        self.last_responsive_orientation = orientation.to_string();
        if let Some(mut req) = self.profile_request(host, "responsive", None) {
            if let Some(obj) = req.as_object_mut() {
                obj.insert("orientation".to_string(), json!(orientation));
                obj.insert("width".to_string(), json!(width));
                obj.insert("height".to_string(), json!(height));
            }
            self.submit(host, req);
        }
    }

    pub fn on_dimension_blur(&mut self, host: &mut dyn BrowserDeviceToolbarHost) {
        if host.dimensions_group_has_focus() {
            return;
        }
        self.commit_dimensions(host);
    }

    pub fn rotate(&mut self, host: &mut dyn BrowserDeviceToolbarHost) {
        let orientation = if self.current_orientation(host) == "portrait" {
            "landscape"
        } else {
            "portrait"
        };
        let profile_id = self.current_profile_id(host);
        if profile_id == "responsive" {
            let device = host.device();
            let base_w = self
                .latest_request
                .as_ref()
                .and_then(|r| r.get("width").and_then(Value::as_i64))
                .unwrap_or(device.width);
            let base_h = self
                .latest_request
                .as_ref()
                .and_then(|r| r.get("height").and_then(Value::as_i64))
                .unwrap_or(device.height);
            let width = if self.height_dirty {
                Self::normalized_dimension(&self.height_draft, device.height)
            } else {
                base_h
            };
            let height = if self.width_dirty {
                Self::normalized_dimension(&self.width_draft, device.width)
            } else {
                base_w
            };
            let responsive_orientation = if width == height {
                if self.last_responsive_orientation == "portrait" {
                    "landscape"
                } else {
                    "portrait"
                }
            } else if width < height {
                "portrait"
            } else {
                "landscape"
            };
            self.set_dimension_drafts(width, height);
            self.width_dirty = false;
            self.height_dirty = false;
            self.last_responsive_width = width;
            self.last_responsive_height = height;
            self.last_responsive_orientation = responsive_orientation.to_string();
            if let Some(mut req) = self.profile_request(host, "responsive", None) {
                if let Some(obj) = req.as_object_mut() {
                    obj.insert("orientation".to_string(), json!(responsive_orientation));
                    obj.insert("width".to_string(), json!(width));
                    obj.insert("height".to_string(), json!(height));
                }
                self.submit(host, req);
            }
            return;
        }
        if let Some(mut req) = self.profile_request(host, &profile_id, None) {
            if let Some(obj) = req.as_object_mut() {
                obj.insert("orientation".to_string(), json!(orientation));
            }
            self.submit(host, req);
        }
    }
}
