//! Model select menu component (renderer/composer/ModelSelectMenu.vue).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::HashMap;
use crate::packages::app_client::src::lib::model_menu_search::{search_models_for_menu, SearchableModel};
use crate::packages::app_client::src::lib::model_quick_switch::{
    ordered_model_providers, provider_models_for_menu, recent_models_for_menu, QuickSwitchModel,
};
use crate::packages::app_client::src::stores::models::RECENT_MODELS_HISTORY_LIMIT;
use crate::packages::app_core::src::lib::model_thinking::{
    commit_level, default_thinking_level_for, effort_label, model_thinking_availability, segments_for,
    ModelThinkingInfo,
};
use crate::packages::app_core::src::lib::ui_preferences::UI_PREF_KEY_MODELS_RECENT_IDS;

#[derive(Default)]
pub struct ComposerModelMenuState {
    pub provider: String,
    pub active_key: String,
    pub session_id: Option<String>,
    pub detail_model_id: Option<String>,
    pub providers_open: bool,
    pub efforts_open: bool,
    pub opened: bool,
    pub session_models: HashMap<String, String>,
    pub server_key: Option<String>,
}

impl ComposerModelMenuState {
    pub fn observe_models(&mut self, server_key: &str, sessions: &[(String, String)]) -> Vec<(String, String)> {
        let same_server = self.server_key.as_deref() == Some(server_key);
        let changed = sessions.iter().rev().filter_map(|(sid, model)| {
            let previous = self.session_models.get(sid)?;
            (same_server && !model.is_empty() && previous != model)
                .then(|| (model.clone(), previous.clone()))
        }).collect();
        self.server_key = Some(server_key.to_string());
        self.session_models = sessions.iter().cloned().collect();
        changed
    }
}

pub fn composer_model_recent_ids(value: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(items) = value.as_array() {
        for id in items.iter().filter_map(Value::as_str).filter(|id| !id.is_empty()) {
            if !ids.iter().any(|old| old == id) {
                ids.push(id.to_string());
            }
            if ids.len() == RECENT_MODELS_HISTORY_LIMIT {
                break;
            }
        }
    }
    ids
}

pub fn composer_model_usage(ids: &[String], model_id: &str, previous_model_id: Option<&str>) -> Vec<String> {
    composer_model_recent_ids(&json!(std::iter::once(model_id.to_string())
        .chain(previous_model_id.map(str::to_string))
        .chain(ids.iter().cloned()).collect::<Vec<_>>()))
}

pub struct ComposerModelMenuGroups {
    pub recent: Vec<String>,
    pub models: Vec<String>,
    pub providers: Vec<String>,
    pub searching: bool,
}

pub fn composer_model_menu_groups(
    models: &[ModelInfo],
    recent_ids: &[String],
    current_model: &str,
    provider: &str,
    query: &str,
    provider_label: impl Fn(&str) -> String,
) -> ComposerModelMenuGroups {
    let quick: Vec<_> = models.iter().map(|m| QuickSwitchModel {
        id: m.id.clone(), provider: m.provider.clone(),
    }).collect();
    let providers = ordered_model_providers(&quick);
    let searching = !query.trim().is_empty();
    if searching {
        let searchable: Vec<_> = models.iter().map(|m| SearchableModel {
            id: m.id.clone(), model: m.id.clone(),
            display_name: (!m.label.is_empty()).then(|| m.label.clone()),
            provider: m.provider.clone(),
        }).collect();
        return ComposerModelMenuGroups {
            recent: Vec::new(),
            models: search_models_for_menu(&searchable, query, provider_label).into_iter()
                .take(crate::packages::app_components::src::composer::model_menu_layout::SEARCH_MENU_MAX_ITEMS)
                .map(|entry| entry.model.id).collect(),
            providers,
            searching,
        };
    }
    ComposerModelMenuGroups {
        recent: recent_models_for_menu(&quick, recent_ids, Some(current_model)).into_iter()
            .map(|model| model.id).collect(),
        models: provider_models_for_menu(&quick, provider, Some(current_model)).into_iter()
            .map(|model| model.id).collect(),
        providers,
        searching,
    }
}

pub fn composer_model_thinking_info(model: &ModelInfo, config: Option<&Value>) -> ModelThinkingInfo {
    let capabilities = config.and_then(|v| v.get("capabilities")).and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_else(|| model.capabilities.clone());
    let adaptive = config.and_then(|v| v.get("adaptive_thinking").or_else(|| v.get("adaptiveThinking")))
        .and_then(Value::as_bool).or(model.adaptive_thinking).unwrap_or(true);
    ModelThinkingInfo {
        capabilities,
        supportEfforts: model.efforts.clone(),
        defaultEffort: model.default_effort.clone(),
        adaptiveThinking: adaptive,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ComposerModelMenuAction {
    Model(String),
    Provider(String),
    Effort(String),
    Providers,
    Efforts,
}

#[derive(Clone)]
struct ComposerModelMenuRow {
    key: String,
    label: String,
    secondary: String,
    action: Option<ComposerModelMenuAction>,
    selected: bool,
}

fn next_model_menu_row(rows: &[ComposerModelMenuRow], active: &str, delta: isize) -> Option<usize> {
    let enabled: Vec<_> = rows.iter().enumerate().filter(|(_, row)| row.action.is_some())
        .map(|(ix, _)| ix).collect();
    if enabled.is_empty() {
        return None;
    }
    let index = enabled.iter().position(|ix| rows[*ix].key == active);
    let next = match index {
        Some(index) => (index as isize + delta).rem_euclid(enabled.len() as isize) as usize,
        None if delta < 0 => enabled.len() - 1,
        None => 0,
    };
    Some(enabled[next])
}

impl Desktop {
    pub fn model_menu_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let server_changed = self.model_menu_state.server_key.as_deref()
            .is_some_and(|key| key != self.ui_pref.server_key);
        let sessions: Vec<_> = self.sessions.iter().map(|s| (s.id.clone(), s.model.clone())).collect();
        let changed = self.model_menu_state.observe_models(&self.ui_pref.server_key, &sessions);
        if self.show_model_menu && self.model_menu_state.opened
            && (self.model_menu_state.session_id != self.selected || server_changed)
        {
            self.show_model_menu = false;
        }
        if self.show_model_menu && !self.model_menu_state.opened {
            self.reset_composer_model_menu();
            let input = self.model_search_in.clone();
            input.update(cx, |state, cx| {
                state.set_value("", window, cx);
                state.focus(window, cx);
            });
        }
        self.model_menu_state.opened = self.show_model_menu;
        for (model_id, previous_model_id) in changed {
            self.model_recent_ids = composer_model_usage(&self.model_menu_recent_ids(), &model_id, Some(&previous_model_id));
            if self.ui_pref.server_mode {
                self.ui_pref_write(UI_PREF_KEY_MODELS_RECENT_IDS, Some(json!(self.model_recent_ids)));
            } else {
                let mut prefs = read_local_json_for_init();
                if !prefs.is_object() {
                    prefs = json!({});
                }
                prefs["recentModels"] = json!(self.model_recent_ids);
                if let Err(error) = write_json_atomic(&kimi_home().join("desktop-prefs.json"), &prefs) {
                    self.status = format!("{}: {error}", t(self.locale(), "mediaPreview.saveFailed"));
                }
            }
        }
    }

    fn model_menu_recent_ids(&self) -> Vec<String> {
        if self.ui_pref.server_mode {
            if let Some(ids) = self.ui_pref.value(UI_PREF_KEY_MODELS_RECENT_IDS) {
                return composer_model_recent_ids(ids);
            }
            if self.ui_pref.imported {
                return Vec::new();
            }
        }
        self.model_recent_ids.clone()
    }

    fn model_menu_current(&self) -> Option<&SessionRow> {
        self.selected.as_ref().and_then(|id| self.sessions.iter().find(|s| &s.id == id))
    }

    fn model_menu_provider_label(&self, provider: &str) -> String {
        crate::packages::app_core::src::lib::model_display::provider_display_name(
            provider, &|key| t(self.locale(), key).to_string(), None,
        )
    }

    fn model_menu_provider(&self) -> String {
        if self.models.iter().any(|m| m.provider == self.model_menu_state.provider) {
            return self.model_menu_state.provider.clone();
        }
        self.model_menu_current().and_then(|s| self.models.iter().find(|m| m.id == s.model))
            .or_else(|| self.models.first()).map(|m| m.provider.clone()).unwrap_or_default()
    }

    fn reset_composer_model_menu(&mut self) {
        self.model_menu_state.opened = true;
        self.model_menu_state.session_id = self.selected.clone();
        self.model_menu_state.provider = self.model_menu_current()
            .and_then(|s| self.models.iter().find(|m| m.id == s.model))
            .or_else(|| self.models.first()).map(|m| m.provider.clone()).unwrap_or_default();
        self.model_menu_state.active_key = self.model_menu_current()
            .map(|s| format!("provider:{}", s.model)).unwrap_or_default();
        self.model_menu_state.detail_model_id = None;
        self.model_menu_state.providers_open = false;
        self.model_menu_state.efforts_open = false;
        self.model_menu_scroll.scroll_to_top_of_item(0);
    }

    pub fn open_composer_model_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model_menu_sync(window, cx);
        self.reset_composer_model_menu();
        let input = self.model_search_in.clone();
        input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        self.show_model_menu = true;
        self.show_attach_menu = false;
        self.show_perm_menu = false;
        cx.notify();
    }

    fn composer_model_menu_rows(&self, cx: &Context<Self>) -> Vec<ComposerModelMenuRow> {
        let locale = self.locale();
        let current = self.model_menu_current().map(|s| s.model.as_str()).unwrap_or("");
        let provider = self.model_menu_provider();
        let query = self.model_search_in.read(cx).value().to_string();
        let groups = composer_model_menu_groups(&self.models, &self.model_menu_recent_ids(), current,
            &provider, &query, |id| self.model_menu_provider_label(id));
        let mut rows = Vec::new();
        let heading = |key: &str, label: String| ComposerModelMenuRow {
            key: key.to_string(), label, secondary: String::new(), action: None, selected: false,
        };
        for (kind, ids, title) in [
            ("recent", groups.recent, t(locale, "status.recentModels").to_string()),
            (if groups.searching { "search" } else { "provider" }, groups.models,
                if groups.searching { t(locale, "status.searchResults").to_string() }
                else { self.model_menu_provider_label(&provider) }),
        ] {
            if ids.is_empty() {
                continue;
            }
            rows.push(heading(&format!("heading:{kind}"), title));
            for id in ids {
                if let Some(model) = self.models.iter().find(|m| m.id == id) {
                    rows.push(ComposerModelMenuRow {
                        key: format!("{kind}:{id}"),
                        label: if model.label.is_empty() { id.clone() } else { model.label.clone() },
                        secondary: self.model_menu_provider_label(&model.provider),
                        selected: id == current,
                        action: Some(ComposerModelMenuAction::Model(id)),
                    });
                }
            }
        }
        if self.models.is_empty() || (groups.searching && rows.is_empty()) {
            rows.push(heading("empty", t(locale, if self.models.is_empty() {
                "hdr.no_models"
            } else { "status.noMatchingModels" }).to_string()));
        }
        if !groups.searching && !self.models.is_empty() {
            rows.push(ComposerModelMenuRow {
                key: "action:provider".into(), label: t(locale, "status.switchProvider").into(),
                secondary: self.model_menu_provider_label(&provider), selected: false,
                action: Some(ComposerModelMenuAction::Providers),
            });
            if self.model_menu_state.providers_open {
                for id in groups.providers {
                    rows.push(ComposerModelMenuRow {
                        key: format!("provider-option:{id}"), label: self.model_menu_provider_label(&id),
                        secondary: String::new(), selected: id == provider,
                        action: Some(ComposerModelMenuAction::Provider(id)),
                    });
                }
            }
            if let Some(model) = self.models.iter().find(|m| m.id == current) {
                let info = composer_model_thinking_info(model, self.cc_config_models.get(current));
                let supported = model_thinking_availability(Some(&info)) != "unsupported";
                let segments = segments_for(Some(&info));
                let row = self.model_menu_current();
                let level = match row {
                    Some(row) if !row.thinking_enabled => "off".to_string(),
                    Some(row) if !row.thinking_effort.is_empty() => row.thinking_effort.clone(),
                    _ => default_thinking_level_for(Some(&info)),
                };
                let level = if segments.contains(&level) { level }
                    else { default_thinking_level_for(Some(&info)) };
                rows.push(ComposerModelMenuRow {
                    key: "action:effort".into(), label: t(locale, "status.statusThinking").into(),
                    secondary: if supported { effort_label(&level) }
                        else { t(locale, "status.thinkingUnsupported").to_string() },
                    selected: false,
                    action: (supported && segments.len() > 1).then_some(ComposerModelMenuAction::Efforts),
                });
                if supported && self.model_menu_state.efforts_open {
                    rows.push(heading("effort:description", t(locale, "status.thinkingDesc").into()));
                    for segment in segments {
                        rows.push(ComposerModelMenuRow {
                            key: format!("effort:{segment}"), label: effort_label(&segment),
                            secondary: String::new(), selected: segment == level,
                            action: Some(ComposerModelMenuAction::Effort(segment)),
                        });
                    }
                }
            }
        }
        rows
    }

    fn activate_composer_model_row(&mut self, action: ComposerModelMenuAction, cx: &mut Context<Self>) {
        if self.model_menu_state.session_id != self.selected {
            self.show_model_menu = false;
            cx.notify();
            return;
        }
        match action {
            ComposerModelMenuAction::Model(mid) => {
                self.show_model_menu = false;
                if let Some(target) = self.selected.clone().filter(|sid| !sid.is_empty()) {
                    if self.models.iter().any(|model| model.id == mid)
                        && !self.try_model_switch_confirm(&target, &mid, cx)
                    {
                        let _ = self.cmd_tx.send(UiCmd::SetModel(target, mid));
                    }
                } else {
                    self.status = t(self.locale(), "status.select_session").to_string();
                }
            }
            ComposerModelMenuAction::Provider(provider) => {
                if self.models.iter().any(|model| model.provider == provider) {
                    self.model_menu_state.provider = provider;
                    self.model_menu_state.providers_open = false;
                    self.model_menu_state.detail_model_id = None;
                    self.model_menu_state.active_key.clear();
                    self.model_menu_scroll.scroll_to_top_of_item(0);
                }
            }
            ComposerModelMenuAction::Effort(segment) => {
                if let Some(row) = self.model_menu_current() {
                    if let Some(model) = self.models.iter().find(|model| model.id == row.model) {
                        let info = composer_model_thinking_info(model, self.cc_config_models.get(&row.model));
                        if model_thinking_availability(Some(&info)) != "unsupported"
                            && segments_for(Some(&info)).contains(&segment)
                        {
                            let _ = self.cmd_tx.send(UiCmd::SetThinking(
                                row.id.clone(), commit_level(Some(&info), &segment),
                            ));
                        }
                    }
                }
            }
            ComposerModelMenuAction::Providers => {
                self.model_menu_state.providers_open = !self.model_menu_state.providers_open;
                self.model_menu_state.efforts_open = false;
            }
            ComposerModelMenuAction::Efforts => {
                self.model_menu_state.efforts_open = !self.model_menu_state.efforts_open;
                self.model_menu_state.providers_open = false;
            }
        }
        cx.notify();
    }

    fn composer_model_menu_keydown(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform || ev.keystroke.modifiers.alt {
            return;
        }
        let input = self.model_search_in.clone();
        if input.update(cx, |state, cx| state.marked_text_range(window, cx).is_some()) {
            return;
        }
        match key {
            "escape" | "Escape" => {
                if self.model_menu_state.providers_open || self.model_menu_state.efforts_open {
                    self.model_menu_state.providers_open = false;
                    self.model_menu_state.efforts_open = false;
                } else {
                    self.show_model_menu = false;
                }
            }
            "down" | "ArrowDown" | "up" | "ArrowUp" => {
                let rows = self.composer_model_menu_rows(cx);
                let delta = if matches!(key, "up" | "ArrowUp") { -1 } else { 1 };
                if let Some(ix) = next_model_menu_row(&rows, &self.model_menu_state.active_key, delta) {
                    self.model_menu_state.active_key = rows[ix].key.clone();
                    self.model_menu_state.detail_model_id = match &rows[ix].action {
                        Some(ComposerModelMenuAction::Model(id)) => Some(id.clone()),
                        _ => None,
                    };
                    self.model_menu_scroll.scroll_to_item(ix);
                }
            }
            "right" | "ArrowRight" => {
                let rows = self.composer_model_menu_rows(cx);
                let action = rows.iter().find(|row| row.key == self.model_menu_state.active_key)
                    .and_then(|row| row.action.clone());
                match action {
                    Some(ComposerModelMenuAction::Providers) if !self.model_menu_state.providers_open => {
                        self.activate_composer_model_row(ComposerModelMenuAction::Providers, cx);
                    }
                    Some(ComposerModelMenuAction::Efforts) if !self.model_menu_state.efforts_open => {
                        self.activate_composer_model_row(ComposerModelMenuAction::Efforts, cx);
                    }
                    _ => return,
                }
            }
            "left" | "ArrowLeft" if self.model_menu_state.providers_open || self.model_menu_state.efforts_open => {
                self.model_menu_state.active_key = if self.model_menu_state.providers_open {
                    "action:provider".into()
                } else { "action:effort".into() };
                self.model_menu_state.providers_open = false;
                self.model_menu_state.efforts_open = false;
            }
            "enter" | "Enter" => {
                let rows = self.composer_model_menu_rows(cx);
                let row = rows.iter().find(|row| row.key == self.model_menu_state.active_key && row.action.is_some())
                    .or_else(|| rows.iter().find(|row| row.action.is_some()));
                if let Some(action) = row.and_then(|row| row.action.clone()) {
                    self.activate_composer_model_row(action, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub fn composer_model_menu_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.show_model_menu || self.model_menu_state.session_id != self.selected {
            return None;
        }
        let mut items = Vec::new();
        for (ix, row) in self.composer_model_menu_rows(cx).into_iter().enumerate() {
            let Some(action) = row.action else {
                items.push(div().flex_none().px(px(12.)).py(px(6.)).text_size(px(11.)).text_color(th.faint)
                    .child(row.label).when(!row.secondary.is_empty(), |d| d.child(row.secondary))
                    .into_any_element());
                continue;
            };
            let key = row.key.clone();
            let active = key == self.model_menu_state.active_key;
            let model_id = match &action {
                ComposerModelMenuAction::Model(id) => Some(id.clone()),
                _ => None,
            };
            let info_id = model_id.clone();
            let is_action = matches!(action, ComposerModelMenuAction::Providers | ComposerModelMenuAction::Efforts);
            items.push(div().id(("model-menu-row", ix)).flex_none()
                .role(if model_id.is_some() { Role::MenuItemRadio } else { Role::MenuItem })
                .aria_label(row.label.clone()).cursor_pointer().hover(|d| d.bg(th.hover))
                .rounded(px(6.)).px(px(10.)).py(px(5.)).mx(px(4.)).flex().items_center().gap(px(6.))
                .when(row.selected, |d| d.bg(th.accent_soft))
                .when(active, |d| d.bg(th.hover))
                .child(div().flex_1().min_w_0().flex().flex_col()
                    .child(div().truncate().text_size(px(13.)).text_color(th.text).child(row.label))
                    .when(!row.secondary.is_empty(), |d| d.child(div().truncate().text_size(px(11.))
                        .text_color(th.muted).child(row.secondary))))
                .when(row.selected, |d| d.child(div().text_color(th.accent).child("✓")))
                .when(is_action, |d| d.child(svg().path("kimi/chevron-down.svg").size(px(11.)).text_color(th.faint)))
                .when_some(info_id, |d, id| d.child(div().id(("model-menu-info", ix)).px(px(5.))
                    .text_size(px(13.)).text_color(th.muted).child("ⓘ")
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _ev, _w, cx| {
                        cx.stop_propagation();
                        this.model_menu_state.detail_model_id = Some(id.clone());
                        cx.notify();
                    }))))
                .on_mouse_move(cx.listener(move |this, _ev, _w, cx| {
                    if this.model_menu_state.active_key != key {
                        this.model_menu_state.active_key = key.clone();
                        this.model_menu_state.detail_model_id = model_id.clone();
                        cx.notify();
                    }
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _ev, window, cx| {
                    this.activate_composer_model_row(action.clone(), cx);
                    if !this.show_model_menu {
                        let input = this.input.clone();
                        input.update(cx, |state, cx| state.focus(window, cx));
                    }
                }))
                .into_any_element());
        }
        let detail = self.model_menu_state.detail_model_id.as_deref()
            .or_else(|| self.model_menu_current().map(|row| row.model.as_str()))
            .and_then(|id| self.models.iter().find(|model| model.id == id))
            .map(|model| {
                let info = composer_model_thinking_info(model, self.cc_config_models.get(&model.id));
                let label = if model.label.is_empty() { &model.id } else { &model.label };
                let config = self.cc_config_models.get(&model.id);
                let mut details = vec![model.id.clone()];
                let capability_model = crate::packages::app_client::src::lib::model_capabilities::CapabilityModel {
                    max_context_size: config.and_then(|v| v.get("max_context_size").or_else(|| v.get("maxContextSize")))
                        .and_then(Value::as_f64).map(|size| size as i64).unwrap_or(model.max_context_size),
                    capabilities: info.capabilities.clone(),
                };
                details.extend(crate::packages::app_client::src::lib::model_capabilities::model_capability_items(&capability_model)
                    .iter().map(|item| crate::packages::app_components::src::composer::model_menu_shared::model_capability_text(item, self.locale())));
                if model_thinking_availability(Some(&info)) != "unsupported" {
                    details.push(format!("{}: {}", t(self.locale(), "status.statusThinking"),
                        segments_for(Some(&info)).iter().map(|seg| effort_label(seg)).collect::<Vec<_>>().join(", ")));
                }
                crate::packages::app_components::src::composer::ModelCapabilityInfo::model_capability_info_el(
                    label, &self.model_menu_provider_label(&model.provider), &details, th,
                ).mx(px(8.)).mt(px(4.)).into_any_element()
            });
        Some(div().id("model-menu").role(Role::Menu)
            .aria_label(t(self.locale(), "status.switchModel"))
            .relative().w(px(280.)).max_w(px(340.))
            .rounded(px(10.)).bg(th.bg).border_1().border_color(th.line).shadow_sm()
            .flex().flex_col().py(px(4.))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                this.composer_model_menu_keydown(ev, window, cx);
                if !this.show_model_menu {
                    let input = this.input.clone();
                    input.update(cx, |state, cx| state.focus(window, cx));
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|_this, _ev, _w, cx| cx.stop_propagation()))
            .child(div().mx(px(8.)).mb(px(4.)).h(px(30.)).px(px(8.)).rounded(px(7.))
                .border_1().border_color(th.line).bg(th.sidebar_bg).flex().items_center().gap(px(6.))
                .child(svg().path("kimi/search.svg").size(px(13.)).text_color(th.muted))
                .child(div().flex_1().min_w_0().child(Textarea::new(&self.model_search_in)
                    .appearance(false).bordered(false).w_full())))
            .child(div().id("model-menu-list").max_h(px(280.)).overflow_y_scroll()
                .track_scroll(&self.model_menu_scroll).flex().flex_col().children(items))
            .when_some(detail, |d, card| d.child(card))
            .into_any_element())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelMenuSubmenu {
    Provider { trigger_key: String },
    Effort { trigger_key: String },
    SearchEffort { trigger_key: String, model_id: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelMenuNavRow {
    pub key: String,
    pub kind: String,
    pub model_id: Option<String>,
    pub option_id: Option<String>,
    pub disabled: bool,
    pub has_submenu: bool,
}

pub trait ModelSelectMenuHost {
    fn provider_ids(&self) -> Vec<String>;
    fn provider_label(&self, provider_id: &str) -> String;
    fn active_provider(&self) -> String;
    fn current_segments(&self) -> Vec<String>;
    fn model_segments(&self, model_id: &str) -> Vec<String>;
    fn current_effort(&self) -> String;
    fn nav_rows(&self, searching: bool) -> Vec<ModelMenuNavRow>;
    fn emit_select_model(&mut self, model_id: &str, effort: Option<&str>, from_search: bool);
    fn emit_select_provider(&mut self, provider_id: &str);
    fn emit_select_effort(&mut self, effort: &str);
    fn emit_select_option(&mut self, option_id: &str);
    fn emit_dismiss(&mut self);
    fn focus_search(&mut self);
    fn scroll_row_into_view(&mut self, key: &str);
}

#[derive(Default)]
pub struct DesktopModelSelectMenuHost {
    pub active: String,
    pub effort: String,
    pub search_focused: bool,
    pub dismissed: bool,
}

impl ModelSelectMenuHost for DesktopModelSelectMenuHost {
    fn provider_ids(&self) -> Vec<String> { Vec::new() }
    fn provider_label(&self, provider_id: &str) -> String { provider_id.to_string() }
    fn active_provider(&self) -> String { self.active.clone() }
    fn current_segments(&self) -> Vec<String> { Vec::new() }
    fn model_segments(&self, _model_id: &str) -> Vec<String> { Vec::new() }
    fn current_effort(&self) -> String { self.effort.clone() }
    fn nav_rows(&self, _searching: bool) -> Vec<ModelMenuNavRow> { Vec::new() }
    fn emit_select_model(&mut self, _model_id: &str, _effort: Option<&str>, _from_search: bool) {}
    fn emit_select_provider(&mut self, provider_id: &str) { self.active = provider_id.to_string(); }
    fn emit_select_effort(&mut self, effort: &str) { self.effort = effort.to_string(); }
    fn emit_select_option(&mut self, _option_id: &str) {}
    fn emit_dismiss(&mut self) { self.dismissed = true; }
    fn focus_search(&mut self) { self.search_focused = true; }
    fn scroll_row_into_view(&mut self, _key: &str) {}
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelSelectMenuController {
    pub query: String,
    pub active_key: String,
    pub submenu: Option<ModelMenuSubmenu>,
    pub submenu_index: usize,
    pub hover_model_key: Option<String>,
    pub hover_model_id: Option<String>,
    pub hover_timer_active: bool,
    pub submenu_timer_active: bool,
    pub flyout_top: f64,
    pub flyout_side: String,
}

impl ModelSelectMenuController {
    pub fn option_row(option_id: &str, disabled: bool) -> ModelMenuNavRow {
        ModelMenuNavRow {
            key: format!("option:{option_id}"),
            kind: "option".to_string(),
            model_id: None,
            option_id: Some(option_id.to_string()),
            disabled,
            has_submenu: false,
        }
    }

    pub fn option_row_bindings(&self, option_id: &str, disabled: bool) -> (String, bool, bool) {
        let row = Self::option_row(option_id, disabled);
        (row.key.clone(), self.active_key == row.key, row.disabled)
    }

    pub fn set_row_element(&self, key: &str) -> String {
        key.to_string()
    }

    pub fn clear_hover_timer(&mut self) {
        self.hover_timer_active = false;
    }

    pub fn clear_submenu_timer(&mut self) {
        self.submenu_timer_active = false;
    }

    pub fn hide_hover_card(&mut self) {
        self.clear_hover_timer();
        self.hover_model_key = None;
        self.hover_model_id = None;
    }

    pub fn schedule_hover_card(&mut self, key: &str, model_id: &str) {
        self.clear_hover_timer();
        self.hover_model_key = Some(key.to_string());
        self.hover_model_id = Some(model_id.to_string());
        self.hover_timer_active = true;
    }

    pub fn open_submenu(&mut self, host: &dyn ModelSelectMenuHost, next: ModelMenuSubmenu) {
        self.clear_submenu_timer();
        self.hide_hover_card();
        if self.submenu.as_ref() == Some(&next) {
            return;
        }
        match &next {
            ModelMenuSubmenu::Effort { .. } => {
                let cur = host.current_effort();
                self.submenu_index = host
                    .current_segments()
                    .iter()
                    .position(|s| s == &cur)
                    .unwrap_or(0);
            }
            ModelMenuSubmenu::Provider { .. } => {
                let cur = host.active_provider();
                self.submenu_index = host
                    .provider_ids()
                    .iter()
                    .position(|p| p == &cur)
                    .unwrap_or(0);
            }
            ModelMenuSubmenu::SearchEffort { .. } => {
                self.submenu_index = 0;
            }
        }
        self.submenu = Some(next);
    }

    pub fn close_submenu(&mut self) {
        self.clear_submenu_timer();
        self.submenu = None;
    }

    pub fn on_row_enter(&mut self, host: &dyn ModelSelectMenuHost, row: &ModelMenuNavRow) {
        self.active_key = row.key.clone();
        self.clear_submenu_timer();
        self.hide_hover_card();
        if row.disabled {
            self.close_submenu();
            return;
        }
        let searching = !self.query.trim().is_empty();
        if row.kind == "provider" {
            self.open_submenu(host, ModelMenuSubmenu::Provider { trigger_key: row.key.clone() });
        } else if row.kind == "effort" && row.has_submenu {
            self.open_submenu(host, ModelMenuSubmenu::Effort { trigger_key: row.key.clone() });
        } else if let Some(mid) = &row.model_id {
            if searching && row.has_submenu {
                self.open_submenu(
                    host,
                    ModelMenuSubmenu::SearchEffort {
                        trigger_key: row.key.clone(),
                        model_id: mid.clone(),
                    },
                );
            } else {
                self.close_submenu();
                self.schedule_hover_card(&row.key, mid);
            }
        } else {
            self.close_submenu();
        }
    }

    pub fn on_row_leave(&mut self) {
        self.clear_submenu_timer();
        self.hide_hover_card();
    }

    pub fn choose_provider(&mut self, host: &mut dyn ModelSelectMenuHost, provider_id: &str) {
        if let Some(idx) = host.provider_ids().iter().position(|p| p == provider_id) {
            self.submenu_index = idx;
        }
        host.emit_select_provider(provider_id);
    }

    pub fn select_searched_model(
        &mut self,
        host: &mut dyn ModelSelectMenuHost,
        model_id: &str,
        effort: Option<&str>,
    ) {
        self.close_submenu();
        self.hide_hover_card();
        self.query.clear();
        self.active_key = format!("provider:{model_id}");
        host.scroll_row_into_view(&self.active_key);
        host.emit_select_model(model_id, effort, true);
    }

    pub fn choose_submenu_effort(&mut self, host: &mut dyn ModelSelectMenuHost, segment: &str) {
        if let Some(ModelMenuSubmenu::SearchEffort { model_id, .. }) = self.submenu.clone() {
            self.select_searched_model(host, &model_id, Some(segment));
            return;
        }
        if let Some(idx) = host.current_segments().iter().position(|s| s == segment) {
            self.submenu_index = idx;
        }
        host.emit_select_effort(segment);
    }

    pub fn on_row_click(&mut self, host: &mut dyn ModelSelectMenuHost, row: &ModelMenuNavRow) {
        if row.disabled {
            return;
        }
        self.active_key = row.key.clone();
        self.hide_hover_card();
        if row.kind == "provider" {
            if matches!(self.submenu, Some(ModelMenuSubmenu::Provider { .. })) {
                self.close_submenu();
            } else {
                self.open_submenu(host, ModelMenuSubmenu::Provider { trigger_key: row.key.clone() });
            }
            return;
        }
        if row.kind == "effort" {
            if matches!(self.submenu, Some(ModelMenuSubmenu::Effort { .. })) {
                self.close_submenu();
            } else {
                self.open_submenu(host, ModelMenuSubmenu::Effort { trigger_key: row.key.clone() });
            }
            return;
        }
        if let Some(oid) = &row.option_id {
            host.emit_select_option(oid);
            return;
        }
        let Some(mid) = &row.model_id else {
            return;
        };
        if !self.query.trim().is_empty() {
            if row.has_submenu {
                self.open_submenu(
                    host,
                    ModelMenuSubmenu::SearchEffort {
                        trigger_key: row.key.clone(),
                        model_id: mid.clone(),
                    },
                );
            } else {
                self.select_searched_model(host, mid, None);
            }
            return;
        }
        host.emit_select_model(mid, None, false);
    }

    pub fn move_active(&mut self, host: &mut dyn ModelSelectMenuHost, delta: isize) {
        let searching = !self.query.trim().is_empty();
        let rows: Vec<ModelMenuNavRow> = host
            .nav_rows(searching)
            .into_iter()
            .filter(|r| !r.disabled)
            .collect();
        if rows.is_empty() {
            return;
        }
        self.hide_hover_card();
        let len = rows.len() as isize;
        let idx = rows.iter().position(|r| r.key == self.active_key);
        let next_idx = match idx {
            None => if delta > 0 { 0 } else { rows.len() - 1 },
            Some(i) => ((i as isize + delta).rem_euclid(len)) as usize,
        };
        let next = &rows[next_idx];
        self.active_key = next.key.clone();
        if self.submenu.is_some() {
            if next.kind == "provider" {
                self.open_submenu(host, ModelMenuSubmenu::Provider { trigger_key: next.key.clone() });
            } else if next.kind == "effort" && next.has_submenu {
                self.open_submenu(host, ModelMenuSubmenu::Effort { trigger_key: next.key.clone() });
            } else if let Some(mid) = &next.model_id {
                if searching && next.has_submenu {
                    self.open_submenu(
                        host,
                        ModelMenuSubmenu::SearchEffort {
                            trigger_key: next.key.clone(),
                            model_id: mid.clone(),
                        },
                    );
                } else {
                    self.close_submenu();
                }
            } else {
                self.close_submenu();
            }
        }
        host.scroll_row_into_view(&self.active_key);
    }

    pub fn activate_current_row(&mut self, host: &mut dyn ModelSelectMenuHost) {
        let rows = host.nav_rows(!self.query.trim().is_empty());
        let row = rows
            .iter()
            .find(|r| r.key == self.active_key)
            .or_else(|| rows.iter().find(|r| !r.disabled))
            .cloned();
        if let Some(row) = row {
            self.on_row_click(host, &row);
        }
    }

    pub fn on_keydown(&mut self, host: &mut dyn ModelSelectMenuHost, key: &str, has_modifier: bool) -> bool {
        if key == "Escape" {
            if self.submenu.is_some() {
                self.close_submenu();
            } else {
                host.emit_dismiss();
            }
            return true;
        }
        if let Some(sub) = self.submenu.clone() {
            let count = match &sub {
                ModelMenuSubmenu::Provider { .. } => host.provider_ids().len(),
                ModelMenuSubmenu::Effort { .. } => host.current_segments().len(),
                ModelMenuSubmenu::SearchEffort { model_id, .. } => host.model_segments(model_id).len(),
            };
            if key == "ArrowDown" || key == "ArrowUp" {
                if count > 0 {
                    let delta = if key == "ArrowDown" { 1isize } else { -1 };
                    self.submenu_index = ((self.submenu_index as isize + delta).rem_euclid(count as isize)) as usize;
                }
                return true;
            }
            if key == "ArrowLeft" {
                self.close_submenu();
                return true;
            }
            if key == "Enter" {
                match sub {
                    ModelMenuSubmenu::Provider { .. } => {
                        if let Some(pid) = host.provider_ids().get(self.submenu_index).cloned() {
                            self.choose_provider(host, &pid);
                        }
                    }
                    ModelMenuSubmenu::Effort { .. } => {
                        if let Some(seg) = host.current_segments().get(self.submenu_index).cloned() {
                            self.choose_submenu_effort(host, &seg);
                        }
                    }
                    ModelMenuSubmenu::SearchEffort { model_id, .. } => {
                        if let Some(seg) = host.model_segments(&model_id).get(self.submenu_index).cloned() {
                            self.choose_submenu_effort(host, &seg);
                        }
                    }
                }
                return true;
            }
        }
        if key == "ArrowDown" || key == "ArrowUp" {
            self.move_active(host, if key == "ArrowDown" { 1 } else { -1 });
            return true;
        }
        if key == "ArrowRight" {
            let row = host
                .nav_rows(!self.query.trim().is_empty())
                .into_iter()
                .find(|r| r.key == self.active_key);
            if let Some(row) = row.filter(|r| r.has_submenu && !r.disabled) {
                self.on_row_click(host, &row);
                return true;
            }
            return false;
        }
        if key == "Enter" {
            self.activate_current_row(host);
            return true;
        }
        if key.len() == 1 && !has_modifier {
            host.focus_search();
        }
        false
    }

    pub fn sync_flyout_position(&mut self, top: f64, side: &str) {
        self.flyout_top = (top * 100.0).round() / 100.0;
        self.flyout_side = side.to_string();
    }

    pub fn on_main_scroll(&mut self) {
        self.hide_hover_card();
    }
}

#[cfg(test)]
mod composer_model_menu_tests {
    use super::*;

    fn model(id: &str, label: &str, provider: &str) -> ModelInfo {
        ModelInfo {
            id: id.to_string(), label: label.to_string(), provider: provider.to_string(),
            efforts: vec!["low".into(), "high".into()], default_effort: "high".into(),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn groups_current_and_recent_models_without_stale_or_duplicate_entries() {
        let models = vec![model("a", "Alpha", "other"), model("b", "Beta", "managed:kimi-code"),
            model("c", "Gamma", "other"), model("d", "Delta", "other")];
        let groups = composer_model_menu_groups(&models,
            &["missing".into(), "c".into(), "c".into(), "b".into(), "d".into()],
            "a", "other", "  ", str::to_string);
        assert!(!groups.searching);
        assert_eq!(groups.recent, ["a", "c", "b"]);
        assert_eq!(groups.models, ["a", "c", "d"]);
        assert_eq!(groups.providers, ["managed:kimi-code", "other"]);
        let provider = composer_model_menu_groups(&models, &[], "d", "other", "", str::to_string);
        assert_eq!(provider.models, ["d", "a", "c"]);
    }

    #[core::prelude::v1::test]
    fn searches_model_names_raw_ids_and_localized_providers_across_groups() {
        let models = vec![model("first", "Other ÉCLAIR", "p"), model("second", "Éclair Pro", "p"),
            model("raw-id", "Different", "managed:kimi-code")];
        let groups = composer_model_menu_groups(&models, &["first".into()], "first", "p", " éclair ", str::to_string);
        assert!(groups.searching);
        assert!(groups.recent.is_empty());
        assert_eq!(groups.models, ["second", "first"]);
        let raw = composer_model_menu_groups(&models, &[], "", "p", "RAW-ID", str::to_string);
        assert_eq!(raw.models, ["raw-id"]);
        let provider = composer_model_menu_groups(&models, &[], "", "p", "订阅", |id| {
            if id == "managed:kimi-code" { "Kimi 订阅".into() } else { id.into() }
        });
        assert_eq!(provider.models, ["raw-id"]);
    }

    #[core::prelude::v1::test]
    fn search_results_are_bounded_and_empty_results_remain_empty() {
        let models: Vec<_> = (0..12).map(|ix| model(&format!("m{ix}"), "Match", "p")).collect();
        let results = composer_model_menu_groups(&models, &[], "m11", "p", "match", str::to_string);
        assert_eq!(results.models.len(), crate::packages::app_components::src::composer::model_menu_layout::SEARCH_MENU_MAX_ITEMS);
        assert_eq!(results.models.first().map(String::as_str), Some("m0"));
        assert!(composer_model_menu_groups(&models, &[], "m11", "p", "missing", str::to_string).models.is_empty());
        assert!(composer_model_menu_groups(&[], &[], "m11", "p", "", str::to_string).recent.is_empty());
    }

    #[core::prelude::v1::test]
    fn history_only_changes_after_confirmed_session_model_changes() {
        let mut state = ComposerModelMenuState::default();
        let initial = vec![("local-session".into(), "a".into()), ("remote-session".into(), "b".into())];
        assert!(state.observe_models("host-a", &initial).is_empty());
        assert!(state.observe_models("host-a", &initial).is_empty());
        let changed = vec![("local-session".into(), "c".into()), ("remote-session".into(), "b".into())];
        assert_eq!(state.observe_models("host-a", &changed), [("c".to_string(), "a".to_string())]);
        assert!(state.observe_models("host-a", &changed).is_empty());
        let remote = vec![("local-session".into(), "c".into()), ("remote-session".into(), "d".into())];
        assert_eq!(state.observe_models("host-a", &remote), [("d".to_string(), "b".to_string())]);
        assert!(state.observe_models("host-b", &initial).is_empty());
        let removed = vec![("local-session".into(), "a".into())];
        assert!(state.observe_models("host-b", &removed).is_empty());
        assert_eq!(state.session_models.len(), 1);
        assert!(state.observe_models("host-b", &initial).is_empty());
    }

    #[core::prelude::v1::test]
    fn recent_history_normalizes_and_bounds_persisted_ids() {
        assert!(composer_model_recent_ids(&json!({"unexpected": true})).is_empty());
        assert_eq!(composer_model_recent_ids(&json!([null, "", "a", "a", 2, "b"])), ["a", "b"]);
        let ids: Vec<_> = (0..30).map(|ix| format!("m{ix}")).collect();
        let next = composer_model_usage(&ids, "m6", Some("previous"));
        assert_eq!(next.len(), RECENT_MODELS_HISTORY_LIMIT);
        assert_eq!(next[0], "m6");
        assert_eq!(next[1], "previous");
        assert_eq!(next.iter().filter(|id| id.as_str() == "m6").count(), 1);
        let persisted = serde_json::to_string(&next).unwrap();
        assert_eq!(composer_model_recent_ids(&serde_json::from_str(&persisted).unwrap()), next);
    }

    #[core::prelude::v1::test]
    fn effort_actions_respect_capabilities_and_use_existing_commit_rules() {
        let model = model("a", "Alpha", "p");
        let toggle = composer_model_thinking_info(&model, None);
        assert_eq!(segments_for(Some(&toggle)), ["off", "low", "high"]);
        assert_eq!(commit_level(Some(&toggle), "on"), "high");
        assert_eq!(commit_level(Some(&toggle), "off"), "off");
        let always = composer_model_thinking_info(&model,
            Some(&json!({"capabilities": ["always_thinking"], "adaptive_thinking": false})));
        assert_eq!(model_thinking_availability(Some(&always)), "always-on");
        assert_eq!(segments_for(Some(&always)), ["low", "high"]);
        let unsupported = composer_model_thinking_info(&model,
            Some(&json!({"capabilities": [], "adaptiveThinking": false})));
        assert_eq!(model_thinking_availability(Some(&unsupported)), "unsupported");
    }

    #[core::prelude::v1::test]
    fn catalog_capabilities_and_adaptive_thinking_reach_the_live_menu() {
        let catalog = ModelInfo::from_api_value(&json!({
            "model": "catalog-model", "provider": "catalog-provider", "max_context_size": 262144,
            "capabilities": ["always_thinking", "image_in"],
            "support_efforts": ["low", "high"], "default_effort": "high", "adaptive_thinking": false
        })).unwrap();
        let info = composer_model_thinking_info(&catalog, None);
        assert_eq!(info.capabilities, ["always_thinking", "image_in"]);
        assert!(!info.adaptiveThinking);
        assert_eq!(segments_for(Some(&info)), ["low", "high"]);
        assert_eq!(catalog.max_context_size, 262144);
        let override_info = composer_model_thinking_info(&catalog,
            Some(&json!({"capabilities": [], "adaptiveThinking": true})));
        assert!(override_info.capabilities.is_empty());
        assert!(override_info.adaptiveThinking);
    }

    #[core::prelude::v1::test]
    fn keyboard_navigation_skips_headings_disabled_rows_and_wraps() {
        let row = |key: &str, enabled: bool| ComposerModelMenuRow {
            key: key.into(), label: String::new(), secondary: String::new(), selected: false,
            action: enabled.then_some(ComposerModelMenuAction::Model(key.into())),
        };
        let rows = vec![row("heading", false), row("a", true), row("unsupported", false), row("b", true)];
        assert_eq!(next_model_menu_row(&rows, "", 1), Some(1));
        assert_eq!(next_model_menu_row(&rows, "", -1), Some(3));
        assert_eq!(next_model_menu_row(&rows, "a", 1), Some(3));
        assert_eq!(next_model_menu_row(&rows, "a", -1), Some(3));
        assert_eq!(next_model_menu_row(&rows, "b", 1), Some(1));
        assert_eq!(next_model_menu_row(&[], "a", 1), None);
        assert_eq!(next_model_menu_row(&[row("empty", false)], "", 1), None);
    }

    #[core::prelude::v1::test]
    fn menu_copy_uses_existing_bilingual_locale_entries() {
        for locale in [Locale::En, Locale::Zh] {
            for key in ["hdr.no_models", "status.searchModels", "status.recentModels", "status.searchResults",
                "status.noMatchingModels", "status.switchModel", "status.switchProvider", "status.statusThinking",
                "status.thinkingUnsupported", "status.thinkingDesc", "status.select_session",
                "providers.kimiSubscription", "mediaPreview.saveFailed"]
            {
                assert_ne!(t(locale, key), key);
                assert!(!t(locale, key).is_empty());
            }
        }
    }
}
