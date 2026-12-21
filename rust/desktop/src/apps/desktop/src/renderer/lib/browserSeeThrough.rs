//! Port of `apps/desktop/src/renderer/lib/browserSeeThrough.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserSeeThrough.ts";
pub const TS_LINES: usize = 47;
pub const BROWSER_SEE_THROUGH_CLASS: &str = "browser-see-through";
pub const HOLE_PROPERTIES: &[&str] = &["--browser-hole-x", "--browser-hole-y", "--browser-hole-w", "--browser-hole-h"];

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserSeeThroughHole {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Default)]
pub struct BrowserSeeThroughState {
    holes: HashMap<String, BrowserSeeThroughHole>,
    order: Vec<String>,
    covered: bool,
}

impl BrowserSeeThroughState {
    pub fn set(&mut self, browser_id: &str, hole: Option<BrowserSeeThroughHole>) -> bool {
        match hole {
            None => {
                if self.holes.remove(browser_id).is_none() { return false; }
                self.order.retain(|id| id != browser_id);
            }
            Some(h) => {
                if self.holes.insert(browser_id.to_string(), h).is_none() {
                    self.order.push(browser_id.to_string());
                } else {
                    self.order.retain(|id| id != browser_id);
                    self.order.push(browser_id.to_string());
                }
            }
        }
        true
    }

    pub fn set_covered(&mut self, next: bool) -> bool {
        if self.covered == next { return false; }
        self.covered = next;
        true
    }

    pub fn has(&self, browser_id: &str) -> bool {
        !self.covered && self.holes.contains_key(browser_id)
    }

    pub fn visible_hole(&self) -> Option<BrowserSeeThroughHole> {
        if self.covered { return None; }
        self.order.last().and_then(|id| self.holes.get(id)).cloned()
    }

    pub fn css_values(&self) -> Option<[f64; 4]> {
        self.visible_hole().map(|h| [h.x, h.y, h.width.max(0.0), h.height.max(0.0)])
    }
}

fn global_state() -> &'static Mutex<BrowserSeeThroughState> {
    static STATE: OnceLock<Mutex<BrowserSeeThroughState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(BrowserSeeThroughState::default()))
}

pub fn set_browser_see_through(browser_id: &str, hole: Option<BrowserSeeThroughHole>) -> bool {
    global_state().lock().unwrap().set(browser_id, hole)
}

pub fn set_browser_see_through_covered(next: bool) -> bool {
    global_state().lock().unwrap().set_covered(next)
}

pub fn has_browser_see_through(browser_id: &str) -> bool {
    global_state().lock().unwrap().has(browser_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_last_hole_and_cover() {
        let mut s = BrowserSeeThroughState::default();
        let h1 = BrowserSeeThroughHole { x: 1.0, y: 2.0, width: -3.0, height: 4.0 };
        let h2 = BrowserSeeThroughHole { x: 5.0, y: 6.0, width: 7.0, height: 8.0 };
        s.set("a", Some(h1));
        s.set("b", Some(h2.clone()));
        assert!(s.has("a"));
        assert_eq!(s.visible_hole(), Some(h2.clone()));
        assert!(s.set_covered(true));
        assert!(!s.has("a"));
        assert_eq!(s.css_values(), None);
        s.set_covered(false);
        assert_eq!(s.css_values(), Some([5.0, 6.0, 7.0, 8.0]));
        assert!(!s.set("missing", None));
        assert!(s.set("a", None));
        assert_eq!(s.visible_hole(), Some(h2));
    }
}