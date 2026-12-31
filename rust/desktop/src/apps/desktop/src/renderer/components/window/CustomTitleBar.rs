//! Port of `apps/desktop/src/renderer/components/window/CustomTitleBar.vue` (286 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/window/CustomTitleBar.vue";
pub const TS_LINES: usize = 286;
pub const TITLEBAR_MENUS: &[&str] = &["file", "edit", "view", "help"];

pub const TS_FUNCTIONS: &[&str] = &[
    "menuForAltKey",
    "nextMenuId",
    "handleMenuKeydown",
    "handleWindowKeydown",
    "sidebarToggleLabelKey",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[("MenuId", "type")];

pub type MenuId = &'static str;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sidebarCollapsed: bool,
    pub fullscreen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TitlebarKeyAction {
    RestoreFocus,
    FocusMenu(&'static str),
    PopupMenu(&'static str),
    PreventDefaultOnly,
    None,
}

pub fn sidebar_toggle_label_key(sidebar_collapsed: bool) -> &'static str {
    if sidebar_collapsed {
        "sidebar.expandSidebar"
    } else {
        "sidebar.collapseSidebar"
    }
}

pub fn menu_for_alt_key(key: &str) -> Option<&'static str> {
    match key.to_ascii_lowercase().as_str() {
        "f" => Some("file"),
        "e" => Some("edit"),
        "v" => Some("view"),
        "h" => Some("help"),
        _ => None,
    }
}

pub fn next_menu_id(current: &str, delta: isize) -> Option<&'static str> {
    let idx = TITLEBAR_MENUS.iter().position(|m| *m == current)? as isize;
    let len = TITLEBAR_MENUS.len() as isize;
    let next = (idx + delta).rem_euclid(len) as usize;
    Some(TITLEBAR_MENUS[next])
}

pub fn handle_menu_keydown(current_id: &str, key: &str) -> TitlebarKeyAction {
    match key {
        "Escape" => TitlebarKeyAction::RestoreFocus,
        "ArrowLeft" => next_menu_id(current_id, -1)
            .map(TitlebarKeyAction::FocusMenu)
            .unwrap_or(TitlebarKeyAction::None),
        "ArrowRight" => next_menu_id(current_id, 1)
            .map(TitlebarKeyAction::FocusMenu)
            .unwrap_or(TitlebarKeyAction::None),
        "ArrowDown" | "Enter" | " " => TITLEBAR_MENUS
            .iter()
            .copied()
            .find(|m| *m == current_id)
            .map(TitlebarKeyAction::PopupMenu)
            .unwrap_or(TitlebarKeyAction::None),
        _ => TitlebarKeyAction::None,
    }
}

pub fn handle_window_keydown(
    key: &str,
    alt_key: bool,
    ctrl_key: bool,
    meta_key: bool,
    shift_key: bool,
    default_prevented: bool,
    in_menu_access: bool,
) -> TitlebarKeyAction {
    if default_prevented {
        return TitlebarKeyAction::None;
    }
    if key == "Alt" {
        return if !ctrl_key && !meta_key && !shift_key {
            TitlebarKeyAction::PreventDefaultOnly
        } else {
            TitlebarKeyAction::None
        };
    }
    if key == "Escape" && in_menu_access {
        return TitlebarKeyAction::RestoreFocus;
    }
    if !alt_key || ctrl_key || meta_key || shift_key {
        return TitlebarKeyAction::None;
    }
    menu_for_alt_key(key)
        .map(TitlebarKeyAction::PopupMenu)
        .unwrap_or(TitlebarKeyAction::None)
}

#[derive(Clone, Debug, Default)]
pub struct CustomTitleBarState {
    pub open_menu: Option<&'static str>,
    pub popup_request: u64,
    pub menu_access_active: bool,
    pub menu_access_origin_id: Option<String>,
    pub focused_trigger: Option<&'static str>,
    pub triggers: std::collections::BTreeMap<&'static str, String>,
    pub standalone_alt_armed: bool,
}

impl CustomTitleBarState {
    pub fn begin_popup(&mut self, id: &'static str) -> u64 {
        self.popup_request += 1;
        self.open_menu = Some(id);
        self.popup_request
    }

    pub fn finish_popup(&mut self, request: u64) {
        if request == self.popup_request {
            self.open_menu = None;
        }
    }

    pub fn should_switch_on_hover(&self, id: &'static str) -> bool {
        self.open_menu.is_some() && self.open_menu != Some(id)
    }

    pub fn set_trigger(&mut self, id: &'static str, element_id: String) {
        self.triggers.insert(id, element_id);
    }

    pub fn is_menu_trigger(&self, element_id: &str) -> bool {
        self.triggers.values().any(|id| id == element_id)
    }

    pub fn remember_menu_access_origin(&mut self, element_id: Option<&str>) {
        if let Some(id) = element_id {
            if !self.is_menu_trigger(id) {
                self.menu_access_origin_id = Some(id.to_string());
                self.menu_access_active = true;
            }
        }
    }

    pub fn restore_menu_access_origin(&mut self) -> Option<String> {
        self.menu_access_active = false;
        self.focused_trigger = None;
        self.menu_access_origin_id.take()
    }

    pub fn on_trigger_focus(&mut self, related_target_id: Option<&str>, id: &'static str) {
        self.focused_trigger = Some(id);
        self.remember_menu_access_origin(related_target_id);
    }

    pub fn on_menu_focusout(&mut self, related_target_id: Option<&str>) {
        let stays_in_menu = related_target_id.is_some_and(|id| self.is_menu_trigger(id));
        if !stays_in_menu {
            self.menu_access_origin_id = None;
            self.menu_access_active = false;
            self.focused_trigger = None;
        }
    }

    pub fn popup(
        &mut self,
        id: &'static str,
        x: f64,
        y: f64,
        mut open_native: impl FnMut(&'static str, f64, f64) -> bool,
    ) -> bool {
        let request = self.begin_popup(id);
        let opened = open_native(id, x, y);
        self.finish_popup(request);
        opened
    }

    pub fn on_keydown(&mut self, id: &'static str, key: &str) -> TitlebarKeyAction {
        let action = handle_menu_keydown(id, key);
        match action {
            TitlebarKeyAction::RestoreFocus => {
                let _ = self.restore_menu_access_origin();
            }
            TitlebarKeyAction::FocusMenu(next) => {
                self.focused_trigger = Some(next);
            }
            TitlebarKeyAction::PopupMenu(_) => {
                let _ = self.restore_menu_access_origin();
            }
            _ => {}
        }
        action
    }

    pub fn on_window_keydown(
        &mut self,
        key: &str,
        alt_key: bool,
        ctrl_key: bool,
        meta_key: bool,
        shift_key: bool,
        default_prevented: bool,
    ) -> TitlebarKeyAction {
        if key == "Alt" && !ctrl_key && !meta_key && !shift_key && !default_prevented {
            self.standalone_alt_armed = true;
        } else {
            self.standalone_alt_armed = false;
        }
        let in_menu_access = self.menu_access_origin_id.is_some() || self.focused_trigger.is_some();
        let action = handle_window_keydown(key, alt_key, ctrl_key, meta_key, shift_key, default_prevented, in_menu_access);
        if matches!(action, TitlebarKeyAction::RestoreFocus | TitlebarKeyAction::PopupMenu(_)) {
            let _ = self.restore_menu_access_origin();
        }
        action
    }

    pub fn on_window_keyup(
        &mut self,
        key: &str,
        active_element_id: Option<&str>,
        ctrl_key: bool,
        meta_key: bool,
        shift_key: bool,
        default_prevented: bool,
    ) -> TitlebarKeyAction {
        let enter_menu_access = self.standalone_alt_armed && key == "Alt";
        self.standalone_alt_armed = false;
        if !enter_menu_access || default_prevented || ctrl_key || meta_key || shift_key {
            return TitlebarKeyAction::None;
        }
        let in_menu = self.menu_access_origin_id.is_some()
            || active_element_id.is_some_and(|id| self.is_menu_trigger(id));
        if in_menu {
            let _ = self.restore_menu_access_origin();
            TitlebarKeyAction::RestoreFocus
        } else {
            self.remember_menu_access_origin(active_element_id);
            self.focused_trigger = Some("file");
            TitlebarKeyAction::FocusMenu("file")
        }
    }
}

pub fn custom_title_bar_el(props: &Props, state: &CustomTitleBarState) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    div()
        .h(px(36.0))
        .px(px(10.0))
        .border_b_1()
        .border_color(th.line)
        .bg(th.sidebar_bg)
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .text_xs()
                .text_color(th.muted)
                .child(sidebar_toggle_label_key(props.sidebarCollapsed)),
        )
        .children(TITLEBAR_MENUS.iter().map(|menu| {
            let active = state.open_menu == Some(*menu);
            div()
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .bg(if active { th.surface } else { th.sidebar_bg })
                .text_xs()
                .text_color(th.text)
                .child(*menu)
        }))
        .into_any_element()
}

fn bridge() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn handles_menubar_navigation_alt_mnemonics_and_popup_requests() {
        assert_eq!(sidebar_toggle_label_key(true), "sidebar.expandSidebar");
        assert_eq!(sidebar_toggle_label_key(false), "sidebar.collapseSidebar");
        assert_eq!(handle_menu_keydown("file", "ArrowLeft"), TitlebarKeyAction::FocusMenu("help"));
        assert_eq!(handle_menu_keydown("help", "ArrowRight"), TitlebarKeyAction::FocusMenu("file"));
        assert_eq!(handle_menu_keydown("edit", "Enter"), TitlebarKeyAction::PopupMenu("edit"));
        assert_eq!(handle_menu_keydown("edit", "Escape"), TitlebarKeyAction::RestoreFocus);

        assert_eq!(handle_window_keydown("f", true, false, false, false, false, false), TitlebarKeyAction::PopupMenu("file"));
        assert_eq!(handle_window_keydown("H", true, false, false, false, false, false), TitlebarKeyAction::PopupMenu("help"));
        assert_eq!(handle_window_keydown("f", true, true, false, false, false, false), TitlebarKeyAction::None);
        assert_eq!(handle_window_keydown("Escape", false, false, false, false, false, true), TitlebarKeyAction::RestoreFocus);
        assert_eq!(handle_window_keydown("Alt", false, false, false, false, false, false), TitlebarKeyAction::PreventDefaultOnly);

        let mut state = CustomTitleBarState::default();
        let r1 = state.begin_popup("file");
        assert!(state.should_switch_on_hover("edit"));
        let r2 = state.begin_popup("edit");
        state.finish_popup(r1);
        assert_eq!(state.open_menu, Some("edit"));
        state.finish_popup(r2);
        assert_eq!(state.open_menu, None);
    }
}
