//! Port of `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayNotice.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayNotice.vue";
pub const TS_LINES: usize = 105;

pub const TS_FUNCTIONS: &[&str] = &["place", "show", "scheduleHide"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const NOTICE_GUTTER: f64 = 8.0;
pub const NOTICE_ESTIMATED_HEIGHT: f64 = 72.0;
pub const NOTICE_HIDE_DELAY_MS: u64 = 150;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub message: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NoticePlacement {
    pub below: bool,
    pub top: Option<f64>,
    pub bottom: Option<f64>,
    pub right: f64,
    pub max_width: f64,
}

pub fn notice_placement(
    trigger_rect: (f64, f64, f64, f64),
    viewport_width: f64,
    viewport_height: f64,
) -> NoticePlacement {
    let (_, top, _, bottom) = trigger_rect;
    let below = bottom + 6.0 + NOTICE_ESTIMATED_HEIGHT <= viewport_height - NOTICE_GUTTER;
    let max_width = (viewport_width - NOTICE_GUTTER * 2.0).max(160.0);
    if below {
        NoticePlacement {
            below: true,
            top: Some((bottom + 6.0).round()),
            bottom: None,
            right: NOTICE_GUTTER,
            max_width,
        }
    } else {
        NoticePlacement {
            below: false,
            top: None,
            bottom: Some((viewport_height - top + 6.0).round()),
            right: NOTICE_GUTTER,
            max_width,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayNoticeState {
    pub open: bool,
    pub message: String,
    pub link_label: String,
    pub hide_scheduled: bool,
    pub placement: Option<NoticePlacement>,
}

impl BrowserOverlayNoticeState {
    pub fn new(message: impl Into<String>, link_label: impl Into<String>) -> Self {
        Self {
            open: false,
            message: message.into(),
            link_label: link_label.into(),
            hide_scheduled: false,
            placement: None,
        }
    }

    pub fn show(&mut self, trigger_rect: (f64, f64, f64, f64), viewport_width: f64, viewport_height: f64) {
        self.hide_scheduled = false;
        self.placement = Some(notice_placement(trigger_rect, viewport_width, viewport_height));
        self.open = true;
    }

    pub fn schedule_hide(&mut self) {
        self.hide_scheduled = true;
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.hide_scheduled = false;
    }
}

pub fn browser_overlay_notice_el(
    th: Theme,
    state: &BrowserOverlayNoticeState,
    cx: &mut Context<Desktop>,
) -> AnyElement {
    let mut root = div()
        .id("browser-overlay-notice")
        .flex()
        .child(
            div()
                .id("browser-overlay-notice-badge")
                .px(px(2.))
                .rounded(px(4.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(th.warning)
                .child("⚠")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.browser_overlay_close("action", cx);
                    }),
                ),
        );
    if state.open {
        let message = state.message.clone();
        let link_label = state.link_label.clone();
        root = root.child(
            div()
                .id("browser-overlay-notice-card")
                .mt(px(4.))
                .max_w(px(state.placement.as_ref().map(|p| p.max_width as f32).unwrap_or(320.)))
                .rounded(px(12.))
                .border(px(1.))
                .border_color(th.line)
                .bg(th.bg)
                .px(px(10.))
                .py(px(6.))
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(11.)).text_color(th.text).child(message))
                .child(
                    div()
                        .id("browser-overlay-notice-link")
                        .text_size(px(11.))
                        .text_color(th.accent)
                        .cursor_pointer()
                        .child(link_label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.browser_overlay_close("action", cx);
                            }),
                        ),
                ),
        );
    }
    root.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn places_notice_below_or_above() {
        let below = notice_placement((100.0, 100.0, 80.0, 140.0), 800.0, 600.0);
        assert!(below.below);
        assert_eq!(below.top, Some(146.0));
        assert_eq!(below.right, 8.0);
        let above = notice_placement((100.0, 520.0, 80.0, 560.0), 300.0, 600.0);
        assert!(!above.below);
        assert_eq!(above.bottom, Some(86.0));
        assert_eq!(above.max_width, 284.0);
    }

    #[core::prelude::v1::test]
    fn show_and_hide_lifecycle() {
        let mut state = BrowserOverlayNoticeState::new("msg", "Open");
        state.show((0.0, 0.0, 10.0, 10.0), 800.0, 600.0);
        assert!(state.open);
        assert!(state.placement.is_some());
        state.schedule_hide();
        assert!(state.hide_scheduled);
        state.hide();
        assert!(!state.open && !state.hide_scheduled);
    }
}
