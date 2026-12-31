//! Port of `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayZoomItem.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayZoomItem.vue";
pub const TS_LINES: usize = 108;

pub const TS_FUNCTIONS: &[&str] = &["zoomItemParts", "zoomItemAction"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("ZoomMenuItem", "type")];

pub type ZoomMenuItem = Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub item: ZoomMenuItem,
    pub showIconGutter: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ZoomItemParts {
    pub label: String,
    pub icon: String,
    pub value: String,
    pub decrease_action: String,
    pub decrease_label: String,
    pub decrease_disabled: bool,
    pub increase_action: String,
    pub increase_label: String,
    pub increase_disabled: bool,
    pub reset_action: String,
    pub reset_label: String,
    pub reset_disabled: bool,
}

impl ZoomItemParts {
    pub fn from_value(item: &Value) -> Option<Self> {
        let object = item.as_object()?;
        let read = |key: &str| object.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        Some(Self {
            label: read("label"),
            icon: read("icon"),
            value: read("value"),
            decrease_action: read("decreaseAction"),
            decrease_label: read("decreaseLabel"),
            decrease_disabled: object.get("decreaseDisabled").and_then(Value::as_bool).unwrap_or(false),
            increase_action: read("increaseAction"),
            increase_label: read("increaseLabel"),
            increase_disabled: object.get("increaseDisabled").and_then(Value::as_bool).unwrap_or(false),
            reset_action: read("resetAction"),
            reset_label: read("resetLabel"),
            reset_disabled: object.get("resetDisabled").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    pub fn action_id(&self, action: &str) -> Option<String> {
        let value = match action {
            "decrease" if !self.decrease_disabled => self.decrease_action.clone(),
            "increase" if !self.increase_disabled => self.increase_action.clone(),
            "reset" if !self.reset_disabled => self.reset_action.clone(),
            _ => return None,
        };
        if value.is_empty() { None } else { Some(value) }
    }
}

pub fn browser_overlay_zoom_item_el(
    th: Theme,
    item: &Value,
    show_icon_gutter: bool,
    cx: &mut Context<Desktop>,
) -> AnyElement {
    let Some(parts) = ZoomItemParts::from_value(item) else {
        return div().into_any_element();
    };
    let mut row = div()
        .id("browser-overlay-zoom-item")
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px(px(12.))
        .py(px(4.))
        .min_h(px(36.))
        .text_size(px(13.))
        .text_color(th.text);
    if show_icon_gutter && !parts.icon.is_empty() {
        row = row.child(
            div()
                .w(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(crate::apps::desktop::src::shared::browser_overlay::browser_overlay_icon_glyph(&parts.icon).to_string()),
        );
    }
    row = row.child(div().flex_1().min_w_0().truncate().child(parts.label.clone()));
    let mk_button = |id: &'static str,
                     label: &str,
                     action: String,
                     disabled: bool,
                     glyph: &'static str,
                     cx: &mut Context<Desktop>| {
        div()
            .id(id)
            .w(px(26.))
            .h(px(26.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .when(!disabled, |d| d.cursor_pointer().hover(|h| h.bg(th.hover)))
            .when(disabled, |d| d.opacity(0.4))
            .text_size(px(14.))
            .text_color(th.muted)
            .child(glyph)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _w, cx| {
                    cx.stop_propagation();
                    if disabled {
                        return;
                    }
                    let menu_id = match browser_overlay_current() {
                        Some((_, BrowserOverlayConfigData::Menu { menu_id, .. })) => menu_id,
                        _ => return,
                    };
                    this.browser_overlay_menu_item(&menu_id, &action, cx);
                }),
            )
            .into_any_element()
    };
    let dec = parts.action_id("decrease").unwrap_or_default();
    let inc = parts.action_id("increase").unwrap_or_default();
    let rst = parts.action_id("reset").unwrap_or_default();
    row = row
        .child(mk_button(
            "browser-overlay-zoom-dec",
            &parts.decrease_label,
            dec,
            parts.decrease_disabled,
            "−",
            cx,
        ))
        .child(div().min_w(px(48.)).text_size(px(13.)).text_color(th.text).child(parts.value.clone()))
        .child(mk_button(
            "browser-overlay-zoom-inc",
            &parts.increase_label,
            inc,
            parts.increase_disabled,
            "+",
            cx,
        ))
        .child(mk_button(
            "browser-overlay-zoom-reset",
            &parts.reset_label,
            rst,
            parts.reset_disabled,
            "⟳",
            cx,
        ));
    row.into_any_element()
}

pub fn zoom_item_action(action: &str) -> Option<&'static str> {
    match action {
        "zoom-in" | "in" | "increase" => Some("increase"),
        "zoom-out" | "out" | "decrease" => Some("decrease"),
        "zoom-reset" | "reset" => Some("reset"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_zoom_item_and_blocks_disabled_actions() {
        let item = json!({
            "label": "Zoom", "icon": "zoom-scan", "value": "100%",
            "decreaseAction": "zoom-out", "decreaseLabel": "Out", "decreaseDisabled": false,
            "increaseAction": "zoom-in", "increaseLabel": "In", "increaseDisabled": true,
            "resetAction": "zoom-reset", "resetLabel": "Reset", "resetDisabled": true
        });
        let parts = ZoomItemParts::from_value(&item).unwrap();
        assert_eq!(parts.label, "Zoom");
        assert_eq!(parts.action_id("decrease").as_deref(), Some("zoom-out"));
        assert_eq!(parts.action_id("increase"), None);
        assert_eq!(parts.action_id("reset"), None);
        assert!(ZoomItemParts::from_value(&json!(null)).is_none());
    }
}
