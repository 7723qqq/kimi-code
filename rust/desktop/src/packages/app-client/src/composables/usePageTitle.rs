//! Port of `packages/app-client/src/composables/usePageTitle.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePageTitle.ts";
pub const TS_LINES: usize = 178;
pub const CANVAS_SIZE: f64 = 64.0;
pub const GLANCE_MAX_PX: f64 = 6.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaviconId { Center, Left, Right, Blink }
impl FaviconId {
    pub fn as_str(self) -> &'static str { match self { Self::Center => "center", Self::Left => "left", Self::Right => "right", Self::Blink => "blink" } }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaviconKeyframe { pub id: FaviconId, pub glance: f64, pub blink: f64, pub foreground_ms: u64, pub background_ms: u64 }

pub const FAVICON_KEYFRAMES: [FaviconKeyframe; 5] = [
    FaviconKeyframe { id: FaviconId::Center, glance: 0.0, blink: 1.0, foreground_ms: 2800, background_ms: 6000 },
    FaviconKeyframe { id: FaviconId::Left, glance: -1.0, blink: 1.0, foreground_ms: 500, background_ms: 1000 },
    FaviconKeyframe { id: FaviconId::Right, glance: 1.0, blink: 1.0, foreground_ms: 500, background_ms: 1000 },
    FaviconKeyframe { id: FaviconId::Center, glance: 0.0, blink: 1.0, foreground_ms: 360, background_ms: 1000 },
    FaviconKeyframe { id: FaviconId::Blink, glance: 0.0, blink: 0.15, foreground_ms: 140, background_ms: 1000 },
];

pub fn in_desktop_shell(is_desktop: bool, has_desktop_bridge: bool) -> bool { is_desktop && has_desktop_bridge }

pub trait CanvasContext2D {
    fn clear_rect(&mut self, x: f64, y: f64, w: f64, h: f64);
    fn set_fill_style(&mut self, style: &str);
    fn begin_path(&mut self);
    fn rounded_rect(&mut self, x: f64, y: f64, w: f64, h: f64, radius: f64) -> bool;
    fn move_to(&mut self, x: f64, y: f64);
    fn arc_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, radius: f64);
    fn close_path(&mut self);
    fn fill(&mut self);
}

fn fill_rounded_rect(ctx: &mut dyn CanvasContext2D, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let radius = r.min(w / 2.0).min(h / 2.0);
    ctx.begin_path();
    if !ctx.rounded_rect(x, y, w, h, radius) {
        ctx.move_to(x + radius, y);
        ctx.arc_to(x + w, y, x + w, y + h, radius);
        ctx.arc_to(x + w, y + h, x, y + h, radius);
        ctx.arc_to(x, y + h, x, y, radius);
        ctx.arc_to(x, y, x + w, y, radius);
        ctx.close_path();
    }
    ctx.fill();
}

pub fn draw_favicon_pose(ctx: &mut dyn CanvasContext2D, glance: f64, blink: f64) {
    ctx.clear_rect(0.0, 0.0, CANVAS_SIZE, CANVAS_SIZE);
    ctx.set_fill_style("#1783FF");
    fill_rounded_rect(ctx, 2.0, 12.0, 60.0, 40.0, 10.0);
    let eye_w = 5.0;
    let eye_h = 2.0_f64.max(16.0 * blink);
    let eye_y = 32.0 - eye_h / 2.0;
    let shift_x = glance * GLANCE_MAX_PX;
    ctx.set_fill_style("#FFFFFF");
    fill_rounded_rect(ctx, 26.5 - eye_w / 2.0 + shift_x, eye_y, eye_w, eye_h, 1.5);
    fill_rounded_rect(ctx, 37.5 - eye_w / 2.0 + shift_x, eye_y, eye_w, eye_h, 1.5);
}

pub trait FaviconCanvasFactory {
    fn create_canvas(&mut self) -> Option<Box<dyn FaviconCanvas>>;
}
pub trait FaviconCanvas {
    fn context(&mut self) -> Option<&mut dyn CanvasContext2D>;
    fn to_data_url(&self, mime: &str) -> String;
    fn release(&mut self);
}

pub fn prerender_favicon_frames(factory: &mut dyn FaviconCanvasFactory) -> Option<HashMap<FaviconId, String>> {
    let mut canvas = factory.create_canvas()?;
    let mut frames = HashMap::new();
    for step in FAVICON_KEYFRAMES {
        if frames.contains_key(&step.id) { continue; }
        {
            let ctx = canvas.context()?;
            draw_favicon_pose(ctx, step.glance, step.blink);
        }
        let data_url = canvas.to_data_url("image/png");
        if !data_url.starts_with("data:") { return None; }
        frames.insert(step.id, data_url);
    }
    canvas.release();
    Some(frames)
}

pub trait FaviconTitleHost {
    fn set_document_title(&mut self, title: &str);
    fn set_link_href(&mut self, href: &str);
    fn hidden(&self) -> bool;
    fn reduced_motion(&self) -> bool;
    fn set_timer(&mut self, delay_ms: u64) -> u64;
    fn clear_timer(&mut self, timer: u64);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopFaviconTitleHost {
    pub title: String,
    pub link_href: String,
    pub hidden_flag: bool,
    pub reduced_motion_flag: bool,
    pub next_timer: u64,
    pub active_timers: std::collections::BTreeSet<u64>,
}

impl FaviconTitleHost for DesktopFaviconTitleHost {
    fn set_document_title(&mut self, title: &str) { self.title = title.to_string(); }
    fn set_link_href(&mut self, href: &str) { self.link_href = href.to_string(); }
    fn hidden(&self) -> bool { self.hidden_flag }
    fn reduced_motion(&self) -> bool { self.reduced_motion_flag }
    fn set_timer(&mut self, _delay_ms: u64) -> u64 {
        self.next_timer += 1;
        self.active_timers.insert(self.next_timer);
        self.next_timer
    }
    fn clear_timer(&mut self, timer: u64) { self.active_timers.remove(&timer); }
}

pub struct FaviconTitleController {
    frames: HashMap<FaviconId, String>,
    step_index: usize,
    timer: Option<u64>,
    last_href: String,
    pub disposed: bool,
}

impl FaviconTitleController {
    pub fn new(frames: HashMap<FaviconId, String>) -> Self { Self { frames, step_index: 0, timer: None, last_href: String::new(), disposed: false } }

    fn clear_timer(&mut self, host: &mut dyn FaviconTitleHost) {
        if let Some(timer) = self.timer.take() { host.clear_timer(timer); }
    }

    fn apply_frame(&mut self, id: FaviconId, host: &mut dyn FaviconTitleHost) {
        if let Some(href) = self.frames.get(&id) {
            if href != &self.last_href { self.last_href = href.clone(); host.set_link_href(href); }
        }
    }

    pub fn schedule_step(&mut self, host: &mut dyn FaviconTitleHost) {
        self.clear_timer(host);
        if host.reduced_motion() {
            self.step_index = 0;
            self.apply_frame(FaviconId::Center, host);
            return;
        }
        let step = FAVICON_KEYFRAMES[self.step_index % FAVICON_KEYFRAMES.len()];
        self.apply_frame(step.id, host);
        let delay = if host.hidden() { step.background_ms } else { step.foreground_ms };
        self.timer = Some(host.set_timer(delay));
    }

    pub fn on_timer(&mut self, timer: u64, host: &mut dyn FaviconTitleHost) {
        if self.disposed || self.timer != Some(timer) { return; }
        self.timer = None;
        self.step_index = (self.step_index + 1) % FAVICON_KEYFRAMES.len();
        self.schedule_step(host);
    }

    pub fn on_visibility_or_motion_change(&mut self, host: &mut dyn FaviconTitleHost) {
        self.step_index = 0;
        self.schedule_step(host);
    }

    pub fn dispose(&mut self, host: &mut dyn FaviconTitleHost) {
        self.clear_timer(host);
        self.disposed = true;
    }
}

pub fn use_page_title(title: &str, desktop_shell: bool, host: &mut dyn FaviconTitleHost, frames: Option<HashMap<FaviconId, String>>) -> Option<FaviconTitleController> {
    host.set_document_title(title);
    if desktop_shell { return None; }
    let mut controller = FaviconTitleController::new(frames?);
    controller.schedule_step(host);
    Some(controller)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Canvas { calls: Vec<String>, has_round: bool }
    impl CanvasContext2D for Canvas {
        fn clear_rect(&mut self, _: f64, _: f64, _: f64, _: f64) { self.calls.push("clear".into()); }
        fn set_fill_style(&mut self, style: &str) { self.calls.push(format!("style:{style}")); }
        fn begin_path(&mut self) { self.calls.push("begin".into()); }
        fn rounded_rect(&mut self, _: f64, _: f64, _: f64, _: f64, _: f64) -> bool { if self.has_round { self.calls.push("round".into()); } self.has_round }
        fn move_to(&mut self, _: f64, _: f64) { self.calls.push("move".into()); }
        fn arc_to(&mut self, _: f64, _: f64, _: f64, _: f64, _: f64) { self.calls.push("arc".into()); }
        fn close_path(&mut self) {}
        fn fill(&mut self) { self.calls.push("fill".into()); }
    }
    struct CanvasObj { ctx: Canvas, url: String }
    impl FaviconCanvas for CanvasObj {
        fn context(&mut self) -> Option<&mut dyn CanvasContext2D> { Some(&mut self.ctx) }
        fn to_data_url(&self, mime: &str) -> String { format!("data:{mime};base64,{}", self.url) }
        fn release(&mut self) {}
    }
    struct Factory { count: usize }
    impl FaviconCanvasFactory for Factory {
        fn create_canvas(&mut self) -> Option<Box<dyn FaviconCanvas>> { self.count += 1; Some(Box::new(CanvasObj { ctx: Canvas { calls: vec![], has_round: false }, url: "x".into() })) }
    }
    struct Host { hrefs: Vec<String>, timers: Vec<u64>, cleared: Vec<u64>, next: u64, hidden: bool, reduced: bool, title: String }
    impl FaviconTitleHost for Host {
        fn set_document_title(&mut self, title: &str) { self.title = title.to_string(); }
        fn set_link_href(&mut self, href: &str) { self.hrefs.push(href.to_string()); }
        fn hidden(&self) -> bool { self.hidden }
        fn reduced_motion(&self) -> bool { self.reduced }
        fn set_timer(&mut self, delay_ms: u64) -> u64 { self.next += 1; self.timers.push(delay_ms); self.next }
        fn clear_timer(&mut self, timer: u64) { self.cleared.push(timer); }
    }

    #[core::prelude::v1::test]
    fn draws_poses_prerenders_and_schedules_frames() {
        let mut ctx = Canvas { calls: vec![], has_round: false };
        draw_favicon_pose(&mut ctx, -1.0, 0.0);
        assert!(ctx.calls.contains(&"arc".to_string()));
        assert_eq!(ctx.calls.last().map(String::as_str), Some("fill"));
        let mut factory = Factory { count: 0 };
        let frames = prerender_favicon_frames(&mut factory).unwrap();
        assert_eq!(frames.len(), 4);
        assert_eq!(frames[&FaviconId::Center], "data:image/png;base64,x");
        let mut host = Host { hrefs: vec![], timers: vec![], cleared: vec![], next: 0, hidden: true, reduced: false, title: String::new() };
        // use_favicon controller with frames:
        let mut controller = FaviconTitleController::new(frames);
        controller.schedule_step(&mut host);
        assert_eq!(controller.timer, Some(1));
        assert_eq!(host.timers[0], 6000);
        controller.on_timer(1, &mut host);
        assert_eq!(host.hrefs, vec!["data:image/png;base64,x"]);
        // all frames share same href in test canvas; timers still advance via 500ms foreground/background
        assert_eq!(host.timers[1], 1000);
        host.reduced = true;
        controller.on_visibility_or_motion_change(&mut host);
        assert_eq!(controller.timer, None);
        controller.dispose(&mut host);
        assert!(controller.disposed);
        let mut host2 = Host { hrefs: vec![], timers: vec![], cleared: vec![], next: 0, hidden: false, reduced: false, title: String::new() };
        assert!(use_page_title("Kimi Code", true, &mut host2, None).is_none());
        assert_eq!(host2.title, "Kimi Code");
        assert!(in_desktop_shell(true, true));
    }
}