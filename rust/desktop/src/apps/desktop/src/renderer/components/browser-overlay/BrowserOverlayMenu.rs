//! Desktop methods ported from renderer/components/browser-overlay/BrowserOverlayMenu.rs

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

    pub fn browser_overlay_close(&mut self, _reason: &str, cx: &mut Context<Self>) {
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
        let mut device_item = browser_overlay_item(
            "device-mode",
            t(loc, "browser.menu.showDeviceToolbar"),
            "device-desktop",
        );
        if page_unavailable {
            if let BrowserOverlayEntryData::Item { disabled, .. } = &mut device_item {
                *disabled = true;
            }
        }
        let mut emulate_item = browser_overlay_item(
            "emulate-focus",
            t(loc, "browser.menu.emulateFocus"),
            "eye",
        );
        if page_unavailable {
            if let BrowserOverlayEntryData::Item { disabled, .. } = &mut emulate_item {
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
                self.browser_error =
                    Some(t(loc, "browser.overlay.deviceModeUnavailable").to_string());
            }
            "emulate-focus" => {
                self.browser_error =
                    Some(t(loc, "browser.overlay.emulateFocusUnavailable").to_string());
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
        let Some(view) = self.browser_view.clone() else {
            return;
        };
        if query.is_empty() {
            self.browser_stop_find(cx);
            return;
        }
        let qjson = serde_json::to_string(query).unwrap_or_else(|_| "\"\"".to_string());
        let backwards = if forward { "false" } else { "true" };
        let script =
            format!("(function(){{try{{return window.find({qjson},false,{backwards},true);}}catch(e){{return false;}}}})()");
        view.update(cx, |wv, _cx| {
            let _ = wv.raw().evaluate_script(&script);
        });
    }

    pub fn browser_run_find_query(&mut self, forward: bool, _find_next: bool, cx: &mut Context<Self>) {
        let q = self.browser_find_input.read(cx).value().to_string();
        self.browser_find_in_page(&q, forward, cx);
    }

    pub fn browser_stop_find(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.browser_view.clone() {
            view.update(cx, |wv, _cx| {
                let _ = wv.raw().evaluate_script(
                    "(function(){try{window.getSelection().removeAllRanges();}catch(e){}})()",
                );
            });
        }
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
            cancel_label: t(loc, "common.cancel").to_string(),
            close_label: t(loc, "common.cancel").to_string(),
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
        _text: Option<String>,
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
            self.browser_settle_annotation_dialog(action, value, checked, cx);
            self.browser_overlay_close("action", cx);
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

    pub fn browser_overlay_dismiss(&mut self, reason: &str, cx: &mut Context<Self>) {
        let Some((_, cfg)) = browser_overlay_current() else {
            return;
        };
        match cfg {
            BrowserOverlayConfigData::Menu { .. } => self.browser_overlay_close(reason, cx),
            BrowserOverlayConfigData::Dialog(d) => {
                if d.loading {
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
                    self.browser_settle_annotation_dialog("cancel", None, None, cx);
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
                if main_active {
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
                BrowserOverlayActionMsg::Dismiss { reason } => {
                    self.browser_overlay_dismiss(&reason, cx);
                }
            }
        }
    }
}
