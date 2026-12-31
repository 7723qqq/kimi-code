//! Desktop methods ported from renderer/screenshot/editor.rs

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

    pub fn shot_tr(&self, key: &str) -> String {
        t(self.locale(), key).to_string()
    }

    pub fn shot_trigger_frame(&mut self, window: &Window) {
        if self.screenshot_upload_origin.is_none() {
            self.screenshot_upload_origin = Some(self.upload_origin());
        }
        let vp = window.viewport_size();
        self.shot_viewport = (f32::from(vp.width), f32::from(vp.height));
        if self.shot_frame_pending || self.shot_frame.is_some() {
            return;
        }
        let scale = f32::from(window.scale_factor());
        let b = window.bounds();
        let x = f32::from(b.origin.x).round() as i32;
        let y = f32::from(b.origin.y).round() as i32;
        let w = (f32::from(vp.width) * scale).round() as i32;
        let h = (f32::from(vp.height) * scale).round() as i32;
        if w < 1 || h < 1 {
            return;
        }
        self.shot_frame_scale = scale;
        self.shot_origin = (x, y);
        self.shot_frame_pending = true;
        let _ = self.cmd_tx.send(UiCmd::ScreenshotCaptureFrame(x, y, w, h));
    }

    pub fn shot_hover_rect(&self) -> Option<(f32, f32, f32, f32)> {
        if self.shot_frame.is_none() || self.shot_phase_edit || self.shot_sel.is_some() {
            return None;
        }
        if self.screenshot_drag.is_some() {
            return self.shot_drag_candidate;
        }
        let ptr = self.shot_pointer?;
        shot_candidate_at_point(&self.shot_candidates, ptr)
            .map(|c| (c.x, c.y, c.width, c.height))
    }

    pub fn shot_begin_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shot_phase_edit = true;
        self.shot_tool = ShotTool::Select;
        self.shot_line_arrow = true;
        self.shot_shape_ellipse = false;
        self.shot_annotations.clear();
        self.shot_history = vec![Vec::new()];
        self.shot_history_ix = 0;
        self.shot_next_id = 1;
        self.shot_selected = None;
        self.shot_message.clear();
        self.shot_armed = None;
        self.shot_reselect_armed = false;
        self.shot_comment_in
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.shot_refresh_preview();
    }

    pub fn shot_refresh_preview(&mut self) {
        let Some(frame) = &self.shot_frame else {
            return;
        };
        let comp = shot_composite_frame(&frame.rgba, frame.w, frame.h, &self.shot_annotations);
        let png = shot_png_encode(frame.w, frame.h, &comp);
        self.shot_preview_rev += 1;
        let path = kimi_home()
            .join("screens")
            .join(format!("shot-preview-{}-{}.png", std::process::id(), self.shot_preview_rev));
        if std::fs::write(&path, &png).is_ok() {
            if let Some(f) = &mut self.shot_frame {
                let old = std::mem::replace(&mut f.preview_path, path);
                let _ = std::fs::remove_file(old);
            }
        }
    }

    pub fn shot_commit(&mut self) {
        shot_history_commit(
            &mut self.shot_history,
            &mut self.shot_history_ix,
            self.shot_annotations.clone(),
        );
        self.shot_refresh_preview();
    }

    pub fn shot_undo(&mut self) {
        if self.shot_history_ix > 0 {
            self.shot_history_ix -= 1;
            self.shot_annotations = self.shot_history[self.shot_history_ix].clone();
            self.shot_selected = None;
            self.shot_refresh_preview();
        }
    }

    pub fn shot_redo(&mut self) {
        if self.shot_history_ix + 1 < self.shot_history.len() {
            self.shot_history_ix += 1;
            self.shot_annotations = self.shot_history[self.shot_history_ix].clone();
            self.shot_selected = None;
            self.shot_refresh_preview();
        }
    }

    pub fn shot_property_tool(&self) -> ShotTool {
        if self.shot_tool == ShotTool::Select {
            if let Some(id) = self.shot_selected {
                if let Some(a) = self.shot_annotations.iter().find(|a| a.id == id) {
                    return a.kind;
                }
            }
            ShotTool::Select
        } else {
            self.shot_tool
        }
    }

    pub fn shot_choose_tool(&mut self, next: ShotTool) {
        self.shot_wheel_acc = 0.0;
        self.shot_reselect_armed = false;
        if self.shot_message == self.shot_tr("shot.reselectConfirm") {
            self.shot_message.clear();
        }
        self.shot_tool = if self.shot_tool == next {
            ShotTool::Select
        } else {
            next
        };
        if matches!(next, ShotTool::Line | ShotTool::Arrow) {
            self.shot_line_arrow = next == ShotTool::Arrow;
        }
        if matches!(next, ShotTool::Rect | ShotTool::Ellipse) {
            self.shot_shape_ellipse = next == ShotTool::Ellipse;
        }
        self.shot_selected = None;
        self.shot_drawing = None;
    }

    pub fn shot_current_for_button(&self, item: ShotTool) -> ShotTool {
        match item {
            ShotTool::Rect => {
                if self.shot_shape_ellipse {
                    ShotTool::Ellipse
                } else {
                    ShotTool::Rect
                }
            }
            ShotTool::Arrow => {
                if self.shot_line_arrow {
                    ShotTool::Arrow
                } else {
                    ShotTool::Line
                }
            }
            other => other,
        }
    }

    pub fn shot_apply_style(&mut self) {
        let Some(id) = self.shot_selected else {
            return;
        };
        let style = self.shot_style;
        if let Some(a) = self.shot_annotations.iter_mut().find(|a| a.id == id) {
            match a.kind {
                ShotTool::Text | ShotTool::Number => {
                    a.stroke = style.color.to_string();
                    a.font_size = style.font_size;
                }
                ShotTool::Mosaic => {
                    a.pixel_size = style.pixel_size;
                }
                ShotTool::Rect | ShotTool::Ellipse => {
                    a.stroke = style.color.to_string();
                    a.stroke_width = style.width;
                    a.fill = if style.fill {
                        Some(style.color.to_string())
                    } else {
                        None
                    };
                }
                _ => {
                    a.stroke = style.color.to_string();
                    a.stroke_width = style.width;
                }
            }
        }
    }

    pub fn shot_read_style_from_selection(&mut self) {
        let Some(id) = self.shot_selected else {
            return;
        };
        let fallback = self.shot_style;
        if let Some(a) = self.shot_annotations.iter().find(|a| a.id == id) {
            if let Some(c) = SHOT_COLORS.iter().find(|c| **c == a.stroke) {
                self.shot_style.color = c;
            }
            self.shot_style.width = if matches!(a.kind, ShotTool::Text | ShotTool::Number | ShotTool::Mosaic) {
                fallback.width
            } else {
                a.stroke_width
            };
            self.shot_style.fill = if matches!(a.kind, ShotTool::Rect | ShotTool::Ellipse) {
                a.fill.is_some()
            } else {
                fallback.fill
            };
            self.shot_style.font_size = if matches!(a.kind, ShotTool::Text | ShotTool::Number) {
                a.font_size
            } else {
                fallback.font_size
            };
            self.shot_style.pixel_size = if a.kind == ShotTool::Mosaic {
                a.pixel_size
            } else {
                fallback.pixel_size
            };
        }
    }

    pub fn shot_hit_test(&self, p: (f32, f32)) -> Option<u64> {
        for a in self.shot_annotations.iter().rev() {
            if shot_ann_contains(a, p, self.shot_frame_scale) {
                return Some(a.id);
            }
        }
        None
    }

    pub fn shot_delete_selected(&mut self) -> bool {
        let Some(id) = self.shot_selected else {
            return false;
        };
        let before = self.shot_annotations.len();
        self.shot_annotations.retain(|a| a.id != id);
        if self.shot_annotations.len() == before {
            return false;
        }
        self.shot_selected = None;
        self.shot_commit();
        true
    }

    pub fn shot_delete_annotations_button(&mut self) {
        if self.shot_busy {
            return;
        }
        if self.shot_selected.is_none() {
            self.shot_annotations.clear();
            self.shot_commit();
        } else {
            self.shot_delete_selected();
        }
    }

    pub fn shot_nudge_selected(&mut self, dx: f32, dy: f32) -> bool {
        let Some(id) = self.shot_selected else {
            return false;
        };
        if let Some(a) = self.shot_annotations.iter_mut().find(|a| a.id == id) {
            a.translate(dx, dy);
            self.shot_commit();
            return true;
        }
        false
    }

    pub fn shot_reset_editor(&mut self) {
        self.shot_phase_edit = false;
        self.shot_sel = None;
        self.shot_pointer = None;
        self.shot_tool = ShotTool::Select;
        self.shot_line_arrow = true;
        self.shot_shape_ellipse = false;
        self.shot_selected = None;
        self.shot_annotations.clear();
        self.shot_history = vec![Vec::new()];
        self.shot_history_ix = 0;
        self.shot_next_id = 1;
        self.shot_drawing = None;
        self.shot_dragging_ann = None;
        self.shot_moving_sel = None;
        self.shot_resizing_sel = None;
        self.shot_manipulating = false;
        self.shot_space = false;
        self.shot_busy = false;
        self.shot_message.clear();
        self.shot_armed = None;
        self.shot_reselect_armed = false;
        self.shot_text_editing = None;
        self.shot_loupe_copied = false;
        self.shot_loupe_pinned = false;
        self.shot_loupe_shift_armed = false;
        self.shot_frame_pending = false;
        self.shot_candidates.clear();
        self.shot_drag_candidate = None;
        self.shot_alt_down = false;
        self.shot_shift_down = false;
        if let Some(f) = self.shot_frame.take() {
            let _ = std::fs::remove_file(&f.png_path);
            let _ = std::fs::remove_file(&f.preview_path);
        }
        self.screenshot_drag = None;
    }

    pub fn shot_close(&mut self) {
        self.screenshot_upload_origin = None;
        self.screenshot_active = false;
        self.shot_reset_editor();
    }

    pub fn shot_begin_text(&mut self, p: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        let id = self.shot_next_id;
        self.shot_next_id += 1;
        let mut ann = ShotAnnotation::base(id, ShotTool::Text, &self.shot_style);
        ann.left = p.0;
        ann.top = p.1;
        ann.stroke = self.shot_style.color.to_string();
        ann.font_size = self.shot_style.font_size;
        self.shot_annotations.push(ann);
        self.shot_text_editing = Some(id);
        self.shot_text_pos = p;
        self.shot_selected = Some(id);
        self.shot_text_in.update(cx, |st, cx| st.set_value("", window, cx));
        let handle = self.shot_text_in.read(cx).focus_handle(cx).clone();
        window.focus(&handle, cx);
        self.shot_refresh_preview();
    }

    pub fn shot_commit_text(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.shot_text_editing.take() else {
            return;
        };
        let text = self.shot_text_in.read(cx).value().trim().to_string();
        if text.is_empty() {
            self.shot_annotations.retain(|a| a.id != id);
            if self.shot_selected == Some(id) {
                self.shot_selected = None;
            }
        } else if let Some(a) = self.shot_annotations.iter_mut().find(|a| a.id == id) {
            a.text = text;
        }
        self.shot_commit();
    }

    pub fn shot_cancel_text(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.shot_text_editing.take() else {
            return;
        };
        let text = self.shot_text_in.read(cx).value().trim().to_string();
        if text.is_empty() {
            self.shot_annotations.retain(|a| a.id != id);
            if self.shot_selected == Some(id) {
                self.shot_selected = None;
            }
        } else if let Some(a) = self.shot_annotations.iter_mut().find(|a| a.id == id) {
            a.text = text;
        }
        self.shot_commit();
    }

    pub fn shot_copy_color_now(&mut self, cx: &mut Context<Self>) {
        let Some(frame) = &self.shot_frame else {
            return;
        };
        let Some(ptr) = self.shot_pointer else {
            return;
        };
        let (px, py) = shot_source_pixel(ptr, self.shot_viewport.0, self.shot_viewport.1, frame.w, frame.h);
        let (_tile, center) = shot_sample_tile(&frame.rgba, frame.w, frame.h, (px, py));
        let text = if self.shot_loupe_hex {
            shot_rgb_hex(center.0, center.1, center.2)
        } else {
            shot_rgba_color(center.0, center.1, center.2, center.3)
        };
        if !shot_color_valid(&text) {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.shot_loupe_copied = true;
    }

    pub fn shot_begin_drawing(&mut self, frame_pt: (f32, f32)) {
        let kind = self.shot_tool;
        if matches!(kind, ShotTool::Select | ShotTool::Text | ShotTool::Number) {
            return;
        }
        let id = self.shot_next_id;
        self.shot_next_id += 1;
        let mut ann = ShotAnnotation::base(id, kind, &self.shot_style);
        match kind {
            ShotTool::Rect | ShotTool::Ellipse | ShotTool::Mosaic => {
                ann.left = frame_pt.0;
                ann.top = frame_pt.1;
                ann.width = 1.0;
                ann.height = 1.0;
                if matches!(kind, ShotTool::Rect | ShotTool::Ellipse) && self.shot_style.fill {
                    ann.fill = Some(self.shot_style.color.to_string());
                }
            }
            ShotTool::Line => {
                ann.x1 = frame_pt.0;
                ann.y1 = frame_pt.1;
                ann.x2 = frame_pt.0;
                ann.y2 = frame_pt.1;
                ann.left = frame_pt.0;
                ann.top = frame_pt.1;
            }
            ShotTool::Arrow => {
                ann.start = frame_pt;
                ann.end = frame_pt;
                ann.head_size = 10.0f32.max(self.shot_style.width * 4.0);
                ann.x1 = frame_pt.0;
                ann.y1 = frame_pt.1;
                ann.x2 = frame_pt.0;
                ann.y2 = frame_pt.1;
                ann.left = frame_pt.0;
                ann.top = frame_pt.1;
            }
            ShotTool::Pen => {
                ann.points.push(frame_pt);
                ann.left = frame_pt.0;
                ann.top = frame_pt.1;
            }
            _ => {}
        }
        self.shot_drawing = Some(ShotDrawing { ann, start: frame_pt });
    }

    pub fn shot_update_drawing(&mut self, frame_pt: (f32, f32), shift: bool) {
        let Some(sel) = self.shot_sel else {
            return;
        };
        let bounds = (sel.0, sel.1, sel.2, sel.3);
        let Some(d) = &mut self.shot_drawing else {
            return;
        };
        let mut p = (frame_pt.0.clamp(sel.0, sel.0 + sel.2), frame_pt.1.clamp(sel.1, sel.1 + sel.3));
        if matches!(d.ann.kind, ShotTool::Line | ShotTool::Arrow) && shift {
            let dx = p.0 - d.start.0;
            let dy = p.1 - d.start.1;
            let dist = (dx * dx + dy * dy).sqrt();
            let ang = (dy.atan2(dx) / (std::f32::consts::PI / 4.0)).round() * (std::f32::consts::PI / 4.0);
            p = (d.start.0 + ang.cos() * dist, d.start.1 + ang.sin() * dist);
            p = (p.0.clamp(sel.0, sel.0 + sel.2), p.1.clamp(sel.1, sel.1 + sel.3));
        }
        let _ = bounds;
        match d.ann.kind {
            ShotTool::Rect | ShotTool::Ellipse | ShotTool::Mosaic => {
                d.ann.left = d.start.0.min(p.0);
                d.ann.top = d.start.1.min(p.1);
                d.ann.width = (p.0 - d.start.0).abs().max(1.0);
                d.ann.height = (p.1 - d.start.1).abs().max(1.0);
            }
            ShotTool::Line => {
                d.ann.x2 = p.0;
                d.ann.y2 = p.1;
                d.ann.left = d.ann.x1.min(p.0);
                d.ann.top = d.ann.y1.min(p.1);
                d.ann.width = (p.0 - d.start.0).abs().max(1.0);
                d.ann.height = (p.1 - d.start.1).abs().max(1.0);
            }
            ShotTool::Arrow => {
                d.ann.end = p;
                d.ann.x2 = p.0;
                d.ann.y2 = p.1;
                d.ann.left = d.start.0.min(p.0);
                d.ann.top = d.start.1.min(p.1);
                d.ann.width = (p.0 - d.start.0).abs().max(1.0);
                d.ann.height = (p.1 - d.start.1).abs().max(1.0);
            }
            ShotTool::Pen => {
                d.ann.points.push(p);
            }
            _ => {}
        }
    }

    pub fn shot_finish_drawing(&mut self) {
        let Some(d) = self.shot_drawing.take() else {
            return;
        };
        let ann = d.ann;
        let ok = match ann.kind {
            ShotTool::Line => ((ann.x2 - ann.x1) * (ann.x2 - ann.x1) + (ann.y2 - ann.y1) * (ann.y2 - ann.y1)).sqrt() >= 3.0,
            ShotTool::Arrow => {
                ((ann.end.0 - ann.start.0) * (ann.end.0 - ann.start.0)
                    + (ann.end.1 - ann.start.1) * (ann.end.1 - ann.start.1))
                    .sqrt()
                    >= 3.0
            }
            ShotTool::Pen => ann.points.len() >= 2,
            _ => ann.width >= 3.0 && ann.height >= 3.0,
        };
        if ok {
            self.shot_annotations.push(ann);
            self.shot_commit();
        }
    }

    pub fn shot_add_number(&mut self, p: (f32, f32)) {
        let n = self
            .shot_annotations
            .iter()
            .filter(|a| a.kind == ShotTool::Number)
            .map(|a| a.number)
            .max()
            .unwrap_or(0)
            + 1;
        let id = self.shot_next_id;
        self.shot_next_id += 1;
        let mut ann = ShotAnnotation::base(id, ShotTool::Number, &self.shot_style);
        ann.left = p.0;
        ann.top = p.1;
        ann.number = n;
        ann.font_size = self.shot_style.font_size;
        ann.stroke = self.shot_style.color.to_string();
        self.shot_annotations.push(ann);
        self.shot_commit();
    }

    pub fn shot_perform(&mut self, action: ShotAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.shot_busy || !self.screenshot_active || !self.shot_phase_edit {
            return;
        }
        let Some(sel) = self.shot_sel else {
            return;
        };
        if action != ShotAction::Add {
            let comment = self.shot_comment_in.read(cx).value().to_string();
            if !comment.trim().is_empty() && self.shot_armed != Some(action) {
                self.shot_armed = Some(action);
                self.shot_message = self.shot_tr("shot.imageOnly");
                cx.notify();
                return;
            }
        }
        self.shot_armed = None;
        self.shot_message.clear();
        if self.shot_text_editing.is_some() {
            self.shot_commit_text(cx);
        }
        let Some(frame) = &self.shot_frame else {
            self.shot_message = self.shot_tr("shot.failed");
            cx.notify();
            return;
        };
        let (png, pw, ph) = shot_export_png(&frame.rgba, frame.w, frame.h, sel, &self.shot_annotations);
        match action {
            ShotAction::Add => {
                let origin = self.screenshot_upload_origin.clone().unwrap_or_else(|| self.upload_origin());
                if !self.attachment_origin().accepts(&origin) {
                    self.shot_close();
                    self.status = tr_fmt_named(self.locale(), "附件上传失败: {e}", &[("e", "attachment target changed".to_string())]);
                    cx.notify();
                    return;
                }
                let image = Image::from_bytes(ImageFormat::Png, png.clone());
                cx.write_to_clipboard(ClipboardItem::new_image(&image));
                let _ = std::fs::create_dir_all(kimi_home().join("screens"));
                let stamp = format!("{}-{}", std::process::id(), random_hex16());
                let path = kimi_home().join("screens").join(format!("shot-{stamp}.png"));
                if std::fs::write(&path, &png).is_ok() {
                    let side = origin.channel.starts_with("side:");
                    if self.cmd_tx.send(UiCmd::UploadFile(path.to_string_lossy().to_string(), origin)).is_ok() { self.uploads_in_flight += 1; }
                    let comment = self.shot_comment_in.read(cx).value().to_string();
                    if !comment.trim().is_empty() {
                        let text = comment.trim().to_string();
                        let input = if side { self.side_input.clone() } else { self.input.clone() };
                        input.update(cx, |st, cx| st.set_value(&text, window, cx));
                    }
                }
                self.shot_close();
            }
            ShotAction::Copy => {
                let image = Image::from_bytes(ImageFormat::Png, png);
                cx.write_to_clipboard(ClipboardItem::new_image(&image));
                self.shot_close();
            }
            ShotAction::Save => {
                self.shot_busy = true;
                let dir = shot_pictures_dir();
                let rx = cx.prompt_for_new_path(&dir, Some(&shot_suggested_filename()));
                cx.spawn(async move |weak, acx| {
                    let picked = rx.await;
                    let _ = weak.update(acx, |this, cx| {
                        this.shot_busy = false;
                        match picked {
                            Ok(Ok(Some(dest))) => {
                                if std::fs::write(&dest, &png).is_ok() {
                                    this.shot_close();
                                } else {
                                    this.shot_message = t(this.locale(), "shot.failed").to_string();
                                }
                            }
                            Ok(Ok(None)) => {}
                            _ => {
                                this.shot_message = t(this.locale(), "shot.failed").to_string();
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
                return;
            }
            ShotAction::Pin => {
                shot_open_pin_window(cx, png, pw, ph, self.locale());
                self.shot_close();
            }
        }
        cx.notify();
    }

    pub fn shot_reselect(&mut self) {
        if !self.shot_annotations.is_empty() && !self.shot_reselect_armed {
            self.shot_reselect_armed = true;
            self.shot_message = self.shot_tr("shot.reselectConfirm");
            return;
        }
        self.shot_reselect_armed = false;
        self.shot_message.clear();
        self.shot_phase_edit = false;
        self.shot_sel = None;
        self.shot_tool = ShotTool::Select;
        self.shot_selected = None;
        self.shot_annotations.clear();
        self.shot_history = vec![Vec::new()];
        self.shot_history_ix = 0;
        self.shot_next_id = 1;
        self.shot_drawing = None;
        self.shot_refresh_preview();
    }

    pub fn shot_loupe_el(&self, frame: &ShotFrameState, ptr: (f32, f32), display_w: f32, display_h: f32, cx: &mut Context<Self>) -> AnyElement {
        let (pix_x, pix_y) = shot_source_pixel(ptr, display_w, display_h, frame.w, frame.h);
        let (tile, center) = shot_sample_tile(&frame.rgba, frame.w, frame.h, (pix_x, pix_y));
        let scale = shot_loupe_scale(display_w, display_h);
        let pos = if self.shot_loupe_pinned {
            self.shot_loupe_pos
        } else {
            shot_loupe_position(ptr, display_w, display_h)
        };
        let side = SHOT_LOUPE_SIZE * scale;
        let hex = shot_rgb_hex(center.0, center.1, center.2);
        let (format_label, display_color) = if self.shot_loupe_hex {
            ("HEX", hex.clone())
        } else {
            let rgba = shot_rgba_color(center.0, center.1, center.2, center.3);
            ("RGBA", rgba[5..rgba.len() - 1].to_string())
        };
        let copied = self.shot_loupe_copied;
        let swatch = shot_color_hsla(&hex, 1.0);
        let tile_for_paint = tile.clone();
        div()
            .id("shot-loupe")
            .absolute()
            .left(px(pos.0))
            .top(px(pos.1))
            .w(px(side))
            .rounded(px(2.0))
            .bg(hsla(0.0, 0.0, 0.09, 1.0))
            .border(px(1.0))
            .border_color(hsla(0.0, 0.0, 0.0, 0.6))
            .text_color(hsla(0.0, 0.0, 1.0, 1.0))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _ev: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .w(px(side))
                    .h(px(side))
                    .child(
                        canvas(
                            move |bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| {
                                (tile_for_paint.clone(), bounds)
                            },
                            move |bounds: Bounds<Pixels>, state: (Vec<(u8, u8, u8, u8)>, Bounds<Pixels>), window: &mut Window, _cx: &mut App| {
                                let cell = f32::from(bounds.size.width) / SHOT_LOUPE_PIXELS as f32;
                                for ty in 0..SHOT_LOUPE_PIXELS as usize {
                                    for tx in 0..SHOT_LOUPE_PIXELS as usize {
                                        let c = state.0[ty * SHOT_LOUPE_PIXELS as usize + tx];
                                        let cell_bounds = Bounds {
                                            origin: point(
                                                bounds.origin.x + px(tx as f32 * cell),
                                                bounds.origin.y + px(ty as f32 * cell),
                                            ),
                                            size: size(px(cell + 0.5), px(cell + 0.5)),
                                        };
                                        window.paint_quad(shot_fill_quad(
                                            cell_bounds,
                                            shot_color_hsla(
                                                &shot_rgb_hex(c.0, c.1, c.2),
                                                c.3 as f32 / 255.0,
                                            ),
                                        ));
                                    }
                                }
                                let guide_w = (cell / 2.0).max(1.0);
                                let guide = hsla(0.58, 0.65, 0.85, 0.85);
                                window.paint_quad(shot_fill_quad(
                                    Bounds {
                                        origin: point(
                                            bounds.origin.x + bounds.size.width / 2.0 - px(guide_w / 2.0),
                                            bounds.origin.y,
                                        ),
                                        size: size(px(guide_w), bounds.size.height),
                                    },
                                    guide,
                                ));
                                window.paint_quad(shot_fill_quad(
                                    Bounds {
                                        origin: point(
                                            bounds.origin.x,
                                            bounds.origin.y + bounds.size.height / 2.0 - px(guide_w / 2.0),
                                        ),
                                        size: size(bounds.size.width, px(guide_w)),
                                    },
                                    guide,
                                ));
                                let marker = cell.max(2.0);
                                let mcx = bounds.origin.x + bounds.size.width / 2.0;
                                let mcy = bounds.origin.y + bounds.size.height / 2.0;
                                window.paint_quad(shot_fill_quad(
                                    Bounds {
                                        origin: point(mcx - px(marker / 2.0 + 1.0), mcy - px(marker / 2.0 + 1.0)),
                                        size: size(px(marker + 2.0), px(marker + 2.0)),
                                    },
                                    hsla(0.0, 0.0, 0.0, 1.0),
                                ));
                                window.paint_quad(shot_fill_quad(
                                    Bounds {
                                        origin: point(mcx - px(marker / 2.0), mcy - px(marker / 2.0)),
                                        size: size(px(marker), px(marker)),
                                    },
                                    hsla(0.0, 0.0, 1.0, 1.0),
                                ));
                            },
                        )
                        .w(px(side))
                        .h(px(side)),
                    ),
            )
            .child(
                div()
                    .w(px(side))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(6.0))
                            .text_size(px(11.0))
                            .child(format!("{}: {},{}", self.shot_tr("shot.loupe.position"), pix_x, pix_y)),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w(px(12.0))
                                    .h(px(12.0))
                                    .border(px(1.0))
                                    .border_color(hsla(0.0, 0.0, 1.0, 1.0))
                                    .bg(swatch),
                            )
                            .child(
                                div()
                                    .id("shot-loupe-copy")
                                    .text_size(px(11.0))
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev: &MouseDownEvent, _window, cx| {
                                            cx.stop_propagation();
                                            this.shot_copy_color_now(cx);
                                            cx.notify();
                                        }),
                                    )
                                    .child(format!("{format_label}:{display_color}")),
                            ),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .pt(px(4.0))
                            .text_size(px(10.0))
                            .text_color(hsla(0.0, 0.0, 1.0, 0.75))
                            .child(if copied {
                                self.shot_tr("shot.loupe.copied")
                            } else {
                                self.shot_tr("shot.loupe.copyHint")
                            }),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .pb(px(6.0))
                            .text_size(px(10.0))
                            .text_color(hsla(0.0, 0.0, 1.0, 0.75))
                            .child(self.shot_tr("shot.loupe.switchHint")),
                    ),
            )
            .into_any_element()
    }

    pub fn shot_toolbar_el(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let scale = self.shot_frame_scale.max(0.1);
        let Some(sel) = self.shot_sel else {
            return div().into_any_element();
        };
        let sel_logical = (sel.0 / scale, sel.1 / scale, sel.2 / scale, sel.3 / scale);
        let vp = window.viewport_size();
        let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
        let prop = self.shot_property_tool();
        let show_props = prop != ShotTool::Select;
        let can_undo = self.shot_history_ix > 0;
        let can_redo = self.shot_history_ix + 1 < self.shot_history.len();
        let has_anns = !self.shot_annotations.is_empty();
        let est_w = 560.0f32;
        let est_h = 44.0
            + if show_props { 38.0 } else { 0.0 }
            + 58.0
            + 38.0
            + if self.shot_message.is_empty() { 0.0 } else { 24.0 };
        let (tx, ty) = shot_toolbar_position(sel_logical, vw, vh, est_w, est_h, 42.0, None);
        let busy = self.shot_busy;
        let mut toolbar = div()
            .id("shot-toolbar")
            .absolute()
            .left(px(tx))
            .top(px(ty))
            .w(px(est_w))
            .flex()
            .flex_col()
            .rounded(px(10.0))
            .border(px(1.0))
            .border_color(hsla(0.0, 0.0, 0.0, 0.16))
            .bg(hsla(0.0, 0.0, 0.98, 1.0))
            .text_color(hsla(0.0, 0.0, 0.15, 1.0))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _ev: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|_this, _ev: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                }),
            )
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _window, cx| {
                cx.stop_propagation();
                if this.shot_property_tool() == ShotTool::Select || this.shot_busy {
                    this.shot_wheel_acc = 0.0;
                    return;
                }
                let delta_y = match ev.delta {
                    ScrollDelta::Lines(p) => p.y * 20.0,
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                };
                let now = std::time::Instant::now();
                if now.duration_since(this.shot_wheel_last).as_millis() > 200
                    || (this.shot_wheel_acc.signum() != 0.0 && this.shot_wheel_acc.signum() != delta_y.signum())
                {
                    this.shot_wheel_acc = 0.0;
                }
                this.shot_wheel_last = now;
                this.shot_wheel_acc += delta_y.clamp(-60.0, 60.0);
                if this.shot_wheel_acc.abs() < 60.0 {
                    return;
                }
                let step: f32 = if this.shot_wheel_acc < 0.0 { 1.0 } else { -1.0 };
                this.shot_wheel_acc -= this.shot_wheel_acc.signum() * 60.0;
                let p = this.shot_property_tool();
                match p {
                    ShotTool::Text | ShotTool::Number => {
                        this.shot_style.font_size = (this.shot_style.font_size + step).clamp(12.0, 72.0)
                    }
                    ShotTool::Mosaic => {
                        this.shot_style.pixel_size = (this.shot_style.pixel_size + step).clamp(6.0, 48.0)
                    }
                    _ => this.shot_style.width = (this.shot_style.width + step).clamp(1.0, 16.0),
                }
                this.shot_apply_style();
                this.shot_commit();
                cx.notify();
            }));
        // tools row
        let mut tools_row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(6.0));
        for item in [
            ShotTool::Select,
            ShotTool::Rect,
            ShotTool::Arrow,
            ShotTool::Pen,
            ShotTool::Text,
            ShotTool::Number,
            ShotTool::Mosaic,
        ] {
            let current = self.shot_current_for_button(item);
            let active = self.shot_tool == current;
            let label = if item == ShotTool::Rect {
                format!(
                    "{} / {}",
                    self.shot_tr("shot.tool.rect"),
                    self.shot_tr("shot.tool.ellipse")
                )
            } else {
                self.shot_tr(current.key_name())
            };
            tools_row = tools_row.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!("shot-tool-{}", current.key_name()))))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(if active {
                        hsla(0.0, 0.0, 0.0, 0.08)
                    } else {
                        hsla(0.0, 0.0, 0.0, 0.0)
                    })
                    .text_size(px(12.0))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                            cx.stop_propagation();
                            this.shot_choose_tool(current);
                            cx.notify();
                        }),
                    )
                    .child(label),
            );
        }
        let small_btn = |id: &'static str, label: String, disabled: bool| {
            div()
                .id(ElementId::Name(SharedString::from(id)))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .text_size(px(12.0))
                .cursor_pointer()
                .when(disabled, |d| d.opacity(0.45))
                .child(label)
        };
        tools_row = tools_row
            .child(
                small_btn("shot-undo", self.shot_tr("shot.undo"), !can_undo).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        this.shot_undo();
                        cx.notify();
                    }),
                ),
            )
            .child(
                small_btn("shot-redo", self.shot_tr("shot.redo"), busy || !can_redo).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        if !this.shot_busy {
                            this.shot_redo();
                        }
                        cx.notify();
                    }),
                ),
            )
            .child(
                small_btn(
                    "shot-delete",
                    if self.shot_selected.is_none() {
                        self.shot_tr("shot.clearAnnotations")
                    } else {
                        self.shot_tr("shot.deleteSelected")
                    },
                    busy || (!has_anns && self.shot_selected.is_none()),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        this.shot_delete_annotations_button();
                        cx.notify();
                    }),
                ),
            )
            .child(
                small_btn("shot-close", self.shot_tr("shot.close"), busy).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        if !this.shot_busy {
                            this.shot_close();
                        }
                        cx.notify();
                    }),
                ),
            )
            .child(
                small_btn("shot-pin", self.shot_tr("shot.pin"), busy).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.shot_perform(ShotAction::Pin, window, cx);
                    }),
                ),
            )
            .child(
                small_btn("shot-save", self.shot_tr("shot.save"), busy).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.shot_perform(ShotAction::Save, window, cx);
                    }),
                ),
            )
            .child(
                small_btn("shot-copy", self.shot_tr("shot.copy"), busy).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.shot_perform(ShotAction::Copy, window, cx);
                    }),
                ),
            );
        toolbar = toolbar.child(tools_row);
        if show_props {
            let mut props = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(10.0))
                .px(px(10.0))
                .py(px(7.0))
                .border_t(px(1.0))
                .border_color(hsla(0.0, 0.0, 0.0, 0.12));
            if matches!(prop, ShotTool::Rect | ShotTool::Ellipse) {
                for (mode, key) in [(ShotTool::Rect, "shot.tool.rect"), (ShotTool::Ellipse, "shot.tool.ellipse")] {
                    let active = prop == mode;
                    props = props.child(
                        div()
                            .id(ElementId::Name(SharedString::from(format!("shot-shape-{key}"))))
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(if active {
                                hsla(0.0, 0.0, 0.0, 0.08)
                            } else {
                                hsla(0.0, 0.0, 0.0, 0.0)
                            })
                            .text_size(px(12.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                                    cx.stop_propagation();
                                    if this.shot_tool == ShotTool::Select {
                                        if let Some(id) = this.shot_selected {
                                            if let Some(a) = this.shot_annotations.iter_mut().find(|a| a.id == id) {
                                                if matches!(a.kind, ShotTool::Rect | ShotTool::Ellipse) {
                                                    a.kind = mode;
                                                    this.shot_commit();
                                                }
                                            }
                                        }
                                    } else {
                                        this.shot_shape_ellipse = mode == ShotTool::Ellipse;
                                        if this.shot_tool != mode {
                                            this.shot_choose_tool(mode);
                                        }
                                    }
                                    cx.notify();
                                }),
                            )
                            .child(self.shot_tr(key)),
                    );
                }
            }
            if matches!(prop, ShotTool::Arrow | ShotTool::Line) {
                for (mode, key) in [(ShotTool::Arrow, "shot.tool.arrow"), (ShotTool::Line, "shot.tool.line")] {
                    let active = prop == mode;
                    props = props.child(
                        div()
                            .id(ElementId::Name(SharedString::from(format!("shot-line-{key}"))))
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(if active {
                                hsla(0.0, 0.0, 0.0, 0.08)
                            } else {
                                hsla(0.0, 0.0, 0.0, 0.0)
                            })
                            .text_size(px(12.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                                    cx.stop_propagation();
                                    if this.shot_tool == ShotTool::Select {
                                        if let Some(id) = this.shot_selected {
                                            if let Some(a) = this.shot_annotations.iter_mut().find(|a| a.id == id) {
                                                if matches!(a.kind, ShotTool::Arrow | ShotTool::Line) {
                                                    if mode == ShotTool::Arrow && a.kind == ShotTool::Line {
                                                        a.start = (a.x1, a.y1);
                                                        a.end = (a.x2, a.y2);
                                                        a.head_size = 10.0f32.max(a.stroke_width * 4.0);
                                                    }
                                                    if mode == ShotTool::Line && a.kind == ShotTool::Arrow {
                                                        a.x1 = a.start.0;
                                                        a.y1 = a.start.1;
                                                        a.x2 = a.end.0;
                                                        a.y2 = a.end.1;
                                                    }
                                                    a.kind = mode;
                                                    this.shot_commit();
                                                }
                                            }
                                        }
                                    } else {
                                        this.shot_line_arrow = mode == ShotTool::Arrow;
                                        if this.shot_tool != mode {
                                            this.shot_choose_tool(mode);
                                        }
                                    }
                                    cx.notify();
                                }),
                            )
                            .child(self.shot_tr(key)),
                    );
                }
            }
            if prop != ShotTool::Mosaic {
                let mut colors = div().flex().flex_row().items_center().gap(px(5.0));
                for c in SHOT_COLORS {
                    let active = self.shot_style.color == c;
                    colors = colors.child(
                        div()
                            .id(ElementId::Name(SharedString::from(format!("shot-color-{c}"))))
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(4.0))
                            .border(px(1.0))
                            .border_color(hsla(0.0, 0.0, 0.0, 0.16))
                            .bg(shot_color_hsla(c, 1.0))
                            .when(active, |d| d.border(px(2.0)).border_color(hsla(0.0, 0.0, 0.0, 0.7)))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                                    cx.stop_propagation();
                                    this.shot_style.color = c;
                                    this.shot_apply_style();
                                    this.shot_commit();
                                    cx.notify();
                                }),
                            ),
                    );
                }
                props = props.child(colors);
            }
            let (step_label, step_value) = match prop {
                ShotTool::Text | ShotTool::Number => (self.shot_tr("shot.fontSize"), self.shot_style.font_size),
                ShotTool::Mosaic => (self.shot_tr("shot.pixelSize"), self.shot_style.pixel_size),
                _ => (self.shot_tr("shot.width"), self.shot_style.width),
            };
            let stepper = |id: &'static str, label: &'static str| {
                div()
                    .id(ElementId::Name(SharedString::from(id)))
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded(px(5.0))
                    .border(px(1.0))
                    .border_color(hsla(0.0, 0.0, 0.0, 0.16))
                    .text_size(px(12.0))
                    .cursor_pointer()
                    .child(label.to_string())
            };
            props = props
                .child(div().text_size(px(11.0)).text_color(hsla(0.0, 0.0, 0.0, 0.55)).child(step_label))
                .child(
                    stepper("shot-step-minus", "−").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                            cx.stop_propagation();
                            match this.shot_property_tool() {
                                ShotTool::Text | ShotTool::Number => {
                                    this.shot_style.font_size = (this.shot_style.font_size - 1.0).clamp(12.0, 72.0)
                                }
                                ShotTool::Mosaic => {
                                    this.shot_style.pixel_size = (this.shot_style.pixel_size - 1.0).clamp(6.0, 48.0)
                                }
                                _ => this.shot_style.width = (this.shot_style.width - 1.0).clamp(1.0, 16.0),
                            }
                            this.shot_apply_style();
                            this.shot_commit();
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    div()
                        .min_w(px(26.0))
                        .text_size(px(12.0))
                        .child(format!("{}", step_value.round() as i32)),
                )
                .child(
                    stepper("shot-step-plus", "+").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                            cx.stop_propagation();
                            match this.shot_property_tool() {
                                ShotTool::Text | ShotTool::Number => {
                                    this.shot_style.font_size = (this.shot_style.font_size + 1.0).clamp(12.0, 72.0)
                                }
                                ShotTool::Mosaic => {
                                    this.shot_style.pixel_size = (this.shot_style.pixel_size + 1.0).clamp(6.0, 48.0)
                                }
                                _ => this.shot_style.width = (this.shot_style.width + 1.0).clamp(1.0, 16.0),
                            }
                            this.shot_apply_style();
                            this.shot_commit();
                            cx.notify();
                        }),
                    ),
                );
            if matches!(prop, ShotTool::Rect | ShotTool::Ellipse) {
                let fill_on = self.shot_style.fill;
                props = props.child(
                    div()
                        .id("shot-fill-toggle")
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .border(px(1.0))
                        .border_color(hsla(0.0, 0.0, 0.0, 0.16))
                        .bg(if fill_on {
                            hsla(0.0, 0.0, 0.0, 0.08)
                        } else {
                            hsla(0.0, 0.0, 0.0, 0.0)
                        })
                        .text_size(px(12.0))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                                cx.stop_propagation();
                                this.shot_style.fill = !this.shot_style.fill;
                                this.shot_apply_style();
                                this.shot_commit();
                                cx.notify();
                            }),
                        )
                        .child(format!(
                            "{} {}",
                            if fill_on { "✓" } else { "" },
                            self.shot_tr("shot.fill")
                        )),
                );
            }
            toolbar = toolbar.child(props);
        }
        toolbar = toolbar.child(
            div()
                .px(px(10.0))
                .py(px(7.0))
                .border_t(px(1.0))
                .border_color(hsla(0.0, 0.0, 0.0, 0.12))
                .child(Textarea::new(&self.shot_comment_in)),
        );
        toolbar = toolbar.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .px(px(10.0))
                .pb(px(8.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(hsla(0.0, 0.0, 0.0, 0.5))
                        .child(self.shot_tr("shot.addHint")),
                )
                .child(
                    div()
                        .id("shot-add")
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(7.0))
                        .bg(hsla(0.0, 0.0, 0.15, 1.0))
                        .text_size(px(12.0))
                        .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                        .cursor_pointer()
                        .when(busy, |d| d.opacity(0.55))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.shot_perform(ShotAction::Add, window, cx);
                            }),
                        )
                        .child(format!("{} ↵", self.shot_tr("shot.add"))),
                ),
        );
        if !self.shot_message.is_empty() {
            let message = self.shot_message.clone();
            toolbar = toolbar.child(
                div()
                    .px(px(12.0))
                    .py(px(6.0))
                    .border_t(px(1.0))
                    .border_color(hsla(0.0, 0.0, 0.0, 0.12))
                    .text_size(px(11.0))
                    .text_color(hsla(0.0, 0.0, 0.0, 0.55))
                    .child(message),
            );
        }
        toolbar.into_any_element()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnnotationData {
    pub annotation_id: String,
    pub annotation_kind: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnnotationCommonSnapshot {
    pub id: String,
    pub kind: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub angle: f64,
    pub stroke: String,
    pub fill: String,
    pub stroke_width: f64,
    pub opacity: f64,
    pub origin_x: String,
    pub origin_y: String,
}

pub fn data_for(object: &Value) -> Option<AnnotationData> {
    let data = object.get("data")?.as_object()?;
    let annotation_id = data.get("annotationId")?.as_str()?.to_string();
    let annotation_kind = data.get("annotationKind")?.as_str()?.to_string();
    Some(AnnotationData {
        annotation_id,
        annotation_kind,
    })
}

pub fn common_snapshot(object: &Value, data: &AnnotationData) -> AnnotationCommonSnapshot {
    let f = |key: &str, def: f64| object.get(key).and_then(Value::as_f64).unwrap_or(def);
    let s = |key: &str, def: &str| {
        object
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or(def)
            .to_string()
    };
    AnnotationCommonSnapshot {
        id: data.annotation_id.clone(),
        kind: data.annotation_kind.clone(),
        left: f("left", 0.0),
        top: f("top", 0.0),
        width: f("width", 0.0),
        height: f("height", 0.0),
        scale_x: f("scaleX", 1.0),
        scale_y: f("scaleY", 1.0),
        angle: f("angle", 0.0),
        stroke: s("stroke", "#ff3b30"),
        fill: s("fill", "transparent"),
        stroke_width: f("strokeWidth", 1.0),
        opacity: f("opacity", 1.0),
        origin_x: s("originX", "left"),
        origin_y: s("originY", "top"),
    }
}

pub fn apply_common(target: &mut serde_json::Map<String, Value>, snapshot: &AnnotationCommonSnapshot) {
    target.insert("left".into(), json!(snapshot.left));
    target.insert("top".into(), json!(snapshot.top));
    target.insert("scaleX".into(), json!(snapshot.scale_x));
    target.insert("scaleY".into(), json!(snapshot.scale_y));
    target.insert("angle".into(), json!(snapshot.angle));
    target.insert("stroke".into(), json!(snapshot.stroke));
    target.insert("fill".into(), json!(snapshot.fill));
    target.insert("strokeWidth".into(), json!(snapshot.stroke_width));
    target.insert("opacity".into(), json!(snapshot.opacity));
    target.insert("originX".into(), json!(snapshot.origin_x));
    target.insert("originY".into(), json!(snapshot.origin_y));
    target.insert("strokeUniform".into(), Value::Bool(true));
    target.insert(
        "data".into(),
        json!({
            "annotationId": snapshot.id,
            "annotationKind": snapshot.kind,
        }),
    );
}

pub fn serialize_object(object: &Value) -> Option<Value> {
    let data = data_for(object)?;
    let common = common_snapshot(object, &data);
    let mut map = serde_json::Map::new();
    apply_common(&mut map, &common);
    map.insert("id".into(), json!(common.id));
    map.insert("kind".into(), json!(common.kind));
    map.insert("width".into(), json!(common.width));
    map.insert("height".into(), json!(common.height));
    match common.kind.as_str() {
        "number" => {
            map.insert("number".into(), object.get("number").cloned().unwrap_or(json!(1)));
            map.insert("fontSize".into(), object.get("fontSize").cloned().unwrap_or(json!(24)));
        }
        "mosaic" => {
            map.insert("pixelSize".into(), object.get("pixelSize").cloned().unwrap_or(json!(16)));
        }
        "line" => {
            for k in ["x1", "y1", "x2", "y2"] {
                map.insert(k.into(), object.get(k).cloned().unwrap_or(json!(0)));
            }
        }
        "arrow" => {
            let data_obj = object.get("data").and_then(Value::as_object);
            map.insert(
                "start".into(),
                data_obj.and_then(|d| d.get("start")).cloned().unwrap_or_else(|| json!({ "x": 0, "y": 0 })),
            );
            map.insert(
                "end".into(),
                data_obj.and_then(|d| d.get("end")).cloned().unwrap_or_else(|| json!({ "x": common.width, "y": common.height })),
            );
            map.insert("headSize".into(), object.get("headSize").cloned().unwrap_or(json!(16)));
        }
        "pen" => {
            map.insert("path".into(), object.get("path").cloned().unwrap_or_else(|| json!([])));
        }
        "text" => {
            map.insert("text".into(), object.get("text").cloned().unwrap_or_else(|| json!("")));
            map.insert("fontSize".into(), object.get("fontSize").cloned().unwrap_or(json!(24)));
        }
        "rect" | "ellipse" => {}
        _ => return None,
    }
    Some(Value::Object(map))
}

pub fn arrow_object(
    start: (f64, f64),
    end: (f64, f64),
    stroke: &str,
    stroke_width: f64,
    id: &str,
) -> Value {
    let head_size = (stroke_width * 4.0).max(10.0);
    let min_x = start.0.min(end.0);
    let min_y = start.1.min(end.1);
    let width = (start.0 - end.0).abs().max(1.0);
    let height = (start.1 - end.1).abs().max(1.0);
    json!({
        "left": min_x,
        "top": min_y,
        "width": width,
        "height": height,
        "stroke": stroke,
        "strokeWidth": stroke_width,
        "headSize": head_size,
        "data": {
            "annotationId": id,
            "annotationKind": "arrow",
            "start": { "x": start.0, "y": start.1 },
            "end": { "x": end.0, "y": end.1 },
        }
    })
}

pub fn restore_object(snapshot: &Value) -> Option<Value> {
    let kind = snapshot.get("kind")?.as_str()?;
    let id = snapshot.get("id")?.as_str()?;
    let common = common_snapshot(
        snapshot,
        &AnnotationData {
            annotation_id: id.to_string(),
            annotation_kind: kind.to_string(),
        },
    );
    let mut out = snapshot.as_object()?.clone();
    apply_common(&mut out, &common);
    Some(Value::Object(out))
}

pub fn snapshot_equal(a: &Value, b: &Value) -> bool {
    a == b
}
