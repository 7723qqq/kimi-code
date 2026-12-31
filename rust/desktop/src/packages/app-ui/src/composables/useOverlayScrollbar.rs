//! Port of `packages/app-ui/src/composables/useOverlayScrollbar.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-ui/src/composables/useOverlayScrollbar.ts";
pub const TS_LINES: usize = 152;

pub const TS_FUNCTIONS: &[&str] = &[
    "overlayScrollbarThumb",
    "dragOverlayScrollbarThumb",
    "useOverlayScrollbar",
];

pub const SCROLL_IDLE_HIDE_MS: u64 = 900;
pub const DEFAULT_TRACK_INSET: f64 = 0.0;
pub const DEFAULT_THUMB_MIN: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayScrollbarThumb {
    pub top: f64,
    pub height: f64,
}

pub fn overlay_scrollbar_thumb(
    scroll_top: f64,
    scroll_height: f64,
    client_height: f64,
    track_inset: f64,
    thumb_min: f64,
) -> Option<OverlayScrollbarThumb> {
    if scroll_height <= client_height + 1.0 {
        return None;
    }
    let track = client_height - track_inset * 2.0;
    if track <= 0.0 {
        return None;
    }
    let height = track.min(thumb_min.max((client_height / scroll_height) * track));
    let max_scroll = scroll_height - client_height;
    let top = track_inset + (scroll_top / max_scroll) * (track - height);
    Some(OverlayScrollbarThumb { top, height })
}

/// Rust model of the CSS custom-property number read (`getComputedStyle(el)
/// .getPropertyValue(name)` then `Number.parseFloat`).
pub fn read_css_number(raw: Option<&str>, fallback: f64) -> f64 {
    let Some(raw) = raw else { return fallback };
    let trimmed = raw.trim();
    let mut end = 0usize;
    let bytes = trimmed.as_bytes();
    if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
        end += 1;
    }
    let digits_start = end;
    let mut seen_digit = false;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
        seen_digit = true;
    }
    if end < bytes.len() && bytes[end] == b'.' {
        end += 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
            seen_digit = true;
        }
    }
    if !seen_digit {
        return fallback;
    }
    if end < bytes.len() && (bytes[end] == b'e' || bytes[end] == b'E') {
        let mut probe = end + 1;
        if probe < bytes.len() && (bytes[probe] == b'+' || bytes[probe] == b'-') {
            probe += 1;
        }
        let exp_start = probe;
        while probe < bytes.len() && bytes[probe].is_ascii_digit() {
            probe += 1;
        }
        if probe > exp_start {
            end = probe;
        }
    }
    let _ = digits_start;
    trimmed[..end]
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .unwrap_or(fallback)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarDrag {
    pub pointer_id: i64,
    pub track_range: f64,
    pub scroll_range: f64,
    pub start_y: f64,
    pub start_scroll_top: f64,
}

impl ScrollbarDrag {
    pub fn start(
        pointer_id: i64,
        client_y: f64,
        scroll_top: f64,
        client_height: f64,
        scroll_height: f64,
        thumb_height: f64,
        track_inset: f64,
    ) -> Self {
        Self {
            pointer_id,
            track_range: client_height - track_inset * 2.0 - thumb_height,
            scroll_range: scroll_height - client_height,
            start_y: client_y,
            start_scroll_top: scroll_top,
        }
    }

    pub fn on_move(&self, pointer_id: i64, client_y: f64) -> Option<f64> {
        if pointer_id != self.pointer_id || self.track_range <= 0.0 {
            return None;
        }
        Some(self.start_scroll_top + ((client_y - self.start_y) / self.track_range) * self.scroll_range)
    }
}

pub struct OverlayScrollbarController {
    thumb: Option<OverlayScrollbarThumb>,
    list_hover: bool,
    thumb_hover: bool,
    scrolling: bool,
    dragging: bool,
    hide_timer: Option<u64>,
    next_timer_id: u64,
    active_drag: Option<ScrollbarDrag>,
}

impl Default for OverlayScrollbarController {
    fn default() -> Self {
        Self::new()
    }
}

impl OverlayScrollbarController {
    pub fn new() -> Self {
        Self {
            thumb: None,
            list_hover: false,
            thumb_hover: false,
            scrolling: false,
            dragging: false,
            hide_timer: None,
            next_timer_id: 0,
            active_drag: None,
        }
    }

    pub fn thumb(&self) -> Option<OverlayScrollbarThumb> {
        self.thumb
    }

    pub fn thumb_visible(&self) -> bool {
        self.thumb.is_some()
            && (self.list_hover || self.thumb_hover || self.scrolling || self.dragging)
    }

    pub fn scrolling(&self) -> bool {
        self.scrolling
    }

    pub fn dragging(&self) -> bool {
        self.dragging
    }

    pub fn hide_timer(&self) -> Option<u64> {
        self.hide_timer
    }

    pub fn update(
        &mut self,
        metrics: Option<ScrollMetrics>,
    ) {
        let Some(metrics) = metrics else {
            self.thumb = None;
            return;
        };
        let geometry = overlay_scrollbar_thumb(
            metrics.scroll_top,
            metrics.scroll_height,
            metrics.client_height,
            metrics.track_inset,
            metrics.thumb_min,
        );
        let next = geometry.map(|geometry| OverlayScrollbarThumb {
            top: metrics.offset_top + geometry.top,
            height: geometry.height,
        });
        if let (Some(prev), Some(next)) = (self.thumb, next) {
            if prev.top == next.top && prev.height == next.height {
                return;
            }
        }
        self.thumb = next;
    }

    pub fn mark_scrolling(&mut self) {
        self.scrolling = true;
        self.next_timer_id += 1;
        self.hide_timer = Some(self.next_timer_id);
    }

    pub fn on_hide_timer(&mut self, timer_id: u64) {
        if self.hide_timer == Some(timer_id) {
            self.scrolling = false;
            self.hide_timer = None;
        }
    }

    pub fn on_thumb_pointer_down(
        &mut self,
        pointer_id: i64,
        client_y: f64,
        metrics: ScrollMetrics,
    ) -> bool {
        let Some(current) = self.thumb else { return false };
        if let Some(active) = self.active_drag.take() {
            let _ = active;
        }
        self.dragging = true;
        self.active_drag = Some(ScrollbarDrag::start(
            pointer_id,
            client_y,
            metrics.scroll_top,
            metrics.client_height,
            metrics.scroll_height,
            current.height,
            metrics.track_inset,
        ));
        true
    }

    pub fn on_pointer_move(&self, pointer_id: i64, client_y: f64) -> Option<f64> {
        self.active_drag.as_ref().and_then(|drag| drag.on_move(pointer_id, client_y))
    }

    pub fn stop_drag(&mut self) {
        self.dragging = false;
        self.active_drag = None;
    }

    pub fn on_pointer_up(&mut self, pointer_id: i64) -> bool {
        let matches = self
            .active_drag
            .as_ref()
            .is_some_and(|drag| drag.pointer_id == pointer_id);
        if !matches {
            return false;
        }
        self.stop_drag();
        true
    }

    pub fn on_list_mouse_enter(&mut self) {
        self.list_hover = true;
    }
    pub fn on_list_mouse_leave(&mut self) {
        self.list_hover = false;
    }
    pub fn on_thumb_mouse_enter(&mut self) {
        self.thumb_hover = true;
    }
    pub fn on_thumb_mouse_leave(&mut self) {
        self.thumb_hover = false;
    }

    pub fn on_before_unmount(&mut self) {
        self.hide_timer = None;
        self.stop_drag();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollMetrics {
    pub scroll_top: f64,
    pub scroll_height: f64,
    pub client_height: f64,
    pub offset_top: f64,
    pub track_inset: f64,
    pub thumb_min: f64,
}

impl ScrollMetrics {
    pub fn from_element(scroll_top: f64, scroll_height: f64, client_height: f64, offset_top: f64) -> Self {
        Self {
            scroll_top,
            scroll_height,
            client_height,
            offset_top,
            track_inset: DEFAULT_TRACK_INSET,
            thumb_min: DEFAULT_THUMB_MIN,
        }
    }
}

/// `dragOverlayScrollbarThumb`: maps pointer delta along the track to the next `scroll_top`.
pub fn drag_overlay_scrollbar_thumb(
    start_scroll_top: f64,
    pointer_delta: f64,
    scroll_height: f64,
    client_height: f64,
    thumb_height: f64,
    track_inset: f64,
) -> f64 {
    let max_scroll = (scroll_height - client_height).max(0.0);
    let track = (client_height - track_inset * 2.0 - thumb_height).max(0.0);
    if max_scroll == 0.0 || track == 0.0 {
        return start_scroll_top.clamp(0.0, max_scroll);
    }
    (start_scroll_top + pointer_delta * (max_scroll / track)).clamp(0.0, max_scroll)
}

/// Facade for `useOverlayScrollbar()`.
pub fn use_overlay_scrollbar(metrics: ScrollMetrics) -> Option<OverlayScrollbarThumb> {
    overlay_scrollbar_thumb(
        metrics.scroll_top,
        metrics.scroll_height,
        metrics.client_height,
        metrics.track_inset,
        metrics.thumb_min,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_thumb_geometry() {
        assert_eq!(overlay_scrollbar_thumb(0.0, 400.0, 400.0, 0.0, 24.0), None);
        assert_eq!(overlay_scrollbar_thumb(0.0, 401.0, 400.0, 0.0, 24.0), None);
        assert_eq!(overlay_scrollbar_thumb(0.0, 800.0, 40.0, 20.0, 24.0), None);
        assert_eq!(
            overlay_scrollbar_thumb(0.0, 800.0, 400.0, 0.0, 24.0),
            Some(OverlayScrollbarThumb { top: 0.0, height: 200.0 })
        );
        assert_eq!(
            overlay_scrollbar_thumb(200.0, 800.0, 400.0, 0.0, 24.0),
            Some(OverlayScrollbarThumb { top: 100.0, height: 200.0 })
        );
        assert_eq!(
            overlay_scrollbar_thumb(400.0, 800.0, 400.0, 0.0, 24.0),
            Some(OverlayScrollbarThumb { top: 200.0, height: 200.0 })
        );
        assert_eq!(
            overlay_scrollbar_thumb(0.0, 10000.0, 400.0, 0.0, 24.0),
            Some(OverlayScrollbarThumb { top: 0.0, height: 24.0 })
        );
        assert_eq!(
            overlay_scrollbar_thumb(0.0, 60.0, 20.0, 0.0, 24.0),
            Some(OverlayScrollbarThumb { top: 0.0, height: 20.0 })
        );
        assert_eq!(
            overlay_scrollbar_thumb(0.0, 800.0, 400.0, 8.0, 24.0),
            Some(OverlayScrollbarThumb { top: 8.0, height: 192.0 })
        );
        assert_eq!(
            overlay_scrollbar_thumb(400.0, 800.0, 400.0, 8.0, 24.0),
            Some(OverlayScrollbarThumb { top: 200.0, height: 192.0 })
        );
    }

    #[core::prelude::v1::test]
    fn parses_css_numbers() {
        assert_eq!(read_css_number(None, 24.0), 24.0);
        assert_eq!(read_css_number(Some(""), 24.0), 24.0);
        assert_eq!(read_css_number(Some("8px"), 0.0), 8.0);
        assert_eq!(read_css_number(Some(" 12.5px "), 0.0), 12.5);
        assert_eq!(read_css_number(Some("1e2px"), 0.0), 100.0);
        assert_eq!(read_css_number(Some("abc"), 7.0), 7.0);
    }

    #[core::prelude::v1::test]
    fn keeps_thumb_identity_and_reveals_on_hover_and_scroll() {
        let mut controller = OverlayScrollbarController::new();
        let metrics = ScrollMetrics::from_element(0.0, 800.0, 400.0, 0.0);
        controller.update(Some(metrics));
        let first = controller.thumb().unwrap();
        controller.update(Some(metrics));
        assert_eq!(controller.thumb(), Some(first));
        assert!(!controller.thumb_visible());
        controller.on_list_mouse_enter();
        assert!(controller.thumb_visible());
        controller.on_list_mouse_leave();
        assert!(!controller.thumb_visible());
        controller.mark_scrolling();
        assert!(controller.thumb_visible());
        let timer = controller.hide_timer().unwrap();
        controller.on_hide_timer(timer);
        assert!(!controller.thumb_visible());
        assert!(!controller.scrolling());

        let moved = ScrollMetrics::from_element(100.0, 800.0, 400.0, 0.0);
        controller.update(Some(moved));
        assert_eq!(controller.thumb().unwrap().top, 50.0);
        controller.update(None);
        assert_eq!(controller.thumb(), None);
        controller.update(Some(ScrollMetrics::from_element(0.0, 800.0, 400.0, 40.0)));
        assert_eq!(controller.thumb().unwrap().top, 40.0);
    }

    #[core::prelude::v1::test]
    fn drags_thumb_and_stops_on_matching_pointer() {
        let mut controller = OverlayScrollbarController::new();
        let metrics = ScrollMetrics::from_element(0.0, 800.0, 400.0, 0.0);
        controller.update(Some(metrics));
        assert!(controller.on_thumb_pointer_down(1, 100.0, metrics));
        assert!(controller.dragging());
        assert_eq!(controller.on_pointer_move(1, 150.0), Some(100.0));
        assert_eq!(controller.on_pointer_move(2, 150.0), None);
        assert!(!controller.on_pointer_up(2));
        assert!(controller.on_pointer_up(1));
        assert!(!controller.dragging());
        assert_eq!(controller.on_pointer_move(1, 150.0), None);
    }
}
