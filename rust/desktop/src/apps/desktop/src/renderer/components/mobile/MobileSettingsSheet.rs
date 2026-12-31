//! Desktop methods ported from renderer/components/mobile/MobileSettingsSheet.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn mobile_managed_workspace_group(
        &mut self,
        th: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.auth_signed_in != Some(true) || !self.managed_has_business() {
            return None;
        }
        let loc = self.locale();
        let mut card_el = div().flex().flex_col();
        let all = self.managed_workspaces.clone();
        let show_search = all.len() > 3;
        let query = self
            .ws_mobile_search
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        if show_search {
            card_el = card_el.child(
                div()
                    .id("ms-managed-search-row")
                    .px(px(16.))
                    .py(px(10.))
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(
                        Textarea::new(&self.ws_mobile_search)
                            .appearance(false)
                            .bordered(false)
                            .w_full(),
                    ),
            );
        }
        let filtered: Vec<ManagedWorkspaceRow> = all
            .iter()
            .filter(|w| !show_search || query.is_empty() || w.name.to_lowercase().contains(&query))
            .cloned()
            .collect();
        if !filtered.is_empty() {
            for (ix, w) in filtered.iter().enumerate() {
                card_el = card_el.child(self.managed_ws_row_el(th, w, 200 + ix, 16., cx));
            }
        } else if self.managed_workspaces_loading {
            card_el = card_el.child(
                div()
                    .px(px(16.))
                    .py(px(12.))
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(t(loc, "account.loading_workspaces")),
            );
        } else if show_search && !query.is_empty() {
            card_el = card_el.child(
                div()
                    .px(px(16.))
                    .py(px(12.))
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(t(loc, "account.no_matching_workspaces")),
            );
        }
        if self.managed_workspaces_error.is_some() && !self.managed_workspaces_loading {
            let err = self.managed_workspaces_error.clone().unwrap_or_default();
            card_el = card_el.child(
                div()
                    .px(px(16.))
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_t(px(1.))
                    .border_color(th.line)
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
                            .id("ms-managed-retry")
                            .flex_none()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(7.))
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
                    ),
            );
        }
        let title = div()
            .px(px(16.))
            .pt(px(16.))
            .pb(px(8.))
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(th.text)
            .child(t(loc, "account.workspace_section"));
        let card_box = div()
            .mx(px(16.))
            .rounded(px(12.))
            .bg(th.bg)
            .border(px(1.))
            .border_color(th.line)
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(card_el);
        Some(
            div()
                .flex()
                .flex_col()
                .child(title)
                .child(card_box)
                .into_any_element(),
        )
    }

    pub fn mobile_settings_sheet_el(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale();
        let view = self.mobile_settings_view.clone();
        if matches!(view.as_str(), "providers" | "plugins" | "mcp") {
            self.settings_section = view.clone();
            let page = self.panel_settings_page(th, cx);
            let title_key = match view.as_str() {
                "providers" => "tab.providers",
                "plugins" => "mobile.rowPlugins",
                _ => "tab.mcp",
            };
            let mut body = div().flex().flex_col();
            body = body.child(
                div()
                    .id("mobile-settings-back")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(52.))
                    .px(px(16.))
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .child("‹")
                    .child(t(locale, "mobile.settingsTitle"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.mobile_settings_view = "main".to_string();
                            cx.notify();
                        }),
                    ),
            );
            body = body.child(page);
            return self.sheet_shell(
                th,
                t(locale, title_key).to_string(),
                body.into_any_element(),
                cx,
            );
        }
        if view == "font" {
            self.settings_section = "general".to_string();
            let page = self.panel_settings_page(th, cx);
            let mut body = div().flex().flex_col();
            body = body.child(
                div()
                    .id("mobile-font-back")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(52.))
                    .px(px(16.))
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .child("‹")
                    .child(t(locale, "mobile.settingsTitle"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.mobile_settings_view = "main".to_string();
                            this.fonts_target = None;
                            cx.notify();
                        }),
                    ),
            );
            body = body.child(
                div()
                    .id("ms-font-page")
                    .mx(px(16.))
                    .mb(px(16.))
                    .child(page),
            );
            return self.sheet_shell(
                th,
                t(locale, "mobile.settingsTitle").to_string(),
                body.into_any_element(),
                cx,
            );
        }
        let pill = |on: bool| {
            div()
                .w(px(44.))
                .h(px(26.))
                .rounded_full()
                .flex_none()
                .bg(if on { th.accent } else { th.line })
                .flex()
                .items_center()
                .px(px(3.))
                .when(on, |d| d.justify_end())
                .child(div().w(px(20.)).h(px(20.)).rounded_full().bg(th.bg))
        };
        let group_title = |txt: String| {
            div()
                .px(px(16.))
                .pt(px(16.))
                .pb(px(8.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(txt)
        };
        let card = |child: AnyElement| {
            div()
                .mx(px(16.))
                .rounded(px(12.))
                .bg(th.bg)
                .border(px(1.))
                .border_color(th.line)
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(child)
        };
        let row_label = |label: String, sub: Option<String>| {
            let mut c = div().flex_1().min_w_0().flex().flex_col().child(
                div()
                    .text_size(px(13.))
                    .text_color(th.text)
                    .child(label),
            );
            if let Some(s) = sub {
                c = c.child(div().text_size(px(11.)).text_color(th.faint).child(s));
            }
            c
        };
        let sel_row = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id).cloned());
        let mut body = div().flex().flex_col();
        body = body.child(group_title(t(locale, "mobile.groupSession").to_string()));
        let mut session_card = div().flex().flex_col();
        let model_label = match &sel_row {
            Some(r) => self
                .models
                .iter()
                .find(|m| m.id == r.model)
                .map(|m| m.label.clone())
                .unwrap_or_else(|| r.model.clone()),
            None => String::new(),
        };
        session_card = session_card.child(
            div()
                .id("ms-model")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .border_b(px(1.))
                .border_color(th.line)
                .child(row_label(
                    t(locale, "mobile.rowModel").to_string(),
                    Some(model_label),
                ))
                .child(div().flex_none().text_size(px(17.)).text_color(th.faint).child("›"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.mobile_close_sheets();
                        this.show_model_menu = true;
                        cx.notify();
                    }),
                ),
        );
        let thinking_text = match &sel_row {
            Some(r) => {
                if !r.thinking_enabled {
                    "off".to_string()
                } else if !r.thinking_effort.is_empty() {
                    r.thinking_effort.clone()
                } else {
                    "on".to_string()
                }
            }
            None => String::new(),
        };
        session_card = session_card.child(
            div()
                .id("ms-thinking")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .border_b(px(1.))
                .border_color(th.line)
                .child(row_label(
                    t(locale, "mobile.rowThinking").to_string(),
                    None,
                ))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(thinking_text),
                )
                .child(div().flex_none().text_size(px(17.)).text_color(th.faint).child("›"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        let Some(id) = this.selected.clone() else {
                            this.status = t(this.locale(), "status.select_session").to_string();
                            cx.notify();
                            return;
                        };
                        let row = this
                            .sessions
                            .iter()
                            .find(|s| s.id == id)
                            .cloned();
                        let model_id = row.as_ref().map(|r| r.model.clone()).unwrap_or_default();
                        let efforts: Vec<String> = this
                            .models
                            .iter()
                            .find(|m| m.id == model_id)
                            .map(|m| m.efforts.clone())
                            .unwrap_or_default();
                        let mut levels: Vec<String> = vec!["off".to_string()];
                        if efforts.is_empty() {
                            levels.push("on".to_string());
                        } else {
                            levels.extend(efforts.iter().cloned());
                        }
                        let current = match &row {
                            Some(r) if !r.thinking_enabled => "off".to_string(),
                            Some(r) if !r.thinking_effort.is_empty() => r.thinking_effort.clone(),
                            _ => "on".to_string(),
                        };
                        let idx = levels.iter().position(|l| l == &current).unwrap_or(0);
                        let next = levels[(idx + 1) % levels.len()].clone();
                        let _ = this.cmd_tx.send(UiCmd::SetThinking(id, next));
                        cx.notify();
                    }),
                ),
        );
        let plan_on = self.current_plan_mode();
        session_card = session_card.child(
            div()
                .id("ms-plan")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .border_b(px(1.))
                .border_color(th.line)
                .child(row_label(
                    t(locale, "mobile.rowPlan").to_string(),
                    Some(t(locale, "mobile.planModeSub").to_string()),
                ))
                .child(pill(plan_on))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        let on = this.current_plan_mode();
                        if !on && this.goal_armed {
                            this.goal_armed = false;
                        }
                        if let Some(id) = this.selected.clone() {
                            let _ = this.cmd_tx.send(UiCmd::SetPlanMode(id, !on));
                        }
                        cx.notify();
                    }),
                ),
        );
        let goal_on = self.goal_armed;
        session_card = session_card.child(
            div()
                .id("ms-goal")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .border_b(px(1.))
                .border_color(th.line)
                .child(row_label(
                    t(locale, "mobile.rowGoal").to_string(),
                    Some(t(locale, "mobile.goalModeSub").to_string()),
                ))
                .child(pill(goal_on))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        if !this.goal_armed && this.current_plan_mode() {
                            if let Some(id) = this.selected.clone() {
                                let _ = this.cmd_tx.send(UiCmd::SetPlanMode(id, false));
                            }
                        }
                        this.goal_armed = !this.goal_armed;
                        cx.notify();
                    }),
                ),
        );
        let swarm_on = self.swarm_on;
        session_card = session_card.child(
            div()
                .id("ms-swarm")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .border_b(px(1.))
                .border_color(th.line)
                .child(row_label(
                    t(locale, "mobile.rowSwarm").to_string(),
                    Some(t(locale, "mobile.swarmModeSub").to_string()),
                ))
                .child(pill(swarm_on))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        let next = !this.swarm_on;
                        if next
                            && this.gate_mode_start(ModeConfirm::Swarm(String::new()), cx)
                        {
                            cx.notify();
                            return;
                        }
                        this.swarm_on = next;
                        if next {
                            this.tower_on = false;
                            this.spec_on = false;
                        }
                        cx.notify();
                    }),
                ),
        );
        let tower_on_v = self.tower_on;
        session_card = session_card.child(
            div()
                .id("ms-tower")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .border_b(px(1.))
                .border_color(th.line)
                .child(row_label(
                    t(locale, "mobile.rowTower").to_string(),
                    Some(t(locale, "mobile.towerModeSub").to_string()),
                ))
                .child(pill(tower_on_v))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        let next = !this.tower_on;
                        this.tower_on = next;
                        if next {
                            this.swarm_on = false;
                            this.spec_on = false;
                        }
                        cx.notify();
                    }),
                ),
        );
        let perm_cur = if self.perm_mode.is_empty() {
            "manual".to_string()
        } else {
            self.perm_mode.clone()
        };
        let perm_sub_key = match perm_cur.as_str() {
            "yolo" => "mobile.permYoloSub",
            "auto" => "mobile.permAutoSub",
            _ => "mobile.permManualSub",
        };
        let perm_color = match perm_cur.as_str() {
            "auto" => th.danger,
            "yolo" => th.warning,
            _ => th.muted,
        };
        session_card = session_card.child(
            div()
                .id("ms-permission")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .border_b(px(1.))
                .border_color(th.line)
                .child(
                    div().flex_1().min_w_0().flex().flex_col()
                        .child(div().text_size(px(13.)).text_color(th.text).child(t(locale, "mobile.rowPermission")))
                        .child(div().text_size(px(11.)).text_color(perm_color).child(format!("{} · {}", perm_cur, t(locale, perm_sub_key)))),
                )
                .child(div().flex_none().text_size(px(17.)).text_color(th.faint).child("›"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        let modes = ["manual", "yolo", "auto"];
                        let cur = if this.perm_mode.is_empty() {
                            "manual".to_string()
                        } else {
                            this.perm_mode.clone()
                        };
                        let idx = modes.iter().position(|m| *m == cur.as_str()).unwrap_or(0);
                        let next = modes[(idx + 1) % modes.len()].to_string();
                        this.perm_mode = next.clone();
                        if let Some(id) = this.selected.clone() {
                            let _ = this.cmd_tx.send(UiCmd::SetPermMode(id, next));
                        }
                        cx.notify();
                    }),
                ),
        );
        let ctx_pct = if self.ctx_max > 0 {
            ((self.ctx_tokens as f32 / self.ctx_max as f32) * 100.0)
                .ceil()
                .clamp(0.0, 100.0)
        } else {
            0.0
        };
        session_card = session_card.child(
            div()
                .id("ms-context")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .border_b(px(1.))
                .border_color(th.line)
                .child(row_label(
                    t(locale, "mobile.rowContext").to_string(),
                    Some(format!("{}/{}", self.ctx_tokens, self.ctx_max)),
                ))
                .child(
                    div()
                        .w(px(96.))
                        .h(px(5.))
                        .rounded_full()
                        .bg(th.line)
                        .flex_none()
                        .child(
                            div()
                                .h_full()
                                .w(px((96.0 * ctx_pct / 100.0).max(0.0)))
                                .rounded_full()
                                .bg(th.accent),
                        ),
                ),
        );
        body = body.child(card(session_card.into_any_element()));
        body = body.child(group_title(t(locale, "mobile.groupApp").to_string()));
        let mut app_card = div().flex().flex_col();
        let mut theme_seg = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(div().text_size(px(13.)).text_color(th.text).child(t(locale, "mobile.rowTheme")));
        let mut theme_btns = div().flex().gap(px(4.)).mt(px(8.));
        for (value, key) in [
            ("light", "theme.light"),
            ("dark", "theme.dark"),
            ("system", "theme.system"),
        ] {
            let active = self.theme_scheme == value;
            let owned = value.to_string();
            theme_btns = theme_btns.child(
                div()
                    .id(format!("ms-theme-{value}"))
                    .flex_1()
                    .h(px(30.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .cursor_pointer()
                    .when(active, |d| d.bg(th.accent_soft).text_color(th.text))
                    .when(!active, |d| d.text_color(th.muted))
                    .child(t(locale, key))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.theme_scheme = owned.clone();
                            this.save_ui_state();
                            cx.notify();
                        }),
                    ),
            );
        }
        theme_seg = theme_seg.child(theme_btns);
        app_card = app_card.child(
            div()
                .id("ms-theme-row")
                .px(px(16.))
                .py(px(12.))
                .border_b(px(1.))
                .border_color(th.line)
                .child(theme_seg),
        );
        let mut lang_btns = div().flex().gap(px(4.)).flex_1().min_w_0();
        for (value, lbl) in [("en", "English"), ("zh", "中文")] {
            let active = self.ui_locale == value;
            let owned = value.to_string();
            lang_btns = lang_btns.child(
                div()
                    .id(format!("ms-lang-{value}"))
                    .flex_1()
                    .h(px(30.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .cursor_pointer()
                    .when(active, |d| d.bg(th.accent_soft).text_color(th.text))
                    .when(!active, |d| d.text_color(th.muted))
                    .child(lbl)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.ui_locale = owned.clone();
                            this.save_ui_state();
                            this.settings_act(
                                "locale",
                                "POST",
                                "/api/v1/locale".into(),
                                Some(json!({ "locale": owned.clone() })),
                                cx,
                            );
                            cx.notify();
                        }),
                    ),
            );
        }
        app_card = app_card.child(
            div()
                .id("ms-language-row")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .border_b(px(1.))
                .border_color(th.line)
                .child(row_label(t(locale, "mobile.rowLanguage").to_string(), None))
                .child(lang_btns),
        );
        let local_prefs = read_local_json("desktop-prefs.json");
        let font_cur = local_prefs
            .get("fontScale")
            .and_then(Value::as_str)
            .unwrap_or("medium")
            .to_string();
        let local_for_font = local_prefs.clone();
        app_card = app_card.child(
            div()
                .id("ms-font-scale")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .border_b(px(1.))
                .border_color(th.line)
                .child(row_label(
                    t(locale, "mobile.rowFontScale").to_string(),
                    Some(font_cur.clone()),
                ))
                .child(div().flex_none().text_size(px(17.)).text_color(th.faint).child("›"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        let options = ["small", "medium", "large", "xlarge"];
                        let idx = options.iter().position(|s| *s == font_cur.as_str()).unwrap_or(1);
                        let next = options[(idx + 1) % options.len()].to_string();
                        let mut merged = local_for_font.clone();
                        if let Some(obj) = merged.as_object_mut() {
                            obj.insert("fontScale".to_string(), Value::String(next));
                        }
                        this.settings_local("general", "desktop-prefs.json", merged, cx);
                        cx.notify();
                    }),
                ),
        );
        for (target, title_zh) in [
            ("ui", "界面字体"),
            ("transcript", "对话字体"),
            ("code", "代码字体"),
            ("terminal", "终端字体"),
        ] {
            let target_owned = target.to_string();
            let fonts_obj_row = local_prefs
                .get("fonts")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let tval_row = fonts_obj_row.get(target).cloned().unwrap_or(Value::Null);
            let prefill_row = if tval_row.is_null() {
                json!({ "mode": "same", "families": [], "size": null }).to_string()
            } else {
                serde_json::to_string_pretty(&tval_row).unwrap_or_default()
            };
            app_card = app_card.child(
                div()
                    .id(format!("ms-font-{target}"))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(12.))
                    .min_h(px(52.))
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(row_label(self.tr_text(title_zh), None))
                    .child(div().flex_none().text_size(px(17.)).text_color(th.faint).child("›"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.fonts_target = Some(target_owned.clone());
                            this.agent_prefill_pending
                                .push((this.fonts_in.clone(), prefill_row.clone()));
                            this.mobile_settings_view = "font".to_string();
                            cx.notify();
                        }),
                    ),
            );
        }
        let steer_on = local_prefs
            .get("runningSendMode")
            .and_then(Value::as_str)
            .map(|v| v != "queue")
            .unwrap_or(true);
        let local_for_steer = local_prefs.clone();
        let mut send_seg = div().flex().gap(px(4.)).flex_1().min_w_0();
        for (value, lbl) in [
            ("steer", if locale == Locale::En { "Steer" } else { "转向" }),
            ("queue", if locale == Locale::En { "Queue" } else { "排队" }),
        ] {
            let active = (value == "steer") == steer_on;
            let owned = value.to_string();
            let local_c = local_for_steer.clone();
            send_seg = send_seg.child(
                div()
                    .id(format!("ms-send-{value}"))
                    .flex_1()
                    .h(px(30.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .cursor_pointer()
                    .when(active, |d| d.bg(th.accent_soft).text_color(th.text))
                    .when(!active, |d| d.text_color(th.muted))
                    .child(lbl)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.running_send_steer = owned == "steer";
                            this.running_tip_seen = true;
                            this.running_tip_visible = false;
                            let mut merged = local_c.clone();
                            if let Some(obj) = merged.as_object_mut() {
                                obj.insert("runningSendMode".to_string(), Value::String(owned.clone()));
                            }
                            this.settings_local("agent", "desktop-prefs.json", merged, cx);
                            cx.notify();
                        }),
                    ),
            );
        }
        app_card = app_card.child(
            div()
                .id("ms-send-row")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .border_b(px(1.))
                .border_color(th.line)
                .child(row_label(t(locale, "mobile.rowSendMode").to_string(), None))
                .child(send_seg),
        );
        for (pix, (key, mkey)) in [
            ("pasteImageAutoMention", "mobile.prefPaste"),
            ("externalSessionSync", "mobile.prefExtSync"),
            ("inlineSlashTrigger", "mobile.prefInlineSlash"),
            ("cacheHint", "mobile.prefCacheHint"),
            ("turnFolding", "mobile.prefTurnFolding"),
            ("activityRunFolding", "mobile.prefActivityFolding"),
        ]
        .iter()
        .enumerate()
        {
            let on = local_prefs.get(*key).and_then(Value::as_bool).unwrap_or(matches!(
                *key,
                "externalSessionSync" | "inlineSlashTrigger" | "cacheHint" | "activityRunFolding"
            ));
            app_card = app_card.child(self.local_toggle_row(
                th,
                t(locale, mkey),
                on,
                &local_prefs,
                key,
                "agent",
                "desktop-prefs.json",
                300 + pix,
                false,
                cx,
            ));
        }
        let auto_title = self
            .settings_data
            .get("config")
            .and_then(|c| c.get("auto_session_title"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        app_card = app_card.child(
            div()
                .id("ms-auto-title")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .min_h(px(52.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .border_b(px(1.))
                .border_color(th.line)
                .child(row_label(
                    t(locale, "mobile.prefAutoTitle").to_string(),
                    None,
                ))
                .child(pill(auto_title))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        this.settings_act(
                            "agent",
                            "POST",
                            "/api/v1/config".into(),
                            Some(json!({ "auto_session_title": !auto_title })),
                            cx,
                        );
                        cx.notify();
                    }),
                ),
        );
        for (view_name, mkey) in [
            ("plugins", "mobile.rowPlugins"),
            ("mcp", "mobile.rowMcp"),
        ] {
            let vn = view_name.to_string();
            app_card = app_card.child(
                div()
                    .id(format!("ms-subview-{view_name}"))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(12.))
                    .min_h(px(52.))
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(row_label(t(locale, mkey).to_string(), None))
                    .child(div().flex_none().text_size(px(17.)).text_color(th.faint).child("›"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.mobile_settings_view = vn.clone();
                            cx.notify();
                        }),
                    ),
            );
        }
        body = body.child(card(app_card.into_any_element()));
        let mut ws_roots: Vec<String> = Vec::new();
        for s in &self.sessions {
            let root = if s.workspace_root.is_empty() {
                s.cwd.clone()
            } else {
                s.workspace_root.clone()
            };
            if !ws_roots.contains(&root) {
                ws_roots.push(root);
            }
        }
        if !ws_roots.is_empty() {
            body = body.child(group_title(t(locale, "mobile.wsSection").to_string()));
            let mut ws_card = div().flex().flex_col();
            let show_search = ws_roots.len() > 3;
            let query = self
                .mobile_ws_input
                .read(cx)
                .value()
                .trim()
                .to_lowercase();
            if show_search {
                ws_card = ws_card.child(
                    div()
                        .id("ms-ws-search-row")
                        .px(px(16.))
                        .py(px(10.))
                        .border_b(px(1.))
                        .border_color(th.line)
                        .child(
                            Textarea::new(&self.mobile_ws_input)
                                .appearance(false)
                                .bordered(false)
                                .w_full(),
                        ),
                );
            }
            let cur_root = sel_row
                .as_ref()
                .map(|r| {
                    if r.workspace_root.is_empty() {
                        r.cwd.clone()
                    } else {
                        r.workspace_root.clone()
                    }
                })
                .unwrap_or_default();
            for (wix, root) in ws_roots.iter().enumerate() {
                let label = path_basename(root);
                if show_search && !query.is_empty() && !label.to_lowercase().contains(&query) {
                    continue;
                }
                let root_c = root.clone();
                let first_id = self
                    .sessions
                    .iter()
                    .find(|s| {
                        let r = if s.workspace_root.is_empty() {
                            s.cwd.clone()
                        } else {
                            s.workspace_root.clone()
                        };
                        r == *root
                    })
                    .map(|s| s.id.clone());
                ws_card = ws_card.child(
                    div()
                        .id(("ms-ws-row", wix))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(16.))
                        .py(px(12.))
                        .min_h(px(52.))
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .border_b(px(1.))
                        .border_color(th.line)
                        .child(row_label(label, Some(root.clone())))
                        .when(cur_root == *root, |d| {
                            d.child(div().flex_none().text_size(px(14.)).text_color(th.accent).child("✓"))
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                if let Some(fid) = first_id.clone() {
                                    this.open_session(fid, cx);
                                }
                                let _ = &root_c;
                                this.mobile_close_sheets();
                                cx.notify();
                            }),
                        ),
                );
            }
            body = body.child(card(ws_card.into_any_element()));
        }
        if let Some(managed_group) = self.mobile_managed_workspace_group(th, cx) {
            body = body.child(managed_group);
        }
        body = body.child(group_title(t(locale, "mobile.groupAccount").to_string()));
        let signed_in = self.auth_signed_in == Some(true);
        let mut acct_card = div().flex().flex_col();
        if signed_in {
            let nick = if self.auth_nickname.is_empty() {
                t(locale, "sidebar.default_user_name").to_string()
            } else {
                self.auth_nickname.clone()
            };
            let initial = nick.chars().next().unwrap_or('U').to_string();
            acct_card = acct_card.child(
                div()
                    .id("ms-account-profile")
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(12.))
                    .min_h(px(52.))
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(
                        div()
                            .w(px(36.))
                            .h(px(36.))
                            .rounded_full()
                            .bg(th.sunken)
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .child(initial),
                    )
                    .child(row_label(nick, None)),
            );
            let armed = self.logout_pending;
            acct_card = acct_card.child(
                div()
                    .id("ms-sign-out")
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(12.))
                    .min_h(px(52.))
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(row_label(
                        t(locale, "mobile.signOut").to_string(),
                        if armed {
                            Some(t(locale, "slash.logout_confirm_prompt").to_string())
                        } else {
                            None
                        },
                    ))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            if !this.logout_pending {
                                this.logout_pending = true;
                                this.status =
                                    t(this.locale(), "slash.logout_confirm_prompt").to_string();
                                cx.notify();
                                return;
                            }
                            this.logout_pending = false;
                            this.logout_slash_pending = true;
                            this.settings_act(
                                "account",
                                "POST",
                                "/api/v1/oauth/logout".into(),
                                Some(json!({})),
                                cx,
                            );
                            this.mobile_close_sheets();
                            cx.notify();
                        }),
                    ),
            );
        } else {
            acct_card = acct_card.child(
                div()
                    .id("ms-sign-in")
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(12.))
                    .min_h(px(52.))
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(row_label(
                        t(locale, "sidebar.sign_in").to_string(),
                        None,
                    ))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.mobile_close_sheets();
                            this.start_login_flow(None, cx);
                            cx.notify();
                        }),
                    ),
            );
        }
        body = body.child(card(acct_card.into_any_element()));
        self.sheet_shell(
            th,
            t(locale, "mobile.settingsTitle").to_string(),
            body.into_any_element(),
            cx,
        )
    }
}

pub trait MobileSettingsSheetHost {
    fn translate(&self, key: &str) -> String {
        key.to_string()
    }
    fn set_running_send_mode(&mut self, _mode: &str) {}
    fn track_setting(&mut self, _key: &str, _value: &str) {}
    fn emit_open(&mut self, _open: bool) {}
    fn emit_color_scheme(&mut self, _scheme: &str) {}
    fn emit_thinking(&mut self, _level: &str) {}
    fn emit_toggle_plan(&mut self) {}
    fn emit_toggle_goal(&mut self) {}
    fn emit_focus_goal(&mut self) {}
    fn emit_set_permission(&mut self, _mode: &str) {}
    fn emit_pick_model(&mut self) {}
    fn emit_login(&mut self) {}
    fn emit_logout(&mut self) {}
    fn switch_workspace(&mut self, _key: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn toggle_auto_session_title(&mut self) {}
    fn notify_warning(&mut self, _message: &str) {}
}

#[derive(Clone, Debug, Default)]
pub struct DesktopMobileSettingsSheetHost {
    pub open: bool,
    pub running_send_mode: Option<String>,
    pub color_scheme: Option<String>,
    pub warnings: Vec<String>,
}

impl MobileSettingsSheetHost for DesktopMobileSettingsSheetHost {
    fn translate(&self, key: &str) -> String {
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let app_locale = match locale.as_str() {
            "zh-CN" | "zh" => crate::packages::app_i18n::src::i18n::Locale::Zh,
            _ => crate::packages::app_i18n::src::i18n::Locale::En,
        };
        crate::packages::app_i18n::src::i18n::t(app_locale, key).to_string()
    }
    fn set_running_send_mode(&mut self, mode: &str) {
        self.running_send_mode = Some(mode.to_string());
    }
    fn track_setting(&mut self, key: &str, value: &str) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(
            "setting_changed",
            json!({ "key": key, "value": value }),
        );
    }
    fn emit_open(&mut self, open: bool) {
        self.open = open;
    }
    fn emit_color_scheme(&mut self, scheme: &str) {
        self.color_scheme = Some(scheme.to_string());
    }
    fn notify_warning(&mut self, message: &str) {
        self.warnings.push(message.to_string());
    }
}

#[derive(Clone, Debug, Default)]
pub struct MobileSettingsSheetController {
    pub plan_mode: bool,
    pub goal_mode: bool,
    pub goal_active: bool,
    pub permission: String,
    pub highlight_timer_active: bool,
    pub reduced_motion: bool,
}

impl MobileSettingsSheetController {
    pub fn new() -> Self {
        Self {
            permission: "manual".to_string(),
            ..Default::default()
        }
    }

    pub fn on_running_send_mode_change(&self, host: &mut dyn MobileSettingsSheetHost, mode: &str) {
        host.set_running_send_mode(mode);
        host.track_setting("running-send-mode", mode);
    }

    pub fn clear_highlight_timer(&mut self) {
        self.highlight_timer_active = false;
    }

    pub fn prefers_reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    pub fn on_color_scheme(&self, host: &mut dyn MobileSettingsSheetHost, scheme: &str) {
        host.emit_color_scheme(scheme);
    }

    pub fn on_toggle_goal(&mut self, host: &mut dyn MobileSettingsSheetHost) {
        if self.goal_active {
            host.emit_focus_goal();
            return;
        }
        if !self.goal_mode && self.plan_mode {
            host.emit_toggle_plan();
            self.plan_mode = false;
        }
        host.emit_toggle_goal();
        self.goal_mode = !self.goal_mode;
    }

    pub fn on_toggle_plan(&mut self, host: &mut dyn MobileSettingsSheetHost) {
        if !self.plan_mode && self.goal_mode {
            host.emit_toggle_goal();
            self.goal_mode = false;
        }
        host.emit_toggle_plan();
        self.plan_mode = !self.plan_mode;
    }

    pub fn mobile_workspace_initial(label: &str) -> String {
        label
            .trim()
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_else(|| "W".to_string())
    }

    pub fn mobile_workspace_sublabel(host: &dyn MobileSettingsSheetHost, kind: &str, disabled: bool) -> String {
        if kind == "personal" {
            host.translate("account.personalWorkspace")
        } else if disabled {
            host.translate("account.workspaceDisabledHint")
        } else {
            host.translate("account.businessWorkspace")
        }
    }

    pub fn on_mobile_select_workspace(&self, host: &mut dyn MobileSettingsSheetHost, key: &str, disabled: bool, current: bool) -> bool {
        if disabled || current {
            return false;
        }
        match host.switch_workspace(key) {
            Ok(warning) => {
                host.emit_open(false);
                if let Some(w) = warning {
                    host.notify_warning(&w);
                }
                true
            }
            Err(err) => {
                host.notify_warning(&err);
                false
            }
        }
    }

    pub fn set_thinking_segment(&self, host: &mut dyn MobileSettingsSheetHost, level: &str) {
        host.emit_thinking(level);
    }

    pub fn cycle_permission(&mut self, host: &mut dyn MobileSettingsSheetHost) {
        const MODES: &[&str] = &["manual", "yolo", "auto", "unrestricted"];
        let idx = MODES.iter().position(|m| *m == self.permission.as_str());
        let next = match idx {
            Some(i) => MODES[(i + 1) % MODES.len()],
            None => MODES[0],
        };
        self.permission = next.to_string();
        host.emit_set_permission(next);
    }

    pub fn on_pick_model(&self, host: &mut dyn MobileSettingsSheetHost) {
        host.emit_pick_model();
        host.emit_open(false);
    }

    pub fn on_login(&self, host: &mut dyn MobileSettingsSheetHost) {
        host.emit_login();
        host.emit_open(false);
    }

    pub fn on_logout(&self, host: &mut dyn MobileSettingsSheetHost) {
        host.emit_logout();
        host.emit_open(false);
    }

    pub fn toggle_auto_session_title(&self, host: &mut dyn MobileSettingsSheetHost) {
        host.toggle_auto_session_title();
    }
}
