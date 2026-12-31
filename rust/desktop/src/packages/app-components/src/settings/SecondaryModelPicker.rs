//! Port of `packages/app-components/src/settings/SecondaryModelPicker.vue` (646 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::prelude::*;
use crate::packages::app_ui::src::lib::select_menu::{
    compute_select_menu_layout, should_block_behind_scroll, SelectMenuAnchor, SelectMenuLayout,
};

pub const TS_SOURCE: &str = "packages/app-components/src/settings/SecondaryModelPicker.vue";
pub const TS_LINES: usize = 646;

pub const TS_FUNCTIONS: &[&str] = &[
    "isSelected",
    "isProviderIndeterminate",
    "isElementHidden",
    "clearFlash",
    "clearOutsideCloseCheck",
    "rejectClose",
    "positionMenu",
    "scrollActiveIntoView",
    "openMenu",
    "closeMenu",
    "discardAndClose",
    "toggleMenu",
    "activate",
    "moveActive",
    "onKeydown",
    "onDocumentPointerDown",
    "onMenuPointerDown",
    "onPointerSettled",
    "onFocusOut",
    "onDocumentScroll",
    "onWindowResize",
    "onWheelOrTouch",
    "disconnectOpenObservers",
    "checkHiddenWhileOpen",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[("SecondaryModelGroup", "type")];

pub const FOLLOW_ID: &str = "__follow_main__";
pub const PROVIDER_PREFIX: &str = "__provider_all__:";
pub const MENU_GAP: f64 = 4.0;
pub const VIEWPORT_MARGIN: f64 = 8.0;
pub const MIN_MENU_WIDTH: f64 = 268.0;
pub const FLASH_DURATION_MS: u64 = 450;

pub fn secondary_model_picker_el(label: &str, open: bool, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(if open { th.accent } else { th.line })
        .bg(th.surface)
        .px(px(10.))
        .py(px(5.))
        .text_size(px(12.))
        .text_color(th.text)
        .child(label.to_string())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecondaryModelOption {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecondaryModelGroup {
    pub provider: String,
    pub options: Vec<SecondaryModelOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Props {
    pub summary: String,
    pub placeholder: bool,
    pub prevent_close: bool,
    pub error: bool,
    pub follow_main: bool,
    pub selected: Vec<String>,
    pub all_providers: Vec<String>,
    pub groups: Vec<SecondaryModelGroup>,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            summary: String::new(),
            placeholder: false,
            prevent_close: false,
            error: false,
            follow_main: false,
            selected: Vec::new(),
            all_providers: Vec::new(),
            groups: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerEvent {
    OpenChange(bool),
    Discard,
    ToggleFollow,
    ToggleProvider(String),
    ToggleModel(String),
    FocusTrigger,
    ScrollActiveIntoView,
    RejectCloseAnimation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerActivate {
    ToggleFollow,
    ToggleProvider(String),
    ToggleModel(String),
}

pub fn is_option_selected(
    id: &str,
    follow_main: bool,
    selected: &HashSet<String>,
    all_providers: &HashSet<String>,
) -> bool {
    if id == FOLLOW_ID {
        follow_main
    } else if let Some(provider) = id.strip_prefix(PROVIDER_PREFIX) {
        all_providers.contains(provider)
    } else {
        selected.contains(id)
    }
}

pub fn is_provider_indeterminate(
    provider: &str,
    option_ids: &[String],
    selected: &HashSet<String>,
    all_providers: &HashSet<String>,
) -> bool {
    if all_providers.contains(provider) || option_ids.is_empty() {
        return false;
    }
    option_ids.iter().any(|id| selected.contains(id))
}

pub fn option_ids(groups: &[SecondaryModelGroup]) -> Vec<String> {
    let mut ids = vec![FOLLOW_ID.to_string()];
    for group in groups {
        if !group.provider.is_empty() {
            ids.push(format!("{PROVIDER_PREFIX}{}", group.provider));
        }
        for option in &group.options {
            ids.push(option.id.clone());
        }
    }
    ids
}

impl Props {
    pub fn selected_set(&self) -> HashSet<String> {
        self.selected.iter().cloned().collect()
    }

    pub fn all_provider_set(&self) -> HashSet<String> {
        self.all_providers.iter().cloned().collect()
    }

    pub fn option_ids(&self) -> Vec<String> {
        option_ids(&self.groups)
    }

    pub fn is_selected(&self, id: &str) -> bool {
        is_option_selected(
            id,
            self.follow_main,
            &self.selected_set(),
            &self.all_provider_set(),
        )
    }

    pub fn is_provider_indeterminate(&self, group: &SecondaryModelGroup) -> bool {
        is_provider_indeterminate(
            &group.provider,
            &group.options.iter().map(|option| option.id.clone()).collect::<Vec<_>>(),
            &self.selected_set(),
            &self.all_provider_set(),
        )
    }
}

pub fn is_element_hidden(
    element_present: bool,
    connected: bool,
    self_or_ancestor_hidden: bool,
    computed_display_none: bool,
) -> bool {
    !element_present || !connected || self_or_ancestor_hidden || computed_display_none
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickerKeyOutcome {
    pub prevented: bool,
    pub stop_propagation: bool,
    pub activate: Option<PickerActivate>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SecondaryModelPickerState {
    pub props: Props,
    pub open: bool,
    pub flashing: bool,
    pub flip_up: bool,
    pub menu_style: Vec<(String, String)>,
    pub active_index: usize,
    pub menu_id: String,
    pub gesture_in_menu: bool,
    pub outside_pointer_pending: bool,
    pub flash_deadline: Option<f64>,
    pub outside_close_check_pending: bool,
    pub listeners_attached: bool,
    pub trigger_resize_observer: bool,
    pub ancestor_mutation_observer: bool,
    pub events: Vec<PickerEvent>,
    pub exact_open_change_emits: Vec<bool>,
}

impl Default for SecondaryModelPickerState {
    fn default() -> Self {
        Self::new(Props::default(), "sm-picker")
    }
}

impl SecondaryModelPickerState {
    pub fn new(props: Props, menu_id: impl Into<String>) -> Self {
        Self {
            props,
            open: false,
            flashing: false,
            flip_up: false,
            menu_style: Vec::new(),
            active_index: 0,
            menu_id: menu_id.into(),
            gesture_in_menu: false,
            outside_pointer_pending: false,
            flash_deadline: None,
            outside_close_check_pending: false,
            listeners_attached: false,
            trigger_resize_observer: false,
            ancestor_mutation_observer: false,
            events: Vec::new(),
            exact_open_change_emits: Vec::new(),
        }
    }

    pub fn clear_flash(&mut self) {
        self.flash_deadline = None;
        self.flashing = false;
    }

    pub fn clear_outside_close_check(&mut self) {
        self.outside_pointer_pending = false;
        self.outside_close_check_pending = false;
    }

    pub fn reject_close(&mut self, now_ms: Option<f64>) {
        self.flashing = true;
        self.flash_deadline = now_ms.map(|now| now + FLASH_DURATION_MS as f64);
        self.events.push(PickerEvent::RejectCloseAnimation);
    }

    pub fn on_flash_timeout(&mut self) -> bool {
        if self.flash_deadline.is_none() && !self.flashing {
            return false;
        }
        self.clear_flash();
        true
    }

    pub fn position_menu(
        &mut self,
        anchor: SelectMenuAnchor,
        menu_height: f64,
        viewport_width: f64,
        viewport_height: f64,
    ) -> SelectMenuLayout {
        let layout = compute_select_menu_layout(
            anchor,
            menu_height,
            viewport_width,
            viewport_height,
            MENU_GAP,
            VIEWPORT_MARGIN,
            MIN_MENU_WIDTH,
        );
        self.flip_up = layout.flip_up;
        self.menu_style = layout.style.clone();
        layout
    }

    pub fn menu_style_value(&self, key: &str) -> Option<&str> {
        self.menu_style
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    pub fn scroll_active_into_view(&mut self) {
        self.events.push(PickerEvent::ScrollActiveIntoView);
    }

    fn emit_open_change(&mut self, open: bool) {
        self.exact_open_change_emits.push(open);
        self.events.push(PickerEvent::OpenChange(open));
    }

    fn disconnect_open_observers(&mut self) {
        self.trigger_resize_observer = false;
        self.ancestor_mutation_observer = false;
    }

    pub fn watch_open_change(&mut self, trigger_present: bool, root_present: bool) {
        let is_open = self.open;
        self.emit_open_change(is_open);
        self.disconnect_open_observers();
        if !is_open {
            return;
        }
        if trigger_present {
            self.trigger_resize_observer = true;
        }
        if root_present {
            self.ancestor_mutation_observer = true;
        }
    }

    pub fn open_menu(&mut self, trigger_present: bool, root_present: bool) -> bool {
        if self.open {
            return false;
        }
        self.open = true;
        let ids = self.props.option_ids();
        let first_selected = ids
            .iter()
            .position(|id| self.props.is_selected(id))
            .map(|index| index)
            .unwrap_or(0);
        self.active_index = first_selected;
        self.watch_open_change(trigger_present, root_present);
        true
    }

    pub fn close_menu(&mut self, restore_focus: bool, trigger_present: bool, root_present: bool) -> bool {
        if !self.open {
            return false;
        }
        self.clear_outside_close_check();
        self.clear_flash();
        self.open = false;
        if restore_focus && trigger_present {
            self.events.push(PickerEvent::FocusTrigger);
        }
        self.watch_open_change(trigger_present, root_present);
        true
    }

    pub fn discard_and_close(&mut self, restore_focus: bool, trigger_present: bool, root_present: bool) -> bool {
        if !self.open {
            return false;
        }
        let should_discard = self.props.prevent_close;
        self.close_menu(restore_focus, trigger_present, root_present);
        if should_discard {
            self.events.push(PickerEvent::Discard);
        }
        true
    }

    pub fn toggle_menu(&mut self, trigger_present: bool, root_present: bool) -> bool {
        if self.open {
            if self.props.prevent_close {
                self.reject_close(None);
                return false;
            }
            self.close_menu(false, trigger_present, root_present);
            return false;
        }
        self.open_menu(trigger_present, root_present);
        true
    }

    pub fn activate(&mut self, id: &str) -> PickerActivate {
        let ids = self.props.option_ids();
        if let Some(index) = ids.iter().position(|option| option == id) {
            self.active_index = index;
        }
        let activation = if id == FOLLOW_ID {
            PickerActivate::ToggleFollow
        } else if let Some(provider) = id.strip_prefix(PROVIDER_PREFIX) {
            PickerActivate::ToggleProvider(provider.to_string())
        } else {
            PickerActivate::ToggleModel(id.to_string())
        };
        match &activation {
            PickerActivate::ToggleFollow => self.events.push(PickerEvent::ToggleFollow),
            PickerActivate::ToggleProvider(provider) => {
                self.events.push(PickerEvent::ToggleProvider(provider.clone()))
            }
            PickerActivate::ToggleModel(alias) => {
                self.events.push(PickerEvent::ToggleModel(alias.clone()))
            }
        }
        activation
    }

    pub fn move_active(&mut self, delta: i32, option_count: usize) -> bool {
        if option_count == 0 {
            return false;
        }
        let count = option_count as i32;
        let next = (self.active_index as i32 + delta + count) % count;
        self.active_index = next as usize;
        self.scroll_active_into_view();
        true
    }

    pub fn on_keydown(
        &mut self,
        key: &str,
        trigger_present: bool,
        root_present: bool,
    ) -> PickerKeyOutcome {
        let ids = self.props.option_ids();
        if !self.open {
            if key == "Enter" || key == " " || key == "ArrowDown" {
                self.open_menu(trigger_present, root_present);
                return PickerKeyOutcome { prevented: true, stop_propagation: false, activate: None };
            }
            return PickerKeyOutcome::default();
        }
        if key == "ArrowDown" {
            self.move_active(1, ids.len());
            return PickerKeyOutcome { prevented: true, stop_propagation: false, activate: None };
        }
        if key == "ArrowUp" {
            self.move_active(-1, ids.len());
            return PickerKeyOutcome { prevented: true, stop_propagation: false, activate: None };
        }
        if key == "Home" || key == "End" {
            if !ids.is_empty() {
                self.active_index = if key == "Home" { 0 } else { ids.len() - 1 };
                self.scroll_active_into_view();
            }
            return PickerKeyOutcome { prevented: true, stop_propagation: false, activate: None };
        }
        if key == "Enter" || key == " " {
            let activation = ids
                .get(self.active_index)
                .map(|id| self.activate(id));
            return PickerKeyOutcome { prevented: true, stop_propagation: false, activate: activation };
        }
        if key == "Escape" {
            self.discard_and_close(true, trigger_present, root_present);
            return PickerKeyOutcome { prevented: true, stop_propagation: true, activate: None };
        }
        if key == "Tab" {
            if self.props.prevent_close {
                self.reject_close(None);
                return PickerKeyOutcome { prevented: true, stop_propagation: false, activate: None };
            }
            self.close_menu(false, trigger_present, root_present);
            return PickerKeyOutcome::default();
        }
        PickerKeyOutcome::default()
    }

    pub fn on_document_pointer_down(
        &mut self,
        inside_root_or_menu: bool,
        trigger_present: bool,
        root_present: bool,
    ) -> bool {
        if !self.open {
            return false;
        }
        if inside_root_or_menu {
            return false;
        }
        if self.props.prevent_close {
            self.outside_pointer_pending = true;
            return false;
        }
        self.close_menu(false, trigger_present, root_present);
        true
    }

    pub fn on_menu_pointer_down(&mut self) {
        self.gesture_in_menu = true;
    }

    pub fn on_pointer_settled(&mut self, trigger_present: bool) -> Option<bool> {
        let was_in_menu = self.gesture_in_menu;
        self.gesture_in_menu = false;
        if was_in_menu && self.open {
            if trigger_present {
                self.events.push(PickerEvent::FocusTrigger);
            }
            return Some(true);
        }
        if !self.outside_pointer_pending {
            return None;
        }
        self.outside_pointer_pending = false;
        if !self.open || !self.props.prevent_close {
            return Some(false);
        }
        self.outside_close_check_pending = true;
        Some(false)
    }

    pub fn resolve_outside_close_check(
        &mut self,
        root_hidden: bool,
        trigger_present: bool,
        root_present: bool,
    ) -> Option<bool> {
        if !self.outside_close_check_pending {
            return None;
        }
        self.outside_close_check_pending = false;
        if !self.open || !self.props.prevent_close {
            return None;
        }
        if root_hidden {
            self.discard_and_close(false, trigger_present, root_present);
            return Some(true);
        }
        self.reject_close(None);
        if trigger_present {
            self.events.push(PickerEvent::FocusTrigger);
        }
        Some(false)
    }

    pub fn on_focus_out(
        &mut self,
        related_inside: bool,
        active_inside: bool,
        trigger_present: bool,
        root_present: bool,
    ) -> bool {
        if self.gesture_in_menu || self.props.prevent_close || related_inside {
            return false;
        }
        if !self.open || self.gesture_in_menu || self.props.prevent_close {
            return false;
        }
        if active_inside {
            return false;
        }
        self.close_menu(false, trigger_present, root_present)
    }

    pub fn on_document_scroll(&mut self, target_inside_menu: bool) -> bool {
        if !self.open || target_inside_menu {
            return false;
        }
        true
    }

    pub fn on_window_resize(&self) -> bool {
        self.open
    }

    pub fn on_wheel_or_touch(&self, target_inside_menu: bool) -> bool {
        if !self.open {
            return false;
        }
        should_block_behind_scroll(true, true, target_inside_menu)
    }

    pub fn on_trigger_resize(&mut self, root_hidden: bool, trigger_present: bool, root_present: bool) -> Option<PickerEvent> {
        if !self.open {
            return None;
        }
        if root_hidden {
            self.discard_and_close(false, trigger_present, root_present);
            return self.events.last().cloned();
        }
        None
    }

    pub fn check_hidden_while_open(&mut self, root_hidden: bool, trigger_present: bool, root_present: bool) -> bool {
        if self.open && root_hidden {
            return self.discard_and_close(false, trigger_present, root_present);
        }
        false
    }

    pub fn on_prevent_close_change(&mut self, blocked: bool) {
        if !blocked {
            self.clear_outside_close_check();
            self.clear_flash();
        }
    }

    pub fn on_open_inputs_changed(&mut self) -> bool {
        self.open
    }

    pub fn on_mounted(&mut self) {
        self.listeners_attached = true;
    }

    pub fn on_before_unmount(&mut self) {
        if self.open {
            let should_discard = self.props.prevent_close;
            self.open = false;
            self.emit_open_change(false);
            if should_discard {
                self.events.push(PickerEvent::Discard);
            }
        }
    }

    pub fn on_unmounted(&mut self) {
        self.disconnect_open_observers();
        self.clear_outside_close_check();
        self.clear_flash();
        self.listeners_attached = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups() -> Vec<SecondaryModelGroup> {
        vec![
            SecondaryModelGroup {
                provider: "openai".into(),
                options: vec![
                    SecondaryModelOption { id: "gpt-4o".into(), label: "GPT-4o".into() },
                    SecondaryModelOption { id: "o3".into(), label: "o3".into() },
                ],
            },
            SecondaryModelGroup {
                provider: String::new(),
                options: vec![SecondaryModelOption { id: "custom".into(), label: "Custom".into() }],
            },
        ]
    }

    fn props() -> Props {
        Props {
            summary: "2 selected".into(),
            follow_main: false,
            selected: vec!["gpt-4o".into()],
            all_providers: vec!["moonshot".into()],
            groups: groups(),
            ..Props::default()
        }
    }

    fn state() -> SecondaryModelPickerState {
        SecondaryModelPickerState::new(props(), "sm-picker-test")
    }

    #[core::prelude::v1::test]
    fn computes_option_ids_and_selection_states() {
        let props = props();
        assert_eq!(props.option_ids(), vec![
            FOLLOW_ID.to_string(),
            format!("{PROVIDER_PREFIX}openai"),
            "gpt-4o".to_string(),
            "o3".to_string(),
            "custom".to_string(),
        ]);
        assert!(!props.is_selected(FOLLOW_ID));
        assert!(props.is_selected("gpt-4o"));
        assert!(!props.is_selected("o3"));
        assert!(props.is_selected(&format!("{PROVIDER_PREFIX}moonshot")));
        assert!(props.is_provider_indeterminate(&props.groups[0]));
        let mut selected = HashSet::new();
        selected.insert("gpt-4o".to_string());
        assert!(is_provider_indeterminate(
            "openai",
            &["gpt-4o".into(), "o3".into()],
            &selected,
            &HashSet::new()
        ));
        assert!(!is_provider_indeterminate("openai", &[], &selected, &HashSet::new()));
        assert!(is_element_hidden(false, true, false, false));
        assert!(is_element_hidden(true, false, false, false));
        assert!(is_element_hidden(true, true, true, false));
        assert!(is_element_hidden(true, true, false, true));
        assert!(!is_element_hidden(true, true, false, false));
    }

    #[core::prelude::v1::test]
    fn opens_positions_and_closes_menu_with_events() {
        let mut state = state();
        assert!(state.open_menu(true, true));
        assert!(state.open);
        assert_eq!(state.active_index, 2);
        assert_eq!(state.exact_open_change_emits, vec![true]);
        assert!(state.trigger_resize_observer && state.ancestor_mutation_observer);
        let layout = state.position_menu(
            SelectMenuAnchor { top: 100.0, bottom: 130.0, left: 10.0, width: 200.0 },
            200.0,
            600.0,
            400.0,
        );
        assert!(!layout.flip_up);
        assert_eq!(state.menu_style_value("width"), Some("268px"));
        assert_eq!(state.menu_style_value("left"), Some("10px"));
        assert_eq!(state.menu_style_value("top"), Some("134px"));
        assert!(!state.open_menu(true, true));
        assert!(state.close_menu(true, true, true));
        assert!(!state.open);
        assert!(state.events.contains(&PickerEvent::FocusTrigger));
        assert_eq!(state.events.last(), Some(&PickerEvent::OpenChange(false)));
        assert_eq!(state.exact_open_change_emits, vec![true, false]);
        assert!(!state.trigger_resize_observer && !state.ancestor_mutation_observer);
        assert!(!state.close_menu(false, true, true));
        assert!(!state.on_open_inputs_changed());
    }

    #[core::prelude::v1::test]
    fn toggle_prevent_close_flashes_or_discards() {
        let mut state = state();
        let mut p = props();
        p.prevent_close = true;
        state.props = p;
        state.open_menu(true, true);
        state.on_document_pointer_down(false, true, true);
        assert!(state.open);
        assert!(state.outside_pointer_pending);
        assert!(!state.toggle_menu(true, true));
        assert!(state.flashing);
        assert_eq!(state.events.last(), Some(&PickerEvent::RejectCloseAnimation));
        state.on_prevent_close_change(false);
        assert!(!state.flashing);
        assert!(!state.outside_pointer_pending);
        state.open_menu(true, true);
        state.props.prevent_close = true;
        assert!(state.discard_and_close(false, true, true));
        assert!(!state.open);
        assert!(state.events.contains(&PickerEvent::Discard));
    }

    #[core::prelude::v1::test]
    fn keyboard_navigation_activates_and_closes() {
        let mut state = state();
        let outcome = state.on_keydown("Enter", true, true);
        assert!(outcome.prevented);
        assert!(state.open);
        assert_eq!(state.active_index, 2);
        assert!(state.on_keydown("ArrowDown", true, true).prevented);
        assert_eq!(state.active_index, 3);
        assert!(state.on_keydown("ArrowUp", true, true).prevented);
        assert_eq!(state.active_index, 2);
        assert!(state.on_keydown("End", true, true).prevented);
        assert_eq!(state.active_index, 4);
        assert!(state.on_keydown("Home", true, true).prevented);
        assert_eq!(state.active_index, 0);
        let outcome = state.on_keydown(" ", true, true);
        assert_eq!(outcome.activate, Some(PickerActivate::ToggleFollow));
        assert!(state.on_keydown("ArrowDown", true, true).prevented);
        let outcome = state.on_keydown("Enter", true, true);
        assert_eq!(outcome.activate, Some(PickerActivate::ToggleProvider("openai".into())));
        state.move_active(1, 5);
        let outcome = state.on_keydown("Enter", true, true);
        assert_eq!(outcome.activate, Some(PickerActivate::ToggleModel("gpt-4o".into())));
        let escape = state.on_keydown("Escape", true, true);
        assert!(escape.prevented && escape.stop_propagation);
        assert!(!state.open);
        assert!(!state.events.contains(&PickerEvent::Discard));
        assert!(state.events.contains(&PickerEvent::ScrollActiveIntoView));
        assert_eq!(state.on_keydown("a", true, true), PickerKeyOutcome::default());
    }

    #[core::prelude::v1::test]
    fn pointer_focus_scroll_and_resize_handling() {
        let mut state = state();
        state.open_menu(true, true);
        state.on_menu_pointer_down();
        assert_eq!(state.on_pointer_settled(true), Some(true));
        assert!(state.events.contains(&PickerEvent::FocusTrigger));
        assert!(!state.on_document_pointer_down(true, true, true));
        assert!(state.on_document_pointer_down(false, true, true));
        assert!(!state.open);

        state.open_menu(true, true);
        state.on_menu_pointer_down();
        state.on_pointer_settled(true);
        assert!(!state.on_focus_out(true, false, true, true));
        assert!(!state.on_focus_out(false, true, true, true));
        assert!(state.on_focus_out(false, false, true, true));
        assert!(!state.open);

        state.open_menu(true, true);
        assert!(state.on_document_scroll(false));
        assert!(!state.on_document_scroll(true));
        assert!(state.on_window_resize());
        assert!(state.on_wheel_or_touch(false));
        assert!(!state.on_wheel_or_touch(true));
        assert_eq!(state.on_trigger_resize(false, true, true), None);
        assert!(state.check_hidden_while_open(true, true, true));
        assert!(!state.open);

        state.open_menu(true, true);
        state.on_before_unmount();
        assert!(!state.open);
        state.on_mounted();
        assert!(state.listeners_attached);
        state.on_unmounted();
        assert!(!state.listeners_attached);
    }

    #[core::prelude::v1::test]
    fn outside_close_check_discards_hidden_or_rejects_visible() {
        let mut state = state();
        state.props.prevent_close = true;
        state.open_menu(true, true);
        state.on_document_pointer_down(false, true, true);
        assert_eq!(state.on_pointer_settled(true), Some(false));
        assert!(state.outside_close_check_pending);
        assert_eq!(state.resolve_outside_close_check(true, true, true), Some(true));
        assert!(!state.open);
        assert!(state.events.contains(&PickerEvent::Discard));

        state.events.clear();
        state.open_menu(true, true);
        state.outside_pointer_pending = true;
        state.outside_close_check_pending = true;
        assert_eq!(state.resolve_outside_close_check(false, true, true), Some(false));
        assert!(state.open);
        assert!(state.flashing);
        assert!(state.events.contains(&PickerEvent::FocusTrigger));
        assert_eq!(state.on_trigger_resize(true, true, true), Some(PickerEvent::Discard));
    }
}
