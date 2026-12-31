//! Desktop methods ported from renderer/components/browser/PanelBrowserTab.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use crate::apps::desktop::src::renderer::components::browser::BrowserViewportResize::browser_viewport_resize_el;
use crate::apps::desktop::src::renderer::components::browser::BrowserControlSurface::browser_control_surface_el_sized;

fn browser_viewport_controls_visible(visible: bool, overlay: bool, context: bool, dialog: bool, controlled: bool) -> bool {
    visible && !overlay && !context && !dialog && !controlled
}

fn browser_tab_context_action_allowed(menu: Option<usize>, target: usize, count: usize) -> bool {
    menu == Some(target) && target < count
}

impl Desktop {
    fn browser_viewport_interactive(&self) -> bool {
        let tab = self.browser_tabs.get(self.browser_active_tab);
        browser_viewport_controls_visible(
            self.panel_open && self.panel_page == PanelPage::Browser && tab.is_some(),
            browser_overlay_current().is_some(), self.browser_ctx_menu.is_some() || self.browser_rename_for.is_some(),
            tab.is_some_and(|tab| self.browser_dialogs.iter().any(|dialog| dialog.tab_id == tab.id)),
            self.browser_control.state.surface.is_some(),
        )
    }

    pub fn browser_sync_active(&mut self) {
        if let Some(tab) = self.browser_tabs.get(self.browser_active_tab) {
            self.browser_view = tab.view.clone();
            self.browser_url = tab.url.clone();
        }
    }

    pub fn browser_display_address(&self) -> String {
        self.browser_tabs.get(self.browser_active_tab).and_then(|tab| crate::apps::desktop::src::main::browser::native_local_pages::display_local_page_url(&tab.id, &tab.url)).unwrap_or_else(|| self.browser_url.clone())
    }

    pub fn browser_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.browser_new_tab_at(None, window, cx);
    }

    pub fn browser_new_tab_at(&mut self, after: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.browser_ctx_menu = None;
        self.browser_rename_for = None;
        let tab_id = format!("tab-{}", self.browser_next_tab_seq);
        self.browser_next_tab_seq += 1;
        match build_browser_webview(&tab_id, window, cx) {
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
                    device: None,
                    emulate_focus: false,
                    controlled: None,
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
        match build_browser_webview(&tab_id, window, cx) {
            Ok(wv) => {
                let url = match crate::apps::desktop::src::main::browser::native_local_pages::clone_local_page(&source.id, &source.url, &tab_id) {
                    Ok(Some(url)) => url,
                    Ok(None) => source.url.clone(),
                    Err(error) => { browser_live_forget(&tab_id); self.browser_error = Some(error); cx.notify(); return; }
                };
                let view = Some(cx.new(|_| wv));
                let src_payload = crate::apps::desktop::src::renderer::lib::browserTabClone::BrowserTabPayload {
                    browser_id: source.id.clone(),
                    title: source.title_cache.clone(),
                    custom_title: (!source.custom_title.is_empty()).then(|| source.custom_title.clone()),
                    favicon: source.favicon.clone(),
                };
                let cloned_payload = Self::clone_browser_tab_info(
                    &src_payload,
                    &tab_id,
                    Some(&source.title_cache),
                    source.favicon.as_deref(),
                );
                self.browser_tabs.insert(ix + 1, BrowserTabState {
                    view: view.clone(),
                    url: url.clone(),
                    id: cloned_payload.browser_id,
                    generation: source.generation,
                    title_cache: cloned_payload.title,
                    custom_title: cloned_payload.custom_title.unwrap_or_default(),
                    favicon: cloned_payload.favicon,
                    loading: false,
                    muted: source.muted,
                    zoom_factor: source.zoom_factor,
                    device: source.device.clone(),
                    emulate_focus: source.emulate_focus,
                    controlled: None,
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
        let removed: Vec<String> = self
            .browser_tabs
            .iter()
            .filter(|tab| tab.id != keep.id)
            .map(|tab| tab.id.clone())
            .collect();
        for tab in self.browser_tabs.iter() {
            if tab.id != keep.id {
                browser_live_forget(&tab.id);
            }
        }
        self.browser_tabs = vec![keep];
        self.browser_control_forget_tabs(&removed, cx);
        self.browser_active_tab = 0;
        self.browser_sync_active();
        self.panel_sync_browser_tab_id();
        let u = self.browser_display_address();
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
        let removed: Vec<String> = self
            .browser_tabs
            .iter()
            .skip(ix + 1)
            .map(|tab| tab.id.clone())
            .collect();
        for tab in self.browser_tabs.iter().skip(ix + 1) {
            browser_live_forget(&tab.id);
        }
        self.browser_tabs.truncate(ix + 1);
        self.browser_control_forget_tabs(&removed, cx);
        if self.browser_active_tab > ix {
            self.browser_active_tab = ix;
        }
        self.browser_sync_active();
        self.panel_sync_browser_tab_id();
        let u = self.browser_display_address();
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
        let (live_url, live_title, live_loading, live_favicon, stale_favicon) = {
            let shared = browser_live_state();
            match shared.lock() {
                Ok(map) => match map.get(&tab.id) {
                    Some(entry) => (entry.url.clone(), entry.title.clone(), entry.loading, entry.favicon.clone(), entry.favicon_url != tab.url),
                    None => (String::new(), String::new(), false, None, false),
                },
                Err(_) => (String::new(), String::new(), false, None, false),
            }
        };
        if let Some(current) = self.browser_tabs.get_mut(ix) {
            if !live_url.is_empty() { current.url = live_url; }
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
                    if crate::apps::desktop::src::main::browser::browser_control_preload::valid_surface(&Value::Null) {
                        let link_script = crate::apps::desktop::src::main::browser::browser_link_click_script::browser_link_click_tracking_script();
                        let _ = wv.raw().evaluate_script_with_callback(&link_script, |_| {});
                    }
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
        if !browser_tab_context_action_allowed(self.browser_ctx_menu, ix, self.browser_tabs.len()) {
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
                let tab = &self.browser_tabs[ix];
                let url = crate::apps::desktop::src::main::browser::native_local_pages::display_local_page_url(&tab.id, &tab.url).unwrap_or_else(|| tab.url.clone());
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
                let muted = action == "mute";
                let result = self.browser_tabs[ix].view.as_ref().ok_or_else(|| "Browser view is unavailable".to_string())
                    .and_then(|view| crate::apps::desktop::src::main::browser::native_audio::set_native_browser_muted(view.read(cx).raw(), muted));
                match result {
                    Ok(()) => { self.browser_tabs[ix].muted = muted; self.browser_error = None; }
                    Err(error) => self.browser_error = Some(error),
                }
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
            let u = self.browser_display_address();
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
            if closed.controlled.is_some() {
                self.browser_control_clear_tab_control(&closed_id, cx);
            }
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
        let u = self.browser_display_address();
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
        self.browser_navigate_address(&raw, cx);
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
        if let Some(tab) = self.browser_tabs.get(self.browser_active_tab) { native_download_attribute_user(&tab.id); }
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
        self.browser_control_refresh_surface();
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
        if let Some(pending) = self.browser_input_pending_value.take() {
            let input = self.browser_input.clone();
            input.update(cx, |state, cx| state.set_value(&pending, window, cx));
        }
        if let Some((w, h)) = self.browser_device_dims_pending.take() {
            let width_input = self.browser_device_width_in.clone();
            let height_input = self.browser_device_height_in.clone();
            width_input.update(cx, |state, cx| state.set_value(&w, window, cx));
            height_input.update(cx, |state, cx| state.set_value(&h, window, cx));
        }
        for live_ix in 0..self.browser_tabs.len() {
            self.browser_apply_live(live_ix, cx);
        }
        if self
            .browser_tabs
            .get(self.browser_active_tab)
            .and_then(|tab| tab.device.as_ref())
            .is_none()
        {
            if let Some(wv) = self.browser_view.clone() {
                let b = wv.read(cx).bounds();
                let w = f32::from(b.size.width) as f64;
                let h = f32::from(b.size.height) as f64;
                if w > 1.0 && h > 1.0 {
                    self.browser_host_bounds = (w, h);
                }
            }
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
        let mut nav_state = crate::apps::desktop::src::renderer::components::window::HistoryNavButtons::HistoryNavState::default();
        nav_state.sync(can_back, can_fwd);
        if browser_overlay_current().is_some() { self.browser_ctx_menu = None; }
        let viewport_interactive = self.browser_viewport_interactive();
        if !viewport_interactive {
            self.browser_vp_dragging = false;
            self.browser_vp_drag_origin = None;
        }
        let nav_btn = |id: &'static str, label: &'static str, back: bool, cx: &mut Context<Self>| {
            let enabled = nav_state.can_navigate(if back { "back" } else { "forward" });
            div()
                .id(id)
                .w(px(28.))
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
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
            .border_b(px(1.))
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
                    .rounded(px(7.))
                    .cursor_pointer()
                    .max_w(px(180.))
                    .when(active, |d| d.bg(th.accent_soft))
                    .when_some(tab.favicon.clone(), |d, src| {
                        let cache = crate::packages::app_core::src::lib::favicon_ink::FaviconInkCache::new();
                        let state = crate::packages::app_ui::src::components::ui::Favicon::FaviconState::new(&src, &cache);
                        d.child(
                            crate::packages::app_ui::src::components::ui::Favicon::Props { src }
                                .favicon_el(&state),
                        )
                    })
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
                            cx.stop_propagation();
                            this.browser_overlay_close("replaced", cx);
                            this.browser_ctx_menu = Some(tix);
                            this.browser_rename_for = None;
                            this.browser_vp_dragging = false;
                            this.browser_vp_drag_origin = None;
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
                .rounded(px(7.))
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
                    .role(Role::Menu)
                    .on_mouse_up_out(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        if this.browser_ctx_menu == Some(menu_ix) { this.browser_ctx_menu = None; cx.notify(); }
                    }))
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
                    .rounded(px(12.))
                    .bg(th.bg)
                    .border(px(1.))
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
                                    .rounded(px(7.))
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
        let site_info_btn = self.browser_site_info_button_el(th, cx);
        let download_btn = self.browser_download_button_el(th, cx);
        let annotation_picking = self.browser_annotation_picking.is_some();
        let annotation_btn = div()
            .id("browser-annotation-button")
            .w(px(28.))
            .h(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|d| d.bg(th.hover))
            .when(annotation_picking, |d| d.bg(th.accent_soft))
            .text_size(px(13.))
            .text_color(if annotation_picking { th.accent } else { th.muted })
            .child("⌖")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    if this.browser_annotation_picking.is_some() {
                        this.browser_cancel_annotation_pick(cx);
                    } else {
                        this.browser_begin_annotation_pick(cx);
                    }
                }),
            );
        let device_toolbar_el = self.browser_device_toolbar_el(th, cx);
        let device_for_body = self
            .browser_tabs
            .get(self.browser_active_tab)
            .and_then(|tab| tab.device.clone());
        let mut device_resize_el = device_for_body
            .as_ref()
            .filter(|device| viewport_interactive && device.profile_id == "responsive")
            .map(|device| browser_viewport_resize_el(self, th, device, cx));
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .px(px(8.))
            .py(px(8.))
            .border_b(px(1.))
            .border_color(th.line)
            .child(nav_btn("browser-back", "‹", true, cx))
            .child(nav_btn("browser-forward", "›", false, cx))
            .child(
                div()
                    .id("browser-reload")
                    .w(px(28.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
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
                    .id("browser-address-bar")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .flex_1()
                    .min_w_0()
                    .rounded(px(8.))
                    .border(px(1.))
                    .border_color(th.line_strong)
                    .bg(th.surface)
                    .px(px(6.))
                    .py(px(2.))
                    .child(site_info_btn)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _w, cx| {
                                let key = ev.keystroke.key.to_ascii_lowercase();
                                if key == "arrowdown" || key == "arrowup" {
                                    let step = if key == "arrowdown" { 1 } else { -1 };
                                    if this.browser_address_navigate_selection(step, cx) {
                                        cx.stop_propagation();
                                    }
                                } else if key == "escape" {
                                    this.browser_address_escape(cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .child(
                                Textarea::new(&self.browser_input)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            ),
                    ),
            )
            .child(
                div()
                    .id("browser-go")
                    .h(px(28.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(7.))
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
            .when(download_btn.is_some(), |row| {
                row.child(download_btn.unwrap_or_else(|| div().into_any_element()))
            })
            .child(
                div()
                    .id("browser-open-external")
                    .w(px(28.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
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
            .child(annotation_btn)
            .child(
                div()
                    .id("browser-menu-button")
                    .w(px(28.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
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
        let suggest_el: Option<AnyElement> = {
            let focused = self
                .browser_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window);
            let query_now = self.browser_input.read(cx).value().to_string();
            if focused && !query_now.trim().is_empty() {
                self.browser_address_suggestion_el(th, cx, 360.0)
            } else {
                None
            }
        };
        let banner_el: Option<AnyElement> = self.browser_error.as_ref().map(|e| {
            div()
                .mx(px(8.))
                .mt(px(8.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(8.))
                .border(px(1.))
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
            if let Some(device) = device_for_body.clone() {
                let fw = ((device.width as f32) * (device.display_scale as f32)).max(80.0);
                let fh = ((device.height as f32) * (device.display_scale as f32)).max(80.0);
                let bg_color = if self.browser_device_background == "auto" {
                    th.bg
                } else {
                    let value = self.browser_device_background.trim_start_matches('#');
                    u32::from_str_radix(value, 16)
                        .ok()
                        .map(|rgb_value| Hsla::from(rgb(rgb_value)))
                        .unwrap_or(th.bg)
                };
                let frame = div()
                    .id("browser-device-frame")
                    .relative()
                    .w(px(fw))
                    .h(px(fh))
                    .overflow_hidden()
                    .border(px(1.))
                    .border_color(th.line)
                    .bg(th.bg)
                    .child(wv)
                    .into_any_element();
                let mut area = div()
                    .id("browser-device-area")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .bg(bg_color)
                    .child(frame);
                if let Some(resize) = device_resize_el.take() {
                    area = area.child(resize);
                }
                area.into_any_element()
            } else {
                div().relative().flex_1().child(wv).into_any_element()
            }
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
                    .border_b(px(1.))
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
                            .rounded(px(7.))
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
                            .rounded(px(7.))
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
        let find_result = self.browser_tabs.get(self.browser_active_tab).and_then(|tab| native_browser_find_result(&tab.id));
        let find_label = find_result.as_ref().map(|result| {
            if result.pending { "…".to_string() }
            else if result.error.is_some() { "!".to_string() }
            else { result.count.map(|count| format!("{}/{}", if count > 0 { result.index.max(0) } else { 0 }, count)).unwrap_or_default() }
        }).unwrap_or_default();
        let find_el: Option<AnyElement> = if self.browser_find_open {
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(8.))
                    .py(px(6.))
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(
                        div()
                            .flex_1()
                            .rounded(px(8.))
                            .border(px(1.))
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
                    .child(div().id("browser-find-count").text_size(px(11.)).text_color(th.muted).child(find_label))
                    .child(
                        div()
                            .id("browser-find-prev")
                            .w(px(28.))
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.))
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
                            .rounded(px(7.))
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
                            .rounded(px(7.))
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
            .id("panel-browser-page")
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let key = ev.keystroke.key.to_ascii_lowercase();
                if key == "escape" && this.browser_ctx_menu.is_some() {
                    this.browser_ctx_menu = None;
                } else if key == "escape" && this.browser_find_open {
                    this.browser_find_open = false;
                    this.browser_stop_find(cx);
                } else if key == "f" && (ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform)
                    && this.browser_viewport_interactive() {
                    this.browser_find_open = true;
                    this.browser_run_find_query(true, false, cx);
                    let input = this.browser_find_input.clone();
                    input.update(cx, |state, cx| state.focus(window, cx));
                } else { return; }
                cx.stop_propagation();
                cx.notify();
            }))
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
            .when(device_toolbar_el.is_some(), |d| {
                d.child(device_toolbar_el.unwrap_or_else(|| div().into_any_element()))
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .justify_center()
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                        if !this.browser_viewport_interactive() {
                            this.browser_vp_dragging = false;
                            this.browser_vp_drag_origin = None;
                            return;
                        }
                        if let Some((start_x, start_w)) = this.browser_vp_drag_origin {
                            let dx = f32::from(ev.position.x) - start_x;
                            let next_w = (start_w + dx).clamp(360.0, 1920.0);
                            this.browser_vp_width = Some(next_w);
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            if this.browser_vp_dragging {
                                this.browser_vp_dragging = false;
                                this.browser_vp_drag_origin = None;
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        if this.browser_vp_dragging {
                            this.browser_vp_dragging = false;
                            this.browser_vp_drag_origin = None;
                            cx.notify();
                        }
                    }))
                    .child({
                        let mut inner = div()
                            .relative()
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(body)
                            .when(self.browser_control.state.surface.is_some(), |d| {
                                d.child(browser_control_surface_el_sized(
                                    th,
                                    &self.browser_control.state,
                                    self.browser_host_bounds,
                                ))
                            });
                        if let Some(vw) = self.browser_vp_width {
                            inner = inner.w(px(vw)).flex_none().border_x_1().border_color(th.line);
                        } else {
                            inner = inner.flex_1().min_w_0();
                        }
                        inner
                    })
                    .when(viewport_interactive, |area| area.child(
                        div()
                            .id("browser-vp-drag")
                            .w(px(6.))
                            .h_full()
                            .flex_none()
                            .cursor_col_resize()
                            .bg(if self.browser_vp_dragging { th.accent } else { hsla(0.0, 0.0, 0.0, 0.0) })
                            .hover(|d| d.bg(th.accent_soft))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                                    cx.stop_propagation();
                                    if !this.browser_viewport_interactive() { return; }
                                    if ev.click_count >= 2 {
                                        this.browser_vp_width = None;
                                        this.browser_vp_dragging = false;
                                        this.browser_vp_drag_origin = None;
                                    } else {
                                        let cur_w = this.browser_vp_width.unwrap_or(this.browser_host_bounds.0 as f32);
                                        this.browser_vp_dragging = true;
                                        this.browser_vp_drag_origin = Some((f32::from(ev.position.x), cur_w));
                                    }
                                    cx.notify();
                                }),
                            ),
                    ))
                    .when_some(self.browser_vp_width.filter(|_| viewport_interactive), |d, vw| {
                        d.child(
                            div()
                                .id("browser-vp-label")
                                .absolute()
                                .top(px(6.))
                                .right(px(12.))
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(5.))
                                .bg(th.bg)
                                .border_1()
                                .border_color(th.line)
                                .cursor_pointer()
                                .text_size(px(10.))
                                .text_color(th.muted)
                                .child(format!("{}px ×", vw.round() as i32))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _w, cx| {
                                        cx.stop_propagation();
                                        this.browser_vp_width = None;
                                        cx.notify();
                                    }),
                                ),
                        )
                    }),
            )
            .into_any_element()
    }

    pub fn clone_browser_tab_info(
        source: &crate::apps::desktop::src::renderer::lib::browserTabClone::BrowserTabPayload,
        browser_id: &str,
        title: Option<&str>,
        favicon: Option<&str>,
    ) -> crate::apps::desktop::src::renderer::lib::browserTabClone::BrowserTabPayload {
        crate::apps::desktop::src::renderer::lib::browserTabClone::cloned_browser_tab_payload(
            source,
            browser_id,
            title,
            favicon,
        )
    }

    pub fn query_browser_live_view(
        panel: &dyn crate::apps::desktop::src::renderer::lib::browserLiveView::LivePanel,
        active_session_id: Option<&str>,
        session_id: &str,
    ) -> Option<crate::apps::desktop::src::renderer::lib::browserLiveView::BrowserLiveViewState> {
        crate::apps::desktop::src::renderer::lib::browserLiveView::browser_live_view_state(
            panel,
            active_session_id,
            session_id,
        )
    }

    pub fn reveal_browser_tab(
        panel: &mut dyn crate::apps::desktop::src::renderer::lib::browserTabVisibility::BrowserPanel,
        session_id: &str,
        viewed_session_id: Option<&str>,
        tab_id: Option<&str>,
    ) -> Result<(), String> {
        crate::apps::desktop::src::renderer::lib::browserTabVisibility::show_browser_tab(
            panel,
            session_id,
            viewed_session_id,
            tab_id,
        )
    }
}

#[cfg(test)]
mod browser_panel_wiring_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn browser_viewport_controls_require_visible_unoccluded_uncontrolled_panel() {
        assert!(browser_viewport_controls_visible(true, false, false, false, false));
        for flags in [
            (false, false, false, false, false), (true, true, false, false, false),
            (true, false, true, false, false), (true, false, false, true, false),
            (true, false, false, false, true),
        ] {
            assert!(!browser_viewport_controls_visible(flags.0, flags.1, flags.2, flags.3, flags.4));
        }
        assert!(browser_viewport_controls_visible(true, false, false, false, false));
    }

    #[core::prelude::v1::test]
    fn browser_tab_context_actions_require_current_open_target() {
        assert!(browser_tab_context_action_allowed(Some(1), 1, 3));
        assert!(!browser_tab_context_action_allowed(None, 1, 3));
        assert!(!browser_tab_context_action_allowed(Some(2), 1, 3));
        assert!(!browser_tab_context_action_allowed(Some(3), 3, 3));
    }
}

pub trait PanelBrowserTabHost {
    fn browser_id(&self) -> String;
    fn active(&self) -> bool;
    fn occluded(&self) -> bool;
    fn document_visible(&self) -> bool;
    fn bridge_available(&self) -> bool;
    fn bridge_navigate(&mut self, browser_id: &str, url: &str) -> Result<Value, String>;
    fn bridge_back(&mut self, browser_id: &str) -> Result<Value, String>;
    fn bridge_forward(&mut self, browser_id: &str) -> Result<Value, String>;
    fn bridge_reload(&mut self, browser_id: &str) -> Result<Value, String>;
    fn bridge_set_focus_emulation(&mut self, browser_id: &str, enabled: bool) -> Result<Value, String>;
    fn bridge_print(&mut self, browser_id: &str) -> Result<(), String>;
    fn bridge_zoom(&mut self, browser_id: &str, direction: &str) -> Result<Value, String>;
    fn bridge_set_device_mode(&mut self, browser_id: &str, request: &Value) -> Result<Value, String>;
    fn bridge_capture_screenshot(&mut self, browser_id: &str) -> Result<(), String>;
    fn bridge_clear_data(&mut self, browser_id: &str) -> Result<Value, String>;
    fn bridge_open_external(&mut self, browser_id: &str) -> Result<(), String>;
    fn bridge_find(&mut self, browser_id: &str, query: &str, forward: bool, find_next: bool) -> Result<(), String>;
    fn bridge_stop_find(&mut self, browser_id: &str) -> Result<(), String>;
    fn bridge_set_bounds(&mut self, browser_id: &str, bounds: &Value);
    fn bridge_set_occluded(&mut self, browser_id: &str, occluded: bool);
    fn bridge_set_visible(&mut self, browser_id: &str, visible: bool);
    fn bridge_focus_chrome(&mut self);
    fn viewport_bounds_raw(&self) -> Option<Value>;
    fn set_see_through(&mut self, browser_id: &str, bounds: Option<&Value>);
    fn emit_state_change(&mut self, state: &Value);
    fn emit_title_change(&mut self, title: &str);
    fn emit_favicon_change(&mut self, favicon: Option<&str>);
    fn emit_loading_change(&mut self, loading: bool);
    fn emit_open_settings(&mut self, section: &str);
    fn toggle_overlay_menu(&mut self);
    fn refresh_overlay_menu(&mut self);
    fn confirm_clear_data(&mut self) -> bool;
    fn is_picking_annotation(&self, browser_id: &str) -> bool;
    fn begin_pick_annotation(&mut self, browser_id: &str);
    fn cancel_pick_annotation(&mut self, browser_id: &str);
    fn focus_find_input(&mut self);
    fn focus_address_input(&mut self);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopPanelBrowserTabHost {
    pub browser_id: String,
    pub active: bool,
    pub occluded: bool,
    pub document_visible: bool,
    pub picking: bool,
    pub find_focused: bool,
    pub address_focused: bool,
    pub last_title: Option<String>,
    pub last_loading: bool,
}

impl PanelBrowserTabHost for DesktopPanelBrowserTabHost {
    fn browser_id(&self) -> String { self.browser_id.clone() }
    fn active(&self) -> bool { self.active }
    fn occluded(&self) -> bool { self.occluded }
    fn document_visible(&self) -> bool { self.document_visible }
    fn bridge_available(&self) -> bool { false }
    fn bridge_navigate(&mut self, _browser_id: &str, _url: &str) -> Result<Value, String> {
        Err("browser bridge unavailable".to_string())
    }
    fn bridge_back(&mut self, _browser_id: &str) -> Result<Value, String> { Err("browser bridge unavailable".to_string()) }
    fn bridge_forward(&mut self, _browser_id: &str) -> Result<Value, String> { Err("browser bridge unavailable".to_string()) }
    fn bridge_reload(&mut self, _browser_id: &str) -> Result<Value, String> { Err("browser bridge unavailable".to_string()) }
    fn bridge_set_focus_emulation(&mut self, _browser_id: &str, _enabled: bool) -> Result<Value, String> {
        Err("browser bridge unavailable".to_string())
    }
    fn bridge_print(&mut self, _browser_id: &str) -> Result<(), String> { Err("browser bridge unavailable".to_string()) }
    fn bridge_zoom(&mut self, _browser_id: &str, _direction: &str) -> Result<Value, String> {
        Err("browser bridge unavailable".to_string())
    }
    fn bridge_set_device_mode(&mut self, _browser_id: &str, _request: &Value) -> Result<Value, String> {
        Err("browser bridge unavailable".to_string())
    }
    fn bridge_capture_screenshot(&mut self, _browser_id: &str) -> Result<(), String> {
        Err("browser bridge unavailable".to_string())
    }
    fn bridge_clear_data(&mut self, _browser_id: &str) -> Result<Value, String> {
        Err("browser bridge unavailable".to_string())
    }
    fn bridge_open_external(&mut self, _browser_id: &str) -> Result<(), String> {
        Err("browser bridge unavailable".to_string())
    }
    fn bridge_find(&mut self, _browser_id: &str, _query: &str, _forward: bool, _find_next: bool) -> Result<(), String> {
        Err("browser bridge unavailable".to_string())
    }
    fn bridge_stop_find(&mut self, _browser_id: &str) -> Result<(), String> { Ok(()) }
    fn bridge_set_bounds(&mut self, _browser_id: &str, _bounds: &Value) {}
    fn bridge_set_occluded(&mut self, _browser_id: &str, occluded: bool) { self.occluded = occluded; }
    fn bridge_set_visible(&mut self, _browser_id: &str, visible: bool) { self.document_visible = visible; }
    fn bridge_focus_chrome(&mut self) {}
    fn viewport_bounds_raw(&self) -> Option<Value> { None }
    fn set_see_through(&mut self, _browser_id: &str, _bounds: Option<&Value>) {}
    fn emit_state_change(&mut self, _state: &Value) {}
    fn emit_title_change(&mut self, title: &str) { self.last_title = Some(title.to_string()); }
    fn emit_favicon_change(&mut self, _favicon: Option<&str>) {}
    fn emit_loading_change(&mut self, loading: bool) { self.last_loading = loading; }
    fn emit_open_settings(&mut self, _section: &str) {}
    fn toggle_overlay_menu(&mut self) {}
    fn refresh_overlay_menu(&mut self) {}
    fn confirm_clear_data(&mut self) -> bool { false }
    fn is_picking_annotation(&self, _browser_id: &str) -> bool { self.picking }
    fn begin_pick_annotation(&mut self, _browser_id: &str) { self.picking = true; }
    fn cancel_pick_annotation(&mut self, _browser_id: &str) { self.picking = false; }
    fn focus_find_input(&mut self) { self.find_focused = true; }
    fn focus_address_input(&mut self) { self.address_focused = true; }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelBrowserTabState {
    pub state: Value,
    pub address: String,
    pub address_focused: bool,
    pub local_error: Option<String>,
    pub device_background: String,
    pub occlusion_sent: bool,
    pub pending_lowers: usize,
    pub unmounted: bool,
    pub find_open: bool,
    pub find_query: String,
    pub bounds_scheduled: bool,
}

impl PanelBrowserTabState {
    pub fn set_device_background(&mut self, value: &str) {
        let valid = value == "auto"
            || (value.len() == 7
                && value.starts_with('#')
                && value[1..].chars().all(|c| c.is_ascii_hexdigit()));
        if valid {
            self.device_background = value.to_string();
        }
    }

    pub fn adopt_state(&mut self, host: &mut dyn PanelBrowserTabHost, next: Value) {
        host.emit_state_change(&next);
        self.state = next.clone();
        self.sync_see_through(host);
        self.local_error = None;
        let url = next.get("url").and_then(Value::as_str).unwrap_or("");
        if !self.address_focused {
            self.address = url.to_string();
        }
        host.emit_title_change(next.get("title").and_then(Value::as_str).unwrap_or(""));
        host.emit_favicon_change(next.get("favicon").and_then(Value::as_str));
        host.emit_loading_change(next.get("loading").and_then(Value::as_bool).unwrap_or(false));
    }

    pub fn page_shown(&self, host: &dyn PanelBrowserTabHost) -> bool {
        host.active() && host.document_visible()
    }

    pub fn viewport_bounds(&self, host: &dyn PanelBrowserTabHost) -> Option<Value> {
        host.viewport_bounds_raw()
    }

    pub fn sync_see_through(&self, host: &mut dyn PanelBrowserTabHost) {
        let bid = host.browser_id();
        let bounds = self.viewport_bounds(host);
        let renderable = self.state.get("renderable").and_then(Value::as_bool) == Some(true);
        let has_err = self.state.get("error").is_some_and(|e| !e.is_null());
        if self.unmounted
            || !host.bridge_available()
            || bounds.is_none()
            || !self.page_shown(host)
            || !renderable
            || has_err
        {
            if self.unmounted || self.pending_lowers == 0 {
                host.set_see_through(&bid, None);
            }
            return;
        }
        host.set_see_through(&bid, bounds.as_ref());
    }

    pub fn sync_bounds_now(&mut self, host: &mut dyn PanelBrowserTabHost) {
        if !host.bridge_available() {
            return;
        }
        self.bounds_scheduled = false;
        self.sync_see_through(host);
        if let Some(bounds) = self.viewport_bounds(host) {
            let bid = host.browser_id();
            host.bridge_set_bounds(&bid, &bounds);
        }
    }

    pub fn report_bounds(&mut self, host: &mut dyn PanelBrowserTabHost) {
        self.bounds_scheduled = true;
        self.sync_bounds_now(host);
    }

    pub fn set_occluded(&mut self, host: &mut dyn PanelBrowserTabHost, occluded: bool) {
        if !host.bridge_available() || self.occlusion_sent == occluded {
            return;
        }
        self.occlusion_sent = occluded;
        let bid = host.browser_id();
        host.bridge_set_occluded(&bid, occluded);
        if !occluded {
            self.sync_see_through(host);
        }
    }

    pub fn sync_visibility(&mut self, host: &mut dyn PanelBrowserTabHost) {
        if !host.bridge_available() {
            return;
        }
        let bid = host.browser_id();
        let shown = self.page_shown(host);
        host.bridge_set_visible(&bid, shown);
        if !host.occluded() {
            self.set_occluded(host, false);
        }
        self.sync_see_through(host);
        if shown && host.occluded() {
            self.set_occluded(host, true);
        }
        if shown {
            self.report_bounds(host);
        }
    }

    pub fn report_local_error(&mut self, error: &str) {
        self.local_error = Some(error.to_string());
    }

    pub fn navigate(&mut self, host: &mut dyn PanelBrowserTabHost) {
        if !host.bridge_available() || self.address.trim().is_empty() {
            return;
        }
        self.local_error = None;
        let bid = host.browser_id();
        match host.bridge_navigate(&bid, &self.address.clone()) {
            Ok(next) => self.adopt_state(host, next),
            Err(_) => self.report_local_error("browser.invalidAddress"),
        }
    }

    pub fn navigate_to(&mut self, host: &mut dyn PanelBrowserTabHost, url: &str) {
        self.address = url.to_string();
        self.navigate(host);
    }

    pub fn go_back(&mut self, host: &mut dyn PanelBrowserTabHost) {
        if !host.bridge_available() {
            return;
        }
        let bid = host.browser_id();
        if let Ok(next) = host.bridge_back(&bid) {
            self.adopt_state(host, next);
        }
    }

    pub fn go_forward(&mut self, host: &mut dyn PanelBrowserTabHost) {
        if !host.bridge_available() {
            return;
        }
        let bid = host.browser_id();
        if let Ok(next) = host.bridge_forward(&bid) {
            self.adopt_state(host, next);
        }
    }

    pub fn reload(&mut self, host: &mut dyn PanelBrowserTabHost) {
        if !host.bridge_available() {
            return;
        }
        let bid = host.browser_id();
        if let Ok(next) = host.bridge_reload(&bid) {
            self.adopt_state(host, next);
        }
    }

    pub fn retry(&mut self, host: &mut dyn PanelBrowserTabHost) {
        if let Some(url) = self.state.get("url").and_then(Value::as_str).filter(|u| !u.is_empty()) {
            self.address = url.to_string();
        }
        self.navigate(host);
    }

    pub fn run_find(&mut self, host: &mut dyn PanelBrowserTabHost, forward: bool, find_next: bool) {
        if !host.bridge_available() || self.find_query.is_empty() {
            return;
        }
        let bid = host.browser_id();
        let _ = host.bridge_find(&bid, &self.find_query, forward, find_next);
    }

    pub fn close_find(&mut self, host: &mut dyn PanelBrowserTabHost) {
        self.find_open = false;
        let bid = host.browser_id();
        if let Err(err) = host.bridge_stop_find(&bid) {
            self.report_local_error(&err);
        }
    }

    pub fn update_device_mode(&mut self, host: &mut dyn PanelBrowserTabHost, request: &Value) {
        if !host.bridge_available() {
            return;
        }
        let bid = host.browser_id();
        if let Ok(next) = host.bridge_set_device_mode(&bid, request) {
            self.adopt_state(host, next);
        }
    }

    pub fn request_clear_data(&mut self, host: &mut dyn PanelBrowserTabHost) {
        if !host.bridge_available() || !host.confirm_clear_data() {
            return;
        }
        let bid = host.browser_id();
        if let Ok(next) = host.bridge_clear_data(&bid) {
            self.adopt_state(host, next);
            self.address.clear();
        }
    }

    pub fn run_browser_menu_action(&mut self, host: &mut dyn PanelBrowserTabHost, item_id: &str) {
        if !host.bridge_available() {
            return;
        }
        let bid = host.browser_id();
        match item_id {
            "emulate-focus" => {
                let current = self.state.get("emulateFocus").and_then(Value::as_bool).unwrap_or(false);
                if let Ok(next) = host.bridge_set_focus_emulation(&bid, !current) {
                    self.adopt_state(host, next);
                }
            }
            "find" => {
                self.find_open = true;
                host.focus_find_input();
                if !self.find_query.is_empty() {
                    self.run_find(host, true, false);
                }
            }
            "print" => {
                if let Err(err) = host.bridge_print(&bid) {
                    self.report_local_error(&err);
                }
            }
            "zoom-out" | "zoom-reset" | "zoom-in" => {
                let dir = item_id.strip_prefix("zoom-").unwrap_or("reset");
                if let Ok(next) = host.bridge_zoom(&bid, dir) {
                    self.adopt_state(host, next);
                    host.refresh_overlay_menu();
                }
            }
            "device-mode" => {
                let has_device = self.state.get("device").is_some_and(|d| !d.is_null());
                let req = if has_device {
                    json!({ "enabled": false })
                } else {
                    json!({
                        "enabled": true,
                        "profileId": "responsive",
                        "orientation": "portrait",
                        "width": 393,
                        "height": 852,
                        "scaleMode": "fit"
                    })
                };
                self.update_device_mode(host, &req);
            }
            "screenshot" => {
                let _ = host.bridge_capture_screenshot(&bid);
            }
            "clear-data" => self.request_clear_data(host),
            "downloads" | "history" | "settings" => host.emit_open_settings(item_id),
            _ => {}
        }
    }

    pub fn open_in_default_browser(&mut self, host: &mut dyn PanelBrowserTabHost) {
        let url = self.state.get("url").and_then(Value::as_str).unwrap_or("");
        let lower = url.to_ascii_lowercase();
        if !host.bridge_available() || (!lower.starts_with("http://") && !lower.starts_with("https://")) {
            return;
        }
        self.local_error = None;
        let bid = host.browser_id();
        if let Err(err) = host.bridge_open_external(&bid) {
            self.report_local_error(&err);
        }
    }

    pub fn toggle_annotation(&self, host: &mut dyn PanelBrowserTabHost) {
        let bid = host.browser_id();
        if host.is_picking_annotation(&bid) {
            host.cancel_pick_annotation(&bid);
        } else {
            host.begin_pick_annotation(&bid);
        }
    }

    pub fn toggle_browser_menu(&self, host: &mut dyn PanelBrowserTabHost) {
        host.toggle_overlay_menu();
    }

    pub fn on_address_focus(&mut self) {
        self.address_focused = true;
    }

    pub fn on_address_blur(&mut self) {
        self.address_focused = false;
        if let Some(url) = self.state.get("url").and_then(Value::as_str).filter(|u| !u.is_empty()) {
            self.address = url.to_string();
        }
    }

    pub fn focus_address(&self, host: &mut dyn PanelBrowserTabHost) {
        host.bridge_focus_chrome();
        if host.active() && !host.occluded() {
            host.focus_address_input();
        }
    }
}
