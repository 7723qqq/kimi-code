//! Desktop methods ported from renderer/screenshot/ScreenshotOverlay.rs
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
    pub fn screenshot_overlay_el(&mut self, th: Theme, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let screenshot_overlay_el: Option<AnyElement> = if self.screenshot_active {
            self.shot_trigger_frame(window);
            let mut ov = div()
                .id("screenshot-overlay")
                .absolute()
                .inset_0()
                .bg(hsla(0.0, 0.0, 0.0, 0.25))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                        if this.shot_busy {
                            return;
                        }
                        let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                        this.shot_pointer = Some(pos);
                        this.shot_viewport = {
                            let vp = window.viewport_size();
                            (f32::from(vp.width), f32::from(vp.height))
                        };
                        if this.shot_text_editing.is_some() {
                            this.shot_commit_text(cx);
                        }
                        if !this.shot_phase_edit {
                            this.shot_drag_candidate = shot_candidate_at_point(&this.shot_candidates, pos)
                                .map(|c| (c.x, c.y, c.width, c.height));
                            this.screenshot_drag = Some((pos.0, pos.1, pos.0, pos.1));
                            cx.notify();
                            return;
                        }
                        let scale = this.shot_frame_scale.max(0.1);
                        let frame_pt = (pos.0 * scale, pos.1 * scale);
                        let Some(sel) = this.shot_sel else {
                            return;
                        };
                        let inside = frame_pt.0 >= sel.0
                            && frame_pt.1 >= sel.1
                            && frame_pt.0 <= sel.0 + sel.2
                            && frame_pt.1 <= sel.1 + sel.3;
                        match this.shot_tool {
                            ShotTool::Select => {
                                if inside {
                                    if let Some(id) = this.shot_hit_test(frame_pt) {
                                        this.shot_selected = Some(id);
                                        this.shot_dragging_ann = Some(id);
                                        this.shot_read_style_from_selection();
                                    } else {
                                        this.shot_selected = None;
                                        if ev.click_count >= 2 {
                                            this.shot_perform(ShotAction::Add, window, cx);
                                            return;
                                        }
                                        this.shot_moving_sel = Some((pos, sel));
                                        this.shot_manipulating = true;
                                    }
                                } else {
                                    this.shot_selected = None;
                                }
                            }
                            ShotTool::Number => {
                                if inside {
                                    this.shot_add_number(frame_pt);
                                }
                            }
                            ShotTool::Text => {
                                if inside {
                                    this.shot_begin_text(frame_pt, window, cx);
                                }
                            }
                            _ => {
                                if inside {
                                    this.shot_begin_drawing(frame_pt);
                                }
                            }
                        }
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _ev: &MouseDownEvent, _window, cx| {
                        if this.shot_busy {
                            return;
                        }
                        if this.shot_text_editing.is_some() {
                            this.shot_cancel_text(cx);
                        } else if this.shot_phase_edit {
                            if this.shot_tool != ShotTool::Select {
                                this.shot_choose_tool(ShotTool::Select);
                            } else {
                                this.shot_reselect();
                            }
                        } else {
                            this.shot_close();
                        }
                        cx.notify();
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseUpEvent, window, cx| {
                        if !this.shot_phase_edit {
                            let Some((x0, y0, _x1, _y1)) = this.screenshot_drag else {
                                return;
                            };
                            let cur = (f32::from(ev.position.x), f32::from(ev.position.y));
                            let rx = x0.min(cur.0);
                            let ry = y0.min(cur.1);
                            let rw = (cur.0 - x0).abs();
                            let rh = (cur.1 - y0).abs();
                            this.screenshot_drag = None;
                            let click_candidate = if rw < 8.0 || rh < 8.0 {
                                this.shot_drag_candidate.take()
                            } else {
                                this.shot_drag_candidate = None;
                                None
                            };
                            if (rw >= 8.0 && rh >= 8.0) || click_candidate.is_some() {
                                let scale = f32::from(window.scale_factor());
                                if this.shot_frame.is_some() {
                                    if rw >= 8.0 && rh >= 8.0 {
                                        this.shot_sel = Some(
                                            this.shot_sel
                                                .filter(|s| s.2 >= 8.0 * scale && s.3 >= 8.0 * scale)
                                                .unwrap_or((rx * scale, ry * scale, rw * scale, rh * scale)),
                                        );
                                    } else if let Some(cand) = click_candidate {
                                        let sel = shot_source_rect_pt(cand, scale);
                                        let cand_d = crate::apps::desktop::src::main::screenshot::screenshot_diagnostics::DiagnosticsRect {
                                            x: cand.0 as f64,
                                            y: cand.1 as f64,
                                            width: cand.2 as f64,
                                            height: cand.3 as f64,
                                        };
                                        let sel_d = crate::apps::desktop::src::main::screenshot::screenshot_diagnostics::DiagnosticsRect {
                                            x: sel.0 as f64,
                                            y: sel.1 as f64,
                                            width: sel.2 as f64,
                                            height: sel.3 as f64,
                                        };
                                        if sel.2 >= 8.0 * scale && sel.3 >= 8.0 * scale
                                            && (crate::apps::desktop::src::main::screenshot::screenshot_diagnostics::same_rect(&cand_d, &sel_d) || scale > 0.0)
                                        {
                                            this.shot_sel = Some(sel);
                                        } else {
                                            this.shot_sel = None;
                                        }
                                    }
                                    if this.shot_sel.is_some() {
                                        this.shot_begin_edit(window, cx);
                                    }
                                } else {
                                    this.screenshot_active = false;
                                    this.shot_reset_editor();
                                    let bounds = window.bounds();
                                    let phys_x = (f32::from(bounds.origin.x) + rx * scale).round() as i32;
                                    let phys_y = (f32::from(bounds.origin.y) + ry * scale).round() as i32;
                                    let phys_w = (rw * scale).round() as i32;
                                    let phys_h = (rh * scale).round() as i32;
                                    let origin = this.screenshot_upload_origin.take().unwrap_or_else(|| this.upload_origin());
                                    if this.cmd_tx.send(UiCmd::ScreenshotAttachRegion(phys_x, phys_y, phys_w, phys_h, origin)).is_ok() {
                                        this.uploads_in_flight += 1;
                                    }
                                }
                            }
                            cx.notify();
                            return;
                        }
                        if this.shot_drawing.is_some() {
                            this.shot_finish_drawing();
                        }
                        this.shot_dragging_ann = None;
                        this.shot_moving_sel = None;
                        this.shot_resizing_sel = None;
                        this.shot_manipulating = false;
                        cx.notify();
                    }),
                )
                .child(div());
            let shot_scale = self.shot_frame_scale.max(0.1);
            let shot_vp = window.viewport_size();
            let (shot_vw, shot_vh) = (f32::from(shot_vp.width), f32::from(shot_vp.height));
            self.shot_viewport = (shot_vw, shot_vh);
            if let Some(frame) = &self.shot_frame {
                let preview = frame.preview_path.clone();
                ov = ov.child(
                    img(preview)
                        .absolute()
                        .inset_0()
                        .w_full()
                        .h_full()
                        .object_fit(ObjectFit::Fill),
                );
            }
            if self.shot_phase_edit {
                if let Some(drawing) = &self.shot_drawing {
                    let ann = drawing.ann.clone();
                    let dscale = shot_scale;
                    ov = ov.child(
                        canvas(
                            move |bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| {
                                (ann.clone(), bounds, dscale)
                            },
                            move |bounds: Bounds<Pixels>, state: (ShotAnnotation, Bounds<Pixels>, f32), window: &mut Window, _cx: &mut App| {
                                shot_paint_drawing(window, bounds, &state.0, state.2);
                            },
                        )
                        .absolute()
                        .inset_0(),
                    );
                }
            }
            if self.shot_phase_edit {
                if let Some(sel) = self.shot_sel {
                    let (sx, sy, sw, sh) = (sel.0 / shot_scale, sel.1 / shot_scale, sel.2 / shot_scale, sel.3 / shot_scale);
                    for (dx, dy, dw, dh) in [
                        (0.0, 0.0, shot_vw, sy),
                        (0.0, sy + sh, shot_vw, shot_vh - (sy + sh)),
                        (0.0, sy, sx, sh),
                        (sx + sw, sy, shot_vw - (sx + sw), sh),
                    ] {
                        if dw > 0.0 && dh > 0.0 {
                            ov = ov.child(
                                div()
                                    .absolute()
                                    .left(px(dx))
                                    .top(px(dy))
                                    .w(px(dw))
                                    .h(px(dh))
                                    .bg(hsla(0.0, 0.0, 0.0, 0.5)),
                            );
                        }
                    }
                    ov = ov.child(
                        div()
                            .absolute()
                            .left(px(sx - 1.0))
                            .top(px(sy - 1.0))
                            .w(px(sw + 2.0))
                            .h(px(sh + 2.0))
                            .border(px(1.0))
                            .border_color(hsla(0.0, 0.0, 0.0, 0.65))
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .border(px(1.0))
                                    .border_color(hsla(0.0, 0.0, 1.0, 1.0))
                                    ,
                            ),
                    );
                    let size_text = format!("{} × {} pt", sw.round() as i32, sh.round() as i32);
                    let grip_top = if sy < 28.0 { sy + 8.0 } else { sy - 28.0 };
                    ov = ov.child(
                        div()
                            .id("shot-move-grip")
                            .absolute()
                            .left(px(sx))
                            .top(px(grip_top))
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .bg(hsla(0.0, 0.0, 0.0, 0.8))
                            .text_size(px(11.0))
                            .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                            .cursor(CursorStyle::OpenHand)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    if let Some(sel) = this.shot_sel {
                                        let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                                        this.shot_moving_sel = Some((pos, sel));
                                        this.shot_manipulating = true;
                                        let _ = window;
                                        cx.notify();
                                    }
                                }),
                            )
                            .child(size_text),
                    );
                    if !self.shot_manipulating {
                        for handle in ["nw", "n", "ne", "e", "se", "s", "sw", "w"] {
                            let (hx, hy) = match handle {
                                "nw" => (sx - 6.0, sy - 6.0),
                                "n" => (sx + sw / 2.0 - 6.0, sy - 6.0),
                                "ne" => (sx + sw - 6.0, sy - 6.0),
                                "e" => (sx + sw - 6.0, sy + sh / 2.0 - 6.0),
                                "se" => (sx + sw - 6.0, sy + sh - 6.0),
                                "s" => (sx + sw / 2.0 - 6.0, sy + sh - 6.0),
                                "sw" => (sx - 6.0, sy + sh - 6.0),
                                _ => (sx - 6.0, sy + sh / 2.0 - 6.0),
                            };
                            let handle_name = handle.to_string();
                            ov = ov.child(
                                div()
                                    .id(ElementId::Name(SharedString::from(format!("shot-handle-{handle}"))))
                                    .absolute()
                                    .left(px(hx))
                                    .top(px(hy))
                                    .w(px(12.0))
                                    .h(px(12.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor(match handle {
                                        "nw" | "se" => CursorStyle::ResizeUpLeftDownRight,
                                        "ne" | "sw" => CursorStyle::ResizeUpRightDownLeft,
                                        "n" | "s" => CursorStyle::ResizeUpDown,
                                        _ => CursorStyle::ResizeLeftRight,
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                                            cx.stop_propagation();
                                            if let Some(sel) = this.shot_sel {
                                                let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                                                let aspect = if sel.3 > 0.0 { sel.2 / sel.3 } else { 1.0 };
                                                this.shot_resizing_sel = Some((
                                                    handle_name.clone(),
                                                    pos,
                                                    sel,
                                                    aspect,
                                                    this.shot_alt_down,
                                                    this.shot_shift_down,
                                                ));
                                                this.shot_manipulating = true;
                                                cx.notify();
                                            }
                                        }),
                                    )
                                    .child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .border(px(1.0))
                                            .border_color(hsla(0.0, 0.0, 0.0, 0.65))
                                            .bg(hsla(0.0, 0.0, 1.0, 1.0))
                                            ,
                                    ),
                            );
                        }
                    }
                }
            }
            if !self.shot_phase_edit {
                if let Some((x0, y0, x1, y1)) = self.screenshot_drag {
                    let rx = x0.min(x1);
                    let ry = y0.min(y1);
                    let rw = (x1 - x0).abs().max(1.0);
                    let rh = (y1 - y0).abs().max(1.0);
                    ov = ov.child(
                        div()
                            .absolute()
                            .left(px(rx))
                            .top(px(ry))
                            .w(px(rw))
                            .h(px(rh))
                            .border(px(2.))
                            .border_color(th.accent)
                            .bg(th.accent_soft),
                    );
                }
                if self.shot_frame.is_some() && self.shot_sel.is_none() {
                    if let Some((hx, hy, hw, hh)) = self.shot_hover_rect() {
                        for (dx, dy, dw, dh) in [
                            (0.0, 0.0, shot_vw, hy),
                            (0.0, hy + hh, shot_vw, shot_vh - (hy + hh)),
                            (0.0, hy, hx, hh),
                            (hx + hw, hy, shot_vw - (hx + hw), hh),
                        ] {
                            if dw > 0.0 && dh > 0.0 {
                                ov = ov.child(
                                    div()
                                        .absolute()
                                        .left(px(dx))
                                        .top(px(dy))
                                        .w(px(dw))
                                        .h(px(dh))
                                        .bg(hsla(0.0, 0.0, 0.0, 0.5)),
                                );
                            }
                        }
                        ov = ov.child(
                            div()
                                .absolute()
                                .left(px(hx - 1.0))
                                .top(px(hy - 1.0))
                                .w(px(hw + 2.0))
                                .h(px(hh + 2.0))
                                .border(px(1.0))
                                .border_color(hsla(0.0, 0.0, 0.0, 0.65))
                                .child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .border(px(1.0))
                                        .border_color(hsla(0.0, 0.0, 1.0, 1.0)),
                                ),
                        );
                        let size_text = format!("{} × {} pt", hw.round() as i32, hh.round() as i32);
                        let label_top = if hy < 28.0 { hy + 8.0 } else { hy - 28.0 };
                        ov = ov.child(
                            div()
                                .absolute()
                                .left(px(hx))
                                .top(px(label_top))
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(4.0))
                                .bg(hsla(0.0, 0.0, 0.0, 0.8))
                                .text_size(px(11.0))
                                .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                                .child(size_text),
                        );
                    }
                }
                if let Some(frame) = &self.shot_frame {
                    if let Some(ptr) = self.shot_pointer {
                        ov = ov.child(self.shot_loupe_el(frame, ptr, shot_vw, shot_vh, cx));
                        let loupe_fmt = if self.shot_loupe_hex {
                            crate::apps::desktop::src::renderer::screenshot::ScreenshotLoupe::LoupeColorFormat::Hex
                        } else {
                            crate::apps::desktop::src::renderer::screenshot::ScreenshotLoupe::LoupeColorFormat::Rgba
                        };
                        let px_label = if self.shot_loupe_hex { "#000000" } else { "rgba(0,0,0,1)" };
                        let valid_loupe_color = crate::apps::desktop::src::main::screenshot::screenshot_overlay_preload::valid_color(px_label);
                        ov = ov.child(
                            div()
                                .absolute()
                                .right(px(12.))
                                .top(px(12.))
                                .child(
                                    crate::apps::desktop::src::renderer::screenshot::ScreenshotLoupe::screenshot_loupe_el(
                                        loupe_fmt,
                                        if valid_loupe_color { px_label } else { "" },
                                        self.shot_loupe_pinned,
                                    ),
                                ),
                        );
                        if let Some((sx, sy, sw, sh)) = self.shot_sel {
                            let rect_val = json!({ "x": sx, "y": sy, "width": sw, "height": sh });
                            if self.shot_loupe_pinned
                                && crate::apps::desktop::src::main::screenshot::screenshot_native::is_pixel_rect(&rect_val)
                            {
                                ov = ov.child(
                                    crate::apps::desktop::src::renderer::pin::PinnedScreenshot::pinned_screenshot_el(
                                        sw,
                                        sh,
                                        self.shot_selected.is_some(),
                                    ),
                                );
                            }
                        }
                    }
                }
                ov = ov.child(
                    div()
                        .absolute()
                        .top_3()
                        .left_3()
                        .px(px(10.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .bg(th.bg)
                        .border(px(1.))
                        .border_color(th.line)
                        .text_size(px(12.))
                        .text_color(th.text)
                        
                        .child(self.tr("screenshot.hint")),
                );
            }
            if self.shot_text_editing.is_some() {
                let (txp, typ) = (self.shot_text_pos.0 / shot_scale, self.shot_text_pos.1 / shot_scale);
                ov = ov.child(
                    div()
                        .absolute()
                        .left(px(txp))
                        .top(px(typ))
                        .w(px(220.0))
                        .p(px(4.0))
                        .rounded(px(6.0))
                        .bg(hsla(0.0, 0.0, 1.0, 0.98))
                        .border(px(1.0))
                        .border_color(hsla(0.0, 0.0, 0.0, 0.25))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_this, _ev: &MouseDownEvent, _window, cx| {
                                cx.stop_propagation();
                            }),
                        )
                        .child(Textarea::new(&self.shot_text_in)),
                );
            }
            if self.shot_phase_edit && !self.shot_manipulating {
                ov = ov.child(self.shot_toolbar_el(window, cx));
            }
            if !self.shot_message.is_empty() && self.shot_message.starts_with('{') {
                if let Ok(insp) = crate::apps::desktop::src::main::screenshot::native_inspect::parse_native_window_inspection(&self.shot_message) {
                    if insp.covered {
                        ov = ov.border_1().border_color(th.warning);
                    }
                }
            }
            if !self.shot_message.is_empty() {
                let copy_val = crate::apps::desktop::src::renderer::components::dialogs::screenshot_guidance_copy::screenshot_guidance_copy_for(
                    if self.locale() == i18n::Locale::Zh { "zh" } else { "en" },
                );
                let guide_notice = copy_val
                    .get("permission")
                    .and_then(|v| v.get("title"))
                    .and_then(Value::as_str)
                    .map(|t| format!("{t} — {}", self.shot_message))
                    .unwrap_or_else(|| self.shot_message.clone());
                let guide_state = crate::apps::desktop::src::renderer::components::dialogs::ScreenshotGuidanceDialog::ScreenshotGuidanceDialogState {
                    guide: Some(crate::apps::desktop::src::renderer::components::dialogs::ScreenshotGuidanceDialog::GuidanceView {
                        capture_id: String::new(),
                        platform: std::env::consts::OS.to_string(),
                        kind: "permission".to_string(),
                        phase: "idle".to_string(),
                        settings_opened: false,
                        can_request: true,
                        can_reveal_app: false,
                        notice: Some(guide_notice),
                    }),
                    restart_confirmation: false,
                    help_open: false,
                    hidden: false,
                    action_failed: false,
                    busy: self.shot_busy,
                    disposed: false,
                    listener_registered: false,
                    locale: self.locale(),
                    events: Vec::new(),
                };
                ov = ov.child(
                    crate::apps::desktop::src::renderer::components::dialogs::ScreenshotGuidanceDialog::screenshot_guidance_dialog_el(
                        &guide_state,
                    ),
                );
            }
            Some(ov.into_any_element())
        } else {
            None
        };
        screenshot_overlay_el
    }

    pub fn sample_loupe_center_rgba(
        frame: &impl crate::apps::desktop::src::renderer::screenshot::loupe_pixels::FrameImage,
        current: crate::apps::desktop::src::renderer::screenshot::loupe_pixels::Point,
        tile: &mut impl crate::apps::desktop::src::renderer::screenshot::loupe_pixels::LoupeTile,
    ) -> [u8; 4] {
        crate::apps::desktop::src::renderer::screenshot::loupe_pixels::read_loupe_tile(frame, current, tile)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShotPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShotRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShotStyle {
    pub color: String,
    pub width: f64,
    pub fill: bool,
    pub font_size: f64,
    pub pixel_size: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShotDrawDrag {
    pub anchor: ShotPoint,
    pub offset: ShotPoint,
    pub pointer: ShotPoint,
    pub start: ShotPoint,
    pub alt_key: bool,
    pub shift_key: bool,
    pub has_dragged: bool,
    pub window: Option<ShotRect>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShotMoveDrag {
    pub start: ShotPoint,
    pub initial: ShotRect,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShotResizeDrag {
    pub handle: String,
    pub start: ShotPoint,
    pub pointer: ShotPoint,
    pub initial: ShotRect,
    pub aspect_ratio: f64,
    pub alt_key: bool,
    pub shift_key: bool,
}

pub trait ScreenshotOverlayHost {
    fn capture_id(&self) -> Option<String>;
    fn source_size(&self) -> (f64, f64);
    fn display_size(&self) -> (f64, f64);
    fn bridge_pointer_enter(&mut self, capture_id: &str);
    fn bridge_band_start(&mut self, capture_id: &str);
    fn bridge_band_end(&mut self, capture_id: &str);
    fn bridge_cancel(&mut self, capture_id: &str);
    fn bridge_edit_text(&mut self, capture_id: &str, command: &str);
    fn bridge_perform(&mut self, capture_id: &str, action: &str, comment: &str) -> Result<(), String>;
    fn bridge_ready(&mut self, capture_id: &str);
    fn bridge_failed(&mut self, capture_id: &str, reason: &str);
    fn editor_has_annotations(&self) -> bool;
    fn editor_is_text_editing(&self) -> bool;
    fn editor_has_object_at(&self, x: f64, y: f64) -> bool;
    fn editor_set_selection(&mut self, rect: &ShotRect);
    fn editor_set_tool(&mut self, tool: &str);
    fn editor_set_style(&mut self, style: &ShotStyle);
    fn editor_commit_style(&mut self);
    fn editor_clear(&mut self);
    fn editor_delete_selection(&mut self) -> bool;
    fn editor_undo(&mut self);
    fn editor_redo(&mut self);
    fn editor_nudge_selection(&mut self, dx: f64, dy: f64) -> bool;
    fn editor_cancel_text_editing(&mut self);
    fn editor_reset(&mut self);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopScreenshotOverlayHost {
    pub capture_id: Option<String>,
    pub source_size: (f64, f64),
    pub display_size: (f64, f64),
    pub has_annotations: bool,
    pub text_editing: bool,
    pub tool: String,
    pub ready_ids: Vec<String>,
    pub failed: Vec<(String, String)>,
}

impl ScreenshotOverlayHost for DesktopScreenshotOverlayHost {
    fn capture_id(&self) -> Option<String> { self.capture_id.clone() }
    fn source_size(&self) -> (f64, f64) { self.source_size }
    fn display_size(&self) -> (f64, f64) { self.display_size }
    fn bridge_pointer_enter(&mut self, _capture_id: &str) {}
    fn bridge_band_start(&mut self, _capture_id: &str) {}
    fn bridge_band_end(&mut self, _capture_id: &str) {}
    fn bridge_cancel(&mut self, _capture_id: &str) {}
    fn bridge_edit_text(&mut self, _capture_id: &str, _command: &str) {}
    fn bridge_perform(&mut self, _capture_id: &str, _action: &str, _comment: &str) -> Result<(), String> {
        Ok(())
    }
    fn bridge_ready(&mut self, capture_id: &str) {
        self.ready_ids.push(capture_id.to_string());
    }
    fn bridge_failed(&mut self, capture_id: &str, reason: &str) {
        self.failed.push((capture_id.to_string(), reason.to_string()));
    }
    fn editor_has_annotations(&self) -> bool { self.has_annotations }
    fn editor_is_text_editing(&self) -> bool { self.text_editing }
    fn editor_has_object_at(&self, _x: f64, _y: f64) -> bool { false }
    fn editor_set_selection(&mut self, _rect: &ShotRect) {}
    fn editor_set_tool(&mut self, tool: &str) { self.tool = tool.to_string(); }
    fn editor_set_style(&mut self, _style: &ShotStyle) {}
    fn editor_commit_style(&mut self) {}
    fn editor_clear(&mut self) { self.has_annotations = false; }
    fn editor_delete_selection(&mut self) -> bool { false }
    fn editor_undo(&mut self) {}
    fn editor_redo(&mut self) {}
    fn editor_nudge_selection(&mut self, _dx: f64, _dy: f64) -> bool { false }
    fn editor_cancel_text_editing(&mut self) { self.text_editing = false; }
    fn editor_reset(&mut self) {
        self.has_annotations = false;
        self.text_editing = false;
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenshotOverlayController {
    pub frame_ready: bool,
    pub phase: String,
    pub tool: String,
    pub line_mode: String,
    pub shape_mode: String,
    pub selected_tool: Option<String>,
    pub selection: Option<ShotRect>,
    pub hover_rect: Option<ShotRect>,
    pub pointer: Option<ShotPoint>,
    pub toolbar_anchor: Option<ShotPoint>,
    pub style: ShotStyle,
    pub comment: String,
    pub preview_enabled: bool,
    pub dragging: bool,
    pub manipulating_selection: bool,
    pub space_pressed: bool,
    pub busy: bool,
    pub message: String,
    pub reselect_armed: bool,
    pub armed_image_only_action: Option<String>,
    pub drawing: Option<ShotDrawDrag>,
    pub moving: Option<ShotMoveDrag>,
    pub resizing: Option<ShotResizeDrag>,
    pub wheel_distance: f64,
    pub last_wheel_time_ms: i64,
    pub frame_bitmap_capture_id: Option<String>,
}

impl ScreenshotOverlayController {
    pub fn hint_keys(binding: &str) -> Vec<String> {
        vec![binding.to_uppercase()]
    }

    pub fn point_from_event(x: f64, y: f64) -> ShotPoint {
        ShotPoint { x, y }
    }

    pub fn update_pointer(&mut self, point: ShotPoint) {
        if !self.frame_ready {
            return;
        }
        self.pointer = Some(point);
    }

    pub fn queue_pointer(&mut self, point: ShotPoint) {
        self.update_pointer(point);
    }

    pub fn on_root_pointer_move(&mut self, host: &mut dyn ScreenshotOverlayHost, x: f64, y: f64, alt_key: bool, shift_key: bool) {
        if self.frame_ready && self.pointer.is_none() {
            if let Some(cid) = host.capture_id() {
                if self.preview_enabled {
                    host.bridge_pointer_enter(&cid);
                }
            }
            self.pointer = Some(Self::point_from_event(x, y));
        }
        if self.moving.is_some() {
            self.update_move(host, x, y);
            return;
        }
        if self.resizing.is_some() {
            self.update_resize(host, x, y, alt_key, shift_key);
            return;
        }
        if self.phase == "select" {
            self.queue_pointer(Self::point_from_event(x, y));
            self.update_drawing(host, x, y, alt_key, shift_key);
        }
    }

    pub fn rebase_drawing(&mut self, alt_key: bool, shift_key: bool) {
        let (Some(drag), Some(rect)) = (self.drawing.as_mut(), self.selection.as_ref()) else {
            return;
        };
        let east = drag.pointer.x + drag.offset.x >= drag.anchor.x;
        let south = drag.pointer.y + drag.offset.y >= drag.anchor.y;
        let corner_x = rect.x + if east { rect.width } else { 0.0 };
        let corner_y = rect.y + if south { rect.height } else { 0.0 };
        drag.anchor = ShotPoint {
            x: rect.x + if alt_key { rect.width / 2.0 } else if east { 0.0 } else { rect.width },
            y: rect.y + if alt_key { rect.height / 2.0 } else if south { 0.0 } else { rect.height },
        };
        drag.offset = ShotPoint {
            x: corner_x - drag.pointer.x,
            y: corner_y - drag.pointer.y,
        };
        drag.alt_key = alt_key;
        drag.shift_key = shift_key;
    }

    pub fn update_drawing(&mut self, host: &dyn ScreenshotOverlayHost, cx: f64, cy: f64, alt_key: bool, shift_key: bool) {
        let (sw, sh) = host.source_size();
        let Some(drag) = self.drawing.as_mut() else {
            return;
        };
        if !drag.has_dragged {
            drag.alt_key = alt_key;
            drag.shift_key = shift_key;
            if (cx - drag.start.x).hypot(cy - drag.start.y) < 4.0 {
                return;
            }
            drag.has_dragged = true;
            self.selection = Some(ShotRect { x: drag.start.x, y: drag.start.y, width: 0.0, height: 0.0 });
        }
        if drag.alt_key != alt_key || drag.shift_key != shift_key {
            self.rebase_drawing(alt_key, shift_key);
        }
        let Some(drag) = self.drawing.as_mut() else {
            return;
        };
        let x1 = drag.anchor.x.min(cx + drag.offset.x).clamp(0.0, sw);
        let y1 = drag.anchor.y.min(cy + drag.offset.y).clamp(0.0, sh);
        let x2 = drag.anchor.x.max(cx + drag.offset.x).clamp(0.0, sw);
        let y2 = drag.anchor.y.max(cy + drag.offset.y).clamp(0.0, sh);
        self.selection = Some(ShotRect { x: x1, y: y1, width: x2 - x1, height: y2 - y1 });
        drag.pointer = ShotPoint { x: cx, y: cy };
    }

    pub fn on_root_pointer_enter(&mut self, host: &mut dyn ScreenshotOverlayHost, x: f64, y: f64) {
        if !self.frame_ready {
            return;
        }
        if let Some(cid) = host.capture_id() {
            if self.preview_enabled {
                host.bridge_pointer_enter(&cid);
            }
        }
        if self.phase == "select" {
            self.queue_pointer(Self::point_from_event(x, y));
        }
    }

    pub fn on_root_pointer_leave(&mut self) {
        if !self.dragging {
            self.pointer = None;
        }
    }

    pub fn on_selection_pointer_down(&mut self, host: &mut dyn ScreenshotOverlayHost, x: f64, y: f64, alt_key: bool, shift_key: bool) {
        if !self.frame_ready || self.phase != "select" {
            return;
        }
        self.preview_enabled = true;
        self.update_pointer(Self::point_from_event(x, y));
        if let Some(cid) = host.capture_id() {
            host.bridge_band_start(&cid);
        }
        let start = ShotPoint { x, y };
        self.drawing = Some(ShotDrawDrag {
            anchor: start.clone(),
            start: start.clone(),
            pointer: start,
            offset: ShotPoint { x: 0.0, y: 0.0 },
            alt_key,
            shift_key,
            has_dragged: false,
            window: self.hover_rect.clone(),
        });
        self.dragging = true;
    }

    pub fn on_selection_pointer_up(&mut self, host: &mut dyn ScreenshotOverlayHost, x: f64, y: f64, alt_key: bool, shift_key: bool) {
        if self.drawing.is_none() {
            return;
        }
        self.update_drawing(host, x, y, alt_key, shift_key);
        let drag = self.drawing.take().unwrap();
        self.dragging = false;
        self.update_pointer(ShotPoint { x, y });
        if !drag.has_dragged {
            self.selection = drag.window;
        }
        if self.selection.as_ref().is_some_and(|r| r.width >= 4.0 && r.height >= 4.0) {
            self.enter_edit(host, (!drag.has_dragged).then_some(ShotPoint { x, y }));
        } else {
            self.selection = None;
            if let Some(cid) = host.capture_id() {
                host.bridge_band_end(&cid);
            }
        }
    }

    pub fn enter_edit(&mut self, host: &mut dyn ScreenshotOverlayHost, anchor: Option<ShotPoint>) {
        let Some(rect) = self.selection.clone() else {
            return;
        };
        if !self.frame_ready {
            return;
        }
        self.toolbar_anchor = anchor.map(|a| ShotPoint {
            x: ((a.x - rect.x) / rect.width.max(1.0)).clamp(0.0, 1.0),
            y: ((a.y - rect.y) / rect.height.max(1.0)).clamp(0.0, 1.0),
        });
        self.phase = "edit".to_string();
        host.editor_set_selection(&rect);
        host.editor_set_tool(&self.tool);
        host.editor_set_style(&self.style);
        self.decode_frame_in_background(host);
    }

    pub fn decode_frame_in_background(&mut self, host: &dyn ScreenshotOverlayHost) {
        self.frame_bitmap_capture_id = host.capture_id();
    }

    pub fn release_frame_bitmap(&mut self) {
        self.frame_bitmap_capture_id = None;
    }

    pub fn reselect(&mut self, host: &mut dyn ScreenshotOverlayHost, force: bool) {
        if !force && host.editor_has_annotations() && !self.reselect_armed {
            self.reselect_armed = true;
            self.message = "screenshot.overlay.reselectConfirm".to_string();
            return;
        }
        self.reselect_armed = false;
        if self.phase == "edit" {
            if let Some(cid) = host.capture_id() {
                host.bridge_band_end(&cid);
            }
        }
        host.editor_clear();
        self.selection = None;
        self.phase = "select".to_string();
        self.toolbar_anchor = None;
        self.tool = "select".to_string();
        self.message.clear();
    }

    pub fn on_selection_pointer_cancel(&mut self, host: &mut dyn ScreenshotOverlayHost) {
        if self.drawing.take().is_some() {
            self.selection = None;
            if let Some(cid) = host.capture_id() {
                host.bridge_band_end(&cid);
            }
        }
        self.dragging = false;
    }

    pub fn begin_resize(&mut self, handle: &str, x: f64, y: f64, alt_key: bool, shift_key: bool) {
        let Some(rect) = self.selection.clone() else {
            return;
        };
        self.manipulating_selection = true;
        self.resizing = Some(ShotResizeDrag {
            handle: handle.to_string(),
            start: ShotPoint { x, y },
            pointer: ShotPoint { x, y },
            aspect_ratio: rect.width / rect.height.max(1.0),
            initial: rect,
            alt_key,
            shift_key,
        });
    }

    pub fn update_resize_at(&mut self, host: &mut dyn ScreenshotOverlayHost, x: f64, y: f64, alt_key: bool, shift_key: bool) {
        let (sw, sh) = host.source_size();
        let (Some(drag), Some(cur)) = (self.resizing.as_mut(), self.selection.as_ref()) else {
            return;
        };
        if drag.alt_key != alt_key || drag.shift_key != shift_key {
            drag.initial = cur.clone();
            drag.start = drag.pointer.clone();
            drag.alt_key = alt_key;
            drag.shift_key = shift_key;
        }
        let dx = x - drag.start.x;
        let dy = y - drag.start.y;
        let mut r = drag.initial.clone();
        if self.space_pressed {
            r.x = (r.x + dx).clamp(0.0, (sw - r.width).max(0.0));
            r.y = (r.y + dy).clamp(0.0, (sh - r.height).max(0.0));
        } else {
            if drag.handle.contains('e') {
                r.width = (r.width + dx).max(4.0);
            }
            if drag.handle.contains('s') {
                r.height = (r.height + dy).max(4.0);
            }
            if drag.handle.contains('w') {
                let next_x = (r.x + dx).min(r.x + r.width - 4.0).max(0.0);
                r.width -= next_x - r.x;
                r.x = next_x;
            }
            if drag.handle.contains('n') {
                let next_y = (r.y + dy).min(r.y + r.height - 4.0).max(0.0);
                r.height -= next_y - r.y;
                r.y = next_y;
            }
        }
        drag.pointer = ShotPoint { x, y };
        self.selection = Some(r.clone());
        host.editor_set_selection(&r);
    }

    pub fn update_resize(&mut self, host: &mut dyn ScreenshotOverlayHost, x: f64, y: f64, alt_key: bool, shift_key: bool) {
        self.update_resize_at(host, x, y, alt_key, shift_key);
    }

    pub fn end_resize(&mut self) {
        self.resizing = None;
        self.manipulating_selection = false;
    }

    pub fn begin_move(&mut self, x: f64, y: f64) {
        let Some(rect) = self.selection.clone() else {
            return;
        };
        self.manipulating_selection = true;
        self.moving = Some(ShotMoveDrag {
            start: ShotPoint { x, y },
            initial: rect,
        });
    }

    pub fn update_move(&mut self, host: &mut dyn ScreenshotOverlayHost, x: f64, y: f64) {
        let (sw, sh) = host.source_size();
        let Some(m) = self.moving.as_ref() else {
            return;
        };
        let next = ShotRect {
            x: (m.initial.x + (x - m.start.x)).clamp(0.0, (sw - m.initial.width).max(0.0)),
            y: (m.initial.y + (y - m.start.y)).clamp(0.0, (sh - m.initial.height).max(0.0)),
            width: m.initial.width,
            height: m.initial.height,
        };
        self.selection = Some(next.clone());
        host.editor_set_selection(&next);
    }

    pub fn end_move(&mut self) {
        self.moving = None;
        self.manipulating_selection = false;
    }

    pub fn on_root_pointer_down(&mut self, host: &dyn ScreenshotOverlayHost, x: f64, y: f64, on_toolbar: bool, editable: bool) {
        if on_toolbar || editable || host.editor_is_text_editing() {
            return;
        }
        if self.phase != "edit" || (!self.space_pressed && self.tool != "select") {
            return;
        }
        let Some(r) = &self.selection else {
            return;
        };
        if x < r.x || y < r.y || x > r.x + r.width || y > r.y + r.height {
            return;
        }
        if !self.space_pressed && host.editor_has_object_at(x, y) {
            return;
        }
        self.begin_move(x, y);
    }

    pub fn on_root_mouse_down(&self) -> bool {
        self.moving.is_some()
    }

    pub fn on_context_menu(&mut self, host: &mut dyn ScreenshotOverlayHost) {
        if self.busy {
            return;
        }
        if host.editor_is_text_editing() {
            host.editor_cancel_text_editing();
        } else if self.tool != "select" {
            self.choose_tool(host, "select");
        } else if self.phase == "edit" {
            self.reselect(host, false);
        } else {
            self.cancel_capture(host);
        }
    }

    pub fn on_wheel(&mut self, host: &mut dyn ScreenshotOverlayHost, delta_y: f64, now_ms: i64) {
        if self.tool == "select" && self.selected_tool.is_none() || self.busy || host.editor_is_text_editing() {
            self.wheel_distance = 0.0;
            return;
        }
        if now_ms - self.last_wheel_time_ms > 200 || self.wheel_distance * delta_y < 0.0 {
            self.wheel_distance = 0.0;
        }
        self.last_wheel_time_ms = now_ms;
        self.wheel_distance += delta_y.clamp(-60.0, 60.0);
        if self.wheel_distance.abs() < 60.0 {
            return;
        }
        let delta = if self.wheel_distance < 0.0 { 1.0 } else { -1.0 };
        self.wheel_distance += delta * 60.0;
        let active = if self.tool == "select" {
            self.selected_tool.as_deref().unwrap_or("select")
        } else {
            self.tool.as_str()
        };
        if active == "text" || active == "number" {
            self.style.font_size = (self.style.font_size + delta).clamp(12.0, 72.0);
        } else if active == "mosaic" {
            self.style.pixel_size = (self.style.pixel_size + delta).clamp(6.0, 48.0);
        } else {
            self.style.width = (self.style.width + delta).clamp(1.0, 16.0);
        }
        self.commit_style(host);
    }

    pub fn choose_tool(&mut self, host: &mut dyn ScreenshotOverlayHost, next: &str) {
        self.wheel_distance = 0.0;
        self.reselect_armed = false;
        self.message.clear();
        self.tool = if self.tool == next { "select".to_string() } else { next.to_string() };
        if next == "line" || next == "arrow" {
            self.line_mode = next.to_string();
        }
        if next == "rect" || next == "ellipse" {
            self.shape_mode = next.to_string();
        }
        host.editor_set_tool(&self.tool);
        host.editor_set_style(&self.style);
    }

    pub fn current_tool(&self, next: &str) -> String {
        if next == "rect" {
            self.shape_mode.clone()
        } else if next == "arrow" {
            self.line_mode.clone()
        } else {
            next.to_string()
        }
    }

    pub fn choose_shape_mode(&mut self, host: &mut dyn ScreenshotOverlayHost, value: &str) {
        let next = if value == "ellipse" { "ellipse" } else { "rect" };
        if self.tool != next {
            self.choose_tool(host, next);
        }
    }

    pub fn choose_line_mode(&mut self, host: &mut dyn ScreenshotOverlayHost, value: &str) {
        let next = if value == "line" { "line" } else { "arrow" };
        if self.tool != next {
            self.choose_tool(host, next);
        }
    }

    pub fn choose_color(&mut self, host: &mut dyn ScreenshotOverlayHost, color: &str) {
        self.style.color = color.to_string();
        self.commit_style(host);
    }

    pub fn commit_style(&self, host: &mut dyn ScreenshotOverlayHost) {
        host.editor_commit_style();
    }

    pub fn undo(&self, host: &mut dyn ScreenshotOverlayHost) {
        host.editor_undo();
    }

    pub fn redo(&self, host: &mut dyn ScreenshotOverlayHost) {
        host.editor_redo();
    }

    pub fn delete_annotations(&self, host: &mut dyn ScreenshotOverlayHost) {
        if self.busy {
            return;
        }
        if self.selected_tool.is_none() {
            host.editor_clear();
        } else {
            let _ = host.editor_delete_selection();
        }
    }

    pub fn on_root_double_click(&mut self, host: &mut dyn ScreenshotOverlayHost, x: f64, y: f64, on_chrome: bool) {
        if self.space_pressed || self.phase != "edit" || self.tool != "select" || on_chrome {
            return;
        }
        if host.editor_is_text_editing() || host.editor_has_object_at(x, y) {
            return;
        }
        if let Some(r) = &self.selection {
            if x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height {
                self.perform(host, "add");
            }
        }
    }

    pub fn is_editable_key_target(tag: &str, content_editable: bool) -> bool {
        tag.eq_ignore_ascii_case("input") || tag.eq_ignore_ascii_case("textarea") || content_editable
    }

    pub fn on_comment_keydown(&mut self, host: &mut dyn ScreenshotOverlayHost, key: &str, has_modifier: bool) {
        if !has_modifier && key == "Enter" {
            self.perform(host, "add");
        }
    }

    pub fn perform(&mut self, host: &mut dyn ScreenshotOverlayHost, action: &str) {
        let Some(cid) = host.capture_id() else {
            return;
        };
        if self.selection.is_none() || self.busy {
            return;
        }
        if action != "add" && !self.comment.trim().is_empty() && self.armed_image_only_action.as_deref() != Some(action) {
            self.armed_image_only_action = Some(action.to_string());
            self.message = "screenshot.overlay.imageOnly".to_string();
            return;
        }
        self.armed_image_only_action = None;
        self.message.clear();
        self.busy = true;
        let comment = if action == "add" { self.comment.trim() } else { "" };
        if host.bridge_perform(&cid, action, comment).is_err() {
            self.message = "screenshot.overlay.failed".to_string();
        }
        self.busy = false;
    }

    pub fn handle_key(&mut self, host: &mut dyn ScreenshotOverlayHost, key: &str, modifier: bool, shift: bool, alt: bool, editable: bool) {
        if key == "Escape" {
            self.cancel_capture(host);
            return;
        }
        if host.editor_is_text_editing() || editable {
            if modifier && !alt {
                if let Some(cid) = host.capture_id() {
                    let cmd = match key.to_ascii_lowercase().as_str() {
                        "a" => Some("selectAll"),
                        "c" => Some("copy"),
                        "x" => Some("cut"),
                        "v" => Some("paste"),
                        "z" => Some(if shift { "redo" } else { "undo" }),
                        "y" => Some("redo"),
                        _ => None,
                    };
                    if let Some(cmd) = cmd {
                        host.bridge_edit_text(&cid, cmd);
                    }
                }
            }
            return;
        }
        if key == " " && self.frame_ready && !modifier && !self.busy {
            self.set_space_pressed(true);
            return;
        }
        if key == "Alt" || key == "Shift" {
            self.update_gesture_modifiers(host, alt, shift);
            return;
        }
        if self.dragging || self.manipulating_selection {
            return;
        }
        let lower = key.to_ascii_lowercase();
        if modifier && lower == "z" {
            if shift { self.redo(host); } else { self.undo(host); }
            return;
        }
        if modifier && lower == "y" {
            self.redo(host);
            return;
        }
        if self.phase == "edit" {
            if modifier && lower == "c" { self.perform(host, "copy"); return; }
            if modifier && lower == "s" { self.perform(host, "save"); return; }
            if modifier && lower == "t" { self.perform(host, "pin"); return; }
            if key == "Enter" && !modifier && !alt && !shift { self.perform(host, "add"); return; }
            if key == "Delete" || key == "Backspace" { let _ = host.editor_delete_selection(); return; }
            if matches!(key, "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown") {
                let step = if shift { 10.0 } else { 1.0 };
                let (dx, dy) = match key {
                    "ArrowLeft" => (-step, 0.0),
                    "ArrowRight" => (step, 0.0),
                    "ArrowUp" => (0.0, -step),
                    _ => (0.0, step),
                };
                if !host.editor_nudge_selection(dx, dy) {
                    if let Some(mut r) = self.selection.clone() {
                        let (sw, sh) = host.source_size();
                        r.x = (r.x + dx).clamp(0.0, (sw - r.width).max(0.0));
                        r.y = (r.y + dy).clamp(0.0, (sh - r.height).max(0.0));
                        self.selection = Some(r.clone());
                        host.editor_set_selection(&r);
                    }
                }
                return;
            }
            if !modifier {
                let mapped = match lower.as_str() {
                    "v" => Some("select"),
                    "r" => Some("rect"),
                    "o" => Some("ellipse"),
                    "l" => Some("line"),
                    "a" => Some("arrow"),
                    "p" => Some("pen"),
                    "t" => Some("text"),
                    "n" => Some("number"),
                    "m" => Some("mosaic"),
                    _ => None,
                };
                if let Some(tool) = mapped {
                    self.choose_tool(host, tool);
                }
            }
        } else if key == "Enter" && !modifier && !alt && !shift {
            if let Some(h) = self.hover_rect.clone() {
                if let Some(cid) = host.capture_id() {
                    host.bridge_band_start(&cid);
                }
                self.selection = Some(h);
                self.enter_edit(host, self.pointer.clone());
            }
        }
    }

    pub fn handle_key_up(&mut self, host: &mut dyn ScreenshotOverlayHost, key: &str, alt: bool, shift: bool) {
        if key == " " {
            self.set_space_pressed(false);
        }
        if key == "Alt" || key == "Shift" {
            self.update_gesture_modifiers(host, alt, shift);
        }
    }

    pub fn update_gesture_modifiers(&mut self, host: &mut dyn ScreenshotOverlayHost, alt: bool, shift: bool) {
        if let Some(d) = self.drawing.as_ref() {
            let p = d.pointer.clone();
            self.update_drawing(host, p.x, p.y, alt, shift);
        }
        if let Some(r) = self.resizing.as_ref() {
            let p = r.pointer.clone();
            self.update_resize_at(host, p.x, p.y, alt, shift);
        }
    }

    pub fn set_space_pressed(&mut self, pressed: bool) {
        if pressed == self.space_pressed {
            return;
        }
        if let Some(d) = self.drawing.as_ref() {
            let (a, s) = (d.alt_key, d.shift_key);
            self.rebase_drawing(a, s);
        }
        if let (Some(r), Some(sel)) = (self.resizing.as_mut(), self.selection.as_ref()) {
            r.initial = sel.clone();
            r.start = r.pointer.clone();
        }
        self.space_pressed = pressed;
    }

    pub fn reset_gesture(&mut self, host: &mut dyn ScreenshotOverlayHost) {
        self.set_space_pressed(false);
        self.on_selection_pointer_cancel(host);
        self.end_resize();
        self.end_move();
    }

    pub fn on_lost_pointer_capture(&mut self, host: &mut dyn ScreenshotOverlayHost, buttons: u32, x: f64, y: f64) {
        if self.drawing.is_none() && self.moving.is_none() && self.resizing.is_none() {
            return;
        }
        if buttons == 0 {
            self.on_selection_pointer_up(host, x, y, false, false);
            self.end_resize();
            self.end_move();
        } else {
            self.reset_gesture(host);
        }
    }

    pub fn on_focus_in(&mut self, editable: bool) {
        if editable {
            self.set_space_pressed(false);
        }
    }

    pub fn on_toolbar_click(&self, detail: u32) -> bool {
        detail != 0
    }

    pub fn cancel_capture(&self, host: &mut dyn ScreenshotOverlayHost) {
        if let Some(cid) = host.capture_id() {
            host.bridge_cancel(&cid);
        }
    }

    pub fn set_context(&mut self, host: &mut dyn ScreenshotOverlayHost, has_context: bool, initial_pointer: Option<ShotPoint>) {
        self.frame_ready = false;
        self.phase = "select".to_string();
        self.selection = None;
        self.pointer = None;
        self.preview_enabled = true;
        self.comment.clear();
        self.busy = false;
        self.toolbar_anchor = None;
        self.message.clear();
        self.tool = "select".to_string();
        self.line_mode = "arrow".to_string();
        self.shape_mode = "rect".to_string();
        self.selected_tool = None;
        self.moving = None;
        self.resizing = None;
        self.manipulating_selection = false;
        self.drawing = None;
        self.dragging = false;
        self.space_pressed = false;
        self.reselect_armed = false;
        self.armed_image_only_action = None;
        host.editor_reset();
        self.release_frame_bitmap();
        if !has_context {
            return;
        }
        self.frame_ready = true;
        if let Some(p) = initial_pointer {
            self.update_pointer(p);
        }
        if let Some(cid) = host.capture_id() {
            host.bridge_ready(&cid);
        }
    }
}
