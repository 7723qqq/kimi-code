//! Port of `packages/app-components/src/settings/useSettingsSubpage.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-components/src/settings/useSettingsSubpage.ts";
pub const TS_LINES: usize = 115;
pub const SETTLE_FRAMES: usize = 3;
pub const MAX_SETTLE_FRAMES: usize = 30;

pub trait SettingsSubpageDialog {
    fn height(&self) -> f64;
    fn max_height(&self) -> Option<f64>;
}
pub trait SettingsSubpageScroller {
    fn scroll_height(&self) -> f64;
    fn client_height(&self) -> f64;
    fn scroll_top(&self) -> f64;
    fn set_scroll_top(&mut self, top: f64);
    fn dialog(&self) -> Option<Box<dyn SettingsSubpageDialog>>;
    fn origin_connected(&self, origin: u64) -> bool;
    fn focus_origin(&mut self, origin: Option<u64>) {}
}
pub trait FrameDriver { fn next_frame(&mut self); }

pub struct SettingsSubpageHostOps<'a> {
    pub fit: &'a mut dyn FnMut(),
    pub release: &'a mut dyn FnMut(),
    pub header: &'a mut dyn FnMut() -> Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsSubpage<T: Clone + PartialEq> {
    pub page: Option<T>,
    pub fit_height: Option<f64>,
    fit_token: u64,
    origin: Option<u64>,
    scroll_top: f64,
}

impl<T: Clone + PartialEq> Default for SettingsSubpage<T> {
    fn default() -> Self { Self::new() }
}

impl<T: Clone + PartialEq> SettingsSubpage<T> {
    pub fn new() -> Self { Self { page: None, fit_height: None, fit_token: 0, origin: None, scroll_top: 0.0 } }

    fn settled_scroll_height(scroller: &dyn SettingsSubpageScroller, alive: &dyn Fn() -> bool, frames: &mut dyn FrameDriver) -> f64 {
        let mut last = -1.0;
        let mut stable = 0usize;
        for _ in 0..MAX_SETTLE_FRAMES {
            if !alive() { break; }
            frames.next_frame();
            let height = scroller.scroll_height();
            stable = if height == last { stable + 1 } else { 0 };
            last = height;
            if stable >= SETTLE_FRAMES { break; }
        }
        last
    }

    pub fn fit(&mut self, scroller: Option<&dyn SettingsSubpageScroller>, frames: &mut dyn FrameDriver) {
        self.fit_token += 1;
        let token = self.fit_token;
        let alive = || token == self.fit_token && self.page.is_some();
        let Some(scroller) = scroller else { return; };
        let Some(dialog) = scroller.dialog() else { return; };
        let scroll_height = Self::settled_scroll_height(scroller, &alive, frames);
        if !alive() { return; }
        let overflow = scroll_height - scroller.client_height();
        if overflow <= 0.0 { return; }
        let current = dialog.height();
        let target = (current + overflow).ceil();
        self.fit_height = Some(match dialog.max_height() {
            Some(cap) if cap.is_finite() => target.min(cap.floor()),
            _ => target,
        });
    }

    pub fn release(&mut self) {
        self.fit_token += 1;
        self.fit_height = None;
    }

    pub fn open(&mut self, id: T, origin: Option<u64>, scroller: Option<&mut dyn SettingsSubpageScroller>) {
        self.origin = origin;
        self.scroll_top = scroller.as_ref().map(|s| s.scroll_top()).unwrap_or(0.0);
        self.page = Some(id);
        if let Some(scroller) = scroller { scroller.set_scroll_top(0.0); }
    }

    pub fn back(&mut self, scroller: Option<&mut dyn SettingsSubpageScroller>) {
        let Some(_id) = self.page.clone() else { return; };
        self.page = None;
        self.release();
        let origin = self.origin.take();
        let saved_top = self.scroll_top;
        if let Some(scroller) = scroller {
            scroller.set_scroll_top(saved_top);
            let target = origin.filter(|o| scroller.origin_connected(*o));
            scroller.focus_origin(target);
        }
    }

    pub fn reset(&mut self) {
        self.page = None;
        self.release();
        self.origin = None;
    }
}

pub fn use_settings_subpage<T: Clone + PartialEq>() -> SettingsSubpage<T> { SettingsSubpage::new() }

#[cfg(test)]
mod tests {
    use super::*;

    struct Dialog { h: f64, max: Option<f64> }
    impl SettingsSubpageDialog for Dialog {
        fn height(&self) -> f64 { self.h }
        fn max_height(&self) -> Option<f64> { self.max }
    }
    struct Scroller { heights: Vec<f64>, client: f64, top: f64, focused: Vec<Option<u64>>, dialog_open: bool }
    impl SettingsSubpageScroller for Scroller {
        fn scroll_height(&self) -> f64 { 300.0 }
        fn client_height(&self) -> f64 { self.client }
        fn scroll_top(&self) -> f64 { self.top }
        fn set_scroll_top(&mut self, top: f64) { self.top = top; }
        fn dialog(&self) -> Option<Box<dyn SettingsSubpageDialog>> { if self.dialog_open { Some(Box::new(Dialog { h: 400.4, max: Some(500.8) })) } else { None } }
        fn origin_connected(&self, _: u64) -> bool { true }
        fn focus_origin(&mut self, origin: Option<u64>) { self.focused.push(origin); }
    }
    struct Frames;
    impl FrameDriver for Frames { fn next_frame(&mut self) {} }

    #[core::prelude::v1::test]
    fn opens_fits_backs_and_resets() {
        let mut sub = use_settings_subpage::<String>();
        let mut scroller = Scroller { heights: vec![100.0, 300.0, 300.0, 300.0], client: 100.0, top: 44.0, focused: vec![], dialog_open: true };
        sub.open("general".into(), Some(7), Some(&mut scroller));
        assert_eq!(scroller.top, 0.0);
        assert_eq!(sub.page.as_deref(), Some("general"));
        sub.fit(Some(&scroller), &mut Frames);
        assert_eq!(sub.fit_height, Some(500.0));
        // Overflow 200 added to 400.4 = 600.4 -> ceil 601, capped at floor(500.8)=500.
        sub.back(Some(&mut scroller));
        assert!(sub.page.is_none());
        assert!(sub.fit_height.is_none());
        assert_eq!(scroller.top, 44.0);
        assert_eq!(scroller.focused, vec![Some(7)]);
        sub.open("x".into(), None, Some(&mut scroller));
        sub.reset();
        assert!(sub.page.is_none());
    }
}