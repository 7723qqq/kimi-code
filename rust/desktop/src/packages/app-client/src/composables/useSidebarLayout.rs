//! Port of `packages/app-client/src/composables/useSidebarLayout.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSidebarLayout.ts";
pub const TS_LINES: usize = 65;
pub const SIDEBAR_WIDTH_KEY: &str = "kimi-web.sidebar-width";
pub const SIDEBAR_COLLAPSED_KEY: &str = "kimi-web.sidebar-collapsed";
pub const SIDEBAR_DEFAULT: f64 = 270.0;
pub const SIDEBAR_MIN: f64 = 220.0;
pub const SIDEBAR_MAX: f64 = 480.0;
pub const CONVERSATION_MIN: f64 = 320.0;
pub const PREVIEW_MIN: f64 = 320.0;

pub fn read_stored_width(raw: Option<&str>) -> f64 {
    match raw {
        None => SIDEBAR_DEFAULT,
        Some(s) => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()).unwrap_or(SIDEBAR_DEFAULT),
    }
}

pub fn sidebar_max_width(viewport_width: f64, preview_open: bool) -> f64 {
    let reserve = CONVERSATION_MIN + if preview_open { PREVIEW_MIN } else { 0.0 };
    SIDEBAR_MAX.min((viewport_width - reserve).max(SIDEBAR_MIN))
}

pub fn sidebar_width(session_col_width: f64, viewport_width: f64, preview_open: bool) -> f64 {
    session_col_width.max(SIDEBAR_MIN).min(sidebar_max_width(viewport_width, preview_open))
}

#[derive(Debug)]
pub struct SidebarLayout {
    pub session_col_width: f64,
    pub sidebar_collapsed: bool,
    pub sidebar_dragging: bool,
    pub viewport_width: f64,
    pub preview_open: bool,
}

impl SidebarLayout {
    pub fn new(stored_width: Option<&str>, stored_collapsed: Option<&str>, viewport_width: f64) -> Self {
        Self {
            session_col_width: read_stored_width(stored_width),
            sidebar_collapsed: stored_collapsed == Some("true"),
            sidebar_dragging: false,
            viewport_width,
            preview_open: false,
        }
    }

    pub fn sidebar_max(&self) -> f64 {
        sidebar_max_width(self.viewport_width, self.preview_open)
    }

    pub fn side_width(&self) -> f64 {
        sidebar_width(self.session_col_width, self.viewport_width, self.preview_open)
    }

    pub fn occupied_width(&self) -> f64 {
        if self.sidebar_collapsed { 0.0 } else { self.side_width() }
    }

    pub fn save_sidebar_collapsed(&self) -> String {
        self.sidebar_collapsed.to_string()
    }

    pub fn toggle_sidebar_collapse(&mut self) -> String {
        self.toggle_collapse()
    }

    pub fn toggle_collapse(&mut self) -> String {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        self.sidebar_collapsed.to_string()
    }
}

pub fn use_sidebar_layout(
    stored_width: Option<&str>,
    stored_collapsed: Option<&str>,
    viewport_width: f64,
) -> SidebarLayout {
    SidebarLayout::new(stored_width, stored_collapsed, viewport_width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_widths_and_collapse() {
        assert_eq!(read_stored_width(None), 270.0);
        assert_eq!(read_stored_width(Some("300")), 300.0);
        assert_eq!(read_stored_width(Some("abc")), 270.0);
        assert_eq!(sidebar_max_width(1300.0, false), 480.0);
        assert_eq!(sidebar_max_width(600.0, false), 280.0);
        assert_eq!(sidebar_max_width(1000.0, true), 360.0);
        assert_eq!(sidebar_width(500.0, 600.0, false), 280.0);
        let mut layout = SidebarLayout::new(Some("500"), Some("false"), 600.0);
        assert_eq!(layout.side_width(), 280.0);
        assert_eq!(layout.occupied_width(), 280.0);
        assert_eq!(layout.toggle_collapse(), "true");
        assert_eq!(layout.occupied_width(), 0.0);
    }
}