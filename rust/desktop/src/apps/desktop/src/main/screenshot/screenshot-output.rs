//! Ported from apps/desktop/src/main/screenshot/screenshot-output.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

mod shot_pin_ffi {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;
    extern "system" {
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> Hwnd;
        fn SetWindowPos(hwnd: Hwnd, insert_after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    }
    pub fn set_bounds_by_title(title: &str, x: i32, y: i32, w: i32, h: i32) {
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let hwnd = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) };
        if hwnd.is_null() {
            return;
        }
        const SWP_NOZORDER: u32 = 0x0004;
        const SWP_NOACTIVATE: u32 = 0x0010;
        let _ = unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
    }
}


pub struct PinView {
    pub title: String,
    pub img_path: PathBuf,
    pub png: Arc<Vec<u8>>,
    pub img_w: u32,
    pub img_h: u32,
    pub locale: Locale,
    pub opacity: f32,
    pub menu: Option<(f32, f32)>,
    pub opacity_open: bool,
    pub hint: Option<String>,
    pub drag: Option<(Option<ShotPinEdge>, (f32, f32))>,
    pub moved: bool,
    pub hover_edge: Option<ShotPinEdge>,
    pub close_hover: bool,
    pub title_set: bool,
}

impl PinView {
    pub fn new(title: String, img_path: PathBuf, png: Vec<u8>, img_w: u32, img_h: u32, locale: Locale) -> Self {
        Self {
            title,
            img_path,
            png: Arc::new(png),
            img_w,
            img_h,
            locale,
            opacity: 1.0,
            menu: None,
            opacity_open: false,
            hint: None,
            drag: None,
            moved: false,
            hover_edge: None,
            close_hover: false,
            title_set: false,
        }
    }

    pub fn set_bounds(&self, window: &Window, x: f32, y: f32, w: f32, h: f32) {
        let _ = window;
        shot_pin_ffi::set_bounds_by_title(&self.title, x.round() as i32, y.round() as i32, w.round() as i32, h.round() as i32);
    }

}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PinMenuAction {
    CopyImage,
    SaveAs,
    OpacityToggle,
    ClickThrough,
    ClosePin,
}

impl PinMenuAction {
    pub fn label(self) -> &'static str {
        match self {
            PinMenuAction::CopyImage => "copy",
            PinMenuAction::SaveAs => "save-as",
            PinMenuAction::OpacityToggle => "opacity",
            PinMenuAction::ClickThrough => "click-through",
            PinMenuAction::ClosePin => "close",
        }
    }
}

impl Drop for PinView {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.img_path);
    }
}

impl Render for PinView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.title_set {
            window.set_window_title(&self.title);
            self.title_set = true;
        }
        let locale = self.locale;
        let vp = window.viewport_size();
        let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
        let cursor_edge = match &self.drag {
            Some((edge, _)) => *edge,
            None => self.hover_edge,
        };
        let mut root = div()
            .id("pin-root")
            .relative()
            .size_full()
            .bg(hsla(0.0, 0.0, 1.0, 1.0))
            .opacity(self.opacity)
            .cursor(shot_pin_cursor(cursor_edge))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    if this.menu.is_some() {
                        this.menu = None;
                        cx.notify();
                        return;
                    }
                    if ev.click_count >= 2 && !this.moved {
                        window.remove_window();
                        return;
                    }
                    let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                    let vp = window.viewport_size();
                    this.drag = Some((
                        shot_pin_edge_at(pos.0, pos.1, f32::from(vp.width), f32::from(vp.height)),
                        pos,
                    ));
                    this.moved = false;
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                    this.drag = None;
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                let vp = window.viewport_size();
                let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
                this.hover_edge = shot_pin_edge_at(pos.0, pos.1, vw, vh);
                let close_now = pos.0 >= vw - 44.0 && pos.1 <= 44.0;
                let mut changed = close_now != this.close_hover;
                this.close_hover = close_now;
                if let Some((edge, last)) = this.drag {
                    let dx = (pos.0 - last.0).clamp(-10000.0, 10000.0);
                    let dy = (pos.1 - last.1).clamp(-10000.0, 10000.0);
                    if this.moved || (dx * dx + dy * dy).sqrt() >= 3.0 {
                        this.moved = true;
                        changed = true;
                        this.drag = Some((edge, pos));
                        let b = window.bounds();
                        let (bx, by, bw, bh) = (
                            f32::from(b.origin.x),
                            f32::from(b.origin.y),
                            f32::from(b.size.width),
                            f32::from(b.size.height),
                        );
                        match edge {
                            None => this.set_bounds(window, bx + dx, by + dy, bw, bh),
                            Some(e) => {
                                let area = cx
                                    .displays()
                                    .first()
                                    .map(|d| {
                                        let db = d.bounds();
                                        (
                                            f32::from(db.origin.x) as i32,
                                            f32::from(db.origin.y) as i32,
                                            f32::from(db.size.width) as i32,
                                            f32::from(db.size.height) as i32,
                                        )
                                    })
                                    .unwrap_or((0, 0, 1920, 1080));
                                let nb = shot_resize_pinned_bounds(
                                    (bx.round() as i32, by.round() as i32, bw.round() as i32, bh.round() as i32),
                                    area,
                                    e,
                                    dx,
                                    dy,
                                );
                                this.set_bounds(window, nb.0 as f32, nb.1 as f32, nb.2 as f32, nb.3 as f32);
                            }
                        }
                    }
                }
                if changed {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, ev: &MouseDownEvent, _window, cx| {
                    this.menu = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                    this.opacity_open = false;
                    this.hint = None;
                    cx.notify();
                }),
            )
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                cx.stop_propagation();
                let delta_y = match ev.delta {
                    ScrollDelta::Lines(p) => p.y,
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                };
                let scale_delta = if delta_y < 0.0 { 0.1 } else { -0.1 };
                let b = window.bounds();
                let (bw, bh) = (f32::from(b.size.width), f32::from(b.size.height));
                let (aw, ah) = cx
                    .displays()
                    .first()
                    .map(|d| {
                        let s = d.bounds().size;
                        (f32::from(s.width), f32::from(s.height))
                    })
                    .unwrap_or((1920.0, 1080.0));
                let (nw, nh) = shot_pin_wheel_size(bw, bh, this.img_w, this.img_h, aw, ah, scale_delta);
                window.resize(size(px(nw), px(nh)));
                cx.notify();
            }))
            .child(
                img(self.img_path.clone())
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Contain),
            );
        if self.close_hover && self.menu.is_none() {
            root = root.child(
                div()
                    .id("pin-close")
                    .absolute()
                    .top(px(8.0))
                    .right(px(8.0))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(hsla(0.0, 0.0, 1.0, 0.92))
                    .border(px(1.0))
                    .border_color(hsla(0.0, 0.0, 0.0, 0.25))
                    .text_size(px(13.0))
                    .text_color(hsla(0.0, 0.0, 0.1, 1.0))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this, _ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.remove_window();
                        }),
                    )
                    .child("×"),
            );
        }
        if let Some((mx, my)) = self.menu {
            let png = self.png.clone();
            let mut menu = div()
                .id("pin-menu")
                .absolute()
                .left(px(mx.min((vw - 190.0).max(0.0))))
                .top(px(my.min((vh - 180.0).max(0.0))))
                .min_w(px(180.0))
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(hsla(0.0, 0.0, 1.0, 0.98))
                .border(px(1.0))
                .border_color(hsla(0.0, 0.0, 0.0, 0.18))
                .text_color(hsla(0.0, 0.0, 0.1, 1.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                    }),
                );
            let item = |label: String, id: &'static str| {
                div()
                    .id(ElementId::Name(id.into()))
                    .px(px(12.0))
                    .py(px(5.0))
                    .text_size(px(12.0))
                    .cursor_default()
                    .child(label)
            };
            menu = menu.child(
                item(t(locale, "shot.pin.copy").to_string(), "pin-item-copy").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        let image = Image::from_bytes(ImageFormat::Png, png.to_vec());
                        cx.write_to_clipboard(ClipboardItem::new_image(&image));
                        cx.notify();
                    }),
                ),
            );
            let png_after_copy = self.png.clone();
            let img_w = self.img_w;
            let img_h = self.img_h;
            let _ = (img_w, img_h);
            menu = menu.child(
                item(t(locale, "shot.pin.saveAs").to_string(), "pin-item-saveas").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        let bytes = png_after_copy.clone();
                        let dir = shot_pictures_dir();
                        let rx = cx.prompt_for_new_path(&dir, Some(&shot_suggested_filename()));
                        cx.spawn(async move |weak, acx| {
                            let picked = rx.await;
                            let _ = weak.update(acx, |_this, cx| cx.notify());
                            if let Ok(Ok(Some(dest))) = picked {
                                let _ = std::fs::write(&dest, bytes.as_slice());
                            }
                        })
                        .detach();
                        this.menu = None;
                        cx.notify();
                    }),
                ),
            );
            menu = menu.child(div().ml(px(8.0)).mr(px(8.0)).my(px(3.0)).border_t(px(1.0)).border_color(hsla(0.0, 0.0, 0.0, 0.12)));
            menu = menu.child(
                item(t(locale, "shot.pin.opacity").to_string(), "pin-item-opacity").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        this.opacity_open = !this.opacity_open;
                        cx.notify();
                    }),
                ),
            );
            if self.opacity_open {
                for (value, text) in [(0.25f32, "25%"), (0.5, "50%"), (0.75, "75%"), (1.0, "100%")] {
                    let checked = (self.opacity - value).abs() < 0.01;
                    let label = format!("{} {}", if checked { "●" } else { "○" }, text);
                    menu = menu.child(
                        item(label, "pin-item-opacity-value").pl(px(24.0)).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                                cx.stop_propagation();
                                this.opacity = value;
                                this.menu = None;
                                this.opacity_open = false;
                                cx.notify();
                            }),
                        ),
                    );
                }
            }
            menu = menu.child(
                item(t(locale, "shot.pin.clickThrough").to_string(), "pin-item-clickthrough").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        this.hint = Some(t(locale, "shot.pin.clickThroughHint").to_string());
                        this.menu = None;
                        cx.notify();
                    }),
                ),
            );
            menu = menu.child(div().ml(px(8.0)).mr(px(8.0)).my(px(3.0)).border_t(px(1.0)).border_color(hsla(0.0, 0.0, 0.0, 0.12)));
            menu = menu.child(
                item(t(locale, "shot.pin.close").to_string(), "pin-item-close").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_this, _ev: &MouseDownEvent, window, _cx| {
                        window.remove_window();
                    }),
                ),
            );
            root = root.child(menu);
        }
        if let Some(hint) = &self.hint {
            root = root.child(
                div()
                    .absolute()
                    .bottom(px(10.0))
                    .left(px(10.0))
                    .right(px(10.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(hsla(0.0, 0.0, 0.0, 0.8))
                            .text_size(px(12.0))
                            .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                            .child(hint.clone()),
                    ),
            );
        }
        root
    }
}

pub fn shot_pictures_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(profile).join("Pictures");
        if p.is_dir() {
            return p;
        }
    }
    kimi_home().join("screens")
}

pub fn shot_open_pin_window(cx: &mut App, png: Vec<u8>, img_w: u32, img_h: u32, locale: Locale) {
    let _ = std::fs::create_dir_all(kimi_home().join("screens"));
    let token = random_hex16();
    let title = format!("KimiPin-{token}");
    let path = kimi_home().join("screens").join(format!("pin-{token}.png"));
    if std::fs::write(&path, &png).is_err() {
        return;
    }
    let (pw, ph) = shot_fit_pin_size(img_w, img_h);
    let (dx, dy, dw, dh) = match cx.displays().first() {
        Some(d) => {
            let b = d.bounds();
            (
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            )
        }
        None => (0.0, 0.0, 1920.0, 1080.0),
    };
    let bounds = Bounds {
        origin: point(
            px(dx + (dw - pw as f32) / 2.0),
            px(dy + (dh - ph as f32) / 2.0),
        ),
        size: size(px(pw as f32), px(ph as f32)),
    };
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(title.clone().into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(80.0), px(60.0))),
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |_window, cx| {
        cx.new(|_| PinView::new(title.clone(), path.clone(), png.clone(), img_w, img_h, locale))
    })
    .detach();
}


pub fn shot_paint_drawing(window: &mut Window, bounds: Bounds<Pixels>, ann: &ShotAnnotation, scale: f32) {
    let k = 1.0 / scale.max(0.1);
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let pt = |(x, y): (f32, f32)| (ox + x * k, oy + y * k);
    let lw = (ann.stroke_width * k).max(1.0);
    let color = shot_color_hsla(&ann.stroke, 1.0);
    match ann.kind {
        ShotTool::Rect | ShotTool::Mosaic => {
            if ann.kind == ShotTool::Rect {
                if let Some(fill) = &ann.fill {
                    let (fx, fy) = pt((ann.left, ann.top));
                    window.paint_quad(shot_fill_quad(
                        Bounds {
                            origin: point(px(fx), px(fy)),
                            size: size(px(ann.width * k), px(ann.height * k)),
                        },
                        shot_color_hsla(fill, 0.2),
                    ));
                }
            }
            let corners = [
                pt((ann.left, ann.top)),
                pt((ann.left + ann.width, ann.top)),
                pt((ann.left + ann.width, ann.top + ann.height)),
                pt((ann.left, ann.top + ann.height)),
            ];
            shot_stroke_polyline(window, &corners, lw, color, true);
        }
        ShotTool::Ellipse => {
            let cx = ann.left + ann.width / 2.0;
            let cy = ann.top + ann.height / 2.0;
            let mut pts = Vec::new();
            for i in 0..48 {
                let t = i as f32 / 48.0 * std::f32::consts::TAU;
                pts.push(pt((cx + (ann.width / 2.0) * t.cos(), cy + (ann.height / 2.0) * t.sin())));
            }
            shot_stroke_polyline(window, &pts, lw, color, true);
        }
        ShotTool::Line => {
            shot_stroke_polyline(window, &[pt((ann.x1, ann.y1)), pt((ann.x2, ann.y2))], lw, color, false);
        }
        ShotTool::Arrow => {
            shot_stroke_polyline(window, &[pt(ann.start), pt(ann.end)], lw, color, false);
            let heading = (ann.end.1 - ann.start.1).atan2(ann.end.0 - ann.start.0);
            let ha = std::f32::consts::PI / 6.0;
            let f1 = pt((
                ann.end.0 - ann.head_size * (heading - ha).cos(),
                ann.end.1 - ann.head_size * (heading - ha).sin(),
            ));
            let f2 = pt((
                ann.end.0 - ann.head_size * (heading + ha).cos(),
                ann.end.1 - ann.head_size * (heading + ha).sin(),
            ));
            shot_stroke_polyline(window, &[pt(ann.end), f1], lw, color, false);
            shot_stroke_polyline(window, &[pt(ann.end), f2], lw, color, false);
        }
        ShotTool::Pen => {
            let pts: Vec<(f32, f32)> = ann.points.iter().map(|p| pt(*p)).collect();
            shot_stroke_polyline(window, &pts, lw, color, false);
        }
        _ => {}
    }
}


pub fn shot_ann_contains(a: &ShotAnnotation, p: (f32, f32), scale: f32) -> bool {
    let tol = (a.stroke_width / 2.0 + 4.0 * scale).max(6.0 * scale);
    match a.kind {
        ShotTool::Line => shot_dist_segment(p, (a.x1, a.y1), (a.x2, a.y2)) <= tol,
        ShotTool::Arrow => shot_dist_segment(p, a.start, a.end) <= tol,
        ShotTool::Pen => {
            if a.points.len() == 1 {
                let q = a.points[0];
                ((p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1)).sqrt() <= tol
            } else {
                a.points
                    .windows(2)
                    .any(|w| shot_dist_segment(p, w[0], w[1]) <= tol)
            }
        }
        ShotTool::Number => {
            let r = a.font_size * 1.7 / 2.0 + tol;
            ((p.0 - a.left) * (p.0 - a.left) + (p.1 - a.top) * (p.1 - a.top)).sqrt() <= r
        }
        _ => {
            let (x, y, w, h) = a.bbox();
            p.0 >= x - tol && p.1 >= y - tol && p.0 <= x + w + tol && p.1 <= y + h + tol
        }
    }
}

pub fn capture_screenshot_raw_region(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<(u32, u32, Vec<u8>), String> {
    if w < 1 || h < 1 {
        return Err("截图区域尺寸无效".to_string());
    }
    let _ = std::fs::create_dir_all(kimi_home().join("screens"));
    let dest_path = kimi_home()
        .join("screens")
        .join(format!("shotraw-{}-{}.bin", std::process::id(), random_hex16()));
    let script_path = kimi_home().join(format!(
        "shotraw-{}-{}.ps1",
        std::process::id(),
        random_hex16()
    ));
    let body = "$ErrorActionPreference = 'Stop'\nAdd-Type -AssemblyName System.Windows.Forms\nAdd-Type -AssemblyName System.Drawing\n$vs = [System.Windows.Forms.SystemInformation]::VirtualScreen\n$bmp = New-Object System.Drawing.Bitmap($vs.Width, $vs.Height)\n$g = [System.Drawing.Graphics]::FromImage($bmp)\n$g.CopyFromScreen($vs.Left, $vs.Top, 0, 0, $bmp.Size)\n$g.Dispose()\n$rx = [int]$args[1]; $ry = [int]$args[2]; $rw = [int]$args[3]; $rh = [int]$args[4]\n$crop = New-Object System.Drawing.Bitmap($rw, $rh)\n$g2 = [System.Drawing.Graphics]::FromImage($crop)\n$g2.DrawImage($bmp, (New-Object System.Drawing.Rectangle(0, 0, $rw, $rh)), (New-Object System.Drawing.Rectangle($rx, $ry, $rw, $rh)), [System.Drawing.GraphicsUnit]::Pixel)\n$g2.Dispose()\n$bmp.Dispose()\n$rect = New-Object System.Drawing.Rectangle(0, 0, $rw, $rh)\n$data = $crop.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)\ntry {\n  $stride = $data.Stride\n  $abs = [Math]::Abs($stride)\n  $raw = New-Object byte[] ($abs * $rh)\n  [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $raw, 0, $raw.Length)\n  $norm = New-Object byte[] ($rw * 4 * $rh)\n  for ($yy = 0; $yy -lt $rh; $yy++) {\n    $srcY = if ($stride -ge 0) { $rh - 1 - $yy } else { $yy }\n    [Array]::Copy($raw, $srcY * $abs, $norm, $yy * $rw * 4, $rw * 4)\n  }\n} finally {\n  $crop.UnlockBits($data)\n}\n[IO.File]::WriteAllBytes($args[0], $norm)\n$crop.Dispose()\n";
    std::fs::write(&script_path, body)
        .map_err(|e| format!("写入截图脚本失败: {e}"))?;
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &script_path.to_string_lossy(),
        &dest_path.to_string_lossy(),
        &x.to_string(),
        &y.to_string(),
        &w.to_string(),
        &h.to_string(),
    ]);
    let result = run_command_capped(cmd, Duration::from_secs(30), 1024 * 1024);
    let _ = std::fs::remove_file(&script_path);
    let (success, _, stderr) =
        result.map_err(|e| format!("启动截图失败: {e}"))?;
    if !success {
        let _ = std::fs::remove_file(&dest_path);
        return Err(format!("截图失败: {}", stderr.trim()));
    }
    let mut bytes =
        std::fs::read(&dest_path).map_err(|e| format!("读取截图帧失败: {e}"))?;
    let _ = std::fs::remove_file(&dest_path);
    let expected = w as usize * h as usize * 4;
    if bytes.len() != expected {
        return Err("截图帧尺寸不匹配".to_string());
    }
    for px in bytes.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Ok((w as u32, h as u32, bytes))
}

pub fn capture_screenshot_region(x: i32, y: i32, w: i32, h: i32) -> Result<PathBuf, String> {
    if w < 1 || h < 1 {
        return Err("截图区域尺寸无效".to_string());
    }
    let _ = std::fs::create_dir_all(kimi_home().join("screens"));
    let dest_path = kimi_home()
        .join("screens")
        .join(format!("screen-{}-{}.png", std::process::id(), random_hex16()));
    let body = "Add-Type -AssemblyName System.Windows.Forms\nAdd-Type -AssemblyName System.Drawing\n$bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen\n$bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)\n$g = [System.Drawing.Graphics]::FromImage($bmp)\n$g.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bmp.Size)\n$g.Dispose()\n$rx = [int]$args[1]; $ry = [int]$args[2]; $rw = [int]$args[3]; $rh = [int]$args[4]\n$src = New-Object System.Drawing.Rectangle($rx, $ry, $rw, $rh)\n$crop = New-Object System.Drawing.Bitmap($rw, $rh)\n$g2 = [System.Drawing.Graphics]::FromImage($crop)\n$g2.DrawImage($bmp, (New-Object System.Drawing.Rectangle(0, 0, $rw, $rh)), $src, [System.Drawing.GraphicsUnit]::Pixel)\n$g2.Dispose()\n$crop.Save($args[0], [System.Drawing.Imaging.ImageFormat]::Png)\n$crop.Dispose()\n$bmp.Dispose()\n";
    let body = format!("$ErrorActionPreference = 'Stop'\n{body}");
    run_screenshot_capture(
        &body,
        &dest_path,
        &[
            x.to_string(),
            y.to_string(),
            w.to_string(),
            h.to_string(),
        ],
    )
}

pub fn capture_screenshot_full() -> Result<PathBuf, String> {
    let _ = std::fs::create_dir_all(kimi_home().join("screens"));
    let dest_path = kimi_home()
        .join("screens")
        .join(format!("screen-{}-{}.png", std::process::id(), random_hex16()));
    let body = "$ErrorActionPreference = 'Stop'\nAdd-Type -AssemblyName System.Windows.Forms\nAdd-Type -AssemblyName System.Drawing\n$bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen\n$bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)\n$g = [System.Drawing.Graphics]::FromImage($bmp)\n$g.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bmp.Size)\n$g.Dispose()\n$bmp.Save($args[0], [System.Drawing.Imaging.ImageFormat]::Png)\n$bmp.Dispose()\n";
    run_screenshot_capture(body, &dest_path, &[])
}
