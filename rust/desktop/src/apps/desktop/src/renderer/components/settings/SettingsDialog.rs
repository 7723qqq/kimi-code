//! Desktop methods ported from renderer/components/settings/SettingsDialog.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use crate::packages::app_components::src::settings::secondary_model_settings::{
    Props as SecondarySettingsProps, SecondaryModelSettingsState,
};
use crate::packages::app_components::src::settings::SecondaryModelPicker::{
    SecondaryModelGroup, SecondaryModelOption, FOLLOW_ID, PROVIDER_PREFIX,
};

#[derive(Clone)]
pub struct SecondarySettingsUi {
    pub settings: SecondaryModelSettingsState,
    pub active_key: String,
    pub effort_for: Option<String>,
    pub remove_pending: Option<String>,
}

impl SecondarySettingsUi {
    pub fn new(config: Option<&Value>, models: &[Value], model_config: Option<&Value>, locale: Locale) -> Self {
        let mut settings = SecondaryModelSettingsState::new(SecondarySettingsProps::default());
        settings.locale = locale;
        let mut state = Self { settings, active_key: FOLLOW_ID.to_string(), effort_for: None, remove_pending: None };
        state.sync(config, models, model_config, locale);
        state
    }

    pub fn sync(&mut self, config: Option<&Value>, models: &[Value], model_config: Option<&Value>, locale: Locale) {
        let mut groups: Vec<SecondaryModelGroup> = Vec::new();
        let mut info = std::collections::HashMap::new();
        for raw in models {
            let Some(model) = ModelInfo::from_api_value(raw) else { continue; };
            if info.contains_key(&model.id) { continue; }
            info.insert(model.id.clone(), crate::packages::app_components::src::composer::model_select_menu::composer_model_thinking_info(
                &model, model_config.and_then(|config| config.get(&model.id)),
            ));
            let option = SecondaryModelOption { id: model.id, label: model.label };
            if let Some(group) = groups.iter_mut().find(|group| group.provider == model.provider) {
                group.options.push(option);
            } else {
                groups.push(SecondaryModelGroup { provider: model.provider, options: vec![option] });
            }
        }
        self.settings.locale = locale;
        self.settings.props = SecondarySettingsProps {
            config: config.filter(|value| !value.is_null()).cloned(), groups, model_info_by_id: info,
        };
        self.settings.sync_from_config(config.filter(|value| !value.is_null()));
    }

    pub fn filtered_groups(&self, query: &str) -> Vec<SecondaryModelGroup> {
        self.settings.picker_groups().into_iter().filter_map(|mut group| {
            let provider = crate::packages::app_core::src::lib::model_display::provider_display_name(
                &group.provider, &|key| t(self.settings.locale, key).to_string(), Some(&self.settings.providers),
            );
            group.options.retain(|option| crate::packages::app_components::src::settings::single_model_effort_picker::matches_filter(
                &option.label, &option.id, &provider, query,
            ));
            (!group.options.is_empty() || query.trim().is_empty()).then_some(group)
        }).collect()
    }

    pub fn option_keys(&self, query: &str) -> Vec<String> {
        crate::packages::app_components::src::settings::SecondaryModelPicker::option_ids(&self.filtered_groups(query))
    }

    pub fn move_active(&mut self, query: &str, delta: isize) {
        let keys = self.option_keys(query);
        let current = keys.iter().position(|key| key == &self.active_key).unwrap_or(0);
        self.active_key = keys[(current as isize + delta).rem_euclid(keys.len() as isize) as usize].clone();
    }

    pub fn activate(&mut self, key: &str) {
        if key == FOLLOW_ID {
            self.settings.on_toggle_follow();
        } else if let Some(provider) = key.strip_prefix(PROVIDER_PREFIX) {
            if self.settings.picker_groups().iter().any(|group| group.provider == provider) {
                self.settings.on_toggle_provider(provider);
            }
        } else if self.settings.is_known_model(key) || self.settings.items.iter().any(|item| item.alias == key) {
            self.settings.on_toggle_model(key);
        }
        self.settings.take_emitted_patches();
        self.remove_pending = None;
    }

    pub fn close_picker(&mut self) -> bool {
        if self.settings.is_empty_selection() { return false; }
        self.settings.picker_open = false;
        true
    }

    pub fn discard_empty(&mut self) {
        self.settings.restore_committed_selection();
        self.settings.picker_open = false;
    }

    pub fn set_effort(&mut self, alias: &str, effort: &str) {
        let allowed = effort.is_empty() || self.settings.effort_options_for(alias).iter().any(|(value, _)| value == effort);
        if allowed && self.settings.supports_thinking(alias) {
            self.settings.on_effort_change(alias, effort);
            self.settings.take_emitted_patches();
            self.effort_for = None;
        }
    }

    pub fn config_patch(&self) -> Option<Value> {
        if self.settings.is_empty_selection() { return None; }
        let next = self.settings.committed_config();
        (self.settings.props.config != next).then(|| {
            crate::packages::app_core::src::lib::secondary_model::to_secondary_model_config_patch(
                self.settings.props.config.as_ref(), next.as_ref(),
            )
        })
    }
}

impl Desktop {

    pub fn managed_persist_recent(&self) {
        let path = kimi_home().join("desktop-prefs.json");
        let mut prefs = read_local_json_for_init();
        if !prefs.is_object() {
            prefs = json!({});
        }
        prefs["recentWorkspaceKeys"] =
            Value::Array(self.managed_recent_keys.iter().cloned().map(Value::String).collect());
        let _ = write_json_atomic(&path, &prefs);
    }

    pub fn managed_record_recent(&mut self, key: Option<&str>) {
        let Some(key) = key.filter(|k| !k.is_empty()) else {
            return;
        };
        let mut next: Vec<String> = vec![key.to_string()];
        next.extend(
            self.managed_recent_keys
                .iter()
                .filter(|k| k.as_str() != key)
                .cloned(),
        );
        next.truncate(10);
        self.managed_recent_keys = next;
        self.managed_persist_recent();
    }

    pub fn managed_clear_workspace_state(&mut self) {
        self.user_menu_submenu = false;
        self.user_menu_usage.invalidate_usage();
        self.managed_workspaces = Vec::new();
        self.managed_workspaces_loaded = false;
        self.managed_workspaces_loading = false;
        self.managed_workspaces_error = None;
        self.managed_switching_key = None;
        self.managed_recent_keys = Vec::new();
        self.managed_persist_recent();
    }

    pub fn managed_has_business(&self) -> bool {
        self.managed_workspaces.iter().any(|w| w.kind == "business")
            || !self.auth_workspace_name.trim().is_empty()
    }

    pub fn managed_current_key(&self) -> Option<String> {
        self.managed_workspaces
            .iter()
            .find(|w| w.current)
            .map(|w| w.key.clone())
    }

    pub fn managed_normalize_nickname(&mut self) {
        let nick = self.auth_nickname.trim().to_string();
        if nick.is_empty() {
            return;
        }
        for w in &mut self.managed_workspaces {
            if w.kind == "personal" && w.name == "Personal" {
                w.name = nick.clone();
            }
        }
    }

    pub fn managed_primary_overflow(&self) -> (Vec<ManagedWorkspaceRow>, Vec<ManagedWorkspaceRow>) {
        let all = &self.managed_workspaces;
        if all.len() <= 3 {
            return (all.clone(), Vec::new());
        }
        let mut picked: Vec<ManagedWorkspaceRow> = Vec::new();
        let mut picked_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut add = |entry: Option<&ManagedWorkspaceRow>| {
            if picked.len() >= 3 {
                return;
            }
            if let Some(e) = entry {
                if picked_keys.insert(e.key.clone()) {
                    picked.push(e.clone());
                }
            }
        };
        add(all.iter().find(|w| w.current));
        for key in &self.managed_recent_keys {
            add(all.iter().find(|w| &w.key == key));
        }
        for entry in all.iter() {
            add(Some(entry));
        }
        let overflow: Vec<ManagedWorkspaceRow> = all
            .iter()
            .filter(|w| !picked_keys.contains(&w.key))
            .cloned()
            .collect();
        (picked, overflow)
    }

    pub fn managed_request_switch(&mut self, row: &ManagedWorkspaceRow, cx: &mut Context<Self>) {
        if row.disabled || self.managed_switching_key.is_some() || row.current {
            return;
        }
        self.user_menu_submenu = false;
        self.settings_data.remove("account");
        self.user_menu_usage.invalidate_usage();
        self.managed_switching_key = Some(row.key.clone());
        let target = if row.kind == "business" {
            json!({ "kind": "business", "business_id": row.business_id })
        } else {
            json!({ "kind": "personal" })
        };
        let _ = self.cmd_tx.send(UiCmd::SwitchManagedWorkspace(target));
        cx.notify();
    }

    pub fn managed_reload(&mut self, cx: &mut Context<Self>) {
        if self.auth_signed_in != Some(true) || self.managed_workspaces_loading {
            return;
        }
        self.managed_workspaces_loading = true;
        let _ = self.cmd_tx.send(UiCmd::FetchManagedWorkspaces);
        cx.notify();
    }

    pub fn managed_ws_initial(name: &str) -> String {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return "W".to_string();
        }
        trimmed
            .chars()
            .next()
            .unwrap_or('W')
            .to_uppercase()
            .to_string()
    }

    pub fn managed_ws_subtitle(&self, w: &ManagedWorkspaceRow) -> String {
        let loc = self.locale();
        if w.kind == "personal" {
            t(loc, "account.personal_workspace").to_string()
        } else if w.disabled {
            t(loc, "account.workspace_disabled_hint").to_string()
        } else {
            t(loc, "account.business_workspace").to_string()
        }
    }

    pub fn managed_ws_row_el(
        &mut self,
        th: Theme,
        w: &ManagedWorkspaceRow,
        ix: usize,
        pad: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let switching = self.managed_switching_key.as_deref() == Some(w.key.as_str());
        let busy_any = self.managed_switching_key.is_some();
        let personal = crate::apps::desktop::src::renderer::components::UserMenuWorkspaceItem::avatar_shape(&w.kind) == "circle";
        let initial = Self::managed_ws_initial(&w.name);
        let subtitle = self.managed_ws_subtitle(w);
        let name = w.name.clone();
        let row = w.clone();
        let mut avatar = div()
            .w(px(24.))
            .h(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(th.muted)
            .bg(th.surface)
            .border_1()
            .border_color(th.line);
        avatar = if personal {
            avatar.rounded_full()
        } else {
            avatar.rounded(px(6.))
        };
        let status_glyph = match crate::apps::desktop::src::renderer::components::UserMenuWorkspaceItem::status_kind(switching, w.current) {
            "spinner" => "…",
            "check" => "✓",
            _ => "",
        };
        let mut item = div()
            .id(("managed-ws-item", ix))
            .min_h(px(50.))
            .px(px(pad))
            .py(px(6.))
            .flex()
            .items_center()
            .gap_2()
            .child(avatar.child(initial))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(if w.disabled { th.faint } else { th.text })
                            .child(name),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(th.faint)
                            .child(subtitle),
                    ),
            )
            .child(
                div()
                    .w(px(18.))
                    .h(px(18.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(th.accent)
                    .child(status_glyph.to_string()),
            );
        if !w.disabled && !busy_any {
            item = item.cursor_pointer().hover(|d| d.bg(th.hover));
        }
        item.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _ev, _w, cx| {
                cx.stop_propagation();
                if this.managed_switching_key.is_some() {
                    return;
                }
                if row.current {
                    this.show_user_menu = false;
                    cx.notify();
                    return;
                }
                this.managed_request_switch(&row, cx);
            }),
        )
        .into_any_element()
    }

    pub fn managed_ws_section_el(&mut self, th: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out: Vec<AnyElement> = Vec::new();
        if self.auth_signed_in != Some(true) || !self.managed_has_business() {
            return out;
        }
        let loc = self.locale();
        out.push(
            div()
                .px(px(12.))
                .pt(px(6.))
                .pb(px(2.))
                .text_size(px(11.))
                .text_color(th.faint)
                .child(t(loc, "account.workspace_section"))
                .into_any_element(),
        );
        let (primary, overflow) = self.managed_primary_overflow();
        if !primary.is_empty() {
            for (ix, w) in primary.iter().enumerate() {
                out.push(self.managed_ws_row_el(th, w, ix, 12., cx));
            }
        } else if self.managed_workspaces_loading {
            out.push(
                div()
                    .h(px(28.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(t(loc, "account.loading_workspaces"))
                    .into_any_element(),
            );
        }
        if self.managed_workspaces_error.is_some() && !self.managed_workspaces_loading {
            let err = self.managed_workspaces_error.clone().unwrap_or_default();
            out.push(
                div()
                    .px(px(12.))
                    .py(px(4.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(th.danger)
                            .child(err),
                    )
                    .child(
                        div()
                            .id("managed-ws-retry")
                            .flex_none()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(6.))
                            .text_size(px(12.))
                            .text_color(th.text)
                            .cursor_pointer()
                            .hover(|d| d.bg(th.hover))
                            .child(t(loc, "account.retry_workspaces"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    this.managed_reload(cx);
                                }),
                            ),
                    )
                    .into_any_element(),
            );
        }
        if !overflow.is_empty() {
            let switching_overflow = self
                .managed_switching_key
                .as_ref()
                .map(|k| overflow.iter().any(|w| &w.key == k))
                .unwrap_or(false);
            let count = overflow.len();
            let expanded = self.user_menu_ws_expanded;
            let orow = div()
                .id("managed-ws-overflow-row")
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(loc, "account.more_workspaces")),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(if switching_overflow {
                            "…".to_string()
                        } else if self.managed_workspaces_loading {
                            "›".to_string()
                        } else {
                            count.to_string()
                        }),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        cx.stop_propagation();
                        this.user_menu_ws_expanded = !this.user_menu_ws_expanded;
                        cx.notify();
                    }),
                );
            out.push(orow.into_any_element());
            if expanded {
                out.push(
                    div()
                        .id("managed-ws-search-row")
                        .px(px(12.))
                        .py(px(6.))
                        .border_b(px(1.))
                        .border_color(th.line)
                        .child(
                            Textarea::new(&self.ws_menu_search)
                                .appearance(false)
                                .bordered(false)
                                .w_full(),
                        )
                        .into_any_element(),
                );
                let q = self
                    .ws_menu_search
                    .read(cx)
                    .value()
                    .trim()
                    .to_lowercase();
                let filtered: Vec<ManagedWorkspaceRow> = overflow
                    .iter()
                    .filter(|w| q.is_empty() || w.name.to_lowercase().contains(&q))
                    .cloned()
                    .collect();
                if filtered.is_empty() {
                    out.push(
                        div()
                            .px(px(12.))
                            .py(px(8.))
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .child(t(loc, "account.no_matching_workspaces")),
                            )
                            .child(
                                div()
                                    .id("managed-ws-clear-search")
                                    .flex_none()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded(px(6.))
                                    .text_size(px(12.))
                                    .text_color(th.text)
                                    .cursor_pointer()
                                    .hover(|d| d.bg(th.hover))
                                    .child(t(loc, "account.clear_search"))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, window, cx| {
                                            cx.stop_propagation();
                                            this.ws_menu_search
                                                .update(cx, |state, cx| {
                                                    state.set_value("", window, cx)
                                                });
                                            cx.notify();
                                        }),
                                    ),
                            )
                            .into_any_element(),
                    );
                } else {
                    for (ix, w) in filtered.iter().enumerate() {
                        out.push(self.managed_ws_row_el(th, w, 100 + ix, 12., cx));
                    }
                }
            }
        }
        out.push(div().h(px(1.)).mx(px(8.)).my(px(4.)).bg(th.line).into_any_element());
        out
    }
    pub fn settings_scalar_rows(v: &Value) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        if let Some(obj) = v.as_object() {
            for (k, val) in obj {
                let text = match val {
                    Value::String(s) => s.clone(),
                    Value::Bool(b) => b.to_string(),
                    Value::Number(n) => n.to_string(),
                    _ => continue,
                };
                if !text.is_empty() {
                    rows.push((k.clone(), text));
                }
            }
        }
        rows
    }

    pub fn settings_array(data: &Value, keys: &[&str]) -> Vec<Value> {
        if let Some(arr) = data.as_array() {
            return arr.clone();
        }
        for key in keys {
            if let Some(arr) = data.get(*key).and_then(Value::as_array) {
                return arr.clone();
            }
        }
        Vec::new()
    }

    pub fn settings_pick(v: &Value, keys: &[&str]) -> String {
        for k in keys {
            if let Some(s) = v.get(*k).and_then(Value::as_str) {
                if !s.is_empty() {
                    return s.to_string();
                }
            }
        }
        String::new()
    }

    pub fn locale(&self) -> Locale {
        Locale::parse(&self.ui_locale)
    }

    pub fn tr(&self, key: &str) -> &'static str {
        t(self.locale(), key)
    }

    pub fn tr_text(&self, zh: &str) -> String {
        translate_text(self.locale(), zh)
    }

    pub fn tm_write_pref(&self, key: &str, value: Value) {
        let path = kimi_home().join("desktop-prefs.json");
        let mut prefs = read_local_json_for_init();
        if !prefs.is_object() {
            prefs = json!({});
        }
        prefs
            .as_object_mut()
            .unwrap()
            .insert(key.to_string(), value);
        let _ = write_json_atomic(&path, &prefs);
    }

    pub fn tm_step_font_scale(&mut self, delta: i32) {
        let cur = read_local_json_for_init()
            .get("fontScale")
            .and_then(Value::as_str)
            .unwrap_or("medium")
            .to_string();
        let scales = ["small", "medium", "large", "xlarge"];
        let ix = scales.iter().position(|s| *s == cur.as_str()).unwrap_or(1) as i32;
        let next = (ix + delta).clamp(0, 3) as usize;
        self.tm_write_pref(
            "fontScale",
            Value::String(scales[next].to_string()),
        );
    }

    pub fn tm_edit_action(&mut self, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            "undo" => {
                if let Some(prev) = self.input_undo_stack.pop() {
                    let current = self.input.read(cx).value().to_string();
                    self.input_redo_stack.push(current);
                    self.input_last_value = prev.clone();
                    let input = self.input.clone();
                    input.update(cx, |st, cx| st.set_value(&prev, window, cx));
                }
            }
            "redo" => {
                if let Some(next) = self.input_redo_stack.pop() {
                    let current = self.input.read(cx).value().to_string();
                    self.input_undo_stack.push(current);
                    self.input_last_value = next.clone();
                    let input = self.input.clone();
                    input.update(cx, |st, cx| st.set_value(&next, window, cx));
                }
            }
            "selectAll" => {
                let len = self.input.read(cx).value().len();
                self.input
                    .update(cx, |st, cx| st.set_selected_range(0..len, cx));
            }
            "copy" | "cut" | "delete" => {
                let value = self.input.read(cx).value().to_string();
                let range = self.input.read(cx).selected_range();
                let start = range.start.min(value.len());
                let end = range.end.min(value.len());
                if start >= end {
                    return;
                }
                if action == "copy" || action == "cut" {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        value[start..end].to_string(),
                    ));
                }
                if action != "copy" {
                    let mut next = value.clone();
                    next.replace_range(start..end, "");
                    self.input_last_value = next.clone();
                    let input = self.input.clone();
                    input.update(cx, |st, cx| {
                        st.set_value(&next, window, cx);
                        st.set_selected_range(start..start, cx);
                    });
                }
            }
            "paste" => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let value = self.input.read(cx).value().to_string();
                    let range = self.input.read(cx).selected_range();
                    let start = range.start.min(value.len());
                    let end = range.end.min(value.len());
                    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
                    if is_long_pasted_text(&normalized) {
                        let mut next = value.clone();
                        next.replace_range(start..end, "");
                        self.pending_inline_pills.push(InlinePillEntry {
                            anchor: start,
                            kind: InlinePillKind::Pasted(normalized),
                        });
                        self.input_last_value = next.clone();
                        let input = self.input.clone();
                        input.update(cx, |st, cx| {
                            st.set_value(&next, window, cx);
                            st.set_selected_range(start..start, cx);
                        });
                    } else {
                        let mut next = value.clone();
                        next.replace_range(start..end, &text);
                        let cursor = start + text.len();
                        self.input_last_value = next.clone();
                        let input = self.input.clone();
                        input.update(cx, |st, cx| {
                            st.set_value(&next, window, cx);
                            st.set_selected_range(cursor..cursor, cx);
                        });
                    }
                }
            }
            _ => {}
        }
    }

    pub fn tm_run_action(&mut self, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            "newTerminal" => {
                self.open_panel_page(PanelPage::Terminal, cx);
                if self.panel_open && self.panel_page == PanelPage::Terminal {
                    self.term_new_tab(cx);
                }
            }
            "newBrowserTab" => {
                self.panel_open = true;
                self.panel_page = PanelPage::Browser;
                self.browser_new_tab(window, cx);
            }
            "newChat" => {
                let req = self.new_session_worktree_request();
                let _ = self
                    .cmd_tx
                    .send(UiCmd::NewSession(self.swarm_on, self.tower_on, req));
            }
            "openFolder" => {
                self.open_panel_page(PanelPage::Settings, cx);
                self.settings_section = "workspaces".to_string();
                self.settings_error = None;
                let _ = self.cmd_tx.send(UiCmd::FsBrowse(None));
            }
            "closeWindow" => {
                let _ = self.cmd_tx.send(UiCmd::ClearSession);
                self.selected = None;
                self.lines = Vec::new();
                self.view = json!({ "turns": [], "hasMore": false });
                self.loaded = false;
                self.pending = None;
                self.is_running = false;
                self.starting = false;
                self.agents = vec!["main".to_string()];
                self.agent_views.clear();
                self.agent_loaded.clear();
                self.view_agent = "main".to_string();
                self.last_prompt_id = None;
                self.last_prompt_session = None;
                self.prediction = None;
                self.rating = None;
                self.goal_judge = None;
            }
            "openSettings" => {
                self.open_panel_page(PanelPage::Settings, cx);
                self.settings_section = "general".to_string();
                self.settings_error = None;
            }
            "quit" => {
                crate::app::native_lifecycle::request_quit();
            }
            "reloadPage" => {
                self.panel_open = true;
                self.panel_page = PanelPage::Browser;
                self.browser_go(cx);
            }
            "browserAddress" => {
                self.panel_open = true;
                self.panel_page = PanelPage::Browser;
                let handle = self.browser_input.read(cx).focus_handle(cx).clone();
                window.focus(&handle, cx);
            }
            "zoomReset" => {
                self.tm_write_pref(
                    "fontScale",
                    Value::String("medium".to_string()),
                );
            }
            "zoomIn" => self.tm_step_font_scale(1),
            "zoomOut" => self.tm_step_font_scale(-1),
            "toggleTerminal" => {
                if self.panel_open && self.panel_page == PanelPage::Terminal {
                    self.panel_open = false;
                } else {
                    self.open_panel_page(PanelPage::Terminal, cx);
                }
            }
            "toggleFullscreen" => {
                let next = if self.window_mode_pref == "fullscreen" {
                    "windowed"
                } else {
                    "fullscreen"
                };
                self.window_mode_pref = next.to_string();
                self.tm_write_pref(
                    "windowMode",
                    Value::String(next.to_string()),
                );
            }
            "checkUpdates" => {
                self.open_panel_page(PanelPage::Settings, cx);
                self.settings_section = "advanced".to_string();
                self.settings_error = None;
                self.request_manual_update_check(cx);
            }
            "retryConnection" => {
                let _ = self.cmd_tx.send(UiCmd::FetchMeta);
                self.status = "正在重连…".into();
            }
            "openDocs" => {
                open_url("https://www.kimi.com/code/docs/");
            }
            "openConsole" => {
                open_url("https://www.kimi.com/code/console?from=kimi_code_desktop");
            }
            "openFeedback" => {
                self.open_panel_page(PanelPage::Context, cx);
            }
            "exportDiagnostics" => {
                match export_diagnostics_zip(
                    "-",
                    &self.backend.clone(),
                    &self.ui_locale.clone(),
                    &self.theme_scheme.clone(),
                    &self.prevent_sleep_mode.clone(),
                    self.sessions.len(),
                    self.selected.as_deref(),
                    self.shortcut_overrides.len(),
                ) {
                    Ok(path) => {
                        self.status = tr_fmt(
                            self.locale(),
                            "诊断日志已导出: {}",
                            &[(path.to_string_lossy()).to_string()],
                        );
                    }
                    Err(e) => {
                        self.status = format!("导出日志失败: {e}");
                    }
                }
            }
            "openLogsFolder" => {
                let dir = kimi_home().join("logs");
                let _ = std::fs::create_dir_all(&dir);
                open_local_path(&dir.to_string_lossy());
            }
            "about" => {
                self.open_panel_page(PanelPage::Settings, cx);
                self.settings_section = "advanced".to_string();
                self.settings_error = None;
            }
            "copy" | "cut" | "paste" | "delete" | "selectAll" | "undo" | "redo" => {
                self.tm_edit_action(action, window, cx)
            }
            _ => {}
        }
    }

    pub fn settings_act(
        &mut self,
        section: &str,
        method: &str,
        path: String,
        body: Option<Value>,
        cx: &mut Context<Self>,
    ) {
        if method == "POST" && path == "/api/v1/config" {
            self.settings_controller_action(SettingsAction::Config(body.unwrap_or_else(|| json!({}))), cx);
            return;
        }
        self.settings_loading = true;
        self.settings_error = None;
        let _ = self.cmd_tx.send(UiCmd::SettingsAction(
            section.to_string(),
            method.to_string(),
            path,
            body,
        ));
        cx.notify();
    }

    pub fn settings_local(
        &mut self,
        section: &str,
        file: &str,
        value: Value,
        cx: &mut Context<Self>,
    ) {
        if file == "desktop-prefs.json" {
            let previous = self.settings_data.get(section).and_then(|data| data.get("local"));
            let patch: serde_json::Map<String, Value> = value.as_object().into_iter().flatten()
                .filter(|(key, next)| previous.and_then(|previous| previous.get(key.as_str())) != Some(*next))
                .map(|(key, next)| (key.clone(), next.clone())).collect();
            if !patch.is_empty() { self.settings_controller_action(SettingsAction::LocalPreferences(Value::Object(patch)), cx); }
            return;
        }
        self.settings_loading = true;
        self.settings_error = None;
        let _ = self.cmd_tx.send(UiCmd::LocalPrefsSet(
            section.to_string(),
            file.to_string(),
            value,
        ));
        cx.notify();
    }

    pub fn settings_input_el(
        &self,
        input: &Entity<TextareaState>,
        th: Theme,
    ) -> impl IntoElement {
        crate::packages::app_ui::src::components::ui::Field::Props::default().field_el(
            div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.line)
                .px(px(8.))
                .py(px(4.))
                .child(
                    Textarea::new(input)
                        .appearance(false)
                        .bordered(false)
                        .w_full(),
                ),
        )
    }

    pub fn panel_settings_page(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let section = self.settings_section.clone();
        if section == "superagent" && !self.super_events_started {
            self.super_events_started = true;
            let _ = self.cmd_tx.send(UiCmd::SuperEventsStart);
        }
        if !self.settings_loading
            && !self.settings_data.contains_key(&section)
            && !self.settings_fetch_failed.iter().any(|s| s == &section)
        {
            if section == "archived" {
                self.settings_controller_action(SettingsAction::LoadArchived, cx);
            } else {
                self.settings_loading = true;
                let _ = self.cmd_tx.send(UiCmd::SettingsFetch(section.clone()));
            }
        }
        let visible_tab_defs = crate::apps::desktop::src::renderer::lib::settingsTabs::visible_settings_tabs(true, false);
        let can_pick_ws = crate::apps::desktop::src::renderer::lib::nativeWorkspacePicker::can_pick_workspace_directory(true);
        let sections: [&str; 23] = [
            "general",
            "account",
            "agent",
            "mcp",
            "providers",
            "hosts",
            "remote",
            "browser",
            "worktrees",
            "plugins",
            "superagent",
            "shortcuts",
            "advanced",
            "lab",
            "archived",
            "sessionAdmin",
            "skills",
            "workspaces",
            "capabilities",
            "tools",
            "config",
            "locale",
            "health",
        ];
        let tab_glyph = |key: &str| -> &'static str {
            match key {
                "general" => "⚙",
                "account" => "👤",
                "agent" => "✦",
                "mcp" => "⌘",
                "providers" => "◈",
                "hosts" => "⌂",
                "remote" => "⇄",
                "browser" => "◎",
                "worktrees" => "⎇",
                "plugins" => "⊞",
                "superagent" => "⚡",
                "shortcuts" => "⌨",
                "advanced" => "⋯",
                "lab" => "⚗",
                "archived" => "▤",
                "sessionAdmin" => "☰",
                "skills" => "✧",
                "workspaces" => "🗀",
                "capabilities" => "◧",
                "tools" => "⚒",
                "config" => "{}",
                "locale" => "文",
                "health" => "♥",
                _ => "•",
            }
        };
        let settings_query = self
            .settings_search_in
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let filtered_sections: Vec<&str> = sections
            .iter()
            .copied()
            .filter(|key| {
                if settings_query.is_empty() {
                    return true;
                }
                let lbl = t(self.locale(), &format!("tab.{key}")).to_lowercase();
                key.to_lowercase().contains(&settings_query) || lbl.contains(&settings_query)
            })
            .collect();
        let mut tabs = div()
            .id("pf-tabs")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(8.))
            .py(px(8.));
        if filtered_sections.is_empty() {
            tabs = tabs.child(
                div()
                    .px(px(10.))
                    .py(px(16.))
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child("无匹配设置项"),
            );
        }
        for (tix, key) in filtered_sections.iter().copied().enumerate() {
            let label = t(self.locale(), &format!("tab.{key}")).to_string();
            let active = key == section;
            let key_owned = key.to_string();
            tabs = tabs.child(
                div()
                    .id(("settings-tab", tix))
                    .w_full()
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .when(active, |d| {
                        d.bg(th.accent_soft)
                            .text_color(th.accent)
                    })
                    .when(!active, |d| {
                        d.text_color(th.muted)
                            .hover(|d| d.bg(th.hover).text_color(th.text))
                    })
                    .child(
                        div()
                            .w(px(16.))
                            .flex_none()
                            .text_center()
                            .text_size(px(12.))
                            .text_color(if active { th.accent } else { th.faint })
                            .child(tab_glyph(key)),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.settings_controller_action(SettingsAction::Tab(key_owned.clone()), cx);
                        }),
                    ),
            );
        }
        let mut content = div()
            .id("settings-content")
            .w_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .px(px(22.))
            .py(px(18.));
        if self.settings_loading {
            content = content.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(self.tr("settings.loading")),
            );
        }
        if let Some(err) = &self.settings_error {
            content = content.child(
                crate::packages::app_components::src::ErrorBoundary::error_boundary_el(
                    true,
                    err,
                    div().into_any_element(),
                    th,
                ),
            );
        }
        if section == "archived" && self.settings_fetch_failed.iter().any(|failed| failed == "archived") {
            content = content.child(self.settings_btn("archived-retry", &super::settings_host::settings_translation(self.locale(), "common.errorBoundaryRetry", &[]), th, cx, |this, cx| {
                this.settings_fetch_failed.retain(|section| section != "archived");
                this.settings_controller_action(SettingsAction::LoadArchived, cx);
            }));
        }
        if section == "superagent" {
            if let Some(snap) = self.super_snapshot.clone() {
                content = content.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(12.))
                        .border(px(1.))
                        .border_color(th.accent)
                        .bg(th.accent_soft)
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.accent)
                                .child("实时快照已连接"),
                        ),
                );
                let snap_status = snap.get("status").cloned().unwrap_or(Value::Null);
                for (k, v) in Self::settings_scalar_rows(&snap_status) {
                    content = content.child(
                        div()
                            .flex()
                            .gap_2()
                            .px(px(10.))
                            .text_size(px(12.))
                            .child(div().w(px(140.)).flex_none().text_color(th.muted).child(k))
                            .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                    );
                }
                if let Some(tickets) = snap_status.get("tickets") {
                    for (k, v) in Self::settings_scalar_rows(tickets) {
                        content = content.child(
                            div()
                                .flex()
                                .gap_2()
                                .px(px(10.))
                                .text_size(px(12.))
                                .child(div().w(px(140.)).flex_none().text_color(th.muted).child(format!("tickets.{k}")))
                                .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                        );
                    }
                }
            }
            for note in self.super_attentions.clone() {
                content = content.child(
                    div()
                        .px(px(10.))
                        .text_size(px(12.))
                        .text_color(th.danger)
                        .child(format!("⚠ {note}")),
                );
            }
        }
        let data = self.settings_data.get(&section).cloned();
        if let Some(data) = data {
            content = match section.as_str() {
                "account" => self.settings_account(th, &data, cx, content),
                "providers" => self.settings_providers(th, &data, cx, content),
                "mcp" => self.settings_mcp(th, &data, cx, content),
                "plugins" => self.settings_plugins(th, &data, cx, content),
                "general" => self.settings_general(th, &data, cx, content),
                "agent" => self.settings_agent(th, &data, cx, content),
                "browser" => self.settings_browser(th, &data, cx, content),
                "shortcuts" => self.settings_shortcuts(th, &data, cx, content),
                "advanced" => self.settings_advanced(th, &data, cx, content),
                "lab" => self.settings_lab(th, &data, cx, content),
                "archived" => self.settings_archived(th, &data, cx, content),
                "sessionAdmin" => self.settings_session_admin(th, &data, cx, content),
                "skills" => self.settings_skills(th, &data, cx, content),
                "workspaces" => self.settings_workspaces(th, &data, cx, content),
                "worktrees" => self.settings_worktrees_manage(th, &data, cx, content),
                "hosts" => self.settings_hosts(th, &data, cx, content),
                "remote" => self.settings_remote(th, &data, cx, content),
                "capabilities" => self.settings_capabilities(th, &data, cx, content),
                "tools" => self.settings_tools(th, &data, cx, content),
                "config" => self.settings_config(th, &data, cx, content),
                "locale" => self.settings_locale(th, &data, cx, content),
                "health" => self.settings_health(th, &data, cx, content),
                "superagent" => self.settings_superagent(th, &data, cx, content),
                _ => {
                    let mut c = content;
                    for (k, v) in Self::settings_scalar_rows(&data) {
                        c = c.child(
                            div()
                                .flex()
                                .gap_2()
                                .text_size(px(12.))
                                .child(
                                    div()
                                        .w(px(140.))
                                        .flex_none()
                                        .text_color(th.muted)
                                        .child(k),
                                )
                                .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                        );
                    }
                    let pretty = serde_json::to_string_pretty(&data).unwrap_or_default();
                    let truncated: String = pretty.chars().take(3000).collect();
                    c.child(
                        div()
                            .text_size(px(11.))
                            .font_family(code_font_name())
                            .text_color(th.muted)
                            .child(truncated),
                    )
                }
            };
        }
        let section_title = t(self.locale(), &format!("tab.{section}")).to_string();
        let pf_sidebar = div()
            .w(px(196.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(th.sidebar_bg)
            .border_r(px(1.))
            .border_color(th.line)
            .child(
                div()
                    .px(px(14.))
                    .h(px(44.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(th.text_strong)
                            .child(self.tr("settings.title")),
                    )
                    .child(
                        div()
                            .ml_auto()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(5.))
                            .bg(th.accent_soft)
                            .text_size(px(11.))
                            .text_color(th.accent)
                            .child(format!("{}", sections.len())),
                    ),
            )
            .child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .flex_none()
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(
                        div()
                            .h(px(34.))
                            .px(px(9.))
                            .rounded(px(9.))
                            .bg(th.bg)
                            .border(px(1.))
                            .border_color(th.line)
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(svg().path("kimi/search.svg").size(px(13.)).text_color(th.muted))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        Textarea::new(&self.settings_search_in)
                                            .appearance(false)
                                            .bordered(false)
                                            .w_full(),
                                    ),
                            )
                            .when(!settings_query.is_empty(), |box_d| {
                                box_d.child(
                                    div()
                                        .id("pf-search-clear")
                                        .w(px(20.))
                                        .h(px(20.))
                                        .rounded(px(5.))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .text_size(px(12.))
                                        .text_color(th.muted)
                                        .hover(|d| d.bg(th.hover).text_color(th.text))
                                        .child("×")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _ev, window, cx| {
                                                let input = this.settings_search_in.clone();
                                                input.update(cx, |s, cx| {
                                                    s.set_value("", window, cx);
                                                });
                                                cx.notify();
                                            }),
                                        ),
                                )
                            }),
                    ),
            )
            .child(tabs);
        let pf_main = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(th.bg)
            .child(
                div()
                    .h(px(44.))
                    .flex_none()
                    .px(px(22.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(th.text_strong)
                            .child(section_title),
                    )
                    .child(div().flex_1()),
            )
            .child(div().id("settings-scroll").flex_1().min_h_0().min_w_0().overflow_hidden().child(
                crate::packages::app_ui::src::components::ui::ScrollArea::ScrollArea::new(
                    "settings-scroll-area", Default::default(), content,
                ).track_scroll(&self.settings_scroll),
            ))
            .child(
                div()
                    .flex_none()
                    .px(px(20.))
                    .py(px(10.))
                    .bg(th.bg)
                    .border_t(px(1.))
                    .border_color(th.line)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(self.tr("settings.title")),
                    )
                    .child(
                        div()
                            .id("settings-footer-close")
                            .px(px(12.))
                            .py(px(5.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(th.line)
                            .bg(th.bg)
                            .hover(|d| d.bg(th.hover))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(t(self.locale(), "settings.close").to_string())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.settings_controller_action(SettingsAction::Close, cx);
                                }),
                            ),
                    ),
            );
        div()
            .id("settings-page")
            .flex()
            .flex_row()
            .size_full()
            .bg(th.bg)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if !event.keystroke.key.eq_ignore_ascii_case("escape") { return; }
                if crate::packages::app_ui::src::components::ui::Dialog::native_open_dialog_count(window, cx) > 0 { return; }
                if !this.runtime_env_open && this.remote_conflict.is_none() { this.settings_controller_action(SettingsAction::Close, cx); }
                window.prevent_default();
                cx.stop_propagation();
            }))
            .child(pf_sidebar)
            .child(pf_main)
            .into_any_element()
    }

    pub fn settings_btn(
        &self,
        id: &'static str,
        label: &str,
        th: Theme,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Desktop, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let label_owned = i18n::translate_label(self.locale(), label);
        let btn_seq = self.settings_btn_counter.get() + 1;
        self.settings_btn_counter.set(btn_seq);
        div()
            .id((id, btn_seq as usize))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(6.))
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(th.text)
            .child(
                crate::packages::app_ui::src::components::ui::Button::Props {
                    variant: "secondary".to_string(),
                    size: "sm".to_string(),
                    disabled: false,
                    loading: false,
                    danger: false,
                    r#type: "button".to_string(),
                    icon: String::new(),
                    trailingIcon: String::new(),
                    keys: Vec::new(),
                }
                .button_el(label_owned),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _w, cx| {
                    on_click(this, cx);
                }),
            )
    }

    pub fn settings_workspaces(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.workspaces")));
        let ws_entries = Self::settings_array(data, &["items", "workspaces"]);
        if ws_entries.is_empty() {
            col = col.child(
                crate::packages::app_ui::src::components::ui::EmptyState::Props {
                    title: Value::String(t(self.locale(), "sidebar.no_workspaces").to_string()),
                    hint: String::new(),
                    size: "sm".to_string(),
                }
                .empty_state_el(None, None),
            );
        }
        for entry in ws_entries {
            let id = Self::settings_pick(&entry, &["id", "workspace_id"]);
            let name = Self::settings_pick(&entry, &["name", "root", "id"]);
            let root = Self::settings_pick(&entry, &["root"]);
            let kind = Self::settings_pick(&entry, &["kind"]);
            let session_count = entry
                .get("session_count")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let row = div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(svg().path("kimi/folder.svg").size(px(16.)).flex_none().text_color(th.muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().w_full().truncate().text_size(px(12.)).text_color(th.text).child(name.clone()))
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .child(tr_fmt_named(self.locale(), "{root} · {kind} · {session_count} 个会话", &[("root", (root).to_string()), ("kind", (kind).to_string()), ("session_count", (session_count).to_string())])),
                        ),
                )
                .child(
                    crate::packages::app_ui::src::components::ui::MetricBadge::Props {
                        label: Value::Null,
                        muted: true,
                    }
                    .metric_badge_el(session_count.to_string()),
                );
            let mut actions = div().w_full().flex().flex_wrap().items_center().gap_1();
            let trust_target = WorkspaceTrustTarget::new(root.clone(), Some(id.clone()), entry.get("host_id").or_else(|| entry.get("hostId")).and_then(Value::as_str).map(str::to_string));
            if !root.is_empty() {
                let tkey = self.workspace_trust.key(&trust_target);
                if !self.workspace_trust.trusted.contains_key(&tkey)
                    && !self.workspace_trust.errors.contains_key(&tkey)
                    && !self.workspace_trust.pending.contains_key(&tkey)
                {
                    self.fetch_workspace_trust(trust_target.clone(), cx);
                }
                let (chip_key, chip_color): (&'static str, Hsla) =
                    if self.workspace_trust.pending.contains_key(&tkey) {
                        ("workspace.trust.checking", th.muted)
                    } else if self.workspace_trust.errors.contains_key(&tkey) {
                        ("workspace.trust.checkFailed", th.danger)
                    } else {
                        match self.workspace_trust.trusted.get(&tkey) {
                            Some(true) => ("workspace.trust.trusted", th.accent),
                            Some(false) => ("workspace.trust.untrusted", th.muted),
                            None => ("workspace.trust.unknown", th.muted),
                        }
                    };
                actions = actions.child(
                    crate::packages::app_ui::src::components::ui::Badge::Props {
                        variant: "neutral".to_string(),
                        size: "sm".to_string(),
                        dot: true,
                    }
                    .badge_el(
                        crate::packages::app_ui::src::components::ui::Pill::Props {
                            clickable: false,
                            active: false,
                            disabled: false,
                            ariaPressed: false,
                        }
                        .pill_el(t(self.locale(), chip_key)),
                    ),
                );
            }
            if !id.is_empty() {
                let grant_target = trust_target.clone();
                let btn = self.settings_btn("workspace-trust", "信任", th, cx, move |this, cx| {
                    this.request_workspace_trust(grant_target.clone(), Some(true), cx);
                });
                actions = actions.child(btn);
                let revoke_target = trust_target.clone();
                let btn = self.settings_btn("workspace-untrust", "取消信任", th, cx, move |this, cx| {
                    this.request_workspace_trust(revoke_target.clone(), Some(false), cx);
                });
                actions = actions.child(btn);
                let primary_id = id.clone();
                let primary_root = root.clone();
                let btn = self.settings_btn("workspace-primary", "设为主", th, cx, move |this, cx| {
                    this.settings_act(
                        "workspaces",
                        "POST",
                        format!("/api/v1/workspaces/{}/primary", url_escape_segment(&primary_id)),
                        Some(json!({ "path": primary_root })),
                        cx,
                    );
                });
                actions = actions.child(btn);
                let toggle_id = id.clone();
                let btn = self.settings_btn("workspace-worktrees", "工作树", th, cx, move |this, cx| {
                    if this.worktrees_ws.as_deref() == Some(toggle_id.as_str()) {
                        this.worktrees_ws = None;
                        this.worktrees.clear();
                    } else {
                        this.worktrees_ws = Some(toggle_id.clone());
                        let _ = this.cmd_tx.send(UiCmd::WorktreesFetch(toggle_id.clone()));
                    }
                    cx.notify();
                });
                actions = actions.child(btn);
                let delete_id = id.clone();
                let btn = self.settings_btn("workspace-delete", "删除", th, cx, move |this, cx| {
                    this.settings_act(
                        "workspaces",
                        "DELETE",
                        format!("/api/v1/workspaces/{}", url_escape_segment(&delete_id)),
                        None,
                        cx,
                    );
                });
                actions = actions.child(btn);
            }
            col = col.child(div().w_full().min_w_0().flex().flex_col().gap_1().child(row).child(actions));
            if !id.is_empty() && self.worktrees_ws.as_deref() == Some(id.as_str()) {
                if let Some((repo_root, current_root, repo_branch)) =
                    self.wt_listing_meta.clone()
                {
                    let mut ws_dirs = Vec::new();
                    if !repo_root.is_empty() {
                        ws_dirs.push(repo_root.clone());
                    }
                    if !current_root.is_empty() && current_root != repo_root {
                        ws_dirs.push(current_root.clone());
                    }
                    let refresh_id = id.clone();
                    let btn_refresh = self.settings_btn(
                        "worktree-refresh",
                        &t(self.locale(), "wt.refresh").to_string(),
                        th,
                        cx,
                        move |this, cx| {
                            let _ = this
                                .cmd_tx
                                .send(UiCmd::WorktreesFetch(refresh_id.clone()));
                            cx.notify();
                        },
                    );
                    col = col.child(
                        crate::packages::app_components::src::dialogs::WorkspaceEditDialog::workspace_edit_dialog_el(
                            if repo_branch.is_empty() { &name } else { &repo_branch },
                            &ws_dirs,
                            th,
                            vec![btn_refresh.into_any_element()],
                        ),
                    );
                }
                for wt in self.worktrees.clone() {
                    let wt_path = wt.path.clone();
                    let wt_ws = id.clone();
                    let wt_path_open = wt.path.clone();
                    let btn_open = self.settings_btn(
                        "worktree-open-session",
                        &t(self.locale(), "wt.open_session").to_string(),
                        th,
                        cx,
                        move |this, cx| {
                            let _ = this
                                .cmd_tx
                                .send(UiCmd::WorktreeOpenSession(wt_path_open.clone()));
                            cx.notify();
                        },
                    );
                    let wt_path_move = wt.path.clone();
                    let btn_move = self.settings_btn(
                        "worktree-move-session",
                        &t(self.locale(), "wt.move_session").to_string(),
                        th,
                        cx,
                        move |this, cx| {
                            if this.is_running {
                                this.status =
                                    t(this.locale(), "wt.session_busy").to_string();
                                cx.notify();
                                return;
                            }
                            if let Some(sid) = this.selected.clone() {
                                let _ = this.cmd_tx.send(UiCmd::WorktreeMoveSession(
                                    sid,
                                    wt_path_move.clone(),
                                ));
                            }
                            cx.notify();
                        },
                    );
                    let btn_remove = self.settings_btn(
                        "worktree-remove",
                        &t(self.locale(), "wt.confirm_delete").to_string(),
                        th,
                        cx,
                        move |this, cx| {
                            let _ = this.cmd_tx.send(UiCmd::WorktreeInspectRemoval(
                                wt_ws.clone(),
                                wt_path.clone(),
                            ));
                            cx.notify();
                        },
                    );
                    let mut row = div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .px(px(22.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(12.))
                                        .text_color(th.text)
                                        .child(format!(
                                            "{}{}",
                                            if wt.name.is_empty() {
                                                wt.path.clone()
                                            } else {
                                                format!("{} · {}", wt.name, wt.path)
                                            },
                                            if wt.branch.is_empty() {
                                                String::new()
                                            } else {
                                                format!(" · {}", wt.branch)
                                            }
                                        )),
                                ),
                        );
                    let mut badges = div().flex().flex_row().flex_wrap().gap_1();
                    if !wt.branch.is_empty() {
                        badges = badges.child(format!("· {}", wt.branch));
                    }
                    if !wt.head.is_empty() {
                        badges = badges
                            .child(wt.head.chars().take(8).collect::<String>());
                    }
                    if wt.missing {
                        badges = badges.child(
                            div()
                                .text_color(th.warning)
                                .child(t(self.locale(), "wt.missing")),
                        );
                    }
                    if wt.managed {
                        badges = badges.child(t(self.locale(), "wt.managed"));
                    }
                    if wt.current {
                        badges = badges.child(t(self.locale(), "wt.current"));
                    }
                    row = row.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(badges)
                            .child(div().flex_1())
                            .child(btn_open)
                            .child(btn_move)
                            .child(btn_remove),
                    );
                    col = col.child(row);
                }
                if let Some(pending) = self.wt_pending_removal.clone() {
                    let p = pending.clone();
                    let title = t(self.locale(), "wt.delete_title").replace(
                        "{name}",
                        p.get("path").and_then(Value::as_str).unwrap_or(""),
                    );
                    let summary = t(self.locale(), "wt.delete_summary")
                        .replace(
                            "{uncommitted}",
                            &p.get("uncommitted_files")
                                .and_then(Value::as_i64)
                                .unwrap_or(0)
                                .to_string(),
                        )
                        .replace(
                            "{commits}",
                            &p.get("unique_commits")
                                .and_then(Value::as_i64)
                                .unwrap_or(0)
                                .to_string(),
                        )
                        .replace(
                            "{sessions}",
                            &p.get("open_session_ids")
                                .and_then(Value::as_array)
                                .map(|a| a.len())
                                .unwrap_or(0)
                                .to_string(),
                        );
                    let mut confirm_col = div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .px(px(22.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(th.danger)
                                .child(title),
                        )
                        .child(div().text_size(px(12.)).text_color(th.text).child(summary));
                    if p.get("has_submodules").and_then(Value::as_bool) == Some(true) {
                        confirm_col = confirm_col.child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.warning)
                                .child(t(self.locale(), "wt.has_submodules")),
                        );
                    }
                    if p.get("locked").and_then(Value::as_bool) == Some(true) {
                        confirm_col = confirm_col.child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.warning)
                                .child(t(self.locale(), "wt.locked")),
                        );
                    }
                    let discard_label = format!(
                        "{} {}",
                        if self.wt_discard_all { "☑" } else { "☐" },
                        t(self.locale(), "wt.discard_all")
                    );
                    let btn_discard = self.settings_btn(
                        "worktree-discard-all",
                        &discard_label,
                        th,
                        cx,
                        |this, cx| {
                            this.wt_discard_all = !this.wt_discard_all;
                            cx.notify();
                        },
                    );
                    confirm_col = confirm_col.child(btn_discard);
                    let force_label = format!(
                        "{} {}",
                        if self.wt_force { "☑" } else { "☐" },
                        t(self.locale(), "wt.force")
                    );
                    let btn_force = self.settings_btn(
                        "worktree-force",
                        &force_label,
                        th,
                        cx,
                        |this, cx| {
                            this.wt_force = !this.wt_force;
                            cx.notify();
                        },
                    );
                    confirm_col = confirm_col.child(btn_force);
                    let confirm_ws = id.clone();
                    let confirm_path = p
                        .get("path")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let btn_confirm_del = self.settings_btn(
                        "worktree-confirm-delete",
                        &t(self.locale(), "wt.confirm_delete").to_string(),
                        th,
                        cx,
                        move |this, cx| {
                            let _ = this.cmd_tx.send(UiCmd::WorktreeRemove(
                                confirm_ws.clone(),
                                confirm_path.clone(),
                                this.wt_discard_all,
                                this.wt_force,
                            ));
                            this.wt_pending_removal = None;
                            cx.notify();
                        },
                    );
                    let btn_cancel_del = self.settings_btn(
                        "worktree-cancel-delete",
                        &t(self.locale(), "common.cancel").to_string(),
                        th,
                        cx,
                        |this, cx| {
                            this.wt_pending_removal = None;
                            cx.notify();
                        },
                    );
                    confirm_col = confirm_col
                        .child(btn_confirm_del)
                        .child(btn_cancel_del);
                    col = col.child(confirm_col);
                }
                col = col.child(self.settings_input_el(&self.worktree_name_in, th));
                col = col.child(self.settings_input_el(&self.wt_base_in, th));
                col = col.child(self.settings_input_el(&self.wt_branch_in, th));
                let create_ws = id.clone();
                let btn = self.settings_btn("worktree-create", "创建工作树", th, cx, move |this, cx| {
                    let name = this.worktree_name_in.read(cx).value().trim().to_string();
                    let base = this.wt_base_in.read(cx).value().trim().to_string();
                    let branch = this.wt_branch_in.read(cx).value().trim().to_string();
                    let _ = this.cmd_tx.send(UiCmd::WorktreeCreate(create_ws.clone(), name, base, branch));
                    cx.notify();
                });
                col = col.child(btn);
            }
            // add-dir + workspace skills inside expanded workspace row
            if self.worktrees_ws.as_deref() == Some(id.as_str()) {
                col = col.child(self.settings_input_el(&self.ws_adddir_in, th));
                let adddir_ws = id.clone();
                let btn_adddir = self.settings_btn("workspace-add-dir", "添加目录", th, cx, move |this, cx| {
                    let path = this.ws_adddir_in.read(cx).value().trim().to_string();
                    if path.is_empty() {
                        this.settings_error = Some("目录路径不能为空".into());
                        cx.notify();
                        return;
                    }
                    let _ = this.cmd_tx.send(UiCmd::AddWorkspaceDir(adddir_ws.clone(), path));
                    cx.notify();
                });
                col = col.child(btn_adddir);
                let skills_ws = id.clone();
                let btn_skills = self.settings_btn("workspace-skills-toggle", "技能", th, cx, move |this, cx| {
                    if this.ws_skills_ws.as_deref() == Some(skills_ws.as_str()) {
                        this.ws_skills_ws = None;
                        this.ws_skills.clear();
                    } else {
                        this.ws_skills_ws = Some(skills_ws.clone());
                        let _ = this.cmd_tx.send(UiCmd::WorkspaceSkillsFetch(skills_ws.clone()));
                    }
                    cx.notify();
                });
                col = col.child(btn_skills);
                if self.ws_skills_ws.as_deref() == Some(id.as_str()) {
                    for sk in self.ws_skills.clone() {
                        col = col.child(
                            div()
                                .px(px(12.))
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(format!(
                                    "{} · {} · {}",
                                    sk.name, sk.source, sk.workspace_dir
                                )),
                        );
                    }
                }
            }
        }
        col = col.child(self.settings_input_el(&self.workspace_root_in, th));
        let btn_create = self.settings_btn("workspace-create", "添加工作区", th, cx, |this, cx| {
            let root = this.workspace_root_in.read(cx).value().trim().to_string();
            if root.is_empty() {
                this.settings_error = Some("工作区路径不能为空".into());
                cx.notify();
                return;
            }
            this.wl_pending = None;
            let _ = this.cmd_tx.send(UiCmd::WorktreeLookup(root));
            cx.notify();
        });
        col = col.child(btn_create);
        if let Some(wl) = self.wl_pending.clone() {
            let locale = self.locale();
            let mut wl_col = div().flex().flex_col().gap(px(4.));
            wl_col = wl_col.child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.warning)
                    .child(t(locale, "wl.title")),
            );
            let body_text = match &wl.branch {
                Some(branch) => t(locale, "wl.body")
                    .replace("{project}", &wl.project)
                    .replace("{branch}", branch),
                None => t(locale, "wl.body_no_branch").replace("{project}", &wl.project),
            };
            wl_col = wl_col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(body_text),
            );
            if wl.session_count > 0 {
                wl_col = wl_col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(
                            t(locale, "wl.sessions")
                                .replace("{n}", &wl.session_count.to_string()),
                        ),
                );
            }
            let switch_id = wl.existing_id.clone();
            let switch_project = wl.project.clone();
            let btn_switch = self.settings_btn("wl-switch", t(locale, "wl.switch"), th, cx, move |this, cx| {
                this.wl_pending = None;
                if !switch_id.is_empty() {
                    this.worktrees_ws = Some(switch_id.clone());
                    let _ = this.cmd_tx.send(UiCmd::WorktreesFetch(switch_id.clone()));
                }
                this.status =
                    t(this.locale(), "wl.switched").replace("{project}", &switch_project);
                cx.notify();
            });
            let create_path = wl.path.clone();
            let btn_create_anyway = self.settings_btn("wl-create", t(locale, "wl.create"), th, cx, move |this, cx| {
                this.wl_pending = None;
                this.settings_act(
                    "workspaces",
                    "POST",
                    "/api/v1/workspaces".into(),
                    Some(json!({ "root": create_path })),
                    cx,
                );
            });
            let btn_dismiss = self.settings_btn("wl-dismiss", t(locale, "ms.cancel"), th, cx, |this, cx| {
                this.wl_pending = None;
                cx.notify();
            });
            wl_col = wl_col.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(btn_switch)
                    .child(btn_create_anyway)
                    .child(btn_dismiss),
            );
            col = col.child(
                div()
                    .w_full()
                    .rounded(px(12.))
                    .border(px(1.))
                    .border_color(th.warning_bd)
                    .bg(th.warning_soft)
                    .px(px(10.))
                    .py(px(8.))
                    .child(wl_col),
            );
        }
        let btn_cfgdirs = self.settings_btn("workspace-config-dirs", "读取目录配置", th, cx, |this, cx| {
            let root = this.workspace_root_in.read(cx).value().trim().to_string();
            if root.is_empty() {
                this.settings_error = Some("请先填写工作区路径".into());
                cx.notify();
                return;
            }
            this.settings_act(
                "workspaces",
                "GET",
                format!("/api/v1/workspaces/project-config-dirs?root={}", url_escape_segment(&root)),
                None,
                cx,
            );
        });
        col = col.child(btn_cfgdirs);
        if !self.ws_config_dirs.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(tr_fmt(self.locale(), "local.toml 额外目录: {}", &[(self.ws_config_dirs.join("、")).to_string()])),
            );
        }
        let btn_browse = self.settings_btn("workspace-browse", "浏览目录", th, cx, |this, cx| {
            let _ = this.cmd_tx.send(UiCmd::FsBrowse(None));
            let _ = this.cmd_tx.send(UiCmd::FsHome);
            cx.notify();
        });
        col = col.child(btn_browse);
        if !self.fs_home_recent.is_empty() {
            col = col.child(div().text_size(px(12.)).text_color(th.muted).child("最近目录"));
            for recent in self.fs_home_recent.clone() {
                let recent_c = recent.clone();
                let btn = self.settings_btn("workspace-recent", &recent, th, cx, move |this, cx| {
                    this.workspace_root_pending = Some(recent_c.clone());
                    cx.notify();
                });
                col = col.child(btn);
            }
        }
        if let Some(browse) = self.fs_browse.clone() {
            let entries = browse
                .get("entries")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let browse_entries: Vec<crate::packages::app_core::src::api::types::FsBrowseEntry> = entries
                .iter()
                .take(30)
                .filter_map(|e| {
                    let path = e.get("path").and_then(Value::as_str)?;
                    if path.is_empty() {
                        return None;
                    }
                    Some(crate::packages::app_core::src::api::types::FsBrowseEntry {
                        name: e.get("name").and_then(Value::as_str).unwrap_or(path).to_string(),
                        path: path.to_string(),
                        isDir: e.get("isDir").or_else(|| e.get("is_dir")).and_then(Value::as_bool).unwrap_or(true),
                    })
                })
                .collect();
            let cur_path = browse
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let pick_path = cur_path.clone();
            let btn_pick = self.settings_btn("workspace-browse-pick", "选择此目录", th, cx, move |this, cx| {
                this.workspace_root_pending = Some(pick_path.clone());
                cx.notify();
            });
            let selected_paths: Vec<String> = self
                .workspace_root_pending
                .iter()
                .cloned()
                .collect();
            col = col.child(
                crate::packages::app_components::src::dialogs::AddWorkspaceDialog::add_workspace_dialog_el(
                    &cur_path,
                    &browse_entries,
                    &selected_paths,
                    th,
                    vec![btn_pick.into_any_element()],
                ),
            );
            for entry in &browse_entries {
                let nav_path = entry.path.clone();
                let btn = self.settings_btn("workspace-browse-nav", &entry.name, th, cx, move |this, cx| {
                    let _ = this.cmd_tx.send(UiCmd::FsBrowse(Some(nav_path.clone())));
                    cx.notify();
                });
                col = col.child(btn);
            }
        }
        content.child(col)
    }

    pub fn settings_remote(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        use crate::apps::desktop::src::renderer::components::remote_control::{
            RemoteControlDeviceList, RemoteControlPanel, RemoteControlShare,
        };
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.remote")));
        let status_data = data.get("status").cloned().unwrap_or(Value::Null);
        let has_status = status_data.is_object();
        let status_enabled = status_data
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let status_state = status_data.get("state").and_then(Value::as_str);
        let rc_view = RemoteControlPanel::panel_view_state(
            has_status,
            status_enabled,
            status_state,
            self.settings_loading && !has_status,
            self.settings_error.is_some() && !has_status,
            false,
            false,
            false,
            false,
        );
        let enabled = rc_view.enabled;
        for (k, v) in Self::settings_scalar_rows(&status_data) {
            col = col.child(
                div()
                    .flex()
                    .gap_2()
                    .text_size(px(12.))
                    .child(div().w(px(140.)).flex_none().text_color(th.muted).child(k))
                    .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
            );
        }
        let share_url = status_data
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if enabled && !share_url.is_empty() {
            let copy_url = share_url.clone();
            let open_share_url = share_url.clone();
            let copy_label = t(self.locale(), RemoteControlShare::copy_label_key(false)).to_string();
            let btn_copy_share = self.settings_btn("remote-share-copy", &copy_label, th, cx, move |this, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy_url.clone()));
                this.status = t(this.locale(), RemoteControlShare::copy_label_key(true)).to_string();
                cx.notify();
            });
            let btn_open_share = self.settings_btn("remote-share-open", &t(self.locale(), "remoteControl.openLink").to_string(), th, cx, move |_this, _cx| {
                open_url(&open_share_url);
            });
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(12.))
                    .border(px(1.))
                    .border_color(th.line)
                    .bg(th.surface)
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(t(self.locale(), "remoteControl.statusOn").to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .truncate()
                            .child(share_url.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .child(btn_copy_share)
                            .child(btn_open_share),
                    ),
            );
        }
        let toggle_label = if rc_view.opening {
            "正在启用…"
        } else if rc_view.closing {
            "正在禁用…"
        } else if enabled {
            "禁用"
        } else {
            "启用"
        };
        let switch_disabled = rc_view.switch_disabled;
        let btn_toggle = self.settings_btn(
            "remote-toggle",
            toggle_label,
            th,
            cx,
            move |this, cx| {
                if switch_disabled {
                    return;
                }
                match RemoteControlPanel::switch_action(!enabled, this.auth_signed_in == Some(true)) {
                    "login_required" => {
                        this.settings_error = Some(t(this.locale(), "login.requiredTitle").to_string());
                        this.settings_section = "account".to_string();
                        cx.notify();
                    }
                    "enable" => {
                        let _ = this.cmd_tx.send(UiCmd::RemoteSetEnabled(true));
                    }
                    _ => {
                        let _ = this.cmd_tx.send(UiCmd::RemoteSetEnabled(false));
                    }
                }
            },
        );
        col = col.child(btn_toggle);
        {
            let restore_cur = self.remote_restore_pref;
            let should_restore = crate::apps::desktop::src::main::server::remote_control_restore::should_restore_remote_control(
                &crate::apps::desktop::src::main::server::remote_control_restore::RemoteControlRestoreState {
                    restore_enabled: restore_cur,
                    previous_enabled: enabled,
                },
            );
            let restore_disabled = rc_view.restore_disabled;
            let btn_restore = self.settings_btn(
                "remote-restore-pref",
                &tr_fmt(
                    self.locale(),
                    "恢复上次状态: {}",
                    &[(if should_restore || restore_cur { "开" } else { "关" }).to_string()],
                ),
                th,
                cx,
                move |this, cx| {
                    if restore_disabled {
                        return;
                    }
                    this.remote_restore_pref = !restore_cur;
                    let _ = this.cmd_tx.send(UiCmd::LocalPrefsSet(
                        "remote".to_string(),
                        "desktop-prefs.json".to_string(),
                        {
                            let mut cur = read_local_json("desktop-prefs.json");
                            if let Some(obj) = cur.as_object_mut() {
                                obj.insert(
                                    "remoteRestoreState".to_string(),
                                    Value::Bool(!restore_cur),
                                );
                            }
                            cur
                        },
                    ));
                    cx.notify();
                },
            );
            col = col.child(btn_restore);
        }
        if let Some(holder) = self.remote_conflict.clone() {
            let holder_device = holder
                .get("device_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let holder_pid = holder.get("pid").and_then(Value::as_i64).unwrap_or(0);
            let holder_url = holder
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(12.))
                    .border(px(1.))
                    .border_color(th.danger_bd)
                    .bg(th.danger_soft)
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.danger)
                            .child(tr_fmt_named(self.locale(), "远程控制已在另一进程运行（PID {holder_pid}）", &[("holder_pid", (holder_pid).to_string())])),
                    )
                    .when(!holder_url.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .child(holder_url.clone()),
                        )
                    }),
            );
            if !holder_device.is_empty() {
                let takeover_id = holder_device.clone();
                let btn_takeover = self.settings_btn("remote-takeover", "停用对方并接管", th, cx, move |this, cx| {
                    let _ = this.cmd_tx.send(UiCmd::RemoteTakeover(takeover_id.clone()));
                    cx.notify();
                });
                col = col.child(btn_takeover);
            }
            let btn_dismiss = self.settings_btn("remote-conflict-dismiss", "关闭提示", th, cx, |this, cx| {
                this.remote_conflict = None;
                cx.notify();
            });
            col = col.child(btn_dismiss);
        }
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(12.)).text_color(th.muted).child("设备别名"))
                .child(div().flex_1().min_w_0().child(self.settings_input_el(&self.remote_alias_in, th))),
        );
        if let Some(target_id) = self.remote_rename_target.clone() {
            let confirm_id = target_id.clone();
            let btn_confirm = self.settings_btn("remote-rename-confirm", "确认改名", th, cx, move |this, cx| {
                let raw_alias = this.remote_alias_in.read(cx).value().to_string();
                let Some(alias) = RemoteControlDeviceList::validate_rename_alias(&raw_alias) else {
                    this.settings_error = Some("别名不能为空且不超过 50 字".into());
                    cx.notify();
                    return;
                };
                this.remote_rename_target = None;
                this.settings_act(
                    "remote",
                    "PATCH",
                    format!("/api/v1/remote-control/devices/{}", url_escape_segment(&confirm_id)),
                    Some(json!({ "alias": alias })),
                    cx,
                );
            });
            let btn_cancel = self.settings_btn("remote-rename-cancel", "取消", th, cx, |this, cx| {
                this.remote_rename_target = None;
                cx.notify();
            });
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(btn_confirm)
                    .child(btn_cancel),
            );
        }
        {
            let devices_val = data.get("devices");
            let device_entries = devices_val
                .map(|d| Self::settings_array(d, &["devices", "items"]))
                .unwrap_or_default();
            let list_view = RemoteControlDeviceList::device_list_view(
                devices_val.is_some(),
                device_entries.len(),
                self.settings_loading && devices_val.is_none(),
                self.settings_error.is_some() && devices_val.is_none(),
            );
            col = col.child(div().text_size(px(12.)).text_color(th.muted).child(t(self.locale(), "remoteControl.devicesTitle").to_string()));
            match list_view {
                RemoteControlDeviceList::DeviceListView::Loading => {
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.faint)
                            .child(t(self.locale(), "common.loading").to_string()),
                    );
                }
                RemoteControlDeviceList::DeviceListView::LoadError => {
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.danger)
                            .child(self.settings_error.clone().unwrap_or_default()),
                    );
                }
                RemoteControlDeviceList::DeviceListView::Empty => {
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.faint)
                            .child(t(self.locale(), "remoteControl.emptyDevicesTitle").to_string()),
                    );
                }
                RemoteControlDeviceList::DeviceListView::List => {
                    let rc_entries: Vec<crate::packages::app_components::src::sidebar::RcDeviceSwitcher::RcDeviceEntry> =
                        device_entries
                            .iter()
                            .map(|e| crate::packages::app_components::src::sidebar::RcDeviceSwitcher::RcDeviceEntry {
                                device_id: Self::settings_pick(e, &["device_id", "id"]),
                                alias: Self::settings_pick(e, &["alias", "name", "id"]),
                                status: {
                                    let st = Self::settings_pick(e, &["status", "state"]);
                                    if st.is_empty() && e.get("online").and_then(Value::as_bool) == Some(false) {
                                        "offline".to_string()
                                    } else if st.is_empty() {
                                        "online".to_string()
                                    } else {
                                        st
                                    }
                                },
                            })
                            .collect();
                    let online_n = crate::packages::app_components::src::sidebar::RcDeviceSwitcher::online_devices(&rc_entries).len();
                    let offline_n = crate::packages::app_components::src::sidebar::RcDeviceSwitcher::offline_devices(&rc_entries).len();
                    let mobile_entries: Vec<crate::apps::desktop::src::renderer::components::mobile::mobile_devices_view::MobileDeviceEntry> =
                        rc_entries
                            .iter()
                            .map(|e| crate::apps::desktop::src::renderer::components::mobile::mobile_devices_view::MobileDeviceEntry {
                                device_id: e.device_id.clone(),
                                alias: e.alias.clone(),
                                status: e.status.clone(),
                            })
                            .collect();
                    let current_device_id = status_data
                        .get("device_id")
                        .or_else(|| status_data.get("deviceId"))
                        .and_then(Value::as_str);
                    let rc_devices_vec: Vec<crate::packages::app_core::src::lib::rcDevicesApi::RcDevice> =
                        device_entries
                            .iter()
                            .map(|e| crate::packages::app_core::src::lib::rcDevicesApi::RcDevice {
                                device_id: Self::settings_pick(e, &["device_id", "id"]),
                                alias: Self::settings_pick(e, &["alias", "name", "id"]),
                                status: {
                                    let st = Self::settings_pick(e, &["status", "state"]);
                                    if st.is_empty() && e.get("online").and_then(Value::as_bool) == Some(false) {
                                        "offline".to_string()
                                    } else if st.is_empty() {
                                        "online".to_string()
                                    } else {
                                        st
                                    }
                                },
                                platform: Self::settings_pick(e, &["platform", "os"]),
                                client_version: Self::settings_pick(e, &["client_version", "clientVersion", "version"]),
                                local_base_url: Self::settings_pick(e, &["local_base_url", "localBaseUrl"]),
                                created_at: Self::settings_pick(e, &["created_at", "createdAt"]),
                                updated_at: Self::settings_pick(e, &["updated_at", "updatedAt"]),
                                last_remote_access_at: Self::settings_pick(e, &["last_remote_access_at", "lastRemoteAccessAt"]),
                            })
                            .collect();
                    col = col
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(th.faint)
                                .child(format!("{online_n} online · {offline_n} offline")),
                        )
                        .child(
                            crate::packages::app_components::src::sidebar::RcDeviceSwitcher::rc_device_switcher_el(
                                &rc_entries,
                                current_device_id,
                                false,
                                th,
                            ),
                        )
                        .child(
                            crate::apps::desktop::src::renderer::components::remote_control::RemoteControlPanel::remote_control_panel_el(
                                &crate::apps::desktop::src::renderer::components::remote_control::RemoteControlPanel::RemoteControlPanelState {
                                    signed_in: self.auth_signed_in == Some(true),
                                    status: Some(crate::packages::app_core::src::api::types::RemoteControlStatus {
                                        enabled: rc_view.enabled,
                                        state: Self::settings_pick(&status_data, &["state", "status"]),
                                        url: Self::settings_pick(&status_data, &["url", "share_url", "shareUrl"]),
                                        device_id: current_device_id.unwrap_or("").to_string(),
                                        device_name: Self::settings_pick(&status_data, &["device_name", "deviceName"]),
                                        error: Self::settings_pick(&status_data, &["error"]),
                                        conflict: status_data.get("conflict").cloned().unwrap_or(Value::Null),
                                        pid: status_data.get("pid").and_then(Value::as_f64).unwrap_or(0.0),
                                        local_origin: Self::settings_pick(&status_data, &["local_origin", "localOrigin"]),
                                        started_at: status_data.get("started_at").or_else(|| status_data.get("startedAt")).and_then(Value::as_f64).unwrap_or(0.0),
                                    }),
                                    status_error: self.settings_error.clone(),
                                    status_loading: self.settings_loading,
                                    enabling: rc_view.opening,
                                    disabling: rc_view.closing,
                                    conflict: status_data
                                        .get("conflict")
                                        .and_then(crate::apps::desktop::src::renderer::composables::useRemoteControl::holder_from_value),
                                    toggle_error: self.settings_error.clone(),
                                    devices: Some(rc_devices_vec.clone()),
                                    devices_loading: self.settings_loading,
                                    devices_refreshing: false,
                                    devices_error: None,
                                    restore_enabled: self.remote_restore_pref,
                                    restore_state_loading: false,
                                    restore_state_saving: false,
                                    restore_state_error: None,
                                    events: Vec::new(),
                                },
                            ),
                        )
                        .child(
                            crate::apps::desktop::src::renderer::components::remote_control::RemoteControlShare::remote_control_share_el(
                                &crate::apps::desktop::src::renderer::components::remote_control::RemoteControlShare::RemoteControlShareState {
                                    url: share_url.clone(),
                                    source: "settings".to_string(),
                                    qr_data_url: None,
                                    qr_generation: 0,
                                    copied: false,
                                    copy_failed: false,
                                    copied_deadline: None,
                                    events: Vec::new(),
                                },
                            ),
                        )
                        .child(
                            crate::apps::desktop::src::renderer::components::remote_control::RemoteControlDeviceList::remote_control_device_list_el(
                                &crate::apps::desktop::src::renderer::components::remote_control::RemoteControlDeviceList::RemoteControlDeviceListState {
                                    devices: Some(rc_devices_vec),
                                    loading: self.settings_loading,
                                    refreshing: false,
                                    error: self.settings_error.clone(),
                                    current_device_id: current_device_id.map(str::to_string),
                                    menu: crate::packages::app_components::src::composables::useAnchoredMenu::AnchoredMenu::default(),
                                    menu_device: None,
                                    rename: crate::apps::desktop::src::renderer::components::remote_control::RemoteControlDeviceList::DeviceRenameState {
                                        renaming_id: self.remote_rename_target.clone(),
                                        value: self.remote_alias_in.read(cx).value().to_string(),
                                        submitting: false,
                                        failed: false,
                                    },
                                    events: Vec::new(),
                                },
                            ),
                        )
                        .child(
                            crate::apps::desktop::src::renderer::components::mobile::mobile_devices_view::mobile_devices_view_el(
                                &mobile_entries,
                                th,
                            ),
                        );
                    if let Some(ref target_id) = self.remote_rename_target {
                        if let Some(dev) = mobile_entries.iter().find(|d| &d.device_id == target_id) {
                            col = col.child(
                                crate::apps::desktop::src::renderer::components::mobile::mobile_device_detail::mobile_device_detail_el(
                                    &dev.alias,
                                    &dev.status,
                                    th,
                                ),
                            );
                        }
                    }
                    for entry in device_entries {
                        let id = Self::settings_pick(&entry, &["device_id", "id"]);
                        let name = Self::settings_pick(&entry, &["alias", "name", "id"]);
                        let platform = Self::settings_pick(&entry, &["platform", "os"]);
                        let client_ver = Self::settings_pick(&entry, &["client_version", "clientVersion", "version"]);
                        let meta = RemoteControlDeviceList::device_meta(
                            &crate::apps::desktop::src::renderer::components::mobile::device_platform::format_device_platform(&platform),
                            &client_ver,
                        );
                        let is_current = !id.is_empty()
                            && RemoteControlPanel::device_action_target(&id, current_device_id)
                                == "current_device";
                        let mut row = div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(th.text)
                                            .child(if is_current {
                                                format!("{name}（本机）")
                                            } else {
                                                name.clone()
                                            }),
                                    )
                                    .when(!meta.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(th.faint)
                                                .child(meta.clone()),
                                        )
                                    }),
                            );
                        if !id.is_empty() {
                            let rename_id = id.clone();
                            let rename_name = name.clone();
                            let btn = self.settings_btn("remote-rename-device", "重命名", th, cx, move |this, cx| {
                                this.remote_rename_target = Some(rename_id.clone());
                                this.agent_prefill_pending
                                    .push((this.remote_alias_in.clone(), rename_name.clone()));
                                cx.notify();
                            });
                            row = row.child(btn);
                            let dstatus = Self::settings_pick(&entry, &["status", "state"]);
                            let effective_status = if dstatus.is_empty() {
                                if entry.get("online").and_then(Value::as_bool) == Some(false) {
                                    "offline"
                                } else {
                                    "online"
                                }
                            } else {
                                dstatus.as_str()
                            };
                            let action = RemoteControlPanel::device_action_kind(effective_status);
                            if action == "deactivate" || dstatus.is_empty() {
                                let deact_id = id.clone();
                                let btn = self.settings_btn("remote-deactivate", "停用", th, cx, move |this, cx| {
                                    this.settings_act(
                                        "remote",
                                        "POST",
                                        format!(
                                            "/api/v1/remote-control/devices/{}/deactivate",
                                            url_escape_segment(&deact_id)
                                        ),
                                        Some(json!({})),
                                        cx,
                                    );
                                });
                                row = row.child(btn);
                            }
                            if action == "delete" || dstatus.is_empty() {
                                let del_id = id.clone();
                                let btn = self.settings_btn("remote-delete-device", "删除", th, cx, move |this, cx| {
                                    this.settings_act(
                                        "remote",
                                        "DELETE",
                                        format!("/api/v1/remote-control/devices/{}", url_escape_segment(&del_id)),
                                        None,
                                        cx,
                                    );
                                });
                                row = row.child(btn);
                            }
                        }
                        col = col.child(row);
                    }
                }
            }
        }
        content.child(col)
    }

    pub fn settings_capabilities(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.capabilities")));
        for entry in Self::settings_array(data, &["capabilities", "items"]) {
            let id = Self::settings_pick(&entry, &["id", "capability_id"]);
            let name = Self::settings_pick(&entry, &["name", "id"]);
            let status = Self::settings_pick(&entry, &["status", "state"]);
            let mut row = div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(format!(
                            "{}{}",
                            name,
                            if status.is_empty() {
                                String::new()
                            } else {
                                format!(" · {status}")
                            }
                        )),
                );
            if !id.is_empty() {
                let install_id = id.clone();
                let btn = self.settings_btn("capability-install", "安装", th, cx, move |this, cx| {
                    this.settings_act(
                        "capabilities",
                        "POST",
                        format!("/api/v1/capabilities/{}:install", url_escape_segment(&install_id)),
                        Some(json!({})),
                        cx,
                    );
                });
                row = row.child(btn);
                let perm_id = id.clone();
                let btn = self.settings_btn("capability-permissions", "授权", th, cx, move |this, cx| {
                    this.settings_act(
                        "capabilities",
                        "POST",
                        format!(
                            "/api/v1/capabilities/{}:request-permissions",
                            url_escape_segment(&perm_id)
                        ),
                        Some(json!({})),
                        cx,
                    );
                });
                row = row.child(btn);
            }
            col = col.child(row);
        }
        content.child(col)
    }

    pub fn settings_tools(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let _ = cx;
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.tool_catalog")));
        let mut rows: Vec<AnyElement> = Vec::new();
        for entry in Self::settings_array(data, &["tools", "items", "catalog"]) {
            let name = Self::settings_pick(&entry, &["name", "id", "tool_name"]);
            let desc = Self::settings_pick(&entry, &["description", "summary"]);
            rows.push(
                crate::packages::app_components::src::settings::default_tools_row::default_tools_row_el(
                    &name,
                    &desc,
                    th,
                )
                .into_any_element(),
            );
        }
        col = col.child(
            crate::packages::app_components::src::settings::default_tools_setting::default_tools_setting_el(
                crate::packages::app_components::src::settings::default_tools_panel::default_tools_panel_el(
                    rows,
                    th,
                )
                .into_any_element(),
                th,
            ),
        );
        content.child(col)
    }

    pub fn settings_config(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.config")));
        for (k, v) in Self::settings_scalar_rows(data) {
            col = col.child(
                div()
                    .flex()
                    .gap_2()
                    .text_size(px(12.))
                    .child(div().w(px(160.)).flex_none().text_color(th.muted).child(k))
                    .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
            );
        }
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(th.muted)
                .child("编辑配置 JSON 后应用（部分更新）"),
        );
        col = col.child(self.settings_input_el(&self.config_json_in, th));
        let btn_apply = self.settings_btn("config-apply", "应用配置", th, cx, |this, cx| {
            let text = this.config_json_in.read(cx).value().trim().to_string();
            match serde_json::from_str::<Value>(&text) {
                Ok(v) if v.is_object() => {
                    this.settings_act("config", "POST", "/api/v1/config".into(), Some(v), cx);
                }
                _ => {
                    this.settings_error = Some("配置 JSON 无效（须为对象）".into());
                    cx.notify();
                }
            }
        });
        col = col.child(btn_apply);
        content.child(col)
    }

    pub fn settings_locale(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let current = Self::settings_pick(data, &["locale"]);
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(t(self.locale(), "sidebar.language")),
        );
        col = col.child(self.language_switcher_el(th, "settings", cx));
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(tr_fmt(self.locale(), "当前引擎语言: {}", &[(if current.is_empty() { "未知" } else { &current }).to_string()])),
        );
        let btn_en = self.settings_btn("locale-en", "English", th, cx, |this, cx| {
            this.settings_act(
                "locale",
                "POST",
                "/api/v1/locale".into(),
                Some(json!({ "locale": "en" })),
                cx,
            );
        });
        let btn_zh = self.settings_btn("locale-zh", "中文", th, cx, |this, cx| {
            this.settings_act(
                "locale",
                "POST",
                "/api/v1/locale".into(),
                Some(json!({ "locale": "zh" })),
                cx,
            );
        });
        col = col.child(div().flex().gap_1().child(btn_en).child(btn_zh));
        content.child(col)
    }

    pub fn settings_health(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let _ = cx;
        let ok = data.get("ok").and_then(Value::as_bool).unwrap_or(false);
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(
            div()
                .text_size(px(13.))
                .text_color(if ok { th.text } else { th.danger })
                .child(if ok { "后端健康" } else { "后端异常" }),
        );
        if let Some(err) = data.get("error").and_then(Value::as_str) {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.danger)
                    .child(err.to_string()),
            );
        }
        content.child(col)
    }

    pub fn session_admin_submit_on_enter(&mut self, cx: &mut Context<Self>) {
        if crate::packages::app_components::src::admin::SessionAdminView::should_apply_on_enter(self.session_admin_live.workspace_menu_open)
            && self.session_admin_live.running.is_none() {
            self.session_admin_apply_query(cx);
        }
    }

    pub fn session_admin_fetch(&mut self, cx: &mut Context<Self>) {
        if self.session_admin_live.running.is_some() { return; }
        self.session_admin_live.bind(&self.backend);
        let (request, query) = self.session_admin_live.begin_page();
        if let Err(error) = self.cmd_tx.send(UiCmd::SessionAdminFetch(request.clone(), query)) {
            self.session_admin_live.receive_page(&request, Err(error.to_string()));
        }
        cx.notify();
    }

    fn session_admin_apply_query(&mut self, cx: &mut Context<Self>) {
        use crate::packages::app_client::src::client::useSessionAdmin::valid_session_admin_dates;
        if self.session_admin_live.running.is_some() { return; }
        let mut filters = self.session_admin_live.draft.clone();
        filters.updatedFrom = self.session_admin_from.read(cx).value().trim().to_string();
        filters.updatedTo = self.session_admin_to.read(cx).value().trim().to_string();
        self.session_admin_live.draft = filters.clone();
        if !valid_session_admin_dates(&filters) {
            self.session_admin_live.action_error = Some(self.tr("admin.invalidDateRange").into());
            cx.notify();
            return;
        }
        self.session_admin_live.apply_filters(filters);
        self.session_admin_fetch(cx);
    }

    fn session_admin_button(
        &self, id: &'static str, label: &str, enabled: bool, th: Theme, cx: &mut Context<Self>,
        on_click: impl Fn(&mut Desktop, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let seq = self.settings_btn_counter.get() + 1;
        self.settings_btn_counter.set(seq);
        div().id((id, seq as usize)).px(px(8.)).py(px(4.)).rounded(px(6.))
            .bg(if enabled { th.hover } else { th.surface })
            .text_size(px(12.)).text_color(if enabled { th.text } else { th.muted })
            .child(label.to_string()).when(enabled, |button| {
                button.cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, window, cx| {
                    on_click(this, window, cx);
                }))
            })
    }

    pub fn settings_session_admin(
        &mut self,
        th: Theme,
        _data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        use crate::packages::app_components::src::admin::{MultiSelectMenu, SessionAdminPagination, SessionAdminTable, SessionAdminView};
        use crate::packages::app_components::src::admin::page_items::PageItem;
        self.session_admin_live.bind(&self.backend);
        if !self.session_admin_live.state.seeded { self.session_admin_fetch(cx); }
        let admin = self.session_admin_live.clone();
        let sessions = admin.rows.clone();
        let can_act = admin.running.is_none() && !admin.state.loading && !admin.state.materializing_all && admin.error.is_none();
        let can_query = admin.running.is_none();
        let selected_open = admin.state.selection.selected_ids_by_archived(false);
        let selected_done = admin.state.selection.selected_ids_by_archived(true);
        let mut col = div().flex().flex_col().gap_2()
            .child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.sessionAdmin")))
            .child(div().text_size(px(12.)).text_color(th.muted).child(self.tr("admin.subtitle")));
        let mut workspace_options: Vec<MultiSelectMenu::MultiSelectOption> = admin.workspaces.iter().filter_map(|workspace| {
            let id = workspace.get("id").and_then(Value::as_str)?;
            let name = workspace.get("name").and_then(Value::as_str).filter(|name| !name.is_empty())
                .or_else(|| workspace.get("root").and_then(Value::as_str)).unwrap_or(id);
            Some(MultiSelectMenu::MultiSelectOption { id: id.into(), name: name.into() })
        }).collect();
        for id in &admin.draft.workspaceIds {
            if !workspace_options.iter().any(|option| &option.id == id) {
                workspace_options.push(MultiSelectMenu::MultiSelectOption { id: id.clone(), name: id.clone() });
            }
        }
        let (tags, overflow) = MultiSelectMenu::visible_tags_and_overflow(&workspace_options, &admin.draft.workspaceIds);
        let workspace_label = if tags.is_empty() { self.tr("admin.allWorkspaces").to_string() } else {
            let mut label = tags.iter().map(|tag| tag.name.clone()).collect::<Vec<_>>().join(", ");
            if overflow > 0 { label.push_str(&format!(" +{overflow}")); }
            label
        };
        col = col.child(div().flex().items_center().gap_2()
            .child(self.tr("admin.filterWorkspace"))
            .child(self.session_admin_button("admin-workspaces", &workspace_label, can_query, th, cx, |this, _, cx| {
                this.session_admin_live.workspace_menu_open = !this.session_admin_live.workspace_menu_open;
                cx.notify();
            })));
        if admin.workspace_menu_open {
            let query = self.session_admin_workspace_query.read(cx).value().to_string();
            let options = workspace_options.clone();
            let mut menu = div().flex().flex_col().gap_1().p(px(8.)).border(px(1.)).border_color(th.line)
                .child(self.settings_input_el(&self.session_admin_workspace_query, th))
                .child(self.session_admin_button("admin-workspaces-all", self.tr("admin.selectAll"), can_query, th, cx, move |this, _, cx| {
                    this.session_admin_live.draft.workspaceIds = MultiSelectMenu::toggle_all(&options, &this.session_admin_live.draft.workspaceIds);
                    cx.notify();
                }));
            let filtered = MultiSelectMenu::filtered_options(&workspace_options, &query);
            if filtered.is_empty() { menu = menu.child(self.tr("admin.noWorkspaceMatch")); }
            for option in filtered {
                let id = option.id.clone();
                let label = format!("{} {}", if admin.draft.workspaceIds.contains(&id) { "☑" } else { "☐" }, option.name);
                let options = workspace_options.clone();
                menu = menu.child(self.session_admin_button("admin-workspace-option", &label, can_query, th, cx, move |this, _, cx| {
                    this.session_admin_live.draft.workspaceIds = MultiSelectMenu::toggle_option(&options, &this.session_admin_live.draft.workspaceIds, &id);
                    cx.notify();
                }));
            }
            col = col.child(menu);
        }
        let mut filters = div().flex().items_center().flex_wrap().gap_1().child(self.tr("admin.filterStatus"));
        for option in SessionAdminView::status_filter_options(self.locale()) {
            let label = format!("{}{}", if option.value == admin.draft.status { "● " } else { "" }, option.label);
            filters = filters.child(self.session_admin_button("admin-status-option", &label, can_query, th, cx, move |this, _, cx| {
                this.session_admin_live.draft.status = option.value.clone();
                cx.notify();
            }));
        }
        col = col.child(filters);
        let mut times = div().flex().items_center().flex_wrap().gap_1().child(self.tr("admin.filterTime"));
        for option in SessionAdminView::time_filter_options(self.locale()) {
            let label = format!("{}{}", if option.value == admin.time_preset { "● " } else { "" }, option.label);
            times = times.child(self.session_admin_button("admin-time-option", &label, can_query, th, cx, move |this, window, cx| {
                let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_secs_f64() * 1000.).unwrap_or_default();
                let to = SessionAdminView::preset_updated_to(now, &option.value);
                this.session_admin_live.time_preset = option.value.clone();
                this.session_admin_live.draft.updatedFrom.clear();
                this.session_admin_live.draft.updatedTo = to.clone();
                this.session_admin_from.update(cx, |state, cx| state.set_value("", window, cx));
                this.session_admin_to.update(cx, |state, cx| state.set_value(to.clone(), window, cx));
                cx.notify();
            }));
        }
        col = col.child(times).child(div().flex().items_center().gap_1()
            .child(div().w(px(160.)).child(self.settings_input_el(&self.session_admin_from, th)))
            .child("—")
            .child(div().w(px(160.)).child(self.settings_input_el(&self.session_admin_to, th)))
            .child(self.session_admin_button("admin-query", self.tr("admin.query"), can_query, th, cx, |this, _, cx| {
                this.session_admin_live.workspace_menu_open = false;
                this.session_admin_apply_query(cx);
            }))
            .child(self.session_admin_button("admin-reset", self.tr("admin.reset"), can_query, th, cx, |this, window, cx| {
                this.session_admin_live.draft = crate::packages::app_client::src::client::useSessionAdmin::SessionAdminState::default().filters;
                this.session_admin_live.time_preset = "all".into();
                this.session_admin_live.workspace_menu_open = false;
                this.session_admin_from.update(cx, |state, cx| state.set_value("", window, cx));
                this.session_admin_to.update(cx, |state, cx| state.set_value("", window, cx));
                this.session_admin_apply_query(cx);
            }))
            .child(self.session_admin_button("admin-refresh", self.tr("common.refresh"), can_query, th, cx, |this, _, cx| this.session_admin_fetch(cx))));
        if let Some(error) = &admin.error {
            col = col.child(div().text_size(px(12.)).text_color(th.danger).child(error.clone()));
        }
        if let Some(error) = &admin.action_error {
            col = col.child(div().text_size(px(12.)).text_color(th.danger).child(error.clone()));
        }
        let entries: Vec<_> = admin.state.items.iter().map(|item| (item.id.clone(), item.archived)).collect();
        let (page_selected, _) = SessionAdminTable::selection_flags(entries.len(), entries.iter().filter(|(id, _)| admin.state.selection.selected_ids.contains(id)).count());
        let mut selection_bar = div().flex().items_center().flex_wrap().gap_1()
            .child(self.session_admin_button("admin-select-page", &format!("{} {}", if page_selected { "☑" } else { "☐" }, self.tr("admin.selectPageAll")), can_act && !entries.is_empty(), th, cx, move |this, _, cx| {
                this.session_admin_live.selection_changed();
                this.session_admin_live.state.selection.toggle_page(&entries);
                cx.notify();
            }));
        let select_all_label = if admin.state.materializing_all { self.tr("admin.materializingAll").to_string() }
            else if admin.state.selection.all_matching { self.tr("admin.allMatchingSelected").replace("{n}", &admin.state.selection.selected_ids.len().to_string()) }
            else { self.tr("admin.selectAllMatching").replace("{total}", &admin.state.total.to_string()) };
        selection_bar = selection_bar.child(self.session_admin_button("admin-select-matching", &select_all_label, can_act && !admin.state.selection.all_matching && admin.state.total > 0, th, cx, |this, _, cx| {
            if let Some((request, query)) = this.session_admin_live.begin_ids() {
                if let Err(error) = this.cmd_tx.send(UiCmd::SessionAdminSelectAll(request.clone(), query)) {
                    this.session_admin_live.receive_ids(&request, Err(error.to_string()));
                }
            }
            cx.notify();
        }));
        col = col.child(selection_bar);
        if !admin.state.selection.selected_ids.is_empty() || admin.state.materializing_all {
            col = col.child(div().flex().items_center().gap_1().flex_wrap()
                .child(self.tr("admin.batchSelected").replace("{n}", &admin.state.selection.selected_ids.len().to_string()))
                .child(self.session_admin_button("admin-clear-selection", self.tr("admin.clearSelection"), admin.running.is_none(), th, cx, |this, _, cx| {
                    this.session_admin_live.selection_changed();
                    this.session_admin_live.state.selection.clear();
                    cx.notify();
                }))
                .child(self.session_admin_button("admin-archive-selection", &self.tr("admin.markDoneCount").replace("{n}", &selected_open.len().to_string()), can_act && !selected_open.is_empty(), th, cx, move |this, _, cx| {
                    this.session_admin_live.confirm(true, selected_open.clone());
                    cx.notify();
                }))
                .child(self.session_admin_button("admin-restore-selection", &self.tr("admin.reopenCount").replace("{n}", &selected_done.len().to_string()), can_act && !selected_done.is_empty(), th, cx, move |this, _, cx| {
                    this.session_admin_live.confirm(false, selected_done.clone());
                    cx.notify();
                })));
        }
        if let Some(confirmation) = &admin.confirmation {
            let label = self.tr(if confirmation.archived { "admin.confirmArchive" } else { "admin.confirmRestore" })
                .replace("{n}", &confirmation.ids.len().to_string());
            col = col.child(div().flex().items_center().gap_1().flex_wrap()
                .child(div().text_color(th.danger).child(label))
                .child(self.session_admin_button("admin-confirm-run", self.tr("admin.confirm"), can_act, th, cx, |this, _, cx| {
                    if let Some((request, confirmation)) = this.session_admin_live.begin_action() {
                        if let Err(error) = this.cmd_tx.send(UiCmd::SessionAdminRun(request.clone(), confirmation.archived, confirmation.ids)) {
                            this.session_admin_live.receive_action(&request, Err(error.to_string()));
                        }
                    }
                    cx.notify();
                }))
                .child(self.session_admin_button("admin-confirm-cancel", self.tr("admin.cancel"), admin.running.is_none(), th, cx, |this, _, cx| {
                    this.session_admin_live.confirmation = None;
                    cx.notify();
                })));
        }
        if admin.running.is_some() {
            col = col.child(div().text_color(th.muted).child(self.tr("admin.loading")));
        }
        if let Some((archived, outcome)) = &admin.receipt {
            let mut receipt = self.tr(if *archived { "admin.batchDoneToast" } else { "admin.batchReopenedToast" })
                .replace("{n}", &outcome.succeeded.to_string());
            if outcome.failed > 0 { receipt.push_str(&self.tr("admin.batchFailedSuffix").replace("{n}", &outcome.failed.to_string())); }
            col = col.child(div().text_size(px(12.)).text_color(if outcome.failed > 0 { th.danger } else { th.accent }).child(receipt));
        }
        if admin.state.loading {
            col = col.child(div().text_color(th.muted).child(self.tr("admin.loading")));
        } else if sessions.is_empty() && admin.error.is_none() {
            col = col.child(div().text_color(th.muted).child(self.tr("admin.empty")));
        }
        for session in &sessions {
            let sid = session.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let archived = session.get("archived").and_then(Value::as_bool).unwrap_or(false);
            let title = SessionAdminTable::title_of(session.get("title").and_then(Value::as_str).unwrap_or(""), session.get("last_prompt").and_then(Value::as_str), &sid);
            let workspace_id = session.get("workspace_id").and_then(Value::as_str).unwrap_or("");
            let workspace = SessionAdminTable::workspace_name(workspace_options.iter().find(|option| option.id == workspace_id).map(|option| option.name.as_str()), session.get("cwd").and_then(Value::as_str).unwrap_or(""));
            let time = |key| {
                let raw = session.get(key).and_then(Value::as_str).unwrap_or("");
                crate::packages::app_core::src::lib::format_zoned_date_time::parse_iso_secs(raw)
                    .map(|seconds| crate::packages::app_components::src::admin::format_admin_time::format_admin_time(seconds as f64 * 1000.))
                    .unwrap_or_else(|| raw.to_string())
            };
            let checked = admin.state.selection.selected_ids.contains(&sid);
            let toggle_id = sid.clone();
            let open_id = sid.clone();
            let row_id = sid.clone();
            col = col.child(div().flex().items_center().gap_1().border_b(px(1.)).border_color(th.line).py(px(6.))
                .child(self.session_admin_button("admin-toggle-row", if checked { "☑" } else { "☐" }, can_act, th, cx, move |this, _, cx| {
                    this.session_admin_live.selection_changed();
                    this.session_admin_live.state.selection.toggle(&toggle_id, archived);
                    cx.notify();
                }))
                .child(div().flex_1().min_w_0().flex().flex_col().gap_1()
                    .child(div().text_size(px(12.)).text_color(th.text).child(title))
                    .child(div().text_size(px(11.)).text_color(th.muted).child(format!("{}: {workspace}", self.tr("admin.colWorkspace"))))
                    .child(div().text_size(px(11.)).text_color(th.muted).child(format!("{}: {}", self.tr("admin.colUpdated"), time("updated_at"))))
                    .when(archived, |row| row.child(div().text_size(px(11.)).text_color(th.muted).child(format!("{}: {}", self.tr("admin.colCompleted"), time("archived_at"))))))
                .child(div().text_size(px(12.)).text_color(th.muted).child(self.tr(if archived { "admin.statusDone" } else { "admin.statusOpen" })))
                .child(self.session_admin_button("admin-open-row", self.tr("admin.open"), true, th, cx, move |this, _, cx| {
                    this.open_session(open_id.clone(), cx);
                }))
                .child(self.session_admin_button("admin-row-action", self.tr(if archived { "admin.reopen" } else { "admin.markDone" }), can_act, th, cx, move |this, _, cx| {
                    this.session_admin_live.confirm(!archived, vec![row_id.clone()]);
                    cx.notify();
                })));
        }
        let max_page = SessionAdminPagination::total_pages(admin.state.total, admin.state.page_size);
        let mut pagination = div().flex().items_center().flex_wrap().gap_1()
            .child(self.tr("admin.total").replace("{n}", &admin.state.total.to_string()))
            .child(self.session_admin_button("admin-page-prev", self.tr("admin.prevPage"), can_query && admin.state.page > 1, th, cx, |this, _, cx| {
                this.session_admin_live.state.page = this.session_admin_live.state.page.saturating_sub(1).max(1);
                this.session_admin_fetch(cx);
            }));
        for item in SessionAdminPagination::items(admin.state.page, admin.state.total, admin.state.page_size) {
            match item {
                PageItem::Ellipsis => pagination = pagination.child("…"),
                PageItem::Page(page) => {
                    let label = format!("{}{}", if page == admin.state.page { "● " } else { "" }, page);
                    pagination = pagination.child(self.session_admin_button("admin-page-number", &label, can_query && page != admin.state.page, th, cx, move |this, _, cx| {
                        this.session_admin_live.state.page = page;
                        this.session_admin_fetch(cx);
                    }));
                }
            }
        }
        pagination = pagination.child(self.session_admin_button("admin-page-next", self.tr("admin.nextPage"), can_query && admin.state.page < max_page, th, cx, |this, _, cx| {
            this.session_admin_live.state.page += 1;
            this.session_admin_fetch(cx);
        }));
        for &size in SessionAdminPagination::PAGE_SIZE_OPTIONS {
            let label = self.tr("admin.pageSize").replace("{n}", &size.to_string());
            pagination = pagination.child(self.session_admin_button("admin-page-size", &label, can_query && size != admin.state.page_size, th, cx, move |this, _, cx| {
                this.session_admin_live.state.page_size = size;
                this.session_admin_live.state.page = 1;
                this.session_admin_fetch(cx);
            }));
        }
        content.child(col.child(pagination))
    }

    pub fn settings_archived(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.archived")))
                .child(div().flex_1())
                .child(self.settings_input_el(&self.archive_query_in, th)),
        );
        let query = self.archive_query_in.read(cx).value().trim().to_lowercase();
        let workspaces = data
            .get("workspaces")
            .and_then(|w| w.get("items"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let hosts = data.get("hosts").and_then(Value::as_array).cloned().unwrap_or_default();
        let workspace_of = |session: &Value| super::settings_host::archived_workspace_of(session, &workspaces, &hosts);
        let metadata = data.get("items").and_then(Value::as_array).into_iter().flatten().map(workspace_of).collect::<Vec<_>>();
        let ws_label = |key: &str| metadata.iter().find(|entry| entry.0 == key).map(|entry| entry.1.clone()).unwrap_or_else(|| key.to_string());
        // workspace filter cycle button
        let mut ws_keys: Vec<String> = vec!["all".to_string()];
        if let Some(items) = data.get("items").and_then(Value::as_array) {
            for srec in items {
                let key = workspace_of(srec).0;
                if !key.is_empty() && !ws_keys.contains(&key) {
                    ws_keys.push(key);
                }
            }
        }
        if ws_keys.len() > 1 {
            ws_keys[1..].sort_by(|a, b| ws_label(a).cmp(&ws_label(b)));
        }
        let ws_filter_label = if self.archive_ws_filter == "all" {
            "全部工作区".to_string()
        } else {
            ws_label(&self.archive_ws_filter)
        };
        let sort_label = match self.archive_sort.as_str() {
            "created-desc" => "按创建时间",
            "name-asc" => "按名称",
            _ => "按归档时间",
        };
        let keys_for_cycle = ws_keys.clone();
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child({
                    self.settings_btn("archive-ws-filter", &tr_fmt_named(self.locale(), "工作区: {ws_filter_label}", &[("ws_filter_label", (ws_filter_label).to_string())]), th, cx, move |this, cx| {
                        let idx = keys_for_cycle
                            .iter()
                            .position(|k| k == &this.archive_ws_filter)
                            .unwrap_or(0);
                        this.archive_ws_filter = keys_for_cycle[(idx + 1) % keys_for_cycle.len()].clone();
                        cx.notify();
                    })
                })
                .child({
                    let cur_sort = self.archive_sort.clone();
                    self.settings_btn("archive-sort", &tr_fmt_named(self.locale(), "排序: {sort_label}", &[("sort_label", (sort_label).to_string())]), th, cx, move |this, cx| {
                        this.archive_sort = match cur_sort.as_str() {
                            "archived-desc" => "created-desc".to_string(),
                            "created-desc" => "name-asc".to_string(),
                            _ => "archived-desc".to_string(),
                        };
                        cx.notify();
                    })
                }),
        );
        let mut sessions: Vec<Value> = data
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        sessions.retain(|s| {
            if s.get("archived").and_then(Value::as_bool) != Some(true) {
                return false;
            }
            if !query.is_empty() {
                let title = s.get("title").and_then(Value::as_str).unwrap_or("").to_lowercase();
                if !title.contains(&query) {
                    return false;
                }
            }
            if self.archive_ws_filter != "all" {
                let key = workspace_of(s).0;
                if key != self.archive_ws_filter {
                    return false;
                }
            }
            true
        });
        let sort_key = |s: &Value, mode: &str| -> String {
            match mode {
                "created-desc" => s
                    .get("created_at")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                "name-asc" => s
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_lowercase(),
                _ => s
                    .get("archived_at")
                    .or_else(|| s.get("updated_at"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            }
        };
        let sort_mode = self.archive_sort.clone();
        sessions.sort_by(|a, b| {
            let ka = sort_key(a, &sort_mode);
            let kb = sort_key(b, &sort_mode);
            if sort_mode == "name-asc" {
                ka.cmp(&kb)
            } else {
                kb.cmp(&ka)
            }
        });
        // group by workspace key preserving sorted order
        let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
        for s in sessions {
            let key = workspace_of(&s).0;
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, rows)) => rows.push(s),
                None => groups.push((key, vec![s])),
            }
        }
        if groups.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child("暂无已归档会话"),
            );
        }
        for (gkey, rows) in &groups {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(format!("{} · {}", ws_label(gkey), rows.len())),
                    )
                    .children(metadata.iter().find(|entry| &entry.0 == gkey).and_then(|entry| entry.2.as_ref()).map(|path| {
                        div().text_size(px(11.)).text_color(th.faint).child(path.clone())
                    })),
            );
            for s in rows {
                let sid = s.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                let title = s.get("title").and_then(Value::as_str).unwrap_or("(无标题)").to_string();
                let when_raw = s
                    .get("archived_at")
                    .and_then(Value::as_str)
                    .or_else(|| s.get("updated_at").and_then(Value::as_str))
                    .unwrap_or("");
                let when = match (when_raw.get(..10), when_raw.get(11..16)) {
                    (Some(d), Some(t)) => format!("{d} {t}"),
                    _ => when_raw.to_string(),
                };
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(format!("{title} · {when}")),
                    );
                if !sid.is_empty() {
                    let restore_id = sid.clone();
                    let btn = self.settings_btn("archive-restore", "恢复", th, cx, move |this, cx| {
                        this.settings_controller_action(SettingsAction::Restore(restore_id.clone()), cx);
                    });
                    row = row.child(btn);
                    let del_id = sid.clone();
                    let btn = self.settings_btn("archive-delete", "删除", th, cx, move |this, cx| {
                        this.settings_controller_action(SettingsAction::Delete(del_id.clone()), cx);
                    });
                    row = row.child(btn);
                }
                col = col.child(row);
            }
        }
        content.child(col)
    }

    pub fn settings_advanced(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.advanced")));
        let meta = data.get("meta").cloned().unwrap_or(Value::Null);
        let server_version = meta
            .get("server_version")
            .and_then(Value::as_str)
            .unwrap_or("未知")
            .to_string();
        let endpoint = data
            .get("endpoint")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        col = col.child(
            div()
                .flex()
                .gap_2()
                .text_size(px(12.))
                .child(div().w(px(140.)).flex_none().text_color(th.muted).child("应用版本"))
                .child(
                    div()
                        .id("advanced-version-value")
                        .flex_1()
                        .cursor_pointer()
                        .text_color(th.text)
                        .child(env!("CARGO_PKG_VERSION"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                let now = std::time::Instant::now();
                                if now.duration_since(this.version_last_click)
                                    > std::time::Duration::from_secs(2)
                                {
                                    this.version_clicks = 0;
                                }
                                this.version_clicks += 1;
                                this.version_last_click = now;
                                if this.version_clicks >= 10 {
                                    let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
                                    this.runtime_env_open = crate::apps::desktop::src::main::app::runtime_environment::runtime_environment_customization_enabled(&version, packaged);
                                    this.version_clicks = 0;
                                    this.runtime_env_invalid = None;
                                    if !this.runtime_env_open { this.settings_error = Some(t(this.locale(), "settings.runtimeEnvironmentUnavailable").to_string()); }
                                }
                                cx.notify();
                            }),
                        ),
                ),
        );
        col = col.child(
            div()
                .flex()
                .gap_2()
                .text_size(px(12.))
                .child(div().w(px(140.)).flex_none().text_color(th.muted).child("服务端版本"))
                .child(div().flex_1().min_w_0().text_color(th.text).child(server_version.clone()))
                .child({
                    div()
                        .id("advanced-copy-version")
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child("复制")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.settings_controller_action(SettingsAction::CopyVersion, cx);
                            }),
                        )
                }),
        );
        if !endpoint.is_empty() {
            col = col.child(
                div()
                    .flex()
                    .gap_2()
                    .text_size(px(12.))
                    .child(div().w(px(140.)).flex_none().text_color(th.muted).child("服务端地址"))
                    .child(div().flex_1().min_w_0().text_color(th.text).child(endpoint.clone()))
                    .child({
                        div()
                            .id("advanced-copy-endpoint")
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child("复制")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    this.settings_controller_action(SettingsAction::CopyAddress, cx);
                                }),
                            )
                    }),
            );
        }
        col = col.child(self.settings_btn("advanced-pr-preview", t(self.locale(), "settings.prPreviewTitle"), th, cx, |this, cx| {
            this.open_native_pr_preview(None, cx);
        }));
        let check_label = t(self.locale(), if self.update_check_pending { "settings.updateChecking" } else { "settings.checkUpdateBtn" });
        col = col.child(self.settings_btn("advanced-check-updates", check_label, th, cx, |this, cx| {
            this.settings_controller_action(SettingsAction::CheckUpdate, cx);
        }));
        if let Some(message) = &self.update_check_message {
            col = col.child(div().text_size(px(12.)).text_color(th.muted).child(message.clone()));
        }
        let auto_label = format!("{} {}", if self.update_auto_download { "☑" } else { "☐" }, t(self.locale(), "sidebar.updateAutoDownload"));
        col = col.child(self.settings_btn("advanced-auto-download", &auto_label, th, cx, |this, cx| {
            this.settings_controller_action(SettingsAction::AutoDownload(!this.update_auto_download), cx);
        }));
        if self.update_status.state != UpdateState::Idle {
            let update_label = match self.update_status.state {
                UpdateState::Downloaded => t(self.locale(), "sidebar.updateReady").replace("{version}", self.update_status.version.as_deref().unwrap_or("")),
                UpdateState::Downloading => t(self.locale(), "sidebar.updateDownloadingButton").replace("{percent}", &self.update_status.percent.unwrap_or(0).to_string()),
                UpdateState::Error => t(self.locale(), "sidebar.updateRetry").to_string(),
                _ => t(self.locale(), "sidebar.updateDownloadNow").to_string(),
            };
            col = col.child(self.settings_btn("advanced-update-details", &update_label, th, cx, |this, cx| {
                this.update_dialog_open = true;
                cx.notify();
            }));
        }
        // GitHub token
        col = col.child(div().text_size(px(12.)).text_color(th.muted).child("GitHub Token"));
        col = col.child(self.settings_input_el(&self.github_token_in, th));
        let btn_token = self.settings_btn("github-token-save", "保存 Token", th, cx, |this, cx| {
            let token = this.github_token_in.read(cx).value().trim().to_string();
            if token.is_empty() {
                this.settings_error = Some("Token 不能为空".into());
                cx.notify();
                return;
            }
            this.settings_controller_action(SettingsAction::GitHubToken(token), cx);
        });
        col = col.child(btn_token);
        // Local toggles via settings_local on desktop-prefs.json
        let local = data.get("local").cloned().unwrap_or_else(|| json!({}));
        let debug_on = local.get("debug").and_then(Value::as_bool).unwrap_or(false);
        let sr_on = local
            .get("terminalScreenReader")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let local_for_debug = local.clone();
        let btn_debug = self.settings_btn(
            "advanced-debug",
            &tr_fmt(self.locale(), "调试追踪: {}", &[(if debug_on { "开" } else { "关" }).to_string()]),
            th,
            cx,
            move |this, cx| {
                let mut next = local_for_debug.clone();
                if let Some(obj) = next.as_object_mut() {
                    obj.insert("debug".to_string(), Value::Bool(!debug_on));
                }
                this.settings_local("advanced", "desktop-prefs.json", next, cx);
            },
        );
        col = col.child(btn_debug);
        let local_for_sr = local.clone();
        let btn_sr = self.settings_btn(
            "advanced-screen-reader",
            &tr_fmt(self.locale(), "终端屏幕阅读器: {}", &[(if sr_on { "开" } else { "关" }).to_string()]),
            th,
            cx,
            move |this, cx| {
                let mut next = local_for_sr.clone();
                if let Some(obj) = next.as_object_mut() {
                    obj.insert("terminalScreenReader".to_string(), Value::Bool(!sr_on));
                }
                this.settings_local("advanced", "desktop-prefs.json", next, cx);
            },
        );
        col = col.child(btn_sr);
        let btn_log = self.settings_btn("advanced-export-log", "导出日志", th, cx, |this, cx| {
            this.settings_controller_action(SettingsAction::ExportLog, cx);
        });
        col = col.child(btn_log);
        let btn_terms = self.settings_btn("advanced-terms", "用户协议", th, cx, |this, cx| {
            this.settings_controller_action(SettingsAction::OpenExternal("https://www.kimi.com/user/agreement/modelUse?version=v2".into()), cx);
        });
        let btn_privacy = self.settings_btn("advanced-privacy", "隐私政策", th, cx, |this, cx| {
            this.settings_controller_action(SettingsAction::OpenExternal("https://www.kimi.com/user/agreement/userPrivacy?version=v2".into()), cx);
        });
        col = col.child(div().flex().gap_1().child(btn_terms).child(btn_privacy));
        content.child(col)
    }

    pub fn settings_lab(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.lab")));
        let meta = data.get("meta").cloned().unwrap_or(Value::Null);
        let config = data.get("config").cloned().unwrap_or(Value::Null);
        let beta_info = meta.get("experimental_beta").cloned().unwrap_or(Value::Null);
        let profile = beta_info
            .get("profile")
            .and_then(Value::as_str)
            .unwrap_or("desktop")
            .to_string();
        let beta_enabled = beta_info.get("enabled").and_then(Value::as_bool).unwrap_or(false);
        let beta_source = beta_info.get("source").and_then(Value::as_str).unwrap_or("").to_string();
        let beta_locked = beta_source.starts_with("env");
        let bucket = config
            .get("experimental")
            .and_then(|e| e.get(&profile))
            .cloned()
            .unwrap_or_else(|| json!({}));
        let feature_enabled = |id: &str| -> bool {
            bucket
                .get(id)
                .and_then(Value::as_bool)
                .unwrap_or(false)
        };
        // Beta master
        let master_label = if beta_locked {
            tr_fmt(self.locale(), "Beta 功能: {}（环境锁定）", &[(if beta_enabled { "开" } else { "关" }).to_string()])
        } else if beta_enabled {
            "Beta 功能: 开".to_string()
        } else if self.lab_beta_confirm {
            "确认开启全部 Beta?".to_string()
        } else {
            "Beta 功能: 关".to_string()
        };
        let btn_beta = self.settings_btn("lab-beta-master", &master_label, th, cx, move |this, cx| {
            if !beta_locked { this.settings_controller_action(SettingsAction::Beta(!beta_enabled), cx); }
        });
        col = col.child(btn_beta);
        // Feature rows: fixed names from TS + dynamic from meta
        let mut features: Vec<Value> = meta
            .get("experimental_features")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if features.is_empty() {
            for id in [
                "context_inspector",
                "prompt_prediction",
                "notify_user",
                "wait_for",
                "session_mentions",
                "sidebar_multi_tab",
                "tower",
            ] {
                features.push(json!({
                    "id": id,
                    "title": id,
                    "stage": if id == "context_inspector" || id == "prompt_prediction" { "beta" } else { "experimental" },
                }));
            }
        }
        let mut lab_prev_stage = String::new();
        for f in &features {
            let fid = f.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            if fid.is_empty() {
                continue;
            }
            let title = f
                .get("title")
                .or_else(|| f.get("name"))
                .and_then(Value::as_str)
                .unwrap_or(&fid)
                .to_string();
            let desc = f.get("description").and_then(Value::as_str).unwrap_or("").to_string();
            let stage = f.get("stage").and_then(Value::as_str).unwrap_or("").to_string();
            if stage != lab_prev_stage {
                let group_label = match stage.as_str() {
                    "beta" => "Beta 功能",
                    "experimental" => "实验功能",
                    _ => "其他实验功能",
                };
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(group_label),
                );
                lab_prev_stage = stage.clone();
            }
            let source = f.get("source").and_then(Value::as_str).unwrap_or("").to_string();
            let locked = SettingsDialogController::experimental_toggle_locked(&fid, &source, beta_locked);
            let is_restart = f.get("effect_timing").or_else(|| f.get("effectTiming")).and_then(Value::as_str) == Some("restart");
            let effective_on = f.get("enabled").and_then(Value::as_bool)
                .unwrap_or_else(|| (stage == "beta" && beta_enabled) || feature_enabled(&fid));
            let title_key = format!("settings.lab.features.{fid}.title");
            let translated_title = super::settings_host::settings_translation(self.locale(), &title_key, &[]);
            let title = if translated_title == title_key { title } else { translated_title };
            let description_key = format!("settings.lab.features.{fid}.description");
            let translated_description = super::settings_host::settings_translation(self.locale(), &description_key, &[]);
            let desc = if translated_description == description_key { desc } else { translated_description };
            let btn = self.settings_btn(
                "lab-feature",
                &format!("{}: {}", title, if effective_on { "开" } else { "关" }),
                th,
                cx,
                move |this, cx| {
                    if !locked { this.settings_controller_action(SettingsAction::Experimental(fid.clone(), !effective_on), cx); }
                },
            );
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(12.)).text_color(th.text).child(title.clone()))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(th.muted)
                                    .child(if is_restart {
                                        tr_fmt_named(self.locale(), "{desc}（重启后生效）", &[("desc", (desc).to_string())])
                                    } else {
                                        desc.clone()
                                    }),
                            ),
                    )
                    .child(btn),
            );
        }
        // Prompt optimizer
        let po = config.get("prompt_optimizer").cloned().unwrap_or(Value::Null);
        let po_effort = po.get("effort").and_then(Value::as_str).unwrap_or("").to_string();
        let po_timeout = po.get("timeout_ms").and_then(Value::as_i64).unwrap_or(15000);
        col = col.child(div().text_size(px(12.)).text_color(th.muted).child("提示优化器"));
        col = col.child(self.settings_input_el(&self.optimizer_effort_in, th));
        col = col.child(self.settings_input_el(&self.optimizer_timeout_in, th));
        let btn_po = self.settings_btn("lab-optimizer-save", "保存优化器设置", th, cx, move |this, cx| {
            let effort = this.optimizer_effort_in.read(cx).value().trim().to_string();
            let timeout_raw: i64 = this
                .optimizer_timeout_in
                .read(cx)
                .value()
                .trim()
                .parse()
                .unwrap_or(0);
            let mut po = serde_json::Map::new();
            if timeout_raw > 0 {
                po.insert(
                    "timeout_ms".to_string(),
                    json!(timeout_raw.clamp(1000, 120000)),
                );
            }
            if !effort.is_empty() {
                po.insert("effort".to_string(), Value::String(effort));
            }
            this.settings_act(
                "lab",
                "POST",
                "/api/v1/config".into(),
                Some(json!({ "prompt_optimizer": Value::Object(po) })),
                cx,
            );
        });
        col = col.child(btn_po);
        content.child(
            crate::packages::app_components::src::settings::edge_guard_panel::edge_guard_panel_el(
                vec![col.into_any_element()],
                th,
            ),
        )
    }

    pub fn local_toggle_row(
        &self,
        th: Theme,
        label: &str,
        on: bool,
        local: &Value,
        key: &str,
        section: &str,
        file: &str,
        ix: usize,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let local_now = local.clone();
        let key_owned = key.to_string();
        let section_owned = section.to_string();
        let file_owned = file.to_string();
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(label.to_string()),
            )
            .child(
                div()
                    .id(("local-toggle", ix))
                    .role(Role::Switch)
                    .aria_label(label.to_string())
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .when(!disabled, |d| d.cursor_pointer())
                    .text_size(px(12.))
                    .when(disabled, |d| d.opacity(0.5))
                    .when(on, |d| d.bg(th.accent_soft).text_color(th.text))
                    .when(!on, |d| d.text_color(th.muted))
                    .child(
                        crate::packages::app_ui::src::components::ui::Switch::Props {
                            modelValue: on,
                            disabled,
                            label: label.to_string(),
                            size: "sm".to_string(),
                            decorative: true,
                        }
                        .switch_el(
                            crate::packages::app_ui::src::components::ui::Checkbox::Props {
                                modelValue: on,
                                disabled,
                                indeterminate: false,
                                label: String::new(),
                                decorative: true,
                            }
                            .checkbox_el(None),
                        ),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if disabled { return; }
                            let native = match key_owned.as_str() {
                                "vibrancy" => Some(SettingsAction::Vibrancy(!on)),
                                "preventLidSleep" => Some(SettingsAction::PreventLidSleep(!on)),
                                "linuxNativeTitleBar" => Some(SettingsAction::NativeTitleBar(!on)),
                                _ => None,
                            };
                            if let Some(action) = native { this.settings_controller_action(action, cx); return; }
                            let mut next = local_now.clone();
                            if let Some(obj) = next.as_object_mut() {
                                obj.insert(key_owned.clone(), Value::Bool(!on));
                            }
                            this.settings_local(&section_owned, &file_owned, next, cx);
                        }),
                    ),
            )
    }

    pub fn settings_general(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.general")));
        let local = data.get("local").cloned().unwrap_or_else(|| json!({}));
        let config = data.get("config").cloned().unwrap_or(Value::Null);
        // Appearance: color scheme cycle (local + live theme switch)
        let mut scheme_row = div().flex().items_center().gap_1();
        for (six, (scheme_key, label_key)) in [
            ("system", "theme.system"),
            ("light", "theme.light"),
            ("dark", "theme.dark"),
        ]
        .iter()
        .enumerate()
        {
            let active = self.theme_scheme == *scheme_key;
            let label = t(self.locale(), label_key).to_string();
            let lbl = if active {
                format!("● {label}")
            } else {
                label
            };
            let scheme_owned = scheme_key.to_string();
            scheme_row = scheme_row.child(
                div()
                    .id(("general-color-scheme", six))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(active, |d| d.bg(th.accent_soft).text_color(th.text))
                    .when(!active, |d| d.text_color(th.muted))
                    .child(lbl)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.settings_controller_action(SettingsAction::ColorScheme(scheme_owned.clone()), cx);
                        }),
                    ),
            );
        }
        col = col.child(scheme_row);
        // Language (UI locale + engine locale)
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(t(self.locale(), "sidebar.language")),
        );
        col = col.child(self.language_switcher_el(th, "general", cx));
        #[cfg(target_os = "macos")]
        {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(t(self.locale(), "settings.appIcon")),
            );
            col = col.child(super::native_dock_icon_picker::NativeDockIconPicker {
                owner: cx.entity().downgrade(), value: self.dock_icon_choice.clone(), locale: self.locale(),
            });
            let vibrancy = crate::apps::desktop::src::main::app::ui_state::is_vibrancy_enabled(
                &crate::apps::desktop::src::main::app::ui_state::default_ui_state_file(),
            );
            col = col.child(self.local_toggle_row(th, &super::settings_host::settings_translation(self.locale(), "settings.vibrancy", &[]), vibrancy,
                &json!({"vibrancy": vibrancy}), "vibrancy", "general", "desktop-prefs.json", 2, self.settings_loading, cx));
            col = col.child(div().text_size(px(11.)).text_color(th.muted).child(super::settings_host::settings_translation(self.locale(), "settings.vibrancyHint", &[])));
        }
        #[cfg(target_os = "linux")]
        {
            let native = crate::apps::desktop::src::main::app::ui_state::is_linux_native_title_bar(
                &crate::apps::desktop::src::main::app::ui_state::default_ui_state_file(),
            );
            col = col.child(self.local_toggle_row(th, &super::settings_host::settings_translation(self.locale(), "settings.nativeTitleBar", &[]), native,
                &json!({"linuxNativeTitleBar": native}), "linuxNativeTitleBar", "general", "desktop-prefs.json", 3, self.settings_loading, cx));
            col = col.child(div().text_size(px(11.)).text_color(th.muted).child(super::settings_host::settings_translation(self.locale(), "settings.nativeTitleBarHint", &[])));
        }
        // Font scale + fonts JSON (local)
        let font_scale = local.get("fontScale").and_then(Value::as_str).unwrap_or("medium").to_string();
        let local_for_font = local.clone();
        let btn_font = self.settings_btn("general-font-scale", &tr_fmt_named(self.locale(), "字体缩放: {font_scale}", &[("font_scale", (font_scale).to_string())]), th, cx, move |this, cx| {
            let font_scale_c = font_scale.clone();
            let options = ["small", "medium", "large", "xlarge"];
            let idx = options.iter().position(|s| *s == font_scale_c).unwrap_or(0);
            let next = options[(idx + 1) % options.len()].to_string();
            let mut merged = local_for_font.clone();
            if let Some(obj) = merged.as_object_mut() {
                obj.insert("fontScale".to_string(), Value::String(next));
            }
            this.settings_local("general", "desktop-prefs.json", merged, cx);
        });
        col = col.child(btn_font);
        {
            let fonts_obj = local.get("fonts").cloned().unwrap_or_else(|| json!({}));
            for target in ["ui", "transcript", "code", "terminal"] {
                let tval = fonts_obj.get(target).cloned().unwrap_or(Value::Null);
                let default_mode = if target == "ui" || target == "code" {
                    "kimi"
                } else {
                    "same"
                };
                let tmode = tval
                    .get("mode")
                    .and_then(Value::as_str)
                    .unwrap_or(default_mode)
                    .to_string();
                let suffix = match tval.get("size") {
                    Some(Value::Number(n)) => {
                        let sz = n.as_f64().unwrap_or(0.0);
                        if sz.fract() == 0.0 {
                            format!(" · {}px", sz as i64)
                        } else {
                            format!(" · {sz}px")
                        }
                    }
                    _ => String::new(),
                };
                let fam_names: Vec<String> = tval
                    .get("families")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                let display_family = |fam: &str| -> String {
                    let lower = fam.trim().to_lowercase();
                    if lower == "system-ui" {
                        "系统界面字体".to_string()
                    } else if lower == "system-mono" {
                        "系统等宽字体".to_string()
                    } else if lower == "noto sans sc" {
                        "思源黑体".to_string()
                    } else {
                        fam.to_string()
                    }
                };
                let summary_base = if tmode == "same" {
                    if target == "terminal" {
                        "与代码字体相同".to_string()
                    } else {
                        "与界面字体相同".to_string()
                    }
                } else if tmode == "custom" && !fam_names.is_empty() {
                    fam_names
                        .iter()
                        .map(|f| display_family(f))
                        .collect::<Vec<_>>()
                        .join(", ")
                } else if tmode == "kimi" {
                    "Kimi Code 默认".to_string()
                } else {
                    "系统默认".to_string()
                };
                let summary = format!("{}{suffix}", self.tr_text(&summary_base));
                let (font_title, font_hint) = match target {
                    "ui" => ("界面字体", "对话内容以外的界面文字"),
                    "transcript" => ("对话字体", "对话中消息的正文文字"),
                    "code" => ("代码字体", "代码块、差异对比和文件预览"),
                    _ => ("终端字体", "内置终端的文字"),
                };
                let prefill_text = if tval.is_null() {
                    json!({ "mode": "same", "families": [], "size": null }).to_string()
                } else {
                    serde_json::to_string_pretty(&tval).unwrap_or_default()
                };
                let edit_target = target.to_string();
                let btn = self.settings_btn(
                    "general-fonts-edit",
                    "编辑",
                    th,
                    cx,
                    move |this, cx| {
                        this.fonts_target = Some(edit_target.clone());
                        this.agent_prefill_pending
                            .push((this.fonts_in.clone(), prefill_text.clone()));
                        cx.notify();
                    },
                );
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(th.text)
                                        .child(self.tr_text(font_title)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(th.faint)
                                        .child(self.tr_text(font_hint)),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .child(summary),
                        )
                        .child(btn),
                );
            }
            if let Some(target_now) = self.fonts_target.clone() {
                col = col.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(tr_fmt_named(self.locale(), "编辑 {target_now} 字体 JSON（mode/families/size）", &[("target_now", (target_now).to_string())])),
                );
                col = col.child(self.settings_input_el(&self.fonts_in, th));
                let preview_target = target_now.clone();
                let local_for_fonts = local.clone();
                let btn_fonts = self.settings_btn("general-fonts-apply", "应用字体设置", th, cx, move |this, cx| {
                    let text = this.fonts_in.read(cx).value().trim().to_string();
                    let parsed: Result<Value, _> = serde_json::from_str(&text);
                    let sanitized: Option<Value> = parsed.as_ref().ok().and_then(|v| {
                        let obj = v.as_object()?;
                        let mut mode = obj
                            .get("mode")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if !["same", "system", "kimi", "custom"].contains(&mode.as_str()) {
                            // TS sanitizeMode: followable targets default same, others kimi
                            mode = if target_now == "transcript" || target_now == "terminal" {
                                "same".to_string()
                            } else {
                                "kimi".to_string()
                            };
                        }
                        if mode == "same" && (target_now == "ui" || target_now == "code") {
                            mode = "kimi".to_string();
                        }
                        let generic = [
                            "serif",
                            "sans-serif",
                            "monospace",
                            "cursive",
                            "fantasy",
                            "ui-serif",
                            "ui-rounded",
                            "emoji",
                            "math",
                            "fangsong",
                        ];
                        let mut families: Vec<Value> = Vec::new();
                        if obj.get("families").map(|f| f.is_array()) != Some(true)
                            && obj.get("families").is_some()
                        {
                            return None;
                        }
                        if let Some(arr) = obj.get("families").and_then(Value::as_array) {
                            for item in arr {
                                let Some(raw) = item.as_str() else { continue };
                                let mut fam: String = raw
                                    .chars()
                                    .filter(|c| *c != '"' && *c != '\\')
                                    .collect();
                                fam = fam.trim().chars().take(100).collect();
                                if fam.eq_ignore_ascii_case("-apple-system") {
                                    fam = "system-ui".to_string();
                                }
                                if fam.is_empty() {
                                    continue;
                                }
                                if generic.iter().any(|g| fam.eq_ignore_ascii_case(g)) {
                                    break;
                                }
                                if families
                                    .iter()
                                    .any(|x| x.as_str() == Some(fam.as_str()))
                                {
                                    continue;
                                }
                                families.push(Value::String(fam));
                                if families.len() >= 16 {
                                    break;
                                }
                            }
                        }
                        let size_val: Value = if target_now == "terminal" {
                            match obj.get("size") {
                                Some(Value::Number(n)) => n
                                    .as_f64()
                                    .map(|x| json!(x.round().clamp(9.0, 32.0) as i64))
                                    .unwrap_or(Value::Null),
                                _ => Value::Null,
                            }
                        } else {
                            Value::Null
                        };
                        Some(json!({
                            "mode": mode,
                            "families": families,
                            "size": size_val,
                        }))
                    });
                    let parsed = sanitized.map(Ok).unwrap_or_else(|| {
                        Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid fonts"))
                    });
                    match parsed {
                        Ok(v) => {
                            let mut merged = local_for_fonts.clone();
                            if let Some(obj) = merged.as_object_mut() {
                                let fonts_entry = obj.entry("fonts".to_string()).or_insert_with(|| json!({}));
                                if let Some(fobj) = fonts_entry.as_object_mut() {
                                    fobj.insert(target_now.clone(), v);
                                }
                            }
                            this.fonts_target = None;
                            this.settings_local("general", "desktop-prefs.json", merged, cx);
                        }
                        _ => {
                            this.settings_error = Some(this.tr_text("字体 JSON 无效（mode/families/size 不符合规范）"));
                            cx.notify();
                        }
                    }
                });
                col = col.child(btn_fonts);
                let preview_fam = effective_font_families_from(&fonts_obj, &preview_target)
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| {
                        if preview_target == "code" || preview_target == "terminal" {
                            code_font_name()
                        } else {
                            ui_font_name()
                        }
                    });
                let sample_lines: Vec<String> = match preview_target.as_str() {
                    "code" => crate::packages::app_components::src::settings::FontSettingsPreview::INVERSE_SQUARE_ROOT
                        .lines()
                        .map(str::to_string)
                        .collect(),
                    "terminal" => {
                        let heading = format!("{:<41}{}", "Kimi Code", "/help");
                        let top = format!("╭{}╮", "─".repeat(44));
                        let input = format!("│{:<44}│", " >");
                        let bottom = format!("╰{}╯", "─".repeat(44));
                        vec![
                            heading,
                            "Directory: /Users/moon/moon-landing".to_string(),
                            top,
                            input,
                            bottom,
                            "Kimi K3.1 Pro thinking: max".to_string(),
                        ]
                    }
                    "transcript" => [
                        "鹰号，休斯敦。可以着陆。",
                        "休斯敦，这里是静海基地。**鹰号着陆了。**",
                        "静海，收到，你们落地了！刚才可把我们急坏了，好了好了。谢谢！",
                        "最后这段飞得是久了点。自动导航差点把我们送进一个足球场大的坑，满地大石头，我们切到手动飞过去了。",
                    ]
                    .iter()
                    .map(|s| self.tr_text(s))
                    .collect(),
                    _ => vec![
                        "Kimi Code".to_string(),
                        format!("{}  2m", self.tr_text("修复不稳定的登录测试")),
                        format!("{}  1d", self.tr_text("起草发布说明")),
                        self.tr_text("选一个适合着陆的平坦区域"),
                        "Neil · Allegretto".to_string(),
                    ],
                };
                let mut preview_box = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(12.))
                    .border(px(1.))
                    .border_color(th.line)
                    .bg(th.sunken)
                    .child(
                        crate::packages::app_components::src::settings::FontOptionPreview::font_option_preview_el(
                            &preview_fam,
                            crate::packages::app_components::src::settings::FontOptionPreview::DEFAULT_SAMPLE_TEXT,
                            th,
                        ),
                    );
                if preview_target == "terminal" {
                    preview_box = preview_box.child(
                        crate::packages::app_components::src::settings::TerminalFontPreview::terminal_font_preview_el(
                            &sample_lines,
                            th,
                        )
                        .font_family(preview_fam.clone()),
                    );
                } else if preview_target == "ui" {
                    let chrome = if cfg!(target_os = "windows") {
                        "windows"
                    } else if cfg!(target_os = "macos") {
                        "mac"
                    } else {
                        "linux"
                    };
                    preview_box = preview_box.child(
                        crate::packages::app_components::src::settings::FontUiPreview::font_ui_preview_el(
                            chrome,
                            &sample_lines.join("\n"),
                            th,
                        )
                        .font_family(preview_fam.clone()),
                    );
                } else {
                    for line_text in sample_lines {
                        preview_box = preview_box.child(
                            crate::packages::app_components::src::settings::FontSettingsPreview::font_settings_preview_el(
                                &line_text,
                                th,
                            )
                            .border(px(0.))
                            .bg(rgba(0))
                            .p(px(0.))
                            .font_family(preview_fam.clone()),
                        );
                    }
                }
                let font_summary_row = crate::packages::app_components::src::settings::FontSettingsRow::font_settings_row_el(
                    &preview_target,
                    &preview_fam,
                    th,
                );
                col = col.child(
                    crate::packages::app_components::src::settings::FontSettingsPage::font_settings_page_el(
                        vec![font_summary_row.into_any_element(), preview_box.into_any_element()],
                        th,
                    ),
                );
            }
        }
        // Notifications (local; notify also gates the toast)
        let notify_on = local.get("notifyEnabled").and_then(Value::as_bool).unwrap_or(true);
        let local_for_notify = local.clone();
        let btn_notify = self.settings_btn(
            "general-notify",
            &tr_fmt(self.locale(), "完成通知: {}", &[(if notify_on { "开" } else { "关" }).to_string()]),
            th,
            cx,
            move |this, cx| {
                let mut merged = local_for_notify.clone();
                if let Some(obj) = merged.as_object_mut() {
                    obj.insert("notifyEnabled".to_string(), Value::Bool(!notify_on));
                }
                this.settings_local("general", "desktop-prefs.json", merged, cx);
            },
        );
        col = col.child(btn_notify);
        let sound_on = local.get("notifySound").and_then(Value::as_bool).unwrap_or(true);
        col = col.child(self.local_toggle_row(th, "通知声音", sound_on, &local, "notifySound", "general", "desktop-prefs.json", 0, false, cx));
        // Open-in default target from meta.open_in_apps
        let open_apps: Vec<String> = data
            .get("meta")
            .and_then(|m| m.get("open_in_apps"))
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        if !open_apps.is_empty() {
            let current_target = local
                .get("openInDefaultTarget")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let local_for_target = local.clone();
            let apps_for_cycle = open_apps.clone();
            let has_target = !current_target.is_empty();
            let btn_target = self.settings_btn(
                "general-open-target",
                &tr_fmt(self.locale(), "默认打开方式: {}", &[(if current_target.is_empty() { "未设置".to_string() } else { open_app_label(&current_target).to_string() }).to_string()]),
                th,
                cx,
                move |this, cx| {
                    let idx = apps_for_cycle.iter().position(|a| a == &current_target).unwrap_or(usize::MAX);
                    let next = if idx == usize::MAX {
                        apps_for_cycle[0].clone()
                    } else {
                        apps_for_cycle[(idx + 1) % apps_for_cycle.len()].clone()
                    };
                    let mut merged = local_for_target.clone();
                    if let Some(obj) = merged.as_object_mut() {
                        obj.insert("openInDefaultTarget".to_string(), Value::String(next));
                    }
                    this.settings_local("general", "desktop-prefs.json", merged, cx);
                },
            );
            col = col.child(btn_target);
            if has_target {
                let local_for_target_clear = local.clone();
                let btn_target_clear = self.settings_btn("general-open-target-clear", "清除默认打开方式", th, cx, move |this, cx| {
                    let mut merged = local_for_target_clear.clone();
                    if let Some(obj) = merged.as_object_mut() {
                        obj.insert("openInDefaultTarget".to_string(), Value::String(String::new()));
                    }
                    this.settings_local("general", "desktop-prefs.json", merged, cx);
                });
                col = col.child(btn_target_clear);
            }
        }
        // Mermaid toggle (stored only)
        let mermaid_on = local.get("mermaid").and_then(Value::as_bool).unwrap_or(true);
        col = col.child(self.local_toggle_row(th, "Mermaid 图表", mermaid_on, &local, "mermaid", "general", "desktop-prefs.json", 1, false, cx));
        let window_mode = local.get("windowMode").and_then(Value::as_str).unwrap_or("windowed").to_string();
        let local_for_wm = local.clone();
        let btn_wm = self.settings_btn("general-window-mode", &tr_fmt_named(self.locale(), "窗口模式: {window_mode}", &[("window_mode", (window_mode).to_string())]), th, cx, move |this, cx| {
            let wm_c = window_mode.clone();
            let next = if wm_c == "fullscreen" { "windowed" } else { "fullscreen" };
            let mut merged = local_for_wm.clone();
            if let Some(obj) = merged.as_object_mut() {
                obj.insert("windowMode".to_string(), Value::String(next.to_string()));
            }
            this.settings_local("general", "desktop-prefs.json", merged, cx);
        });
        col = col.child(btn_wm);
        {
            let sleep_cur = self.prevent_sleep_mode.clone();
            let btn_sleep = self.settings_btn(
                "general-prevent-sleep",
                &tr_fmt_named(self.locale(), "防止睡眠: {sleep_cur}", &[("sleep_cur", (sleep_cur).to_string())]),
                th,
                cx,
                move |this, cx| {
                    let next = match sleep_cur.as_str() {
                        "prevent-display-sleep" => "allow-sleep",
                        "prevent-app-suspension" => "prevent-display-sleep",
                        _ => "prevent-app-suspension",
                    };
                    this.settings_controller_action(SettingsAction::PreventSleep(next.into()), cx);
                },
            );
            col = col.child(btn_sleep);
            let sleep = crate::apps::desktop::src::main::system::prevent_lid_sleep::get_prevent_sleep_state();
            if sleep.system != "allow-sleep" {
                col = col.child(self.local_toggle_row(th, &super::settings_host::settings_translation(self.locale(), "settings.preventLidSleep", &[]), sleep.lid,
                    &json!({"preventLidSleep": sleep.lid}), "preventLidSleep", "general", "desktop-prefs.json", 4,
                    self.settings_loading || !sleep.lid_supported, cx));
                col = col.child(div().text_size(px(11.)).text_color(th.muted).child(super::settings_host::settings_translation(self.locale(),
                    if sleep.lid_supported { "settings.preventLidSleepDesc" } else { "settings.preventLidSleepUnsupported" }, &[],
                )));
                if sleep.lid_needs_repair {
                    col = col.child(div().text_size(px(11.)).text_color(th.danger).child(super::settings_host::settings_translation(self.locale(), "settings.preventLidSleepNeedsRepair", &[])));
                    col = col.child(self.settings_btn("general-lid-repair", &super::settings_host::settings_translation(self.locale(), "settings.preventLidSleepRepair", &[]), th, cx, |this, cx| {
                        this.settings_controller_action(SettingsAction::RepairLidSleep, cx);
                    }));
                }
            }
        }
        // Privacy config toggles
        let telemetry_on = config.get("telemetry").and_then(Value::as_bool).unwrap_or(true);
        let btn_telemetry = self.settings_btn(
            "general-telemetry",
            &tr_fmt(self.locale(), "遥测: {}", &[(if telemetry_on { "开" } else { "关" }).to_string()]),
            th,
            cx,
            move |this, cx| {
                this.settings_act(
                    "config",
                    "POST",
                    "/api/v1/config".into(),
                    Some(json!({ "telemetry": !telemetry_on })),
                    cx,
                );
            },
        );
        col = col.child(btn_telemetry);
        let survey_off = config
            .get("disable_feedback_survey")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let btn_survey = self.settings_btn(
            "general-feedback-survey",
            &tr_fmt(self.locale(), "反馈邀请: {}", &[(if survey_off { "关" } else { "开" }).to_string()]),
            th,
            cx,
            move |this, cx| {
                this.settings_act(
                    "config",
                    "POST",
                    "/api/v1/config".into(),
                    Some(json!({ "disable_feedback_survey": !survey_off })),
                    cx,
                );
            },
        );
        col = col.child(btn_survey);
        content.child(col)
    }

    fn secondary_model_option_el(&self, key: String, label: String, selected: bool, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let active = self.secondary_settings.as_ref().is_some_and(|state| state.active_key == key);
        div().id(SharedString::from(format!("secondary-option:{key}")))
            .px(px(8.)).py(px(5.)).rounded(px(6.)).flex().items_center().gap_2()
            .cursor_pointer().when(active, |row| row.bg(th.hover)).hover(|row| row.bg(th.hover))
            .child(div().text_color(if selected { th.accent } else { th.muted }).child(if selected { "☑" } else { "☐" }))
            .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(th.text).child(label))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _ev, _window, cx| {
                cx.stop_propagation();
                if let Some(state) = this.secondary_settings.as_mut() { state.activate(&key); }
                this.secondary_clear_pending = false;
                cx.notify();
            })).into_any_element()
    }

    fn settings_secondary_models(&mut self, config: &Value, models: &[Value], th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale();
        let current = config.get("secondary_model");
        if let Some(state) = self.secondary_settings.as_mut() {
            state.sync(current, models, config.get("models"), locale);
        } else {
            self.secondary_settings = Some(SecondarySettingsUi::new(current, models, config.get("models"), locale));
        }
        if let Some(providers) = config.get("providers").and_then(Value::as_object) {
            self.secondary_settings.as_mut().unwrap().settings.providers = providers.iter().map(|(id, value)| {
                crate::packages::app_core::src::api::types::AppProvider {
                    id: id.clone(),
                    displayName: value.get("display_name").or_else(|| value.get("displayName")).and_then(Value::as_str).unwrap_or("").to_string(),
                    ..Default::default()
                }
            }).collect();
        }
        let state = self.secondary_settings.as_ref().unwrap().clone();
        let settings = &state.settings;
        let mut section = div().id("agent-secondary-settings").flex().flex_col().gap_2()
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _ev, _window, cx| {
                if let Some(state) = this.secondary_settings.as_mut() {
                    if state.settings.picker_open { state.close_picker(); }
                    state.effort_for = None;
                }
                cx.notify();
            }))
            .child(div().text_size(px(12.)).text_color(th.muted).child(t(locale, "settings.secondaryModelSection")))
            .child(div().id("agent-secondary-picker").role(Role::ComboBox)
                .aria_expanded(settings.picker_open).px(px(10.)).py(px(7.)).rounded(px(8.))
                .border(px(1.)).border_color(if settings.is_empty_selection() { th.danger } else if settings.picker_open { th.accent } else { th.line })
                .cursor_pointer().text_size(px(12.)).text_color(th.text).child(settings.summary_text(locale))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _ev, window, cx| {
                    cx.stop_propagation();
                    let mut focus = false;
                    if let Some(state) = this.secondary_settings.as_mut() {
                        if state.settings.picker_open { state.close_picker(); }
                        else { state.settings.picker_open = true; focus = true; }
                    }
                    if focus {
                        let input = this.secondary_search_in.clone();
                        input.update(cx, |state, cx| { state.set_value("", window, cx); state.focus(window, cx); });
                    }
                    cx.notify();
                })));
        if settings.picker_open {
            let query = self.secondary_search_in.read(cx).value().to_string();
            let groups = state.filtered_groups(&query);
            let mut menu = div().id("agent-secondary-options").flex().flex_col().gap_1().p(px(6.))
                .rounded(px(8.)).border(px(1.)).border_color(th.line).bg(th.bg)
                .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _window, cx| {
                    let query = this.secondary_search_in.read(cx).value().to_string();
                    let Some(state) = this.secondary_settings.as_mut() else { return; };
                    match ev.keystroke.key.to_ascii_lowercase().as_str() {
                        "arrowdown" | "down" => state.move_active(&query, 1),
                        "arrowup" | "up" => state.move_active(&query, -1),
                        "home" => state.active_key = FOLLOW_ID.to_string(),
                        "end" => { if let Some(key) = state.option_keys(&query).last() { state.active_key = key.clone(); } }
                        "enter" => { let key = state.active_key.clone(); state.activate(&key); }
                        "escape" => state.discard_empty(),
                        _ => return,
                    }
                    cx.stop_propagation();
                    cx.notify();
                }))
                .child(self.settings_input_el(&self.secondary_search_in, th))
                .child(self.secondary_model_option_el(FOLLOW_ID.to_string(), t(locale, "settings.secondaryModelFollowMain").to_string(), settings.follow_main, th, cx));
            let mut options = div().id("secondary-options-scroll").max_h(px(260.)).overflow_y_scroll().flex().flex_col();
            if groups.is_empty() {
                options = options.child(div().px(px(8.)).py(px(6.)).text_size(px(12.)).text_color(th.muted).child(t(locale, "settings.secondaryModelProviderEmpty")));
            }
            for group in groups {
                let provider_label = crate::packages::app_core::src::lib::model_display::provider_display_name(
                    &group.provider, &|key| t(locale, key).to_string(), Some(&settings.providers),
                );
                options = options.child(div().px(px(8.)).pt(px(6.)).text_size(px(11.)).text_color(th.muted).child(provider_label));
                if !group.provider.is_empty() {
                    options = options.child(self.secondary_model_option_el(
                        format!("{PROVIDER_PREFIX}{}", group.provider),
                        format!("{} · {}", t(locale, "settings.secondaryModelAllProviderModels"), t(locale, "settings.secondaryModelAllProviderModelsHint")),
                        settings.all_providers.contains(&group.provider), th, cx,
                    ));
                }
                for option in group.options {
                    let selected = settings.items.iter().any(|item| item.alias == option.id);
                    options = options.child(self.secondary_model_option_el(option.id, option.label, selected, th, cx));
                }
            }
            menu = menu.child(options).child(self.settings_btn("secondary-picker-close", t(locale, "common.close"), th, cx, |this, cx| {
                if let Some(state) = this.secondary_settings.as_mut() { state.close_picker(); }
                cx.notify();
            }));
            section = section.child(menu);
        }
        section = section.child(div().text_size(px(11.)).text_color(th.muted).child(settings.candidates_hint(locale)));
        for item in &settings.items {
            let alias = item.alias.clone();
            let mut row = div().flex().flex_col().gap_1().p(px(8.)).rounded(px(8.)).border(px(1.)).border_color(th.line)
                .child(div().text_size(px(12.)).text_color(th.text).child(settings.option_label(&alias)));
            if !item.description.is_empty() {
                row = row.child(div().text_size(px(11.)).text_color(th.muted).child(item.description.clone()));
            }
            if settings.is_known_model(&alias) && settings.supports_thinking(&alias) {
                let selected_effort = if item.effort.is_empty() { t(locale, "settings.secondaryModelEffortAuto").to_string() }
                    else { crate::packages::app_core::src::lib::model_thinking::effort_label(&item.effort) };
                let toggle_alias = alias.clone();
                row = row.child(self.settings_btn("secondary-effort-toggle", &format!("{}: {selected_effort}", t(locale, "settings.secondaryModelEffort")), th, cx, move |this, cx| {
                    if let Some(state) = this.secondary_settings.as_mut() {
                        state.effort_for = (state.effort_for.as_deref() != Some(toggle_alias.as_str())).then(|| toggle_alias.clone());
                    }
                    cx.notify();
                }));
                if state.effort_for.as_deref() == Some(alias.as_str()) {
                    let mut efforts = vec![(String::new(), t(locale, "settings.secondaryModelEffortAuto").to_string())];
                    efforts.extend(settings.effort_options_for(&alias));
                    for (value, label) in efforts {
                        let alias = alias.clone();
                        let selected = if value.is_empty() { item.effort.is_empty() } else { item.effort == value };
                        row = row.child(self.settings_btn("secondary-effort-option", &format!("{} {label}", if selected { "✓" } else { " " }), th, cx, move |this, cx| {
                            if let Some(state) = this.secondary_settings.as_mut() { state.set_effort(&alias, &value); }
                            cx.notify();
                        }));
                    }
                }
            } else {
                row = row.child(div().text_size(px(11.)).text_color(th.muted).child(t(locale,
                    if settings.is_known_model(&alias) { "settings.secondaryModelNoThinking" } else { "settings.secondaryModelUnavailable" },
                )));
            }
            let remove_alias = alias.clone();
            let confirm_release = item.provider_locked && settings.props.groups.iter().any(|group| {
                group.options.len() > 1 && group.options.iter().any(|option| option.id == alias)
            });
            row = row.child(self.settings_btn("secondary-model-remove", t(locale, "settings.secondaryModelRemove"), th, cx, move |this, cx| {
                if let Some(state) = this.secondary_settings.as_mut() {
                    if confirm_release { state.remove_pending = Some(remove_alias.clone()); }
                    else { state.activate(&remove_alias); }
                }
                cx.notify();
            }));
            if state.remove_pending.as_deref() == Some(alias.as_str()) {
                row = row.child(div().text_size(px(11.)).text_color(th.muted)
                    .child(t(locale, "settings.secondaryModelReleaseProviderMessage").replace("{model}", &settings.option_label(&alias))));
                let remove_alias = alias.clone();
                row = row.child(self.settings_btn("secondary-release-confirm", t(locale, "common.confirm"), th, cx, move |this, cx| {
                    if let Some(state) = this.secondary_settings.as_mut() { state.activate(&remove_alias); }
                    cx.notify();
                })).child(self.settings_btn("secondary-release-cancel", t(locale, "common.cancel"), th, cx, |this, cx| {
                    if let Some(state) = this.secondary_settings.as_mut() { state.remove_pending = None; }
                    cx.notify();
                }));
            }
            section = section.child(row);
        }
        if !settings.rule.is_empty() {
            section = section.child(div().text_size(px(11.)).text_color(th.muted)
                .child(format!("{}: {}", t(locale, "settings.secondaryModelRuleLabel"), settings.rule)));
        }
        section = section.child(self.settings_btn("agent-secondary-apply", t(locale, "settings.secondaryModelSave"), th, cx, |this, cx| {
            if this.settings_loading { return; }
            let Some(state) = this.secondary_settings.as_mut() else { return; };
            if !state.close_picker() {
                this.settings_error = Some(t(this.locale(), "settings.secondaryModelSelectAtLeastOne").to_string());
                cx.notify();
                return;
            }
            if let Some(patch) = state.config_patch() {
                this.secondary_clear_pending = false;
                this.settings_act("agent", "POST", "/api/v1/config".into(), Some(json!({ "secondary_model": patch })), cx);
            }
        }));
        let clear_label = if self.secondary_clear_pending { t(locale, "common.confirm").to_string() } else { self.tr_text("清除辅助模型") };
        section = section.child(self.settings_btn("agent-secondary-clear", &clear_label, th, cx, |this, cx| {
            if this.settings_loading { return; }
            let has_pool = this.secondary_settings.as_ref().is_some_and(|state| !state.settings.items.is_empty() || !state.settings.all_providers.is_empty());
            if has_pool && !this.secondary_clear_pending {
                this.secondary_clear_pending = true;
                cx.notify();
                return;
            }
            this.secondary_clear_pending = false;
            if let Some(state) = this.secondary_settings.as_mut() {
                state.settings.emit_config(None);
                state.settings.follow_main = true;
                state.settings.all_providers.clear();
                state.settings.items.clear();
                state.settings.rule.clear();
                state.settings.picker_open = false;
                state.effort_for = None;
                state.remove_pending = None;
                state.settings.take_emitted_patches();
            }
            this.settings_act("agent", "POST", "/api/v1/config".into(), Some(json!({ "secondary_model": Value::Null })), cx);
        }));
        if self.secondary_clear_pending {
            section = section.child(self.settings_btn("agent-secondary-clear-cancel", t(locale, "common.cancel"), th, cx, |this, cx| {
                this.secondary_clear_pending = false;
                cx.notify();
            }));
        }
        section.into_any_element()
    }

    pub fn settings_agent(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.agent")));
        let config = data.get("config").cloned().unwrap_or(Value::Null);
        let local = data.get("local").cloned().unwrap_or_else(|| json!({}));
        let models_items = data
            .get("models")
            .and_then(|m| m.get("items"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        // Default model
        col = col.child(div().text_size(px(12.)).text_color(th.muted).child(self.tr_text("默认模型")));
        col = col.child(self.settings_input_el(&self.agent_default_model_in, th));
        let btn_dm = self.settings_btn("agent-default-model", "应用默认模型", th, cx, move |this, cx| {
            let v = this.agent_default_model_in.read(cx).value().trim().to_string();
            if v.is_empty() {
                this.settings_error = Some(this.tr_text("模型不能为空"));
                cx.notify();
                return;
            }
            this.settings_act("agent", "POST", "/api/v1/config".into(), Some(json!({ "default_model": v })), cx);
        });
        col = col.child(btn_dm);
        // Model groups by provider
        let mut providers_seen: Vec<String> = Vec::new();
        for m in &models_items {
            let p = m.get("provider").and_then(Value::as_str).unwrap_or("");
            if !p.is_empty() && !providers_seen.iter().any(|x| x == p) {
                providers_seen.push(p.to_string());
            }
        }
        for provider in &providers_seen {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(provider.clone()),
            );
            for m in models_items.iter().filter(|m| m.get("provider").and_then(Value::as_str) == Some(provider.as_str())) {
                let model_id = m.get("model").and_then(Value::as_str).unwrap_or("").to_string();
                let label = m.get("display_name").and_then(Value::as_str).unwrap_or(&model_id).to_string();
                if model_id.is_empty() {
                    continue;
                }
                let set_id = model_id.clone();
                let btn = self.settings_btn("agent-model-default", "设为默认", th, cx, move |this, cx| {
                    this.settings_act(
                        "agent",
                        "POST",
                        "/api/v1/config".into(),
                        Some(json!({ "default_model": set_id })),
                        cx,
                    );
                });
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(label),
                        )
                        .child(btn),
                );
            }
        }
        // Custom aliases from config.models not present in /models
        {
            let known: std::collections::HashSet<String> = models_items
                .iter()
                .filter_map(|m| m.get("model").and_then(Value::as_str).map(|x| x.to_string()))
                .collect();
            if let Some(models_obj) = config.get("models").and_then(Value::as_object) {
                let mut alias_names: Vec<String> = models_obj
                    .keys()
                    .filter(|k| !known.contains(*k))
                    .cloned()
                    .collect();
                alias_names.sort();
                if !alias_names.is_empty() {
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(self.tr_text("自定义别名")),
                    );
                    for alias in alias_names {
                        let set_alias = alias.clone();
                        let btn = self.settings_btn("agent-model-default-alias", "设为默认", th, cx, move |this, cx| {
                            this.settings_act(
                                "agent",
                                "POST",
                                "/api/v1/config".into(),
                                Some(json!({ "default_model": set_alias })),
                                cx,
                            );
                        });
                        col = col.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px(px(8.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(12.))
                                        .text_color(th.text)
                                        .child(alias),
                                )
                                .child(btn),
                        );
                    }
                }
            }
        }
        // Default permission cycle
        let perm_cur = config
            .get("default_permission_mode")
            .and_then(Value::as_str)
            .unwrap_or("manual")
            .to_string();
        let btn_perm = self.settings_btn(
            "agent-default-permission",
            &tr_fmt_named(self.locale(), "默认权限: {perm_cur}", &[("perm_cur", (perm_cur).to_string())]),
            th,
            cx,
            move |this, cx| {
                let next = match perm_cur.as_str() {
                    "manual" => "yolo",
                    "yolo" => "auto",
                    _ => "manual",
                };
                this.settings_act(
                    "agent",
                    "POST",
                    "/api/v1/config".into(),
                    Some(json!({ "default_permission_mode": next })),
                    cx,
                );
            },
        );
        col = col.child(btn_perm);
        // Default thinking cycle (levels from default model)
        let default_model = config.get("default_model").and_then(Value::as_str).unwrap_or("").to_string();
        let default_entry = models_items
            .iter()
            .find(|m| m.get("model").and_then(Value::as_str) == Some(default_model.as_str()));
        let efforts: Vec<String> = default_entry
            .and_then(|m| m.get("support_efforts"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|e| e.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        let caps: Vec<String> = default_entry
            .and_then(|m| m.get("capabilities"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|c| c.as_str().map(|x| x.to_string())).collect())
            .unwrap_or_default();
        let adaptive = default_entry
            .map(|m| {
                m.get("adaptive_thinking")
                    .or_else(|| m.get("adaptiveThinking"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        let availability = thinking_availability(&caps, adaptive, default_entry.is_some());
        let levels = thinking_segments(&efforts, availability);
        let default_effort: Option<String> = default_entry
            .and_then(|m| m.get("default_effort").or_else(|| m.get("defaultEffort")))
            .and_then(Value::as_str)
            .map(|x| x.to_string());
        let default_level = thinking_default_level(&efforts, default_effort.as_deref(), availability);
        let current_level: Option<String> = match config.get("thinking") {
            Some(Value::Object(o)) => {
                if o.get("enabled").and_then(Value::as_bool) == Some(false) {
                    if levels.iter().any(|l| l == "off") {
                        Some("off".to_string())
                    } else {
                        None
                    }
                } else if let Some(e) = o.get("effort").and_then(Value::as_str) {
                    if levels.iter().any(|l| l == e) {
                        Some(e.to_string())
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            Some(Value::String(s2)) => {
                if levels.iter().any(|l| l == s2) {
                    Some(s2.clone())
                } else {
                    None
                }
            }
            _ => None,
        };
        let display_level = current_level.clone().unwrap_or_else(|| default_level.clone());
        if default_model.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(self.tr_text("默认思考: 未设置默认模型")),
            );
        } else if levels.len() <= 1 {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(tr_fmt_named(self.locale(), "默认思考: {display_level}", &[("display_level", (display_level).to_string())])),
            );
        } else {
            let levels_now = levels.clone();
            let default_level_c = default_level.clone();
            let btn_think = self.settings_btn(
                "agent-default-thinking",
                &tr_fmt_named(self.locale(), "默认思考: {display_level}", &[("display_level", (display_level).to_string())]),
                th,
                cx,
                move |this, cx| {
                    let idx = levels_now.iter().position(|l| *l == display_level).unwrap_or(usize::MAX);
                    let picked = if idx == usize::MAX {
                        levels_now[0].clone()
                    } else {
                        levels_now[(idx + 1) % levels_now.len()].clone()
                    };
                    let committed = if picked == "off" {
                        "off".to_string()
                    } else if picked == "on" {
                        default_level_c.clone()
                    } else {
                        picked
                    };
                    let thinking_cfg = if committed == "off" {
                        json!({ "enabled": false })
                    } else if committed == "on" {
                        json!({ "enabled": true })
                    } else {
                        json!({ "enabled": true, "effort": committed })
                    };
                    this.settings_act(
                        "agent",
                        "POST",
                        "/api/v1/config".into(),
                        Some(json!({ "thinking": thinking_cfg })),
                        cx,
                    );
                },
            );
            col = col.child(btn_think);
        }
        // Default plan mode
        let plan_on = config.get("default_plan_mode").and_then(Value::as_bool).unwrap_or(false);
        let btn_plan = self.settings_btn(
            "agent-default-plan",
            &tr_fmt(self.locale(), "默认计划模式: {}", &[(if plan_on { "开" } else { "关" }).to_string()]),
            th,
            cx,
            move |this, cx| {
                this.settings_act(
                    "agent",
                    "POST",
                    "/api/v1/config".into(),
                    Some(json!({ "default_plan_mode": !plan_on })),
                    cx,
                );
            },
        );
        col = col.child(btn_plan);
        col = col.child(
            crate::packages::app_components::src::settings::compaction_settings::compaction_settings_el(
                config.get("loop_control"),
                None,
                self.locale(),
            ),
        );
        col = col.child(self.settings_secondary_models(&config, &models_items, th, cx));
        // Advisor
        let advisor = config.get("advisor").cloned().unwrap_or(Value::Null);
        let adv_on = advisor.get("enabled").and_then(Value::as_bool).unwrap_or(false);
        col = col.child(self.settings_input_el(&self.advisor_model_in, th));
        let adv_model_typed = self.advisor_model_in.read(cx).value().trim().to_string();
        if !adv_model_typed.is_empty()
            || adv_on
            || advisor
                .get("model")
                .and_then(Value::as_str)
                .is_some_and(|x| !x.is_empty())
        {
            col = col.child(self.settings_input_el(&self.advisor_effort_in, th));
        }
        let default_model_cfg = config
            .get("default_model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let btn_adv = self.settings_btn(
            "agent-advisor-toggle",
            &format!("Advisor: {}", if adv_on { "开" } else { "关" }),
            th,
            cx,
            move |this, cx| {
                let model_in = this.advisor_model_in.read(cx).value().trim().to_string();
                let effort_in = this.advisor_effort_in.read(cx).value().trim().to_string();
                let existing_model = advisor.get("model").and_then(Value::as_str).unwrap_or("").to_string();
                let existing_effort = advisor.get("effort").and_then(Value::as_str).unwrap_or("").to_string();
                let model = if !model_in.is_empty() {
                    model_in
                } else if !existing_model.is_empty() {
                    existing_model
                } else if !adv_on {
                    default_model_cfg.clone()
                } else {
                    String::new()
                };
                let effort = if !effort_in.is_empty() {
                    effort_in
                } else {
                    existing_effort
                };
                let mut adv = json!({ "enabled": !adv_on });
                if !model.is_empty() {
                    adv["model"] = Value::String(model);
                }
                if !effort.is_empty() {
                    adv["effort"] = Value::String(effort);
                }
                this.settings_act(
                    "agent",
                    "POST",
                    "/api/v1/config".into(),
                    Some(json!({ "advisor": adv })),
                    cx,
                );
            },
        );
        col = col.child(btn_adv);
        // ComposerSection local toggles
        col = col.child(div().text_size(px(12.)).text_color(th.muted).child(self.tr_text("编辑器")));
        let steer_on = local
            .get("runningSendMode")
            .and_then(Value::as_str)
            .map(|v| v != "queue")
            .unwrap_or(true);
        let local_for_steer = local.clone();
        let btn_steer = self.settings_btn(
            "agent-running-send-mode",
            &format!("运行中发送: {}", if steer_on { "转向" } else { "排队" }),
            th,
            cx,
            move |this, cx| {
                this.running_send_steer = !steer_on;
                this.running_tip_seen = true;
                this.running_tip_visible = false;
                let mut merged = local_for_steer.clone();
                if let Some(obj) = merged.as_object_mut() {
                    obj.insert(
                        "runningSendMode".to_string(),
                        Value::String(if steer_on { "queue" } else { "steer" }.to_string()),
                    );
                }
                this.settings_local("agent", "desktop-prefs.json", merged, cx);
            },
        );
        col = col.child(btn_steer);
        for (lix, (key, label)) in [
            ("pasteImageAutoMention", "粘贴图片自动提及"),
            ("externalSessionSync", "外部会话同步"),
            ("inlineSlashTrigger", "行内斜杠触发"),
            ("cacheHint", "缓存提示"),
            ("turnFolding", "回合折叠"),
            ("activityRunFolding", "活动运行折叠"),
        ]
        .iter()
        .enumerate()
        {
            let key = *key;
            let label = *label;
            let on = local.get(key).and_then(Value::as_bool).unwrap_or(matches!(
                key,
                "externalSessionSync" | "inlineSlashTrigger" | "cacheHint" | "activityRunFolding"
            ));
            col = col.child(self.local_toggle_row(th, label, on, &local, key, "agent", "desktop-prefs.json", 10 + lix, false, cx));
        }
        // Auto session title (server config)
        let auto_title = config.get("auto_session_title").and_then(Value::as_bool).unwrap_or(true);
        let btn_title = self.settings_btn(
            "agent-auto-title",
            &tr_fmt(self.locale(), "自动标题: {}", &[(if auto_title { "开" } else { "关" }).to_string()]),
            th,
            cx,
            move |this, cx| {
                this.settings_act(
                    "agent",
                    "POST",
                    "/api/v1/config".into(),
                    Some(json!({ "auto_session_title": !auto_title })),
                    cx,
                );
            },
        );
        col = col.child(btn_title);
        // Global AGENTS.md
        let server_home = data
            .get("home")
            .and_then(|h| h.get("home"))
            .and_then(Value::as_str)
            .filter(|x| !x.is_empty())
            .map(|x| x.to_string());
        let agents_path = match &server_home {
            Some(home) => std::path::PathBuf::from(home).join("AGENTS.md"),
            None => kimi_home().join("AGENTS.md"),
        };
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    crate::packages::app_components::src::settings::GlobalAgentsMdSetting::global_agents_md_setting_el(
                        &self.tr_text("全局 AGENTS.md"),
                        &agents_path.to_string_lossy(),
                        self.agents_md_dirty,
                        th,
                    )
                    .flex_1()
                    .min_w_0(),
                )
                .child({
                    let p = agents_path.to_string_lossy().to_string();
                    self.settings_btn("agent-agents-md-open", "打开", th, cx, move |this, cx| {
                        open_local_path(&p);
                        cx.notify();
                    })
                }),
        );
        // Global AGENTS.md editor (host fs:content, whitelist-gated server-side)
        {
            let agents_path_str = agents_path.to_string_lossy().to_string();
            let btn_edit_md = self.settings_btn("agent-agents-md-edit", "编辑全局 AGENTS.md", th, cx, move |this, cx| {
                let _ = this.cmd_tx.send(UiCmd::FsReadHost(agents_path_str.clone()));
                cx.notify();
            });
            col = col.child(btn_edit_md);
            if self.agents_md_text.is_some() {
                col = col.child(self.settings_input_el(&self.agents_md_in, th));
                let save_path = agents_path.to_string_lossy().to_string();
                let btn_save_md = self.settings_btn("agent-agents-md-save", "保存", th, cx, move |this, cx| {
                    if !this.agents_md_dirty {
                        return;
                    }
                    let raw_text = this.agents_md_in.read(cx).value().to_string();
                    let ending = this.agents_md_line_ending.clone();
                    let text = if ending == "\n" {
                        raw_text
                    } else {
                        raw_text.replace('\n', &ending)
                    };
                    let revision = this.agents_md_etag.clone();
                    let _ = this.cmd_tx.send(UiCmd::FsWriteHost(save_path.clone(), text, revision));
                    cx.notify();
                });
                let md_status: &str = if self.agents_md_dirty {
                    "有未保存的修改"
                } else if self.agents_md_etag.is_empty() {
                    "文件尚不存在，保存时将自动创建"
                } else {
                    ""
                };
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .text_color(th.faint)
                                .child(self.tr_text(md_status)),
                        )
                        .child(btn_save_md),
                );
                if self.agents_md_dirty {
                    let discard_path = agents_path.to_string_lossy().to_string();
                    let discard_label: &'static str = if self.agents_md_discard_pending {
                        "确认放弃修改?"
                    } else {
                        "放弃更改"
                    };
                    let btn_discard_md = self.settings_btn("agent-agents-md-discard", discard_label, th, cx, move |this, cx| {
                        if !this.agents_md_discard_pending {
                            this.agents_md_discard_pending = true;
                            cx.notify();
                            return;
                        }
                        this.agents_md_discard_pending = false;
                        this.agents_md_dirty = false;
                        let _ = this.cmd_tx.send(UiCmd::FsReadHost(discard_path.clone()));
                        cx.notify();
                    });
                    col = col.child(btn_discard_md);
                }
            }
        }
        // Default tools toggles
        if let Some(tools_data) = data.get("tools") {
            let catalog = Self::settings_array(tools_data, &["tools", "items", "catalog"]);
            let cfg_tools = config.get("tools").cloned().unwrap_or(Value::Null);
            let saved_enabled_undefined =
                !matches!(cfg_tools.get("enabled"), Some(Value::Array(_)));
            let mut enabled_list: Vec<String> = cfg_tools
                .get("enabled")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default();
            let mut disabled_list: Vec<String> = cfg_tools
                .get("disabled")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default();
            enabled_list.sort();
            enabled_list.dedup();
            disabled_list.sort();
            disabled_list.dedup();
            let sig_of = |undefined: bool, en: &[String], dis: &[String]| -> String {
                format!(
                    "{}\u{1f}{}\u{1f}{}",
                    if undefined { "U" } else { "A" },
                    en.join("\u{1e}"),
                    dis.join("\u{1e}")
                )
            };
            let cur_sig = sig_of(saved_enabled_undefined, &enabled_list, &disabled_list);
            if self.tool_draft_enabled.is_none()
                || (!self.tool_draft_dirty && self.tool_draft_seed != cur_sig)
            {
                self.tool_draft_enabled = Some(enabled_list.clone());
                self.tool_draft_disabled = Some(disabled_list.clone());
                self.tool_draft_enabled_undefined = saved_enabled_undefined;
                self.tool_draft_seed = cur_sig.clone();
                self.tool_draft_dirty = false;
                self.tool_draft_discard_pending = false;
            }
            let draft_enabled = self
                .tool_draft_enabled
                .clone()
                .unwrap_or_else(|| enabled_list.clone());
            let draft_disabled = self
                .tool_draft_disabled
                .clone()
                .unwrap_or_else(|| disabled_list.clone());
            let draft_enabled_undefined = self.tool_draft_enabled_undefined;
            let has_remote_hosts = data
                .get("hosts")
                .map(|h| !Self::settings_array(h, &["hosts", "items"]).is_empty())
                .unwrap_or(false);
            let saved_enabled_count = catalog
                .iter()
                .filter_map(|t| {
                    let n = Self::settings_pick(t, &["name", "id"]);
                    if n.is_empty() { None } else { Some(n) }
                })
                .filter(|tname: &String| {
                    !tname.is_empty()
                        && !disabled_list.contains(tname)
                        && (saved_enabled_undefined
                            || enabled_list.is_empty()
                            || enabled_list.contains(tname))
                })
                .count();
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_size(px(12.)).text_color(th.muted).child(self.tr_text("内置工具")))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.))
                            .text_color(th.faint)
                            .child(self.tr_text(if has_remote_hosts {
                                "开启或禁用 Agent 可用的工具集合，仅对本机项目生效"
                            } else {
                                "开启或禁用 Agent 可用的工具集合"
                            })),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.faint)
                            .child(tr_fmt(
                                self.locale(),
                                "{} / {} 已开启",
                                &[
                                    saved_enabled_count.to_string(),
                                    catalog.len().to_string(),
                                ],
                            )),
                    ),
            );
            if catalog.is_empty()
                || catalog
                    .iter()
                    .all(|t| Self::settings_pick(t, &["name", "id"]).is_empty())
            {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(self.tr_text("没有可配置的内置工具")),
                );
            }
            let tool_label_of = |name: &str| -> String {
                match name {
                    "Read" => "读取文件".to_string(),
                    "Write" => "写入文件".to_string(),
                    "Edit" => "编辑文件".to_string(),
                    "Glob" => "按文件名查找".to_string(),
                    "Grep" => "搜索文件内容".to_string(),
                    "Bash" => "执行终端命令".to_string(),
                    "TaskList" => "列出后台任务".to_string(),
                    "TaskOutput" => "读取任务输出".to_string(),
                    "TaskStop" => "停止后台任务".to_string(),
                    "WaitFor" => "等待任务完成".to_string(),
                    "WebSearch" => "网页搜索".to_string(),
                    "FetchURL" => "抓取网页内容".to_string(),
                    "TodoList" => "待办清单".to_string(),
                    "ExitPlanMode" => "审批计划".to_string(),
                    "Agent" => "子智能体".to_string(),
                    "AgentSwarm" => "Swarm 并行子智能体".to_string(),
                    "AskUserQuestion" => "向用户提问".to_string(),
                    "Skill" => "调用 Skill".to_string(),
                    "NotifyUser" => "发送进展通知".to_string(),
                    "CreateGoal" => "创建目标".to_string(),
                    "GetGoal" => "读取目标".to_string(),
                    "SetGoalBudget" => "设置目标预算".to_string(),
                    "UpdateGoal" => "更新目标状态".to_string(),
                    "CronCreate" => "创建定时任务".to_string(),
                    "CronList" => "查看定时任务".to_string(),
                    "CronDelete" => "删除定时任务".to_string(),
                    "TowerInit" => "初始化工作区".to_string(),
                    "TowerPlan" => "拆分任务与分支".to_string(),
                    "TowerSpawn" => "启动工作与评审智能体".to_string(),
                    "TowerMerge" => "合并任务分支".to_string(),
                    "TowerRebase" => "变基任务分支".to_string(),
                    "TowerTeardown" => "清理工作区".to_string(),
                    "TowerComplete" => "完成任务".to_string(),
                    "TowerSend" => "发送内部消息".to_string(),
                    "TowerInbox" => "读取收件箱".to_string(),
                    "TowerFinding" => "提交问题发现".to_string(),
                    "TowerReview" => "提交评审结论".to_string(),
                    "TowerMission" => "查看或更新任务".to_string(),
                    "TowerStatus" => "查看工作区状态".to_string(),
                    other => other.to_string(),
                }
            };
            let tool_groups: Vec<(&str, Vec<&str>)> = vec![
                ("文件与搜索", vec!["Read", "Write", "Edit", "Glob", "Grep"]),
                (
                    "终端与后台任务",
                    vec!["Bash", "TaskList", "TaskOutput", "TaskStop", "WaitFor"],
                ),
                ("网络访问", vec!["WebSearch", "FetchURL"]),
                (
                    "规划与协作",
                    vec![
                        "TodoList",
                        "ExitPlanMode",
                        "Agent",
                        "AgentSwarm",
                        "AskUserQuestion",
                        "Skill",
                        "NotifyUser",
                    ],
                ),
                (
                    "目标管理",
                    vec!["CreateGoal", "GetGoal", "SetGoalBudget", "UpdateGoal"],
                ),
                ("定时任务", vec!["CronCreate", "CronList", "CronDelete"]),
                (
                    "Tower 多智能体工作区",
                    vec![
                        "TowerInit",
                        "TowerPlan",
                        "TowerSpawn",
                        "TowerMerge",
                        "TowerRebase",
                        "TowerTeardown",
                        "TowerComplete",
                        "TowerSend",
                        "TowerInbox",
                        "TowerFinding",
                        "TowerReview",
                        "TowerMission",
                        "TowerStatus",
                    ],
                ),
            ];
            let catalog_names: Vec<String> = catalog
                .iter()
                .filter_map(|t| {
                    let n = Self::settings_pick(t, &["name", "id"]);
                    if n.is_empty() { None } else { Some(n) }
                })
                .collect();
            let mut grouped: Vec<(&str, Vec<String>)> = Vec::new();
            for (gtitle, gnames) in &tool_groups {
                let present: Vec<String> = gnames
                    .iter()
                    .filter(|n| catalog_names.iter().any(|c| c == *n))
                    .map(|n| n.to_string())
                    .collect();
                if !present.is_empty() {
                    grouped.push((gtitle, present));
                }
            }
            let known_names: Vec<String> =
                tool_groups.iter().flat_map(|(_, ns)| ns.iter().map(|n| n.to_string())).collect();
            let other_tools: Vec<String> = catalog_names
                .iter()
                .filter(|n| !known_names.contains(*n))
                .cloned()
                .collect();
            if !other_tools.is_empty() {
                grouped.push(("其他工具", other_tools));
            }
            let seed_c = self.tool_draft_seed.clone();
            for (group_title, group_tools) in &grouped {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(self.tr_text(group_title)),
                );
                for tname in group_tools {
                    let is_enabled = !draft_disabled.contains(tname)
                        && (draft_enabled.is_empty() || draft_enabled.contains(tname));
                    let label = tool_label_of(tname);
                    let display = if label == *tname {
                        tname.clone()
                    } else {
                        format!("{label} ({tname})")
                    };
                    let enabled_list_c = draft_enabled.clone();
                    let disabled_list_c = draft_disabled.clone();
                    let enabled_undefined_c = draft_enabled_undefined;
                    let tname_c = tname.clone();
                    let seed_c2 = seed_c.clone();
                    let btn = self.settings_btn(
                        "agent-tool-toggle",
                        &format!(
                            "{}: {}",
                            display,
                            self.tr_text(if is_enabled { "开" } else { "关" })
                        ),
                        th,
                        cx,
                        move |this, cx| {
                            let mut enabled_now = enabled_list_c.clone();
                            let mut disabled_now = disabled_list_c.clone();
                            if is_enabled {
                                if !disabled_now.contains(&tname_c) {
                                    disabled_now.push(tname_c.clone());
                                }
                            } else {
                                disabled_now.retain(|n| n != &tname_c);
                                if !enabled_undefined_c
                                    && !enabled_list_c.is_empty()
                                    && !enabled_now.contains(&tname_c)
                                {
                                    enabled_now.push(tname_c.clone());
                                }
                            }
                            enabled_now.sort();
                            enabled_now.dedup();
                            disabled_now.sort();
                            disabled_now.dedup();
                            let draft_sig = format!(
                                "{}\u{1f}{}\u{1f}{}",
                                if enabled_undefined_c { "U" } else { "A" },
                                enabled_now.join("\u{1e}"),
                                disabled_now.join("\u{1e}")
                            );
                            this.tool_draft_enabled = Some(enabled_now);
                            this.tool_draft_disabled = Some(disabled_now);
                            this.tool_draft_dirty = draft_sig != seed_c2;
                            this.tool_draft_discard_pending = false;
                            cx.notify();
                        },
                    );
                    col = col.child(btn);
                }
            }
            if self.tool_draft_dirty {
                let save_enabled = draft_enabled.clone();
                let save_disabled = draft_disabled.clone();
                let save_enabled_undefined = draft_enabled_undefined;
                let btn_save_tools = self.settings_btn(
                    "agent-tools-save",
                    "保存",
                    th,
                    cx,
                    move |this, cx| {
                        let mut tools_body = json!({ "disabled": save_disabled.clone() });
                        if !save_enabled_undefined {
                            tools_body["enabled"] = json!(save_enabled.clone());
                        }
                        this.settings_act(
                            "agent",
                            "POST",
                            "/api/v1/config".into(),
                            Some(json!({ "tools": tools_body })),
                            cx,
                        );
                        cx.notify();
                    },
                );
                let discard_enabled = enabled_list.clone();
                let discard_disabled = disabled_list.clone();
                let discard_undefined = saved_enabled_undefined;
                let discard_label: &'static str = if self.tool_draft_discard_pending {
                    "确认放弃更改?"
                } else {
                    "放弃更改"
                };
                let btn_discard_tools = self.settings_btn(
                    "agent-tools-discard",
                    discard_label,
                    th,
                    cx,
                    move |this, cx| {
                        if !this.tool_draft_discard_pending {
                            this.tool_draft_discard_pending = true;
                            cx.notify();
                            return;
                        }
                        this.tool_draft_discard_pending = false;
                        this.tool_draft_enabled = Some(discard_enabled.clone());
                        this.tool_draft_disabled = Some(discard_disabled.clone());
                        this.tool_draft_enabled_undefined = discard_undefined;
                        this.tool_draft_dirty = false;
                        cx.notify();
                    },
                );
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(self.tr_text("有未保存的更改")),
                        )
                        .child(btn_save_tools)
                        .child(btn_discard_tools),
                );
            }
        }
        content.child(col)
    }

    pub fn settings_account(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        self.ensure_login_region_probe();
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.account")));
        let is_free_account = match data.get("userinfo") {
            Some(v) => {
                let src = v.get("userInfo").unwrap_or(v);
                let dist = src.get("distribution").unwrap_or(src);
                let level = dist
                    .get("userLevel")
                    .or_else(|| dist.get("user_level"))
                    .and_then(Value::as_i64);
                let goods = dist
                    .get("goodsVersion")
                    .or_else(|| dist.get("goods_version"))
                    .and_then(Value::as_i64);
                match level {
                    Some(l) => l <= if goods == Some(2) { 15 } else { 10 },
                    None => false,
                }
            }
            None => false,
        };
        if is_free_account {
            let is_global = data
                .get("region")
                .and_then(|r| r.get("region"))
                .and_then(Value::as_str)
                == Some("global");
            let upgrade_url = if is_global {
                "https://www.kimi.ai/code?from=kimi_code_desktop"
            } else {
                "https://www.kimi.com/code?from=kimi_code_desktop"
            };
            col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("settings.planUsage.title")));
            col = col.child(self.plan_upgrade_card_el(th, is_global, cx));
        }
        if let Some(userinfo) = data.get("userinfo") {
            let userinfo_rows_src = userinfo.get("userInfo").unwrap_or(userinfo);
            for (k, v) in Self::settings_scalar_rows(userinfo_rows_src) {
                col = col.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(12.))
                        .child(div().w(px(120.)).flex_none().text_color(th.muted).child(k))
                        .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                );
            }
        }
        if let Some(card) = self.plan_usage_card_el(th, data, cx) {
            col = col.child(card);
        }
        col = col.child(self.quota_reset_cards_live_el(th, data, cx));
        if let Some(region) = data.get("region") {
            let region_text = region.get("region").and_then(Value::as_str).unwrap_or("");
            if !region_text.is_empty() {
                col = col.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(12.))
                        .child(div().w(px(120.)).flex_none().text_color(th.muted).child(self.tr_text("区域")))
                        .child(
                            div()
                                .flex_1()
                                .text_color(th.text)
                                .child(
                                    match region_text {
                                        "mainland-cn" => "中国大陆",
                                        "global" => "全球",
                                        other => other,
                                    }
                                    .to_string(),
                                ),
                        ),
                );
            }
        }
        if let Some(auth) = data.get("auth") {
            for (k, v) in Self::settings_scalar_rows(auth) {
                col = col.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(12.))
                        .child(div().w(px(120.)).flex_none().text_color(th.muted).child(k))
                        .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                );
            }
        }
        if let Some(login) = data.get("login") {
            if !login.is_null() {
                let status = Self::settings_pick(login, &["status"]);
                if !status.is_empty() {
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(tr_fmt_named(self.locale(), "登录状态: {status}", &[("status", (status).to_string())])),
                    );
                }
            }
        }
        let locale = self.locale();
        let login_cards = self.login_choice_cards(
            th,
            cx,
            "account-login-card",
            vec![
                (
                    Some("mainland-cn".into()),
                    t(locale, "login.region_cn_hint").replace("{domain}", "kimi.com"),
                    None,
                ),
                (
                    Some("global".into()),
                    t(locale, "login.region_overseas_hint").replace("{domain}", "kimi.ai"),
                    None,
                ),
            ],
            (
                t(locale, "login.oauth_title").to_string(),
                Some(t(locale, "login.oauth_hint").to_string()),
            ),
        );
        col = col.child(login_cards);
        let login_opt_labels = vec![
            t(locale, "login.region_cn_hint").replace("{domain}", "kimi.com"),
            t(locale, "login.region_overseas_hint").replace("{domain}", "kimi.ai"),
        ];
        col = col.child(
            crate::packages::app_components::src::auth::platform_login_options::platform_login_options_el(
                &t(locale, "login.oauth_title"),
                &login_opt_labels,
                self.settings_error.as_deref().unwrap_or(""),
                th,
            ),
        );
        let btn_poll = self.settings_btn("oauth-poll", "刷新登录状态", th, cx, |this, cx| {
            this.settings_act("account", "GET", "/api/v1/oauth/login".into(), None, cx);
        });
        let btn_cancel = self.settings_btn("oauth-cancel", "取消登录", th, cx, |this, cx| {
            this.settings_act("account", "DELETE", "/api/v1/oauth/login".into(), None, cx);
        });
        let btn_logout = self.settings_btn("oauth-logout", "登出", th, cx, |this, cx| {
            this.settings_act("account", "POST", "/api/v1/oauth/logout".into(), Some(json!({})), cx);
        });
        col = col.child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(btn_poll)
                .child(btn_cancel)
                .child(btn_logout),
        );
        if let Some(ws_data) = data.get("workspaces") {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(self.tr_text("托管工作区")),
            );
            for entry in Self::settings_array(ws_data, &["workspaces"]) {
                let name = Self::settings_pick(&entry, &["name", "key", "id"]);
                let kind = Self::settings_pick(&entry, &["kind"]);
                let current = entry.get("current").and_then(Value::as_bool).unwrap_or(false);
                let switchable = entry
                    .get("switchable")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(format!("{}{}", name, if current { "（当前）" } else { "" })),
                    );
                if !current && switchable {
                    let business_id =
                        Self::settings_pick(&entry, &["business_id", "key", "id"]);
                    let is_business = kind == "business" || !business_id.is_empty() && kind != "personal";
                    let body = if is_business && kind == "business" {
                        json!({ "target": { "kind": "business", "business_id": business_id } })
                    } else {
                        json!({ "target": { "kind": "personal" } })
                    };
                    let btn = self.settings_btn("oauth-switch-ws", "切换", th, cx, move |this, cx| {
                        this.settings_act(
                            "account",
                            "POST",
                            "/api/v1/oauth/workspaces/switch".into(),
                            Some(body.clone()),
                            cx,
                        );
                    });
                    row = row.child(btn);
                }
                col = col.child(row);
            }
        }
        content.child(col)
    }

    pub fn new_session_admin_batch(
    ) -> crate::packages::app_components::src::admin::useSessionAdminBatch::SessionAdminBatch {
        crate::packages::app_components::src::admin::useSessionAdminBatch::SessionAdminBatch::new()
    }

    pub fn clear_embedded_auth(
        search: &str,
        deps: &mut dyn crate::apps::desktop::src::renderer::lib::embeddedServerAuth::EmbeddedServerAuthDeps,
    ) -> bool {
        crate::apps::desktop::src::renderer::lib::embeddedServerAuth::clear_embedded_server_credential(
            search,
            deps,
        )
    }
}

pub trait SettingsDialogHost {
    fn set_running_send_mode(&mut self, mode: &str);
    fn set_experimental_flag(&mut self, id: &str, on: bool) -> bool;
    fn set_beta_features_enabled(&mut self, on: bool) -> bool;
    fn set_notify_user_enabled(&mut self, on: bool) -> bool;
    fn show_auto_review_fallback_notice(&self) -> bool;
    fn confirm_dialog(&mut self, title_key: &str, message_key: &str) -> bool;
    fn emit_color_scheme(&mut self, scheme: &str);
    fn emit_font_scale(&mut self, scale: &str);
    fn set_vibrancy(&mut self, on: bool);
    fn set_prevent_system_sleep(&mut self, mode: &str) -> Result<(), String>;
    fn set_prevent_lid_sleep(&mut self, on: bool) -> Result<(), String>;
    fn prevent_lid_sleep_current(&self) -> bool;
    fn set_linux_native_title_bar(&mut self, on: bool) -> Result<String, String>;
    fn emit_set_notify(&mut self, on: bool);
    fn open_external(&mut self, url: &str);
    fn save_default_open_in_target(&mut self, app_id: &str);
    fn set_dock_icon_choice(&mut self, choice: &str);
    fn download_trace_log(&mut self);
    fn refresh_runtime_environment(&mut self) -> bool;
    fn copy_text(&mut self, text: &str) -> bool;
    fn set_auto_download(&mut self, on: bool);
    fn check_and_open_update(&mut self) -> String;
    fn emit_update_config(&mut self, patch: &Value);
    fn confirm_global_agents_md_discard(&mut self) -> bool;
    fn confirm_default_tools_discard(&mut self) -> bool;
    fn emit_close(&mut self);
    fn update_config_api(&mut self, patch: &Value) -> Result<(), String>;
    fn load_archived_sessions(&mut self) -> Result<Vec<Value>, String>;
    fn restore_session(&mut self, id: &str) -> bool;
    fn delete_session_with_toast(&mut self, id: &str);
    fn is_session_deleted(&self, id: &str) -> bool;
    fn select_session(&mut self, id: &str);
    fn notify(&mut self, severity: &str, key: &str);
    fn track_setting_changed(&mut self, key: &str, value: &str);
    fn translate_exists(&self, key: &str) -> bool;
    fn translate(&self, key: &str) -> String;
    fn workspace_of_session(&self, session: &Value) -> (String, String, Option<String>);
    fn server_version(&self) -> Option<String>;
    fn daemon_endpoint(&self) -> String;
}

pub use super::settings_host::DesktopSettingsDialogHost;
use super::settings_host::SettingsAction;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsDialogController {
    pub active_tab: String,
    pub highlighted_setting: Option<String>,
    pub highlight_timer_active: bool,
    pub body_scrolling: bool,
    pub prevent_sleep_busy: bool,
    pub prevent_system_sleep_failed: bool,
    pub prevent_lid_sleep_failed: bool,
    pub native_title_bar: bool,
    pub runtime_environment_open: bool,
    pub copied_server_version: bool,
    pub copied_server_address: bool,
    pub checking_update: bool,
    pub check_result_outcome: Option<String>,
    pub global_agents_md_open: bool,
    pub default_tools_open: bool,
    pub github_token: String,
    pub github_saving: bool,
    pub archived_items: Vec<Value>,
    pub archived_loading: bool,
    pub archived_loaded: bool,
}

impl SettingsDialogController {
    pub fn on_running_send_mode_change(&self, host: &mut dyn SettingsDialogHost, mode: &str) {
        host.set_running_send_mode(mode);
        host.track_setting_changed("running-send-mode", mode);
    }

    pub fn find_experimental_feature<'a>(features: &'a [Value], id: &str) -> Option<&'a Value> {
        features
            .iter()
            .find(|f| f.get("id").and_then(Value::as_str) == Some(id))
    }

    pub fn is_experimental_feature_locked(source: &str) -> bool {
        matches!(source, "env" | "master-env" | "beta-config")
    }

    pub fn experimental_toggle_locked(id: &str, source: &str, beta_master_env: bool) -> bool {
        match id {
            "context_inspector" => source == "env" || beta_master_env,
            "prompt_prediction" | "prompt_optimizer" | "associative_memory" | "notify_user" | "session_mentions" | "sidebar_multi_tab" | "tower" | "auto_review" => source == "env",
            _ => Self::is_experimental_feature_locked(source),
        }
    }

    pub fn experimental_feature_title(host: &dyn SettingsDialogHost, id: &str, title: &str) -> String {
        let key = format!("settings.lab.features.{id}.title");
        if host.translate_exists(&key) {
            host.translate(&key)
        } else if !title.is_empty() {
            title.to_string()
        } else {
            id.to_string()
        }
    }

    pub fn experimental_feature_description(host: &dyn SettingsDialogHost, id: &str, description: &str) -> String {
        let key = format!("settings.lab.features.{id}.description");
        if host.translate_exists(&key) {
            host.translate(&key)
        } else {
            description.to_string()
        }
    }

    pub fn on_other_experimental_feature_change(&self, host: &mut dyn SettingsDialogHost, id: &str, on: bool) {
        let _ = host.set_experimental_flag(id, on);
    }

    pub fn on_beta_master_change(&self, host: &mut dyn SettingsDialogHost, on: bool) {
        if on
            && !host.confirm_dialog(
                "settings.lab.enableAllBetaConfirmTitle",
                "settings.lab.enableAllBetaConfirmMessage",
            )
        {
            return;
        }
        if host.set_beta_features_enabled(on) {
            host.track_setting_changed("beta-features", if on { "on" } else { "off" });
        }
    }

    pub fn on_context_inspector_change(&self, host: &mut dyn SettingsDialogHost, on: bool) {
        if host.set_experimental_flag("context_inspector", on) {
            host.track_setting_changed("context-inspector", if on { "on" } else { "off" });
        }
    }

    pub fn on_notify_user_change(&self, host: &mut dyn SettingsDialogHost, on: bool) {
        if host.set_notify_user_enabled(on) {
            host.track_setting_changed("notify-user", if on { "on" } else { "off" });
        }
    }

    pub fn on_session_mentions_change(&self, host: &mut dyn SettingsDialogHost, on: bool) {
        if host.set_experimental_flag("session_mentions", on) {
            host.track_setting_changed("session-mentions", if on { "on" } else { "off" });
        }
    }

    pub fn on_sidebar_tabs_change(&self, host: &mut dyn SettingsDialogHost, on: bool) {
        if host.set_experimental_flag("sidebar_multi_tab", on) {
            host.track_setting_changed("sidebar-multi-tab", if on { "on" } else { "off" });
        }
    }

    pub fn on_tower_change(&self, host: &mut dyn SettingsDialogHost, on: bool) {
        if host.set_experimental_flag("tower", on) {
            host.track_setting_changed("tower", if on { "on" } else { "off" });
        }
    }

    pub fn on_auto_review_change(&self, host: &mut dyn SettingsDialogHost, on: bool) {
        if host.set_experimental_flag("auto_review", on) {
            host.track_setting_changed("auto-review", if on { "on" } else { "off" });
            if on && host.show_auto_review_fallback_notice() {
                let _ = host.confirm_dialog(
                    "settings.lab.autoReviewFallbackNoticeTitle",
                    "settings.lab.autoReviewFallbackNoticeMessage",
                );
            }
        }
    }

    pub fn on_color_scheme(&self, host: &mut dyn SettingsDialogHost, scheme: &str) {
        host.emit_color_scheme(scheme);
    }

    pub fn on_font_scale(&self, host: &mut dyn SettingsDialogHost, scale: &str) {
        host.emit_font_scale(scale);
    }

    pub fn on_vibrancy_change(&self, host: &mut dyn SettingsDialogHost, on: bool) {
        host.set_vibrancy(on);
        host.track_setting_changed("vibrancy", if on { "on" } else { "off" });
    }

    pub fn on_prevent_system_sleep_change(&mut self, host: &mut dyn SettingsDialogHost, mode: &str) {
        if self.prevent_sleep_busy
            || !matches!(mode, "allow-sleep" | "prevent-app-suspension" | "prevent-display-sleep")
        {
            return;
        }
        self.prevent_sleep_busy = true;
        self.prevent_system_sleep_failed = false;
        let ok = host.set_prevent_system_sleep(mode).is_ok();
        self.prevent_sleep_busy = false;
        if !ok {
            self.prevent_system_sleep_failed = true;
            return;
        }
        host.track_setting_changed("prevent-system-sleep", mode);
    }

    pub fn on_prevent_lid_sleep_change(&mut self, host: &mut dyn SettingsDialogHost, on: bool) {
        if self.prevent_sleep_busy {
            return;
        }
        self.prevent_sleep_busy = true;
        self.prevent_lid_sleep_failed = false;
        let ok = host.set_prevent_lid_sleep(on).is_ok();
        self.prevent_sleep_busy = false;
        if !ok {
            self.prevent_lid_sleep_failed = true;
            return;
        }
        host.track_setting_changed("prevent-lid-sleep", if on { "on" } else { "off" });
    }

    pub fn on_prevent_lid_sleep_repair(&mut self, host: &mut dyn SettingsDialogHost) {
        if self.prevent_sleep_busy {
            return;
        }
        self.prevent_sleep_busy = true;
        self.prevent_lid_sleep_failed = false;
        let current = host.prevent_lid_sleep_current();
        if host.set_prevent_lid_sleep(current).is_err() {
            self.prevent_lid_sleep_failed = true;
        }
        self.prevent_sleep_busy = false;
    }

    pub fn native_title_bar_bridge(&self, available: bool) -> bool {
        available
    }

    pub fn on_native_title_bar_change(&mut self, host: &mut dyn SettingsDialogHost, on: bool) {
        if on == self.native_title_bar {
            return;
        }
        if !host.confirm_dialog(
            "settings.nativeTitleBarRestartTitle",
            "settings.nativeTitleBarRestartMessage",
        ) {
            return;
        }
        if host.set_linux_native_title_bar(on).ok().as_deref() == Some("relaunching") {
            self.native_title_bar = on;
            host.track_setting_changed("native-title-bar", if on { "on" } else { "off" });
        }
    }

    pub fn on_notify_change(&self, host: &mut dyn SettingsDialogHost, on: bool) {
        host.emit_set_notify(on);
        host.track_setting_changed("notifications", if on { "on" } else { "off" });
    }

    pub fn clear_highlight_timer(&mut self) {
        self.highlight_timer_active = false;
    }

    pub fn prefers_reduced_motion(reduced: bool) -> bool {
        reduced
    }

    pub fn trigger_setting_highlight(&mut self, key: Option<&str>) {
        self.clear_highlight_timer();
        let Some(key) = key.filter(|k| !k.is_empty()) else {
            self.highlighted_setting = None;
            return;
        };
        if key == "running-send-mode" && self.active_tab != "agent" {
            self.active_tab = "agent".to_string();
        }
        self.highlighted_setting = Some(key.to_string());
        self.highlight_timer_active = true;
    }

    pub fn on_body_scroll(&mut self) {
        self.body_scrolling = true;
    }

    pub fn open_agreement(&self, host: &mut dyn SettingsDialogHost, url: &str) {
        host.open_external(url);
    }

    pub fn handle_keydown(
        &mut self,
        host: &mut dyn SettingsDialogHost,
        key: &str,
        confirm_open: bool,
        conflict_open: bool,
    ) -> bool {
        if key == "Escape" && !confirm_open && !conflict_open && !self.runtime_environment_open {
            self.request_close(host);
            return true;
        }
        false
    }

    pub fn on_default_open_in_change(&self, host: &mut dyn SettingsDialogHost, app_id: &str) {
        host.save_default_open_in_target(app_id);
        host.track_setting_changed(
            "open-in-default",
            if app_id.is_empty() { "auto" } else { app_id },
        );
    }

    pub fn on_dock_icon_change(&self, host: &mut dyn SettingsDialogHost, value: &str) {
        host.set_dock_icon_choice(value);
        host.track_setting_changed("dock-icon", value);
    }

    pub fn export_log(&self, host: &mut dyn SettingsDialogHost) {
        host.download_trace_log();
    }

    pub fn open_runtime_environment(&mut self, host: &mut dyn SettingsDialogHost) {
        if host.refresh_runtime_environment() {
            self.runtime_environment_open = true;
        }
    }

    pub fn copy_server_version(&mut self, host: &mut dyn SettingsDialogHost) {
        if let Some(ver) = host.server_version() {
            if host.copy_text(&ver) {
                self.copied_server_version = true;
            }
        }
    }

    pub fn copy_server_address(&mut self, host: &mut dyn SettingsDialogHost) {
        let ep = host.daemon_endpoint();
        if host.copy_text(&ep) {
            self.copied_server_address = true;
        }
    }

    pub fn on_auto_download_change(&self, host: &mut dyn SettingsDialogHost, on: bool) {
        host.set_auto_download(on);
    }

    pub fn on_check_update(&mut self, host: &mut dyn SettingsDialogHost) {
        if self.checking_update {
            return;
        }
        self.checking_update = true;
        self.check_result_outcome = None;
        let outcome = host.check_and_open_update();
        self.check_result_outcome = Some(outcome);
        self.checking_update = false;
    }

    pub fn extract_config_model_provider(raw: &Value) -> Option<String> {
        raw.as_object()?
            .get("provider")?
            .as_str()
            .map(str::to_string)
    }

    pub fn format_config_model_label(id: &str, raw: &Value, provider: Option<&str>) -> String {
        let Some(obj) = raw.as_object() else {
            return id.to_string();
        };
        let model = obj.get("model").and_then(Value::as_str);
        let resolved_provider = provider
            .map(str::to_string)
            .or_else(|| Self::extract_config_model_provider(raw));
        match (model, resolved_provider) {
            (Some(m), Some(p)) => format!("{id} ({p}/{m})"),
            (Some(m), None) => format!("{id} ({m})"),
            _ => id.to_string(),
        }
    }

    pub fn config_bool(value: Option<bool>) -> bool {
        value == Some(true)
    }

    pub fn set_default_model(&self, host: &mut dyn SettingsDialogHost, value: &str, current: Option<&str>) {
        if value.is_empty() || current == Some(value) {
            return;
        }
        host.emit_update_config(&json!({ "defaultModel": value }));
    }

    pub fn set_default_permission_mode(&self, host: &mut dyn SettingsDialogHost, mode: &str, current: &str) {
        if mode == current {
            return;
        }
        host.emit_update_config(&json!({ "defaultPermissionMode": mode }));
    }

    pub fn update_secondary_model(&self, host: &mut dyn SettingsDialogHost, patch: &Value) {
        host.emit_update_config(&json!({ "secondaryModel": patch }));
    }

    pub fn set_advisor_enabled(&self, host: &mut dyn SettingsDialogHost, enabled: bool, model: Option<&str>, effort: Option<&str>) {
        host.emit_update_config(&json!({
            "advisor": {
                "enabled": enabled,
                "model": model,
                "effort": effort,
            }
        }));
    }

    pub fn set_advisor_selection(&self, host: &mut dyn SettingsDialogHost, model: Option<&str>, effort: Option<&str>) {
        let trimmed = model.unwrap_or("").trim();
        host.emit_update_config(&json!({
            "advisor": {
                "enabled": !trimmed.is_empty(),
                "model": (!trimmed.is_empty()).then_some(trimmed),
                "effort": effort.filter(|e| !e.is_empty()),
            }
        }));
    }

    pub fn update_completion_guard(&self, host: &mut dyn SettingsDialogHost, current: &Value, patch: &Value) {
        let mut merged = current.as_object().cloned().unwrap_or_default();
        if let Some(p) = patch.as_object() {
            for (k, v) in p {
                merged.insert(k.clone(), v.clone());
            }
        }
        host.emit_update_config(&json!({ "completionGuard": Value::Object(merged) }));
    }

    pub fn set_completion_guard_max_attempts(&self, host: &mut dyn SettingsDialogHost, current: &Value, value: i64) {
        let clamped = value.clamp(1, 10);
        self.update_completion_guard(host, current, &json!({ "maxAttemptsPerItem": clamped }));
    }

    pub fn toggle_config_boolean(&self, host: &mut dyn SettingsDialogHost, key: &str, current: Option<bool>) {
        host.emit_update_config(&json!({ key: !Self::config_bool(current) }));
    }

    pub fn default_thinking_level(configured: Option<&str>, fallback: &str) -> String {
        configured.unwrap_or(fallback).to_string()
    }

    pub fn set_default_thinking_segment(&self, host: &mut dyn SettingsDialogHost, level: &str) {
        host.emit_update_config(&json!({ "thinking": level }));
    }

    pub fn toggle_telemetry(&self, host: &mut dyn SettingsDialogHost, current_enabled: bool) {
        let next = !current_enabled;
        host.track_setting_changed("telemetry", if next { "on" } else { "off" });
        host.emit_update_config(&json!({ "telemetry": next }));
    }

    pub fn set_session_rating_prompts(&self, host: &mut dyn SettingsDialogHost, enabled: bool) {
        host.emit_update_config(&json!({ "disableFeedbackSurvey": !enabled }));
    }

    pub fn confirm_discard(&self, host: &mut dyn SettingsDialogHost) -> bool {
        if self.global_agents_md_open && !host.confirm_global_agents_md_discard() {
            return false;
        }
        if self.default_tools_open && !host.confirm_default_tools_discard() {
            return false;
        }
        true
    }

    pub fn set_tab(&mut self, host: &mut dyn SettingsDialogHost, tab: &str) {
        if tab != self.active_tab {
            if !self.confirm_discard(host) {
                return;
            }
            self.clear_highlight_timer();
            self.highlighted_setting = None;
        }
        self.active_tab = tab.to_string();
    }

    pub fn request_close(&self, host: &mut dyn SettingsDialogHost) {
        if self.confirm_discard(host) {
            host.emit_close();
        }
    }

    pub fn save_github_token(&mut self, host: &mut dyn SettingsDialogHost) {
        let token = self.github_token.trim().to_string();
        if token.is_empty() {
            return;
        }
        self.github_saving = true;
        match host.update_config_api(&json!({ "github": { "token": token } })) {
            Ok(()) => {
                self.github_token.clear();
                host.notify("info", "settings.githubTokenSaved");
            }
            Err(_) => {
                host.notify("warning", "settings.githubTokenFailed");
            }
        }
        self.github_saving = false;
    }

    pub fn load_all_archived(&mut self, host: &mut dyn SettingsDialogHost) {
        if self.archived_loading || self.archived_loaded {
            return;
        }
        self.archived_loading = true;
        if let Ok(items) = host.load_archived_sessions() {
            self.archived_items = items;
            self.archived_loaded = true;
        }
        self.archived_loading = false;
    }

    pub fn archive_workspace_of(host: &dyn SettingsDialogHost, session: &Value) -> (String, String, Option<String>) {
        host.workspace_of_session(session)
    }

    pub fn on_restore(&mut self, host: &mut dyn SettingsDialogHost, id: &str) {
        if host.restore_session(id) {
            self.archived_items
                .retain(|s| s.get("id").and_then(Value::as_str) != Some(id));
        }
    }

    pub fn on_delete_archived(&mut self, host: &mut dyn SettingsDialogHost, id: &str) {
        host.delete_session_with_toast(id);
        if host.is_session_deleted(id) {
            self.archived_items
                .retain(|s| s.get("id").and_then(Value::as_str) != Some(id));
        }
    }

    pub fn open_worktree_session(&self, host: &mut dyn SettingsDialogHost, session_id: &str) {
        host.emit_close();
        host.select_session(session_id);
    }

    pub fn archive_time(iso: &str) -> String {
        if iso.len() >= 16 && iso.as_bytes().get(10) == Some(&b'T') {
            format!("{} {}", &iso[..10], &iso[11..16])
        } else {
            iso.to_string()
        }
    }
}

#[cfg(test)]
mod secondary_settings_ui_tests {
    use super::*;

    fn models() -> Vec<Value> {
        vec![
            json!({ "model": "a", "display_name": "Reasoner", "provider": "provider-a", "capabilities": ["thinking"], "support_efforts": ["low", "medium", "high"], "default_effort": "medium", "adaptive_thinking": false }),
            json!({ "model": "b", "display_name": "Plain", "provider": "provider-b", "capabilities": [], "adaptive_thinking": false }),
            json!({ "model": "c", "display_name": "Other", "provider": "provider-a", "capabilities": ["always_thinking"], "support_efforts": ["low", "high"], "adaptive_thinking": false }),
        ]
    }

    #[core::prelude::v1::test]
    fn secondary_search_uses_real_models_names_aliases_and_providers() {
        let state = SecondarySettingsUi::new(None, &models(), None, Locale::En);
        assert_eq!(state.filtered_groups("ReAsOnEr")[0].options[0].id, "a");
        assert_eq!(state.filtered_groups("provider-b")[0].options[0].id, "b");
        assert!(state.filtered_groups("missing").is_empty());
        assert_eq!(state.option_keys("missing"), vec![FOLLOW_ID.to_string()]);
        assert!(state.config_patch().is_none());
    }

    #[core::prelude::v1::test]
    fn secondary_selection_and_effort_patch_preserve_models_pool_and_descriptions() {
        let config = json!({ "models": { "a": { "description": "deep reasoning", "effort": "high" }, "b": "legacy description" }, "rule": "route by task" });
        let mut state = SecondarySettingsUi::new(Some(&config), &models(), None, Locale::En);
        state.settings.picker_open = true;
        state.activate("c");
        state.set_effort("a", "off");
        let patch = state.config_patch().unwrap();
        assert_eq!(patch["models"]["a"], json!({ "description": "deep reasoning", "effort": "off" }));
        assert_eq!(patch["models"]["b"], "legacy description");
        assert_eq!(patch["models"]["c"], "");
        assert_eq!(patch["rule"], "route by task");
        assert!(patch.get("defaultModel").is_none());
        assert!(state.settings.emitted_patches.is_empty());
    }

    #[core::prelude::v1::test]
    fn secondary_empty_picker_prevents_close_and_escape_restores_committed_selection() {
        let mut state = SecondarySettingsUi::new(None, &models(), None, Locale::En);
        state.settings.picker_open = true;
        state.activate(FOLLOW_ID);
        assert!(state.settings.is_empty_selection());
        assert!(!state.close_picker());
        assert!(state.config_patch().is_none());
        state.discard_empty();
        assert!(state.settings.follow_main);
        assert!(!state.settings.picker_open);
    }

    #[core::prelude::v1::test]
    fn secondary_effort_lists_use_capabilities_keep_old_effort_and_clear_defaults() {
        let config = json!({ "models": { "a": { "effort": "legacy" }, "b": "" } });
        let mut state = SecondarySettingsUi::new(Some(&config), &models(), None, Locale::En);
        let values: Vec<_> = state.settings.effort_options_for("a").into_iter().map(|(value, _)| value).collect();
        assert_eq!(values, vec!["legacy", "off", "low", "medium", "high"]);
        assert!(!state.settings.supports_thinking("b"));
        state.set_effort("b", "high");
        assert!(state.config_patch().is_none());
        state.set_effort("a", "medium");
        assert_eq!(state.config_patch().unwrap()["models"]["a"], "");
        state.set_effort("a", "unsupported");
        assert_eq!(state.settings.effective_effort("a"), "medium");
    }

    #[core::prelude::v1::test]
    fn secondary_removing_unavailable_model_emits_tombstone_and_keeps_other_candidates() {
        let config = json!({ "models": { "retired": "old description", "a": "keep this" } });
        let mut state = SecondarySettingsUi::new(Some(&config), &models(), None, Locale::En);
        assert!(!state.settings.is_known_model("retired"));
        state.activate("retired");
        let patch = state.config_patch().unwrap();
        assert_eq!(patch["models"].get("retired"), Some(&Value::Null));
        assert_eq!(patch["models"]["a"], "keep this");
    }

    #[core::prelude::v1::test]
    fn secondary_provider_selection_includes_future_models_and_keyboard_wraps() {
        let mut state = SecondarySettingsUi::new(None, &models(), None, Locale::En);
        state.settings.picker_open = true;
        state.activate(&format!("{PROVIDER_PREFIX}provider-a"));
        assert_eq!(state.settings.items.len(), 2);
        let saved = state.settings.committed_config().unwrap();
        let mut next_models = models();
        next_models.push(json!({ "model": "future", "provider": "provider-a" }));
        state.sync(Some(&saved), &next_models, None, Locale::En);
        assert!(state.settings.items.iter().any(|item| item.alias == "future" && item.provider_locked));
        state.active_key = FOLLOW_ID.to_string();
        state.move_active("", -1);
        assert_eq!(state.active_key, "b");
        state.move_active("", 1);
        assert_eq!(state.active_key, FOLLOW_ID);
    }
}
