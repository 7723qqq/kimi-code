//! Port of `packages/app-components/src/settings/SingleModelEffortPicker.vue` (691 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

use crate::packages::app_components::src::settings::SecondaryModelPicker::{
    SecondaryModelGroup, SecondaryModelOption,
};
use crate::packages::app_core::src::api::types::AppProvider;
use crate::packages::app_core::src::lib::model_display::provider_display_name;
use crate::packages::app_core::src::lib::model_thinking::{
    effort_label, segments_for, ModelThinkingInfo,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/SingleModelEffortPicker.vue";
pub const TS_LINES: usize = 691;

pub fn single_model_effort_picker_el(label: &str, effort: &str, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .px(px(10.))
        .py(px(5.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .text_size(px(12.))
        .child(div().text_color(th.text).child(label.to_string()))
        .child(div().text_size(px(11.)).text_color(th.faint).child(effort.to_string()))
}

pub const TS_FUNCTIONS: &[&str] = &[
    "isSelectedFamily",
    "matchesQuery",
    "isEffortSelected",
    "effortScrollTarget",
    "setModelRowRef",
    "cancelHoverClose",
    "scheduleHoverClose",
    "activateModel",
    "positionMenu",
    "positionFlyout",
    "openFlyout",
    "closeFlyout",
    "openMenu",
    "selectProviderTab",
    "onSearchKeydown",
    "closeMenu",
    "toggleMenu",
    "selectEffort",
    "selectFollowDefault",
    "hoverFollowDefault",
    "scrollActiveIntoView",
    "moveModel",
    "moveEffort",
    "onKeydown",
    "onDocumentPointerDown",
    "onDocumentScroll",
    "onWindowResize",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[("SecondaryModelGroup", "type")];

pub const FOLLOW_DEFAULT_MODEL_ID: &str = "";
pub const ALL_PROVIDERS: &str = "__all__";
pub const FLYOUT_WIDTH: f64 = 188.0;
pub const HOVER_CLOSE_DELAY: u64 = 250;
pub const VIEWPORT_MARGIN: f64 = 8.0;

pub fn matches_filter(label: &str, id: &str, provider_label: &str, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    format!("{label} {id} {provider_label}")
        .to_lowercase()
        .contains(&needle)
}

pub trait SingleModelEffortPickerHost {
    fn providers(&self) -> Vec<AppProvider>;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopSingleModelEffortPickerHost {
    pub list: Vec<AppProvider>,
}

impl SingleModelEffortPickerHost for DesktopSingleModelEffortPickerHost {
    fn providers(&self) -> Vec<AppProvider> { self.list.clone() }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SingleModelEffortPickerProps {
    pub model_value: String,
    pub effort: String,
    pub groups: Vec<SecondaryModelGroup>,
    pub model_info_by_id: HashMap<String, ModelThinkingInfo>,
    pub empty_label: String,
    pub aria_label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerEffortSelection {
    Select {
        model: Option<String>,
        effort: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerFocusColumn {
    Models,
    Efforts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlyoutDirection {
    Right,
    Left,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PickerMenuStyle {
    pub right: f64,
    pub top: Option<f64>,
    pub bottom: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PickerTriggerRect {
    pub top: f64,
    pub bottom: f64,
    pub right: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PickerRect {
    pub top: f64,
    pub left: f64,
    pub right: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SingleModelEffortPickerState {
    pub props: SingleModelEffortPickerProps,
    pub open: bool,
    pub flip_up: bool,
    pub menu_style: PickerMenuStyle,
    pub menu_id: String,
    pub active_provider: String,
    pub search_query: String,
    pub active_model_id: String,
    pub flyout_for: Option<String>,
    pub flyout_dir: FlyoutDirection,
    pub flyout_top: f64,
    pub focus_column: PickerFocusColumn,
    pub active_model_index: usize,
    pub active_effort_index: usize,
    pub hover_close_at: Option<f64>,
    pub row_refs: HashSet<String>,
    pub pending_position_menu: bool,
    pub pending_position_flyout: bool,
    pub pending_focus_trigger: bool,
    pub pending_scroll_active: bool,
    pub disposed: bool,
    pub events: Vec<PickerEffortSelection>,
}

impl Default for SingleModelEffortPickerState {
    fn default() -> Self {
        Self::new(SingleModelEffortPickerProps::default())
    }
}

impl SingleModelEffortPickerState {
    pub fn new(props: SingleModelEffortPickerProps) -> Self {
        Self {
            props,
            open: false,
            flip_up: false,
            menu_style: PickerMenuStyle::default(),
            menu_id: "sm-picker".to_string(),
            active_provider: ALL_PROVIDERS.to_string(),
            search_query: String::new(),
            active_model_id: String::new(),
            flyout_for: None,
            flyout_dir: FlyoutDirection::Right,
            flyout_top: 0.0,
            focus_column: PickerFocusColumn::Models,
            active_model_index: 0,
            active_effort_index: 0,
            hover_close_at: None,
            row_refs: HashSet::new(),
            pending_position_menu: false,
            pending_position_flyout: false,
            pending_focus_trigger: false,
            pending_scroll_active: false,
            disposed: false,
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, props: SingleModelEffortPickerProps) {
        self.props = props;
    }

    pub fn flat_models(&self) -> Vec<SecondaryModelOption> {
        self.props
            .groups
            .iter()
            .flat_map(|group| group.options.iter().cloned())
            .collect()
    }

    pub fn provider_label(
        &self,
        host: &dyn SingleModelEffortPickerHost,
        locale: Locale,
        provider: &str,
    ) -> String {
        let providers = host.providers();
        provider_display_name(
            provider,
            &|key| t(locale, key).to_string(),
            Some(&providers),
        )
    }

    pub fn provider_tabs(
        &self,
        host: &dyn SingleModelEffortPickerHost,
        locale: Locale,
    ) -> Vec<(String, String)> {
        let mut tabs = vec![(ALL_PROVIDERS.to_string(), t(locale, "settings.modelPickerAllProviders").to_string())];
        for group in &self.props.groups {
            tabs.push((
                group.provider.clone(),
                self.provider_label(host, locale, &group.provider),
            ));
        }
        tabs
    }

    pub fn filtered_groups(
        &self,
        host: &dyn SingleModelEffortPickerHost,
        locale: Locale,
    ) -> Vec<SecondaryModelGroup> {
        let query = self.search_query.trim().to_lowercase();
        self.props
            .groups
            .iter()
            .filter(|group| {
                self.active_provider == ALL_PROVIDERS || group.provider == self.active_provider
            })
            .map(|group| {
                let provider_label = self.provider_label(host, locale, &group.provider);
                let options: Vec<SecondaryModelOption> = if query.is_empty() {
                    group.options.clone()
                } else {
                    group
                        .options
                        .iter()
                        .filter(|option| {
                            matches_filter(&option.label, &option.id, &provider_label, &query)
                        })
                        .cloned()
                        .collect()
                };
                SecondaryModelGroup { provider: group.provider.clone(), options }
            })
            .filter(|group| !group.options.is_empty())
            .collect()
    }

    pub fn visible_model_ids(
        &self,
        host: &dyn SingleModelEffortPickerHost,
        locale: Locale,
    ) -> HashSet<String> {
        self.filtered_groups(host, locale)
            .into_iter()
            .flat_map(|group| group.options.into_iter().map(|option| option.id))
            .collect()
    }

    pub fn model_ids(&self, host: &dyn SingleModelEffortPickerHost, locale: Locale) -> Vec<String> {
        let mut ids = vec![FOLLOW_DEFAULT_MODEL_ID.to_string()];
        for group in self.filtered_groups(host, locale) {
            ids.extend(group.options.into_iter().map(|option| option.id));
        }
        ids
    }

    pub fn empty_label_text(&self, locale: Locale) -> String {
        if self.props.empty_label.is_empty() {
            t(locale, "settings.noSecondaryModel").to_string()
        } else {
            self.props.empty_label.clone()
        }
    }

    pub fn aria_label_text(&self, locale: Locale) -> String {
        if self.props.aria_label.is_empty() {
            t(locale, "settings.secondaryModel").to_string()
        } else {
            self.props.aria_label.clone()
        }
    }

    pub fn model_label(&self) -> String {
        if self.props.model_value.is_empty() {
            return String::new();
        }
        self.flat_models()
            .into_iter()
            .find(|option| option.id == self.props.model_value)
            .map(|option| option.label)
            .unwrap_or_else(|| self.props.model_value.clone())
    }

    pub fn display_text(&self, locale: Locale) -> String {
        if self.props.model_value.is_empty() {
            return self.empty_label_text(locale);
        }
        if !self.props.effort.is_empty() {
            format!("{} · {}", self.model_label(), effort_label(&self.props.effort))
        } else {
            self.model_label()
        }
    }

    pub fn watch_provider_or_search(
        &mut self,
        host: &dyn SingleModelEffortPickerHost,
        locale: Locale,
    ) {
        let visible = self.visible_model_ids(host, locale);
        let filtered = self.filtered_groups(host, locale);
        if !self.active_model_id.is_empty() && !visible.contains(&self.active_model_id) {
            self.active_model_id = filtered
                .first()
                .and_then(|group| group.options.first())
                .map(|option| option.id.clone())
                .unwrap_or_default();
        }
        let ids = self.model_ids(host, locale);
        self.active_model_index = ids
            .iter()
            .position(|id| *id == self.active_model_id)
            .unwrap_or(0);
        if self
            .flyout_for
            .as_ref()
            .is_some_and(|id| !visible.contains(id))
        {
            self.flyout_for = None;
            self.focus_column = PickerFocusColumn::Models;
        }
    }

    pub fn flyout_efforts(&self) -> Vec<Option<String>> {
        let Some(id) = self.flyout_for.as_deref() else {
            return Vec::new();
        };
        let segments = segments_for(self.props.model_info_by_id.get(id));
        let mut efforts: Vec<Option<String>> = Vec::new();
        if self.props.effort.is_empty() {
            efforts.push(None);
        }
        efforts.extend(segments.iter().cloned().map(Some));
        if self.props.model_value == id
            && !self.props.effort.is_empty()
            && !segments.iter().any(|effort| effort == &self.props.effort)
        {
            efforts.push(Some(self.props.effort.clone()));
        }
        efforts
    }

    pub fn is_effort_selected(&self, effort: Option<&str>) -> bool {
        if self.props.model_value != self.flyout_for.as_deref().unwrap_or("") {
            return false;
        }
        match effort {
            None => self.props.effort.is_empty(),
            Some(effort) => self.props.effort == effort,
        }
    }

    pub fn effort_scroll_target(&self) -> usize {
        self.flyout_efforts()
            .iter()
            .position(|effort| self.is_effort_selected(effort.as_deref()))
            .unwrap_or(0)
    }

    pub fn set_model_row_ref(&mut self, id: &str, present: bool) {
        if present {
            self.row_refs.insert(id.to_string());
        } else {
            self.row_refs.remove(id);
        }
    }

    pub fn cancel_hover_close(&mut self) {
        self.hover_close_at = None;
    }

    pub fn schedule_hover_close(&mut self, now_ms: f64) {
        self.cancel_hover_close();
        self.hover_close_at = Some(now_ms + HOVER_CLOSE_DELAY as f64);
    }

    pub fn tick_hover_close(&mut self, now_ms: f64) -> bool {
        if self.hover_close_at.is_some_and(|at| at <= now_ms) {
            self.hover_close_at = None;
            self.flyout_for = None;
            if self.focus_column == PickerFocusColumn::Efforts {
                self.focus_column = PickerFocusColumn::Models;
            }
            return true;
        }
        false
    }

    pub fn activate_model(&mut self, id: &str, ids: &[String]) -> bool {
        if self.active_model_id == id {
            return false;
        }
        self.active_model_id = id.to_string();
        self.active_model_index = ids.iter().position(|item| item == id).unwrap_or(0);
        true
    }

    pub fn position_menu(
        &mut self,
        trigger: PickerTriggerRect,
        window_width: f64,
        window_height: f64,
        menu_height: f64,
    ) {
        let space_below = window_height - trigger.bottom;
        let flip_up = space_below < menu_height + VIEWPORT_MARGIN && trigger.top > menu_height;
        let right = VIEWPORT_MARGIN.max(window_width - trigger.right);
        self.flip_up = flip_up;
        self.menu_style = if flip_up {
            PickerMenuStyle {
                right,
                top: None,
                bottom: Some(window_height - trigger.top + 4.0),
            }
        } else {
            PickerMenuStyle {
                right,
                top: Some(trigger.bottom + 4.0),
                bottom: None,
            }
        };
        self.pending_position_menu = false;
    }

    pub fn position_flyout(
        &mut self,
        menu_rect: PickerRect,
        row_rect: PickerRect,
        window_width: f64,
        window_height: f64,
        menu_offset_height: f64,
        flyout_offset_height: f64,
    ) {
        let max_top = 0.0_f64.max(
            window_height - VIEWPORT_MARGIN - flyout_offset_height - menu_rect.top,
        );
        self.flyout_top = 0.0_f64.max(
            (row_rect.top - menu_rect.top - 4.0)
                .min(menu_offset_height - 40.0)
                .min(max_top),
        );
        let space_right = window_width - menu_rect.right;
        let space_left = menu_rect.left;
        self.flyout_dir = if space_right >= FLYOUT_WIDTH || space_right >= space_left {
            FlyoutDirection::Right
        } else {
            FlyoutDirection::Left
        };
        self.pending_position_flyout = false;
    }

    pub fn open_flyout(
        &mut self,
        host: &dyn SingleModelEffortPickerHost,
        locale: Locale,
        id: &str,
        move_focus: bool,
    ) {
        let ids = self.model_ids(host, locale);
        self.activate_model(id, &ids);
        self.cancel_hover_close();
        self.flyout_for = Some(id.to_string());
        if move_focus {
            self.focus_column = PickerFocusColumn::Efforts;
            self.active_effort_index = self.effort_scroll_target();
        }
        self.pending_position_flyout = true;
    }

    pub fn close_flyout(&mut self) {
        self.flyout_for = None;
        self.focus_column = PickerFocusColumn::Models;
    }

    pub fn open_menu(
        &mut self,
        host: &dyn SingleModelEffortPickerHost,
        locale: Locale,
    ) -> bool {
        if self.open {
            return false;
        }
        self.open = true;
        self.active_provider = ALL_PROVIDERS.to_string();
        self.search_query.clear();
        self.active_model_id = self.props.model_value.clone();
        let ids = self.model_ids(host, locale);
        self.active_model_index = ids
            .iter()
            .position(|id| *id == self.active_model_id)
            .unwrap_or(0);
        self.flyout_for = None;
        self.focus_column = PickerFocusColumn::Models;
        self.pending_position_menu = true;
        true
    }

    pub fn select_provider_tab(&mut self, id: &str) -> bool {
        if self.active_provider == id {
            return false;
        }
        self.active_provider = id.to_string();
        self.close_flyout();
        true
    }

    pub fn on_search_keydown(
        &mut self,
        host: &mut dyn SingleModelEffortPickerHost,
        locale: Locale,
        key: &str,
    ) {
        if matches!(key, "Escape" | "ArrowDown" | "ArrowUp" | "Enter") {
            self.on_keydown(host, locale, key);
        }
    }

    pub fn close_menu(&mut self, restore_focus: bool) -> bool {
        if !self.open {
            return false;
        }
        self.cancel_hover_close();
        self.open = false;
        self.flyout_for = None;
        if restore_focus {
            self.pending_focus_trigger = true;
        }
        true
    }

    pub fn toggle_menu(
        &mut self,
        host: &mut dyn SingleModelEffortPickerHost,
        locale: Locale,
    ) {
        if self.open {
            self.close_menu(false);
        } else {
            self.open_menu(host, locale);
        }
    }

    pub fn select_effort(&mut self, effort: Option<String>) {
        let Some(id) = self.flyout_for.clone() else {
            return;
        };
        let same_model = id == self.props.model_value;
        let same_effort = effort.as_deref().unwrap_or("") == self.props.effort;
        if !same_model || !same_effort {
            self.events.push(PickerEffortSelection::Select {
                model: Some(id),
                effort,
            });
        }
        self.close_menu(true);
    }

    pub fn select_follow_default(&mut self) {
        self.events.push(PickerEffortSelection::Select {
            model: None,
            effort: None,
        });
        self.close_menu(true);
    }

    pub fn hover_follow_default(
        &mut self,
        host: &dyn SingleModelEffortPickerHost,
        locale: Locale,
    ) {
        let ids = self.model_ids(host, locale);
        self.activate_model(FOLLOW_DEFAULT_MODEL_ID, &ids);
        self.cancel_hover_close();
        self.close_flyout();
    }

    pub fn move_model(
        &mut self,
        host: &dyn SingleModelEffortPickerHost,
        locale: Locale,
        delta: i32,
    ) -> bool {
        let list = self.model_ids(host, locale);
        if list.is_empty() {
            return false;
        }
        let len = list.len() as i32;
        let index = (self.active_model_index as i32 + delta + len).rem_euclid(len) as usize;
        let id = list[index].clone();
        self.activate_model(&id, &list);
        if self.flyout_for.is_some() {
            if id == FOLLOW_DEFAULT_MODEL_ID {
                self.close_flyout();
            } else {
                self.open_flyout(host, locale, &id, false);
            }
        }
        self.pending_scroll_active = true;
        true
    }

    pub fn move_effort(&mut self, delta: i32) -> bool {
        let list = self.flyout_efforts();
        if list.is_empty() {
            return false;
        }
        let len = list.len() as i32;
        self.active_effort_index =
            (self.active_effort_index as i32 + delta + len).rem_euclid(len) as usize;
        self.pending_scroll_active = true;
        true
    }

    pub fn on_keydown(
        &mut self,
        host: &mut dyn SingleModelEffortPickerHost,
        locale: Locale,
        key: &str,
    ) -> bool {
        if !self.open {
            if key == "Enter" || key == " " || key == "Space" || key == "ArrowDown" {
                self.open_menu(host, locale);
                return true;
            }
            return false;
        }
        match key {
            "ArrowDown" => {
                if self.focus_column == PickerFocusColumn::Models {
                    self.move_model(host, locale, 1);
                } else {
                    self.move_effort(1);
                }
                true
            }
            "ArrowUp" => {
                if self.focus_column == PickerFocusColumn::Models {
                    self.move_model(host, locale, -1);
                } else {
                    self.move_effort(-1);
                }
                true
            }
            "ArrowRight" => {
                if self.active_model_id != FOLLOW_DEFAULT_MODEL_ID {
                    self.open_flyout(host, locale, &self.active_model_id.clone(), true);
                }
                true
            }
            "ArrowLeft" => {
                if self.flyout_for.is_some() {
                    self.close_flyout();
                }
                true
            }
            "Enter" | " " | "Space" => {
                if self.focus_column == PickerFocusColumn::Models {
                    if self.active_model_id == FOLLOW_DEFAULT_MODEL_ID {
                        self.select_follow_default();
                    } else {
                        self.open_flyout(host, locale, &self.active_model_id.clone(), true);
                    }
                } else {
                    let effort = self
                        .flyout_efforts()
                        .get(self.active_effort_index)
                        .cloned()
                        .unwrap_or(None);
                    self.select_effort(effort);
                }
                true
            }
            "Home" | "End" => {
                let to_first = key == "Home";
                if self.focus_column == PickerFocusColumn::Models {
                    let list = self.model_ids(host, locale);
                    if list.is_empty() {
                        return true;
                    }
                    let id = if to_first {
                        list[0].clone()
                    } else {
                        list[list.len() - 1].clone()
                    };
                    self.activate_model(&id, &list);
                    if self.flyout_for.is_some() {
                        if id == FOLLOW_DEFAULT_MODEL_ID {
                            self.close_flyout();
                        } else {
                            self.open_flyout(host, locale, &id, false);
                        }
                    }
                } else {
                    let len = self.flyout_efforts().len();
                    self.active_effort_index = if to_first { 0 } else { len.saturating_sub(1) };
                }
                self.pending_scroll_active = true;
                true
            }
            "Escape" => {
                self.close_menu(true);
                true
            }
            _ => false,
        }
    }

    pub fn on_document_pointer_down(&mut self, inside_root_or_menu: bool) -> bool {
        if inside_root_or_menu {
            return false;
        }
        self.close_menu(false)
    }

    pub fn on_document_scroll(&mut self, inside_menu: bool) -> bool {
        if !self.open {
            return false;
        }
        if inside_menu {
            self.pending_position_flyout = true;
        } else {
            self.pending_position_menu = true;
            self.pending_position_flyout = true;
        }
        true
    }

    pub fn on_window_resize(&mut self) -> bool {
        self.close_menu(false)
    }

    pub fn on_mounted(&mut self) {
        self.disposed = false;
    }

    pub fn on_unmounted(&mut self) {
        self.disposed = true;
        self.cancel_hover_close();
    }

    pub fn is_selected_family(&self, family: &str, selected_family: Option<&str>) -> bool {
        selected_family == Some(family)
    }

    pub fn matches_query(&self, haystack: &str, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        q.is_empty() || haystack.to_lowercase().contains(&q)
    }

    pub fn scroll_active_into_view(&mut self, active_index: Option<usize>) -> Option<usize> {
        active_index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        providers: Vec<AppProvider>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self { providers: Vec::new() }
        }
    }

    impl SingleModelEffortPickerHost for Host {
        fn providers(&self) -> Vec<AppProvider> {
            self.providers.clone()
        }
    }

    fn options() -> Vec<SecondaryModelOption> {
        vec![
            SecondaryModelOption { id: "m1".into(), label: "Model One".into() },
            SecondaryModelOption { id: "m2".into(), label: "Model Two".into() },
        ]
    }

    fn state() -> SingleModelEffortPickerState {
        let info = ModelThinkingInfo {
            capabilities: vec!["always_thinking".into()],
            supportEfforts: vec!["low".into(), "high".into()],
            defaultEffort: "high".into(),
            adaptiveThinking: true,
        };
        let mut map = HashMap::new();
        map.insert("m1".to_string(), info);
        SingleModelEffortPickerState::new(SingleModelEffortPickerProps {
            model_value: "m1".into(),
            effort: "high".into(),
            groups: vec![
                SecondaryModelGroup {
                    provider: "p1".into(),
                    options: options(),
                },
                SecondaryModelGroup {
                    provider: "p2".into(),
                    options: vec![SecondaryModelOption { id: "m3".into(), label: "Other".into() }],
                },
            ],
            model_info_by_id: map,
            empty_label: String::new(),
            aria_label: String::new(),
        })
    }

    #[core::prelude::v1::test]
    fn matches_single_model_picker_search_across_label_id_and_provider() {
        assert!(matches_filter("K2", "k2-turbo", "Moonshot", "moon"));
        assert!(!matches_filter("K2", "k2-turbo", "Moonshot", "claude"));
    }

    #[core::prelude::v1::test]
    fn derives_labels_tabs_filtered_groups_and_efforts() {
        let host = Host::default();
        let mut state = state();
        assert_eq!(state.model_label(), "Model One");
        assert_eq!(state.display_text(Locale::En), "Model One · High");
        assert_eq!(state.empty_label_text(Locale::En), t(Locale::En, "settings.noSecondaryModel"));
        assert_eq!(state.aria_label_text(Locale::En), t(Locale::En, "settings.secondaryModel"));
        let tabs = state.provider_tabs(&host, Locale::En);
        assert_eq!(tabs[0].0, ALL_PROVIDERS);
        assert_eq!(tabs[1].0, "p1");

        state.active_model_id = "m1".into();
        state.search_query = "other".into();
        let groups = state.filtered_groups(&host, Locale::En);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].provider, "p2");
        state.watch_provider_or_search(&host, Locale::En);
        assert_eq!(state.active_model_id, "m3");
        assert_eq!(state.active_model_index, 1);

        state.select_provider_tab("p1");
        state.active_model_id = "m1".into();
        state.flyout_for = Some("m1".into());
        assert_eq!(
            state.flyout_efforts(),
            vec![Some("low".to_string()), Some("high".to_string())]
        );
        assert_eq!(state.effort_scroll_target(), 1);
        assert!(state.is_effort_selected(Some("high")));
        assert!(!state.is_effort_selected(None));
        state.props.effort = String::new();
        assert_eq!(
            state.flyout_efforts(),
            vec![None, Some("low".to_string()), Some("high".to_string())]
        );
        state.props.effort = "custom".into();
        assert_eq!(
            state.flyout_efforts().last().cloned(),
            Some(Some("custom".to_string()))
        );
    }

    #[core::prelude::v1::test]
    fn opens_menu_navigates_selects_and_closes() {
        let mut host = Host::default();
        let mut state = state();
        assert!(state.on_keydown(&mut host, Locale::En, "Enter"));
        assert!(state.open);
        assert_eq!(state.active_model_id, "m1");
        assert_eq!(state.active_provider, ALL_PROVIDERS);
        assert!(state.pending_position_menu);

        assert!(state.on_keydown(&mut host, Locale::En, "ArrowDown"));
        assert_eq!(state.active_model_id, "m2");
        assert_eq!(state.active_model_index, 2);
        assert!(state.on_keydown(&mut host, Locale::En, "ArrowDown"));
        assert_eq!(state.active_model_id, "m3");
        assert!(state.pending_scroll_active);
        assert!(state.on_keydown(&mut host, Locale::En, "ArrowUp"));
        assert_eq!(state.active_model_id, "m2");
        assert!(state.on_keydown(&mut host, Locale::En, "ArrowUp"));
        assert_eq!(state.active_model_id, "m1");

        assert!(state.on_keydown(&mut host, Locale::En, "ArrowRight"));
        assert_eq!(state.flyout_for.as_deref(), Some("m1"));
        assert_eq!(state.focus_column, PickerFocusColumn::Efforts);
        assert!(state.pending_position_flyout);
        assert!(state.move_effort(1));
        assert_eq!(state.active_effort_index, 0);
        assert!(state.on_keydown(&mut host, Locale::En, "Enter"));
        assert_eq!(
            state.events,
            vec![PickerEffortSelection::Select {
                model: Some("m1".into()),
                effort: Some("low".into())
            }]
        );
        assert!(!state.open);
        assert!(state.pending_focus_trigger);

        assert!(state.on_keydown(&mut host, Locale::En, "Space"));
        assert!(state.open);
        assert!(state.on_keydown(&mut host, Locale::En, "Home"));
        assert_eq!(state.active_model_id, "");
        assert!(state.on_keydown(&mut host, Locale::En, "Enter"));
        assert_eq!(
            state.events.last(),
            Some(&PickerEffortSelection::Select { model: None, effort: None })
        );
        assert!(!state.open);
    }

    #[core::prelude::v1::test]
    fn positions_menu_and_flyout_and_handles_hover_and_pointer() {
        let mut host = Host::default();
        let mut state = state();
        state.position_menu(
            PickerTriggerRect { top: 500.0, bottom: 530.0, right: 740.0 },
            800.0,
            600.0,
            200.0,
        );
        assert!(state.flip_up);
        assert_eq!(state.menu_style.bottom, Some(104.0));
        assert_eq!(state.menu_style.top, None);
        state.position_menu(
            PickerTriggerRect { top: 100.0, bottom: 130.0, right: 740.0 },
            800.0,
            600.0,
            100.0,
        );
        assert!(!state.flip_up);
        assert_eq!(state.menu_style.top, Some(134.0));
        assert_eq!(state.menu_style.right, 60.0);

        state.position_flyout(
            PickerRect { top: 50.0, left: 100.0, right: 750.0 },
            PickerRect { top: 120.0, left: 100.0, right: 750.0 },
            800.0,
            600.0,
            400.0,
            100.0,
        );
        assert_eq!(state.flyout_top, 66.0);
        assert_eq!(state.flyout_dir, FlyoutDirection::Left);

        state.open_menu(&mut host, Locale::En);
        state.open_flyout(&host, Locale::En, "m1", true);
        state.schedule_hover_close(1000.0);
        assert!(!state.tick_hover_close(1100.0));
        assert!(state.tick_hover_close(1250.0));
        assert_eq!(state.flyout_for, None);
        assert_eq!(state.focus_column, PickerFocusColumn::Models);

        state.select_provider_tab("p1");
        state.open_flyout(&host, Locale::En, "m1", true);
        assert!(!state.on_document_pointer_down(true));
        assert!(state.on_document_pointer_down(false));
        assert!(!state.open);

        state.open_menu(&mut host, Locale::En);
        assert!(state.on_document_scroll(true));
        assert!(state.pending_position_flyout);
        assert!(state.on_window_resize());
        assert!(!state.on_window_resize());
        state.open_menu(&mut host, Locale::En);
        state.on_unmounted();
        assert!(state.disposed);
        assert!(state.hover_close_at.is_none());
    }
}
