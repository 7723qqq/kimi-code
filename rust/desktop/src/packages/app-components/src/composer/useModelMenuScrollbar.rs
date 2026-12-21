//! Port of `packages/app-components/src/composer/useModelMenuScrollbar.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-components/src/composer/useModelMenuScrollbar.ts";
pub const TS_LINES: usize = 51;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollMetrics {
    pub scroll_top: f64,
    pub client_height: f64,
    pub scroll_height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelMenuScrollbarState {
    pub scrolled_up: bool,
    pub can_scroll_down: bool,
    pub scrolling: bool,
}

impl ModelMenuScrollbarState {
    pub fn sync(&mut self, metrics: Option<ScrollMetrics>) {
        let m = metrics.unwrap_or_default();
        self.scrolled_up = metrics.is_some() && m.scroll_top > 0.0;
        self.can_scroll_down = metrics.is_some() && m.scroll_top + m.client_height < m.scroll_height - 1.0;
    }

    pub fn on_scroll(&mut self, metrics: Option<ScrollMetrics>) {
        self.sync(metrics);
        self.scrolling = true;
    }

    pub fn mask_image(&self) -> Option<String> {
        let fade = "var(--menu-scroll-fade, 20px)";
        if self.scrolled_up && self.can_scroll_down {
            Some(format!("linear-gradient(to bottom, transparent 0, black {fade}, black calc(100% - {fade}), transparent 100%)"))
        } else if self.scrolled_up {
            Some(format!("linear-gradient(to bottom, transparent, black {fade})"))
        } else if self.can_scroll_down {
            Some(format!("linear-gradient(to top, transparent, black {fade})"))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_scroll_edges_and_mask() {
        let mut s = ModelMenuScrollbarState::default();
        s.sync(Some(ScrollMetrics { scroll_top: 0.0, client_height: 100.0, scroll_height: 200.0 }));
        assert!(!s.scrolled_up);
        assert!(s.can_scroll_down);
        assert_eq!(s.mask_image().unwrap(), "linear-gradient(to top, transparent, black var(--menu-scroll-fade, 20px))");
        s.on_scroll(Some(ScrollMetrics { scroll_top: 50.0, client_height: 100.0, scroll_height: 200.0 }));
        assert!(s.scrolling);
        assert!(s.mask_image().unwrap().starts_with("linear-gradient(to bottom, transparent 0, black"));
        s.sync(Some(ScrollMetrics { scroll_top: 100.0, client_height: 100.0, scroll_height: 200.0 }));
        assert_eq!(s.mask_image().unwrap(), "linear-gradient(to bottom, transparent, black var(--menu-scroll-fade, 20px))");
        s.sync(None);
        assert_eq!(s.mask_image(), None);
    }
}