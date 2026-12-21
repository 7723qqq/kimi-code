//! Desktop methods ported from renderer/components/settings/SettingsDialog.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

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
        let personal = w.kind == "personal";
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
                    .child(if switching {
                        "…".to_string()
                    } else if w.current {
                        "✓".to_string()
                    } else {
                        String::new()
                    }),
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
                        .border_b(px(0.5))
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
        out.push(div().h(px(0.5)).mx(px(8.)).my(px(4.)).bg(th.line).into_any_element());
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
                if (self.is_running || self.last_remote_enabled) && !self.quit_dont_ask {
                    self.quit_confirm_pending = true;
                    cx.notify();
                } else {
                    self.capture_panel_snapshot();
                    mark_clean_exit();
                    cx.quit();
                }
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
                if update_supported() {
                    self.status = t(self.locale(), "settings.updateChecking").to_string();
                    let _ = self.cmd_tx.send(UiCmd::UpdateCheckManual);
                } else {
                    self.status =
                        t(self.locale(), "settings.updateCheckUnsupported").to_string();
                }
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
        self.settings_loading = true;
        self.settings_error = None;
        if file == "desktop-prefs.json" {
            refresh_font_cache_from(&value);
        }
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
        div()
            .rounded(px(6.))
            .border(px(0.5))
            .border_color(th.line_strong)
            .px(px(8.))
            .py(px(4.))
            .child(
                Textarea::new(input)
                    .appearance(false)
                    .bordered(false)
                    .w_full(),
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
            self.settings_loading = true;
            let _ = self.cmd_tx.send(UiCmd::SettingsFetch(section.clone()));
        }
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
        let mut tabs = div().flex().flex_wrap().gap_1().px(px(10.)).py(px(8.));
        for (tix, key) in sections.iter().enumerate() {
            let key = *key;
            let label = t(self.locale(), &format!("tab.{key}")).to_string();
            let active = key == section;
            let key_owned = key.to_string();
            tabs = tabs.child(
                div()
                    .id(("settings-tab", tix))
                    .px(px(9.))
                    .py(px(4.))
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .border(px(0.5))
                    .border_color(th.line)
                    .when(active, |d| d.bg(th.accent_soft).text_color(th.text))
                    .when(!active, |d| d.text_color(th.muted))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.settings_section = key_owned.clone();
                            this.settings_error = None;
                            cx.notify();
                        }),
                    ),
            );
        }
        let mut content = div()
            .id("settings-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.settings_scroll)
            .flex()
            .flex_col()
            .gap_3()
            .px(px(12.))
            .py(px(10.));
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
                div()
                    .text_size(px(12.))
                    .text_color(th.danger)
                    .child(err.clone()),
            );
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
                        .rounded(px(8.))
                        .border(px(0.5))
                        .border_color(th.accent)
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
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(tabs)
            .child(
                div()
                    .border_t(px(0.5))
                    .border_color(th.line),
            )
            .child(content)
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
            .child(label_owned)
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
        for entry in Self::settings_array(data, &["items", "workspaces"]) {
            let id = Self::settings_pick(&entry, &["id", "workspace_id"]);
            let name = Self::settings_pick(&entry, &["name", "root", "id"]);
            let root = Self::settings_pick(&entry, &["root"]);
            let kind = Self::settings_pick(&entry, &["kind"]);
            let session_count = entry
                .get("session_count")
                .and_then(Value::as_i64)
                .unwrap_or(0);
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
                        .child(div().text_size(px(12.)).text_color(th.text).child(name.clone()))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .child(tr_fmt_named(self.locale(), "{root} · {kind} · {session_count} 个会话", &[("root", (root).to_string()), ("kind", (kind).to_string()), ("session_count", (session_count).to_string())])),
                        ),
                );
            if !root.is_empty() {
                let tkey = normalize_ws_key(&root);
                if !self.trust_by_root.contains_key(&tkey)
                    && !self.trust_error_by_root.contains_key(&tkey)
                    && !self.trust_loading_roots.contains(&tkey)
                {
                    self.fetch_workspace_trust(root.clone(), cx);
                }
                let (chip_key, chip_color): (&'static str, Hsla) =
                    if self.trust_loading_roots.contains(&tkey) {
                        ("workspace.trust.checking", th.muted)
                    } else if self.trust_error_by_root.contains_key(&tkey) {
                        ("workspace.trust.checkFailed", th.danger)
                    } else {
                        match self.trust_by_root.get(&tkey) {
                            Some(true) => ("workspace.trust.trusted", th.accent),
                            Some(false) => ("workspace.trust.untrusted", th.muted),
                            None => ("workspace.trust.unknown", th.muted),
                        }
                    };
                row = row.child(
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .text_size(px(11.))
                        .text_color(chip_color)
                        .child(t(self.locale(), chip_key)),
                );
            }
            if !id.is_empty() {
                let trust_id = id.clone();
                let trust_root = root.clone();
                let btn = self.settings_btn("workspace-trust", "信任", th, cx, move |this, cx| {
                    this.set_workspace_trust_by_root(
                        trust_root.clone(),
                        Some(trust_id.clone()),
                        true,
                        cx,
                    );
                });
                row = row.child(btn);
                let untrust_id = id.clone();
                let untrust_root = root.clone();
                let btn = self.settings_btn("workspace-untrust", "取消信任", th, cx, move |this, cx| {
                    this.set_workspace_trust_by_root(
                        untrust_root.clone(),
                        Some(untrust_id.clone()),
                        false,
                        cx,
                    );
                });
                row = row.child(btn);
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
                row = row.child(btn);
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
                row = row.child(btn);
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
                row = row.child(btn);
            }
            col = col.child(row);
            if !id.is_empty() && self.worktrees_ws.as_deref() == Some(id.as_str()) {
                if let Some((repo_root, current_root, repo_branch)) =
                    self.wt_listing_meta.clone()
                {
                    let mut meta = div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .px(px(22.))
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(format!(
                            "{}: {}",
                            t(self.locale(), "wt.repo_root"),
                            if repo_root.is_empty() { "—" } else { &repo_root }
                        ));
                    if !current_root.is_empty() {
                        meta = meta.child(format!(
                            "{}: {}",
                            t(self.locale(), "wt.current_checkout"),
                            current_root
                        ));
                    }
                    if !repo_branch.is_empty() {
                        meta = meta.child(format!(
                            "{}: {}",
                            t(self.locale(), "wt.branch"),
                            repo_branch
                        ));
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
                    meta = meta.child(btn_refresh);
                    col = col.child(meta);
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
                    .rounded(px(8.))
                    .border(px(0.5))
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
            let cur_path = browse
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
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
                            .text_color(th.muted)
                            .child(tr_fmt_named(self.locale(), "浏览: {cur_path}", &[("cur_path", (cur_path).to_string())])),
                    )
                    .child({
                        let pick_path = cur_path.clone();
                        self.settings_btn("workspace-browse-pick", "选择此目录", th, cx, move |this, cx| {
                            this.workspace_root_pending = Some(pick_path.clone());
                            cx.notify();
                        })
                    }),
            );
            for entry in entries.iter().take(30) {
                let epath = entry.get("path").and_then(Value::as_str).unwrap_or("").to_string();
                let ename = entry.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                if epath.is_empty() {
                    continue;
                }
                let nav_path = epath.clone();
                let btn = self.settings_btn("workspace-browse-nav", &ename, th, cx, move |this, cx| {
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
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.remote")));
        let status_data = data.get("status").cloned().unwrap_or(Value::Null);
        let enabled = status_data
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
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
        let btn_toggle = self.settings_btn(
            "remote-toggle",
            if enabled { "禁用" } else { "启用" },
            th,
            cx,
            move |this, cx| {
                let _ = this.cmd_tx.send(UiCmd::RemoteSetEnabled(!enabled));
            },
        );
        col = col.child(btn_toggle);
        {
            let restore_cur = self.remote_restore_pref;
            let btn_restore = self.settings_btn(
                "remote-restore-pref",
                &tr_fmt(self.locale(), "恢复上次状态: {}", &[(if restore_cur { "开" } else { "关" }).to_string()]),
                th,
                cx,
                move |this, cx| {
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
                    .rounded(px(8.))
                    .border(px(0.5))
                    .border_color(th.danger)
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
                let alias = this.remote_alias_in.read(cx).value().trim().to_string();
                if alias.is_empty() || alias.chars().count() > 50 {
                    this.settings_error = Some("别名不能为空且不超过 50 字".into());
                    cx.notify();
                    return;
                }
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
        if let Some(devices) = data.get("devices") {
            col = col.child(div().text_size(px(12.)).text_color(th.muted).child("设备"));
            for entry in Self::settings_array(devices, &["devices", "items"]) {
                let id = Self::settings_pick(&entry, &["device_id", "id"]);
                let name = Self::settings_pick(&entry, &["alias", "name", "id"]);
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
                            .child(name.clone()),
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
                    let is_online = entry
                        .get("online")
                        .and_then(Value::as_bool)
                        .unwrap_or(dstatus == "online" || dstatus == "connected");
                    if is_online || dstatus.is_empty() {
                    let deact_id = id.clone();
                    let btn =
                        self.settings_btn("remote-deactivate", "停用", th, cx, move |this, cx| {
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
                    if !is_online || dstatus.is_empty() {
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
        for entry in Self::settings_array(data, &["tools", "items", "catalog"]) {
            let name = Self::settings_pick(&entry, &["name", "id", "tool_name"]);
            let desc = Self::settings_pick(&entry, &["description", "summary"]);
            col = col.child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .w(px(150.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(desc),
                    ),
            );
        }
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

    pub fn settings_session_admin(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(
            div()
                .text_size(px(13.))
                .text_color(th.text)
                .child(self.tr("tab.sessionAdmin")),
        );
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(self.tr("admin.subtitle")),
        );
        if let Some(receipt) = self.session_admin_receipt.clone() {
            col = col.child(div().text_size(px(12.)).text_color(th.accent).child(receipt));
        }
        let all_sessions: Vec<Value> = data
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let status_filter = self.session_admin_status.clone();
        let sessions: Vec<Value> = all_sessions
            .iter()
            .filter(|s| {
                let archived = s.get("archived").and_then(Value::as_bool).unwrap_or(false);
                match status_filter.as_str() {
                    "open" => !archived,
                    "done" => archived,
                    _ => true,
                }
            })
            .cloned()
            .collect();
        let archived_of = |id: &str| -> Option<bool> {
            all_sessions
                .iter()
                .find(|s| s.get("id").and_then(Value::as_str) == Some(id))
                .map(|s| s.get("archived").and_then(Value::as_bool).unwrap_or(false))
        };
        let selected_open: Vec<String> = self
            .session_admin_selected
            .iter()
            .filter(|id| archived_of(id) == Some(false))
            .cloned()
            .collect();
        let selected_done: Vec<String> = self
            .session_admin_selected
            .iter()
            .filter(|id| archived_of(id) == Some(true))
            .cloned()
            .collect();
        let status_label = match status_filter.as_str() {
            "open" => self.tr("admin.statusOpen"),
            "done" => self.tr("admin.statusDone"),
            _ => self.tr("admin.statusAll"),
        };
        let visible_ids: Vec<String> = sessions
            .iter()
            .filter_map(|s| s.get("id").and_then(Value::as_str).map(|x| x.to_string()))
            .collect();
        let all_shown_selected = !visible_ids.is_empty()
            && visible_ids
                .iter()
                .all(|id| self.session_admin_selected.contains(id));
        let filter_row = div()
            .flex()
            .items_center()
            .gap_1()
            .flex_wrap()
            .child({
                let cur = status_filter.clone();
                self.settings_btn(
                    "session-admin-status",
                    status_label,
                    th,
                    cx,
                    move |this, cx| {
                        this.session_admin_status = match cur.as_str() {
                            "all" => "open".to_string(),
                            "open" => "done".to_string(),
                            _ => "all".to_string(),
                        };
                        cx.notify();
                    },
                )
            })
            .child({
                let ids = visible_ids.clone();
                let all_selected = all_shown_selected;
                self.settings_btn(
                    "session-admin-select-all",
                    self.tr("admin.selectPageAll"),
                    th,
                    cx,
                    move |this, cx| {
                        if all_selected {
                            this.session_admin_selected.retain(|id| !ids.contains(id));
                        } else {
                            for id in &ids {
                                if !this.session_admin_selected.contains(id) {
                                    this.session_admin_selected.push(id.clone());
                                }
                            }
                        }
                        this.session_admin_confirm = None;
                        cx.notify();
                    },
                )
            })
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(format!("{} · {}", sessions.len(), all_sessions.len())),
            );
        col = col.child(filter_row);
        if !self.session_admin_selected.is_empty() {
            let count_text = self
                .tr("admin.batchSelected")
                .replace("{n}", &self.session_admin_selected.len().to_string());
            let bar = div()
                .flex()
                .items_center()
                .gap_1()
                .flex_wrap()
                .child(div().text_size(px(12.)).text_color(th.text).child(count_text))
                .child(self.settings_btn(
                    "session-admin-clear",
                    self.tr("admin.clearSelection"),
                    th,
                    cx,
                    move |this, cx| {
                        this.session_admin_selected.clear();
                        this.session_admin_confirm = None;
                        this.session_admin_receipt = None;
                        cx.notify();
                    },
                ))
                .child({
                    let has_open = !selected_open.is_empty();
                    self.settings_btn(
                        "session-admin-archive",
                        self.tr("admin.markDone"),
                        th,
                        cx,
                        move |this, cx| {
                            if !has_open {
                                return;
                            }
                            this.session_admin_confirm = Some("archive".to_string());
                            this.session_admin_receipt = None;
                            cx.notify();
                        },
                    )
                })
                .child({
                    let has_done = !selected_done.is_empty();
                    self.settings_btn(
                        "session-admin-restore",
                        self.tr("admin.reopen"),
                        th,
                        cx,
                        move |this, cx| {
                            if !has_done {
                                return;
                            }
                            this.session_admin_confirm = Some("restore".to_string());
                            this.session_admin_receipt = None;
                            cx.notify();
                        },
                    )
                });
            col = col.child(bar);
        }
        if let Some(dir) = self.session_admin_confirm.clone() {
            let (ids, key, receipt_key) = if dir == "archive" {
                (
                    selected_open.clone(),
                    "admin.confirmArchive",
                    "admin.receiptArchive",
                )
            } else {
                (
                    selected_done.clone(),
                    "admin.confirmRestore",
                    "admin.receiptRestore",
                )
            };
            let confirm_text = self
                .tr(key)
                .replace("{n}", &ids.len().to_string());
            let confirm_ids = ids.clone();
            let confirm_dir = dir.clone();
            let confirm_receipt_key = receipt_key.to_string();
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_wrap()
                    .child(div().text_size(px(12.)).text_color(th.danger).child(confirm_text))
                    .child(self.settings_btn(
                        "session-admin-confirm-run",
                        self.tr("admin.confirm"),
                        th,
                        cx,
                        move |this, cx| {
                            let run_ids = confirm_ids.clone();
                            let n = run_ids.len();
                            this.session_admin_confirm = None;
                            if n == 0 {
                                cx.notify();
                                return;
                            }
                            this.session_admin_receipt = Some(
                                this.tr(&confirm_receipt_key)
                                    .replace("{n}", &n.to_string()),
                            );
                            this.session_admin_selected.clear();
                            let _ = this.cmd_tx.send(if confirm_dir == "archive" {
                                UiCmd::ArchiveSessions(run_ids)
                            } else {
                                UiCmd::RestoreSessions(run_ids)
                            });
                            cx.notify();
                        },
                    ))
                    .child(self.settings_btn(
                        "session-admin-confirm-cancel",
                        self.tr("admin.cancel"),
                        th,
                        cx,
                        move |this, cx| {
                            this.session_admin_confirm = None;
                            cx.notify();
                        },
                    )),
            );
        }
        if sessions.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(self.tr("admin.empty")),
            );
        }
        for s in &sessions {
            let sid = s.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            if sid.is_empty() {
                continue;
            }
            let archived = s.get("archived").and_then(Value::as_bool).unwrap_or(false);
            let title_raw = s.get("title").and_then(Value::as_str).unwrap_or("").to_string();
            let title = if title_raw.is_empty() { sid.clone() } else { title_raw };
            let when_raw = s
                .get("archived_at")
                .and_then(Value::as_str)
                .filter(|_| archived)
                .or_else(|| s.get("updated_at").and_then(Value::as_str))
                .unwrap_or("");
            let when = match (when_raw.get(..10), when_raw.get(11..16)) {
                (Some(d), Some(t)) => format!("{d} {t}"),
                _ => when_raw.to_string(),
            };
            let checked = self.session_admin_selected.contains(&sid);
            let toggle_id = sid.clone();
            let mut row = div()
                .flex()
                .items_center()
                .gap_1()
                .child(self.settings_btn(
                    "session-admin-toggle",
                    if checked { "[x]" } else { "[ ]" },
                    th,
                    cx,
                    move |this, cx| {
                        if let Some(pos) =
                            this.session_admin_selected.iter().position(|id| id == &toggle_id)
                        {
                            this.session_admin_selected.remove(pos);
                        } else {
                            this.session_admin_selected.push(toggle_id.clone());
                        }
                        this.session_admin_confirm = None;
                        cx.notify();
                    },
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(format!("{title} · {when}")),
                )
                .child(
                    div().text_size(px(12.)).text_color(th.muted).child(
                        if archived {
                            self.tr("admin.statusDone")
                        } else {
                            self.tr("admin.statusOpen")
                        },
                    ),
                );
            let row_id = sid.clone();
            let row_dir = if archived { "restore" } else { "archive" };
            row = row.child(self.settings_btn(
                "session-admin-row-action",
                if archived {
                    self.tr("admin.reopen")
                } else {
                    self.tr("admin.markDone")
                },
                th,
                cx,
                move |this, cx| {
                    this.session_admin_selected = vec![row_id.clone()];
                    this.session_admin_confirm = Some(row_dir.to_string());
                    this.session_admin_receipt = None;
                    cx.notify();
                },
            ));
            col = col.child(row);
        }
        content.child(col)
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
        let ws_label = |key: &str| -> String {
            for w in &workspaces {
                let wid = w.get("id").and_then(Value::as_str).unwrap_or("");
                if wid == key {
                    let name = w.get("name").and_then(Value::as_str).unwrap_or("");
                    if !name.is_empty() {
                        return name.to_string();
                    }
                    let root = w.get("root").and_then(Value::as_str).unwrap_or("");
                    return root.rsplit(['/', '\\']).next().unwrap_or(root).to_string();
                }
            }
            key.rsplit(['/', '\\']).next().unwrap_or(key).to_string()
        };
        // workspace filter cycle button
        let mut ws_keys: Vec<String> = vec!["all".to_string()];
        if let Some(items) = data.get("items").and_then(Value::as_array) {
            for srec in items {
                let wid = srec
                    .get("workspace_id")
                    .and_then(Value::as_str)
                    .filter(|x| !x.is_empty())
                    .map(|x| x.to_string());
                let key = match wid {
                    Some(k) => k,
                    None => srec.get("cwd").and_then(Value::as_str).unwrap_or("").to_string(),
                };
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
                let key = s
                    .get("workspace_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let key = if key.is_empty() {
                    s.get("cwd").and_then(Value::as_str).unwrap_or("").to_string()
                } else {
                    key
                };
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
            let wid = s
                .get("workspace_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let key = if wid.is_empty() {
                s.get("cwd").and_then(Value::as_str).unwrap_or("").to_string()
            } else {
                wid
            };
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
                    .when(gkey.contains('/') || gkey.contains('\\'), |d| {
                        d.child(
                            div()
                                .text_size(px(11.))
                                .text_color(th.faint)
                                .child(gkey.clone()),
                        )
                    }),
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
                let confirm_delete = self.archive_delete_confirm.as_deref() == Some(sid.as_str());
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
                        this.settings_act(
                            "archived",
                            "POST",
                            format!("/api/v1/sessions/{}:restore", url_escape_segment(&restore_id)),
                            Some(json!({})),
                            cx,
                        );
                    });
                    row = row.child(btn);
                    let del_id = sid.clone();
                    let archive_has_wt = s
                        .get("worktree")
                        .and_then(|w| w.get("path"))
                        .and_then(Value::as_str)
                        .is_some();
                    let label = if confirm_delete { "确认删除?" } else { "删除" };
                    let btn = self.settings_btn("archive-delete", label, th, cx, move |this, cx| {
                        if this.archive_delete_confirm.as_deref() == Some(del_id.as_str()) {
                            this.archive_delete_confirm = None;
                            let del_body = if archive_has_wt {
                                json!({ "remove_worktree": true, "delete_branch": false })
                            } else {
                                json!({})
                            };
                            this.settings_act(
                                "archived",
                                "POST",
                                format!("/api/v1/sessions/{}:delete", url_escape_segment(&del_id)),
                                Some(del_body),
                                cx,
                            );
                        } else {
                            this.archive_delete_confirm = Some(del_id.clone());
                            cx.notify();
                        }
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
                                    this.runtime_env_open = true;
                                    this.version_clicks = 0;
                                    this.runtime_env_invalid = None;
                                    let ov = read_runtime_environment_overrides();
                                    let seed = |entity: &Entity<TextareaState>, key: &str, w: &mut Window, cx: &mut Context<Self>| {
                                        let v = ov.get(key).and_then(Value::as_str).unwrap_or("").to_string();
                                        entity.update(cx, |st, cx| st.set_value(&v, w, cx));
                                    };
                                    seed(&this.runtime_home_in, "KIMI_CODE_HOME", _w, cx);
                                    seed(&this.runtime_oauth_in, "KIMI_CODE_OAUTH_HOST", _w, cx);
                                    seed(&this.runtime_base_in, "KIMI_CODE_BASE_URL", _w, cx);
                                    seed(&this.runtime_relay_in, "KIMI_CODE_REMOTE_CONTROL_RELAY_URL", _w, cx);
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
                    let v = server_version.clone();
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
                                cx.write_to_clipboard(ClipboardItem::new_string(v.clone()));
                                this.status = "已复制".into();
                                cx.notify();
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
                        let v = endpoint.clone();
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
                                    cx.write_to_clipboard(ClipboardItem::new_string(v.clone()));
                                    this.status = "已复制".into();
                                    cx.notify();
                                }),
                            )
                    }),
            );
        }
                if self.runtime_env_open {
            let invalid = self.runtime_env_invalid.clone();
            let field_row = |label: &str, key: &str, entity: &Entity<TextareaState>, col: gpui_kit::Div| {
                let mut wrap = div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .text_size(px(12.))
                    .child(div().w(px(170.)).flex_none().text_color(th.muted).child(label.to_string()))
                    .child(div().flex_1().min_w_0().child(self.settings_input_el(entity, th)));
                if invalid.as_deref() == Some(key) {
                    let hint = if key == "KIMI_CODE_HOME" {
                        "必须是绝对路径"
                    } else {
                        "必须是 http/https 地址"
                    };
                    wrap = wrap.child(div().text_size(px(11.)).text_color(th.danger).child(hint));
                }
                col.child(wrap)
            };
            col = field_row("KIMI_CODE_HOME", "KIMI_CODE_HOME", &self.runtime_home_in.clone(), col);
            col = field_row("KIMI_CODE_OAUTH_HOST *", "KIMI_CODE_OAUTH_HOST", &self.runtime_oauth_in.clone(), col);
            col = field_row("KIMI_CODE_BASE_URL *", "KIMI_CODE_BASE_URL", &self.runtime_base_in.clone(), col);
            col = field_row("KIMI_CODE_REMOTE_CONTROL_RELAY_URL *", "KIMI_CODE_REMOTE_CONTROL_RELAY_URL", &self.runtime_relay_in.clone(), col);
            let btn_save_env = self.settings_btn("advanced-env-save", "保存并重启", th, cx, |this, cx| {
                let mut obj = serde_json::Map::new();
                let read = |entity: &Entity<TextareaState>, cx: &mut Context<Self>| -> String {
                    entity.read(cx).value().trim().to_string()
                };
                for (key, entity) in [
                    ("KIMI_CODE_HOME", &this.runtime_home_in),
                    ("KIMI_CODE_OAUTH_HOST", &this.runtime_oauth_in),
                    ("KIMI_CODE_BASE_URL", &this.runtime_base_in),
                    ("KIMI_CODE_REMOTE_CONTROL_RELAY_URL", &this.runtime_relay_in),
                ] {
                    let v = read(entity, cx);
                    if !v.is_empty() {
                        obj.insert(key.to_string(), Value::String(v));
                    }
                }
                match normalize_runtime_overrides(&Value::Object(obj), true) {
                    Ok(normalized) => match write_runtime_environment_overrides(&normalized) {
                        Ok(()) => relaunch_self(),
                        Err(e) => {
                            this.settings_error = Some(format!("保存运行时覆盖失败: {e}"));
                            cx.notify();
                        }
                    },
                    Err(field) => {
                        this.runtime_env_invalid = if field.is_empty() {
                            None
                        } else {
                            Some(field)
                        };
                        cx.notify();
                    }
                }
            });
            let btn_reset_env = self.settings_btn("advanced-env-reset", "重置", th, cx, |this, cx| {
                match write_runtime_environment_overrides(&json!({})) {
                    Ok(()) => relaunch_self(),
                    Err(e) => {
                        this.settings_error = Some(format!("重置运行时覆盖失败: {e}"));
                        cx.notify();
                    }
                }
            });
            let btn_close_env = self.settings_btn("advanced-env-close", "关闭", th, cx, |this, cx| {
                this.runtime_env_open = false;
                this.runtime_env_invalid = None;
                cx.notify();
            });
            col = col.child(
                div()
                    .flex()
                    .gap_1()
                    .child(btn_reset_env)
                    .child(btn_save_env)
                    .child(btn_close_env),
            );
        }
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child("检查更新"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.faint)
                        .child("随安装包更新"),
                ),
        );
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
            this.settings_act(
                "advanced",
                "POST",
                "/api/v1/config".into(),
                Some(json!({ "github": { "token": token } })),
                cx,
            );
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
        let diag_endpoint = endpoint.clone();
        let diag_version = server_version.clone();
        let btn_log = self.settings_btn("advanced-export-log", "导出日志", th, cx, move |this, cx| {
            match export_diagnostics_zip(
                &diag_version,
                &diag_endpoint,
                &this.ui_locale.clone(),
                &this.theme_scheme.clone(),
                &this.prevent_sleep_mode.clone(),
                this.sessions.len(),
                this.selected.as_deref(),
                this.shortcut_overrides.len(),
            ) {
                Ok(path) => {
                    this.status = tr_fmt(this.locale(), "诊断日志已导出: {}", &[(path.to_string_lossy()).to_string()]);
                }
                Err(e) => {
                    this.status = format!("导出日志失败: {e}");
                }
            }
            cx.notify();
        });
        col = col.child(btn_log);
        let btn_terms = self.settings_btn("advanced-terms", "用户协议", th, cx, |_this, cx| {
            open_url("https://www.kimi.com/user/agreement/modelUse?version=v2");
            cx.notify();
        });
        let btn_privacy = self.settings_btn("advanced-privacy", "隐私政策", th, cx, |_this, cx| {
            open_url("https://www.kimi.com/user/agreement/userPrivacy?version=v2");
            cx.notify();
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
        let profile_for_beta = profile.clone();
        let btn_beta = self.settings_btn("lab-beta-master", &master_label, th, cx, move |this, cx| {
            if beta_locked {
                return;
            }
            if beta_enabled {
                let mut b = json!({});
                if let Some(obj) = b.as_object_mut() {
                    obj.insert(profile_for_beta.clone(), json!({ "beta": false }));
                }
                this.settings_act("lab", "POST", "/api/v1/config".into(), Some(json!({ "experimental": b })), cx);
            } else if this.lab_beta_confirm {
                this.lab_beta_confirm = false;
                this.settings_act(
                    "lab",
                    "POST",
                    "/api/v1/config".into(),
                    Some(json!({ "experimental": { &profile_for_beta: { "beta": true } } })),
                    cx,
                );
            } else {
                this.lab_beta_confirm = true;
                cx.notify();
            }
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
            let locked = matches!(source.as_str(), "env" | "master-env" | "beta-config")
                || (stage == "beta" && beta_locked);
            let is_restart = f.get("effectTiming").and_then(Value::as_str) == Some("restart");
            let on = if is_restart {
                f.get("active")
                    .and_then(Value::as_bool)
                    .or_else(|| f.get("enabled").and_then(Value::as_bool))
                    .unwrap_or_else(|| feature_enabled(&fid))
            } else {
                f.get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or_else(|| feature_enabled(&fid))
            };
            let effective_on = if stage == "beta" && beta_enabled {
                bucket.get(&fid).and_then(Value::as_bool).unwrap_or(true)
            } else {
                on
            };
            let bucket_now = bucket.clone();
            let features_now = features.clone();
            let profile_now = profile.clone();
            let btn = self.settings_btn(
                "lab-feature",
                &format!("{}: {}", title, if effective_on { "开" } else { "关" }),
                th,
                cx,
                move |this, cx| {
                    if locked {
                        return;
                    }
                    let turning_off_beta = stage == "beta" && beta_enabled && effective_on;
                    let write_bucket: Value = if turning_off_beta {
                        let mut obj = serde_json::Map::new();
                        obj.insert("beta".to_string(), Value::Bool(false));
                        obj.insert(fid.clone(), Value::Bool(false));
                        for other in &features_now {
                            let oid = other.get("id").and_then(Value::as_str).unwrap_or("");
                            let ostage = other.get("stage").and_then(Value::as_str).unwrap_or("");
                            if ostage == "beta" && oid != fid {
                                let other_enabled = other
                                    .get("enabled")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false);
                                let other_source = other.get("source").and_then(Value::as_str).unwrap_or("");
                                let other_on = other_enabled && other_source != "env";
                                if other_on {
                                    obj.insert(oid.to_string(), Value::Bool(true));
                                }
                            }
                        }
                        Value::Object(obj)
                    } else {
                        json!({ &fid: !effective_on })
                    };
                    let mut root_obj = serde_json::Map::new();
                    let mut prof_obj = serde_json::Map::new();
                    prof_obj.insert(profile_now.clone(), write_bucket);
                    root_obj.insert("experimental".to_string(), Value::Object(prof_obj));
                    this.settings_act(
                        "lab",
                        "POST",
                        "/api/v1/config".into(),
                        Some(Value::Object(root_obj)),
                        cx,
                    );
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
            let _ = on;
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
        content.child(col)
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
                    .child(if on { "开" } else { "关" })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if disabled {
                                return;
                            }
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
                            this.theme_scheme = scheme_owned.clone();
                            this.save_ui_state();
                            cx.notify();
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
            col = col.child(self.dock_icon_picker_el(th, cx));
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
                    "code" => [
                        "float Q_rsqrt(float number) {",
                        "  const float x2 = number * 0.5f;",
                        "  // evil floating point bit level hacking",
                        "  auto i = std::bit_cast<std::uint32_t>(number);",
                        "  i = 0x5f3759df - (i >> 1);        // what the heck?",
                        "  float y = std::bit_cast<float>(i);",
                        "  y = y * (1.5f - (x2 * y * y));    // 1st iteration",
                        "//y = y * (1.5f - (x2 * y * y));    // 2nd iteration, unnecessary",
                        "  return y;",
                        "}",
                    ]
                    .iter()
                    .map(|s| s.to_string())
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
                    .rounded(px(8.))
                    .border(px(0.5))
                    .border_color(th.line)
                    .bg(th.sunken);
                for line_text in sample_lines {
                    preview_box = preview_box.child(
                        div()
                            .font_family(preview_fam.clone())
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(line_text),
                    );
                }
                col = col.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.faint)
                        .child(self.tr_text("预览")),
                );
                col = col.child(preview_box);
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
                this.notify_enabled = !notify_on;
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
            this.window_mode_pref = next.to_string();
            this.settings_local("general", "desktop-prefs.json", merged, cx);
        });
        col = col.child(btn_wm);
        {
            let sleep_cur = self.prevent_sleep_mode.clone();
            let local_for_sleep = local.clone();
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
                    this.prevent_sleep_mode = next.to_string();
                    apply_prevent_sleep(next);
                    let mut merged = local_for_sleep.clone();
                    if let Some(obj) = merged.as_object_mut() {
                        obj.insert(
                            "preventSleep".to_string(),
                            Value::String(next.to_string()),
                        );
                    }
                    this.settings_local("general", "desktop-prefs.json", merged, cx);
                },
            );
            col = col.child(btn_sleep);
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
                let stamp_id = this.perm_note_daemon_default_write_initiated(next);
                this.perm_settings_write_pending = Some(stamp_id);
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
        // Secondary model
        col = col.child(div().text_size(px(12.)).text_color(th.muted).child(self.tr_text("辅助模型")));
        col = col.child(self.settings_input_el(&self.secondary_model_in, th));
        col = col.child(self.settings_input_el(&self.secondary_effort_in, th));
        let current_secondary = config.get("secondary_model").cloned().unwrap_or(Value::Null);
        let secondary_pool_nonempty = current_secondary
            .get("models")
            .and_then(Value::as_object)
            .map(|o| !o.is_empty())
            .unwrap_or(false);
        let btn_sec = self.settings_btn("agent-secondary-apply", "应用辅助模型", th, cx, move |this, cx| {
            let model = this.secondary_model_in.read(cx).value().trim().to_string();
            if model.is_empty() {
                this.settings_error = Some(this.tr_text("辅助模型不能为空"));
                cx.notify();
                return;
            }
            let effort = this.secondary_effort_in.read(cx).value().trim().to_string();
            let current_model = current_secondary
                .get("defaultModel")
                .or_else(|| current_secondary.get("model"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let current_effort = current_secondary
                .get("defaultEffort")
                .and_then(Value::as_str)
                .unwrap_or("");
            if model == current_model && effort == current_effort {
                return;
            }
            let mut patch = json!({ "defaultModel": model });
            if let Some(existing_models) = current_secondary.get("models") {
                if let Some(obj) = existing_models.as_object() {
                    if !obj.contains_key(&model) {
                        let mut merged = obj.clone();
                        merged.insert(model.clone(), Value::String(String::new()));
                        patch["models"] = Value::Object(merged);
                    }
                }
            }
            if !effort.is_empty() {
                patch["defaultEffort"] = Value::String(effort);
            }
            this.settings_act(
                "agent",
                "POST",
                "/api/v1/config".into(),
                Some(json!({ "secondary_model": patch })),
                cx,
            );
        });
        col = col.child(btn_sec);
        let btn_sec_clear = self.settings_btn(
            "agent-secondary-clear",
            if self.secondary_clear_pending {
                "确认清除辅助模型?"
            } else {
                "清除辅助模型"
            },
            th,
            cx,
            move |this, cx| {
                if secondary_pool_nonempty && !this.secondary_clear_pending {
                    this.secondary_clear_pending = true;
                    cx.notify();
                    return;
                }
                this.secondary_clear_pending = false;
                this.settings_act(
                    "agent",
                    "POST",
                    "/api/v1/config".into(),
                    Some(json!({ "secondary_model": Value::Null })),
                    cx,
                );
            },
        );
        col = col.child(btn_sec_clear);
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
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(tr_fmt(self.locale(), "全局 AGENTS.md: {}", &[(agents_path.to_string_lossy()).to_string()])),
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
}
