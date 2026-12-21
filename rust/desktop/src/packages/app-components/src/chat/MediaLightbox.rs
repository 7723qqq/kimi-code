//! Desktop methods ported from chat/MediaLightbox.rs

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

    pub fn media_row_el(
        &self,
        line: &TurnLine,
        th: Theme,
        is_user: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let mut imgs: Vec<AnyElement> = Vec::new();
        for (midx, mid) in line.media_ids.iter().enumerate() {
            let mut open_ix: usize = 0;
            for b in line.id.bytes() {
                open_ix = open_ix.wrapping_mul(31).wrapping_add(b as usize);
            }
            let open_ix = open_ix.wrapping_add(midx.wrapping_mul(2_000_003));
            if mid.starts_with("v:") {
                imgs.push(
                    div()
                        .id(("media-video", open_ix))
                        .w(px(72.))
                        .h(px(72.))
                        .rounded(px(8.))
                        .overflow_hidden()
                        .bg(th.well)
                        .border(px(0.5))
                        .border_color(th.line)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .w(px(22.))
                                .h(px(22.))
                                .rounded_full()
                                .bg(th.raised)
                                .border(px(0.5))
                                .border_color(th.line)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.))
                                .text_color(th.text)
                                .child("▶"),
                        )
                        .into_any_element(),
                );
            } else if let Some(path) = self.media_cache.get(mid) {
                let pbuf = std::path::PathBuf::from(path);
                let open_path_s = path.clone();
                let line_id = line.id.clone();
                let user_rail = line.kind == 0;
                let menu_path = open_path_s.clone();
                let menu_line_id = line_id.clone();
                imgs.push(
                    div()
                        .id(("media-open", open_ix))
                        .rounded(px(8.))
                        .overflow_hidden()
                        .cursor_pointer()
                        .child(
                            img(pbuf)
                                .w(px(72.))
                                .h(px(72.))
                                .object_fit(ObjectFit::Cover)
                                .rounded(px(8.)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                let gallery = this.media_gallery_for(&line_id, user_rail);
                                if let Some(ix) = gallery.iter().position(|p| *p == open_path_s) {
                                    this.media_viewer = Some((gallery, ix));
                                    this.media_ctx_menu = None;
                                }
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                                let gallery = this.media_gallery_for(&menu_line_id, user_rail);
                                if let Some(ix) = gallery.iter().position(|p| *p == menu_path) {
                                    this.media_viewer = Some((gallery, ix));
                                }
                                this.media_ctx_menu =
                                    Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                );
            } else if self.media_failed.contains(mid) {
                let mid_retry = mid.clone();
                let mut retry_ix: usize = 0;
                for b in line.id.bytes() {
                    retry_ix = retry_ix.wrapping_mul(31).wrapping_add(b as usize);
                }
                let retry_ix = retry_ix.wrapping_add(midx.wrapping_mul(1_000_003));
                imgs.push(
                    div()
                        .id(("media-retry", retry_ix))
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .cursor_pointer()
                        .child(t(self.locale(), "hdr.img_failed"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.media_failed.remove(&mid_retry);
                                this.media_fetching.remove(&mid_retry);
                                this.queue_media_fetches();
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                );
            } else if self.media_fetching.contains(mid) {
                imgs.push(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.img_loading"))
                        .into_any_element(),
                );
            } else {
                imgs.push(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child("🖼")
                        .into_any_element(),
                );
            }
        }
        if imgs.is_empty() {
            return None;
        }
        Some(
            div()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .mt(px(6.))
                .when(is_user, |d| d.justify_end())
                .children(imgs)
                .into_any_element(),
        )
    }

    pub fn media_gallery_for(&self, line_id: &str, user_rail: bool) -> Vec<String> {
        let mut gallery: Vec<String> = Vec::new();
        for l in &self.lines {
            if user_rail {
                if l.kind != 0 {
                    continue;
                }
            } else if l.id != line_id {
                continue;
            }
            for mid in &l.media_ids {
                if mid.starts_with("v:") {
                    continue;
                }
                if let Some(p) = self.media_cache.get(mid) {
                    gallery.push(p.clone());
                }
            }
        }
        gallery
    }

    pub fn media_image_format(bytes: &[u8]) -> Option<ImageFormat> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(ImageFormat::Png)
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            Some(ImageFormat::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(ImageFormat::Gif)
        } else if bytes.starts_with(b"RIFF") && bytes.len() > 11 && &bytes[8..12] == b"WEBP" {
            Some(ImageFormat::Webp)
        } else if bytes.starts_with(b"BM") {
            Some(ImageFormat::Bmp)
        } else if bytes.starts_with(b"\x00\x00\x01\x00") || bytes.starts_with(b"\x00\x00\x02\x00") {
            Some(ImageFormat::Ico)
        } else if bytes.starts_with(b"II*\x00") || bytes.starts_with(b"MM\x00*") {
            Some(ImageFormat::Tiff)
        } else {
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]);
            let head = head.trim_start();
            if head.starts_with('<')
                && (head.contains("<svg") || head.contains("http://www.w3.org/2000/svg"))
            {
                Some(ImageFormat::Svg)
            } else {
                None
            }
        }
    }

    pub fn media_viewer_nav(&mut self, delta: i32, cx: &mut Context<Self>) {
        if let Some((gallery, ix)) = &mut self.media_viewer {
            let n = gallery.len() as i32;
            if n > 0 {
                *ix = (((*ix as i32 + delta) % n) + n).rem_euclid(n) as usize;
            }
        }
        self.media_ctx_menu = None;
        cx.notify();
    }

    pub fn media_copy_image(&mut self, path: &str, cx: &mut Context<Self>) {
        match std::fs::read(path) {
            Ok(bytes) => match Self::media_image_format(&bytes) {
                Some(fmt) => {
                    let image = Image::from_bytes(fmt, bytes);
                    cx.write_to_clipboard(ClipboardItem::new_image(&image));
                }
                None => {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.to_string()));
                }
            },
            Err(_) => {
                self.status = t(self.locale(), "mediaPreview.copyFailed").to_string();
            }
        }
        cx.notify();
    }

    pub fn media_save_as(&mut self, src: String, cx: &mut Context<Self>) {
        let ext = std::fs::read(&src)
            .ok()
            .and_then(|b| Self::media_image_format(&b))
            .map(|f| f.extension())
            .unwrap_or("png");
        let index = self.media_viewer.as_ref().map(|(_, ix)| *ix).unwrap_or(0);
        let suggested = format!("image-{}.{}", index + 1, ext);
        let dir = std::path::Path::new(&src)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |weak, acx| {
            let picked = rx.await;
            let _ = weak.update(acx, |this, cx| {
                match picked {
                    Ok(Ok(Some(dest))) => {
                        if std::fs::copy(&src, &dest).is_err() {
                            this.status =
                                t(this.locale(), "mediaPreview.saveFailed").to_string();
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(_)) | Err(_) => {
                        this.status = t(this.locale(), "mediaPreview.saveFailed").to_string();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn media_viewer_el(
        &self,
        th: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (gallery, ix) = self.media_viewer.as_ref()?;
        let current = gallery.get(*ix)?.clone();
        let n = gallery.len();
        let many = n > 1;
        let cur_ix = *ix;
        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);
        let locale = self.locale();
        let caption = std::path::Path::new(&current)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let max_w = (vw - 192.).max(280.);
        let max_h = (vh - 150.).max(280.);
        let mut stage = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _ev, _w, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                            this.media_ctx_menu = Some((
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                            ));
                            cx.notify();
                        }),
                    )
                    .child(
                        img(std::path::PathBuf::from(&current))
                            .max_w(px(max_w))
                            .max_h(px(max_h))
                            .object_fit(ObjectFit::Contain)
                            .rounded(px(10.)),
                    ),
            );
        if !caption.is_empty() {
            stage = stage.child(
                div()
                    .max_w(px(max_w))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(hsla(0.0, 0.0, 1.0, 0.85))
                    .child(caption),
            );
        }
        let mut overlay = div()
            .id("media-lightbox")
            .absolute()
            .inset_0()
            .bg(hsla(0.0, 0.0, 0.0, 0.88))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    this.media_viewer = None;
                    this.media_ctx_menu = None;
                    cx.notify();
                }),
            )
            .child(stage)
            .child(
                div()
                    .id("media-lightbox-close")
                    .absolute()
                    .top(px(16.))
                    .right(px(24.))
                    .w(px(36.))
                    .h(px(36.))
                    .rounded_full()
                    .bg(th.raised)
                    .border(px(0.5))
                    .border_color(th.line)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(14.))
                    .text_color(th.text)
                    .hover(|d| d.bg(th.hover))
                    .child("✕")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            cx.stop_propagation();
                            this.media_viewer = None;
                            this.media_ctx_menu = None;
                            cx.notify();
                        }),
                    ),
            );
        if many {
            let mid_y = (vh / 2. - 22.).max(8.);
            overlay = overlay
                .child(
                    div()
                        .id("media-lightbox-counter")
                        .absolute()
                        .top(px(16.))
                        .left(px(16.))
                        .px(px(10.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .bg(hsla(0.0, 0.0, 0.0, 0.5))
                        .text_size(px(12.))
                        .text_color(hsla(0.0, 0.0, 1.0, 0.9))
                        .child(format!("{} / {}", cur_ix + 1, n)),
                )
                .child(
                    div()
                        .id("media-lightbox-prev")
                        .absolute()
                        .top(px(mid_y))
                        .left(px(16.))
                        .w(px(44.))
                        .h(px(44.))
                        .rounded_full()
                        .bg(hsla(0.0, 0.0, 0.0, 0.45))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_size(px(24.))
                        .text_color(hsla(0.0, 0.0, 1.0, 0.95))
                        .hover(|d| d.bg(hsla(0.0, 0.0, 1.0, 0.18)))
                        .child("‹")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                cx.stop_propagation();
                                this.media_viewer_nav(-1, cx);
                            }),
                        ),
                )
                .child(
                    div()
                        .id("media-lightbox-next")
                        .absolute()
                        .top(px(mid_y))
                        .right(px(16.))
                        .w(px(44.))
                        .h(px(44.))
                        .rounded_full()
                        .bg(hsla(0.0, 0.0, 0.0, 0.45))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_size(px(24.))
                        .text_color(hsla(0.0, 0.0, 1.0, 0.95))
                        .hover(|d| d.bg(hsla(0.0, 0.0, 1.0, 0.18)))
                        .child("›")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                cx.stop_propagation();
                                this.media_viewer_nav(1, cx);
                            }),
                        ),
                );
        }
        if let Some((mx, my)) = self.media_ctx_menu {
            let menu_x = mx.min((vw - 200.).max(8.)).max(8.);
            let menu_y = my.min((vh - 180.).max(8.)).max(8.);
            let items: [(&str, i32); 5] = [
                (t(locale, "mediaPreview.copyImage"), 0),
                (t(locale, "mediaPreview.copyPath"), 1),
                (t(locale, "mediaPreview.saveAs"), 2),
                (t(locale, "mediaPreview.reveal"), 3),
                (t(locale, "mediaPreview.openDefault"), 4),
            ];
            let cur = current.clone();
            overlay = overlay.child(
                div()
                    .id("media-lightbox-menu")
                    .absolute()
                    .left(px(menu_x))
                    .top(px(menu_y))
                    .w(px(200.))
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
                    .p(px(4.))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this, _ev, _w, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .children(
                        items
                            .iter()
                            .enumerate()
                            .map(|(item_ix, (label, action))| {
                                let label = label.to_string();
                                let action = *action;
                                let cur = cur.clone();
                                div()
                                    .id(("media-lightbox-menu-item", item_ix))
                                    .h(px(32.))
                                    .px(px(12.))
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(th.hover))
                                    .text_size(px(13.))
                                    .text_color(th.text)
                                    .child(label)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev, _w, cx| {
                                            this.media_ctx_menu = None;
                                            match action {
                                                0 => this.media_copy_image(&cur, cx),
                                                1 => {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(cur.clone()),
                                                    );
                                                    cx.notify();
                                                }
                                                2 => this.media_save_as(cur.clone(), cx),
                                                3 => {
                                                    cx.reveal_path(std::path::Path::new(&cur));
                                                    cx.notify();
                                                }
                                                _ => {
                                                    cx.open_with_system(std::path::Path::new(
                                                        &cur,
                                                    ));
                                                    cx.notify();
                                                }
                                            }
                                        }),
                                    )
                            })
                            .collect::<Vec<_>>(),
                    ),
            );
        }
        Some(overlay.into_any_element())
    }
}
