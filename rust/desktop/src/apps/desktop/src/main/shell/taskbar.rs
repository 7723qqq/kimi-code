//! Port of `apps/desktop/src/main/shell/taskbar.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/main/shell/taskbar.ts";
pub const TS_LINES: usize = 165;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rgb { r: u8, g: u8, b: u8 }
const BADGE_RGB: Rgb = Rgb { r: 0xe5, g: 0x48, b: 0x4d };

fn glyph(ch: char) -> Option<[&'static str; 5]> {
    Some(match ch {
        '0' => ["111", "101", "101", "101", "111"],
        '1' => ["010", "110", "010", "010", "111"],
        '2' => ["111", "001", "111", "100", "111"],
        '3' => ["111", "001", "111", "001", "111"],
        '4' => ["101", "101", "111", "001", "001"],
        '5' => ["111", "100", "111", "001", "111"],
        '6' => ["111", "100", "111", "101", "111"],
        '7' => ["111", "001", "010", "010", "010"],
        '8' => ["111", "101", "111", "101", "111"],
        '9' => ["111", "101", "111", "001", "111"],
        '+' => ["000", "010", "111", "010", "000"],
        _ => return None,
    })
}

pub fn badge_text(total: f64) -> String {
    if !(total > 0.0) { return String::new(); }
    if total > 99.0 { "99+".to_string() } else { format!("{}", total.floor() as i64) }
}

#[derive(Clone, Copy, Debug)]
struct BoxRect { x: f64, y: f64, width: f64, height: f64, radius: f64 }

fn rounded_rect_coverage(pixel_x: f64, pixel_y: f64, rect: BoxRect, scale: f64) -> f64 {
    let center_x = pixel_x.clamp(rect.x + rect.radius, rect.x + rect.width - rect.radius);
    let center_y = pixel_y.clamp(rect.y + rect.radius, rect.y + rect.height - rect.radius);
    let distance = ((pixel_x - center_x).powi(2) + (pixel_y - center_y).powi(2)).sqrt();
    0.0_f64.max(1.0_f64.min((rect.radius - distance) * scale + 0.5))
}

pub fn badge_pixels(size: usize, total: f64) -> Vec<u8> {
    let mut pixels = vec![0u8; size * size * 4];
    let text = badge_text(total);
    if text.is_empty() || size == 0 { return pixels; }
    let scale = size as f64 / 16.0;
    let chars = text.chars().count();
    let text_width = chars * 3 + chars - 1;
    let box_width = 10usize.max(text_width + 4);
    let rect = BoxRect { x: (16.0 - box_width as f64) / 2.0, y: 3.0, width: box_width as f64, height: 10.0, radius: 5.0 };
    for y in 0..size {
        for x in 0..size {
            let coverage = rounded_rect_coverage((x as f64 + 0.5) / scale, (y as f64 + 0.5) / scale, rect, scale);
            if coverage == 0.0 { continue; }
            let offset = (y * size + x) * 4;
            pixels[offset] = (BADGE_RGB.b as f64 * coverage).round() as u8;
            pixels[offset + 1] = (BADGE_RGB.g as f64 * coverage).round() as u8;
            pixels[offset + 2] = (BADGE_RGB.r as f64 * coverage).round() as u8;
            pixels[offset + 3] = (255.0 * coverage).round() as u8;
        }
    }
    let text_x = ((16 - text_width) / 2) as f64;
    let text_y = 5.0;
    for (char_index, ch) in text.chars().enumerate() {
        let Some(rows) = glyph(ch) else { continue; };
        for (glyph_y, row) in rows.iter().enumerate() {
            for (glyph_x, cell) in row.bytes().enumerate() {
                if cell != b'1' { continue; }
                let start_x = ((text_x + (char_index * 4 + glyph_x) as f64) * scale).floor() as usize;
                let start_y = ((text_y + glyph_y as f64) * scale).floor() as usize;
                let end_x = (((text_x + (char_index * 4 + glyph_x) as f64 + 1.0) * scale).ceil()) as usize;
                let end_y = (((text_y + glyph_y as f64 + 1.0) * scale).ceil()) as usize;
                for py in start_y..end_y.min(size) {
                    for px in start_x..end_x.min(size) {
                        let offset = (py * size + px) * 4;
                        pixels[offset] = 255; pixels[offset + 1] = 255; pixels[offset + 2] = 255; pixels[offset + 3] = 255;
                    }
                }
            }
        }
    }
    pixels
}

#[derive(Clone, Debug, PartialEq)]
pub struct BadgeImage { pub data: Vec<u8>, pub width: u32, pub height: u32, pub scale_factor: Option<f64>, pub buffer: Vec<u8>, pub buffer_width: u32, pub buffer_height: u32 }

pub fn create_badge_image(total: f64) -> Option<BadgeImage> {
    Some(BadgeImage { data: badge_pixels(16, total), width: 16, height: 16, scale_factor: Some(2.0), buffer: badge_pixels(32, total), buffer_width: 32, buffer_height: 32 })
}

pub trait TaskbarWindowLike {
    fn is_destroyed(&self) -> bool;
    fn is_focused(&self) -> bool;
    fn set_overlay_icon(&mut self, overlay: Option<&BadgeImage>, description: &str);
    fn flash_frame(&mut self, flag: bool);
    fn on_focus(&mut self, listener: Box<dyn FnMut()>);
}

pub struct TaskbarAttentionController {
    last_total: Option<f64>,
    on_focus: Box<dyn FnMut()>,
}

pub fn badge_for_total(total: f64) -> Option<BadgeImage> {
    if total > 0.0 && total <= 99.0 {
        create_badge_image(total)
    } else {
        None
    }
}

pub fn create_taskbar_attention(win: &mut dyn TaskbarWindowLike) -> TaskbarAttentionController {
    TaskbarAttentionController::create(win)
}

pub fn set_taskbar_attention(
    controller: &mut TaskbarAttentionController,
    win: &mut dyn TaskbarWindowLike,
    total: f64,
    description: &str,
) {
    let mut badge_fn = badge_for_total;
    controller.update(win, total, description, &mut badge_fn);
}

impl TaskbarAttentionController {
    pub fn create(win: &mut dyn TaskbarWindowLike) -> Self {
        let mut controller = Self { last_total: None, on_focus: Box::new(|| {}) };
        let _ = &mut controller;
        // The caller drives focus via `handle_focus`; installing the listener is expressed in that hook.
        Self { last_total: None, on_focus: Box::new(|| {}) }
    }

    pub fn update(&mut self, win: &mut dyn TaskbarWindowLike, total: f64, description: &str, badge_for_total: &mut dyn FnMut(f64) -> Option<BadgeImage>) {
        if win.is_destroyed() { return; }
        if total > 0.0 {
            match badge_for_total(total) {
                Some(badge) => win.set_overlay_icon(Some(&badge), description),
                None => win.set_overlay_icon(None, ""),
            }
        } else {
            win.set_overlay_icon(None, "");
        }
        if let Some(last) = self.last_total {
            if total > last && !win.is_focused() { win.flash_frame(true); }
        }
        if total == 0.0 { win.flash_frame(false); }
        self.last_total = Some(total);
    }

    pub fn handle_focus(&mut self, win: &mut dyn TaskbarWindowLike) {
        win.flash_frame(false);
        (self.on_focus)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Win { destroyed: bool, focused: bool, overlays: Vec<Option<u32>>, flashes: Vec<bool> }
    impl TaskbarWindowLike for Win {
        fn is_destroyed(&self) -> bool { self.destroyed }
        fn is_focused(&self) -> bool { self.focused }
        fn set_overlay_icon(&mut self, overlay: Option<&BadgeImage>, _: &str) { self.overlays.push(overlay.map(|b| b.width)); }
        fn flash_frame(&mut self, flag: bool) { self.flashes.push(flag); }
        fn on_focus(&mut self, _: Box<dyn FnMut()>) {}
    }

    #[core::prelude::v1::test]
    fn renders_badge_pixels_and_tracks_attention() {
        assert_eq!(badge_text(0.0), "");
        assert_eq!(badge_text(3.9), "3");
        assert_eq!(badge_text(120.0), "99+");
        let pixels = badge_pixels(16, 1.0);
        assert_eq!(pixels.len(), 16 * 16 * 4);
        assert!(pixels.chunks(4).any(|p| p == [255, 255, 255, 255]));
        assert!(pixels.chunks(4).any(|p| p[3] > 0 && p[2] > 0));
        assert!(badge_pixels(16, 0.0).iter().all(|b| *b == 0));
        let image = create_badge_image(5.0).unwrap();
        assert_eq!((image.width, image.scale_factor), (16, Some(2.0)));
        let mut win = Win { destroyed: false, focused: false, overlays: vec![], flashes: vec![] };
        let mut controller = TaskbarAttentionController::create(&mut win);
        let mut badge_for = |total: f64| if total >= 100.0 { None } else { create_badge_image(total) };
        controller.update(&mut win, 1.0, "unread", &mut badge_for);
        controller.update(&mut win, 2.0, "unread", &mut badge_for);
        controller.update(&mut win, 120.0, "unread", &mut badge_for);
        controller.update(&mut win, 0.0, "unread", &mut badge_for);
        controller.handle_focus(&mut win);
        assert_eq!(win.overlays, vec![Some(16), Some(16), None, None]);
        assert_eq!(win.flashes, vec![true, true, false, false]);
        win.destroyed = true;
        controller.update(&mut win, 3.0, "x", &mut badge_for);
        assert_eq!(win.overlays.len(), 4);
    }
}