use super::super::follow_scroll::scroll_key_direction;

pub const USER_SCROLL_TOLERANCE: f64 = 1.0;
pub const SCROLLBAR_FALLBACK_HIT_WIDTH: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollInputSource {
    Wheel,
    Key,
    Touch,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScrollIntent {
    Scroll { source: ScrollInputSource, direction: i8 },
    Press { sticky: bool },
    DragStart,
    DragEnd,
    TouchStart,
    TouchEnd,
    ScrollEnd,
}

#[derive(Debug, Clone, Copy)]
pub struct ScrollbarPointerLike {
    pub target_is_scroller: bool,
    pub client_x: f64,
    pub rect_right: f64,
    pub offset_width: f64,
    pub client_width: f64,
}

pub fn is_unexpected_scroll(top: f64, expected_top: f64) -> bool {
    (top - expected_top).abs() > USER_SCROLL_TOLERANCE
}

pub fn is_scrollbar_pointer(pointer: ScrollbarPointerLike) -> bool {
    if !pointer.target_is_scroller {
        return false;
    }
    let gutter = pointer.offset_width - pointer.client_width;
    pointer.client_x >= pointer.rect_right - if gutter > 0.0 { gutter } else { SCROLLBAR_FALLBACK_HIT_WIDTH }
}

#[derive(Debug, Clone, Copy)]
pub enum ScrollEventLike {
    Wheel { default_prevented: bool, ctrl_key: bool, shift_key: bool, delta_y: f64 },
    KeyDown { key: &'static str, shift_key: bool, default_prevented: bool, is_composing: bool, editable_target: bool },
    PointerDown { default_prevented: bool, pointer_type_touch: bool, button: i16, scrollbar: bool },
    PointerUp,
    PointerCancel,
    TouchStart,
    TouchMove,
    TouchEnd,
    TouchCancel,
    ScrollEnd,
    Other,
}

pub fn read_scroll_intent(event: ScrollEventLike, nested_scroller_takes_upward: bool) -> Option<ScrollIntent> {
    match event {
        ScrollEventLike::Wheel { default_prevented, ctrl_key, shift_key, delta_y } => {
            if default_prevented || ctrl_key || shift_key || delta_y == 0.0 {
                return None;
            }
            let direction = if delta_y < 0.0 { -1 } else { 1 };
            if direction < 0 && nested_scroller_takes_upward {
                return None;
            }
            Some(ScrollIntent::Scroll { source: ScrollInputSource::Wheel, direction })
        }
        ScrollEventLike::KeyDown { key, shift_key, default_prevented, is_composing, editable_target } => {
            if default_prevented || is_composing || editable_target {
                return None;
            }
            let direction = scroll_key_direction(key, shift_key);
            if direction == 0 {
                None
            } else {
                Some(ScrollIntent::Scroll { source: ScrollInputSource::Key, direction })
            }
        }
        ScrollEventLike::PointerDown { default_prevented, pointer_type_touch, button, scrollbar } => {
            if default_prevented || pointer_type_touch {
                return None;
            }
            if button == 0 && scrollbar {
                return Some(ScrollIntent::DragStart);
            }
            if button == 0 {
                return Some(ScrollIntent::Press { sticky: false });
            }
            if button == 1 {
                return Some(ScrollIntent::Press { sticky: true });
            }
            None
        }
        ScrollEventLike::PointerUp | ScrollEventLike::PointerCancel => Some(ScrollIntent::DragEnd),
        ScrollEventLike::TouchStart => Some(ScrollIntent::TouchStart),
        ScrollEventLike::TouchMove => Some(ScrollIntent::Scroll { source: ScrollInputSource::Touch, direction: 0 }),
        ScrollEventLike::TouchEnd | ScrollEventLike::TouchCancel => Some(ScrollIntent::TouchEnd),
        ScrollEventLike::ScrollEnd => Some(ScrollIntent::ScrollEnd),
        ScrollEventLike::Other => None,
    }
}

fn is_editable_target(is_content_editable: bool, tag_name: &str) -> bool {
    if is_content_editable {
        return true;
    }
    matches!(tag_name.to_ascii_lowercase().as_str(), "input" | "textarea" | "select")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn detects_unexpected_scroll_beyond_tolerance() {
        assert!(!is_unexpected_scroll(100.0, 101.0));
        assert!(is_unexpected_scroll(100.0, 102.0));
    }

    #[core::prelude::v1::test]
    fn detects_scrollbar_hits_with_gutter_or_fallback_width() {
        let base = ScrollbarPointerLike {
            target_is_scroller: true,
            client_x: 95.0,
            rect_right: 100.0,
            offset_width: 100.0,
            client_width: 92.0,
        };
        assert!(is_scrollbar_pointer(base));
        assert!(!is_scrollbar_pointer(ScrollbarPointerLike { target_is_scroller: false, ..base }));
        assert!(is_scrollbar_pointer(ScrollbarPointerLike { client_x: 88.0, offset_width: 100.0, client_width: 100.0, ..base }));
        assert!(!is_scrollbar_pointer(ScrollbarPointerLike { client_x: 87.0, offset_width: 100.0, client_width: 100.0, ..base }));
    }

    #[core::prelude::v1::test]
    fn interprets_wheel_key_and_pointer_intents() {
        let wheel = ScrollEventLike::Wheel { default_prevented: false, ctrl_key: false, shift_key: false, delta_y: -5.0 };
        assert_eq!(read_scroll_intent(wheel, false), Some(ScrollIntent::Scroll { source: ScrollInputSource::Wheel, direction: -1 }));
        assert_eq!(read_scroll_intent(wheel, true), None);
        let key = ScrollEventLike::KeyDown { key: "PageDown", shift_key: false, default_prevented: false, is_composing: false, editable_target: false };
        assert_eq!(read_scroll_intent(key, false), Some(ScrollIntent::Scroll { source: ScrollInputSource::Key, direction: 1 }));
        let editable = ScrollEventLike::KeyDown { key: "PageDown", shift_key: false, default_prevented: false, is_composing: false, editable_target: true };
        assert_eq!(read_scroll_intent(editable, false), None);
        let press = ScrollEventLike::PointerDown { default_prevented: false, pointer_type_touch: false, button: 1, scrollbar: false };
        assert_eq!(read_scroll_intent(press, false), Some(ScrollIntent::Press { sticky: true }));
        assert_eq!(read_scroll_intent(ScrollEventLike::ScrollEnd, false), Some(ScrollIntent::ScrollEnd));
        assert_eq!(read_scroll_intent(ScrollEventLike::Other, false), None);
    }
}