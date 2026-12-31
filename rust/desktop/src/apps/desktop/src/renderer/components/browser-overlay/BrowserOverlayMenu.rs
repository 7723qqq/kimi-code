//! Desktop methods ported from renderer/components/browser-overlay/BrowserOverlayMenu.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::apps::desktop::src::renderer::components::browser::BrowserDeviceToolbar::browser_t;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn browser_overlay_close(&mut self, _reason: &str, cx: &mut Context<Self>) {
        self.browser_annotation_draft_base = None;
        if let Some(pending) = self.browser_annotation_discard_pending.take() {
            let _ = crate::apps::desktop::src::renderer::lib::browserOverlayDialog::handle_host_confirm_payload(
                json!({ "open": false, "requestId": pending.request_id }),
            );
        }
        if let Some((request_id, _)) = browser_overlay_current() {
            browser_overlay_clear(request_id);
        }
        if let Some(handle) = self.browser_overlay_handle.take() {
            let _ = handle.update(cx, |_, window, _cx| {
                window.remove_window();
            });
        }
        self.browser_overlay_was_active = false;
        self.browser_overlay_main_rect = None;
        if let Some(main) = self.browser_overlay_main_handle {
            let _ = main.update(cx, |_, window, _cx| {
                window.activate_window();
            });
        }
    }

    pub fn browser_overlay_refresh_window(&self, cx: &mut Context<Self>) {
        if let Some(handle) = self.browser_overlay_handle {
            let _ = handle.update(cx, |_, window, _cx| {
                window.refresh();
            });
        }
    }

    pub fn browser_overlay_show(
        &mut self,
        cfg: BrowserOverlayConfigData,
        bounds: (f32, f32, f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let replaced = matches!(
            browser_overlay_current(),
            Some((_, ref cur)) if cur.identity() != cfg.identity()
        );
        if replaced {
            self.browser_overlay_close("replaced", cx);
        }
        browser_overlay_set(cfg, self.theme_scheme.clone(), self.locale());
        if self.browser_overlay_handle.is_some() {
            self.browser_overlay_refresh_window(cx);
            return;
        }
        let (win_ox, win_oy) = match window.window_bounds() {
            gpui_kit::WindowBounds::Windowed(b)
            | gpui_kit::WindowBounds::Maximized(b)
            | gpui_kit::WindowBounds::Fullscreen(b) => {
                (f32::from(b.origin.x), f32::from(b.origin.y))
            }
        };
        let bw = bounds.2.max(1.0);
        let bh = bounds.3.max(1.0);
        let mut sx = win_ox + bounds.0;
        let mut sy = win_oy + bounds.1;
        let displays = cx.displays();
        let mut disp: Option<(f32, f32, f32, f32)> = None;
        for d in displays.iter() {
            let b = d.bounds();
            let db = (
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            );
            if sx >= db.0 && sy >= db.1 && sx < db.0 + db.2 && sy < db.1 + db.3 {
                disp = Some(db);
                break;
            }
        }
        if disp.is_none() {
            if let Some(d) = displays.first() {
                let b = d.bounds();
                disp = Some((
                    f32::from(b.origin.x),
                    f32::from(b.origin.y),
                    f32::from(b.size.width),
                    f32::from(b.size.height),
                ));
            }
        }
        if let Some((dx, dy, dw, dh)) = disp {
            sx = sx.clamp(dx, (dx + dw - bw).max(dx));
            sy = sy.clamp(dy, (dy + dh - bh).max(dy));
        }
        self.browser_overlay_main_handle = cx.active_window();
        self.browser_overlay_was_active = false;
        self.browser_overlay_main_rect = Some((
            win_ox,
            win_oy,
            f32::from(window.viewport_size().width),
            f32::from(window.viewport_size().height),
        ));
        let window_bounds = gpui_kit::WindowBounds::Windowed(Bounds::new(
            point(px(sx), px(sy)),
            size(px(bw), px(bh)),
        ));
        let task = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(window_bounds),
                titlebar: None,
                kind: WindowKind::PopUp,
                window_background: WindowBackgroundAppearance::Transparent,
                is_movable: false,
                is_resizable: false,
                focus: true,
                show: true,
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| BrowserOverlayView::new(window, cx)),
        );
        cx.spawn(async move |weak, acx| {
            match task.await {
                Ok((handle, _view)) => {
                    let _ = weak.update(acx, |this, _cx| {
                        this.browser_overlay_handle = Some(handle);
                    });
                }
                Err(_) => {
                    let _ = weak.update(acx, |this, cx| {
                        this.browser_overlay_close("replaced", cx);
                    });
                }
            }
        })
        .detach();
    }

    pub fn browser_overlay_open_menu(
        &mut self,
        m: BrowserOverlayMenuData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);
        let (card_w, card_h) = browser_overlay_menu_estimate(
            &m.items,
            m.width,
            m.auto_width,
            m.max_height,
            vw,
            vh,
        );
        let measured = crate::apps::desktop::src::renderer::lib::browserOverlaySize::measure_browser_overlay_card(
            None,
            card_w as f64,
            None,
            card_h as f64,
        );
        let (card_w, card_h) = (measured.width as f32, measured.height as f32);
        let (bounds, _placement) = browser_overlay_layout(
            vw,
            vh,
            m.anchor,
            &m.placement,
            m.offset,
            card_w,
            card_h,
            true,
        );
        self.browser_overlay_show(browser_overlay_cfg_menu(m), bounds, window, cx);
    }

    pub fn browser_active_webview_rect(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<(f32, f32, f32, f32)> {
        let view = self.browser_view.clone()?;
        let b = view.read(cx).bounds();
        let w = f32::from(b.size.width);
        let h = f32::from(b.size.height);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        Some((f32::from(b.origin.x), f32::from(b.origin.y), w, h))
    }

    pub fn browser_overlay_open_dialog(
        &mut self,
        d: BrowserOverlayDialogData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rect = self.browser_active_webview_rect(cx).unwrap_or_else(|| {
            (
                0.0,
                0.0,
                f32::from(window.viewport_size().width),
                f32::from(window.viewport_size().height),
            )
        });
        self.browser_overlay_show(
            BrowserOverlayConfigData::Dialog(d),
            (rect.0, rect.1, rect.2.max(1.0), rect.3.max(1.0)),
            window,
            cx,
        );
    }

    pub fn browser_toolbar_items(&self) -> Vec<BrowserOverlayEntryData> {
        let loc = self.locale();
        let tab = self.browser_tabs.get(self.browser_active_tab);
        let page_unavailable = tab.map(|t| t.url.is_empty()).unwrap_or(true);
        let zoom_factor = tab.map(|t| t.zoom_factor).unwrap_or(1.0);
        let mut find = browser_overlay_item(
            "find",
            t(loc, "browser.menu.findInPage"),
            "search",
        );
        if page_unavailable {
            if let BrowserOverlayEntryData::Item { disabled, .. } = &mut find {
                *disabled = true;
            }
        }
        let mut print_item = browser_overlay_item(
            "print",
            t(loc, "browser.menu.print"),
            "printer",
        );
        if page_unavailable {
            if let BrowserOverlayEntryData::Item { disabled, .. } = &mut print_item {
                *disabled = true;
            }
        }
        let has_device = tab.and_then(|t| t.device.as_ref()).is_some();
        let emulate_focus = tab.map(|t| t.emulate_focus).unwrap_or(false);
        let mut device_item = browser_overlay_item(
            "device-mode",
            t(
                loc,
                if has_device {
                    "browser.menu.hideDeviceToolbar"
                } else {
                    "browser.menu.showDeviceToolbar"
                },
            ),
            "device-desktop",
        );
        if let BrowserOverlayEntryData::Item { selected, disabled, .. } = &mut device_item {
            *selected = Some(has_device);
            if page_unavailable {
                *disabled = true;
            }
        }
        let mut emulate_item = browser_overlay_item(
            "emulate-focus",
            t(loc, "browser.menu.emulateFocus"),
            "eye",
        );
        if let BrowserOverlayEntryData::Item { selected, disabled, .. } = &mut emulate_item {
            *selected = Some(emulate_focus);
            if page_unavailable {
                *disabled = true;
            }
        }
        let mut screenshot_item = browser_overlay_item(
            "screenshot",
            t(loc, "browser.menu.screenshot"),
            "screenshot",
        );
        if page_unavailable {
            if let BrowserOverlayEntryData::Item { disabled, .. } = &mut screenshot_item {
                *disabled = true;
            }
        }
        let annotating = self.browser_annotation_picking.is_some();
        let mut annotate_item = browser_overlay_item(
            "annotate",
            t(
                loc,
                if annotating {
                    "browserReference.cancelPick"
                } else {
                    "browserReference.title"
                },
            ),
            "eye",
        );
        if page_unavailable && !annotating {
            if let BrowserOverlayEntryData::Item { disabled, .. } = &mut annotate_item {
                *disabled = true;
            }
        }
        vec![
            find,
            print_item,
            BrowserOverlayEntryData::Separator,
            BrowserOverlayEntryData::Zoom {
                id: "zoom".to_string(),
                label: t(loc, "browser.menu.zoom").to_string(),
                icon: "zoom-scan".to_string(),
                value: format!("{}%", (zoom_factor * 100.0).round() as i64),
                decrease_action: "zoom-out".to_string(),
                decrease_label: t(loc, "browser.menu.zoomOut").to_string(),
                increase_action: "zoom-in".to_string(),
                increase_label: t(loc, "browser.menu.zoomIn").to_string(),
                reset_action: "zoom-reset".to_string(),
                reset_label: t(loc, "browser.menu.zoomReset").to_string(),
                decrease_disabled: page_unavailable || zoom_factor <= 0.25,
                increase_disabled: page_unavailable || zoom_factor >= 5.0,
                reset_disabled: page_unavailable || (zoom_factor - 1.0).abs() < 0.001,
            },
            BrowserOverlayEntryData::Separator,
            device_item,
            emulate_item,
            screenshot_item,
            annotate_item,
            BrowserOverlayEntryData::Separator,
            browser_overlay_item(
                "downloads",
                t(loc, "browser.downloads.title"),
                "download",
            ),
            browser_overlay_item(
                "history",
                t(loc, "browser.history.title"),
                "history",
            ),
            browser_overlay_item(
                "clear-data",
                t(loc, "browser.clearData"),
                "trash",
            ),
            BrowserOverlayEntryData::Separator,
            browser_overlay_item(
                "settings",
                t(loc, "browser.settings.title"),
                "settings",
            ),
        ]
    }

    pub fn browser_toolbar_menu_data(
        &self,
        anchor: (f32, f32, f32, f32),
    ) -> BrowserOverlayMenuData {
        let tab_id = self
            .browser_tabs
            .get(self.browser_active_tab)
            .map(|t| t.id.clone())
            .unwrap_or_else(|| "none".to_string());
        BrowserOverlayMenuData {
            menu_id: format!("browser.toolbar.{tab_id}"),
            anchor,
            placement: "bottom-end".to_string(),
            offset: 4.0,
            width: 240.0,
            max_height: None,
            auto_width: true,
            preserve_focus: false,
            initial_focus_first: false,
            items: self.browser_toolbar_items(),
            footer_start: None,
            query: String::new(),
        }
    }

    pub fn browser_handle_toolbar_action(&mut self, item_id: &str, cx: &mut Context<Self>) {
        let loc = self.locale();
        match item_id {
            "find" => {
                self.browser_find_open = true;
                self.browser_find_focus_pending = true;
                self.browser_run_find_query(true, false, cx);
            }
            "print" => {
                if let Some(wv) = self.browser_view.clone() {
                    if let Err(e) = wv.read(cx).raw().print() {
                        self.browser_error = Some(e.to_string());
                    }
                }
            }
            "zoom-in" | "zoom-out" | "zoom-reset" => {
                let next = {
                    let Some(tab) = self.browser_tabs.get_mut(self.browser_active_tab) else {
                        return;
                    };
                    let cur = tab.zoom_factor;
                    let next = if item_id == "zoom-reset" {
                        1.0
                    } else if item_id == "zoom-in" {
                        BROWSER_ZOOM_STEPS
                            .iter()
                            .copied()
                            .find(|s| *s > cur + 0.001)
                            .unwrap_or(*BROWSER_ZOOM_STEPS.last().unwrap())
                    } else {
                        BROWSER_ZOOM_STEPS
                            .iter()
                            .rev()
                            .copied()
                            .find(|s| *s < cur - 0.001)
                            .unwrap_or(BROWSER_ZOOM_STEPS[0])
                    };
                    tab.zoom_factor = next;
                    if let Some(view) = tab.view.clone() {
                        view.update(cx, |wv, _cx| {
                            let _ = wv.raw().zoom(next);
                        });
                    }
                    next
                };
                let _ = next;
                if let Some((_, ref cur_cfg)) = browser_overlay_current() {
                    if let Some(m) = browser_overlay_menu_of(cur_cfg) {
                        if m.menu_id.starts_with("browser.toolbar.") {
                            let anchor = m.anchor;
                            let data = self.browser_toolbar_menu_data(anchor);
                            browser_overlay_set(
                                browser_overlay_cfg_menu(data),
                                self.theme_scheme.clone(),
                                self.locale(),
                            );
                            self.browser_overlay_refresh_window(cx);
                        }
                    }
                }
            }
            "device-mode" => {
                self.browser_device_toggle(cx);
            }
            "emulate-focus" => {
                self.browser_toggle_focus_emulation(cx);
            }
            "screenshot" => {
                self.browser_screenshot(cx);
            }
            "annotate" => {
                if self.browser_annotation_picking.is_some() {
                    self.browser_cancel_annotation_pick(cx);
                } else {
                    self.browser_begin_annotation_pick(cx);
                }
            }
            "clear-data" => {
                self.browser_clear_pending = true;
            }
            "downloads" | "history" | "settings" => {
                self.browser_section = if item_id == "downloads" {
                    "downloads".to_string()
                } else if item_id == "history" {
                    "history".to_string()
                } else {
                    "settings".to_string()
                };
                self.open_panel_page(PanelPage::Settings, cx);
                self.settings_section = "browser".to_string();
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn browser_find_in_page(&mut self, query: &str, forward: bool, cx: &mut Context<Self>) {
        self.browser_find_request(query, forward, false, cx);
    }

    fn browser_find_request(&mut self, query: &str, forward: bool, next: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.browser_tabs.get(self.browser_active_tab) else { return; };
        let Some(view) = tab.view.clone() else { return; };
        let tab_id = tab.id.clone();
        let result = view.update(cx, |view, _cx| native_browser_find(view.raw(), &tab_id, query, forward, next));
        if let Err(error) = result { self.browser_error = Some(error); }
        cx.notify();
    }

    pub fn browser_run_find_query(&mut self, forward: bool, find_next: bool, cx: &mut Context<Self>) {
        let query = self.browser_find_input.read(cx).value().to_string();
        self.browser_find_request(&query, forward, find_next, cx);
    }

    pub fn browser_stop_find(&mut self, cx: &mut Context<Self>) {
        self.browser_find_request("", true, false, cx);
    }

    pub fn browser_screenshot(&mut self, cx: &mut Context<Self>) {
        let ix = self.browser_active_tab;
        let mut dir = std::env::var("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        dir.push("Pictures");
        let _ = std::fs::create_dir_all(&dir);
        let suggested = format!("Kimi Browser {}.png", browser_now_ms());
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |weak, acx| {
            let picked = rx.await;
            let _ = weak.update(acx, |this, cx| {
                match picked {
                    Ok(Ok(Some(dest))) => {
                        let saved = match this.bridge_capture_tab(ix, cx) {
                            Some((bytes, _, _)) => std::fs::write(&dest, &bytes).is_ok(),
                            None => false,
                        };
                        if !saved {
                            this.browser_error =
                                Some(t(this.locale(), "mediaPreview.saveFailed").to_string());
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(_)) | Err(_) => {
                        this.browser_error =
                            Some(t(this.locale(), "mediaPreview.saveFailed").to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn browser_open_clear_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let loc = self.locale();
        let d = BrowserOverlayDialogData {
            dialog_id: "browser-clear-data".to_string(),
            title: t(loc, "browser.clearDataTitle").to_string(),
            message: t(loc, "browser.clearDataMessage").to_string(),
            confirm_label: t(loc, "browser.clearDataConfirm").to_string(),
            cancel_label: browser_t(loc, "common.cancel"),
            close_label: browser_t(loc, "common.cancel"),
            variant_primary: false,
            dismissible: true,
            ..Default::default()
        };
        self.browser_overlay_open_dialog(d, window, cx);
    }

    pub fn browser_dialog_answerer_agent(&self, tab_id: &str) -> bool {
        self.bridge_controlled_tab.as_deref() == Some(tab_id)
    }

    pub fn browser_settle_page_dialog(
        &mut self,
        dialog_id: &str,
        accept: bool,
        by_agent: bool,
        text: Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pos) = self
            .browser_dialogs
            .iter()
            .position(|d| d.dialog_id == dialog_id && d.agent_choice.is_none())
        else {
            return false;
        };
        let d = self.browser_dialogs[pos].clone();
        if by_agent { native_download_attribute_agent(&d.tab_id); } else { native_download_attribute_user(&d.tab_id); }
        self.browser_control_record_dialog(&d, accept, by_agent, text.as_deref());
        if d.kind == "beforeunload" {
            if let Ok(mut s) = browser_unload_pending_tabs().lock() {
                s.remove(&d.tab_id);
            }
            if accept {
                if let Ok(mut g) = browser_unload_grants().lock() {
                    g.insert(d.tab_id.clone(), std::time::Instant::now());
                }
                if let Some(target) = &d.target {
                    if let Some(ix) = self.browser_tabs.iter().position(|t| t.id == d.tab_id) {
                        if let Some(view) = self.browser_tabs[ix].view.clone() {
                            let target_c = target.clone();
                            view.update(cx, |wv, _cx| {
                                wv.load_url(&target_c);
                            });
                        }
                    }
                }
            }
        }
        if by_agent {
            let accepted = accept || d.kind == "alert";
            self.browser_dialogs[pos].agent_choice = Some(accepted);
            self.browser_dialogs[pos].linger_until =
                Some(std::time::Instant::now() + Duration::from_millis(900));
        } else {
            self.browser_dialogs.remove(pos);
        }
        true
    }

    pub fn browser_page_dialog_content(&self, d: &PendingPageDialog) -> BrowserOverlayDialogData {
        let loc = self.locale();
        let tt = |k: &str| t(loc, k).to_string();
        let says = if d.origin.is_empty() {
            tt("browser.pageDialogs.pageSays")
        } else {
            tt("browser.pageDialogs.says").replace("{origin}", &d.origin)
        };
        let cancel = tt("browser.pageDialogs.cancel");
        let ok = tt("browser.pageDialogs.ok");
        let answerer_agent = self.browser_dialog_answerer_agent(&d.tab_id);
        let agent_for = |confirm: &str, cancel_label: &str| -> Option<BrowserOverlayAgentMark> {
            if let Some(choice) = d.agent_choice {
                let chosen_label = if choice { confirm } else { cancel_label };
                Some(BrowserOverlayAgentMark {
                    label: tt("browser.pageDialogs.agentChose")
                        .replace("{choice}", chosen_label),
                    hint: tt("browser.pageDialogs.agentTabHint"),
                    chosen: true,
                })
            } else if answerer_agent {
                Some(BrowserOverlayAgentMark {
                    label: tt("browser.pageDialogs.agentTab"),
                    hint: tt("browser.pageDialogs.agentTabHint"),
                    chosen: false,
                })
            } else {
                None
            }
        };
        let mut data = BrowserOverlayDialogData {
            dialog_id: d.dialog_id.clone(),
            title: says,
            message: d.message.clone(),
            preserve_focus: answerer_agent,
            page_dialog_id: Some(d.dialog_id.clone()),
            ..Default::default()
        };
        match d.kind.as_str() {
            "alert" => {
                data.confirm_label = ok.clone();
                data.cancel_label = ok.clone();
                data.close_label = ok.clone();
                data.variant_primary = true;
                data.dismissible = false;
                data.single_action = true;
                data.agent = agent_for(&ok, &ok);
            }
            "confirm" => {
                data.confirm_label = ok.clone();
                data.cancel_label = cancel.clone();
                data.close_label = cancel.clone();
                data.variant_primary = true;
                data.dismissible = false;
                data.agent = agent_for(&ok, &cancel);
            }
            "prompt" => {
                data.confirm_label = ok.clone();
                data.cancel_label = cancel.clone();
                data.close_label = cancel.clone();
                data.variant_primary = true;
                data.dismissible = false;
                data.input = Some(BrowserOverlayDialogInputData {
                    label: tt("browser.pageDialogs.promptLabel"),
                    value: d.default_value.clone().unwrap_or_default(),
                    placeholder: String::new(),
                    read_only: false,
                    single_line: true,
                });
                data.agent = agent_for(&ok, &cancel);
            }
            "beforeunload" => {
                let leave = tt("browser.beforeUnload.leave");
                let stay = tt("browser.beforeUnload.stay");
                let mut msg = format!("{}\n{}", d.origin, tt("browser.beforeUnload.message"));
                if let Some(target) = &d.target {
                    if !target.is_empty() {
                        msg.push_str(
                            &format!(
                                "\n{}",
                                tt("browser.pageDialogs.leaveTarget").replace("{target}", target)
                            ),
                        );
                    }
                }
                data.title = tt("browser.beforeUnload.title");
                data.message = msg;
                data.confirm_label = leave.clone();
                data.cancel_label = stay.clone();
                data.close_label = stay.clone();
                data.variant_primary = false;
                data.dismissible = false;
                data.agent = agent_for(&leave, &stay);
            }
            _ => {
                data.confirm_label = ok;
                data.cancel_label = cancel.clone();
                data.close_label = cancel;
                data.variant_primary = true;
            }
        }
        data
    }

    pub fn browser_overlay_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if browser_overlay_current().is_some() {
            if let Some(stored) = self.browser_overlay_main_rect {
                let (cur_x, cur_y) = match window.window_bounds() {
                    gpui_kit::WindowBounds::Windowed(b)
                    | gpui_kit::WindowBounds::Maximized(b)
                    | gpui_kit::WindowBounds::Fullscreen(b) => {
                        (f32::from(b.origin.x), f32::from(b.origin.y))
                    }
                };
                let cur_w = f32::from(window.viewport_size().width);
                let cur_h = f32::from(window.viewport_size().height);
                if (cur_x, cur_y) != (stored.0, stored.1) || (cur_w, cur_h) != (stored.2, stored.3)
                {
                    self.browser_overlay_close("window-move", cx);
                    return;
                }
            }
        }
        if self.browser_find_focus_pending {
            self.browser_find_focus_pending = false;
            let input = self.browser_find_input.clone();
            input.update(cx, |state, cx| {
                state.focus(window, cx);
            });
        }
        if self.browser_clear_pending {
            self.browser_clear_pending = false;
            self.browser_open_clear_confirm(window, cx);
            return;
        }
        if let Some(origin) = self.browser_site_clear_pending_origin.take() {
            self.browser_site_clear_origin = Some(origin.clone());
            let loc = self.locale();
            let d = BrowserOverlayDialogData {
                dialog_id: "browser-site-clear-data".to_string(),
                title: browser_t(loc, "browser.sites.deleteData"),
                message: browser_t(loc, "browser.sites.clearMessage")
                    .replace("{origin}", &origin),
                confirm_label: browser_t(loc, "browser.sites.deleteData"),
                cancel_label: browser_t(loc, "common.cancel"),
                close_label: browser_t(loc, "common.cancel"),
                variant_primary: false,
                dismissible: true,
                ..Default::default()
            };
            self.browser_overlay_open_dialog(d, window, cx);
            return;
        }
        {
            let annotation_current = matches!(
                browser_overlay_current(),
                Some((_, BrowserOverlayConfigData::Dialog(ref d)))
                    if d.dialog_id.starts_with("browser-annotation-")
            );
            if self.browser_annotation_pending.is_some() && !annotation_current {
                self.browser_settle_annotation_dialog("cancel", None, None, cx);
            }
            if annotation_current {
                return;
            }
            if let Some(edit_ref) = self.browser_annotation_edit_pending.take() {
                let found = self
                    .browser_references
                    .iter()
                    .find(|r| r.id == edit_ref)
                    .and_then(|r| {
                        self.browser_captures
                            .iter()
                            .find(|c| c.id == r.capture_id)
                            .cloned()
                    });
                match found {
                    Some(capture) => {
                        let comment = self
                            .browser_references
                            .iter()
                            .find(|r| r.id == edit_ref)
                            .and_then(|r| r.comment.clone())
                            .unwrap_or_default();
                        self.browser_open_annotation_dialog(
                            capture,
                            Some(edit_ref),
                            false,
                            comment,
                            window,
                            cx,
                        );
                        return;
                    }
                    None => {
                        self.browser_error = Some(
                            t(self.locale(), "browserReference.missing").to_string(),
                        );
                    }
                }
            }
            if self.browser_annotation_pending.is_none() && !self.browser_annotation_queue.is_empty()
            {
                let msg = self.browser_annotation_queue.remove(0);
                self.browser_process_annotation_pick(msg, window, cx);
                return;
            }
            if !self.browser_annotation_queue.is_empty() {
                return;
            }
        }
        self.browser_dialogs.retain(|d| {
            !(d.linger_until
                .map(|u| std::time::Instant::now() >= u)
                .unwrap_or(false))
        });
        if self.panel_page != PanelPage::Browser {
            return;
        }
        let Some(active_id) = self
            .browser_tabs
            .get(self.browser_active_tab)
            .map(|t| t.id.clone())
        else {
            return;
        };
        let own: Vec<PendingPageDialog> = self
            .browser_dialogs
            .iter()
            .filter(|d| d.tab_id == active_id)
            .cloned()
            .collect();
        let pick = own
            .iter()
            .filter(|d| d.agent_choice.is_none())
            .find(|d| matches!(d.kind.as_str(), "alert" | "confirm" | "prompt"))
            .or_else(|| {
                own.iter()
                    .filter(|d| d.agent_choice.is_none())
                    .find(|d| d.kind == "beforeunload")
            })
            .or_else(|| own.iter().find(|d| d.agent_choice.is_none()));
        let linger = if pick.is_none() {
            own.iter()
                .filter(|d| d.agent_choice.is_some())
                .max_by_key(|d| d.opened_at_ms)
        } else {
            None
        };
        let shown_page_id = match browser_overlay_current() {
            Some((_, BrowserOverlayConfigData::Dialog(ref d))) => d.page_dialog_id.clone(),
            _ => None,
        };
        if let Some(p) = pick {
            let p = p.clone();
            if shown_page_id.as_deref() == Some(p.dialog_id.as_str()) {
                let want = self.browser_page_dialog_content(&p);
                if let Some((_, BrowserOverlayConfigData::Dialog(ref cur))) =
                    browser_overlay_current()
                {
                    if cur
                        .agent
                        .as_ref()
                        .map(|a| (a.label.clone(), a.hint.clone(), a.chosen))
                        != want
                            .agent
                            .as_ref()
                            .map(|a| (a.label.clone(), a.hint.clone(), a.chosen))
                    {
                        browser_overlay_set(
                            BrowserOverlayConfigData::Dialog(want),
                            self.theme_scheme.clone(),
                            self.locale(),
                        );
                        self.browser_overlay_refresh_window(cx);
                    }
                }
                return;
            }
            let data = self.browser_page_dialog_content(&p);
            self.browser_overlay_open_dialog(data, window, cx);
            return;
        }
        if let Some(l) = linger {
            if shown_page_id.as_deref() == Some(l.dialog_id.as_str()) {
                let want = self.browser_page_dialog_content(l);
                browser_overlay_set(
                            BrowserOverlayConfigData::Dialog(want),
                            self.theme_scheme.clone(),
                            self.locale(),
                        );
                self.browser_overlay_refresh_window(cx);
            } else if shown_page_id.is_some() {
                self.browser_overlay_close("replaced", cx);
            }
            return;
        }
        if shown_page_id.is_some() {
            self.browser_overlay_close("programmatic", cx);
        }
    }

    pub fn browser_overlay_menu_item(
        &mut self,
        menu_id: &str,
        item_id: &str,
        cx: &mut Context<Self>,
    ) {
        let Some((_, cur_cfg)) = browser_overlay_current() else {
            return;
        };
        let Some(m) = browser_overlay_menu_of(&cur_cfg) else {
            return;
        };
        if m.menu_id != menu_id {
            return;
        }
        let mut keep_open = false;
        let mut disabled = false;
        let mut found = false;
        for entry in &m.items {
            if super::BrowserOverlayMenuEntry::menu_entry_action_id(entry).as_deref() == Some(item_id) {
                found = true;
                disabled = false;
            }
            match entry {
                BrowserOverlayEntryData::Item {
                    id,
                    keep_open: k,
                    disabled: d,
                    actions,
                    ..
                } => {
                    if id == item_id {
                        found = true;
                        keep_open = *k;
                        disabled = *d;
                    } else if let Some(a) = actions.iter().find(|a| a.id == item_id) {
                        found = true;
                        keep_open = a.keep_open;
                        disabled = *d;
                    }
                }
                BrowserOverlayEntryData::Choices {
                    options,
                    disabled: d,
                    notice,
                    ..
                } => {
                    if options.iter().any(|(oid, _)| oid == item_id) {
                        found = true;
                        keep_open = true;
                        disabled = *d;
                    }
                    if let Some((_, _, act)) = notice {
                        if act == item_id {
                            found = true;
                            keep_open = true;
                        }
                    }
                }
                BrowserOverlayEntryData::Zoom {
                    decrease_action,
                    increase_action,
                    reset_action,
                    decrease_disabled,
                    increase_disabled,
                    reset_disabled,
                    ..
                } => {
                    if decrease_action == item_id {
                        found = true;
                        keep_open = true;
                        disabled = *decrease_disabled;
                    } else if increase_action == item_id {
                        found = true;
                        keep_open = true;
                        disabled = *increase_disabled;
                    } else if reset_action == item_id {
                        found = true;
                        keep_open = true;
                        disabled = *reset_disabled;
                    }
                }
                _ => {}
            }
            if found {
                break;
            }
        }
        if !found || disabled {
            return;
        }
        if m.menu_id.starts_with("browser.toolbar.") {
            if keep_open {
                self.browser_handle_toolbar_action(item_id, cx);
            } else {
                self.browser_overlay_close("action", cx);
                self.browser_handle_toolbar_action(item_id, cx);
            }
            return;
        }
        if self.browser_device_menu_action(&m.menu_id, item_id, cx) {
            self.browser_overlay_close("action", cx);
            return;
        }
        if self.browser_download_bubble_action(item_id, cx) {
            if !keep_open {
                self.browser_overlay_close("action", cx);
            }
            return;
        }
        if self.browser_site_info_menu_action(&m.menu_id, item_id, cx) {
            return;
        }
        if keep_open {
            if let Some((_, cur_cfg2)) = browser_overlay_current() {
                if let Some(mut m2) = browser_overlay_menu_of(&cur_cfg2) {
                    let mut changed = false;
                    for e in &mut m2.items {
                        if let BrowserOverlayEntryData::Choices { value, options, .. } = e {
                            if options.iter().any(|(oid, _)| oid == item_id) {
                                *value = item_id.to_string();
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        browser_overlay_set(
                            browser_overlay_cfg_menu(m2),
                            self.theme_scheme.clone(),
                            self.locale(),
                        );
                        self.browser_overlay_refresh_window(cx);
                    }
                }
            }
        } else {
            self.browser_overlay_close("action", cx);
        }
    }

    pub fn browser_overlay_dialog_action(
        &mut self,
        dialog_id: &str,
        action: &str,
        value: Option<String>,
        checked: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let Some((_, BrowserOverlayConfigData::Dialog(d))) = browser_overlay_current() else {
            return;
        };
        if d.dialog_id != dialog_id {
            return;
        }
        if action == "auxiliary" {
            match &d.auxiliary {
                None => return,
                Some((_, dis)) if *dis => return,
                _ => {}
            }
        }
        if d.loading && action == "cancel" {
            return;
        }
        if self.browser_annotation_discard_pending.is_some() {
            return;
        }
        if let Some(page_id) = &d.page_dialog_id {
            if action == "auxiliary" {
                return;
            }
            let page_id = page_id.clone();
            let accept = action == "confirm";
            let is_prompt = self
                .browser_dialogs
                .iter()
                .find(|x| x.dialog_id == page_id)
                .map(|x| x.kind == "prompt")
                .unwrap_or(false);
            let text = if is_prompt && accept { value } else { None };
            self.browser_settle_page_dialog(&page_id, accept, false, text, cx);
            self.browser_overlay_close("action", cx);
            return;
        }
        if dialog_id.starts_with("browser-annotation-") {
            if action == "cancel" {
                let current = value.clone();
                if self.browser_annotation_has_draft(&d, current.as_deref()) {
                    let did = d.dialog_id.clone();
                    self.browser_annotation_request_discard(&did, "cancel", "", value, checked, cx);
                    return;
                }
            }
            self.browser_settle_annotation_dialog(action, value, checked, cx);
            self.browser_overlay_close("action", cx);
            return;
        }
        if dialog_id == "browser-site-clear-data" {
            let confirmed = action == "confirm";
            let origin = self.browser_site_clear_origin.take();
            self.browser_overlay_close("action", cx);
            if confirmed {
                if let Some(origin) = origin {
                    let _ = crate::apps::desktop::src::main::browser::browser_sites::clear_browser_site_storage(
                        &origin,
                        &mut crate::apps::desktop::src::renderer::components::browser::BrowserSitesPanel::EmptyBrowserCookieJar,
                    );
                }
            }
            return;
        }
        if dialog_id == "browser-clear-data" {
            let confirmed = action == "confirm";
            self.browser_overlay_close("action", cx);
            if confirmed {
                if let Some(view) = self.browser_view.clone() {
                    if let Err(e) = view.read(cx).raw().clear_all_browsing_data() {
                        self.browser_error = Some(e.to_string());
                    }
                }
            }
            return;
        }
        self.browser_overlay_close("action", cx);
    }

    pub fn browser_overlay_dismiss(
        &mut self,
        reason: &str,
        value: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some((_, cfg)) = browser_overlay_current() else {
            return;
        };
        match cfg {
            BrowserOverlayConfigData::Menu { .. } => self.browser_overlay_close(reason, cx),
            BrowserOverlayConfigData::Dialog(d) => {
                if d.loading {
                    return;
                }
                if self.browser_annotation_discard_pending.is_some() {
                    return;
                }
                if let Some(page_id) = &d.page_dialog_id {
                    if !d.dismissible {
                        return;
                    }
                    let page_id = page_id.clone();
                    self.browser_settle_page_dialog(&page_id, false, false, None, cx);
                }
                if d.dialog_id.starts_with("browser-annotation-") {
                    let current = value.clone();
                    if self.browser_annotation_has_draft(&d, current.as_deref()) {
                        let did = d.dialog_id.clone();
                        self.browser_annotation_request_discard(&did, "dismiss", reason, value, None, cx);
                        return;
                    }
                    self.browser_settle_annotation_dialog("cancel", value, None, cx);
                }
                self.browser_overlay_close(reason, cx);
            }
        }
    }

    pub fn browser_pending_dialog_projection(&self, tab_id: &str) -> Vec<Value> {
        let now = browser_now_ms();
        self.browser_dialogs
            .iter()
            .filter(|d| d.tab_id == tab_id && d.agent_choice.is_none())
            .map(|d| {
                let mut o = json!({
                    "dialogId": d.dialog_id,
                    "tabId": d.tab_id,
                    "kind": d.kind,
                    "origin": browser_clip_text(&d.origin, 256),
                    "message": browser_clip_text(&d.message, 1024),
                    "answerer": if self.browser_dialog_answerer_agent(&d.tab_id) { "agent" } else { "user" },
                    "ageMs": (now - d.opened_at_ms).max(0),
                });
                let obj = o.as_object_mut().unwrap();
                if let Some(def) = &d.default_value {
                    obj.insert(
                        "defaultValue".to_string(),
                        json!(browser_clip_text(def, 1024)),
                    );
                }
                if let Some(target) = &d.target {
                    obj.insert(
                        "target".to_string(),
                        json!(browser_clip_text(target, 256)),
                    );
                }
                o
            })
            .collect()
    }

    pub fn browser_overlay_drain(&mut self, cx: &mut Context<Self>) {
        {
            let ann_incoming: Vec<BrowserAnnotationPickMsg> = {
                let mut inbox = browser_annotation_inbox().lock().unwrap();
                inbox.drain(..).collect()
            };
            self.browser_annotation_queue.extend(ann_incoming);
        }
        {
            let incoming: Vec<PendingPageDialog> = {
                let mut inbox = browser_dialog_inbox().lock().unwrap();
                inbox.drain(..).collect()
            };
            for mut d in incoming {
                if d.origin.is_empty() {
                    if let Some(ix) = self.browser_tabs.iter().position(|t| t.id == d.tab_id) {
                        let url = self.browser_tabs[ix].url.clone();
                        d.origin = match url.find("://") {
                            Some(i) => {
                                let rest = &url[i + 3..];
                                let host = rest.split('/').next().unwrap_or("");
                                format!("{}://{}", &url[..i], host)
                            }
                            None => url,
                        };
                    }
                }
                if self.browser_dialogs.len() < 64 {
                    self.browser_dialogs.push(d);
                }
            }
        }
        if let Some(handle) = self.browser_overlay_handle {
            let active_now = cx.active_window() == Some(handle);
            if active_now {
                self.browser_overlay_was_active = true;
            } else if self.browser_overlay_was_active {
                let main_active = self.browser_overlay_main_handle
                    .map(|mh| cx.active_window() == Some(mh))
                    .unwrap_or(false);
                if main_active && self.browser_annotation_discard_pending.is_none() {
                    self.browser_overlay_close("window-blur", cx);
                }
            }
        }
        while let Ok(msg) = self.browser_overlay_rx.try_recv() {
            match msg {
                BrowserOverlayActionMsg::MenuItem {
                    menu_id,
                    item_id,
                    ..
                } => {
                    self.browser_overlay_menu_item(&menu_id, &item_id, cx);
                }
                BrowserOverlayActionMsg::DialogAction {
                    dialog_id,
                    action,
                    value,
                    checked,
                } => {
                    self.browser_overlay_dialog_action(&dialog_id, &action, value, checked, cx);
                }
                BrowserOverlayActionMsg::Dismiss { reason, value } => {
                    self.browser_overlay_dismiss(&reason, value, cx);
                }
            }
        }
    }
}

pub const BROWSER_OVERLAY_ANNOTATION_MAX_LEN: usize = 10_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayMenuConfig {
    pub request_id: u64,
    pub kind: String,
    pub dialog_id: Option<String>,
    pub placement: String,
    pub input_value: Option<String>,
    pub input_read_only: bool,
    pub input_single_line: bool,
    pub checkbox_checked: Option<bool>,
    pub has_checkbox: bool,
    pub has_input: bool,
    pub has_model_menu: bool,
    pub has_annotation: bool,
    pub dismissible: bool,
    pub loading: bool,
    pub submit_on_ctrl_enter: bool,
    pub preserve_focus: bool,
    pub initial_focus: String,
    pub enabled_item_ids: Vec<String>,
}

pub trait BrowserOverlayMenuHost {
    fn rendered(&mut self, _request_id: u64, _width: f64, _height: f64) {}
    fn hidden(&mut self, _request_id: u64) {}
    fn activate(&mut self, _request_id: u64, _item_id: &str) {}
    fn submit_form(&mut self, _request_id: u64, _action: &str, _value: &str, _checked: Option<bool>) {}
    fn dismiss(&mut self, _request_id: u64, _reason: &str) {}
    fn request_host_confirm(&mut self, _request_id: u64) -> bool {
        false
    }
    fn focus_overlay(&mut self) {}
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserOverlayMenuHost {
    pub last_rendered: Option<(u64, f64, f64)>,
    pub last_hidden: Option<u64>,
    pub activated: Vec<(u64, String)>,
    pub dismissed: Vec<(u64, String)>,
    pub focused: bool,
}

impl BrowserOverlayMenuHost for DesktopBrowserOverlayMenuHost {
    fn rendered(&mut self, request_id: u64, width: f64, height: f64) {
        self.last_rendered = Some((request_id, width, height));
    }
    fn hidden(&mut self, request_id: u64) {
        self.last_hidden = Some(request_id);
    }
    fn activate(&mut self, request_id: u64, item_id: &str) {
        self.activated.push((request_id, item_id.to_string()));
    }
    fn dismiss(&mut self, request_id: u64, reason: &str) {
        self.dismissed.push((request_id, reason.to_string()));
    }
    fn focus_overlay(&mut self) {
        self.focused = true;
    }
}

#[derive(Clone, Debug, Default)]
pub struct BrowserOverlayMenuController {
    pub config: Option<BrowserOverlayMenuConfig>,
    pub input_value: String,
    pub initial_input_value: String,
    pub checkbox_checked: bool,
    pub discard_confirm_open: bool,
    pub presented: bool,
    pub closing: bool,
    pub resolved_placement: String,
    pub shown_frame_active: bool,
    pub hide_timer_active: bool,
    pub pending_annotation_action: Option<String>,
    pub last_size_key: String,
    pub is_apple_platform: bool,
    pub prefers_reduced_motion: bool,
}

impl BrowserOverlayMenuController {
    pub fn new(is_apple_platform: bool) -> Self {
        Self {
            is_apple_platform,
            resolved_placement: "bottom-end".to_string(),
            ..Default::default()
        }
    }

    pub fn insert_class(&mut self, value: &str, start: usize, end: usize) -> Option<usize> {
        let cfg = self.config.as_ref()?;
        if cfg.input_read_only {
            return None;
        }
        let s = start.min(self.input_value.len());
        let e = end.min(self.input_value.len()).max(s);
        let before = &self.input_value[..s];
        let after = &self.input_value[e..];
        let leading = if !before.is_empty() && !before.ends_with(char::is_whitespace) { " " } else { "" };
        let trailing = if !after.is_empty() && !after.starts_with(char::is_whitespace) { " " } else { "" };
        let insertion = format!("{leading}{value}{trailing}");
        if before.len() + insertion.len() + after.len() > BROWSER_OVERLAY_ANNOTATION_MAX_LEN {
            return None;
        }
        self.input_value = format!("{before}{insertion}{after}");
        Some(s + insertion.len())
    }

    pub fn annotation_keydown(&mut self, host: &mut dyn BrowserOverlayMenuHost, key: &str, ctrl: bool, meta: bool, is_composing: bool) -> bool {
        let mod_held = if self.is_apple_platform { meta } else { ctrl };
        if !is_composing && key == "Enter" && mod_held {
            self.activate(host, "confirm");
            return true;
        }
        false
    }

    pub fn enabled_items(&self) -> Vec<String> {
        self.config
            .as_ref()
            .map(|c| c.enabled_item_ids.clone())
            .unwrap_or_default()
    }

    pub fn menu_item_key(kind: &str, id: &str, index: usize) -> String {
        if kind == "separator" {
            format!("separator-{index}")
        } else {
            id.to_string()
        }
    }

    pub fn surface_element(&self) -> &'static str {
        match self.config.as_ref() {
            Some(c) if c.kind == "dialog" => "stage",
            Some(c) if c.has_model_menu => "model-menu",
            _ => "menu",
        }
    }

    pub fn measured_card(&self) -> &'static str {
        match self.config.as_ref() {
            Some(c) if c.kind == "dialog" => "dialog",
            Some(c) if c.has_model_menu => "model-menu",
            _ => "menu",
        }
    }

    pub fn cancel_shown_frame(&mut self) {
        self.shown_frame_active = false;
    }

    pub fn cancel_pending_hide(&mut self) {
        self.hide_timer_active = false;
    }

    pub fn apply_config(&mut self, next: BrowserOverlayMenuConfig) {
        let prev = self.config.as_ref();
        let updating = prev
            .map(|p| p.request_id == next.request_id && p.kind == next.kind)
            .unwrap_or(false);
        if next.kind == "dialog" {
            let reset_input = prev
                .map(|p| p.kind != "dialog" || p.dialog_id != next.dialog_id || p.input_value != next.input_value)
                .unwrap_or(true);
            if reset_input {
                self.initial_input_value = next.input_value.clone().unwrap_or_default();
                self.input_value = self.initial_input_value.clone();
            }
            let reset_check = prev
                .map(|p| p.kind != "dialog" || p.dialog_id != next.dialog_id || p.checkbox_checked != next.checkbox_checked)
                .unwrap_or(true);
            if reset_check {
                self.checkbox_checked = next.checkbox_checked.unwrap_or(false);
            }
        }
        self.cancel_pending_hide();
        if !updating {
            self.cancel_shown_frame();
            self.presented = false;
            self.closing = false;
            self.discard_confirm_open = false;
            self.pending_annotation_action = None;
        }
        if next.kind == "menu" {
            self.resolved_placement = if next.placement.is_empty() {
                "bottom-end".to_string()
            } else {
                next.placement.clone()
            };
        }
        self.config = Some(next);
    }

    pub fn report_size(&mut self, host: &mut dyn BrowserOverlayMenuHost, width: f64, height: f64) {
        let Some(cfg) = self.config.as_ref() else {
            return;
        };
        if self.closing || width <= 0.0 || height <= 0.0 {
            return;
        }
        let key = format!("{}:{width}:{height}", cfg.request_id);
        if self.last_size_key == key {
            return;
        }
        self.last_size_key = key;
        host.rendered(cfg.request_id, width, height);
    }

    pub fn show(&mut self, request_id: u64, placement: Option<&str>) {
        let Some(cfg) = self.config.as_ref() else {
            return;
        };
        if cfg.request_id != request_id {
            return;
        }
        if cfg.kind == "menu" {
            if let Some(p) = placement {
                self.resolved_placement = p.to_string();
            }
        }
        self.closing = false;
        self.shown_frame_active = false;
        self.presented = true;
    }

    pub fn complete_hide(&mut self, host: &mut dyn BrowserOverlayMenuHost, request_id: u64) {
        let matches = self.config.as_ref().map(|c| c.request_id == request_id).unwrap_or(false);
        if !matches {
            return;
        }
        self.cancel_shown_frame();
        self.cancel_pending_hide();
        self.config = None;
        self.presented = false;
        self.closing = false;
        self.discard_confirm_open = false;
        self.pending_annotation_action = None;
        host.hidden(request_id);
    }

    pub fn hide(&mut self, host: &mut dyn BrowserOverlayMenuHost, request_id: u64) {
        let matches = self.config.as_ref().map(|c| c.request_id == request_id).unwrap_or(false);
        if !matches {
            return;
        }
        self.cancel_shown_frame();
        self.closing = true;
        self.presented = false;
        if self.prefers_reduced_motion {
            self.complete_hide(host, request_id);
        } else {
            self.hide_timer_active = true;
        }
    }

    pub fn has_annotation_draft(&self) -> bool {
        let Some(cfg) = self.config.as_ref() else {
            return false;
        };
        !self.closing
            && cfg.kind == "dialog"
            && cfg.has_annotation
            && !cfg.input_read_only
            && self.input_value != self.initial_input_value
    }

    pub fn request_annotation_close(&mut self, host: &mut dyn BrowserOverlayMenuHost, action: &str) -> bool {
        if !self.has_annotation_draft() {
            return true;
        }
        if self.discard_confirm_open {
            return false;
        }
        let Some(req_id) = self.config.as_ref().map(|c| c.request_id) else {
            return true;
        };
        if !host.request_host_confirm(req_id) {
            return true;
        }
        self.discard_confirm_open = true;
        self.pending_annotation_action = Some(action.to_string());
        false
    }

    pub fn resolve_discard_annotation(&mut self, host: &mut dyn BrowserOverlayMenuHost, confirmed: bool) {
        self.discard_confirm_open = false;
        if !confirmed {
            self.pending_annotation_action = None;
            host.focus_overlay();
            return;
        }
        let pending = self.pending_annotation_action.take();
        if let Some(action) = pending {
            if action == "cancel" {
                self.activate(host, "cancel");
            } else if let Some(req_id) = self.config.as_ref().map(|c| c.request_id) {
                host.dismiss(req_id, &action);
            }
        }
    }

    pub fn cancel_dialog(&mut self, host: &mut dyn BrowserOverlayMenuHost) {
        if self.request_annotation_close(host, "cancel") {
            self.activate(host, "cancel");
        }
    }

    pub fn activate(&self, host: &mut dyn BrowserOverlayMenuHost, item_id: &str) {
        if self.discard_confirm_open {
            return;
        }
        let Some(cfg) = self.config.as_ref() else {
            return;
        };
        if cfg.kind == "dialog"
            && (cfg.has_input || cfg.has_checkbox)
            && matches!(item_id, "confirm" | "cancel" | "auxiliary")
        {
            let checked = if cfg.has_checkbox { Some(self.checkbox_checked) } else { None };
            host.submit_form(cfg.request_id, item_id, &self.input_value, checked);
            return;
        }
        host.activate(cfg.request_id, item_id);
    }

    pub fn submit_line(&self, host: &mut dyn BrowserOverlayMenuHost, is_composing: bool) -> bool {
        if is_composing {
            return false;
        }
        self.activate(host, "confirm");
        true
    }

    pub fn dismiss(&mut self, host: &mut dyn BrowserOverlayMenuHost, reason: &str) {
        if !self.request_annotation_close(host, reason) {
            return;
        }
        let Some(cfg) = self.config.as_ref() else {
            return;
        };
        if cfg.kind == "dialog" && (cfg.loading || !cfg.dismissible) {
            return;
        }
        host.dismiss(cfg.request_id, reason);
    }

    pub fn on_keydown(&mut self, host: &mut dyn BrowserOverlayMenuHost, key: &str, ctrl: bool, meta: bool, is_composing: bool, active_index: Option<usize>) -> Option<usize> {
        if is_composing || self.discard_confirm_open {
            return None;
        }
        let cfg = self.config.as_ref()?.clone();
        if cfg.kind == "menu" && cfg.submit_on_ctrl_enter && key == "Enter" && (ctrl || meta) {
            self.dismiss(host, "dismiss");
            return None;
        }
        if cfg.kind == "menu" && cfg.has_model_menu {
            return None;
        }
        if key == "Escape" {
            if cfg.kind == "dialog" && cfg.loading {
                return None;
            }
            if cfg.kind == "dialog" && cfg.input_single_line && !cfg.dismissible {
                self.cancel_dialog(host);
            } else {
                self.dismiss(host, "escape");
            }
            return None;
        }
        if cfg.kind == "menu" {
            let count = cfg.enabled_item_ids.len();
            if count == 0 {
                return None;
            }
            let cur = active_index.unwrap_or(0);
            if key == "ArrowDown" {
                return Some((cur + 1) % count);
            }
            if key == "ArrowUp" {
                return Some((cur + count - 1) % count);
            }
        }
        None
    }
}
