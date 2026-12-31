//! Port of `packages/app-components/src/composer/ComposerMediaRail.vue` (396 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::features::attachment::entry::{
    attachment_reference_name, AttachmentEntry, AttachmentReferenceLabels,
};
use crate::packages::app_components::src::composer::mediaRailDrag::{
    clamp_media_drag_translate, media_drop_indicator_center, media_keyboard_reorder_target,
    media_pointer_intent, MediaSlot,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ComposerMediaRail.vue";
pub const TS_LINES: usize = 396;

pub const TS_FUNCTIONS: &[&str] = &[
    "mediaElements",
    "stopAutoScroll",
    "updateDragTranslate",
    "updateDropPosition",
    "runAutoScroll",
    "updateAutoScroll",
    "activatePendingDrag",
    "clearPendingDrag",
    "suppressNextClick",
    "finishDrag",
    "onWindowPointerMove",
    "onWindowPointerUp",
    "onWindowPointerCancel",
    "onWindowKeydown",
    "onThumbPointerDown",
    "onThumbClickCapture",
    "onThumbKeydown",
    "thumbTransform",
    "referenceName",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const AUTO_SCROLL_EDGE_PX: f64 = 32.0;
pub const AUTO_SCROLL_STEP_PX: f64 = 8.0;
pub const TOUCH_LONG_PRESS_MS: f64 = 300.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub entries: Vec<AttachmentEntry>,
}

pub fn auto_scroll_direction(client_x: f64, rail_left: f64, rail_right: f64) -> i8 {
    if client_x < rail_left + AUTO_SCROLL_EDGE_PX {
        -1
    } else if client_x > rail_right - AUTO_SCROLL_EDGE_PX {
        1
    } else {
        0
    }
}

pub fn composer_media_rail_el(entries: &[AttachmentEntry], th: Theme) -> Div {
    let mut rail = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .py(px(4.));
    for entry in entries {
        rail = rail.child(
            div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.line)
                .bg(th.sunken)
                .px(px(8.))
                .py(px(6.))
                .text_size(px(11.))
                .text_color(th.text)
                .child(entry.name.clone()),
        );
    }
    rail
}

pub fn drag_translate(
    client_x: f64,
    start_x: f64,
    scroll_left: f64,
    start_scroll_left: f64,
    dragged_start: f64,
    dragged_size: f64,
    content_start: f64,
    content_end: f64,
) -> f64 {
    clamp_media_drag_translate(
        client_x - start_x + scroll_left - start_scroll_left,
        dragged_start,
        dragged_size,
        content_start,
        content_end,
    )
}

pub fn drop_indicator_left(
    target_index: usize,
    content_start: f64,
    slots: &[MediaSlot],
) -> Option<f64> {
    media_drop_indicator_center(target_index, content_start, slots)
}

pub fn keyboard_reorder_target(key: &str, alt_key: bool, index: usize, count: usize) -> Option<usize> {
    media_keyboard_reorder_target(index as i64, count as i64, alt_key, key, || {})
        .map(|target| target as usize)
}

pub fn pointer_intent(pointer_type: &str, delta_x: f64, delta_y: f64) -> &'static str {
    media_pointer_intent(pointer_type, delta_x, delta_y)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RailRect {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaElementBox {
    pub att_id: String,
    pub offset_left: f64,
    pub offset_width: f64,
}

pub trait ComposerMediaRailHost {
    fn media_elements(&self) -> Vec<MediaElementBox>;
    fn rail_scroll_left(&self) -> f64;
    fn set_rail_scroll_left(&mut self, value: f64);
    fn rail_scroll_width(&self) -> f64;
    fn rail_rect(&self) -> RailRect;
    fn rail_padding_left_and_gap(&self) -> (f64, f64);
    fn blur_thumb_button(&mut self, att_id: &str);
    fn set_pointer_capture(&mut self, att_id: &str, pointer_id: i64);
    fn request_animation_frame(&mut self) -> u64;
    fn cancel_animation_frame(&mut self, id: u64);
    fn now_ms(&self) -> f64;
}

#[derive(Default)]
pub struct DesktopComposerMediaRailHost {
    pub scroll_left: f64,
    pub next_raf: u64,
}

impl ComposerMediaRailHost for DesktopComposerMediaRailHost {
    fn media_elements(&self) -> Vec<MediaElementBox> { Vec::new() }
    fn rail_scroll_left(&self) -> f64 { self.scroll_left }
    fn set_rail_scroll_left(&mut self, value: f64) { self.scroll_left = value; }
    fn rail_scroll_width(&self) -> f64 { 0.0 }
    fn rail_rect(&self) -> RailRect { RailRect::default() }
    fn rail_padding_left_and_gap(&self) -> (f64, f64) { (0.0, 0.0) }
    fn blur_thumb_button(&mut self, _att_id: &str) {}
    fn set_pointer_capture(&mut self, _att_id: &str, _pointer_id: i64) {}
    fn request_animation_frame(&mut self) -> u64 { self.next_raf += 1; self.next_raf }
    fn cancel_animation_frame(&mut self, _id: u64) {}
    fn now_ms(&self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingDrag {
    pub att_id: String,
    pub pointer_id: i64,
    pub pointer_type: String,
    pub start_x: f64,
    pub start_y: f64,
    pub start_scroll_left: f64,
    pub long_press_deadline: Option<f64>,
    pub touch_scrolling: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ComposerMediaRailEvent {
    Activate { att_id: String, has_img: bool },
    Mention(AttachmentEntry),
    Remove(String),
    Reorder { att_id: String, to: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComposerMediaRailState {
    pub entries: Vec<AttachmentEntry>,
    pub locale: Locale,
    pub dragging_id: Option<String>,
    pub drop_index: Option<usize>,
    pub indicator_left: Option<f64>,
    pub drag_translate_x: f64,
    pub pending_drag: Option<PendingDrag>,
    pub suppress_click_att_id: Option<String>,
    pub suppress_click_deadline: Option<f64>,
    pub auto_scroll_direction: i8,
    pub auto_scroll_frame: Option<u64>,
    pub last_pointer_x: f64,
    pub listeners_attached: bool,
    pub events: Vec<ComposerMediaRailEvent>,
}

impl Default for ComposerMediaRailState {
    fn default() -> Self {
        Self::new()
    }
}

impl ComposerMediaRailState {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            locale: Locale::En,
            dragging_id: None,
            drop_index: None,
            indicator_left: None,
            drag_translate_x: 0.0,
            pending_drag: None,
            suppress_click_att_id: None,
            suppress_click_deadline: None,
            auto_scroll_direction: 0,
            auto_scroll_frame: None,
            last_pointer_x: 0.0,
            listeners_attached: false,
            events: Vec::new(),
        }
    }

    pub fn new_with(entries: Vec<AttachmentEntry>, locale: Locale) -> Self {
        let mut state = Self::new();
        state.entries = entries;
        state.locale = locale;
        state
    }

    pub fn sync_entries(&mut self, host: &mut dyn ComposerMediaRailHost, entries: Vec<AttachmentEntry>) {
        let previous = self.entries.len();
        let length = entries.len();
        self.entries = entries;
        if length > previous {
            let width = host.rail_scroll_width();
            host.set_rail_scroll_left(width);
        }
    }

    pub fn set_locale(&mut self, locale: Locale) {
        self.locale = locale;
    }

    pub fn media_elements(&self, host: &dyn ComposerMediaRailHost) -> Vec<MediaElementBox> {
        host.media_elements()
    }

    pub fn stop_auto_scroll(&mut self, host: &mut dyn ComposerMediaRailHost) {
        self.auto_scroll_direction = 0;
        if let Some(frame) = self.auto_scroll_frame.take() {
            host.cancel_animation_frame(frame);
        }
        self.auto_scroll_frame = None;
    }

    pub fn update_drag_translate(&mut self, host: &dyn ComposerMediaRailHost, client_x: f64) {
        let Some(pending) = self.pending_drag.as_ref() else {
            return;
        };
        let elements = host.media_elements();
        let Some(first) = elements.first() else {
            return;
        };
        let Some(last) = elements.last() else {
            return;
        };
        let Some(dragged) = elements.iter().find(|item| item.att_id == pending.att_id) else {
            return;
        };
        self.drag_translate_x = clamp_media_drag_translate(
            client_x - pending.start_x + host.rail_scroll_left() - pending.start_scroll_left,
            dragged.offset_left,
            dragged.offset_width,
            first.offset_left,
            last.offset_left + last.offset_width,
        );
    }

    pub fn update_drop_position(&mut self, host: &mut dyn ComposerMediaRailHost, client_x: f64) {
        let Some(att_id) = self.dragging_id.clone() else {
            return;
        };
        let elements = host.media_elements();
        let candidates: Vec<&MediaElementBox> = elements
            .iter()
            .filter(|item| item.att_id != att_id)
            .collect();
        let rect = host.rail_rect();
        let content_x = client_x - rect.left + host.rail_scroll_left();
        let to = candidates
            .iter()
            .position(|item| content_x < item.offset_left + item.offset_width / 2.0);
        let index = to.unwrap_or(candidates.len());
        self.drop_index = Some(index);
        let (padding_start, _gap) = host.rail_padding_left_and_gap();
        let slots: Vec<MediaSlot> = candidates
            .iter()
            .map(|item| MediaSlot {
                start: item.offset_left,
                size: item.offset_width,
            })
            .collect();
        self.indicator_left = media_drop_indicator_center(index, padding_start, &slots);
    }

    pub fn run_auto_scroll(&mut self, host: &mut dyn ComposerMediaRailHost) {
        self.auto_scroll_frame = None;
        if self.dragging_id.is_none() || self.auto_scroll_direction == 0 {
            return;
        }
        host.set_rail_scroll_left(
            host.rail_scroll_left()
                + self.auto_scroll_direction as f64 * AUTO_SCROLL_STEP_PX,
        );
        self.update_drag_translate(host, self.last_pointer_x);
        self.update_drop_position(host, self.last_pointer_x);
        self.auto_scroll_frame = Some(host.request_animation_frame());
    }

    pub fn on_animation_frame(
        &mut self,
        host: &mut dyn ComposerMediaRailHost,
        frame: u64,
    ) -> bool {
        if self.auto_scroll_frame != Some(frame) {
            return false;
        }
        self.run_auto_scroll(host);
        true
    }

    pub fn update_auto_scroll(
        &mut self,
        host: &mut dyn ComposerMediaRailHost,
        client_x: f64,
    ) {
        let rect = host.rail_rect();
        let direction = auto_scroll_direction(client_x, rect.left, rect.right);
        if direction == self.auto_scroll_direction {
            return;
        }
        self.stop_auto_scroll(host);
        self.auto_scroll_direction = direction;
        if direction != 0 {
            self.auto_scroll_frame = Some(host.request_animation_frame());
        }
    }

    pub fn activate_pending_drag(&mut self, host: &mut dyn ComposerMediaRailHost) {
        let Some(pending) = self.pending_drag.as_mut() else {
            return;
        };
        pending.long_press_deadline = None;
        let att_id = pending.att_id.clone();
        let pointer_id = pending.pointer_id;
        let start_x = pending.start_x;
        self.dragging_id = Some(att_id.clone());
        self.drop_index = self
            .entries
            .iter()
            .position(|entry| entry.att_id == att_id);
        self.last_pointer_x = start_x;
        host.blur_thumb_button(&att_id);
        host.set_pointer_capture(&att_id, pointer_id);
        self.update_drop_position(host, start_x);
    }

    pub fn clear_pending_drag(&mut self) {
        self.pending_drag = None;
        self.listeners_attached = false;
    }

    pub fn suppress_next_click(&mut self, host: &dyn ComposerMediaRailHost, att_id: &str) {
        self.suppress_click_att_id = Some(att_id.to_string());
        self.suppress_click_deadline = Some(host.now_ms());
    }

    pub fn finish_drag(&mut self, host: &mut dyn ComposerMediaRailHost, commit: bool) {
        let att_id = self.dragging_id.clone();
        let to = self.drop_index;
        if let (Some(att_id), Some(to)) = (att_id.as_ref(), to) {
            if commit {
                self.events.push(ComposerMediaRailEvent::Reorder {
                    att_id: att_id.clone(),
                    to,
                });
            }
        }
        if let Some(att_id) = att_id.as_deref() {
            self.suppress_next_click(host, att_id);
        }
        self.dragging_id = None;
        self.drop_index = None;
        self.indicator_left = None;
        self.drag_translate_x = 0.0;
        self.stop_auto_scroll(host);
        self.clear_pending_drag();
    }

    pub fn on_window_pointer_move(
        &mut self,
        host: &mut dyn ComposerMediaRailHost,
        pointer_id: i64,
        client_x: f64,
        client_y: f64,
    ) -> bool {
        let Some(pending) = self.pending_drag.as_ref() else {
            return false;
        };
        if pointer_id != pending.pointer_id {
            return false;
        }
        let pointer_type = pending.pointer_type.clone();
        let start_x = pending.start_x;
        let start_y = pending.start_y;
        let start_scroll = pending.start_scroll_left;
        let att_id = pending.att_id.clone();
        if self.dragging_id.is_none() {
            let delta_x = client_x - start_x;
            let delta_y = client_y - start_y;
            let intent = media_pointer_intent(&pointer_type, delta_x, delta_y);
            if pointer_type == "touch" {
                let scrolling = self
                    .pending_drag
                    .as_ref()
                    .map(|pending| pending.touch_scrolling)
                    .unwrap_or(false);
                if scrolling || intent == "scroll" {
                    if let Some(pending) = self.pending_drag.as_mut() {
                        pending.long_press_deadline = None;
                        pending.touch_scrolling = true;
                    }
                    host.set_rail_scroll_left(start_scroll - delta_x);
                    return true;
                }
                if intent == "cancel" {
                    self.clear_pending_drag();
                }
                return false;
            }
            if intent != "drag" {
                return false;
            }
            self.activate_pending_drag(host);
        }
        if self.dragging_id.is_none() {
            return false;
        }
        self.last_pointer_x = client_x;
        self.update_drag_translate(host, client_x);
        self.update_drop_position(host, client_x);
        self.update_auto_scroll(host, client_x);
        let _ = att_id;
        true
    }

    pub fn on_window_pointer_up(
        &mut self,
        host: &mut dyn ComposerMediaRailHost,
        pointer_id: i64,
        client_x: f64,
        client_y: f64,
    ) {
        let Some(pending) = self.pending_drag.as_ref() else {
            return;
        };
        if pointer_id != pending.pointer_id {
            return;
        }
        if pending.touch_scrolling {
            let att_id = pending.att_id.clone();
            self.suppress_next_click(host, &att_id);
            self.clear_pending_drag();
            return;
        }
        let rect = host.rail_rect();
        let valid_drop = client_x >= rect.left
            && client_x <= rect.right
            && client_y >= rect.top
            && client_y <= rect.bottom;
        let commit = self.dragging_id.is_some() && valid_drop;
        self.finish_drag(host, commit);
    }

    pub fn on_window_pointer_cancel(&mut self, host: &mut dyn ComposerMediaRailHost, pointer_id: i64) {
        if self
            .pending_drag
            .as_ref()
            .is_some_and(|pending| pending.pointer_id == pointer_id)
        {
            self.finish_drag(host, false);
        }
    }

    pub fn on_window_keydown(
        &mut self,
        host: &mut dyn ComposerMediaRailHost,
        key: &str,
    ) -> bool {
        if key != "Escape" || self.pending_drag.is_none() {
            return false;
        }
        self.finish_drag(host, false);
        true
    }

    pub fn on_thumb_pointer_down(
        &mut self,
        host: &mut dyn ComposerMediaRailHost,
        entry: &AttachmentEntry,
        is_primary: bool,
        button: i32,
        pointer_type: &str,
        pointer_id: i64,
        client_x: f64,
        client_y: f64,
        target_in_tool: bool,
        target_in_thumb_btn: bool,
    ) -> bool {
        if !is_primary || button != 0 || target_in_tool || !target_in_thumb_btn {
            return false;
        }
        self.clear_pending_drag();
        let start_scroll_left = host.rail_scroll_left();
        let long_press_deadline = if pointer_type == "touch" {
            Some(host.now_ms() + TOUCH_LONG_PRESS_MS)
        } else {
            None
        };
        self.pending_drag = Some(PendingDrag {
            att_id: entry.att_id.clone(),
            pointer_id,
            pointer_type: pointer_type.to_string(),
            start_x: client_x,
            start_y: client_y,
            start_scroll_left,
            long_press_deadline,
            touch_scrolling: false,
        });
        self.listeners_attached = true;
        true
    }

    pub fn tick(&mut self, host: &mut dyn ComposerMediaRailHost, now_ms: f64) -> bool {
        let mut changed = false;
        if self
            .pending_drag
            .as_ref()
            .and_then(|pending| pending.long_press_deadline)
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.activate_pending_drag(host);
            changed = true;
        }
        if self
            .suppress_click_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.suppress_click_deadline = None;
            self.suppress_click_att_id = None;
            changed = true;
        }
        changed
    }

    pub fn on_thumb_click_capture(&self, entry: &AttachmentEntry) -> bool {
        self.suppress_click_att_id.as_deref() == Some(entry.att_id.as_str())
    }

    pub fn on_thumb_keydown(
        &mut self,
        entry: &AttachmentEntry,
        index: usize,
        key: &str,
        alt_key: bool,
        target_in_thumb_btn: bool,
    ) -> bool {
        if !target_in_thumb_btn {
            return false;
        }
        let alt_arrow = alt_key && (key == "ArrowLeft" || key == "ArrowRight");
        let to = media_keyboard_reorder_target(
            index as i64,
            self.entries.len() as i64,
            alt_key,
            key,
            || {},
        );
        if let Some(to) = to {
            self.events.push(ComposerMediaRailEvent::Reorder {
                att_id: entry.att_id.clone(),
                to: to as usize,
            });
        }
        alt_arrow
    }

    pub fn thumb_transform(&self, entry: &AttachmentEntry, index: usize) -> Option<String> {
        let att_id = self.dragging_id.as_ref()?;
        let to = self.drop_index?;
        let from = self
            .entries
            .iter()
            .position(|candidate| candle_id_matches(candidate, att_id))?;
        if entry.att_id == *att_id {
            return Some(format!("translateX({}px)", self.drag_translate_x));
        }
        if from < to && index > from && index <= to {
            return Some(
                "translateX(calc((var(--p-composer-media-thumb) + var(--space-2)) * -1))".to_string(),
            );
        }
        if from > to && index >= to && index < from {
            return Some(
                "translateX(calc(var(--p-composer-media-thumb) + var(--space-2)))".to_string(),
            );
        }
        None
    }

    pub fn reference_name(&self, entry: &AttachmentEntry, locale: Locale) -> String {
        attachment_reference_name(
            entry,
            &AttachmentReferenceLabels {
                image: t(locale, "composer.attachmentImage").to_string(),
                video: t(locale, "composer.attachmentVideo").to_string(),
            },
        )
    }

    pub fn emit_activate(&mut self, entry: &AttachmentEntry, has_img: bool) {
        self.events.push(ComposerMediaRailEvent::Activate {
            att_id: entry.att_id.clone(),
            has_img,
        });
    }

    pub fn emit_mention(&mut self, entry: &AttachmentEntry) {
        self.events.push(ComposerMediaRailEvent::Mention(entry.clone()));
    }

    pub fn emit_remove(&mut self, att_id: &str) {
        self.events.push(ComposerMediaRailEvent::Remove(att_id.to_string()));
    }

    pub fn on_unmounted(&mut self, host: &mut dyn ComposerMediaRailHost) {
        self.finish_drag(host, false);
    }
}

fn candle_id_matches(candidate: &AttachmentEntry, att_id: &str) -> bool {
    candidate.att_id == att_id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_composer::src::features::attachment::entry::{
        AttachmentEntry, AttachmentKind,
    };

    struct Host {
        elements: Vec<MediaElementBox>,
        scroll_left: f64,
        scroll_width: f64,
        rect: RailRect,
        padding_gap: (f64, f64),
        blurs: Vec<String>,
        captures: Vec<(String, i64)>,
        frames: Vec<u64>,
        cancelled: Vec<u64>,
        now: f64,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                elements: Vec::new(),
                scroll_left: 0.0,
                scroll_width: 300.0,
                rect: RailRect { left: 0.0, right: 300.0, top: 0.0, bottom: 80.0 },
                padding_gap: (0.0, 8.0),
                blurs: Vec::new(),
                captures: Vec::new(),
                frames: Vec::new(),
                cancelled: Vec::new(),
                now: 1000.0,
            }
        }
    }

    impl ComposerMediaRailHost for Host {
        fn media_elements(&self) -> Vec<MediaElementBox> {
            self.elements.clone()
        }
        fn rail_scroll_left(&self) -> f64 {
            self.scroll_left
        }
        fn set_rail_scroll_left(&mut self, value: f64) {
            self.scroll_left = value;
        }
        fn rail_scroll_width(&self) -> f64 {
            self.scroll_width
        }
        fn rail_rect(&self) -> RailRect {
            self.rect
        }
        fn rail_padding_left_and_gap(&self) -> (f64, f64) {
            self.padding_gap
        }
        fn blur_thumb_button(&mut self, att_id: &str) {
            self.blurs.push(att_id.to_string());
        }
        fn set_pointer_capture(&mut self, att_id: &str, pointer_id: i64) {
            self.captures.push((att_id.to_string(), pointer_id));
        }
        fn request_animation_frame(&mut self) -> u64 {
            self.frames.push(self.frames.len() as u64 + 1);
            self.frames.len() as u64
        }
        fn cancel_animation_frame(&mut self, id: u64) {
            self.cancelled.push(id);
        }
        fn now_ms(&self) -> f64 {
            self.now
        }
    }

    fn entry(id: &str) -> AttachmentEntry {
        let mut e = AttachmentEntry::new(id, id, AttachmentKind::Image, id);
        e.media_ordinal = Some(1);
        e
    }

    fn state() -> ComposerMediaRailState {
        ComposerMediaRailState::new_with(vec![entry("a"), entry("b"), entry("c")], Locale::En)
    }

    fn elements() -> Vec<MediaElementBox> {
        vec![
            MediaElementBox { att_id: "a".into(), offset_left: 0.0, offset_width: 40.0 },
            MediaElementBox { att_id: "b".into(), offset_left: 48.0, offset_width: 40.0 },
            MediaElementBox { att_id: "c".into(), offset_left: 96.0, offset_width: 40.0 },
        ]
    }

    #[core::prelude::v1::test]
    fn computes_auto_scroll_direction_and_clamped_drag_translate() {
        assert_eq!(auto_scroll_direction(10.0, 0.0, 300.0), -1);
        assert_eq!(auto_scroll_direction(290.0, 0.0, 300.0), 1);
        assert_eq!(auto_scroll_direction(150.0, 0.0, 300.0), 0);
        let t = drag_translate(500.0, 0.0, 0.0, 0.0, 100.0, 50.0, 0.0, 200.0);
        assert_eq!(t, 50.0);
    }

    #[core::prelude::v1::test]
    fn drags_reorders_indicator_and_autoscrolls() {
        let mut host = Host { elements: elements(), ..Host::default() };
        let mut state = state();
        let first = state.entries[0].clone();
        assert!(state.on_thumb_pointer_down(
            &mut host, &first, true, 0, "mouse", 7, 10.0, 10.0, false, true
        ));
        assert!(state.listeners_attached);
        assert!(!state.on_window_pointer_move(&mut host, 8, 20.0, 10.0));
        assert!(state.on_window_pointer_move(&mut host, 7, 80.0, 10.0));
        assert_eq!(state.dragging_id.as_deref(), Some("a"));
        assert_eq!(state.drop_index, Some(1));
        assert!(state.indicator_left.is_some());
        assert_eq!(host.captures, vec![("a".to_string(), 7)]);
        assert_eq!(state.thumb_transform(&state.entries[0], 0).as_deref(), Some("translateX(70px)"));
        assert!(state.thumb_transform(&state.entries[1], 1).is_some());
        assert_eq!(state.thumb_transform(&state.entries[2], 2), None);

        assert!(state.on_window_pointer_move(&mut host, 7, 295.0, 10.0));
        assert_eq!(state.auto_scroll_frame, Some(1));
        assert!(state.on_animation_frame(&mut host, 1));
        assert_eq!(host.scroll_left, 8.0);
        state.on_window_pointer_up(&mut host, 7, 295.0, 40.0);
        assert!(matches!(
            state.events.last(),
            Some(ComposerMediaRailEvent::Reorder { att_id, to }) if att_id == "a" && *to == 2
        ));
        assert!(state.dragging_id.is_none());
        assert!(state.suppress_click_att_id.is_some());
        assert!(state.on_thumb_click_capture(&state.entries[0]));
        state.tick(&mut host, 1000.0);
        assert!(!state.on_thumb_click_capture(&state.entries[0]));

        state.on_window_keydown(&mut host, "Escape");
        assert!(!state.on_window_keydown(&mut host, "Enter"));
    }

    #[core::prelude::v1::test]
    fn handles_touch_long_press_scroll_cancel_and_keyboard_reorder() {
        let mut host = Host { elements: elements(), ..Host::default() };
        let mut state = state();
        let first = state.entries[0].clone();
        assert!(state.on_thumb_pointer_down(
            &mut host, &first, true, 0, "touch", 3, 100.0, 10.0, false, true
        ));
        assert_eq!(state.pending_drag.as_ref().unwrap().long_press_deadline, Some(1300.0));
        assert!(!state.tick(&mut host, 1200.0));
        assert!(state.tick(&mut host, 1300.0));
        assert_eq!(state.dragging_id.as_deref(), Some("a"));
        state.on_window_pointer_cancel(&mut host, 3);
        assert!(state.dragging_id.is_none());

        let first = state.entries[0].clone();
        assert!(state.on_thumb_pointer_down(
            &mut host, &first, true, 0, "touch", 4, 100.0, 10.0, false, true
        ));
        assert!(state.on_window_pointer_move(&mut host, 4, 80.0, 12.0));
        assert_eq!(host.scroll_left, 20.0);
        let id = state.pending_drag.as_ref().unwrap().att_id.clone();
        state.on_window_pointer_up(&mut host, 4, 80.0, 12.0);
        assert!(state.suppress_click_att_id.as_deref() == Some(id.as_str()));

        let b = state.entries[1].clone();
        assert!(state.on_thumb_keydown(&b, 1, "ArrowRight", true, true));
        assert!(matches!(
            state.events.last(),
            Some(ComposerMediaRailEvent::Reorder { att_id, to }) if att_id == "b" && *to == 2
        ));
        assert!(state.on_thumb_keydown(&b, 2, "ArrowRight", true, true));
        let events_before = state.events.len();
        assert!(!state.on_thumb_keydown(&b, 1, "ArrowRight", false, true));

        state.sync_entries(&mut host, vec![entry("a"), entry("b"), entry("c"), entry("d")]);
        assert_eq!(host.scroll_left, 300.0);
        let first_entry = state.entries[0].clone();
        assert!(state.reference_name(&first_entry, Locale::En).contains('1'));
        state.emit_activate(&first_entry, true);
        state.emit_mention(&first_entry);
        state.emit_remove("a");
        assert!(matches!(state.events.last(), Some(ComposerMediaRailEvent::Remove(id)) if id == "a"));
        state.on_unmounted(&mut host);
        assert!(state.pending_drag.is_none());
        assert!(!state.listeners_attached);
    }
}
