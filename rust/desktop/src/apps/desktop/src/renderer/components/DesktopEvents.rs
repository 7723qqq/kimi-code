//! Ported from apps/desktop/src/renderer/components/DesktopEvents.ts (root pointer/key event handlers).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

impl Desktop {
    pub(crate) fn render_root_mouse_down(this: &mut Self, cx: &mut Context<Self>) {
                    let mut changed = false;
                    if this.transcript_selection.borrow().menu {
                        this.transcript_selection.borrow_mut().clear();
                        changed = true;
                    }
                    if this.dock_panel.is_some() {
                        this.set_dock_task_open(None); this.dock_panel = None;
                        this.goal_editing = false;
                        this.dock_goal_confirm = false;
                        changed = true;
                    }
                    if this.show_attach_menu {
                        this.show_attach_menu = false;
                        changed = true;
                    }
                    if this.show_perm_menu {
                        this.show_perm_menu = false;
                        changed = true;
                    }
                    if this.show_model_menu {
                        this.show_model_menu = false;
                        changed = true;
                    }
                    if this.titlebar_menu_open.is_some() {
                        this.titlebar_menu_open = None;
                        changed = true;
                    }
                    if this.show_view_menu {
                        this.show_view_menu = false;
                        changed = true;
                    }
                    if this.show_session_menu {
                        this.show_session_menu = false;
                        changed = true;
                    }
                    if this.show_openin_menu {
                        this.show_openin_menu = false;
                        changed = true;
                    }
                    if this.show_session_info {
                        this.show_session_info = false;
                        changed = true;
                    }
                    if this.panel_add_open {
                        this.panel_add_open = false;
                        changed = true;
                    }
                    if this.panel_ctx_menu.is_some() {
                        this.panel_ctx_menu = None;
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
    }

    pub(crate) fn render_mouse_move(this: &mut Self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
                if ev.pressed_button == Some(MouseButton::Left) {
                    if this.files_tree_resize_move(ev.position, cx) { return; }
                } else {
                    this.files_tree_resize_finish(cx);
                }
                if !this.screenshot_active && this.transcript_selection.borrow().dragging {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.transcript_selection.borrow_mut().extend_to(ev.position);
                        this.transcript_drag_scroll(window, cx);
                        cx.notify();
                    } else { this.finish_transcript_selection(ev.position, window, cx); }
                    return;
                }
                if this.sheet_drag.is_some() {
                    let (start_y, last_y, last_t, vel) = this.sheet_drag.take().unwrap();
                    let y = f32::from(ev.position.y);
                    let now = std::time::Instant::now();
                    let dt = now.duration_since(last_t).as_secs_f32() * 1000.0;
                    let velocity = if dt > 0.0 { (y - last_y) / dt } else { vel };
                    this.sheet_drag = Some((start_y, y, now, velocity));
                    this.sheet_drag_offset = (y - start_y).max(0.0);
                    cx.notify();
                    return;
                }
                if this.screenshot_active {
                    let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                    let vp = window.viewport_size();
                    this.shot_viewport = (f32::from(vp.width), f32::from(vp.height));
                    let prev_pointer = this.shot_pointer;
                    this.shot_pointer = Some(pos);
                    this.shot_loupe_copied = false;
                    if !this.shot_phase_edit && this.shot_frame.is_some() {
                        let (disp_w, disp_h) = this.shot_viewport;
                        let loupe_scale = shot_loupe_scale(disp_w, disp_h);
                        let near = |p: (f32, f32), margin: f32, lp: (f32, f32)| {
                            p.0 >= lp.0 - margin
                                && p.0 <= lp.0 + SHOT_LOUPE_SIZE * loupe_scale + margin
                                && p.1 >= lp.1 - margin
                                && p.1 <= lp.1 + SHOT_LOUPE_PANEL_H * loupe_scale + margin
                        };
                        if this.shot_loupe_pinned {
                            if !near(pos, 24.0, this.shot_loupe_pos) {
                                this.shot_loupe_pinned = false;
                                this.shot_loupe_pos = shot_loupe_position(pos, disp_w, disp_h);
                            }
                        } else if prev_pointer.is_some() && near(pos, 12.0, this.shot_loupe_pos) {
                            this.shot_loupe_pinned = true;
                        } else {
                            this.shot_loupe_pos = shot_loupe_position(pos, disp_w, disp_h);
                        }
                    }
                    let scale = this.shot_frame_scale.max(0.1);
                    let frame_pt = (pos.0 * scale, pos.1 * scale);
                    if !this.shot_phase_edit {
                        let space = this.shot_space;
                        let alt_down = this.shot_alt_down;
                        let shift_down = this.shot_shift_down;
                        if let Some(d) = &mut this.screenshot_drag {
                            if space {
                                if let Some(sel) = this.shot_sel {
                                    let delta = ((pos.0 - d.2) * scale, (pos.1 - d.3) * scale);
                                    if let Some(frame) = &this.shot_frame {
                                        let bounds = (0.0, 0.0, frame.w as f32, frame.h as f32);
                                        this.shot_sel = Some(shot_move_rect(sel, delta, bounds));
                                    }
                                }
                            }
                            d.2 = pos.0;
                            d.3 = pos.1;
                            if this.shot_frame.is_some() {
                                let start = (d.0 * scale, d.1 * scale);
                                let cur = (pos.0 * scale, pos.1 * scale);
                                if ((cur.0 - start.0).abs() >= 8.0 && (cur.1 - start.1).abs() >= 8.0)
                                    || this.shot_sel.is_some()
                                {
                                    if let Some(frame) = &this.shot_frame {
                                        let bounds = (0.0, 0.0, frame.w as f32, frame.h as f32);
                                        let aspect = if shift_down { Some(1.0) } else { None };
                                        this.shot_sel = Some(shot_draw_rect(start, cur, bounds, alt_down, aspect));
                                    }
                                }
                            }
                        }
                        cx.notify();
                        return;
                    }
                    if this.shot_drawing.is_some() {
                        let shift = this.shot_shift_down;
                        this.shot_update_drawing(frame_pt, shift);
                    } else if let Some(id) = this.shot_dragging_ann {
                        if let Some(prev) = prev_pointer {
                            let delta = ((pos.0 - prev.0) * scale, (pos.1 - prev.1) * scale);
                            if let Some(a) = this.shot_annotations.iter_mut().find(|a| a.id == id) {
                                a.translate(delta.0, delta.1);
                            }
                        }
                    } else if let Some((start_pos, initial_sel)) = this.shot_moving_sel {
                        let delta = ((pos.0 - start_pos.0) * scale, (pos.1 - start_pos.1) * scale);
                        if let Some(frame) = &this.shot_frame {
                            let bounds = (0.0, 0.0, frame.w as f32, frame.h as f32);
                            this.shot_sel = Some(shot_move_rect(initial_sel, delta, bounds));
                        }
                    } else if let Some((handle, start_pos, initial_sel, aspect_ratio, alt_d, shift_d)) =
                        this.shot_resizing_sel.clone()
                    {
                        let delta = ((pos.0 - start_pos.0) * scale, (pos.1 - start_pos.1) * scale);
                        if this.shot_space {
                            if let Some(frame) = &this.shot_frame {
                                let bounds = (0.0, 0.0, frame.w as f32, frame.h as f32);
                                this.shot_sel = Some(shot_move_rect(initial_sel, delta, bounds));
                            }
                        } else if let Some(frame) = &this.shot_frame {
                            let bounds = (0.0, 0.0, frame.w as f32, frame.h as f32);
                            let aspect = if shift_d { Some(aspect_ratio) } else { None };
                            this.shot_sel = Some(shot_resize_rect(initial_sel, &handle, delta, bounds, alt_d, aspect));
                        }
                    }
                    cx.notify();
                    return;
                }
                if this.dragging_sidebar {
                    let vw = f32::from(window.viewport_size().width);
                    let cap = (vw - (320.0 + if this.panel_open { 320.0 } else { 0.0 }))
                        .max(220.0)
                        .min(480.0);
                    this.sidebar_width = f32::from(ev.position.x).clamp(220.0, cap);
                    cx.notify();
                } else if this.dragging_panel {
                    let vw = f32::from(window.viewport_size().width);
                    let side = if this.sidebar_collapsed {
                        0.0
                    } else {
                        this.sidebar_width
                    };
                    let maxp = (vw - side - 320.0).max(320.0);
                    this.preview_width =
                        (vw - f32::from(ev.position.x)).clamp(320.0, maxp);
                    cx.notify();
                } else if this.dragging_terminal {
                    let win_h = f32::from(window.viewport_size().height);
                    let y = f32::from(ev.position.y);
                    this.term_panel_height =
                        this.clamp_terminal_height(win_h, win_h - y);
                    cx.notify();
                }
    }

    pub(crate) fn render_mouse_up(this: &mut Self, _ev: &MouseUpEvent, _w: &mut Window, cx: &mut Context<Self>) {
                    if _ev.button == MouseButton::Left {
                        this.files_tree_resize_finish(cx);
                        this.finish_transcript_selection(_ev.position, _w, cx);
                    }
                    if let Some((start_y, _last_y, last_t, vel)) = this.sheet_drag.take() {
                        let y = f32::from(_ev.position.y);
                        let dy = y - start_y;
                        let offset = dy.max(0.0);
                        let idle_ms = last_t.elapsed().as_secs_f32() * 1000.0;
                        let release = sheet_release_velocity(vel, idle_ms);
                        this.sheet_drag_offset = 0.0;
                        if dy.abs() < 4.0 || sheet_should_close(offset, release, 0.0) {
                            this.mobile_close_sheets();
                        }
                        cx.notify();
                        return;
                    }
                    if this.dragging_sidebar || this.dragging_panel || this.dragging_terminal {
                        let was_panel_drag = this.dragging_panel;
                        let width = this.preview_width;
                        let was_term_drag = this.dragging_terminal;
                        let term_h = this.term_panel_height;
                        this.dragging_sidebar = false;
                        this.dragging_panel = false;
                        this.dragging_terminal = false;
                        if was_panel_drag && width > 0.0 {
                            this.tm_write_pref("previewWidth", json!(width));
                        }
                        if was_term_drag {
                            this.tm_write_pref(
                                "kimi-web.terminal-panel-height",
                                json!(term_h),
                            );
                        }
                        cx.notify();
                    }
    }

    pub(crate) fn render_key_up(this: &mut Self, ev: &KeyUpEvent, _w: &mut Window, cx: &mut Context<Self>) {
                if !this.screenshot_active {
                    return;
                }
                let ks = &ev.keystroke;
                let lower = ks.key.to_lowercase();
                if ks.key == " " {
                    this.shot_space = false;
                }
                this.shot_alt_down = ks.modifiers.alt;
                this.shot_shift_down = ks.modifiers.shift;
                if lower == "shift" {
                    if this.shot_loupe_shift_armed
                        && this.screenshot_drag.is_none()
                        && !this.shot_phase_edit
                    {
                        this.shot_loupe_hex = !this.shot_loupe_hex;
                        this.shot_loupe_copied = false;
                    }
                    this.shot_loupe_shift_armed = false;
                }
                if lower == "shift" || lower == "alt" {
                    if let Some((handle, _start, _init, aspect, _a, _s)) = this.shot_resizing_sel.clone() {
                        if let (Some(sel), Some(ptr)) = (this.shot_sel, this.shot_pointer) {
                            this.shot_resizing_sel = Some((
                                handle,
                                ptr,
                                sel,
                                aspect,
                                this.shot_alt_down,
                                this.shot_shift_down,
                            ));
                        }
                    }
                }
                cx.notify();
    }

    pub(crate) fn render_key_down(this: &mut Self, ev: &KeyDownEvent, _w: &mut Window, cx: &mut Context<Self>) {
                if crate::packages::app_ui::src::components::ui::Dialog::dispatch_native_dialog_keydown(ev, _w, cx) { return; }
                if !this.screenshot_active && this.transcript_selection_key_down(ev, _w, cx) { return; }
                let ks = &ev.keystroke;
                if this.goal_optimize.open
                    && ks.key.eq_ignore_ascii_case("escape")
                {
                    if this.goal_optimize.can_dismiss_on_overlay() {
                        this.goal_optimize.close();
                        this.goal_opt_active_other_qid = None;
                        this.agent_prefill_pending
                            .push((this.goal_opt_other_in.clone(), String::new()));
                        cx.notify();
                    }
                    return;
                }
                if this.browser_annotation_discard_pending.is_some()
                    && ks.key.eq_ignore_ascii_case("escape")
                {
                    this.browser_annotation_resolve_discard(false, cx);
                    return;
                }
                if this.media_viewer.is_some() {
                    if ks.key.eq_ignore_ascii_case("escape") {
                        if this.media_ctx_menu.is_some() {
                            this.media_ctx_menu = None;
                        } else {
                            this.media_viewer = None;
                        }
                        cx.notify();
                        return;
                    }
                    if ks.key.eq_ignore_ascii_case("arrowleft")
                        || ks.key.eq_ignore_ascii_case("left")
                    {
                        this.media_viewer_nav(-1, cx);
                        return;
                    }
                    if ks.key.eq_ignore_ascii_case("arrowright")
                        || ks.key.eq_ignore_ascii_case("right")
                    {
                        this.media_viewer_nav(1, cx);
                        return;
                    }
                }
                if this.screenshot_active {
                    let lower = ks.key.to_lowercase();
                    let modifier = ks.modifiers.control || ks.modifiers.platform;
                    let alt_down = ks.modifiers.alt;
                    let shift_down = ks.modifiers.shift;
                    this.shot_alt_down = alt_down;
                    this.shot_shift_down = shift_down;
                    if this.shot_text_editing.is_some() {
                        if lower == "enter" && !modifier && !alt_down {
                            this.shot_commit_text(cx);
                            cx.notify();
                        } else if lower == "escape" {
                            this.shot_cancel_text(cx);
                            cx.notify();
                        }
                        return;
                    }
                    let comment_focused = this
                        .shot_comment_in
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(_w);
                    if comment_focused {
                        if lower == "enter" && !modifier && !alt_down && !shift_down {
                            this.shot_perform(ShotAction::Add, _w, cx);
                        }
                        return;
                    }
                    if lower == "escape" {
                        this.shot_close();
                        cx.notify();
                        return;
                    }
                    if ks.key == " " {
                        if !modifier && !this.shot_busy {
                            this.shot_space = true;
                            cx.notify();
                        }
                        return;
                    }
                    if lower == "alt" || lower == "shift" {
                        if lower == "shift" {
                            this.shot_loupe_shift_armed = !ks.modifiers.control
                                && !ks.modifiers.platform
                                && !alt_down
                                && this.screenshot_drag.is_none()
                                && !this.shot_phase_edit;
                        }
                        if let Some((handle, _start, _init, aspect, _a, _s)) = this.shot_resizing_sel.clone() {
                            if let (Some(sel), Some(ptr)) = (this.shot_sel, this.shot_pointer) {
                                this.shot_resizing_sel =
                                    Some((handle, ptr, sel, aspect, alt_down, shift_down));
                            }
                        }
                        cx.notify();
                        return;
                    }
                    if this.screenshot_drag.is_some() || this.shot_drawing.is_some() || this.shot_manipulating {
                        return;
                    }
                    if modifier && lower == "z" {
                        if shift_down {
                            this.shot_redo();
                        } else {
                            this.shot_undo();
                        }
                        cx.notify();
                        return;
                    }
                    if modifier && lower == "y" {
                        this.shot_redo();
                        cx.notify();
                        return;
                    }
                    if this.shot_phase_edit {
                        if modifier && lower == "c" {
                            this.shot_perform(ShotAction::Copy, _w, cx);
                            return;
                        }
                        if modifier && lower == "s" {
                            this.shot_perform(ShotAction::Save, _w, cx);
                            return;
                        }
                        if modifier && lower == "t" {
                            this.shot_perform(ShotAction::Pin, _w, cx);
                            return;
                        }
                        if lower == "enter" && !modifier && !alt_down && !shift_down {
                            this.shot_perform(ShotAction::Add, _w, cx);
                            return;
                        }
                        if lower == "delete" || lower == "backspace" {
                            this.shot_delete_selected();
                            cx.notify();
                            return;
                        }
                        if matches!(lower.as_str(), "arrowleft" | "arrowright" | "arrowup" | "arrowdown") {
                            let step = if shift_down { 10.0 } else { 1.0 };
                            let delta = (
                                if lower == "arrowleft" {
                                    -step
                                } else if lower == "arrowright" {
                                    step
                                } else {
                                    0.0
                                },
                                if lower == "arrowup" {
                                    -step
                                } else if lower == "arrowdown" {
                                    step
                                } else {
                                    0.0
                                },
                            );
                            if !this.shot_nudge_selected(delta.0, delta.1) {
                                if let (Some(sel), Some(frame)) = (this.shot_sel, &this.shot_frame) {
                                    let bounds = (0.0, 0.0, frame.w as f32, frame.h as f32);
                                    this.shot_sel = Some(shot_move_rect(sel, delta, bounds));
                                }
                            }
                            cx.notify();
                            return;
                        }
                        if !modifier {
                            let tool = match lower.as_str() {
                                "v" => Some(ShotTool::Select),
                                "r" => Some(ShotTool::Rect),
                                "o" => Some(ShotTool::Ellipse),
                                "l" => Some(ShotTool::Line),
                                "a" => Some(ShotTool::Arrow),
                                "p" => Some(ShotTool::Pen),
                                "t" => Some(ShotTool::Text),
                                "n" => Some(ShotTool::Number),
                                "m" => Some(ShotTool::Mosaic),
                                _ => None,
                            };
                            if let Some(tool) = tool {
                                this.shot_choose_tool(tool);
                                cx.notify();
                                return;
                            }
                        }
                    } else if lower == "enter" && !modifier && !alt_down && !shift_down {
                        if let Some(cand) = this.shot_hover_rect() {
                            let scale = f32::from(_w.scale_factor());
                            let sel = shot_source_rect_pt(cand, scale);
                            if sel.2 >= 8.0 * scale && sel.3 >= 8.0 * scale {
                                this.shot_sel = Some(sel);
                                this.shot_begin_edit(_w, cx);
                                cx.notify();
                            }
                        }
                        return;
                    } else if !modifier && !alt_down && lower == "c" && !ev.is_held {
                        this.shot_copy_color_now(cx);
                        cx.notify();
                        return;
                    }
                }
                if (this.panel_add_open || this.panel_ctx_menu.is_some())
                    && ks.key.eq_ignore_ascii_case("escape")
                {
                    this.panel_add_open = false;
                    this.panel_ctx_menu = None;
                    cx.notify();
                    return;
                }
                if this.shortcut_recording {
                    if ks.key.eq_ignore_ascii_case("escape") {
                        this.shortcut_recording = false;
                        cx.notify();
                        return;
                    }
                    let key_norm = if ks.key == " " {
                        "space".to_string()
                    } else {
                        ks.key.to_lowercase()
                    };
                    if !matches!(
                        key_norm.as_str(),
                        "control"
                            | "controlleft"
                            | "controlright"
                            | "shift"
                            | "shiftleft"
                            | "shiftright"
                            | "alt"
                            | "altleft"
                            | "altright"
                            | "meta"
                            | "command"
                            | "super"
                    ) {
                        let mut parts: Vec<String> = Vec::new();
                        if ks.modifiers.control {
                            parts.push("mod".to_string());
                        }
                        if ks.modifiers.alt {
                            parts.push("alt".to_string());
                        }
                        if ks.modifiers.shift {
                            parts.push("shift".to_string());
                        }
                        parts.push(key_norm);
                        let binding = parts.join("+");
                        if let Some(edit_id) = this.shortcut_edit_for.clone() {
                            let reserved = crate::apps::desktop::src::renderer::lib::shortcutSettings::is_reserved_binding(&binding, &edit_id);
                            if reserved {
                                this.settings_error = Some("该组合为保留键".into());
                            } else if let Some(kind) =
                                shortcut_binding_validation(&binding, &edit_id)
                            {
                                this.settings_error = Some(
                                    if kind == "notGlobal" {
                                        "该组合无法注册为系统全局快捷键"
                                    } else {
                                        "该组合不被接受（全局动作需功能键或带修饰键）"
                                    }
                                    .into(),
                                );
                            } else {
                                let defaults = shortcut_defaults();
                                let current_overrides = this
                                    .settings_data
                                    .get("shortcuts")
                                    .and_then(|d| d.get("overrides"))
                                    .cloned()
                                    .unwrap_or_else(|| json!({}));
                                let conflict = defaults.as_object().map(|obj| {
                                    obj.iter().any(|(oid, v)| {
                                        if oid == &edit_id {
                                            return false;
                                        }
                                        let ob = match current_overrides.get(oid) {
                                            Some(Value::Null) => None,
                                            Some(Value::String(s2)) => Some(s2.clone()),
                                            _ => v
                                                .get("binding")
                                                .and_then(|b| b.as_str())
                                                .map(|x| x.to_string()),
                                        };
                                        let eq = ob
                                            .as_deref()
                                            .map(|b| normalize_binding(b) == normalize_binding(&binding))
                                            .unwrap_or(false);
                                        eq || (oid == "composer.send"
                                            && normalize_binding(&binding) == "mod+enter")
                                    })
                                }).unwrap_or(false);
                                if conflict {
                                    this.settings_error = Some("该绑定已被其他动作占用".into());
                                } else {
                                    let mut next = current_overrides.clone();
                                    if let Some(obj) = next.as_object_mut() {
                                        obj.insert(edit_id.clone(), Value::String(binding.clone()));
                                    }
                                    this.shortcut_edit_for = None;
                                    this.settings_local(
                                        "shortcuts",
                                        "shortcut-overrides.json",
                                        next,
                                        cx,
                                    );
                                }
                            }
                        }
                    }
                    this.shortcut_recording = false;
                    cx.notify();
                    return;
                }
                if !this.context_detail_id.is_empty()
                    && this.panel_open
                    && this.panel_page == PanelPage::Context
                    && !ks.modifiers.control
                    && !ks.modifiers.alt
                    && !ks.modifiers.platform
                    && !ks.modifiers.shift
                    && (ks.key.eq_ignore_ascii_case("left")
                        || ks.key.eq_ignore_ascii_case("arrowleft")
                        || ks.key.eq_ignore_ascii_case("right")
                        || ks.key.eq_ignore_ascii_case("arrowright"))
                {
                    let text_focused = this.input.read(cx).focus_handle(cx).is_focused(_w)
                        || this.feedback_input.read(cx).focus_handle(cx).is_focused(_w)
                        || this.search_input.read(cx).focus_handle(cx).is_focused(_w)
                        || this.find_input.read(cx).focus_handle(cx).is_focused(_w)
                        || this.rename_input.read(cx).focus_handle(cx).is_focused(_w)
                        || this.side_input.read(cx).focus_handle(cx).is_focused(_w)
                        || this.browser_input.read(cx).focus_handle(cx).is_focused(_w)
                        || this.goal_input.read(cx).focus_handle(cx).is_focused(_w)
                        || this.goal_edit_in.read(cx).focus_handle(cx).is_focused(_w)
                        || this.compact_input.read(cx).focus_handle(cx).is_focused(_w)
                        || this
                            .goal_queue_objective_in
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(_w)
                        || this
                            .goal_queue_criterion_in
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(_w);
                    if !text_focused {
                        let throttled = this
                            .context_last_nav
                            .map(|t| t.elapsed() < std::time::Duration::from_millis(160))
                            .unwrap_or(false);
                        cx.stop_propagation();
                        if !throttled {
                            this.context_last_nav = Some(std::time::Instant::now());
                            let direction = if ks.key.eq_ignore_ascii_case("left")
                                || ks.key.eq_ignore_ascii_case("arrowleft")
                            {
                                -1
                            } else {
                                1
                            };
                            this.context_navigate(direction, cx);
                        }
                        return;
                    }
                }
                if this.panel_open
                    && this.pending.is_none()
                    && !this.panel_tabs.is_empty()
                    && this.panel_page != PanelPage::Settings
                    && !ks.modifiers.control
                    && !ks.modifiers.platform
                {
                    let is_left = ks.key.eq_ignore_ascii_case("left")
                        || ks.key.eq_ignore_ascii_case("arrowleft");
                    let is_right = ks.key.eq_ignore_ascii_case("right")
                        || ks.key.eq_ignore_ascii_case("arrowright");
                    let is_home = ks.key.eq_ignore_ascii_case("home");
                    let is_end = ks.key.eq_ignore_ascii_case("end");
                    if is_left || is_right || is_home || is_end {
                        let text_focused = this.input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.feedback_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.search_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.find_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.rename_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.side_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.browser_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.goal_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.goal_edit_in.read(cx).focus_handle(cx).is_focused(_w)
                            || this.compact_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this
                                .goal_queue_objective_in
                                .read(cx)
                                .focus_handle(cx)
                                .is_focused(_w)
                            || this
                                .goal_queue_criterion_in
                                .read(cx)
                                .focus_handle(cx)
                                .is_focused(_w);
                        if !text_focused && !this.terminal_focused {
                            cx.stop_propagation();
                            if ks.modifiers.alt && (is_left || is_right) {
                                this.move_active_panel_tab(if is_left { -1 } else { 1 }, cx);
                                return;
                            }
                            let len = this.panel_tabs.len();
                            let cur = this.panel_active_tab.unwrap_or(0).min(len - 1);
                            let target = if is_home {
                                0
                            } else if is_end {
                                len - 1
                            } else if is_left {
                                cur.saturating_sub(1)
                            } else {
                                (cur + 1).min(len - 1)
                            };
                            if target != cur {
                                this.activate_panel_tab_at(target, cx);
                            }
                            return;
                        }
                    }
                }
                if let Some(info) = this.pending.clone() {
                    let req = &info.request;
                    let td_owned = req
                        .get("tool_input_display")
                        .cloned()
                        .unwrap_or(Value::Null);
                    let inner_owned = req
                        .get("input")
                        .or_else(|| req.get("args"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    let is_plan = td_owned.get("kind").and_then(Value::as_str) == Some("plan_review")
                        || info.kind == "plan_review";
                    let mut plan_labels: Vec<String> = Vec::new();
                    if is_plan {
                        for src in [&td_owned, req, &inner_owned] {
                            if let Some(arr) = src.get("options").and_then(Value::as_array) {
                                plan_labels = arr
                                    .iter()
                                    .filter_map(|o| {
                                        let label =
                                            o.get("label").and_then(Value::as_str).unwrap_or("");
                                        if label.is_empty() {
                                            None
                                        } else {
                                            Some(label.to_string())
                                        }
                                    })
                                    .collect();
                                if !plan_labels.is_empty() {
                                    break;
                                }
                            }
                        }
                    }
                    let is_enter = ks.key.eq_ignore_ascii_case("enter");
                    let is_escape = ks.key.eq_ignore_ascii_case("escape");
                    let plain = !ks.modifiers.control && !ks.modifiers.platform;
                    let no_alt_shift = !ks.modifiers.alt && !ks.modifiers.shift;
                    let mod_enter = is_enter
                        && if cfg!(target_os = "macos") {
                            ks.modifiers.platform && !ks.modifiers.control
                        } else {
                            ks.modifiers.control && !ks.modifiers.platform
                        };
                    let digit: String = if plain
                        && ks.key.len() == 1
                        && ks.key.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
                    {
                        ks.key.clone()
                    } else {
                        String::new()
                    };
                    let iid_now = info.iid.clone();
                    let interaction_tx = this.cmd_tx.session(this.selected.as_deref().unwrap_or(""));
                    if info.kind == "question" {
                        let q_other_focused = this
                            .question_other
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(_w);
                        let q_composing = q_other_focused
                            && this.question_other.read(cx).is_composing();
                        let text_focused = this.input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.feedback_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.search_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.find_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.rename_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.side_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.browser_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.goal_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.goal_edit_in.read(cx).focus_handle(cx).is_focused(_w)
                            || this.compact_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this
                                .goal_queue_objective_in
                                .read(cx)
                                .focus_handle(cx)
                                .is_focused(_w)
                            || this
                                .goal_queue_criterion_in
                                .read(cx)
                                .focus_handle(cx)
                                .is_focused(_w)
                            || (this.panel_open && this.panel_page == PanelPage::Settings);
                        let in_field = text_focused || q_other_focused;
                        let mods_ok = !ks.modifiers.control
                            && !ks.modifiers.platform
                            && !ks.modifiers.alt;
                        let q_busy = !this.question_busy.is_empty();
                        if mods_ok && !q_busy && !q_composing {
                            if is_enter && plain {
                                if !text_focused {
                                    if this.question_minimized {
                                        cx.stop_propagation();
                                        return;
                                    }
                                    let items = this.pending_questions();
                                    let total_q = items.len();
                                    let step_q = this
                                        .question_step
                                        .min(total_q.saturating_sub(1));
                                    let cur_answered = items
                                        .get(step_q)
                                        .map(|item| this.question_answer_answered(item))
                                        .unwrap_or(false);
                                    if step_q < total_q.saturating_sub(1) && cur_answered {
                                        this.question_go_to_step(step_q + 1, _w, cx);
                                        cx.stop_propagation();
                                        cx.notify();
                                        return;
                                    } else if this.question_can_submit() {
                                        this.question_submit(cx, "click");
                                        cx.stop_propagation();
                                        cx.notify();
                                        return;
                                    }
                                    cx.stop_propagation();
                                    return;
                                }
                            } else if is_escape && plain {
                                if !text_focused {
                                    this.question_dismiss(cx);
                                    cx.stop_propagation();
                                    cx.notify();
                                    return;
                                }
                            } else if !in_field && !this.question_minimized {
                                let items = this.pending_questions();
                                if let Some(item) = items.get(this.question_step).cloned() {
                                    let is_down = ks.key.eq_ignore_ascii_case("arrowdown");
                                    let is_up = ks.key.eq_ignore_ascii_case("arrowup");
                                    if is_down || is_up {
                                        let count = item.options.len()
                                            + if item.allow_other { 1 } else { 0 };
                                        if count > 0 {
                                            let next = if is_down {
                                                (this.question_highlight + 1).min(count - 1)
                                            } else {
                                                this.question_highlight.saturating_sub(1)
                                            };
                                            this.question_highlight = next;
                                            if let Some(opt) = item.options.get(next).cloned() {
                                                if !item.multi_select {
                                                    this.question_pick_single(&item.id, &opt.id);
                                                }
                                            } else if item.allow_other && !item.multi_select {
                                                this.question_pick_other(cx);
                                            }
                                            cx.stop_propagation();
                                            cx.notify();
                                            return;
                                        }
                                    } else if ks.key == " " && item.multi_select {
                                        let hl = this.question_highlight;
                                        if let Some(opt) = item.options.get(hl).cloned() {
                                            this.question_toggle_multi(&item.id, &opt.id);
                                        } else if item.allow_other {
                                            this.question_pick_other(cx);
                                        }
                                        cx.stop_propagation();
                                        cx.notify();
                                        return;
                                    } else if !digit.is_empty() {
                                        if let Ok(n) = digit.parse::<usize>() {
                                            if (1..=9).contains(&n) {
                                                let idx = n - 1;
                                                if let Some(opt) =
                                                    item.options.get(idx).cloned()
                                                {
                                                    this.question_highlight = idx;
                                                    if item.multi_select {
                                                        this.question_toggle_multi(
                                                            &item.id, &opt.id,
                                                        );
                                                    } else {
                                                        this.question_pick_single(
                                                            &item.id, &opt.id,
                                                        );
                                                    }
                                                    cx.stop_propagation();
                                                    cx.notify();
                                                    return;
                                                } else if item.allow_other
                                                    && idx == item.options.len()
                                                {
                                                    this.question_highlight = idx;
                                                    this.question_pick_other(cx);
                                                    this.question_focus_other(_w, cx);
                                                    cx.stop_propagation();
                                                    cx.notify();
                                                    return;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if info.kind != "question" && this.approval_feedback_open {
                        let fb_focused =
                            this.feedback_input.read(cx).focus_handle(cx).is_focused(_w);
                        if fb_focused && !this.approving {
                            if is_escape && plain && no_alt_shift {
                                this.approval_feedback_open = false;
                                let input = this.feedback_input.clone();
                                input.update(cx, |state, cx| {
                                    state.set_value("", _w, cx);
                                });
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            }
                            if is_enter && plain && no_alt_shift {
                                let fb = this
                                    .feedback_input
                                    .read(cx)
                                    .value()
                                    .trim()
                                    .to_string();
                                this.approving = true;
                                this.approval_pending = "feedback".to_string();
                                this.approval_feedback_open = false;
                                if is_plan {
                                    let _ = interaction_tx.send(UiCmd::ApproveExt(
                                        iid_now.clone(),
                                        false,
                                        Some(fb),
                                        Some("Revise".to_string()),
                                    ));
                                } else {
                                    let _ = interaction_tx.send(UiCmd::ApproveFeedback(iid_now.clone(), fb));
                                }
                                if cfg!(debug_assertions) && iid_now.starts_with("fixture-") {
                                    this.pending = None;
                                    this.approving = false;
                                    this.approval_pending = String::new();
                                }
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            }
                        }
                        if fb_focused {
                            return;
                        }
                    } else if info.kind != "question" && !this.approving && !this.approval_minimized && no_alt_shift {
                        let text_focused = this.input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.feedback_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.search_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.find_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.rename_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.side_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.browser_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.goal_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this.goal_edit_in.read(cx).focus_handle(cx).is_focused(_w)
                            || this.compact_input.read(cx).focus_handle(cx).is_focused(_w)
                            || this
                                .goal_queue_objective_in
                                .read(cx)
                                .focus_handle(cx)
                                .is_focused(_w)
                            || this
                                .goal_queue_criterion_in
                                .read(cx)
                                .focus_handle(cx)
                                .is_focused(_w)
                            || (this.panel_open && this.panel_page == PanelPage::Settings);
                        if !text_focused {
                            if is_plan {
                                if is_escape && plain {
                                    this.approving = true;
                                    this.approval_pending = "rejectAndExit".to_string();
                                    let _ = interaction_tx.send(UiCmd::ApproveExt(
                                        iid_now.clone(),
                                        false,
                                        None,
                                        Some("Reject and Exit".to_string()),
                                    ));
                                    if cfg!(debug_assertions) && iid_now.starts_with("fixture-") {
                                        this.pending = None;
                                        this.approving = false;
                                        this.approval_pending = String::new();
                                        this.approval_feedback_open = false;
                                    }
                                    cx.stop_propagation();
                                    cx.notify();
                                    return;
                                }
                                if plan_labels.is_empty() {
                                    if (is_enter && plain) || digit == "1" {
                                        this.approving = true;
                                        this.approval_pending = "approvePlan".to_string();
                                        let _ = interaction_tx.send(UiCmd::Approve(iid_now.clone(), true));
                                        if cfg!(debug_assertions)
                                            && iid_now.starts_with("fixture-")
                                        {
                                            this.pending = None;
                                            this.approving = false;
                                            this.approval_pending = String::new();
                                            this.approval_feedback_open = false;
                                        }
                                        cx.stop_propagation();
                                        cx.notify();
                                        return;
                                    } else if digit == "2" {
                                        this.approval_feedback_open = true;
                                        let input = this.feedback_input.clone();
                                        input.update(cx, |state, cx| {
                                            state.set_value("", _w, cx);
                                            state.focus(_w, cx);
                                        });
                                        cx.stop_propagation();
                                        cx.notify();
                                        return;
                                    } else if digit == "3" {
                                        this.approving = true;
                                        this.approval_pending = "rejectAndExit".to_string();
                                        let _ = interaction_tx.send(UiCmd::ApproveExt(
                                            iid_now.clone(),
                                            false,
                                            None,
                                            Some("Reject and Exit".to_string()),
                                        ));
                                        if cfg!(debug_assertions)
                                            && iid_now.starts_with("fixture-")
                                        {
                                            this.pending = None;
                                            this.approving = false;
                                            this.approval_pending = String::new();
                                            this.approval_feedback_open = false;
                                        }
                                        cx.stop_propagation();
                                        cx.notify();
                                        return;
                                    }
                                } else if let Ok(n) = digit.parse::<usize>() {
                                    if (1..=9).contains(&n) {
                                        if let Some(label) = plan_labels.get(n - 1).cloned() {
                                            this.approving = true;
                                            this.approval_pending = format!("option:{label}");
                                            let _ = interaction_tx.send(UiCmd::ApproveExt(
                                                iid_now.clone(),
                                                true,
                                                None,
                                                Some(label),
                                            ));
                                            if cfg!(debug_assertions)
                                                && iid_now.starts_with("fixture-")
                                            {
                                                this.pending = None;
                                                this.approving = false;
                                                this.approval_pending = String::new();
                                                this.approval_feedback_open = false;
                                            }
                                            cx.stop_propagation();
                                            cx.notify();
                                            return;
                                        }
                                    }
                                }
                            } else if mod_enter {
                                this.approving = true;
                                this.approval_pending = "approveSession".to_string();
                                let _ = interaction_tx.send(UiCmd::ApproveSession(iid_now.clone()));
                                if cfg!(debug_assertions) && iid_now.starts_with("fixture-") {
                                    this.pending = None;
                                    this.approving = false;
                                    this.approval_pending = String::new();
                                    this.approval_feedback_open = false;
                                }
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            } else if is_enter && plain {
                                this.approving = true;
                                this.approval_pending = "approve".to_string();
                                let _ = interaction_tx.send(UiCmd::Approve(iid_now.clone(), true));
                                if cfg!(debug_assertions) && iid_now.starts_with("fixture-") {
                                    this.pending = None;
                                    this.approving = false;
                                    this.approval_pending = String::new();
                                    this.approval_feedback_open = false;
                                }
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            } else if is_escape && plain {
                                this.approving = true;
                                this.approval_pending = "reject".to_string();
                                let _ = interaction_tx.send(UiCmd::Approve(iid_now.clone(), false));
                                if cfg!(debug_assertions) && iid_now.starts_with("fixture-") {
                                    this.pending = None;
                                    this.approving = false;
                                    this.approval_pending = String::new();
                                    this.approval_feedback_open = false;
                                }
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            } else if digit == "1" {
                                this.approving = true;
                                this.approval_pending = "approve".to_string();
                                let _ = interaction_tx.send(UiCmd::Approve(iid_now.clone(), true));
                                if cfg!(debug_assertions) && iid_now.starts_with("fixture-") {
                                    this.pending = None;
                                    this.approving = false;
                                    this.approval_pending = String::new();
                                    this.approval_feedback_open = false;
                                }
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            } else if digit == "2" {
                                this.approving = true;
                                this.approval_pending = "approveSession".to_string();
                                let _ = interaction_tx.send(UiCmd::ApproveSession(iid_now.clone()));
                                if cfg!(debug_assertions) && iid_now.starts_with("fixture-") {
                                    this.pending = None;
                                    this.approving = false;
                                    this.approval_pending = String::new();
                                    this.approval_feedback_open = false;
                                }
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            } else if digit == "3" {
                                this.approving = true;
                                this.approval_pending = "reject".to_string();
                                let _ = interaction_tx.send(UiCmd::Approve(iid_now.clone(), false));
                                if cfg!(debug_assertions) && iid_now.starts_with("fixture-") {
                                    this.pending = None;
                                    this.approving = false;
                                    this.approval_pending = String::new();
                                    this.approval_feedback_open = false;
                                }
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            } else if digit == "4" {
                                this.approval_feedback_open = true;
                                let input = this.feedback_input.clone();
                                input.update(cx, |state, cx| {
                                    state.set_value("", _w, cx);
                                    state.focus(_w, cx);
                                });
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            }
                        }
                    }
                }
                if ks.key.eq_ignore_ascii_case("escape") {
                    if this.show_attach_menu {
                        this.show_attach_menu = false;
                        cx.notify();
                        return;
                    }
                    if this.show_model_menu {
                        this.show_model_menu = false;
                        cx.notify();
                        return;
                    }
                    if this.show_perm_menu {
                        this.show_perm_menu = false;
                        cx.notify();
                        return;
                    }
                }
                if this.undo_selector_open {
                    if ks.key.eq_ignore_ascii_case("escape") {
                        this.undo_selector_open = false;
                        cx.notify();
                        return;
                    }
                    if ks.key.eq_ignore_ascii_case("arrowdown")
                        || ks.key.eq_ignore_ascii_case("arrowup")
                    {
                        let filtered = this.undo_filtered();
                        if !filtered.is_empty() {
                            let last = filtered.len() - 1;
                            let sel = this.undo_cursor.min(last);
                            this.undo_cursor =
                                if ks.key.eq_ignore_ascii_case("arrowdown") {
                                    (sel + 1).min(last)
                                } else {
                                    sel.saturating_sub(1)
                                };
                        }
                        cx.notify();
                        return;
                    }
                    if ks.key.eq_ignore_ascii_case("enter")
                        && !ev.is_held
                        && !this.undo_query_in.read(cx).focus_handle(cx).is_focused(_w)
                    {
                        let filtered = this.undo_filtered();
                        let sel = this
                            .undo_cursor
                            .min(filtered.len().saturating_sub(1));
                        if let Some(choice) = filtered.get(sel).cloned() {
                            this.undo_submit(choice, cx);
                        }
                        return;
                    }
                }
                if this.slash_open && !this.input.read(cx).is_composing() {
                    if ks.key.eq_ignore_ascii_case("escape") {
                        let v = this.input.read(cx).value().to_string();
                        let ts = v
                            .rfind(|c: char| c.is_whitespace())
                            .map(|i| i + v[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1))
                            .unwrap_or(0);
                        this.slash_dismissed_start = Some(ts);
                        this.slash_open = false;
                        cx.notify();
                        return;
                    }
                    if ks.key.eq_ignore_ascii_case("arrowdown") {
                        this.cycle_slash_selection(true, cx);
                        cx.notify();
                        return;
                    }
                    if ks.key.eq_ignore_ascii_case("arrowup") {
                        this.cycle_slash_selection(false, cx);
                        cx.notify();
                        return;
                    }
                }
                if this.mention_query.is_some() && !this.input.read(cx).is_composing() {
                    let mention_total = this.mention_results.len()
                        + this
                            .mention_query
                            .as_deref()
                            .map(|q| this.mention_session_candidates(q).len())
                            .unwrap_or(0);
                    if mention_total > 0
                        && (ks.key.eq_ignore_ascii_case("arrowdown")
                            || ks.key.eq_ignore_ascii_case("arrowup"))
                    {
                        if ks.key.eq_ignore_ascii_case("arrowdown") {
                            this.mention_selected =
                                (this.mention_selected + 1) % mention_total;
                        } else {
                            this.mention_selected = if this.mention_selected == 0 {
                                mention_total - 1
                            } else {
                                this.mention_selected - 1
                            };
                        }
                        cx.notify();
                        return;
                    }
                    if ks.key.eq_ignore_ascii_case("escape") {
                        this.mention_dismissed = this.mention_query.clone();
                        let v = this.input.read(cx).value().to_string();
                        this.mention_dismissed_start =
                            trailing_mention(&v).map(|(at, _)| at);
                        this.mention_query = None;
                        cx.notify();
                        return;
                    }
                }
                if ks.key.eq_ignore_ascii_case("backspace")
                    && !ks.modifiers.shift
                    && !ks.modifiers.alt
                    && !ks.modifiers.platform
                    && !ks.modifiers.control
                    && this.input.read(cx).selected_range().start == 0
                    && (this.current_plan_mode() || this.goal_text.is_some() || this.goal_armed)
                {
                    if this.current_plan_mode() {
                        if let Some(id) = this.selected.clone() {
                            let _ = this.cmd_tx.send(UiCmd::SetPlanMode(id, false));
                        }
                    }
                    this.goal_armed = false;
                    this.goal_text = None;
                    cx.notify();
                    return;
                }
                if ks.key.eq_ignore_ascii_case("tab")
                    && !ks.modifiers.shift
                    && !ks.modifiers.alt
                    && !ks.modifiers.platform
                    && !ks.modifiers.control
                    && this.slash_open
                    && !this.input.read(cx).is_composing()
                {
                    if let Some(sel) = this.slash_selected_text(cx) {
                        let value = this.input.read(cx).value().to_string();
                        let tok_start = value
                            .rfind(|c: char| c.is_whitespace())
                            .map(|i| {
                                i + value[i..]
                                    .chars()
                                    .next()
                                    .map(|c| c.len_utf8())
                                    .unwrap_or(1)
                            })
                            .unwrap_or(0);
                        let skill_hit = sel.strip_prefix('/').and_then(|n| {
                            this.composer_skills
                                .iter()
                                .find(|(sn, _)| sn == n)
                                .cloned()
                        });
                        if let Some((sname, spath)) = skill_hit {
                            let mut skill_tok_start = tok_start;
                            let mut skill_args = String::new();
                            for (cand, _) in value.match_indices(&sel) {
                                if cand == 0
                                    || value[..cand].ends_with(|c: char| c.is_whitespace())
                                {
                                    skill_tok_start = cand;
                                    skill_args = value[cand + sel.len()..].trim().to_string();
                                }
                            }
                            this.pending_skills.push((sname, spath, skill_args));
                            this.input_refill_pending =
                                Some(value[..skill_tok_start].to_string());
                            this.slash_open = false;
                        } else {
                            this.input_refill_pending =
                                Some(format!("{}{sel} ", &value[..tok_start]));
                        }
                        cx.notify();
                        return;
                    }
                }
                if ks.key.eq_ignore_ascii_case("tab")
                    && !ks.modifiers.shift
                    && !ks.modifiers.alt
                    && !ks.modifiers.platform
                    && !ks.modifiers.control
                    && this.mention_query.is_some()
                    && !this.input.read(cx).is_composing()
                {
                    let mention_total_tab = this.mention_results.len()
                        + this
                            .mention_query
                            .as_deref()
                            .map(|q| this.mention_session_candidates(q).len())
                            .unwrap_or(0);
                    if mention_total_tab > 0 {
                        this.do_send(cx);
                        return;
                    }
                }
                if (ks.key.eq_ignore_ascii_case("tab")
                    || ks.key.eq_ignore_ascii_case("arrowright"))
                    && !ks.modifiers.shift
                    && !ks.modifiers.alt
                    && !ks.modifiers.platform
                    && !ks.modifiers.control
                    && !this.slash_open
                    && this.mention_query.is_none()
                    && !this.input.read(cx).is_composing()
                {
                    if let Some(pred) = this.prediction.clone() {
                        let cur = this.input.read(cx).value().to_string();
                        let at_end = this.input.read(cx).selected_range().end >= cur.len();
                        if (ks.key.eq_ignore_ascii_case("tab") || at_end)
                            && this.can_use_prompt_prediction(cx)
                        {
                            this.prediction = None;
                            this.agent_prefill_pending
                                .push((this.input.clone(), format!("{cur}{pred}")));
                            cx.notify();
                            return;
                        }
                    } else if this.prediction_for.is_some()
                        && this.can_use_prompt_prediction(cx)
                    {
                        this.prediction_accept_pending = true;
                        cx.notify();
                        return;
                    }
                }
                if !this.slash_open
                    && this.mention_query.is_none()
                    && !ks.modifiers.shift
                    && !ks.modifiers.alt
                    && !ks.modifiers.platform
                    && !ks.modifiers.control
                {
                    if ks.key.eq_ignore_ascii_case("arrowup")
                        && !this.input_history.is_empty()
                        && (this.input_history_idx.is_some()
                            || (this.pending_attachments.is_empty()
                                && this.pending_skills.is_empty()
                                && this.pending_inline_pills.is_empty()))
                    {
                        let cur = this.input.read(cx).value().to_string();
                        let next_idx = match this.input_history_idx {
                            None => {
                                this.input_history_draft = Some(cur);
                                this.input_history.len() - 1
                            }
                            Some(0) => 0,
                            Some(i) => i - 1,
                        };
                        this.input_history_idx = Some(next_idx);
                        let recalled = this.input_history[next_idx].clone();
                        let recalled = this.restore_edit_pills(&recalled);
                        this.input_history_recall = true;
                        this.agent_prefill_pending
                            .push((this.input.clone(), recalled));
                        cx.notify();
                        return;
                    }
                    if ks.key.eq_ignore_ascii_case("arrowdown")
                        && this.input_history_idx.is_some()
                    {
                        let i = this.input_history_idx.unwrap();
                        if i + 1 >= this.input_history.len() {
                            this.input_history_idx = None;
                            let draft = this.input_history_draft.take().unwrap_or_default();
                            this.pending_inline_pills.clear();
                            this.input_history_recall = true;
                            this.agent_prefill_pending
                                .push((this.input.clone(), draft));
                        } else {
                            let next_idx = i + 1;
                            this.input_history_idx = Some(next_idx);
                            let recalled = this.input_history[next_idx].clone();
                            let recalled = this.restore_edit_pills(&recalled);
                            this.input_history_recall = true;
                            this.agent_prefill_pending
                                .push((this.input.clone(), recalled));
                        }
                        cx.notify();
                        return;
                    }
                }
                if ks.key.eq_ignore_ascii_case("escape") && !this.terminal_focused {
                    if this.show_attach_menu || this.show_perm_menu || this.show_model_menu {
                        this.show_attach_menu = false;
                        this.show_perm_menu = false;
                        this.show_model_menu = false;
                        cx.notify();
                        return;
                    }
                    if this.titlebar_menu_open.is_some() {
                        this.titlebar_menu_open = None;
                        cx.notify();
                        return;
                    }
                    if this.show_view_menu || this.show_session_menu || this.show_openin_menu {
                        this.show_view_menu = false;
                        this.show_session_menu = false;
                        this.show_openin_menu = false;
                        cx.notify();
                        return;
                    }
                    if this.ms_pending.is_some() {
                        this.ms_run_action("cancel", cx);
                        return;
                    }
                    if this.ch_state.is_some() {
                        this.ch_run_action("dismiss", cx);
                        return;
                    }
                    if this.gate_dialog.is_some() {
                        this.gate_dialog = None;
                        cx.notify();
                        return;
                    }
                    if this.show_trust_dialog() {
                        this.reject_active_trust(cx);
                        return;
                    }
                    if this.pending_delete_id.is_some() {
                        this.pending_delete_id = None;
                        cx.notify();
                        return;
                    }
                    if this.quit_confirm_pending {
                        this.quit_confirm_pending = false;
                        cx.notify();
                        return;
                    }
                    if this.mode_confirm.is_some() {
                        let kind = this.mode_confirm.take();
                        if let Some(k) = kind {
                            let t = match k {
                                ModeConfirm::Swarm(t)
                                | ModeConfirm::Goal(t, _)
                                | ModeConfirm::Hello(t) => t,
                            };
                            this.input_refill_pending = Some(t);
                        }
                        this.goal_armed = false;
                        cx.notify();
                        return;
                    }
                    if this.show_mobile_settings && this.mobile_settings_view == "font" {
                        this.mobile_settings_view = "main".to_string();
                        this.fonts_target = None;
                        cx.notify();
                        return;
                    }
                    if this.show_mobile_switcher || this.show_mobile_settings {
                        this.mobile_close_sheets();
                        cx.notify();
                        return;
                    }
                }
                // SideChatPanel.vue:83-96 + useEscInterrupt.ts:19-30: Esc in
                // the side panel while the side agent works arms for 2s; a
                // second Esc within the window cancels the side generation.
                if ks.key.eq_ignore_ascii_case("escape")
                    && this.panel_open
                    && this.panel_page == PanelPage::SideChat
                    && this.side_agent.is_some()
                    && (this.side_running || this.side_sending)
                    && !this.help_open
                    && !this.search_open
                    && !this.slash_open
                    && this.mention_query.is_none()
                    && !this.terminal_focused
                {
                    let now = std::time::Instant::now();
                    let armed_agent = this.side_agent.clone().unwrap_or_default();
                    let is_armed = this
                        .side_esc_armed_until
                        .as_ref()
                        .map_or(false, |(a, until)| a == &armed_agent && now < *until);
                    this.side_esc_armed_until = None;
                    if is_armed {
                        if let (Some(s), Some(a)) =
                            (this.side_session.clone(), this.side_agent.clone())
                        {
                            let _ = this.cmd_tx.send(UiCmd::SideChatCancel(s, a));
                        }
                    } else {
                        this.side_esc_armed_until = Some((
                            armed_agent,
                            now + std::time::Duration::from_secs(2),
                        ));
                        this.status = "再按一次 Esc 中断生成".into();
                    }
                    cx.notify();
                    return;
                }
                if ks.key.eq_ignore_ascii_case("escape")
                    && this.is_running
                    && !this.help_open
                    && !this.search_open
                    && !this.slash_open
                    && this.mention_query.is_none()
                    && !this.terminal_focused
                {
                    let now = std::time::Instant::now();
                    if this.esc_armed_until.map(|d| now < d).unwrap_or(false) {
                        this.esc_armed_until = None;
                        if let Some(id) = this.selected.clone() {
                            let pid = if this.last_prompt_session.as_deref()
                                == Some(id.as_str())
                            {
                                this.last_prompt_id.clone()
                            } else {
                                None
                            };
                            let wt_setting_up = this
                                .sessions
                                .iter()
                                .find(|s| &s.id == &id)
                                .map(|s| s.wt_setting_up())
                                .unwrap_or(false);
                            if wt_setting_up {
                                let _ = this.cmd_tx.send(UiCmd::SessionWorktreeAction(
                                    id,
                                    "cancel".to_string(),
                                    json!({}),
                                ));
                            } else if let Some(pid) = pid {
                                let _ = this.cmd_tx.send(UiCmd::AbortPrompt(id, pid));
                            } else {
                                let _ = this.cmd_tx.send(UiCmd::CancelSession(id));
                            }
                        }
                    } else {
                        this.esc_armed_until =
                            Some(now + std::time::Duration::from_secs(2));
                        this.status = "再按一次 Esc 中断生成".into();
                    }
                    cx.notify();
                    return;
                }
                if ks.key.eq_ignore_ascii_case("escape")
                    && this.dock_panel.is_some()
                    && !this.help_open
                    && !this.search_open
                    && !this.slash_open
                    && this.mention_query.is_none()
                    && !this.terminal_focused
                {
                    this.set_dock_task_open(None); this.dock_panel = None;
                    this.goal_editing = false;
                    this.dock_goal_confirm = false;
                    cx.notify();
                    return;
                }
                if this.handle_shortcut(
                    &ks.key.clone(),
                    ks.modifiers.control,
                    ks.modifiers.shift,
                    ks.modifiers.alt,
                    ks.modifiers.platform,
                    cx,
                ) {
                    return;
                }
                if this.terminal_focused
                    && this.panel_open
                    && this.panel_page == PanelPage::Terminal
                {
                    if ks.modifiers.control && ks.key.eq_ignore_ascii_case("v") {
                        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                            if !text.is_empty() {
                                this.write_terminal(text.as_bytes());
                            }
                        }
                        cx.notify();
                        return;
                    }
                    let app_cursor = this
                        .term_grid
                        .clone()
                        .and_then(|grid| {
                            grid.lock().ok().map(|term| {
                                term.mode()
                                    .contains(alacritty_terminal::term::TermMode::APP_CURSOR)
                            })
                        })
                        .unwrap_or(false);
                    if let Some(bytes) = keystroke_to_pty_bytes(ks, app_cursor) {
                        this.write_terminal(&bytes);
                    }
                    cx.notify();
                    return;
                }
                if this.help_open {
                    if ks.key.eq_ignore_ascii_case("escape") {
                        this.help_open = false;
                        cx.notify();
                        return;
                    }
                }
                if this.search_open && !this.search_input.read(cx).is_composing() {
                    if ks.key.eq_ignore_ascii_case("escape") {
                        this.search_open = false;
                        cx.notify();
                    } else if ks.key.eq_ignore_ascii_case("arrowdown") {
                        let n = this.search_items().len();
                        if n > 0 {
                            this.search_selected = (this.search_selected + 1) % n;
                        }
                        cx.notify();
                    } else if ks.key.eq_ignore_ascii_case("arrowup") {
                        let n = this.search_items().len();
                        if n > 0 {
                            this.search_selected = if this.search_selected == 0 {
                                n - 1
                            } else {
                                this.search_selected - 1
                            };
                        }
                        cx.notify();
                    }
                } else if ks.modifiers.control && ks.key.eq_ignore_ascii_case("f") {
                    this.find_open = true;
                    cx.notify();
                } else if ks.key.eq_ignore_ascii_case("escape") && this.find_open {
                    this.find_open = false;
                    cx.notify();
                }
    }

}
