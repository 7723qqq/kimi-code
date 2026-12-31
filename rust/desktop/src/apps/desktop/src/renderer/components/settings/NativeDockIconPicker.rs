use crate::prelude::*;
use super::dock_icon_picker::{dock_icon_next_value, DOCK_ICON_OPTIONS};
use super::settings_host::SettingsAction;

#[derive(IntoElement)]
pub struct NativeDockIconPicker {
    pub owner: WeakEntity<Desktop>,
    pub value: String,
    pub locale: Locale,
}

impl RenderOnce for NativeDockIconPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state("settings-dock-icon-focus", cx, |_, cx| {
            DOCK_ICON_OPTIONS.into_iter().map(|(value, _)| (value.to_string(), cx.focus_handle()))
                .collect::<std::collections::BTreeMap<_, _>>()
        });
        let th = theme();
        let mut row = div().id("settings-dock-icon-picker").role(Role::RadioGroup)
            .aria_label(t(self.locale, "settings.appIcon").to_string())
            .flex().gap(px(2.)).p(px(2.)).rounded(px(8.)).border_1().border_color(th.line).bg(th.sunken);
        for (index, (value, label)) in DOCK_ICON_OPTIONS.into_iter().enumerate() {
            let active = self.value == value;
            let handle = focus.read(cx)[value].clone();
            let owner = self.owner.clone();
            let key_owner = self.owner.clone();
            let current = self.value.clone();
            let key_focus = focus.downgrade();
            row = row.child(div().id(("settings-dock-icon", index)).role(Role::RadioButton)
                .aria_label(t(self.locale, label).to_string())
                .aria_toggled(if active { gpui_kit::accesskit::Toggled::True } else { gpui_kit::accesskit::Toggled::False })
                .track_focus(&handle).tab_index(0).tab_stop(active)
                .min_w(px(64.)).px(px(8.)).py(px(6.)).rounded(px(6.))
                .flex().flex_col().items_center().gap(px(4.)).cursor_pointer()
                .when(active, |item| item.bg(th.bg).text_color(th.text))
                .when(!active, |item| item.text_color(th.muted))
                .hover(|item| item.bg(th.hover))
                .focus_visible(|item| item.border_1().border_color(th.focus_line))
                .child(crate::apps::desktop::src::renderer::components::onboarding::brand_logo::brand_logo_el(
                    if value == "dark" { "dock-dark-logo" } else { "dock-light-logo" }, 31., value == "dark", th,
                ))
                .child(div().text_size(px(11.)).child(t(self.locale, label).to_string()))
                .child(crate::packages::app_ui::src::components::ui::Dialog::NativeFocusRegistration::new(
                    "dock-icon-focus", &handle, active,
                ))
                .on_click(move |_, window, cx| {
                    window.focus(&handle, cx);
                    if !active {
                        let _ = owner.update(cx, |desktop, cx| desktop.settings_controller_action(SettingsAction::DockIcon(value.into()), cx));
                    }
                })
                .on_key_down(move |event, window, cx| {
                    if event.is_held || event.keystroke.modifiers.control || event.keystroke.modifiers.platform || event.keystroke.modifiers.alt { return; }
                    if matches!(event.keystroke.key.as_str(), "enter" | "space" | " ") {
                        if !active { let _ = key_owner.update(cx, |desktop, cx| desktop.settings_controller_action(SettingsAction::DockIcon(value.into()), cx)); }
                        window.prevent_default(); cx.stop_propagation(); return;
                    }
                    let key = match event.keystroke.key.as_str() {
                        "right" | "arrowright" => "ArrowRight",
                        "left" | "arrowleft" => "ArrowLeft",
                        "up" | "arrowup" => "ArrowUp",
                        "down" | "arrowdown" => "ArrowDown",
                        "home" => "Home",
                        "end" => "End",
                        _ => return,
                    };
                    let Some(next) = dock_icon_next_value(&current, key) else { return; };
                    if next != current {
                        let _ = key_owner.update(cx, |desktop, cx| desktop.settings_controller_action(SettingsAction::DockIcon(next.into()), cx));
                    }
                    if let Some(target) = key_focus.update(cx, |focus, _| focus.get(next).cloned()).ok().flatten() {
                        window.focus(&target, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }));
        }
        row
    }
}
