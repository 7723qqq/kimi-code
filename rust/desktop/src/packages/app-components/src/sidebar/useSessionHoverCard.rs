//! Port of `packages/app-components/src/sidebar/useSessionHoverCard.ts`.

pub const TS_SOURCE: &str = "packages/app-components/src/sidebar/useSessionHoverCard.ts";
pub const TS_LINES: usize = 112;

pub const OPEN_DELAY_MS: f64 = 500.0;
pub const CLOSE_DELAY_MS: f64 = 140.0;
pub const CARD_WIDTH: f64 = 460.0;
pub const ANCHOR_GAP: f64 = 12.0;
pub const VIEWPORT_MARGIN: f64 = 12.0;

pub trait SessionHoverTarget {
    fn is_connected(&self) -> bool;
    fn bounding_rect(&self) -> (f64, f64);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionHoverCardElement {
    pub offset_width: Option<f64>,
    pub offset_height: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionHoverCardStyle {
    pub left: String,
    pub top: String,
    pub maxWidth: String,
    pub maxHeight: String,
}

fn js_num(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value == 0.0 {
        return "0".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if value.fract() == 0.0 && value.abs() < 1e21 {
        return format!("{}", value as i64);
    }
    format!("{}", value)
}

pub struct SessionHoverCardController {
    pub open: bool,
    pub card_style: Option<SessionHoverCardStyle>,
    pub card_el: Option<SessionHoverCardElement>,
    anchor: Option<(f64, f64)>,
    open_timer: Option<(u64, f64, Box<dyn SessionHoverTarget>)>,
    close_timer: Option<(u64, f64)>,
    next_timer_id: u64,
    now_ms: f64,
    listeners_attached: bool,
    pointer_can_hover: bool,
}

impl SessionHoverCardController {
    pub fn new(now_ms: f64, pointer_can_hover: bool) -> Self {
        Self {
            open: false,
            card_style: None,
            card_el: None,
            anchor: None,
            open_timer: None,
            close_timer: None,
            next_timer_id: 1,
            now_ms,
            listeners_attached: false,
            pointer_can_hover,
        }
    }

    pub fn set_now(&mut self, now_ms: f64) {
        self.now_ms = now_ms;
    }

    pub fn set_pointer_can_hover(&mut self, pointer_can_hover: bool) {
        self.pointer_can_hover = pointer_can_hover;
    }

    pub fn listeners_attached(&self) -> bool {
        self.listeners_attached
    }

    pub fn open_timer_active(&self) -> bool {
        self.open_timer.is_some()
    }

    pub fn close_timer_active(&self) -> bool {
        self.close_timer.is_some()
    }

    pub fn set_card_el(&mut self, element: Option<SessionHoverCardElement>) {
        self.card_el = element;
    }

    pub fn place(&mut self, viewport: Option<(f64, f64)>) {
        let Some(anchor) = self.anchor else { return; };
        let Some((inner_width, inner_height)) = viewport else { return; };
        let max_width = CARD_WIDTH.min(inner_width - 2.0 * VIEWPORT_MARGIN);
        let measured_width = self.card_el.as_ref().and_then(|el| el.offset_width);
        let width = match measured_width {
            Some(width) if width != 0.0 && !width.is_nan() => width,
            _ => max_width,
        };
        let height = self
            .card_el
            .as_ref()
            .and_then(|el| el.offset_height)
            .unwrap_or(0.0);
        let left = VIEWPORT_MARGIN.max(
            (anchor.0 + ANCHOR_GAP).min(inner_width - width - VIEWPORT_MARGIN),
        );
        let top = VIEWPORT_MARGIN.max(
            (anchor.1 - 4.0).min(inner_height - height - VIEWPORT_MARGIN),
        );
        let max_height = 120.0_f64.max(inner_height - 2.0 * VIEWPORT_MARGIN);
        self.card_style = Some(SessionHoverCardStyle {
            left: format!("{}px", js_num(left.round())),
            top: format!("{}px", js_num(top.round())),
            maxWidth: format!("{}px", js_num(max_width)),
            maxHeight: format!("{}px", js_num(max_height)),
        });
    }

    pub fn place_current(&mut self, viewport: Option<(f64, f64)>) {
        self.place(viewport);
    }

    pub fn on_scroll(&mut self, target_inside_card: bool) {
        if target_inside_card {
            return;
        }
        self.close();
    }

    fn remove_listeners(&mut self) {
        self.listeners_attached = false;
    }

    pub fn clear_timers(&mut self) {
        self.open_timer = None;
        self.close_timer = None;
    }

    pub fn close(&mut self) {
        self.clear_timers();
        if !self.open {
            return;
        }
        self.open = false;
        self.anchor = None;
        self.remove_listeners();
    }

    pub fn on_window_resize(&mut self) {
        self.close();
    }

    pub fn on_window_blur(&mut self) {
        self.close();
    }

    pub fn schedule_open(&mut self, target: Box<dyn SessionHoverTarget>) {
        self.clear_timers();
        if self.open || !self.pointer_can_hover {
            return;
        }
        let id = self.next_timer_id;
        self.next_timer_id += 1;
        self.open_timer = Some((id, self.now_ms + OPEN_DELAY_MS, target));
    }

    pub fn cancel_close(&mut self) {
        self.close_timer = None;
    }

    pub fn schedule_close(&mut self) {
        self.open_timer = None;
        self.cancel_close();
        if !self.open {
            return;
        }
        let id = self.next_timer_id;
        self.next_timer_id += 1;
        self.close_timer = Some((id, self.now_ms + CLOSE_DELAY_MS));
    }

    /// Fires due timers. `viewport`/`next_tick_viewport` are supplied by the
    /// host on each frame so placement uses current window dimensions.
    pub fn advance(&mut self, viewport: Option<(f64, f64)>) {
        if let Some((_, deadline, _)) = &self.open_timer {
            if self.now_ms >= *deadline {
                let (_, _, target) = self.open_timer.take().unwrap();
                if !target.is_connected() {
                    return;
                }
                let rect = target.bounding_rect();
                self.anchor = Some(rect);
                self.open = true;
                self.place(viewport);
                self.listeners_attached = true;
                // nextTick(place) runs placement again after DOM update.
                self.place(viewport);
            }
        }
        if let Some((_, deadline)) = &self.close_timer {
            if self.now_ms >= *deadline {
                self.close_timer = None;
                self.close();
            }
        }
    }

    pub fn dispose(&mut self) {
        self.clear_timers();
        self.remove_listeners();
    }
}

pub fn use_session_hover_card(now_ms: f64, pointer_can_hover: bool) -> SessionHoverCardController {
    SessionHoverCardController::new(now_ms, pointer_can_hover)
}

pub fn useSessionHoverCard(now_ms: f64, pointer_can_hover: bool) -> SessionHoverCardController {
    use_session_hover_card(now_ms, pointer_can_hover)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Target {
        connected: bool,
        rect: (f64, f64),
    }

    impl SessionHoverTarget for Target {
        fn is_connected(&self) -> bool {
            self.connected
        }
        fn bounding_rect(&self) -> (f64, f64) {
            self.rect
        }
    }

    fn target(connected: bool, right: f64, top: f64) -> Box<dyn SessionHoverTarget> {
        Box::new(Target { connected, rect: (right, top) })
    }

    #[core::prelude::v1::test]
    fn open_delay_ignores_disconnected_and_respects_hover_capability() {
        let mut c = use_session_hover_card(0.0, false);
        c.schedule_open(target(true, 100.0, 50.0));
        assert!(!c.open_timer_active() && !c.open);
        let mut c = use_session_hover_card(0.0, true);
        c.schedule_open(target(false, 100.0, 50.0));
        c.set_now(500.0);
        c.advance(Some((1280.0, 800.0)));
        assert!(!c.open);
        assert!(!c.listeners_attached());
        c.schedule_open(target(true, 100.0, 50.0));
        c.set_now(1000.0);
        c.advance(Some((1280.0, 800.0)));
        assert!(c.open);
        assert!(c.listeners_attached());
    }

    #[core::prelude::v1::test]
    fn place_uses_measured_dimensions_or_max_width_and_rounds() {
        let mut c = use_session_hover_card(0.0, true);
        c.schedule_open(target(true, 1000.4, 700.6));
        c.set_now(500.0);
        c.advance(Some((1280.0, 800.0)));
        let style = c.card_style.clone().unwrap();
        // width falls back to min(460, 1280-24)=460; left max(12,min(1012.4,808))=808
        assert_eq!(style.left, "808px");
        // height 0 => top min(696.6, 788)=696.6 round=697
        assert_eq!(style.top, "697px");
        assert_eq!(style.maxWidth, "460px");
        assert_eq!(style.maxHeight, "776px");
        // measured width/height take precedence when truthy.
        c.set_card_el(Some(SessionHoverCardElement {
            offset_width: Some(300.0),
            offset_height: Some(200.0),
        }));
        c.place(Some((1280.0, 800.0)));
        let style = c.card_style.clone().unwrap();
        // left min(1012.4, 1280-300-12=968) = 968
        assert_eq!(style.left, "968px");
        // top min(696.6, 800-200-12=588) = 588
        assert_eq!(style.top, "588px");
        assert_eq!(style.maxWidth, "460px");
        // zero offsetWidth falls back to maxWidth.
        c.set_card_el(Some(SessionHoverCardElement {
            offset_width: Some(0.0),
            offset_height: None,
        }));
        c.place(Some((1280.0, 800.0)));
        assert_eq!(c.card_style.as_ref().unwrap().left, "808px");
    }

    #[core::prelude::v1::test]
    fn small_viewport_clamps_and_rounds() {
        let mut c = use_session_hover_card(0.0, true);
        c.schedule_open(target(true, 500.0, 20.0));
        c.set_now(500.0);
        c.advance(Some((360.0, 260.0)));
        let style = c.card_style.unwrap();
        assert_eq!(style.maxWidth, "336px");
        assert_eq!(style.maxHeight, "236px");
        assert_eq!(style.left, "12px");
        // top max(12,min(16, 260-0-12=248))=16
        assert_eq!(style.top, "16px");
    }

    #[core::prelude::v1::test]
    fn close_delay_cancel_and_scroll_listener_behavior() {
        let mut c = use_session_hover_card(0.0, true);
        c.schedule_open(target(true, 10.0, 10.0));
        c.set_now(500.0);
        c.advance(Some((800.0, 600.0)));
        assert!(c.open);
        c.schedule_close();
        assert!(c.close_timer_active());
        c.cancel_close();
        assert!(!c.close_timer_active());
        c.set_now(1000.0);
        c.advance(Some((800.0, 600.0)));
        assert!(c.open);
        c.schedule_close();
        c.set_now(1139.0);
        c.advance(Some((800.0, 600.0)));
        assert!(c.open);
        c.set_now(1140.0);
        c.advance(Some((800.0, 600.0)));
        assert!(!c.open);
        assert!(!c.listeners_attached());
        assert!(c.anchor.is_none());

        // Schedule close while closed does nothing.
        c.schedule_close();
        assert!(!c.close_timer_active());

        // Scroll inside card keeps it open; scrolling outside closes.
        c.schedule_open(target(true, 10.0, 10.0));
        c.set_now(1640.0);
        c.advance(Some((800.0, 600.0)));
        c.on_scroll(true);
        assert!(c.open);
        c.on_scroll(false);
        assert!(!c.open);

        // Window resize/blur close as well.
        c.schedule_open(target(true, 10.0, 10.0));
        c.set_now(2140.0);
        c.advance(Some((800.0, 600.0)));
        c.on_window_resize();
        assert!(!c.open);
        c.schedule_open(target(true, 10.0, 10.0));
        c.set_now(2640.0);
        c.advance(Some((800.0, 600.0)));
        c.on_window_blur();
        assert!(!c.open);
    }

    #[core::prelude::v1::test]
    fn dispose_clears_timers_and_listeners() {
        let mut c = use_session_hover_card(0.0, true);
        c.schedule_open(target(true, 10.0, 10.0));
        c.set_now(500.0);
        c.advance(Some((800.0, 600.0)));
        c.schedule_close();
        c.dispose();
        assert!(!c.open_timer_active());
        assert!(!c.close_timer_active());
        assert!(!c.listeners_attached());
        c.set_now(900.0);
        c.advance(Some((800.0, 600.0)));
        // dispose only removed listeners/timers; open state itself was not
        // changed by the scope-dispose hook in TS.
        assert!(c.open);
    }
}
