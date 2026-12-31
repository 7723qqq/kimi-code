//! Desktop methods ported from renderer/lib/browserAnnotationHost.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

#[derive(Clone, Debug)]
pub struct BrowserAnnotationDiscardPending {
    pub request_id: u64,
    pub dialog_id: String,
    pub action: String,
    pub reason: String,
    pub value: Option<String>,
    pub checked: Option<bool>,
}

static NEXT_ANNOTATION_DISCARD_REQUEST: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

pub fn annotation_draft_changed(base: Option<&str>, current: &str, read_only: bool) -> bool {
    !read_only && base.is_some_and(|base| base != current)
}

impl Desktop {

    pub fn dialog(
        &mut self,
        dialog_id: &str,
        action: &str,
        reason: &str,
        value: Option<String>,
        checked: Option<bool>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.browser_annotation_request_discard(dialog_id, action, reason, value, checked, cx)
    }

    pub fn sync_markers(&mut self, cx: &mut Context<Self>) {
        self.browser_annotation_sync_markers(cx);
    }

    pub fn cancel_all(&mut self, cx: &mut Context<Self>) {
        self.browser_cancel_annotation_pick(cx);
        self.browser_annotation_clear_discard(cx);
    }

    pub fn create_browser_annotation_host(&mut self, cx: &mut Context<Self>) -> bool {
        self.browser_annotation_collect_assets();
        self.sync_markers(cx);
        !self.browser_tabs.is_empty()
    }

    pub fn browser_annotation_has_draft(
        &self,
        d: &BrowserOverlayDialogData,
        value: Option<&str>,
    ) -> bool {
        if !d.dialog_id.starts_with("browser-annotation-") {
            return false;
        }
        if d.annotation.is_none() {
            return false;
        }
        let Some(input) = &d.input else {
            return false;
        };
        if input.read_only {
            return false;
        }
        let Some(base) = self.browser_annotation_draft_base.as_deref() else {
            return false;
        };
        let current = value.unwrap_or(input.value.as_str());
        annotation_draft_changed(Some(base), current, false)
    }

    pub fn browser_annotation_request_discard(
        &mut self,
        dialog_id: &str,
        action: &str,
        reason: &str,
        value: Option<String>,
        checked: Option<bool>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.browser_annotation_discard_pending.is_some() {
            return false;
        }
        let request_id = NEXT_ANNOTATION_DISCARD_REQUEST
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let fallback = browser_overlay_current().and_then(|(_, cfg)| match cfg {
            BrowserOverlayConfigData::Dialog(d) => {
                d.input.as_ref().map(|input| input.value.clone())
            }
            _ => None,
        });
        self.browser_annotation_discard_pending = Some(BrowserAnnotationDiscardPending {
            request_id,
            dialog_id: dialog_id.to_string(),
            action: action.to_string(),
            reason: reason.to_string(),
            value: value.or(fallback),
            checked,
        });
        crate::apps::desktop::src::renderer::lib::browserOverlayDialog::handle_host_confirm_payload(
            json!({ "open": true, "requestId": request_id }),
        );
        self.browser_overlay_refresh_window(cx);
        cx.notify();
        true
    }

    pub fn browser_annotation_resolve_discard(
        &mut self,
        confirmed: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(pending) = self.browser_annotation_discard_pending.take() else {
            return;
        };
        let _ =
            crate::apps::desktop::src::renderer::lib::browserOverlayDialog::handle_host_confirm_payload(
                json!({ "open": false, "requestId": pending.request_id }),
            );
        if confirmed {
            self.browser_annotation_draft_base = None;
            self.browser_settle_annotation_dialog("cancel", pending.value.clone(), pending.checked, cx);
            if pending.action == "cancel" && pending.reason.is_empty() {
                self.browser_overlay_close("action", cx);
            } else {
                self.browser_overlay_close(&pending.reason, cx);
            }
        } else {
            if let Some(handle) = self.browser_overlay_handle {
                let _ = handle.update(cx, |_, window, _| {
                    window.activate_window();
                });
            }
            self.browser_overlay_refresh_window(cx);
        }
        cx.notify();
    }

    pub fn browser_annotation_clear_discard(&mut self, cx: &mut Context<Self>) {
        self.browser_annotation_draft_base = None;
        if let Some(pending) = self.browser_annotation_discard_pending.take() {
            let _ =
                crate::apps::desktop::src::renderer::lib::browserOverlayDialog::handle_host_confirm_payload(
                    json!({ "open": false, "requestId": pending.request_id }),
                );
        }
        cx.notify();
    }

    pub fn browser_annotation_discard_confirm_el(
        &mut self,
        th: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.browser_annotation_discard_pending.as_ref()?;
        let loc = self.locale();
        let title = t(loc, "browserReference.discardDraftTitle").to_string();
        let message = t(loc, "browserReference.discardDraftMessage").to_string();
        let confirm = t(loc, "browserReference.discardDraftConfirm").to_string();
        let cancel = t(loc, "browserReference.discardDraftCancel").to_string();
        let card = div()
            .id("browser-annotation-discard-card")
            .w(px(360.))
            .rounded(px(12.))
            .bg(th.bg)
            .border(px(1.))
            .border_color(th.line)
            .p(px(18.))
            .flex()
            .flex_col()
            .gap_2()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _ev, _w, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .text_size(px(15.))
                    .text_color(th.text)
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(message),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap_2()
                    .child(
                        div()
                            .id("browser-annotation-discard-cancel")
                            .px(px(12.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .border(px(1.))
                            .border_color(th.line)
                            .bg(th.bg)
                            .cursor_pointer()
                            .hover(|h| h.bg(th.hover))
                            .text_size(px(13.))
                            .text_color(th.text)
                            .child(cancel)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    this.browser_annotation_resolve_discard(false, cx);
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("browser-annotation-discard-confirm")
                            .px(px(14.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .bg(th.danger)
                            .cursor_pointer()
                            .text_size(px(13.))
                            .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                            .child(confirm)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    this.browser_annotation_resolve_discard(true, cx);
                                }),
                            ),
                    ),
            );
        Some(
            div()
                .id("browser-annotation-discard-overlay")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(hsla(0.0, 0.0, 0.0, 0.28))
                .child(card)
                .into_any_element(),
        )
    }

    pub fn browser_annotation_asset_path(&self, capture_id: &str) -> std::path::PathBuf {
        kimi_home()
            .join("browser-annotation-assets")
            .join(format!("{capture_id}.png"))
    }

    pub fn browser_annotation_collect_assets(&self) {
        let dir = kimi_home().join("browser-annotation-assets");
        let retained: std::collections::HashSet<&str> = self
            .browser_captures
            .iter()
            .map(|c| c.id.as_str())
            .chain(
                self.browser_references
                    .iter()
                    .map(|r| r.capture_id.as_str()),
            )
            .collect();
        let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(24 * 3600);
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("png") {
                    continue;
                }
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                if retained.contains(stem.as_str()) || !browser_ref_id_valid(&stem) {
                    continue;
                }
                let fresh = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .map(|m| m >= cutoff)
                    .unwrap_or(true);
                if !fresh {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    pub fn browser_annotation_view_for_tab(&self, tab_id: &str) -> Option<Entity<WebView>> {
        self.browser_tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(|t| t.view.clone())
            .or_else(|| self.browser_view.clone())
    }

    pub fn browser_annotation_eval(&self, tab_id: &str, script: String, cx: &mut Context<Self>) {
        if let Some(view) = self.browser_annotation_view_for_tab(tab_id) {
            view.update(cx, |wv, _cx| {
                let _ = wv.raw().evaluate_script(&script);
            });
        }
    }

    pub fn browser_cancel_annotation_pick(&mut self, cx: &mut Context<Self>) {
        if let Some((tab_id, _id)) = self.browser_annotation_picking.take() {
            let script = browser_annotation_command_script(
                "cancel",
                "",
                1,
                "",
                "system-ui, sans-serif",
            );
            self.browser_annotation_eval(&tab_id, script, cx);
        }
    }

    pub fn browser_begin_annotation_pick(&mut self, cx: &mut Context<Self>) {
        let loc = self.locale();
        self.browser_cancel_annotation_pick(cx);
        let ix = self.browser_active_tab;
        let Some(tab) = self.browser_tabs.get(ix).cloned() else {
            self.browser_error = Some(t(loc, "browserReference.noComposer").to_string());
            return;
        };
        let lower = tab.url.to_ascii_lowercase();
        if tab.view.is_none()
            || tab.url.trim().is_empty()
            || lower.starts_with("about:")
        {
            self.browser_error = Some(
                t(loc, "browserReference.failed")
                    .replace("{message}", t(loc, "browserReference.title")),
            );
            return;
        }
        self.browser_annotation_collect_assets();
        let th = theme();
        let capture_id = format!("bc_{}", random_hex16());
        let ordinal = self
            .browser_captures
            .iter()
            .map(|c| c.ordinal)
            .max()
            .unwrap_or(0)
            + 1;
        let options = json!({
            "borderColor": browser_annotation_css_color(th.accent),
            "ancestorColor": browser_annotation_css_color(th.warning),
            "fillColor": browser_annotation_css_color(th.accent_soft),
            "borderRadius": "0px",
            "transitionDuration": "120ms",
            "transitionTiming": "ease-out",
            "labelColor": "#ffffff",
            "labelFont": "system-ui, sans-serif",
            "labelFontSize": "11px",
            "labelPadding": "2px 6px",
            "labelGap": "6px",
            "labelMaxWidth": "320px",
            "regionLabel": t(loc, "browserReference.kind.region"),
            "hintLabel": t(loc, "browserReference.pickHint"),
            "modifierKey": if cfg!(target_os = "macos") { "Meta" } else { "Alt" },
            "ordinal": ordinal,
        });
        self.browser_annotation_picking = Some((tab.id.clone(), capture_id.clone()));
        let script = browser_annotation_picker_script(&capture_id, &options);
        self.browser_annotation_eval(&tab.id, script, cx);
        cx.notify();
    }

    pub fn browser_annotation_locate(
        &mut self,
        capture: &BrowserCaptureData,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ix) = self
            .browser_tabs
            .iter()
            .position(|t| t.id == capture.tab_id)
        else {
            return false;
        };
        if ix != self.browser_active_tab {
            self.browser_active_tab = ix;
            self.panel_page = PanelPage::Browser;
        }
        let script = browser_annotation_command_script(
            "locate",
            capture.binding_id(),
            capture.ordinal,
            &browser_annotation_css_color(theme().accent),
            "system-ui, sans-serif",
        );
        self.browser_annotation_eval(&capture.tab_id.clone(), script, cx);
        true
    }

    pub fn browser_annotation_sync_markers(&mut self, cx: &mut Context<Self>) {
        let mut desired: Vec<String> = Vec::new();
        for pill in &self.pending_inline_pills {
            if let InlinePillKind::BrowserReference { ref_id, .. } = &pill.kind {
                if let Some(reference) = self
                    .browser_references
                    .iter()
                    .find(|r| &r.id == ref_id)
                {
                    if let Some(cap) = self
                        .browser_captures
                        .iter()
                        .find(|c| c.id == reference.capture_id)
                    {
                        desired.push(cap.id.clone());
                    }
                }
            }
        }
        let color = browser_annotation_css_color(theme().accent);
        let removed: Vec<String> = self
            .browser_annotation_marked
            .iter()
            .filter(|id| !desired.contains(id))
            .cloned()
            .collect();
        for id in &removed {
            if let Some(cap) = self.browser_captures.iter().find(|c| &c.id == id).cloned() {
                let script = browser_annotation_command_script(
                    "unmark",
                    cap.binding_id(),
                    cap.ordinal,
                    &color,
                    "system-ui, sans-serif",
                );
                self.browser_annotation_eval(&cap.tab_id.clone(), script, cx);
            }
        }
        let added: Vec<String> = desired
            .iter()
            .filter(|id| !self.browser_annotation_marked.contains(id))
            .cloned()
            .collect();
        for id in &added {
            if let Some(cap) = self.browser_captures.iter().find(|c| &c.id == id).cloned() {
                let script = browser_annotation_command_script(
                    "mark",
                    cap.binding_id(),
                    cap.ordinal,
                    &color,
                    "system-ui, sans-serif",
                );
                self.browser_annotation_eval(&cap.tab_id.clone(), script, cx);
            }
        }
        self.browser_annotation_marked = desired;
    }

    pub fn browser_annotation_remove_capture(&mut self, capture_id: &str, cx: &mut Context<Self>) {
        if let Some(pos) = self.browser_captures.iter().position(|c| c.id == capture_id) {
            let cap = self.browser_captures.remove(pos);
            let script = browser_annotation_command_script(
                "remove",
                cap.binding_id(),
                cap.ordinal,
                "",
                "system-ui, sans-serif",
            );
            self.browser_annotation_eval(&cap.tab_id.clone(), script, cx);
            let _ = std::fs::remove_file(self.browser_annotation_asset_path(&cap.id));
        }
        self.browser_annotation_marked
            .retain(|id| id != capture_id);
    }

    pub fn browser_open_annotation_dialog(
        &mut self,
        capture: BrowserCaptureData,
        existing_ref: Option<String>,
        read_only: bool,
        comment: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let loc = self.locale();
        self.browser_annotation_draft_base = Some(comment.clone());
        self.browser_annotation_discard_pending = None;
        let is_region = capture.is_region;
        let has_shot = capture.screenshot.is_some();
        let mut message = String::new();
        if let Some(existing) = &existing_ref {
            if let Some(reference) = self.browser_references.iter().find(|r| &r.id == existing) {
                if has_shot && !self.browser_capture_uploads.contains_key(&self.attachment_origin().media_key(&capture.id)) {
                    message = t(loc, "browserReference.screenshotUploading").to_string();
                }
            }
        }
        if !has_shot && existing_ref.is_some() {
            message = t(loc, "browserReference.screenshotUnavailable").to_string();
        }
        let include_checked = existing_ref
            .as_ref()
            .and_then(|rid| {
                self.browser_references
                    .iter()
                    .find(|r| &r.id == rid)
                    .and_then(|r| r.include_screenshot)
            })
            .unwrap_or(true);
        let d = BrowserOverlayDialogData {
            dialog_id: format!("browser-annotation-{}", capture.id),
            title: capture.label.clone(),
            message,
            confirm_label: t(
                loc,
                if read_only {
                    "common.close"
                } else if existing_ref.is_some() {
                    "browserReference.save"
                } else {
                    "browserReference.add"
                },
            )
            .to_string(),
            cancel_label: t(loc, "common.cancel").to_string(),
            close_label: t(loc, "common.close").to_string(),
            variant_primary: true,
            dismissible: true,
            input: Some(BrowserOverlayDialogInputData {
                label: t(loc, "browserReference.comment").to_string(),
                value: comment,
                placeholder: t(loc, "browserReference.commentPlaceholder").to_string(),
                read_only,
                single_line: false,
            }),
            checkbox: if has_shot {
                Some((
                    t(
                        loc,
                        if is_region {
                            "browserReference.regionScreenshot"
                        } else {
                            "browserReference.includeScreenshot"
                        },
                    )
                    .to_string(),
                    is_region || include_checked,
                    read_only || is_region,
                ))
            } else {
                None
            },
            auxiliary: if existing_ref.is_some() {
                Some((
                    t(
                        loc,
                        if read_only {
                            "browserReference.locate"
                        } else {
                            "browserReference.saveAndLocate"
                        },
                    )
                    .to_string(),
                    false,
                ))
            } else {
                None
            },
            annotation: Some(capture.clone()),
            ..Default::default()
        };
        self.browser_annotation_pending = Some(BrowserAnnotationPending {
            capture_id: capture.id.clone(),
            existing_ref,
            read_only,
        });
        self.browser_overlay_open_dialog(d, window, cx);
    }

    pub fn browser_process_annotation_pick(
        &mut self,
        msg: BrowserAnnotationPickMsg,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let loc = self.locale();
        let picking = self.browser_annotation_picking.clone();
        if msg.cancelled {
            if let Some((tab_id, id)) = &picking {
                if *tab_id == msg.tab_id && *id == msg.id {
                    self.browser_annotation_picking = None;
                }
            }
            return;
        }
        let Some((tab_id, pick_id)) = picking else {
            return;
        };
        if tab_id != msg.tab_id || pick_id != msg.id {
            return;
        }
        self.browser_annotation_picking = None;
        let Some(raw) = msg.capture else {
            return;
        };
        let mut capture = match parse_browser_capture(&raw, &msg.tab_id) {
            Some(c) => c,
            None => {
                self.browser_error = Some(
                    t(loc, "browserReference.failed")
                        .replace("{message}", "Invalid browser capture"),
                );
                return;
            }
        };
        if capture.id != pick_id {
            self.browser_error = Some(
                t(loc, "browserReference.failed")
                    .replace("{message}", "Invalid browser annotation selection"),
            );
            return;
        }
        let ix = self
            .browser_tabs
            .iter()
            .position(|t| t.id == msg.tab_id)
            .unwrap_or(self.browser_active_tab);
        capture.binding_id = Some(pick_id.clone());
        capture.tab_id = msg.tab_id.clone();
        if let Some(tab) = self.browser_tabs.get(ix) {
            capture.viewport.4 = tab.zoom_factor;
        }
        let Some(clip) = clip_browser_annotation_bounds(
            capture.bounds,
            capture.viewport.0,
            capture.viewport.1,
        ) else {
            self.browser_error = Some(
                t(loc, "browserReference.failed")
                    .replace("{message}", "Browser annotation is outside the viewport"),
            );
            return;
        };
        let th = theme();
        let frame_options = json!({
            "borderColor": browser_annotation_css_color(th.accent),
            "borderRadius": "0px",
            "labelColor": "#ffffff",
            "labelFont": "system-ui, sans-serif",
            "labelFontSize": "11px",
            "labelGap": "6px",
        });
        let frame = json!({
            "bounds": { "x": clip.0, "y": clip.1, "width": clip.2, "height": clip.3 },
            "ordinal": capture.ordinal,
            "options": frame_options,
        });
        let shot_script =
            browser_annotation_screenshot_script(&pick_id, true, Some(frame));
        self.browser_annotation_eval(&msg.tab_id, shot_script, cx);
        let shot_result = self.bridge_capture_tab(ix, cx);
        let shot_bytes = shot_result.as_ref().map(|(bytes, _r, _s)| bytes.clone());
        let hide_script = browser_annotation_screenshot_script(&pick_id, false, None);
        self.browser_annotation_eval(&msg.tab_id, hide_script, cx);
        if let Some(bytes) = shot_bytes {
            if bytes.len() <= 10 * 1024 * 1024 {
                let path = self.browser_annotation_asset_path(&pick_id);
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::write(&path, &bytes).is_ok() {
                    let (pw, ph) = shot_result
                        .as_ref()
                        .map(|(_, rect, scale)| {
                            ((rect.2 * scale).round() as i64, (rect.3 * scale).round() as i64)
                        })
                        .unwrap_or((0, 0));
                    capture.screenshot = Some(BrowserCaptureScreenshotData {
                        attachment_id: pick_id.clone(),
                        crop: (0.0, 0.0, capture.viewport.0, capture.viewport.1),
                        pixel_width: pw.max(1),
                        pixel_height: ph.max(1),
                    });
                }
            }
        }
        let (kind, name) = browser_target_name(&capture);
        let kind_label = t(loc, &format!("browserReference.kind.{kind}")).to_string();
        capture.label = match name {
            Some(name) => t(loc, "browserReference.named")
                .replace("{kind}", &kind_label)
                .replace("{name}", &name),
            None => t(loc, "browserReference.numbered")
                .replace("{kind}", &kind_label)
                .replace("{number}", &capture.ordinal.to_string()),
        };
        self.browser_captures.push(capture.clone());
        let color = browser_annotation_css_color(th.accent);
        let mark_script = browser_annotation_command_script(
            "mark",
            capture.binding_id(),
            capture.ordinal,
            &color,
            "system-ui, sans-serif",
        );
        self.browser_annotation_eval(&capture.tab_id.clone(), mark_script, cx);
        self.browser_open_annotation_dialog(
            capture,
            None,
            false,
            String::new(),
            window,
            cx,
        );
    }

    pub fn browser_settle_annotation_dialog(
        &mut self,
        action: &str,
        value: Option<String>,
        checked: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        self.browser_annotation_clear_discard(cx);
        let Some(pending) = self.browser_annotation_pending.take() else {
            return;
        };
        let capture_id = pending.capture_id.clone();
        let capture = self
            .browser_captures
            .iter()
            .find(|c| c.id == capture_id)
            .cloned();
        let Some(capture) = capture else {
            return;
        };
        if action != "confirm" && action != "auxiliary" {
            if pending.existing_ref.is_none() {
                self.browser_annotation_remove_capture(&capture_id, cx);
            }
            return;
        }
        if pending.read_only {
            if action == "auxiliary" {
                self.browser_annotation_locate(&capture, cx);
            }
            return;
        }
        let comment: String = value
            .unwrap_or_default()
            .chars()
            .take(10_000)
            .collect();
        let include = if capture.screenshot.is_none() {
            None
        } else if capture.is_region {
            Some(true)
        } else {
            checked
        };
        let mut locate_after = false;
        match &pending.existing_ref {
            Some(ref_id) => {
                if let Some(reference) = self
                    .browser_references
                    .iter_mut()
                    .find(|r| r.id == *ref_id)
                {
                    reference.comment = if comment.is_empty() {
                        None
                    } else {
                        Some(comment.clone())
                    };
                    if include.is_some() {
                        reference.include_screenshot = include;
                    }
                }
                if let Some(pill) = self
                    .pending_inline_pills
                    .iter_mut()
                    .find(|p| matches!(&p.kind, InlinePillKind::BrowserReference { ref_id: rid, .. } if rid == ref_id))
                {
                    pill.kind = InlinePillKind::BrowserReference {
                        ref_id: ref_id.clone(),
                        label: capture.label.clone(),
                    };
                }
                locate_after = action == "auxiliary";
            }
            None => {
                let ref_id = format!("ref-{}", random_hex16());
                self.browser_references.push(BrowserReferenceData {
                    id: ref_id.clone(),
                    capture_id: capture_id.clone(),
                    comment: if comment.is_empty() {
                        None
                    } else {
                        Some(comment.clone())
                    },
                    include_screenshot: include,
                });
                let anchor = self.input.read(cx).value().len();
                self.pending_inline_pills.push(InlinePillEntry {
                    anchor,
                    kind: InlinePillKind::BrowserReference {
                        ref_id,
                        label: capture.label.clone(),
                    },
                });
                if capture.screenshot.is_some() && include != Some(false) {
                    let path = self.browser_annotation_asset_path(&capture_id);
                    self.enqueue_attachment_upload(path.to_string_lossy().to_string());
                }
                self.browser_annotation_sync_markers(cx);
            }
        }
        if locate_after {
            self.browser_annotation_locate(&capture, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod browser_annotation_discard_tests {
    use super::annotation_draft_changed;

    #[core::prelude::v1::test]
    fn detects_dirty_annotation_draft() {
        assert!(!annotation_draft_changed(None, "changed", false));
        assert!(!annotation_draft_changed(Some("same"), "same", false));
        assert!(annotation_draft_changed(Some("base"), "changed", false));
        assert!(!annotation_draft_changed(Some("base"), "changed", true));
        assert!(annotation_draft_changed(Some(""), "x", false));
    }
}
