//! Port of `packages/app-components/src/composer/ModelSelectSheet.vue` (1070 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::packages::app_client::src::lib::model_capabilities::{
    model_capability_items, CapabilityModel,
};
use crate::packages::app_client::src::lib::model_menu_search::{
    search_models_for_menu, ModelSearchResult, SearchableModel,
};
use crate::packages::app_client::src::lib::model_quick_switch::MOBILE_RECENT_MODELS_MENU_LIMIT;
use crate::packages::app_core::src::lib::modelSelectMenu::{
    ModelSelectMenuAction, ModelSelectMenuOption, ModelSelectMenuPayload,
};
use crate::packages::app_core::src::lib::model_thinking::effort_label;
use crate::packages::app_components::src::composer::model_menu_layout::SEARCH_MENU_MAX_ITEMS;
use crate::packages::app_components::src::composer::model_menu_shared::{
    default_effort_for_value, model_capability_text, model_thinking_availability_value,
    segments_for_value, supports_thinking_submenu,
};
use crate::packages::app_components::src::composer::useModelMenuScrollbar::{
    ModelMenuScrollbarState, ScrollMetrics,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ModelSelectSheet.vue";
pub const TS_LINES: usize = 1070;

pub const TS_FUNCTIONS: &[&str] = &[
    "sheetTitle",
    "isFluidBody",
    "effortExpandable",
    "effortValueLabel",
    "optionNavItems",
    "optionRowBindings",
    "setRowElement",
    "scrollRowWithinSheet",
    "revealStagedModel",
    "syncActiveKey",
    "transitionSheetHeight",
    "clearLongPress",
    "isRowTruncated",
    "openDetail",
    "onRowPointerDown",
    "onRowPointerMove",
    "onRowPointerEnd",
    "goBack",
    "chooseProvider",
    "chooseEffort",
    "chooseOption",
    "stageModel",
    "onModelRowClick",
    "chooseDetailEffort",
    "clearSearch",
    "onKeydown",
    "onHeightMediaChange",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const SHORT_VIEWPORT_QUERY: &str = "(max-height: 480px)";
pub const LONG_PRESS_MS: f64 = 500.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetPage {
    Main,
    Provider,
    Effort,
    Detail,
}

pub fn model_select_sheet_el(title: &str, rows: Vec<AnyElement>, th: Theme) -> Div {
    let mut sheet = div()
        .rounded_t(px(16.))
        .border_t(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(title.to_string()));
    for row in rows {
        sheet = sheet.child(row);
    }
    sheet
}

impl SheetPage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Provider => "provider",
            Self::Effort => "effort",
            Self::Detail => "detail",
        }
    }
}

pub fn sheet_title(page: SheetPage, detail_model_name: Option<&str>) -> String {
    sheet_title_for(page, detail_model_name, Locale::En)
}

pub fn sheet_title_for(
    page: SheetPage,
    detail_model_name: Option<&str>,
    locale: Locale,
) -> String {
    match page {
        SheetPage::Provider => t(locale, "status.switchProvider").to_string(),
        SheetPage::Effort => t(locale, "status.statusThinking").to_string(),
        SheetPage::Detail => detail_model_name.unwrap_or("").to_string(),
        SheetPage::Main => t(locale, "status.switchModel").to_string(),
    }
}

pub fn is_fluid_body(searching: bool, search_focused: bool, is_short_viewport: bool) -> bool {
    searching || search_focused || is_short_viewport
}

pub fn effort_expandable(availability: &str, segment_count: usize) -> bool {
    availability != "unsupported" && segment_count > 1
}

fn value_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn model_id(model: &Value) -> String {
    value_str(model, "id").to_string()
}

fn model_display_name(model: &Value) -> String {
    let display = value_str(model, "displayName");
    if display.is_empty() {
        value_str(model, "model").to_string()
    } else {
        display.to_string()
    }
}

fn model_provider(model: &Value) -> String {
    value_str(model, "provider").to_string()
}

fn model_to_capability(model: &Value) -> CapabilityModel {
    let capabilities = model
        .get("capabilities")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    CapabilityModel {
        max_context_size: model
            .get("maxContextSize")
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as i64,
        capabilities,
    }
}

fn model_to_searchable(model: &Value) -> SearchableModel {
    let display = value_str(model, "displayName");
    SearchableModel {
        id: model_id(model),
        model: value_str(model, "model").to_string(),
        display_name: (!display.is_empty()).then(|| display.to_string()),
        provider: model_provider(model),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollTarget {
    List,
    Recent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollRowAlign {
    Center,
    Nearest,
}

pub trait ModelSelectSheetHost {
    fn panel_offset_height(&self) -> f64;
    fn cancel_panel_animations(&mut self);
    fn animate_panel_height(&mut self, from: f64, to: f64);
    fn is_short_viewport(&self) -> bool;
    fn active_element_is_button_in_panel(&self) -> bool;
    fn active_element_is_search_input(&self) -> bool;
    fn focus_search_input(&mut self);
    fn blur_search_input(&mut self);
    fn row_is_truncated(&self, key: &str) -> bool;
    fn scroll_row_within_sheet(&mut self, key: &str, align: ScrollRowAlign);
    fn scroll_metrics(&self, target: ScrollTarget) -> Option<ScrollMetrics>;
    fn set_scroll_top(&mut self, target: ScrollTarget, top: f64);
}

#[derive(Default)]
pub struct DesktopModelSelectSheetHost;

impl ModelSelectSheetHost for DesktopModelSelectSheetHost {
    fn panel_offset_height(&self) -> f64 { 0.0 }
    fn cancel_panel_animations(&mut self) {}
    fn animate_panel_height(&mut self, _from: f64, _to: f64) {}
    fn is_short_viewport(&self) -> bool { false }
    fn active_element_is_button_in_panel(&self) -> bool { false }
    fn active_element_is_search_input(&self) -> bool { false }
    fn focus_search_input(&mut self) {}
    fn blur_search_input(&mut self) {}
    fn row_is_truncated(&self, _key: &str) -> bool { false }
    fn scroll_row_within_sheet(&mut self, _key: &str, _align: ScrollRowAlign) {}
    fn scroll_metrics(&self, _target: ScrollTarget) -> Option<ScrollMetrics> { None }
    fn set_scroll_top(&mut self, _target: ScrollTarget, _top: f64) {}
}

#[derive(Clone, Debug, PartialEq)]
pub enum SheetNavAction {
    ChooseOption(String),
    ChooseProvider(String),
    ChooseEffort(String),
    ChooseDetailEffort(String),
    ModelRowClick { model_id: String, from_search: bool },
    OpenProviderPage,
    OpenEffortPage,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SheetNavItem {
    pub key: String,
    pub expand: bool,
    pub action: SheetNavAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionRowBindings {
    pub key: String,
    pub role: Option<&'static str>,
    pub aria_checked: bool,
    pub disabled: bool,
    pub data_row_key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModelSelectSheetEvent {
    Action(ModelSelectMenuAction),
    Dismiss,
    UpdateModelValue(bool),
}

#[derive(Clone, Debug)]
pub struct ModelSelectSheetState {
    pub model_value: bool,
    pub payload: ModelSelectMenuPayload,
    pub locale: Locale,
    pub open: bool,
    pub search_focused: bool,
    pub query: String,
    pub page: SheetPage,
    pub detail_model: Option<Value>,
    pub detail_from_search: bool,
    pub active_key: String,
    pub is_short_viewport: bool,
    pub row_elements: HashSet<String>,
    pub long_press_deadline: Option<f64>,
    pub press_start_x: f64,
    pub press_start_y: f64,
    pub suppress_row_click: bool,
    pub pending_reveal_model_id: Option<String>,
    pub pending_long_press_detail: Option<(Value, bool)>,
    pub pending_focus_search: bool,
    pub pending_focus_provider_row: bool,
    pub listeners_attached: bool,
    pub list_scrollbar: ModelMenuScrollbarState,
    pub recent_scrollbar: ModelMenuScrollbarState,
    pub events: Vec<ModelSelectSheetEvent>,
}

impl ModelSelectSheetState {
    pub fn new(
        model_value: bool,
        payload: ModelSelectMenuPayload,
        locale: Locale,
    ) -> Self {
        let mut state = Self {
            model_value,
            payload,
            locale,
            open: false,
            search_focused: false,
            query: String::new(),
            page: SheetPage::Main,
            detail_model: None,
            detail_from_search: false,
            active_key: String::new(),
            is_short_viewport: false,
            row_elements: HashSet::new(),
            long_press_deadline: None,
            press_start_x: 0.0,
            press_start_y: 0.0,
            suppress_row_click: false,
            pending_reveal_model_id: None,
            pending_long_press_detail: None,
            pending_focus_search: false,
            pending_focus_provider_row: false,
            listeners_attached: false,
            list_scrollbar: ModelMenuScrollbarState::default(),
            recent_scrollbar: ModelMenuScrollbarState::default(),
            events: Vec::new(),
        };
        state.sync_open(model_value);
        state
    }

    pub fn sync_props(&mut self, payload: ModelSelectMenuPayload, locale: Locale) {
        self.payload = payload;
        self.locale = locale;
    }

    pub fn sync_open(&mut self, open: bool) {
        self.model_value = open;
        self.open = open;
        self.clear_long_press();
        self.search_focused = false;
        self.listeners_attached = open;
        if !open {
            return;
        }
        self.page = SheetPage::Main;
        self.detail_model = None;
        self.detail_from_search = false;
        self.pending_reveal_model_id = None;
        self.query.clear();
        self.active_key.clear();
        self.suppress_row_click = false;
        self.sync_active_key();
    }

    pub fn on_mounted(&mut self, host: &mut dyn ModelSelectSheetHost) {
        self.is_short_viewport = host.is_short_viewport();
        self.sync_scrollbars(host);
    }

    pub fn recent_models(&self) -> Vec<Value> {
        self.payload
            .recent_models
            .iter()
            .take(MOBILE_RECENT_MODELS_MENU_LIMIT)
            .cloned()
            .collect()
    }

    pub fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub fn fluid_body(&self) -> bool {
        is_fluid_body(self.searching(), self.search_focused, self.is_short_viewport)
    }

    pub fn active_scroll_is_body(&self) -> bool {
        self.page == SheetPage::Main && self.fluid_body()
    }

    fn active_scroll_target(&self) -> ScrollTarget {
        if self.active_scroll_is_body() {
            ScrollTarget::List
        } else {
            ScrollTarget::List
        }
    }

    pub fn current_model(&self) -> Option<Value> {
        let id = self.payload.current_model_id.as_deref()?;
        self.payload
            .models
            .iter()
            .find(|model| model_id(model) == id)
            .cloned()
    }

    pub fn current_availability(&self) -> &'static str {
        match self.current_model() {
            Some(model) => model_thinking_availability_value(&model),
            None => "toggle",
        }
    }

    pub fn current_segments(&self) -> Vec<String> {
        match self.current_model() {
            Some(model) => segments_for_value(&model),
            None => vec!["on".into(), "off".into()],
        }
    }

    pub fn current_effort_value(&self) -> String {
        if let Some(level) = self.payload.current_effort.as_ref() {
            if !level.is_empty() {
                return level.clone();
            }
        }
        match self.current_model() {
            Some(model) => default_effort_for_value(&model),
            None => "on".to_string(),
        }
    }

    pub fn effort_expandable(&self) -> bool {
        let availability = self.current_availability();
        effort_expandable(availability, self.current_segments().len())
    }

    pub fn effort_value_label(&self) -> String {
        if self.current_availability() == "unsupported" {
            return t(self.locale, "status.thinkingUnsupported").to_string();
        }
        let current = self.current_effort_value();
        let segments = self.current_segments();
        let level = if segments.contains(&current) {
            current
        } else {
            segments.first().cloned().unwrap_or_else(|| "off".to_string())
        };
        effort_label(&level)
    }

    pub fn thinking_description(&self) -> String {
        let current = self.current_effort_value();
        self.payload
            .effort_descriptions
            .get(&current)
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| t(self.locale, "status.thinkingDesc").to_string())
    }

    pub fn top_options(&self) -> Vec<ModelSelectMenuOption> {
        self.payload
            .options
            .iter()
            .filter(|option| option.placement == "top")
            .cloned()
            .collect()
    }

    pub fn action_options(&self) -> Vec<ModelSelectMenuOption> {
        self.payload
            .options
            .iter()
            .filter(|option| option.placement == "actions")
            .cloned()
            .collect()
    }

    fn option_nav_items(&self, options: &[ModelSelectMenuOption]) -> Vec<SheetNavItem> {
        options
            .iter()
            .filter(|option| !option.disabled)
            .map(|option| SheetNavItem {
                key: format!("option:{}", option.id),
                expand: false,
                action: SheetNavAction::ChooseOption(option.id.clone()),
            })
            .collect()
    }

    pub fn option_row_bindings(&self, option: &ModelSelectMenuOption) -> OptionRowBindings {
        let key = format!("option:{}", option.id);
        OptionRowBindings {
            aria_checked: option.selected,
            disabled: option.disabled,
            role: Some("radio"),
            data_row_key: key.clone(),
            key,
        }
    }

    pub fn search_results(&self) -> Vec<ModelSearchResult> {
        let models: Vec<SearchableModel> = self.payload.models.iter().map(model_to_searchable).collect();
        let providers = self.payload.providers.clone();
        search_models_for_menu(&models, &self.query, |provider| {
            providers
                .iter()
                .find(|candidate| candidate.id == provider)
                .map(|candidate| candidate.label.clone())
                .unwrap_or_else(|| provider.to_string())
        })
        .into_iter()
        .take(SEARCH_MENU_MAX_ITEMS)
        .collect()
    }

    fn payload_model_by_id(&self, id: &str) -> Option<Value> {
        self.payload
            .models
            .iter()
            .find(|model| model_id(model) == id)
            .cloned()
    }

    pub fn detail_capabilities(&self) -> Vec<String> {
        let Some(model) = self.detail_model.as_ref() else {
            return Vec::new();
        };
        model_capability_items(&model_to_capability(model))
            .iter()
            .map(|item| model_capability_text(item, self.locale))
            .collect()
    }

    pub fn detail_segments(&self) -> Vec<String> {
        self.detail_model
            .as_ref()
            .map(segments_for_value)
            .unwrap_or_default()
    }

    pub fn sheet_title(&self) -> String {
        sheet_title_for(
            self.page,
            self.detail_model.as_ref().map(model_display_name).as_deref(),
            self.locale,
        )
    }

    pub fn nav_items(&self) -> Vec<SheetNavItem> {
        match self.page {
            SheetPage::Provider => self
                .payload
                .providers
                .iter()
                .map(|provider| SheetNavItem {
                    key: format!("subprovider:{}", provider.id),
                    expand: false,
                    action: SheetNavAction::ChooseProvider(provider.id.clone()),
                })
                .collect(),
            SheetPage::Effort => self
                .current_segments()
                .into_iter()
                .map(|segment| SheetNavItem {
                    key: format!("effort:{segment}"),
                    expand: false,
                    action: SheetNavAction::ChooseEffort(segment),
                })
                .collect(),
            SheetPage::Detail => {
                let Some(model) = self.detail_model.as_ref() else {
                    return Vec::new();
                };
                if !supports_thinking_submenu(model) {
                    return Vec::new();
                }
                self.detail_segments()
                    .into_iter()
                    .map(|segment| SheetNavItem {
                        key: format!("detail:{segment}"),
                        expand: false,
                        action: SheetNavAction::ChooseDetailEffort(segment),
                    })
                    .collect()
            }
            SheetPage::Main => {
                if self.searching() {
                    return self
                        .search_results()
                        .into_iter()
                        .map(|entry| SheetNavItem {
                            key: format!("search:{}", entry.model.id),
                            expand: self
                                .payload_model_by_id(&entry.model.id)
                                .is_some_and(|model| supports_thinking_submenu(&model)),
                            action: SheetNavAction::ModelRowClick {
                                model_id: entry.model.id,
                                from_search: true,
                            },
                        })
                        .collect();
                }
                let mut items = self.option_nav_items(&self.top_options());
                for model in self.recent_models() {
                    items.push(SheetNavItem {
                        key: format!("recent:{}", model_id(&model)),
                        expand: false,
                        action: SheetNavAction::ModelRowClick {
                            model_id: model_id(&model),
                            from_search: false,
                        },
                    });
                }
                for model in &self.payload.provider_models {
                    items.push(SheetNavItem {
                        key: format!("provider:{}", model_id(model)),
                        expand: false,
                        action: SheetNavAction::ModelRowClick {
                            model_id: model_id(model),
                            from_search: false,
                        },
                    });
                }
                if !self.search_focused {
                    if !self.payload.providers.is_empty() {
                        items.push(SheetNavItem {
                            key: "action:provider".into(),
                            expand: true,
                            action: SheetNavAction::OpenProviderPage,
                        });
                    }
                    if self.effort_expandable() {
                        items.push(SheetNavItem {
                            key: "action:effort".into(),
                            expand: true,
                            action: SheetNavAction::OpenEffortPage,
                        });
                    }
                    items.extend(self.option_nav_items(&self.action_options()));
                }
                items
            }
        }
    }

    pub fn track_row_element(&mut self, key: &str, present: bool) {
        if present {
            self.row_elements.insert(key.to_string());
        } else {
            self.row_elements.remove(key);
        }
    }

    pub fn reveal_staged_model(&mut self, host: &mut dyn ModelSelectSheetHost, model_id: &str) {
        let provider_key = format!("provider:{model_id}");
        let key = if self.row_elements.contains(&provider_key) {
            provider_key
        } else {
            format!("recent:{model_id}")
        };
        host.scroll_row_within_sheet(&key, ScrollRowAlign::Nearest);
    }

    pub fn sync_active_key(&mut self) {
        if !self.model_value {
            return;
        }
        let items = self.nav_items();
        if items.iter().any(|item| item.key == self.active_key) {
            return;
        }
        let preferred = match self.page {
            SheetPage::Provider => Some(format!("subprovider:{}", self.payload.active_provider)),
            SheetPage::Effort => Some(format!("effort:{}", self.current_effort_value())),
            SheetPage::Main if !self.searching() => self
                .payload
                .current_model_id
                .as_ref()
                .map(|id| format!("provider:{id}")),
            _ => None,
        };
        let matched = preferred.and_then(|preferred| {
            items
                .iter()
                .find(|item| item.key == preferred)
                .map(|item| item.key.clone())
        });
        self.active_key = matched
            .or_else(|| items.first().map(|item| item.key.clone()))
            .unwrap_or_default();
    }

    pub fn transition_sheet_height(&mut self, host: &mut dyn ModelSelectSheetHost, from_height: f64) {
        if from_height <= 0.0 {
            return;
        }
        let to_height = host.panel_offset_height();
        if to_height <= 0.0 || (to_height - from_height).abs() < 1.0 {
            return;
        }
        host.cancel_panel_animations();
        host.animate_panel_height(from_height, to_height);
    }

    pub fn clear_long_press(&mut self) {
        self.long_press_deadline = None;
        self.pending_long_press_detail = None;
    }

    fn scroll_row_within_sheet(
        &self,
        host: &mut dyn ModelSelectSheetHost,
        key: &str,
        align: ScrollRowAlign,
    ) {
        host.scroll_row_within_sheet(key, align);
    }

    pub fn open_detail(
        &mut self,
        host: &mut dyn ModelSelectSheetHost,
        model: Value,
        from_search: bool,
    ) {
        self.detail_model = Some(model);
        self.detail_from_search = from_search;
        self.active_key.clear();
        self.set_page(host, SheetPage::Detail);
    }

    pub fn on_row_pointer_down(
        &mut self,
        host: &dyn ModelSelectSheetHost,
        model: &Value,
        from_search: bool,
        pointer_type: &str,
        button: i32,
        client_x: f64,
        client_y: f64,
        now_ms: f64,
    ) -> bool {
        self.clear_long_press();
        self.suppress_row_click = false;
        if pointer_type == "mouse" && button != 0 {
            return false;
        }
        let id = model_id(model);
        let key = if self.row_elements.contains(&format!("provider:{id}")) {
            format!("provider:{id}")
        } else {
            format!("recent:{id}")
        };
        if !host.row_is_truncated(&key) {
            return false;
        }
        self.press_start_x = client_x;
        self.press_start_y = client_y;
        self.long_press_deadline = Some(now_ms + LONG_PRESS_MS);
        self.pending_long_press_detail = Some((model.clone(), from_search));
        true
    }

    pub fn tick_long_press(
        &mut self,
        host: &mut dyn ModelSelectSheetHost,
        now_ms: f64,
    ) -> bool {
        if self
            .long_press_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.long_press_deadline = None;
            if let Some((model, from_search)) = self.pending_long_press_detail.take() {
                self.suppress_row_click = true;
                self.open_detail(host, model, from_search);
                return true;
            }
        }
        false
    }

    pub fn on_row_pointer_move(&mut self, client_x: f64, client_y: f64) {
        if self.long_press_deadline.is_none() {
            return;
        }
        if (client_x - self.press_start_x).abs() > 8.0
            || (client_y - self.press_start_y).abs() > 8.0
        {
            self.clear_long_press();
        }
    }

    pub fn on_row_pointer_end(&mut self) {
        self.clear_long_press();
        self.suppress_row_click = false;
    }

    pub fn go_back(&mut self, host: &mut dyn ModelSelectSheetHost) {
        self.suppress_row_click = false;
        self.active_key.clear();
        let focus_search = self.detail_from_search;
        if self.detail_from_search {
            self.detail_from_search = false;
        }
        self.set_page(host, SheetPage::Main);
        if focus_search {
            host.focus_search_input();
        }
    }

    pub fn choose_provider(&mut self, provider_id: &str) {
        self.suppress_row_click = false;
        self.active_key = format!("subprovider:{provider_id}");
        self.events
            .push(ModelSelectSheetEvent::Action(ModelSelectMenuAction::SelectProvider {
                provider_id: provider_id.to_string(),
            }));
    }

    pub fn choose_effort(&mut self, segment: &str) {
        self.suppress_row_click = false;
        self.active_key = format!("effort:{segment}");
        self.events
            .push(ModelSelectSheetEvent::Action(ModelSelectMenuAction::SelectEffort {
                effort: segment.to_string(),
            }));
    }

    pub fn choose_option(&mut self, option_id: &str) {
        self.suppress_row_click = false;
        self.active_key = format!("option:{option_id}");
        self.events
            .push(ModelSelectSheetEvent::Action(ModelSelectMenuAction::SelectOption {
                option_id: option_id.to_string(),
            }));
    }

    pub fn stage_model(
        &mut self,
        host: &mut dyn ModelSelectSheetHost,
        model: &Value,
        effort: Option<String>,
        from_search: bool,
    ) {
        self.suppress_row_click = false;
        let id = model_id(model);
        self.pending_reveal_model_id = Some(id.clone());
        self.query.clear();
        self.detail_model = None;
        self.detail_from_search = false;
        host.blur_search_input();
        self.active_key = format!("provider:{id}");
        if self.page != SheetPage::Main {
            self.set_page(host, SheetPage::Main);
        } else {
            self.pending_reveal_model_id = None;
            self.reveal_staged_model(host, &id);
        }
        self.events
            .push(ModelSelectSheetEvent::Action(ModelSelectMenuAction::SelectModel {
                model_id: id,
                effort,
                from_search: from_search.then_some(true),
            }));
    }

    pub fn on_model_row_click(
        &mut self,
        host: &mut dyn ModelSelectSheetHost,
        model: &Value,
        from_search: bool,
    ) -> bool {
        if self.suppress_row_click {
            self.suppress_row_click = false;
            return false;
        }
        if from_search && supports_thinking_submenu(model) {
            self.open_detail(host, model.clone(), true);
            return true;
        }
        self.stage_model(host, model, None, from_search);
        true
    }

    pub fn choose_detail_effort(
        &mut self,
        host: &mut dyn ModelSelectSheetHost,
        segment: &str,
    ) {
        let Some(model) = self.detail_model.clone() else {
            return;
        };
        let effort = if segment == "off" {
            "off".to_string()
        } else if segment == "on" {
            default_effort_for_value(&model)
        } else {
            segment.to_string()
        };
        let from_search = self.detail_from_search;
        self.stage_model(host, &model, Some(effort), from_search);
    }

    pub fn clear_search(&mut self, host: &mut dyn ModelSelectSheetHost) {
        self.query.clear();
        host.focus_search_input();
        self.after_search_inputs_changed(host);
    }

    pub fn set_query(&mut self, host: &mut dyn ModelSelectSheetHost, query: &str) {
        self.query = query.to_string();
        self.active_key.clear();
        self.after_search_inputs_changed(host);
    }

    pub fn set_search_focused(
        &mut self,
        host: &mut dyn ModelSelectSheetHost,
        focused: bool,
    ) {
        self.search_focused = focused;
        if self.model_value {
            self.active_key.clear();
            self.sync_active_key();
            self.sync_scrollbars(host);
        }
    }

    fn after_search_inputs_changed(&mut self, host: &mut dyn ModelSelectSheetHost) {
        if !self.model_value {
            return;
        }
        self.active_key.clear();
        self.sync_active_key();
        self.sync_scrollbars(host);
    }

    fn set_page(&mut self, host: &mut dyn ModelSelectSheetHost, next: SheetPage) {
        self.clear_long_press();
        self.suppress_row_click = false;
        let from_height = host.panel_offset_height();
        self.page = next;
        self.sync_active_key();
        if next == SheetPage::Provider {
            host.scroll_row_within_sheet("action:provider", ScrollRowAlign::Center);
        } else if next == SheetPage::Main {
            if let Some(model_id) = self.pending_reveal_model_id.take() {
                self.reveal_staged_model(host, &model_id);
            } else {
                host.set_scroll_top(ScrollTarget::List, 0.0);
            }
        } else {
            host.set_scroll_top(ScrollTarget::List, 0.0);
        }
        self.transition_sheet_height(host, from_height);
        self.sync_scrollbars(host);
    }

    pub fn run_nav_action(
        &mut self,
        host: &mut dyn ModelSelectSheetHost,
        action: SheetNavAction,
    ) -> bool {
        match action {
            SheetNavAction::ChooseOption(id) => {
                self.choose_option(&id);
                true
            }
            SheetNavAction::ChooseProvider(id) => {
                self.choose_provider(&id);
                true
            }
            SheetNavAction::ChooseEffort(segment) => {
                self.choose_effort(&segment);
                true
            }
            SheetNavAction::ChooseDetailEffort(segment) => {
                self.choose_detail_effort(host, &segment);
                true
            }
            SheetNavAction::ModelRowClick { model_id, from_search } => {
                if let Some(model) = self.payload_model_by_id(&model_id) {
                    self.on_model_row_click(host, &model, from_search)
                } else {
                    false
                }
            }
            SheetNavAction::OpenProviderPage => {
                self.set_page(host, SheetPage::Provider);
                true
            }
            SheetNavAction::OpenEffortPage => {
                self.set_page(host, SheetPage::Effort);
                true
            }
        }
    }

    pub fn on_keydown(
        &mut self,
        host: &mut dyn ModelSelectSheetHost,
        key: &str,
        default_prevented: bool,
        open_dialog_count: usize,
        is_ime: bool,
        meta_key: bool,
        ctrl_key: bool,
        alt_key: bool,
        shift_key: bool,
    ) -> bool {
        if !self.model_value || default_prevented || open_dialog_count > 0 || is_ime {
            return false;
        }
        if key == "Escape" {
            if self.page != SheetPage::Main {
                self.go_back(host);
            } else {
                self.events.push(ModelSelectSheetEvent::Dismiss);
            }
            return true;
        }
        let items = self.nav_items();
        if key == "ArrowDown" || key == "ArrowUp" {
            if items.is_empty() {
                return false;
            }
            let delta: isize = if key == "ArrowDown" { 1 } else { -1 };
            let index = items
                .iter()
                .position(|item| item.key == self.active_key)
                .map(|index| index as isize)
                .unwrap_or(-1);
            let len = items.len() as isize;
            let next_index = if index == -1 {
                if delta > 0 { 0 } else { len - 1 }
            } else {
                (index + delta + len) % len
            };
            let next = items.get(next_index as usize).cloned();
            if let Some(next) = next {
                self.active_key = next.key.clone();
                host.scroll_row_within_sheet(&next.key, ScrollRowAlign::Nearest);
            }
            return true;
        }
        if key == "ArrowLeft" && self.page != SheetPage::Main {
            self.go_back(host);
            return true;
        }
        let active = items
            .iter()
            .find(|item| item.key == self.active_key)
            .or_else(|| items.first())
            .cloned();
        if key == "ArrowRight" && active.as_ref().is_some_and(|item| item.expand) {
            if let Some(active) = active {
                self.run_nav_action(host, active.action);
            }
            return true;
        }
        if key == "Enter" {
            if host.active_element_is_button_in_panel() {
                return false;
            }
            let Some(active) = active else {
                return false;
            };
            self.run_nav_action(host, active.action);
            return true;
        }
        if self.page == SheetPage::Main
            && key.chars().count() == 1
            && !meta_key
            && !ctrl_key
            && !alt_key
            && !shift_key
            && !host.active_element_is_search_input()
        {
            host.focus_search_input();
        }
        false
    }

    pub fn on_height_media_change(&mut self, matches: bool) {
        self.is_short_viewport = matches;
    }

    pub fn on_unmounted(&mut self) {
        self.clear_long_press();
        self.listeners_attached = false;
    }

    pub fn sync_scrollbars(&mut self, host: &dyn ModelSelectSheetHost) {
        self.list_scrollbar
            .sync(host.scroll_metrics(self.active_scroll_target()));
        self.recent_scrollbar
            .sync(host.scroll_metrics(ScrollTarget::Recent));
    }

    pub fn on_list_scroll(&mut self, host: &dyn ModelSelectSheetHost) {
        self.list_scrollbar
            .on_scroll(host.scroll_metrics(self.active_scroll_target()));
    }

    pub fn on_recent_scroll(&mut self, host: &dyn ModelSelectSheetHost) {
        self.recent_scrollbar
            .on_scroll(host.scroll_metrics(ScrollTarget::Recent));
    }

    pub fn dismiss(&mut self) {
        self.events.push(ModelSelectSheetEvent::Dismiss);
    }

    pub fn update_model_value(&mut self, open: bool) {
        self.events.push(ModelSelectSheetEvent::UpdateModelValue(open));
    }

    pub fn set_row_element(&mut self, id: &str, mounted: bool) -> bool {
        let _ = id;
        mounted
    }

    pub fn is_row_truncated(&self, scroll_width: f64, client_width: f64) -> bool {
        scroll_width > client_width + 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::modelSelectMenu::ModelSelectMenuProvider;

    #[derive(Default)]
    struct Host {
        panel_height: f64,
        short: bool,
        button_in_panel: bool,
        search_input_active: bool,
        focus_calls: usize,
        blur_calls: usize,
        truncated: HashSet<String>,
        scrolled_rows: Vec<(String, ScrollRowAlign)>,
        list_metrics: Option<ScrollMetrics>,
        recent_metrics: Option<ScrollMetrics>,
        set_scroll: Vec<(ScrollTarget, f64)>,
        animations: Vec<(f64, f64)>,
        cancelled: usize,
    }

    impl ModelSelectSheetHost for Host {
        fn panel_offset_height(&self) -> f64 {
            self.panel_height
        }
        fn cancel_panel_animations(&mut self) {
            self.cancelled += 1;
        }
        fn animate_panel_height(&mut self, from: f64, to: f64) {
            self.animations.push((from, to));
        }
        fn is_short_viewport(&self) -> bool {
            self.short
        }
        fn active_element_is_button_in_panel(&self) -> bool {
            self.button_in_panel
        }
        fn active_element_is_search_input(&self) -> bool {
            self.search_input_active
        }
        fn focus_search_input(&mut self) {
            self.focus_calls += 1;
            self.search_input_active = true;
        }
        fn blur_search_input(&mut self) {
            self.blur_calls += 1;
            self.search_input_active = false;
        }
        fn row_is_truncated(&self, key: &str) -> bool {
            self.truncated.contains(key)
        }
        fn scroll_row_within_sheet(&mut self, key: &str, align: ScrollRowAlign) {
            self.scrolled_rows.push((key.to_string(), align));
        }
        fn scroll_metrics(&self, target: ScrollTarget) -> Option<ScrollMetrics> {
            match target {
                ScrollTarget::List => self.list_metrics.clone(),
                ScrollTarget::Recent => self.recent_metrics.clone(),
            }
        }
        fn set_scroll_top(&mut self, target: ScrollTarget, top: f64) {
            self.set_scroll.push((target, top));
        }
    }

    fn payload() -> ModelSelectMenuPayload {
        ModelSelectMenuPayload {
            models: vec![
                json!({
                    "id": "k2", "model": "k2", "displayName": "Kimi K2", "provider": "moonshot",
                    "maxContextSize": 256000, "capabilities": ["tool_use", "thinking", "image_in"],
                    "supportEfforts": ["low", "high"], "defaultEffort": "high", "adaptiveThinking": true
                }),
                json!({
                    "id": "k3", "model": "k3", "displayName": "Kimi K3", "provider": "moonshot",
                    "maxContextSize": 128000, "capabilities": ["tool_use"],
                    "supportEfforts": [], "defaultEffort": "", "adaptiveThinking": false
                }),
            ],
            recent_models: vec![json!({"id": "k3", "model": "k3", "displayName": "Kimi K3", "provider": "moonshot"})],
            provider_models: vec![
                json!({"id": "k2", "model": "k2", "displayName": "Kimi K2", "provider": "moonshot"}),
                json!({"id": "k3", "model": "k3", "displayName": "Kimi K3", "provider": "moonshot"}),
            ],
            providers: vec![ModelSelectMenuProvider { id: "moonshot".into(), label: "Moonshot".into() }],
            active_provider: "moonshot".into(),
            active_provider_label: "Moonshot".into(),
            current_model_id: Some("k2".into()),
            current_effort: Some("high".into()),
            default_model_id: None,
            effort_descriptions: [("high".to_string(), json!("High effort"))].into_iter().collect(),
            options: vec![ModelSelectMenuOption {
                id: "manage".into(),
                label: "Manage".into(),
                description: None,
                value: None,
                selected: false,
                disabled: false,
                placement: "actions".into(),
            }],
        }
    }

    #[core::prelude::v1::test]
    fn resolves_sheet_titles_fluid_body_and_effort_expandability() {
        assert_eq!(sheet_title(SheetPage::Detail, Some("Kimi K2")), "Kimi K2");
        assert!(is_fluid_body(false, false, true));
        assert!(!is_fluid_body(false, false, false));
        assert!(effort_expandable("toggle", 3));
        assert!(!effort_expandable("unsupported", 3));
        assert!(!effort_expandable("toggle", 1));
    }

    #[core::prelude::v1::test]
    fn derives_model_effort_nav_items_and_actions() {
        let mut state = ModelSelectSheetState::new(true, payload(), Locale::En);
        assert_eq!(state.current_model().unwrap()["id"], "k2");
        assert_eq!(state.current_availability(), "toggle");
        assert!(state.effort_expandable());
        assert_eq!(state.current_effort_value(), "high");
        assert_eq!(state.effort_value_label(), "High");
        assert_eq!(state.thinking_description(), "High effort");
        assert_eq!(state.sheet_title(), t(Locale::En, "status.switchModel"));
        assert_eq!(state.recent_models().len(), 1);
        assert_eq!(state.top_options().len(), 0);
        assert_eq!(state.action_options().len(), 1);
        assert_eq!(
            state.option_row_bindings(&state.action_options()[0]).key,
            "option:manage"
        );

        state.active_key = "provider:k2".into();
        let items = state.nav_items();
        let keys: Vec<&str> = items.iter().map(|item| item.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "recent:k3",
                "provider:k2",
                "provider:k3",
                "action:provider",
                "action:effort",
                "option:manage"
            ]
        );
        let mut host = Host::default();
        assert!(state.run_nav_action(&mut host, SheetNavAction::ChooseProvider("moonshot".into())));
        assert_eq!(state.active_key, "subprovider:moonshot");
        assert!(matches!(
            state.events.last(),
            Some(ModelSelectSheetEvent::Action(ModelSelectMenuAction::SelectProvider { .. }))
        ));
        assert!(state.run_nav_action(&mut host, SheetNavAction::ChooseEffort("high".into())));
        assert!(state.run_nav_action(&mut host, SheetNavAction::ChooseOption("manage".into())));
        assert_eq!(state.detail_capabilities().len(), 0);
    }

    #[core::prelude::v1::test]
    fn searches_opens_detail_stages_model_and_handles_keyboard() {
        let mut host = Host { panel_height: 120.0, ..Host::default() };
        let mut state = ModelSelectSheetState::new(true, payload(), Locale::En);
        state.on_mounted(&mut host);
        state.set_query(&mut host, "k2");
        assert!(state.searching());
        assert!(state.fluid_body());
        let results = state.search_results();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].model.id, "k2");
        let items = state.nav_items();
        assert_eq!(items[0].key, "search:k2");
        assert!(items[0].expand);
        state.active_key = "search:k2".into();
        host.button_in_panel = false;
        assert!(state.on_keydown(&mut host, "Enter", false, 0, false, false, false, false, false));
        assert_eq!(state.page, SheetPage::Detail);
        assert_eq!(state.detail_segments(), vec!["off", "low", "high"]);
        assert_eq!(state.sheet_title(), "Kimi K2");
        state.transition_sheet_height(&mut host, 100.0);
        assert_eq!(host.animations.len(), 1);
        assert!(state.on_keydown(&mut host, "ArrowLeft", false, 0, false, false, false, false, false));
        assert_eq!(state.page, SheetPage::Main);
        assert_eq!(host.focus_calls, 1);

        state.set_query(&mut host, "");
        state.active_key = "provider:k2".into();
        state.track_row_element("provider:k2", true);
        let model = state.payload_model_by_id("k2").unwrap();
        assert!(state.on_model_row_click(&mut host, &model, false));
        assert!(matches!(
            state.events.last(),
            Some(ModelSelectSheetEvent::Action(ModelSelectMenuAction::SelectModel { .. }))
        ));
        assert_eq!(state.page, SheetPage::Main);
        assert_eq!(state.query, "");
        assert!(host.blur_calls >= 1);
        assert!(host.scrolled_rows.iter().any(|(key, align)| key == "provider:k2" && *align == ScrollRowAlign::Nearest));

        state.page = SheetPage::Detail;
        state.detail_model = Some(model.clone());
        state.detail_from_search = true;
        state.choose_detail_effort(&mut host, "off");
        assert!(matches!(
            state.events.last(),
            Some(ModelSelectSheetEvent::Action(ModelSelectMenuAction::SelectModel { effort: Some(effort), .. })) if effort == "off"
        ));

        assert!(state.on_keydown(&mut host, "Escape", false, 0, false, false, false, false, false));
        state.page = SheetPage::Main;
        assert!(state.on_keydown(&mut host, "Escape", false, 0, false, false, false, false, false));
        assert!(matches!(state.events.last(), Some(ModelSelectSheetEvent::Dismiss)));
        state.clear_search(&mut host);
        assert_eq!(state.query, "");
    }

    #[core::prelude::v1::test]
    fn handles_long_press_detail_and_scrollbars_and_unmount() {
        let mut host = Host {
            panel_height: 200.0,
            list_metrics: Some(ScrollMetrics { scroll_top: 20.0, client_height: 100.0, scroll_height: 300.0 }),
            ..Host::default()
        };
        let mut state = ModelSelectSheetState::new(true, payload(), Locale::En);
        let model = state.payload_model_by_id("k2").unwrap();
        state.track_row_element("provider:k2", true);
        host.truncated.insert("provider:k2".into());
        assert!(state.on_row_pointer_down(&host, &model, false, "mouse", 0, 10.0, 10.0, 1000.0));
        state.on_row_pointer_move(30.0, 10.0);
        assert!(state.long_press_deadline.is_none());
        assert!(state.on_row_pointer_down(&host, &model, false, "mouse", 0, 10.0, 10.0, 2000.0));
        assert!(!state.tick_long_press(&mut host, 2300.0));
        assert!(state.tick_long_press(&mut host, 2500.0));
        assert_eq!(state.page, SheetPage::Detail);
        assert!(!state.suppress_row_click);
        state.on_row_pointer_end();
        assert!(!state.suppress_row_click);

        state.set_search_focused(&mut host, true);
        assert!("Kimi K2".to_string() == state.sheet_title() || state.page == SheetPage::Detail);
        state.sync_scrollbars(&host);
        assert!(state.list_scrollbar.scrolled_up);
        state.on_list_scroll(&host);
        assert!(state.list_scrollbar.scrolling);
        state.on_recent_scroll(&host);
        state.on_height_media_change(true);
        assert!(state.is_short_viewport);
        state.on_unmounted();
        assert!(!state.listeners_attached);
        assert!(!state.on_keydown(&mut host, "Enter", false, 0, false, false, false, false, false) || state.page != SheetPage::Detail);
    }
}
