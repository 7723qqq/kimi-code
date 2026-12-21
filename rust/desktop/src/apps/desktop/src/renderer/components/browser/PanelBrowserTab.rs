//! Desktop methods ported from renderer/components/browser/PanelBrowserTab.rs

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

    pub fn browser_sync_active(&mut self) {
        if let Some(tab) = self.browser_tabs.get(self.browser_active_tab) {
            self.browser_view = tab.view.clone();
            self.browser_url = tab.url.clone();
        }
    }

    pub fn browser_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.browser_new_tab_at(None, window, cx);
    }

    pub fn browser_new_tab_at(&mut self, after: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.browser_ctx_menu = None;
        self.browser_rename_for = None;
        let tab_id = format!("tab-{}", self.browser_next_tab_seq);
        self.browser_next_tab_seq += 1;
        match WebView::build(browser_webview_builder(&tab_id), window, cx) {
            Ok(wv) => {
                let view = Some(cx.new(|_| wv));
                let tab = BrowserTabState {
                    view: view.clone(),
                    url: String::new(),
                    id: tab_id,
                    generation: 0,
                    title_cache: String::new(),
                    custom_title: String::new(),
                    favicon: None,
                    loading: false,
                    muted: false,
                    zoom_factor: 1.0,
                };
                let insert_at = match after {
                    Some(ix) if ix < self.browser_tabs.len() => ix + 1,
                    _ => self.browser_tabs.len(),
                };
                self.browser_tabs.insert(insert_at, tab);
                self.browser_active_tab = insert_at;
                self.browser_view = view;
                self.browser_url = String::new();
                self.panel_sync_browser_tab_id();
                let input = self.browser_input.clone();
                input.update(cx, |state, cx| {
                    state.set_value("", window, cx);
                    state.focus(window, cx);
                });
            }
            Err(e) => {
                self.browser_error = Some(tr_fmt_named(initial_locale(), "浏览器初始化失败: {e}", &[("e", (e).to_string())]));
            }
        }
        cx.notify();
    }

    pub fn browser_duplicate_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.browser_tabs.get(ix).cloned() else {
            return;
        };
        self.browser_ctx_menu = None;
        self.browser_rename_for = None;
        let tab_id = format!("tab-{}", self.browser_next_tab_seq);
        self.browser_next_tab_seq += 1;
        match WebView::build(browser_webview_builder(&tab_id), window, cx) {
            Ok(wv) => {
                let view = Some(cx.new(|_| wv));
                let url = source.url.clone();
                self.browser_tabs.insert(ix + 1, BrowserTabState {
                    view: view.clone(),
                    url: url.clone(),
                    id: tab_id,
                    generation: source.generation,
                    title_cache: source.title_cache.clone(),
                    custom_title: source.custom_title.clone(),
                    favicon: source.favicon.clone(),
                    loading: false,
                    muted: source.muted,
                    zoom_factor: source.zoom_factor,
                });
                self.browser_active_tab = ix + 1;
                self.browser_view = view;
                self.browser_url = url.clone();
                self.panel_sync_browser_tab_id();
                if !url.is_empty() {
                    if let Some(new_view) = self.browser_tabs.get(ix + 1).and_then(|t| t.view.clone()) {
                        new_view.update(cx, |wv, _cx| wv.load_url(&url));
                    }
                }
                let input = self.browser_input.clone();
                input.update(cx, |state, cx| {
                    state.set_value(&url, window, cx);
                });
            }
            Err(e) => {
                self.browser_error = Some(tr_fmt_named(initial_locale(), "浏览器初始化失败: {e}", &[("e", (e).to_string())]));
            }
        }
        cx.notify();
    }

    pub fn browser_close_others(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.browser_tabs.len() || self.browser_tabs.len() <= 1 {
            return;
        }
        self.browser_ctx_menu = None;
        self.browser_rename_for = None;
        let keep = self.browser_tabs[ix].clone();
        for tab in self.browser_tabs.iter() {
            if tab.id != keep.id {
                browser_live_forget(&tab.id);
            }
        }
        self.browser_tabs = vec![keep];
        self.browser_active_tab = 0;
        self.browser_sync_active();
        self.panel_sync_browser_tab_id();
        let u = self.browser_url.clone();
        let input = self.browser_input.clone();
        input.update(cx, |state, cx| {
            state.set_value(&u, window, cx);
        });
        cx.notify();
    }

    pub fn browser_close_to_right(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix + 1 >= self.browser_tabs.len() {
            return;
        }
        self.browser_ctx_menu = None;
        self.browser_rename_for = None;
        for tab in self.browser_tabs.iter().skip(ix + 1) {
            browser_live_forget(&tab.id);
        }
        self.browser_tabs.truncate(ix + 1);
        if self.browser_active_tab > ix {
            self.browser_active_tab = ix;
        }
        self.browser_sync_active();
        self.panel_sync_browser_tab_id();
        let u = self.browser_url.clone();
        let input = self.browser_input.clone();
        input.update(cx, |state, cx| {
            state.set_value(&u, window, cx);
        });
        cx.notify();
    }

    pub fn browser_commit_tab_rename(&mut self, cx: &mut Context<Self>) {
        let Some(ix) = self.browser_rename_for.take() else {
            return;
        };
        let raw = self.browser_rename_input.read(cx).value().to_string();
        let custom: String = raw.trim().chars().take(512).collect();
        if let Some(tab) = self.browser_tabs.get_mut(ix) {
            tab.custom_title = custom;
        }
        cx.notify();
    }

    pub fn browser_apply_live(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.browser_tabs.get(ix).cloned() else {
            return;
        };
        let (live_title, live_loading, live_favicon, stale_favicon) = {
            let shared = browser_live_state();
            match shared.lock() {
                Ok(map) => match map.get(&tab.id) {
                    Some(entry) => (entry.title.clone(), entry.loading, entry.favicon.clone(), entry.favicon_url != tab.url),
                    None => (String::new(), false, None, false),
                },
                Err(_) => (String::new(), false, None, false),
            }
        };
        if let Some(current) = self.browser_tabs.get_mut(ix) {
            if !live_title.is_empty() {
                current.title_cache = live_title;
            }
            current.loading = live_loading;
            if let Some(favicon) = live_favicon {
                if current.favicon.as_deref() != Some(favicon.as_str()) {
                    current.favicon = Some(favicon);
                }
            }
        }
        let lower_url = tab.url.to_ascii_lowercase();
        if !tab.loading && stale_favicon && (lower_url.starts_with("http://") || lower_url.starts_with("https://")) {
            if let Ok(mut map) = browser_live_state().lock() {
                map.entry(tab.id.clone()).or_default().favicon_url = tab.url.clone();
            }
            if let Some(view) = tab.view.clone() {
                let tab_id = tab.id.clone();
                view.update(cx, |wv, _cx| {
                    let _ = wv.raw().evaluate_script_with_callback(
                        "(function(){var l=document.querySelector('link[rel~=\"icon\"]');if(l&&l.href)return l.href;try{return location.origin+'/favicon.ico'}catch(e){return ''}})()",
                        move |res: String| {
                            let parsed = serde_json::from_str::<Value>(&res)
                                .ok()
                                .and_then(|v| v.as_str().map(|s| s.to_string()))
                                .unwrap_or_else(|| res.trim_matches('"').to_string());
                            let valid = !parsed.is_empty()
                                && parsed.chars().count() <= 131072
                                && (parsed.starts_with("data:image/")
                                    || parsed.to_ascii_lowercase().starts_with("http://")
                                    || parsed.to_ascii_lowercase().starts_with("https://"));
                            if valid {
                                if let Ok(mut map) = browser_live_state().lock() {
                                    map.entry(tab_id.clone()).or_default().favicon = Some(parsed);
                                }
                            }
                        },
                    );
                });
            }
        }
    }

    pub fn browser_tab_action(&mut self, ix: usize, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.browser_tabs.len() {
            return;
        }
        match action {
            "new-right" => self.browser_new_tab_at(Some(ix), window, cx),
            "duplicate" => self.browser_duplicate_tab(ix, window, cx),
            "rename" => {
                self.browser_ctx_menu = None;
                let prefill = {
                    let tab = &self.browser_tabs[ix];
                    if !tab.custom_title.trim().is_empty() {
                        tab.custom_title.clone()
                    } else {
                        tab.title_cache.clone()
                    }
                };
                self.browser_rename_for = Some(ix);
                let input = self.browser_rename_input.clone();
                input.update(cx, |state, cx| {
                    state.set_value(&prefill, window, cx);
                    state.focus(window, cx);
                });
                cx.notify();
            }
            "reload" => {
                self.browser_ctx_menu = None;
                let url = self.browser_tabs[ix].url.clone();
                let view = self.browser_tabs[ix].view.clone();
                if !url.is_empty() {
                    if let Some(wv) = view {
                        wv.update(cx, |wv, _cx| wv.load_url(&url));
                    }
                }
                cx.notify();
            }
            "copy-url" => {
                self.browser_ctx_menu = None;
                let url = self.browser_tabs[ix].url.clone();
                let lower = url.to_ascii_lowercase();
                if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file:") {
                    cx.write_to_clipboard(ClipboardItem::new_string(url));
                }
                cx.notify();
            }
            "open-external" => {
                self.browser_ctx_menu = None;
                let url = self.browser_tabs[ix].url.clone();
                let lower = url.to_ascii_lowercase();
                if lower.starts_with("http://") || lower.starts_with("https://") {
                    open_url(&url);
                }
                cx.notify();
            }
            "mute" | "unmute" => {
                self.browser_ctx_menu = None;
                self.browser_error = Some(t(self.locale(), "browser.tabMenu.muteUnavailable").to_string());
                cx.notify();
            }
            "fork" => {
                self.browser_ctx_menu = None;
                self.browser_switch_tab(ix, window, cx);
                if let Some(id) = self.selected.clone() {
                    let _ = self.cmd_tx.send(UiCmd::ForkSession(id));
                }
                cx.notify();
            }
            "close" => self.browser_close_tab(ix, window, cx),
            "close-others" => self.browser_close_others(ix, window, cx),
            "close-to-right" => self.browser_close_to_right(ix, window, cx),
            _ => {
                self.browser_ctx_menu = None;
                cx.notify();
            }
        }
    }

    pub fn browser_switch_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.browser_ctx_menu = None;
        if ix < self.browser_tabs.len() {
            self.browser_active_tab = ix;
            self.browser_sync_active();
            self.panel_sync_browser_tab_id();
            let u = self.browser_url.clone();
            let input = self.browser_input.clone();
            input.update(cx, |state, cx| {
                state.set_value(&u, window, cx);
            });
        }
        cx.notify();
    }

    pub fn browser_close_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.browser_tabs.len() {
            return;
        }
        if let Some(closed) = self.browser_tabs.get(ix) {
            let closed_id = closed.id.clone();
            self.browser_dialogs.retain(|d| d.tab_id != closed_id);
            if let Ok(mut s) = browser_unload_pending_tabs().lock() {
                s.remove(&closed_id);
            }
        }
        if self.browser_tabs.len() <= 1 {
            self.browser_ctx_menu = None;
            self.browser_rename_for = None;
            if let Some(tab) = self.browser_tabs.get_mut(0) {
                tab.url = String::new();
                tab.title_cache.clear();
                tab.custom_title.clear();
                tab.favicon = None;
                tab.loading = false;
                tab.muted = false;
            }
            self.browser_active_tab = 0;
            self.browser_sync_active();
            self.panel_sync_browser_tab_id();
            let input = self.browser_input.clone();
            input.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
            if let Some(wv) = self.browser_view.clone() {
                wv.update(cx, |wv, _cx| wv.load_url("about:blank"));
            }
            cx.notify();
            return;
        }
        self.browser_ctx_menu = None;
        self.browser_rename_for = None;
        browser_live_forget(&self.browser_tabs[ix].id.clone());
        self.browser_tabs.remove(ix);
        if ix < self.browser_active_tab {
            self.browser_active_tab -= 1;
        } else if self.browser_active_tab >= self.browser_tabs.len() {
            self.browser_active_tab = self.browser_tabs.len() - 1;
        }
        self.browser_sync_active();
        self.panel_sync_browser_tab_id();
        let u = self.browser_url.clone();
        let input = self.browser_input.clone();
        input.update(cx, |state, cx| {
            state.set_value(&u, window, cx);
        });
        cx.notify();
    }

    pub fn browser_go(&mut self, cx: &mut Context<Self>) {
        let raw = self.browser_input.read(cx).value().to_string();
        if raw.trim().is_empty() {
            return;
        }
        match normalize_browser_address(&raw) {
            Ok(url) => {
                self.browser_url = url.clone();
                if let Some(tab) = self.browser_tabs.get_mut(self.browser_active_tab) {
                    tab.url = url.clone();
                }
                self.browser_error = None;
                if let Some(wv) = self.browser_view.clone() {
                    wv.update(cx, |wv, _cx| wv.load_url(&url));
                }
            }
            Err(_) => {
                self.browser_error = Some(t(self.locale(), "browser.invalidAddress").to_string());
            }
        }
        cx.notify();
    }

    pub fn browser_nav(&mut self, cx: &mut Context<Self>, back: bool) {
        let Some(wv) = self.browser_view.clone() else {
            return;
        };
        let can = {
            let raw = wv.read(cx).raw();
            if back {
                raw.can_go_back().unwrap_or(false)
            } else {
                raw.can_go_forward().unwrap_or(false)
            }
        };
        if !can {
            return;
        }
        wv.update(cx, |wv, _cx| {
            if back {
                let _ = wv.back();
            } else {
                let _ = wv.forward();
            }
        });
    }

    pub fn panel_browser_page(
        &mut self,
        th: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(wv) = self.browser_view.clone() {
            if let Ok(current) = wv.read(cx).raw().url() {
                if !current.is_empty()
                    && current != "about:blank"
                    && current != self.browser_url
                {
                    let input_now = self.browser_input.read(cx).value().to_string();
                    if input_now == self.browser_url || input_now.is_empty() {
                        let input = self.browser_input.clone();
                        let c2 = current.clone();
                        input.update(cx, |state, cx| {
                            state.set_value(&c2, window, cx);
                        });
                    }
                    self.browser_url = current.clone();
                    if let Some(tab) = self.browser_tabs.get_mut(self.browser_active_tab) {
                        tab.url = current;
                    }
                }
            }
        }
        for live_ix in 0..self.browser_tabs.len() {
            self.browser_apply_live(live_ix, cx);
        }
        let (can_back, can_fwd) = match &self.browser_view {
            Some(wv) => {
                let raw = wv.read(cx).raw();
                (
                    raw.can_go_back().unwrap_or(false),
                    raw.can_go_forward().unwrap_or(false),
                )
            }
            None => (false, false),
        };
        if self.settings_data.get("browser").is_none()
            && !self.settings_loading
            && !self.settings_fetch_failed.iter().any(|s| s == "browser")
        {
            let _ = self.cmd_tx.send(UiCmd::SettingsFetch("browser".to_string()));
        }
        self.browser_overlay_sync(window, cx);
        let nav_btn = |id: &'static str, label: &'static str, back: bool, enabled: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .w(px(28.))
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .when(enabled, |d| d.cursor_pointer())
                .when(!enabled, |d| d.opacity(0.4))
                .text_size(px(15.))
                .text_color(th.muted)
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        this.browser_nav(cx, back);
                    }),
                )
        };
        let mut tabs_row = div()
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .px(px(8.))
            .py(px(4.))
            .border_b(px(0.5))
            .border_color(th.line);
        for (tix, tab) in self.browser_tabs.clone().iter().enumerate() {
            let label = if !tab.custom_title.trim().is_empty() {
                tab.custom_title.trim().to_string()
            } else if !tab.title_cache.trim().is_empty() {
                tab.title_cache.trim().to_string()
            } else if !tab.url.is_empty() {
                tab.url.clone()
            } else {
                t(self.locale(), "browser.empty.title").to_string()
            };
            let label = if tab.loading { format!("◌ {label}") } else { label };
            let active = tix == self.browser_active_tab;
            tabs_row = tabs_row.child(
                div()
                    .id(("browser-tab-chip", tix))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .max_w(px(180.))
                    .when(active, |d| d.bg(th.selected_soft))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(if active { th.text } else { th.muted })
                            .child(label),
                    )
                    .child(
                        div()
                            .id(("browser-tab-close", tix))
                            .flex_none()
                            .px(px(2.))
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child("×")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    this.browser_close_tab(tix, _w, cx);
                                }),
                            ),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.browser_switch_tab(tix, _w, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.browser_ctx_menu = Some(tix);
                            this.browser_rename_for = None;
                            cx.notify();
                        }),
                    ),
            );
        }
        tabs_row = tabs_row.child(
            div()
                .id("browser-tab-new")
                .w(px(24.))
                .h(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(14.))
                .text_color(th.muted)
                .hover(|d| d.bg(th.hover))
                .child("+")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.browser_new_tab(_w, cx);
                    }),
                ),
        );
        if let Some(menu_ix) = self.browser_ctx_menu {
            if menu_ix < self.browser_tabs.len() {
                let menu_tab = self.browser_tabs[menu_ix].clone();
                let count = self.browser_tabs.len();
                let lower_url = menu_tab.url.to_ascii_lowercase();
                let has_url = !menu_tab.url.is_empty();
                let has_web_url = lower_url.starts_with("http://") || lower_url.starts_with("https://");
                let can_copy_url = has_web_url || lower_url.starts_with("file:");
                let can_fork = self.selected.is_some();
                let loc = self.locale();
                let items: Vec<Option<(&str, &str, bool)>> = vec![
                    Some(("new-right", t(loc, "browser.tabMenu.newToRight"), false)),
                    None,
                    Some(("reload", t(loc, "browser.reload"), !has_url)),
                    Some(("duplicate", t(loc, "browser.tabMenu.duplicate"), false)),
                    Some(("rename", t(loc, "browser.tabMenu.rename"), false)),
                    Some(("copy-url", t(loc, "browser.tabMenu.copyUrl"), !can_copy_url)),
                    Some(("open-external", t(loc, "browser.tabMenu.openExternal"), !has_web_url)),
                    Some((
                        if menu_tab.muted { "unmute" } else { "mute" },
                        t(loc, if menu_tab.muted { "browser.tabMenu.unmute" } else { "browser.tabMenu.mute" }),
                        false,
                    )),
                    None,
                    Some(("fork", t(loc, "browser.tabMenu.fork"), !can_fork)),
                    None,
                    Some(("close", t(loc, "browser.tabMenu.close"), false)),
                    Some(("close-others", t(loc, "browser.tabMenu.closeOthers"), count <= 1)),
                    Some(("close-to-right", t(loc, "browser.tabMenu.closeToRight"), menu_ix + 1 >= count)),
                ];
                let mut menu = div()
                    .id("browser-tab-ctx-menu")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this, _ev, _w, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .absolute()
                    .top(px(34.))
                    .left(px(8.))
                    .w(px(232.))
                    .rounded(px(10.))
                    .bg(th.raised)
                    .border(px(0.5))
                    .border_color(th.line)
                    .shadow(vec![BoxShadow {
                        color: hsla(0.0, 0.0, 0.0, 0.08),
                        offset: point(px(0.0), px(8.0)),
                        blur_radius: px(24.0),
                        spread_radius: px(-6.0),
                        inset: false,
                    }])
                    .flex()
                    .flex_col()
                    .p(px(4.));
                for (item_ix, item) in items.into_iter().enumerate() {
                    match item {
                        None => {
                            menu = menu.child(
                                div()
                                    .id(("browser-tab-ctx-sep", item_ix))
                                    .h(px(1.))
                                    .mx(px(8.))
                                    .my(px(4.))
                                    .bg(th.line),
                            );
                        }
                        Some((action, label, disabled)) => {
                            menu = menu.child(
                                div()
                                    .id(("browser-tab-ctx-item", item_ix))
                                    .h(px(32.))
                                    .px(px(12.))
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .when(!disabled, |row| row.hover(|d| d.bg(th.hover)))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .text_color(if disabled { th.faint } else { th.text })
                                            .child(label.to_string()),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev, _w, cx| {
                                            if disabled {
                                                this.browser_ctx_menu = None;
                                                cx.notify();
                                                return;
                                            }
                                            this.browser_tab_action(menu_ix, action, _w, cx);
                                        }),
                                    ),
                            );
                        }
                    }
                }
                tabs_row = tabs_row.child(menu);
            } else {
                self.browser_ctx_menu = None;
            }
        }
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .px(px(8.))
            .py(px(8.))
            .border_b(px(0.5))
            .border_color(th.line)
            .child(nav_btn("browser-back", "‹", true, can_back, cx))
            .child(nav_btn("browser-forward", "›", false, can_fwd, cx))
            .child(
                div()
                    .id("browser-reload")
                    .w(px(28.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .when(!self.browser_url.is_empty(), |d| d.cursor_pointer())
                    .when(self.browser_url.is_empty(), |d| d.opacity(0.4))
                    .text_size(px(14.))
                    .text_color(th.muted)
                    .child("⟳")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            let u = this.browser_url.clone();
                            if !u.is_empty() {
                                if let Some(wv) = this.browser_view.clone() {
                                    wv.update(cx, |wv, _cx| wv.load_url(&u));
                                }
                            }
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .rounded(px(6.))
                    .border(px(0.5))
                    .border_color(th.line_strong)
                    .px(px(8.))
                    .py(px(4.))
                    .child(
                        Textarea::new(&self.browser_input)
                            .appearance(false)
                            .bordered(false)
                            .w_full(),
                    ),
            )
            .child(
                div()
                    .id("browser-go")
                    .h(px(28.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(th.text)
                    .child(t(self.locale(), "hdr.open"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.browser_go(cx);
                        }),
                    ),
            )
            .child(
                div()
                    .id("browser-open-external")
                    .w(px(28.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .when(
                        self.browser_url.to_ascii_lowercase().starts_with("http://")
                            || self.browser_url.to_ascii_lowercase().starts_with("https://"),
                        |d| d.cursor_pointer(),
                    )
                    .when(
                        !(self.browser_url.to_ascii_lowercase().starts_with("http://")
                            || self.browser_url.to_ascii_lowercase().starts_with("https://")),
                        |d| d.opacity(0.4),
                    )
                    .text_size(px(14.))
                    .text_color(th.muted)
                    .child("↗")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            let lower_url = this.browser_url.to_ascii_lowercase();
                            if lower_url.starts_with("http://") || lower_url.starts_with("https://") {
                                open_url(&this.browser_url.clone());
                            }
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .id("browser-menu-button")
                    .w(px(28.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .text_size(px(15.))
                    .text_color(th.muted)
                    .child("⋯")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                            cx.stop_propagation();
                            let pos = ev.position;
                            let anchor = (
                                (f32::from(pos.x) - 24.0).max(0.0),
                                f32::from(pos.y),
                                28.0,
                                28.0,
                            );
                            let is_open = matches!(
                                browser_overlay_current(),
                                Some((
                                    _,
                                    BrowserOverlayConfigData::Menu { menu_id, .. }
                                )) if menu_id.starts_with("browser.toolbar.")
                            );
                            if is_open {
                                this.browser_overlay_close("programmatic", cx);
                            } else {
                                let data = this.browser_toolbar_menu_data(anchor);
                                this.browser_overlay_open_menu(data, _w, cx);
                            }
                            cx.notify();
                        }),
                    ),
            );
        let mut suggest_el: Option<AnyElement> = None;
        {
            let query_now = self.browser_input.read(cx).value().to_string();
            let qtrim = query_now.trim().to_lowercase();
            let focused = self
                .browser_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window);
            if focused && !qtrim.is_empty() {
                let mut hits: Vec<(String, String)> = Vec::new();
                if let Some(history) = self
                    .settings_data
                    .get("browser")
                    .and_then(|d| d.get("records"))
                    .and_then(|r| r.get("history"))
                    .and_then(Value::as_array)
                {
                    let phrase: String = qtrim.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(1024).collect();
                    let mut terms: Vec<String> = Vec::new();
                    for term in phrase.split_whitespace() {
                        if !terms.iter().any(|t| t == term) {
                            terms.push(term.to_string());
                        }
                    }
                    let normalize_key = |url: &str| -> String {
                        let no_hash = url.split('#').next().unwrap_or(url);
                        if no_hash.ends_with('/') && !no_hash.ends_with("://") {
                            no_hash.trim_end_matches('/').to_string()
                        } else {
                            no_hash.to_string()
                        }
                    };
                    let mut groups: Vec<(String, String, bool)> = Vec::new();
                    for entry in history {
                        let url = entry.get("url").and_then(Value::as_str).unwrap_or("");
                        if url.is_empty() {
                            continue;
                        }
                        let title = entry.get("title").and_then(Value::as_str).unwrap_or("");
                        let key = normalize_key(url);
                        if let Some(group) = groups.iter_mut().find(|g| g.0 == key) {
                            if group.1.is_empty() && !title.is_empty() {
                                group.1 = title.to_string();
                            }
                        } else {
                            groups.push((key, title.to_string(), false));
                        }
                    }
                    let orig_url_of = |key: &str, history: &Vec<Value>| -> String {
                        history
                            .iter()
                            .find(|e| {
                                let u = e.get("url").and_then(Value::as_str).unwrap_or("");
                                !u.is_empty() && normalize_key(u) == key
                            })
                            .and_then(|e| e.get("url").and_then(Value::as_str))
                            .unwrap_or(key)
                            .to_string()
                    };
                    for (key, title, matched) in groups.iter_mut() {
                        if *matched {
                            continue;
                        }
                        let text = if title.is_empty() {
                            key.to_lowercase()
                        } else {
                            format!("{}\n{}", title.to_lowercase(), key.to_lowercase())
                        };
                        if text.contains(&phrase) {
                            hits.push((orig_url_of(key, history), title.clone()));
                            *matched = true;
                            if hits.len() >= 8 {
                                break;
                            }
                        }
                    }
                    if hits.len() < 8 {
                        for (key, title, matched) in groups.iter() {
                            if *matched {
                                continue;
                            }
                            let text = if title.is_empty() {
                                key.to_lowercase()
                            } else {
                                format!("{}\n{}", title.to_lowercase(), key.to_lowercase())
                            };
                            if terms.iter().all(|term| text.contains(term.as_str())) {
                                hits.push((orig_url_of(key, history), title.clone()));
                                if hits.len() >= 8 {
                                    break;
                                }
                            }
                        }
                    }
                }
                if !hits.is_empty() {
                    let mut menu = div()
                        .id("browser-suggest-menu")
                        .mx(px(8.))
                        .rounded(px(8.))
                        .border(px(0.5))
                        .border_color(th.line)
                        .bg(th.raised)
                        .flex()
                        .flex_col()
                        .py(px(4.));
                    for (six, (hit_url, hit_title)) in hits.into_iter().enumerate() {
                        let hit_owned = hit_url.clone();
                        let hit_label = if hit_title.is_empty() {
                            hit_url.clone()
                        } else {
                            hit_title.clone()
                        };
                        let hit_sub = if hit_title.is_empty() || hit_title == hit_url {
                            String::new()
                        } else {
                            hit_url.clone()
                        };
                        menu = menu.child(
                            div()
                                .id(("browser-suggest-item", six))
                                .px(px(10.))
                                .py(px(4.))
                                .cursor_pointer()
                                .hover(|d| d.bg(th.hover))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(th.text)
                                                .child(hit_label),
                                        )
                                        .when(!hit_sub.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(th.muted)
                                                    .child(hit_sub.clone()),
                                            )
                                        }),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        let input = this.browser_input.clone();
                                        let u = hit_owned.clone();
                                        input.update(cx, |state, cx| {
                                            state.set_value(&u, _w, cx);
                                        });
                                        this.browser_go(cx);
                                    }),
                                ),
                        );
                    }
                    suggest_el = Some(menu.into_any_element());
                }
            }
        }
        let banner_el: Option<AnyElement> = self.browser_error.as_ref().map(|e| {
            div()
                .mx(px(8.))
                .mt(px(8.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(6.))
                .border(px(0.5))
                .border_color(th.danger)
                .text_size(px(12.))
                .text_color(th.danger)
                .child(e.clone())
                .into_any_element()
        });
        let body: AnyElement = if self.browser_url.is_empty() {
            let loc = self.locale();
            let mut col = div()
                .flex_1()
                .px(px(16.))
                .py(px(16.))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(th.text)
                        .child(t(loc, "browser.empty.title")),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(loc, "browser.empty.lead")),
                );
            for key in ["browse", "read", "interact", "layout", "recall"] {
                let label_key = format!("browser.empty.{key}.label");
                let detail_key = format!("browser.empty.{key}.detail");
                col = col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(t(loc, &label_key)),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(t(loc, &detail_key)),
                        ),
                );
            }
            col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(t(loc, "browser.empty.footnote")),
            )
            .into_any_element()
        } else if let Some(wv) = self.browser_view.clone() {
            div().relative().flex_1().child(wv).into_any_element()
        } else {
            let text = match &self.browser_error {
                Some(e) => e.clone(),
                None => "正在初始化浏览器…".to_string(),
            };
            div()
                .flex_1()
                .px(px(16.))
                .py(px(16.))
                .text_size(px(13.))
                .text_color(th.muted)
                .child(text)
                .into_any_element()
        };
        let rename_el: Option<AnyElement> = if self.browser_rename_for.is_some() {
            let loc = self.locale();
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(8.))
                    .py(px(4.))
                    .border_b(px(0.5))
                    .border_color(th.line)
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(t(loc, "browser.tabMenu.tabName")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(
                                Textarea::new(&self.browser_rename_input)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            ),
                    )
                    .child(
                        div()
                            .id("browser-tab-rename-ok")
                            .w(px(24.))
                            .h(px(24.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .hover(|d| d.bg(th.hover))
                            .cursor_pointer()
                            .child("✓")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.browser_commit_tab_rename(cx);
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("browser-tab-rename-cancel")
                            .w(px(24.))
                            .h(px(24.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .hover(|d| d.bg(th.hover))
                            .cursor_pointer()
                            .child("✕")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.browser_rename_for = None;
                                    cx.notify();
                                }),
                            ),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        let find_el: Option<AnyElement> = if self.browser_find_open {
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(8.))
                    .py(px(6.))
                    .border_b(px(0.5))
                    .border_color(th.line)
                    .child(
                        div()
                            .flex_1()
                            .rounded(px(6.))
                            .border(px(0.5))
                            .border_color(th.line_strong)
                            .px(px(8.))
                            .py(px(4.))
                            .child(
                                Textarea::new(&self.browser_find_input)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            ),
                    )
                    .child(
                        div()
                            .id("browser-find-prev")
                            .w(px(28.))
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(th.hover))
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .child("↑")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.browser_run_find_query(false, true, cx);
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("browser-find-next")
                            .w(px(28.))
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(th.hover))
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .child("↓")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.browser_run_find_query(true, true, cx);
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("browser-find-close")
                            .w(px(28.))
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(th.hover))
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .child("✕")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.browser_find_open = false;
                                    this.browser_stop_find(cx);
                                    cx.notify();
                                }),
                            ),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(tabs_row)
            .child(header)
            .when(find_el.is_some(), |d| {
                d.child(find_el.unwrap_or_else(|| div().into_any_element()))
            })
            .when(rename_el.is_some(), |d| {
                d.child(rename_el.unwrap_or_else(|| div().into_any_element()))
            })
            .when(banner_el.is_some(), |d| {
                d.child(banner_el.unwrap_or_else(|| div().into_any_element()))
            })
            .when(suggest_el.is_some(), |d| {
                d.child(suggest_el.unwrap_or_else(|| div().into_any_element()))
            })
            .child(body)
            .into_any_element()
    }
}
