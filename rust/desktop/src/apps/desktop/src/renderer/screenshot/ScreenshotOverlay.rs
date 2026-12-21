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
                                        if sel.2 >= 8.0 * scale && sel.3 >= 8.0 * scale {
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
                                    let _ = this
                                        .cmd_tx
                                        .send(UiCmd::ScreenshotAttachRegion(phys_x, phys_y, phys_w, phys_h));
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
                        .bg(th.raised)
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
            Some(ov.into_any_element())
        } else {
            None
        };
        screenshot_overlay_el
    }
}
