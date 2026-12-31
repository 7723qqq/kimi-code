//! Port of `packages/app-core/src/lib/transcriptScroll/scrollController.ts` (814 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::prelude::*;

use crate::packages::app_core::src::lib::transcriptScroll::anchor::{
    self, AnchorCandidate, AnchorPath, DomAnchorsHost, PickOptions,
};
use crate::packages::app_core::src::lib::transcriptScroll::intent::{
    is_unexpected_scroll, read_scroll_intent, ScrollEventLike, ScrollInputSource, ScrollIntent,
    USER_SCROLL_TOLERANCE,
};
use crate::packages::app_core::src::lib::transcriptScroll::layout_model::{
    LayoutModel, PartialLayoutEnvironment,
};

pub const TS_SOURCE: &str = "packages/app-core/src/lib/transcriptScroll/scrollController.ts";
pub const TS_LINES: usize = 814;

pub const TS_FUNCTIONS: &[&str] = &["createDomScrollAdapter", "createScrollController"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("NavigateOptions", "interface"),
    ("RestoreOptions", "interface"),
    ("TranscriptLayout", "interface"),
    ("ScrollAdapter", "interface"),
    ("ScrollState", "interface"),
    ("ResizeBoxSize", "interface"),
    ("ResizeEntryLike", "interface"),
    ("ResizeObserverLike", "interface"),
    ("MutationObserverLike", "interface"),
    ("ScrollOptions", "interface"),
    ("ScrollController", "interface"),
    ("DomScrollAdapterOptions", "interface"),
    ("ScrollAlign", "type"),
    ("ScrollMode", "type"),
    ("AuxKind", "type"),
    ("ScrollSnapshot", "type"),
    ("ScrollWriteReason", "type"),
    ("Target", "type"),
    ("Animation", "type"),
    ("FOLLOW_THRESHOLD", "const"),
    ("SCROLL_ANIMATION_MS", "const"),
    ("HOLD_MS", "const"),
    ("createDomScrollAdapter", "function"),
    ("createScrollController", "function"),
];

pub type ElementId = anchor::ElementId;

pub type ScrollAlign = scroll_controller_logic::ScrollAlign;
pub const SCROLL_ALIGN_VALUES: &[&str] = &["start", "center"];
pub type ScrollMode = scroll_controller_logic::ScrollMode;
pub type AuxKind = String;
pub const AUX_KIND_VALUES: &[&str] = &["tail", "dock", "content"];
pub type ScrollSnapshot = scroll_controller_logic::ScrollSnapshot;
pub type ScrollWriteReason = scroll_controller_logic::ScrollWriteReason;

#[derive(Clone, Debug, PartialEq)]
pub struct NavigateOptions {
    pub align: Option<ScrollAlign>,
    pub smooth: bool,
    pub shift: Option<f64>,
}

impl Default for NavigateOptions {
    fn default() -> Self {
        Self {
            align: None,
            smooth: false,
            shift: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestoreOptions {
    pub defer: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptLayout {
    pub dockHeight: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollState {
    pub mode: ScrollMode,
    pub following: bool,
    pub showJump: bool,
    pub activeRowKey: Option<String>,
}

pub trait ScrollAdapter {
    fn scroller(&self) -> ElementId;
    fn model(&self) -> &LayoutModel;
    fn model_mut(&mut self) -> &mut LayoutModel;
    fn resolve_anchor(&self, path: &AnchorPath) -> Option<ElementId>;
    fn pick_anchor(&self, view_top: f64, options: PickOptions) -> Option<AnchorCandidate>;
    fn path_of(&self, el: ElementId) -> Option<AnchorPath>;
    fn row_top(&self, key: &str) -> Option<f64>;
    fn apply_layout(&mut self, layout: TranscriptLayout);
    fn scroll_top(&self) -> f64;
    fn set_scroll_top(&mut self, top: f64);
    fn scroll_height(&self) -> f64;
    fn client_height(&self) -> f64;
    fn view_top(&self) -> f64;
    fn element_top(&self, el: ElementId) -> f64;
    fn element_height(&self, el: ElementId) -> f64;
    fn is_connected(&self, el: ElementId) -> bool;
    fn contains(&self, el: ElementId) -> bool;
    fn closest_row(&self, el: ElementId) -> Option<ElementId>;
    fn resolved_exactly(&self, el: ElementId, path: &AnchorPath) -> bool;
    fn take_mutation_records(&mut self) -> usize {
        0
    }
}

pub trait DomScrollHost: DomAnchorsHost {
    fn scroll_top(&self, scroller: ElementId) -> f64;
    fn set_scroll_top(&mut self, scroller: ElementId, top: f64);
    fn scroll_height(&self, scroller: ElementId) -> f64;
    fn client_height(&self, scroller: ElementId) -> f64;
    fn scroller_view_top(&self, scroller: ElementId) -> f64;
    fn is_connected(&self, el: ElementId) -> bool;
    fn take_mutation_records(&mut self) -> usize {
        0
    }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopDomScrollHost {
    pub scroll_top_val: f64,
    pub scroll_height_val: f64,
    pub client_height_val: f64,
}

impl DomAnchorsHost for DesktopDomScrollHost {
    fn rows(&self) -> Vec<ElementId> { Vec::new() }
    fn row_key(&self, _el: ElementId) -> Option<String> { None }
    fn block_key(&self, _el: ElementId) -> Option<String> { None }
    fn rect(&self, _el: ElementId) -> super::anchor::AnchorRect { super::anchor::AnchorRect { top: 0.0, height: 0.0 } }
    fn is_html_element(&self, _el: ElementId) -> bool { false }
    fn contains(&self, _root: ElementId, _el: ElementId) -> bool { false }
    fn closest_row(&self, _el: ElementId) -> Option<ElementId> { None }
    fn closest_block(&self, _el: ElementId) -> Option<ElementId> { None }
    fn row_blocks(&self, _row: ElementId) -> Vec<ElementId> { Vec::new() }
    fn owned_children(&self, _container: ElementId) -> Vec<ElementId> { Vec::new() }
    fn find_by_attr(&self, _root: ElementId, _kind: super::anchor::AttrKind, _value: &str) -> Option<ElementId> { None }
}

impl DomScrollHost for DesktopDomScrollHost {
    fn scroll_top(&self, _scroller: ElementId) -> f64 { self.scroll_top_val }
    fn set_scroll_top(&mut self, _scroller: ElementId, top: f64) { self.scroll_top_val = top; }
    fn scroll_height(&self, _scroller: ElementId) -> f64 { self.scroll_height_val }
    fn client_height(&self, _scroller: ElementId) -> f64 { self.client_height_val }
    fn scroller_view_top(&self, _scroller: ElementId) -> f64 { 0.0 }
    fn is_connected(&self, _el: ElementId) -> bool { true }
}

pub struct DomScrollAdapter<H: DomAnchorsHost + DomScrollHost> {
    pub host: H,
    pub scroller: ElementId,
    pub model: LayoutModel,
    pub list: Box<dyn Fn() -> Option<ElementId>>,
    pub applyLayout: Box<dyn FnMut(TranscriptLayout)>,
}

pub struct DomScrollAdapterOptions<H: DomAnchorsHost + DomScrollHost> {
    pub host: H,
    pub scroller: ElementId,
    pub model: LayoutModel,
    pub list: Box<dyn Fn() -> Option<ElementId>>,
    pub applyLayout: Box<dyn FnMut(TranscriptLayout)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResizeBoxSize {
    pub blockSize: f64,
    pub inlineSize: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResizeRect {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResizeEntryLike {
    pub target: ElementId,
    pub borderBoxSize: Vec<ResizeBoxSize>,
    pub contentBoxSize: Vec<ResizeBoxSize>,
    pub contentRect: ResizeRect,
}

pub type ResizeObserverLike = Value;
pub type MutationObserverLike = Value;

pub struct ScrollOptions {
    pub followThreshold: f64,
    pub animationMs: f64,
    pub reducedMotion: bool,
    pub fontScale: String,
    pub supportsScrollEnd: bool,
    pub onWrite: Option<Box<dyn FnMut(f64, ScrollWriteReason)>>,
    pub onChange: Option<Box<dyn FnMut(&ScrollState)>>,
}

pub fn default_options() -> ScrollOptions {
    ScrollOptions::default()
}

impl Default for ScrollOptions {
    fn default() -> Self {
        Self {
            followThreshold: FOLLOW_THRESHOLD as f64,
            animationMs: SCROLL_ANIMATION_MS as f64,
            reducedMotion: false,
            fontScale: "medium".to_string(),
            supportsScrollEnd: true,
            onWrite: None,
            onChange: None,
        }
    }
}

impl std::fmt::Debug for ScrollOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollOptions")
            .field("followThreshold", &self.followThreshold)
            .field("animationMs", &self.animationMs)
            .field("reducedMotion", &self.reducedMotion)
            .field("fontScale", &self.fontScale)
            .field("supportsScrollEnd", &self.supportsScrollEnd)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FollowOptions {
    pub smooth: bool,
}
pub type Target = Value;
pub type Animation = Value;
pub const FOLLOW_THRESHOLD: i64 = 24;
pub const SCROLL_ANIMATION_MS: i64 = 240;
pub const HOLD_MS: i64 = 200;
const TAIL_LOOKBACK: usize = 4;
const SLIDE_ARM_MS: f64 = 1500.0;

/// Typed controller decisions (the flat aliases above stay for the mirrored surface).
pub mod scroll_controller_logic {

    use crate::packages::app_core::src::lib::follow_scroll::next_jump_pill_visible;
    use crate::packages::app_core::src::lib::transcriptScroll::anchor::AnchorPath;
    use crate::packages::app_core::src::lib::transcriptScroll::intent::{
        is_unexpected_scroll, ScrollIntent, USER_SCROLL_TOLERANCE,
    };

    /// TS `ScrollAlign`.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum ScrollAlign {
        #[default]
        Start,
        Center,
    }

    impl ScrollAlign {
        pub fn as_str(self) -> &'static str {
            match self {
                Self::Start => "start",
                Self::Center => "center",
            }
        }

        pub fn parse(value: &str) -> Option<Self> {
            match value {
                "start" => Some(Self::Start),
                "center" => Some(Self::Center),
                _ => None,
            }
        }
    }

    /// TS `ScrollMode` with its anchored/navigating payloads.
    #[derive(Clone, Debug, Default, PartialEq)]
    pub enum ScrollMode {
        #[default]
        Follow,
        Anchored {
            anchor: AnchorPath,
            offset: f64,
            row_offset: Option<f64>,
        },
        Navigating {
            target: AnchorPath,
            align: ScrollAlign,
            shift: Option<f64>,
            animation: bool,
        },
    }

    impl ScrollMode {
        pub fn kind(&self) -> &'static str {
            match self {
                Self::Follow => "follow",
                Self::Anchored { .. } => "anchored",
                Self::Navigating { .. } => "navigating",
            }
        }
    }

    /// TS `ScrollSnapshot` (the persisted form).
    #[derive(Clone, Debug, PartialEq)]
    pub enum ScrollSnapshot {
        Follow,
        Anchored { anchor: AnchorPath, offset: f64, row_offset: Option<f64> },
    }

    /// TS `ScrollWriteReason`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ScrollWriteReason {
        Resize,
        Follow,
        Navigate,
        Animate,
        Restore,
        DragEnd,
        TouchEnd,
        ScrollEnd,
        Sync,
    }

    impl ScrollWriteReason {
        pub fn as_str(self) -> &'static str {
            match self {
                Self::Resize => "resize",
                Self::Follow => "follow",
                Self::Navigate => "navigate",
                Self::Animate => "animate",
                Self::Restore => "restore",
                Self::DragEnd => "drag-end",
                Self::TouchEnd => "touch-end",
                Self::ScrollEnd => "scroll-end",
                Self::Sync => "sync",
            }
        }
    }

    /// TS `write`: clamp into the valid range and skip sub-half-pixel writes.
    pub fn clamp_write_top(top: f64, max_top: f64, current_top: f64) -> Option<f64> {
        let next = top.max(0.0).min(max_top);
        if (next - current_top).abs() <= 0.5 {
            return None;
        }
        Some(next)
    }

    /// TS `maxTop`.
    pub fn max_top(scroll_height: f64, client_height: f64) -> f64 {
        (scroll_height - client_height).max(0.0)
    }

    /// TS `alignOffset`: start/centered offset for a target of `height`.
    pub fn align_offset(height: f64, align: ScrollAlign, viewport: f64) -> f64 {
        match align {
            ScrollAlign::Start => 0.0,
            ScrollAlign::Center => {
                if height >= viewport {
                    0.0
                } else {
                    (viewport - height) / 2.0
                }
            }
        }
    }

    /// TS `followClamp`: a layout scroll close to the bottom stays in follow mode.
    pub fn follow_clamp(mode: &ScrollMode, scroll_input: bool, touching: bool, expected_top: f64, top: f64, follow_threshold: f64) -> bool {
        matches!(mode, ScrollMode::Follow) && !scroll_input && !touching && expected_top - top <= follow_threshold
    }

    /// TS `contentClamp` precondition (the mutation-frame half is `mutated_frame != 0`).
    pub fn content_clamp_precondition(mode: &ScrollMode, top: f64, expected_top: f64, scroll_input: bool, touching: bool, dragging: bool, pressing: bool) -> bool {
        matches!(mode, ScrollMode::Follow)
            && top < expected_top
            && !scroll_input
            && !touching
            && !dragging
            && !pressing
    }

    /// TS `contentClamp`: preconditions plus a pending mutation frame.
    pub fn content_clamp(mode: &ScrollMode, top: f64, expected_top: f64, scroll_input: bool, touching: bool, dragging: bool, pressing: bool, mutated_frame: bool) -> bool {
        content_clamp_precondition(mode, top, expected_top, scroll_input, touching, dragging, pressing) && mutated_frame
    }

    /// TS `adoptClamp`: adopt a clamped scroll position unless the user is scrolling.
    pub fn adopt_clamp(restoring: bool, mode: &ScrollMode, animating: bool, scroll_input: bool, dragging: bool, touching: bool) -> bool {
        if (!restoring && !matches!(mode, ScrollMode::Navigating { .. }) && !animating) || scroll_input || dragging || touching {
            return false;
        }
        true
    }

    /// TS `adoptTopClamp` delta adoption for an anchored mode (negative top).
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct TopClampAdjustment {
        pub apply: bool,
        pub offset_delta: f64,
    }

    pub fn adopt_top_clamp(top: f64, scroll_top: f64, held: bool, mode: &ScrollMode) -> TopClampAdjustment {
        let delta = scroll_top - top;
        if top >= 0.0 || delta <= 0.5 || held {
            return TopClampAdjustment { apply: false, offset_delta: 0.0 };
        }
        if !matches!(mode, ScrollMode::Anchored { .. }) {
            return TopClampAdjustment { apply: false, offset_delta: 0.0 };
        }
        TopClampAdjustment { apply: true, offset_delta: -delta }
    }

    /// TS `pendingShift`: how far an anchored target is from the expected top.
    pub fn pending_shift(dragging: bool, touching: bool, mode: &ScrollMode, target: Option<f64>, expected_top: f64) -> f64 {
        if dragging || touching || !matches!(mode, ScrollMode::Anchored { .. }) {
            return 0.0;
        }
        match target {
            None => 0.0,
            Some(target) => target - expected_top,
        }
    }

    /// TS `handleScroll` branch selection once the scroll is unexpected and not a clamp.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum HandleScrollBranch {
        /// `top < expectedTop` and either at the max or a layout follow clamp.
        KeepExpected,
        /// Content shrank under a follow view: write back to the max.
        WriteMax,
        /// User scroll: anchor / re-follow by direction and distance.
        Reanchor,
        Refollow,
        AnchorHere,
    }

    pub fn handle_scroll_branch(
        top: f64,
        expected_top: f64,
        dragging: bool,
        layout: bool,
        follow_clamp_ok: bool,
        content_clamp_ok: bool,
        mode: &ScrollMode,
        max: f64,
        follow_threshold: f64,
    ) -> HandleScrollBranch {
        if top < expected_top && !dragging && (top >= max - 1.0 || (layout && follow_clamp_ok)) {
            return HandleScrollBranch::KeepExpected;
        }
        if content_clamp_ok {
            return HandleScrollBranch::WriteMax;
        }
        let direction = if top > expected_top { 1 } else { -1 };
        let distance = max - top;
        if matches!(mode, ScrollMode::Follow) {
            if direction < 0 || distance > follow_threshold {
                HandleScrollBranch::AnchorHere
            } else {
                HandleScrollBranch::KeepExpected
            }
        } else if direction > 0 && distance <= follow_threshold {
            HandleScrollBranch::Refollow
        } else {
            HandleScrollBranch::AnchorHere
        }
    }

    /// TS `onInput` side effects for the scroll intent kinds.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InputEffects {
        pub scroll_input: bool,
        pub touching: bool,
        pub dragging: bool,
        pub pressing: bool,
        pub sticky_press: bool,
        pub anchor_here: bool,
        pub interrupt: bool,
        pub handle_scroll: bool,
        pub correct_drag_end: bool,
        pub correct_touch_end: bool,
    }

    pub fn input_effects(
        intent: &ScrollIntent,
        unexpected_scroll: bool,
        animating_or_navigating: bool,
        mode: &ScrollMode,
        max_top_value: f64,
        supports_scroll_end: bool,
        touch_scrolled: bool,
        touch_settled: bool,
        touch_active: bool,
    ) -> InputEffects {
        let mut effects = InputEffects::default();
        match intent {
            ScrollIntent::Scroll { direction, .. } => {
                effects.scroll_input = true;
                if unexpected_scroll {
                    effects.handle_scroll = true;
                } else if animating_or_navigating {
                    effects.interrupt = true;
                } else if *direction < 0 && matches!(mode, ScrollMode::Follow) && max_top_value > 1.0 {
                    effects.anchor_here = true;
                }
            }
            ScrollIntent::Press { sticky } => {
                effects.pressing = true;
                effects.sticky_press = *sticky;
            }
            ScrollIntent::DragStart => {
                effects.scroll_input = true;
                effects.dragging = true;
                if animating_or_navigating {
                    effects.interrupt = true;
                } else if matches!(mode, ScrollMode::Follow) {
                    effects.anchor_here = true;
                }
            }
            ScrollIntent::DragEnd => {
                effects.correct_drag_end = true;
            }
            ScrollIntent::TouchStart => {
                effects.scroll_input = true;
                effects.touching = true;
                if animating_or_navigating {
                    effects.interrupt = true;
                }
            }
            ScrollIntent::TouchEnd => {
                if !touch_active {
                    return effects;
                }
                if !touch_scrolled || touch_settled || !supports_scroll_end {
                    effects.correct_touch_end = true;
                }
            }
            ScrollIntent::ScrollEnd => {
                if touch_active {
                    effects.correct_touch_end = false;
                } else if touch_scrolled {
                    effects.correct_touch_end = true;
                }
            }
        }
        effects
    }

    /// TS `animate`: eased position between the live target and the captured offset.
    pub fn eased_position(live: f64, offset: f64, progress: f64) -> f64 {
        if progress >= 1.0 {
            return live;
        }
        live + offset * (1.0 - ease_out_cubic(progress))
    }

    pub fn ease_out_cubic(progress: f64) -> f64 {
        let p = progress.clamp(0.0, 1.0);
        1.0 - (1.0 - p).powi(3)
    }

    /// TS `progressAt`.
    pub fn animation_progress(now: f64, start: f64, animation_ms: f64) -> f64 {
        if animation_ms > 0.0 {
            ((now - start) / animation_ms).min(1.0)
        } else {
            1.0
        }
    }

    /// TS `snapshot` for a navigating mode: the picked candidate or follow.
    pub fn snapshot_of(mode: &ScrollMode, candidate: Option<(AnchorPath, f64, Option<f64>)>) -> ScrollSnapshot {
        match mode {
            ScrollMode::Follow => ScrollSnapshot::Follow,
            ScrollMode::Anchored { anchor, offset, row_offset } => ScrollSnapshot::Anchored {
                anchor: anchor.clone(),
                offset: *offset,
                row_offset: *row_offset,
            },
            ScrollMode::Navigating { .. } => match candidate {
                None => ScrollSnapshot::Follow,
                Some((path, offset, row_offset)) => ScrollSnapshot::Anchored { anchor: path, offset, row_offset },
            },
        }
    }

    /// TS `hold` expiry: `releaseHold` re-follows only when the hold expired, the
    /// mode is anchored, nothing is dragging/touching and the view is near the bottom.
    pub fn hold_released(now: f64, until: f64, mode: &ScrollMode, dragging: bool, touching: bool, max_top_value: f64, scroll_top: f64) -> HoldOutcome {
        if now < until {
            return HoldOutcome::Wait;
        }
        if !matches!(mode, ScrollMode::Anchored { .. }) || dragging || touching || max_top_value - scroll_top > USER_SCROLL_TOLERANCE {
            return HoldOutcome::Release;
        }
        HoldOutcome::Refollow
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum HoldOutcome {
        Wait,
        Release,
        Refollow,
    }

    /// TS `updateIndicators` jump pill: hides within 24px of the bottom, shows past
    /// half a viewport, otherwise keeps the previous flag.
    pub fn jump_pill_visible(visible: bool, max_top_value: f64, scroll_top: f64, client_height: f64) -> bool {
        next_jump_pill_visible(visible, max_top_value - scroll_top, client_height)
    }
}

/// The DOM adapter's pure decisions (`createDomScrollAdapter`): the
/// list-based anchor fallback and row-top math.
pub mod scroll_adapter_logic {
    use crate::packages::app_core::src::lib::transcriptScroll::anchor::{AnchorCandidate, AnchorPath, PickOptions};

    /// Minimum layout-model surface the adapter reads.
    pub trait LayoutModelLike {
        fn total(&self) -> f64;
        fn index_at(&self, y: f64) -> usize;
        fn key_at(&self, index: usize) -> Option<String>;
        fn top(&self, index: usize) -> f64;
        fn index_of(&self, key: &str) -> Option<usize>;
    }

    /// `pickAnchor`: keep the anchor candidate when it starts at or above the
    /// viewport or the list cannot improve it, otherwise anchor on the list row.
    pub fn pick_anchor(
        candidate: Option<AnchorCandidate>,
        view_top: f64,
        list_top: Option<f64>,
        model: &dyn LayoutModelLike,
        list_el: Option<usize>,
    ) -> Option<AnchorCandidate> {
        if let Some(candidate) = &candidate {
            if candidate.offset <= 0.0 {
                return candidate.clone().into();
            }
        }
        let (Some(list_top), Some(list_el)) = (list_top, list_el) else {
            return candidate;
        };
        let y = view_top - list_top;
        if y < 0.0 || y >= model.total() {
            return candidate;
        }
        let index = model.index_at(y);
        let Some(key) = model.key_at(index) else {
            return candidate;
        };
        if candidate.as_ref().map(|candidate| candidate.path.row == key).unwrap_or(false) {
            return candidate;
        }
        let offset = list_top + model.top(index) - view_top;
        Some(AnchorCandidate { path: AnchorPath { row: key, block: None, child: None }, el: list_el, offset, row_offset: Some(offset) })
    }

    /// `rowTop`: document-space top of a row key, or None when unknown.
    pub fn row_top(
        key: &str,
        model: &dyn LayoutModelLike,
        list_top_document: Option<f64>,
        list_el: Option<usize>,
    ) -> Option<f64> {
        let index = model.index_of(key)?;
        let list_top = list_top_document?;
        list_el?;
        Some(list_top + model.top(index))
    }

    /// `blockSize`: border-box block size, else the content rect height.
    pub fn block_size(border_box_block: Option<f64>, content_rect_height: f64) -> f64 {
        border_box_block.unwrap_or(content_rect_height)
    }

    /// `inlineSize`: content-box inline size, else the content rect width.
    pub fn inline_size(content_box_inline: Option<f64>, content_rect_width: f64) -> f64 {
        content_box_inline.unwrap_or(content_rect_width)
    }

    #[derive(Default)]
    struct Model {
        tops: Vec<f64>,
        keys: Vec<String>,
    }

    impl LayoutModelLike for Model {
        fn total(&self) -> f64 {
            self.tops.iter().copied().sum()
        }
        fn index_at(&self, y: f64) -> usize {
            let mut acc = 0.0;
            for (index, height) in self.tops.iter().enumerate() {
                if y < acc + height {
                    return index;
                }
                acc += height;
            }
            self.tops.len().saturating_sub(1)
        }
        fn key_at(&self, index: usize) -> Option<String> {
            self.keys.get(index).cloned()
        }
        fn top(&self, index: usize) -> f64 {
            self.tops.iter().take(index).sum()
        }
        fn index_of(&self, key: &str) -> Option<usize> {
            self.keys.iter().position(|candidate| candidate == key)
        }
    }

    fn model() -> Model {
        Model { tops: vec![10.0, 20.0, 30.0], keys: vec!["a".into(), "b".into(), "c".into()] }
    }

    fn candidate(row: &str, offset: f64) -> AnchorCandidate {
        AnchorCandidate { path: AnchorPath { row: row.into(), block: None, child: None }, el: 1, offset, row_offset: None }
    }

    #[core::prelude::v1::test]
    fn keeps_candidates_at_or_above_the_viewport() {
        let model = model();
        let above = Some(candidate("a", -5.0));
        assert_eq!(pick_anchor(above.clone(), 100.0, Some(100.0), &model, Some(9)), above);
        // A positive offset with no list keeps the candidate.
        let below = Some(candidate("a", 5.0));
        assert_eq!(pick_anchor(below.clone(), 100.0, None, &model, None), below);
    }

    #[core::prelude::v1::test]
    fn falls_back_to_the_list_row() {
        let model = model();
        // view_top - list_top = 25 -> index 1 ("b"), offset = 100 + 10 - 125 = -15
        let picked = pick_anchor(Some(candidate("a", 5.0)), 125.0, Some(100.0), &model, Some(9)).unwrap();
        assert_eq!(picked.path.row, "b");
        assert_eq!(picked.offset, -15.0);
        assert_eq!(picked.row_offset, Some(-15.0));
        // Outside the list range keeps the candidate.
        let outside = Some(candidate("a", 5.0));
        assert_eq!(pick_anchor(outside.clone(), 500.0, Some(100.0), &model, Some(9)), outside);
        // Same row keeps the candidate.
        let same = Some(candidate("b", 5.0));
        assert_eq!(pick_anchor(same.clone(), 125.0, Some(100.0), &model, Some(9)), same);
    }

    #[core::prelude::v1::test]
    fn computes_row_tops_and_entry_sizes() {
        let model = model();
        assert_eq!(row_top("c", &model, Some(50.0), Some(9)), Some(80.0));
        assert_eq!(row_top("missing", &model, Some(50.0), Some(9)), None);
        assert_eq!(row_top("c", &model, None, Some(9)), None);
        assert_eq!(block_size(Some(12.0), 99.0), 12.0);
        assert_eq!(block_size(None, 99.0), 99.0);
        assert_eq!(inline_size(Some(3.0), 99.0), 3.0);
        assert_eq!(inline_size(None, 99.0), 99.0);
    }
}

pub fn create_dom_scroll_adapter<H>(
    options: DomScrollAdapterOptions<H>,
) -> DomScrollAdapter<H>
where
    H: DomAnchorsHost + DomScrollHost,
{
    DomScrollAdapter {
        host: options.host,
        scroller: options.scroller,
        model: options.model,
        list: options.list,
        applyLayout: options.applyLayout,
    }
}

pub fn createDomScrollAdapter<H>(
    options: DomScrollAdapterOptions<H>,
) -> DomScrollAdapter<H>
where
    H: DomAnchorsHost + DomScrollHost,
{
    create_dom_scroll_adapter(options)
}

impl<H> ScrollAdapter for DomScrollAdapter<H>
where
    H: DomAnchorsHost + DomScrollHost,
{
    fn scroller(&self) -> ElementId {
        self.scroller
    }

    fn model(&self) -> &LayoutModel {
        &self.model
    }

    fn model_mut(&mut self) -> &mut LayoutModel {
        &mut self.model
    }

    fn resolve_anchor(&self, path: &AnchorPath) -> Option<ElementId> {
        anchor::resolve_anchor(&self.host, self.scroller, path)
    }

    fn pick_anchor(&self, view_top: f64, options: PickOptions) -> Option<AnchorCandidate> {
        let candidate = anchor::pick_anchor(&self.host, self.scroller, view_top, options);
        if let Some(candidate) = &candidate {
            if candidate.offset <= 0.0 {
                return candidate.clone().into();
            }
        }
        let Some(list) = (self.list)() else {
            return candidate;
        };
        let list_top = self.host.rect(list).top;
        let y = view_top - list_top;
        if y < 0.0 || y >= self.model.total() {
            return candidate;
        }
        let index = self.model.index_at(y);
        let Some(key) = self.model.key_at(index).map(str::to_string) else {
            return candidate;
        };
        if candidate
            .as_ref()
            .is_some_and(|candidate| candidate.path.row == key)
        {
            return candidate;
        }
        let offset = list_top + self.model.top(index) - view_top;
        Some(AnchorCandidate {
            path: AnchorPath {
                row: key,
                block: None,
                child: None,
            },
            el: list,
            offset,
            row_offset: Some(offset),
        })
    }

    fn path_of(&self, el: ElementId) -> Option<AnchorPath> {
        anchor::path_of_anchor(&self.host, self.scroller, el)
    }

    fn row_top(&self, key: &str) -> Option<f64> {
        let index = self.model.index_of(key)?;
        let list = (self.list)()?;
        let list_top = self.host.rect(list).top - self.host.scroller_view_top(self.scroller)
            + self.host.scroll_top(self.scroller);
        Some(list_top + self.model.top(index))
    }

    fn apply_layout(&mut self, layout: TranscriptLayout) {
        (self.applyLayout)(layout);
    }

    fn scroll_top(&self) -> f64 {
        self.host.scroll_top(self.scroller)
    }

    fn set_scroll_top(&mut self, top: f64) {
        self.host.set_scroll_top(self.scroller, top);
    }

    fn scroll_height(&self) -> f64 {
        self.host.scroll_height(self.scroller)
    }

    fn client_height(&self) -> f64 {
        self.host.client_height(self.scroller)
    }

    fn view_top(&self) -> f64 {
        self.host.scroller_view_top(self.scroller)
    }

    fn element_top(&self, el: ElementId) -> f64 {
        self.host.rect(el).top
    }

    fn element_height(&self, el: ElementId) -> f64 {
        self.host.rect(el).height
    }

    fn is_connected(&self, el: ElementId) -> bool {
        self.host.is_connected(el)
    }

    fn contains(&self, el: ElementId) -> bool {
        self.host.contains(self.scroller, el)
    }

    fn closest_row(&self, el: ElementId) -> Option<ElementId> {
        self.host.closest_row(el)
    }

    fn resolved_exactly(&self, el: ElementId, path: &AnchorPath) -> bool {
        anchor::resolved_exactly(&self.host, el, path)
    }

    fn take_mutation_records(&mut self) -> usize {
        self.host.take_mutation_records()
    }
}

#[derive(Clone, Debug)]
enum AnimationKind {
    Follow,
    Navigate(ScrollMode),
}

#[derive(Clone, Debug)]
struct AnimationState {
    kind: AnimationKind,
    offset: f64,
    start: f64,
    duration: f64,
}

#[derive(Clone, Debug)]
struct Held {
    el: ElementId,
    offset: f64,
    until: f64,
}

#[derive(Clone, Debug)]
struct Tail {
    key: String,
    top: f64,
    following: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum TargetSpec {
    Row(String),
    Aux(String),
}

pub struct NavigationHandle {
    settled: Rc<Cell<bool>>,
}

impl NavigationHandle {
    fn immediate() -> Self {
        Self {
            settled: Rc::new(Cell::new(true)),
        }
    }

    pub fn is_settled(&self) -> bool {
        self.settled.get()
    }

    pub fn settled_flag(&self) -> Rc<Cell<bool>> {
        self.settled.clone()
    }
}

pub struct ScrollController {
    adapter: Box<dyn ScrollAdapter>,
    options: ScrollOptions,
    state: ScrollState,
    emitted: ScrollState,
    rows: HashMap<String, ElementId>,
    targets: HashMap<ElementId, TargetSpec>,
    retiring: HashSet<ElementId>,
    aux: HashMap<String, ElementId>,
    dock_height: f64,
    expected_top: f64,
    held: Option<Held>,
    hold_frame_pending: bool,
    dragging: bool,
    pressing: bool,
    sticky_press: bool,
    mutation_frames_remaining: u8,
    mutated_active: bool,
    touch_active: bool,
    touching: bool,
    touch_scrolled: bool,
    touch_settled: bool,
    scroll_input: bool,
    restoring: bool,
    animation: Option<AnimationState>,
    tail: Option<Tail>,
    slide_armed_until: f64,
    settle_navigation: Option<Rc<Cell<bool>>>,
    disposed: bool,
    now_ms: f64,
}

pub fn create_scroll_controller(
    adapter: Box<dyn ScrollAdapter>,
    options: Option<ScrollOptions>,
) -> ScrollController {
    ScrollController::new(adapter, options.unwrap_or_default())
}

pub fn createScrollController(
    adapter: Box<dyn ScrollAdapter>,
    options: Option<ScrollOptions>,
) -> ScrollController {
    create_scroll_controller(adapter, options)
}

impl ScrollController {
    pub fn new(adapter: Box<dyn ScrollAdapter>, options: ScrollOptions) -> Self {
        let expected_top = adapter.scroll_top();
        let state = ScrollState {
            mode: ScrollMode::Follow,
            following: true,
            showJump: false,
            activeRowKey: None,
        };
        Self {
            adapter,
            options,
            emitted: state.clone(),
            state,
            rows: HashMap::new(),
            targets: HashMap::new(),
            retiring: HashSet::new(),
            aux: HashMap::new(),
            dock_height: 0.0,
            expected_top,
            held: None,
            hold_frame_pending: false,
            dragging: false,
            pressing: false,
            sticky_press: false,
            mutation_frames_remaining: 0,
            mutated_active: false,
            touch_active: false,
            touching: false,
            touch_scrolled: false,
            touch_settled: false,
            scroll_input: false,
            restoring: false,
            animation: None,
            tail: None,
            slide_armed_until: 0.0,
            settle_navigation: None,
            disposed: false,
            now_ms: 0.0,
        }
    }

    pub fn state(&self) -> &ScrollState {
        &self.state
    }

    pub fn options(&self) -> &ScrollOptions {
        &self.options
    }

    pub fn options_mut(&mut self) -> &mut ScrollOptions {
        &mut self.options
    }

    pub fn set_now(&mut self, now_ms: f64) {
        self.now_ms = now_ms;
    }

    pub fn has_pending_frames(&self) -> bool {
        self.animation.is_some()
            || (self.hold_frame_pending && self.held.is_some())
            || self.mutated_active
    }

    fn view_top(&self) -> f64 {
        self.adapter.view_top()
    }

    fn max_top(&self) -> f64 {
        (self.adapter.scroll_height() - self.adapter.client_height()).max(0.0)
    }

    fn doc_top(&self, el: ElementId) -> f64 {
        self.adapter.scroll_top() + self.adapter.element_top(el) - self.view_top()
    }

    fn anchored_at(
        &self,
        anchor: AnchorPath,
        offset: f64,
        row_offset: Option<f64>,
    ) -> ScrollMode {
        let resolved_row_offset = match row_offset {
            Some(value) => Some(value),
            None => {
                if anchor.block.is_none() && anchor.child.is_none() {
                    None
                } else {
                    let row_path = AnchorPath {
                        row: anchor.row.clone(),
                        block: None,
                        child: None,
                    };
                    self.adapter.resolve_anchor(&row_path).map(|row| {
                        self.adapter.element_top(row) - self.view_top()
                    })
                }
            }
        };
        ScrollMode::Anchored {
            anchor,
            offset,
            row_offset: resolved_row_offset,
        }
    }

    fn set_mode(&mut self, mode: ScrollMode) {
        self.state.following = matches!(mode, ScrollMode::Follow);
        self.state.mode = mode;
    }

    fn emit(&mut self) {
        if self.emitted == self.state {
            return;
        }
        self.emitted = self.state.clone();
        if let Some(callback) = self.options.onChange.as_mut() {
            callback(&self.state);
        }
    }

    fn update_indicators(&mut self) {
        self.state.showJump = scroll_controller_logic::jump_pill_visible(
            self.state.showJump,
            self.max_top(),
            self.adapter.scroll_top(),
            self.adapter.client_height(),
        );
        let middle = self.adapter.pick_anchor(
            self.view_top() + self.adapter.client_height() / 2.0,
            PickOptions { row_only: true },
        );
        self.state.activeRowKey = middle.map(|candidate| candidate.path.row);
    }

    fn finish_navigation(&mut self) {
        if let Some(flag) = self.settle_navigation.take() {
            flag.set(true);
        }
    }

    fn cancel_animation(&mut self) {
        self.animation = None;
    }

    fn anchor_here(&mut self) {
        self.held = None;
        self.slide_armed_until = 0.0;
        if let Some(candidate) = self
            .adapter
            .pick_anchor(self.view_top(), PickOptions::default())
        {
            let mode = self.anchored_at(candidate.path, candidate.offset, candidate.row_offset);
            self.set_mode(mode);
        } else if matches!(self.state.mode, ScrollMode::Navigating { .. }) {
            self.set_mode(ScrollMode::Follow);
        }
    }

    fn interrupt(&mut self) {
        self.cancel_animation();
        self.finish_navigation();
        self.anchor_here();
    }

    fn write(&mut self, top: f64, reason: ScrollWriteReason) {
        let max = self.max_top();
        let current = self.adapter.scroll_top();
        let Some(next) = scroll_controller_logic::clamp_write_top(top, max, current) else {
            return;
        };
        self.adapter.set_scroll_top(next);
        self.expected_top = self.adapter.scroll_top();
        self.scroll_input = false;
        if let Some(callback) = self.options.onWrite.as_mut() {
            callback(self.expected_top, reason);
        }
    }

    fn navigation_target(&mut self, mode: &ScrollMode, settle: bool) -> Option<f64> {
        let ScrollMode::Navigating {
            target,
            align,
            shift,
            ..
        } = mode
        else {
            return None;
        };
        let shift = shift.unwrap_or(0.0);
        if let Some(el) = self.adapter.resolve_anchor(target) {
            let offset = scroll_controller_logic::align_offset(
                self.adapter.element_height(el),
                *align,
                self.adapter.client_height(),
            ) - shift;
            let top = self.doc_top(el) - offset;
            if settle {
                let anchored = self.anchored_at(target.clone(), offset, None);
                self.set_mode(anchored);
                self.finish_navigation();
            }
            return Some(top);
        }
        let row_top = self.adapter.row_top(&target.row);
        let Some(row_top) = row_top else {
            if settle {
                self.finish_navigation();
                self.anchor_here();
            }
            return None;
        };
        let index = self.adapter.model().index_of(&target.row);
        let height = index
            .map(|index| self.adapter.model().height(index))
            .unwrap_or(0.0);
        let offset = scroll_controller_logic::align_offset(
            height,
            *align,
            self.adapter.client_height(),
        );
        Some(row_top - offset + shift)
    }

    fn solve(&mut self) -> Option<f64> {
        let mode = self.state.mode.clone();
        match mode {
            ScrollMode::Follow => Some(self.max_top()),
            ScrollMode::Navigating { .. } => {
                let mode = self.state.mode.clone();
                self.navigation_target(&mode, true)
            }
            ScrollMode::Anchored {
                anchor,
                offset,
                row_offset,
            } => {
                if let Some(held) = self.held.clone() {
                    if self.adapter.is_connected(held.el) && self.adapter.contains(held.el) {
                        return Some(self.doc_top(held.el) - held.offset);
                    }
                    self.held = None;
                }
                if let Some(el) = self.adapter.resolve_anchor(&anchor) {
                    if row_offset.is_none()
                        || (anchor.block.is_none() && anchor.child.is_none())
                    {
                        return Some(self.doc_top(el) - offset);
                    }
                    let row = self.adapter.closest_row(el).unwrap_or(el);
                    if !self.adapter.resolved_exactly(el, &anchor) {
                        return Some(
                            self.doc_top(row) - row_offset.unwrap_or(offset),
                        );
                    }
                    let top = self.doc_top(el) - offset;
                    let resolved_row_offset = self.doc_top(row) - top;
                    if let ScrollMode::Anchored { row_offset, .. } =
                        &mut self.state.mode
                    {
                        *row_offset = Some(resolved_row_offset);
                    }
                    Some(top)
                } else {
                    let row_top = self.adapter.row_top(&anchor.row)?;
                    Some(row_top - row_offset.unwrap_or(offset))
                }
            }
        }
    }

    fn correct(&mut self, reason: ScrollWriteReason) {
        if self.disposed {
            return;
        }
        if is_unexpected_scroll(self.adapter.scroll_top(), self.expected_top)
            && !self.adopt_clamp()
        {
            self.handle_scroll(true);
        }
        let slide = self.appended_slide_start();
        if let Some(start) = slide {
            self.slide_to_bottom(start);
        } else if self.animation.is_some() && !self.dragging && !self.touching {
            self.apply_animation_now();
        } else if !self.dragging && !self.touching {
            let was_restoring = self.restoring;
            self.restoring = false;
            if let Some(top) = self.solve() {
                self.write(top, reason);
                if !was_restoring {
                    self.adopt_top_clamp(top);
                }
            }
        }
        self.update_indicators();
        self.emit();
        self.note_tail();
    }

    fn note_tail(&mut self) {
        let mut next = None;
        let len = self.adapter.model().len();
        if len > 0 {
            let start = len.saturating_sub(TAIL_LOOKBACK);
            for index in (start..len).rev() {
                let Some(key) = self.adapter.model().key_at(index).map(str::to_string)
                else {
                    continue;
                };
                let Some(&el) = self.rows.get(&key) else {
                    continue;
                };
                if !self.adapter.is_connected(el) {
                    continue;
                }
                next = Some(Tail {
                    key,
                    top: self.adapter.element_top(el) - self.view_top(),
                    following: matches!(self.state.mode, ScrollMode::Follow),
                });
                break;
            }
        }
        self.tail = next;
    }

    fn appended_slide_start(&self) -> Option<f64> {
        if self.now_ms > self.slide_armed_until {
            return None;
        }
        let tail = self.tail.as_ref()?;
        if !tail.following
            || !matches!(self.state.mode, ScrollMode::Follow)
            || self.dragging
            || self.touching
            || self.restoring
        {
            return None;
        }
        if self.options.animationMs <= 0.0 || self.options.reducedMotion {
            return None;
        }
        let len = self.adapter.model().len();
        if len == 0 {
            return None;
        }
        let last = self.adapter.model().key_at(len - 1)?.to_string();
        if last == tail.key || self.adapter.model().index_of(&tail.key).is_none() {
            return None;
        }
        let el = *self.rows.get(&tail.key)?;
        if !self.adapter.is_connected(el) {
            return None;
        }
        let start = self.adapter.scroll_top() + self.adapter.element_top(el)
            - self.view_top()
            - tail.top;
        if self.max_top() - start > 0.5 {
            Some(start)
        } else {
            None
        }
    }

    fn slide_to_bottom(&mut self, start: f64) {
        self.slide_armed_until = 0.0;
        self.start_animation(AnimationKind::Follow, Some(start));
        self.apply_animation_now();
    }

    fn adopt_top_clamp(&mut self, top: f64) {
        let delta = self.adapter.scroll_top() - top;
        if top >= 0.0 || delta <= 0.5 {
            return;
        }
        if let Some(held) = self.held.as_mut() {
            held.offset -= delta;
            return;
        }
        if let ScrollMode::Anchored {
            offset, row_offset, ..
        } = &mut self.state.mode
        {
            *offset -= delta;
            if let Some(row_offset) = row_offset {
                *row_offset -= delta;
            }
        }
    }

    fn adopt_clamp(&mut self) -> bool {
        if (!self.restoring
            && !matches!(self.state.mode, ScrollMode::Navigating { .. })
            && self.animation.is_none())
            || self.scroll_input
            || self.dragging
            || self.touching
        {
            return false;
        }
        self.expected_top = self.adapter.scroll_top();
        true
    }

    fn pending_shift(&mut self) -> f64 {
        let mode = self.state.mode.clone();
        if self.dragging || self.touching {
            return 0.0;
        }
        let ScrollMode::Anchored { anchor, .. } = &mode else {
            return 0.0;
        };
        if self.held.is_none() && self.adapter.resolve_anchor(anchor).is_none() {
            return 0.0;
        }
        match self.solve() {
            Some(target) => target - self.expected_top,
            None => 0.0,
        }
    }

    fn follow_clamp(&self, top: f64) -> bool {
        matches!(self.state.mode, ScrollMode::Follow)
            && !self.scroll_input
            && !self.touching
            && self.expected_top - top <= self.options.followThreshold
    }

    fn content_clamp(&mut self, top: f64) -> bool {
        if !matches!(self.state.mode, ScrollMode::Follow)
            || top >= self.expected_top
            || self.scroll_input
            || self.touching
            || self.dragging
            || self.pressing
        {
            return false;
        }
        if self.adapter.take_mutation_records() > 0 {
            self.on_mutation();
        }
        self.mutated_active
    }

    pub fn on_mutation(&mut self) {
        if self.disposed {
            return;
        }
        self.mutated_active = true;
        self.mutation_frames_remaining = 2;
    }

    fn handle_scroll(&mut self, layout: bool) {
        let top = self.adapter.scroll_top();
        if !is_unexpected_scroll(top, self.expected_top) || self.adopt_clamp() {
            return;
        }
        if self.touching {
            self.touch_scrolled = true;
            self.touch_settled = false;
        }
        let max = self.max_top();
        if top < self.expected_top
            && !self.dragging
            && (top >= max - 1.0 || (layout && self.follow_clamp(top)))
        {
            self.expected_top = top;
            return;
        }
        if self.content_clamp(top) {
            self.expected_top = top;
            self.write(max, ScrollWriteReason::Follow);
            return;
        }
        let shift = self.pending_shift();
        let direction = if top > self.expected_top { 1 } else { -1 };
        self.expected_top = top;
        self.scroll_input = false;
        if self.animation.is_some()
            || matches!(self.state.mode, ScrollMode::Navigating { .. })
        {
            self.cancel_animation();
            self.finish_navigation();
        }
        self.held = None;
        if shift.abs() > 0.5 {
            self.write(top + shift, ScrollWriteReason::Resize);
        }
        let distance = self.max_top() - self.adapter.scroll_top();
        if matches!(self.state.mode, ScrollMode::Follow) {
            if direction < 0 || distance > self.options.followThreshold {
                self.anchor_here();
            }
        } else if direction > 0 && distance <= self.options.followThreshold {
            self.set_mode(ScrollMode::Follow);
        } else {
            self.anchor_here();
        }
    }

    pub fn on_scroll(&mut self) {
        if self.disposed {
            return;
        }
        self.handle_scroll(false);
        self.update_indicators();
        self.emit();
        self.note_tail();
    }

    pub fn on_input(&mut self, intent: ScrollIntent) {
        if self.disposed {
            return;
        }
        match intent {
            ScrollIntent::Scroll { source, direction } => {
                self.scroll_input = true;
                if source == ScrollInputSource::Touch {
                    self.touching = true;
                    self.touch_active = true;
                }
                if is_unexpected_scroll(self.adapter.scroll_top(), self.expected_top) {
                    self.handle_scroll(false);
                } else if self.animation.is_some()
                    || matches!(self.state.mode, ScrollMode::Navigating { .. })
                {
                    self.interrupt();
                } else if direction < 0
                    && matches!(self.state.mode, ScrollMode::Follow)
                    && self.max_top() > 1.0
                {
                    self.anchor_here();
                }
            }
            ScrollIntent::Press { sticky } => {
                self.pressing = true;
                self.sticky_press = sticky;
                return;
            }
            ScrollIntent::DragStart => {
                self.scroll_input = true;
                self.dragging = true;
                if self.animation.is_some()
                    || matches!(self.state.mode, ScrollMode::Navigating { .. })
                {
                    self.interrupt();
                } else if matches!(self.state.mode, ScrollMode::Follow) {
                    self.anchor_here();
                }
            }
            ScrollIntent::DragEnd => {
                if !self.sticky_press {
                    self.pressing = false;
                }
                if !self.dragging {
                    return;
                }
                self.dragging = false;
                self.correct(ScrollWriteReason::DragEnd);
                return;
            }
            ScrollIntent::TouchStart => {
                self.scroll_input = true;
                self.touching = true;
                self.touch_active = true;
                self.touch_scrolled = false;
                self.touch_settled = false;
                if self.animation.is_some()
                    || matches!(self.state.mode, ScrollMode::Navigating { .. })
                {
                    self.interrupt();
                }
            }
            ScrollIntent::TouchEnd => {
                if !self.touch_active {
                    return;
                }
                self.touch_active = false;
                if !self.touch_scrolled
                    || self.touch_settled
                    || !self.options.supportsScrollEnd
                {
                    self.touching = false;
                    self.correct(ScrollWriteReason::TouchEnd);
                    return;
                }
            }
            ScrollIntent::ScrollEnd => {
                if !self.touching {
                    return;
                }
                if self.touch_active {
                    self.touch_settled = true;
                    return;
                }
                self.touching = false;
                self.correct(ScrollWriteReason::ScrollEnd);
                return;
            }
        }
        self.emit();
    }

    pub fn on_input_event(&mut self, event: ScrollEventLike, nested_takes_upward: bool) {
        if let Some(intent) = read_scroll_intent(event, nested_takes_upward) {
            self.on_input(intent);
        }
    }

    pub fn on_resize(&mut self, entries: &[ResizeEntryLike]) {
        if self.disposed {
            return;
        }
        let width_source = self
            .aux
            .get("content")
            .copied()
            .unwrap_or_else(|| self.adapter.scroller());
        let mut width: Option<f64> = None;
        for entry in entries {
            if entry.target == width_source {
                width = Some(scroll_adapter_logic::inline_size(
                    entry.contentBoxSize.first().map(|size| size.inlineSize),
                    entry.contentRect.width,
                ));
            }
        }
        let font_scale = self.options.fontScale.clone();
        let width = width.map(|value| value.round() as i64);
        self.adapter.model_mut().set_environment(PartialLayoutEnvironment {
            width,
            font_scale: Some(font_scale),
        });
        for entry in entries {
            let Some(target) = self.targets.get(&entry.target).cloned() else {
                continue;
            };
            if self.retiring.contains(&entry.target) {
                if !self.adapter.is_connected(entry.target) {
                    self.retiring.remove(&entry.target);
                    self.targets.remove(&entry.target);
                }
                continue;
            }
            match target {
                TargetSpec::Row(key) => {
                    let height = scroll_adapter_logic::block_size(
                        entry.borderBoxSize.first().map(|size| size.blockSize),
                        entry.contentRect.height,
                    );
                    if height > 0.0 {
                        self.adapter.model_mut().measure(&key, height);
                    }
                }
                TargetSpec::Aux(kind) => {
                    if kind == "dock" {
                        self.dock_height = scroll_adapter_logic::block_size(
                            entry.borderBoxSize.first().map(|size| size.blockSize),
                            entry.contentRect.height,
                        );
                    }
                }
            }
        }
        self.adapter.model_mut().refresh_estimates();
        self.adapter.apply_layout(TranscriptLayout {
            dockHeight: self.dock_height,
        });
        self.correct(ScrollWriteReason::Resize);
    }

    pub fn sync(&mut self) {
        if self.disposed {
            return;
        }
        self.correct(ScrollWriteReason::Sync);
    }

    fn animation_live_target(&mut self, kind: &AnimationKind) -> Option<f64> {
        match kind {
            AnimationKind::Follow => {
                if matches!(self.state.mode, ScrollMode::Follow) {
                    Some(self.max_top())
                } else {
                    None
                }
            }
            AnimationKind::Navigate(mode) => {
                if self.state.mode == *mode {
                    self.navigation_target(mode, false)
                } else {
                    None
                }
            }
        }
    }

    fn start_animation(&mut self, kind: AnimationKind, from: Option<f64>) {
        self.cancel_animation();
        let from = from.unwrap_or_else(|| self.adapter.scroll_top());
        let initial = self.animation_live_target(&kind);
        let offset = initial.map(|value| from - value).unwrap_or(0.0);
        self.animation = Some(AnimationState {
            kind,
            offset,
            start: self.now_ms,
            duration: self.options.animationMs,
        });
    }

    fn apply_animation_now(&mut self) {
        let Some(animation) = self.animation.clone() else {
            return;
        };
        let progress = scroll_controller_logic::animation_progress(
            self.now_ms,
            animation.start,
            animation.duration,
        );
        if let Some(live) = self.animation_live_target(&animation.kind) {
            let position = scroll_controller_logic::eased_position(
                live,
                animation.offset,
                progress,
            );
            self.write(position, ScrollWriteReason::Animate);
        }
    }

    pub fn release_hold(&mut self) {
        self.release_hold_if_due();
    }

    pub fn follow_touch_target(&mut self, target_is_scroller: bool) {
        let _ = target_is_scroller;
    }

    fn animate(&mut self, kind: AnimationKind, now_ms: f64, from: Option<f64>) {
        self.now_ms = now_ms;
        self.start_animation(kind, from);
    }

    fn release_hold_if_due(&mut self) {
        if !self.hold_frame_pending {
            return;
        }
        let Some(held) = self.held.clone() else {
            self.hold_frame_pending = false;
            return;
        };
        if self.now_ms < held.until {
            return;
        }
        self.hold_frame_pending = false;
        self.held = None;
        if !matches!(self.state.mode, ScrollMode::Anchored { .. })
            || self.dragging
            || self.touching
            || self.max_top() - self.adapter.scroll_top() > USER_SCROLL_TOLERANCE
        {
            return;
        }
        self.set_mode(ScrollMode::Follow);
        self.correct(ScrollWriteReason::Follow);
    }

    pub fn next_frame(&mut self, now_ms: f64) -> bool {
        if self.disposed {
            return false;
        }
        self.now_ms = now_ms;
        if self.animation.is_some() {
            let animation = self.animation.clone().unwrap();
            let progress = scroll_controller_logic::animation_progress(
                self.now_ms,
                animation.start,
                animation.duration,
            );
            let live = self.animation_live_target(&animation.kind);
            if let Some(live) = live {
                let position = scroll_controller_logic::eased_position(
                    live,
                    animation.offset,
                    progress,
                );
                self.write(position, ScrollWriteReason::Animate);
            }
            self.note_tail();
            if live.is_none() || progress >= 1.0 {
                self.animation = None;
                if let AnimationKind::Navigate(mode) = animation.kind {
                    if self.state.mode == mode {
                        self.navigation_target(&mode, true);
                    }
                    self.finish_navigation();
                }
                self.update_indicators();
                self.emit();
            }
        }
        self.release_hold_if_due();
        if self.mutated_active {
            if self.mutation_frames_remaining > 0 {
                self.mutation_frames_remaining -= 1;
            }
            if self.mutation_frames_remaining == 0 {
                self.mutated_active = false;
            }
        }
        self.has_pending_frames()
    }

    fn abandon_touch(&mut self) {
        self.touching = false;
        self.touch_active = false;
        self.pressing = false;
        self.sticky_press = false;
    }

    pub fn follow(&mut self, options: Option<FollowOptions>) {
        if self.disposed {
            return;
        }
        self.abandon_touch();
        self.cancel_animation();
        self.finish_navigation();
        self.held = None;
        self.set_mode(ScrollMode::Follow);
        let smooth = options.map(|options| options.smooth).unwrap_or(false)
            && !self.options.reducedMotion;
        if smooth {
            self.slide_armed_until = self.now_ms + SLIDE_ARM_MS;
            self.start_animation(AnimationKind::Follow, None);
            self.emit();
        } else {
            self.slide_armed_until = 0.0;
            self.correct(ScrollWriteReason::Follow);
        }
    }

    pub fn navigate(
        &mut self,
        path: AnchorPath,
        options: NavigateOptions,
    ) -> NavigationHandle {
        if self.disposed {
            return NavigationHandle::immediate();
        }
        self.abandon_touch();
        self.cancel_animation();
        self.finish_navigation();
        self.held = None;
        self.slide_armed_until = 0.0;
        if self.adapter.resolve_anchor(&path).is_none()
            && self.adapter.model().index_of(&path.row).is_none()
        {
            return NavigationHandle::immediate();
        }
        let smooth = options.smooth && !self.options.reducedMotion;
        let mode = ScrollMode::Navigating {
            target: path,
            align: options.align.unwrap_or(ScrollAlign::Start),
            shift: options.shift.filter(|shift| *shift != 0.0),
            animation: smooth,
        };
        self.set_mode(mode.clone());
        let settled = Rc::new(Cell::new(false));
        self.settle_navigation = Some(settled.clone());
        if smooth {
            self.start_animation(AnimationKind::Navigate(mode), None);
            self.emit();
        } else {
            self.correct(ScrollWriteReason::Navigate);
        }
        NavigationHandle { settled }
    }

    pub fn hold(&mut self, el: ElementId, ms: Option<f64>) {
        if self.disposed {
            return;
        }
        let Some(path) = self.adapter.path_of(el) else {
            return;
        };
        self.cancel_animation();
        self.finish_navigation();
        self.slide_armed_until = 0.0;
        let top = self.view_top();
        let resolved = self.adapter.resolve_anchor(&path).unwrap_or(el);
        let offset = self.adapter.element_top(resolved) - top;
        let mode = self.anchored_at(path, offset, None);
        self.set_mode(mode);
        self.held = Some(Held {
            el,
            offset: self.adapter.element_top(el) - top,
            until: self.now_ms + ms.unwrap_or(HOLD_MS as f64),
        });
        self.hold_frame_pending = true;
        self.emit();
    }

    pub fn snapshot(&mut self) -> ScrollSnapshot {
        match self.state.mode.clone() {
            ScrollMode::Follow => ScrollSnapshot::Follow,
            ScrollMode::Anchored {
                anchor,
                offset,
                row_offset,
            } => {
                let current = self.anchored_at(anchor.clone(), offset, None);
                let resolved_row_offset = match current {
                    ScrollMode::Anchored { row_offset: Some(value), .. } => Some(value),
                    _ => row_offset,
                };
                ScrollSnapshot::Anchored {
                    anchor,
                    offset,
                    row_offset: resolved_row_offset,
                }
            }
            ScrollMode::Navigating { .. } => {
                let candidate = self
                    .adapter
                    .pick_anchor(self.view_top(), PickOptions::default());
                match candidate {
                    None => ScrollSnapshot::Follow,
                    Some(candidate) => ScrollSnapshot::Anchored {
                        anchor: candidate.path,
                        offset: candidate.offset,
                        row_offset: candidate.row_offset,
                    },
                }
            }
        }
    }

    pub fn restore(
        &mut self,
        snapshot: Option<ScrollSnapshot>,
        options: Option<RestoreOptions>,
    ) {
        if self.disposed {
            return;
        }
        self.cancel_animation();
        self.finish_navigation();
        self.held = None;
        self.slide_armed_until = 0.0;
        let mode = match snapshot {
            None | Some(ScrollSnapshot::Follow) => ScrollMode::Follow,
            Some(ScrollSnapshot::Anchored {
                anchor,
                offset,
                row_offset,
            }) => self.anchored_at(anchor, offset, row_offset),
        };
        self.set_mode(mode);
        self.expected_top = self.adapter.scroll_top();
        self.scroll_input = false;
        let defer = options.map(|options| options.defer).unwrap_or(false);
        self.restoring = defer;
        if defer {
            self.emit();
        } else {
            self.correct(ScrollWriteReason::Restore);
        }
    }

    pub fn observe_row(&mut self, key: &str, el: Option<ElementId>) {
        let previous = self.rows.get(key).copied();
        if previous == el {
            return;
        }
        if let Some(previous) = previous {
            self.retiring.insert(previous);
        }
        match el {
            None => {
                self.rows.remove(key);
            }
            Some(el) => {
                self.rows.insert(key.to_string(), el);
                self.targets.insert(el, TargetSpec::Row(key.to_string()));
                self.retiring.remove(&el);
            }
        }
    }

    pub fn observe_aux(&mut self, kind: AuxKind, el: Option<ElementId>, id: Option<&str>) {
        let slot = match id {
            Some(id) => format!("{kind}:{id}"),
            None => kind.clone(),
        };
        let previous = self.aux.get(&slot).copied();
        if previous == el {
            return;
        }
        if let Some(previous) = previous {
            self.aux.remove(&slot);
            self.targets.remove(&previous);
        }
        match el {
            Some(el) => {
                self.aux.insert(slot, el);
                self.targets.insert(el, TargetSpec::Aux(kind.clone()));
            }
            None => {
                if kind == "dock" {
                    self.dock_height = 0.0;
                    self.adapter.apply_layout(TranscriptLayout { dockHeight: 0.0 });
                    self.correct(ScrollWriteReason::Resize);
                }
            }
        }
    }

    pub fn dispose(&mut self) {
        if self.disposed {
            return;
        }
        self.disposed = true;
        self.cancel_animation();
        self.hold_frame_pending = false;
        self.mutated_active = false;
        self.mutation_frames_remaining = 0;
        self.finish_navigation();
        self.rows.clear();
        self.targets.clear();
        self.retiring.clear();
        self.aux.clear();
    }
}

#[cfg(test)]
mod scroll_controller_tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::packages::app_core::src::lib::transcriptScroll::layout_model::{
        LayoutModelOptions, LayoutRow,
    };

    struct MockAdapter {
        scroller_id: ElementId,
        model: LayoutModel,
        scroll_top: f64,
        view_top: f64,
        client_height: f64,
        list_top: f64,
        dock_height: f64,
        row_ids: HashMap<String, ElementId>,
        id_rows: HashMap<ElementId, String>,
        connected: HashSet<ElementId>,
        pending_mutations: usize,
    }

    impl MockAdapter {
        fn new(rows: &[(&str, f64)]) -> Self {
            let mut adapter = Self {
                scroller_id: 1,
                model: LayoutModel::new(LayoutModelOptions::new("test")),
                scroll_top: 0.0,
                view_top: 0.0,
                client_height: 200.0,
                list_top: 0.0,
                dock_height: 0.0,
                row_ids: HashMap::new(),
                id_rows: HashMap::new(),
                connected: HashSet::from([1]),
                pending_mutations: 0,
            };
            adapter.set_rows(rows);
            adapter
        }

        fn set_rows(&mut self, rows: &[(&str, f64)]) {
            let mut next_ids = self.row_ids.clone();
            let mut next_rows = Vec::new();
            for (index, (key, height)) in rows.iter().enumerate() {
                let id = *next_ids.entry(key.to_string()).or_insert(100 + index);
                self.id_rows.insert(id, key.to_string());
                self.connected.insert(id);
                next_rows.push(LayoutRow {
                    key: key.to_string(),
                    estimate: *height,
                    kind: Some("row".to_string()),
                    rev: None,
                });
            }
            self.row_ids = next_ids;
            self.model.set_rows(&next_rows);
            for (key, _) in rows {
                let index = self.model.index_of(key).unwrap();
                let height = rows[index].1;
                self.model.measure(key, height);
            }
        }

        fn set_row_height(&mut self, key: &str, height: f64) {
            self.model.measure(key, height);
        }

        fn row_id(&self, key: &str) -> ElementId {
            *self.row_ids.get(key).unwrap()
        }

        fn max_top(&self) -> f64 {
            (self.model.total() + self.dock_height - self.client_height).max(0.0)
        }

        fn entry_for(&self, key: &str, height: f64) -> ResizeEntryLike {
            ResizeEntryLike {
                target: self.row_id(key),
                borderBoxSize: vec![ResizeBoxSize {
                    blockSize: height,
                    inlineSize: 800.0,
                }],
                contentBoxSize: vec![ResizeBoxSize {
                    blockSize: height,
                    inlineSize: 800.0,
                }],
                contentRect: ResizeRect {
                    width: 800.0,
                    height,
                },
            }
        }

        fn row_top_doc(&self, key: &str) -> Option<f64> {
            let index = self.model.index_of(key)?;
            Some(self.list_top + self.model.top(index))
        }

        fn element_top(&self, el: ElementId) -> Option<f64> {
            if el == self.scroller_id {
                return Some(self.view_top);
            }
            let key = self.id_rows.get(&el)?;
            let index = self.model.index_of(key)?;
            Some(self.list_top + self.model.top(index) - self.scroll_top + self.view_top)
        }
    }

    struct SharedMock(Rc<RefCell<MockAdapter>>);

    impl ScrollAdapter for SharedMock {
        fn scroller(&self) -> ElementId {
            self.0.borrow().scroller_id
        }
        fn model(&self) -> &LayoutModel {
            panic!("use model_mut-free helper")
        }
        fn model_mut(&mut self) -> &mut LayoutModel {
            panic!("use model_mut-free helper")
        }
        fn resolve_anchor(&self, path: &AnchorPath) -> Option<ElementId> {
            let adapter = self.0.borrow();
            if path.block.is_some() || path.child.is_some() {
                return None;
            }
            let id = *adapter.row_ids.get(&path.row)?;
            adapter.connected.contains(&id).then_some(id)
        }
        fn pick_anchor(&self, view_top: f64, _options: PickOptions) -> Option<AnchorCandidate> {
            let adapter = self.0.borrow();
            let len = adapter.model.len();
            let mut below = None;
            for index in 0..len {
                let key = adapter.model.key_at(index)?.to_string();
                let id = *adapter.row_ids.get(&key)?;
                if !adapter.connected.contains(&id) {
                    continue;
                }
                let top = adapter.list_top + adapter.model.top(index)
                    - adapter.scroll_top
                    + adapter.view_top;
                let height = adapter.model.height(index);
                if top <= view_top && view_top < top + height {
                    let offset = top - view_top;
                    return Some(AnchorCandidate {
                        path: AnchorPath {
                            row: key,
                            block: None,
                            child: None,
                        },
                        el: id,
                        offset,
                        row_offset: Some(offset),
                    });
                }
                if height > 0.0 && top > view_top {
                    below = Some((key, id, top));
                    break;
                }
            }
            let (key, id, top) = below?;
            let offset = top - view_top;
            Some(AnchorCandidate {
                path: AnchorPath {
                    row: key,
                    block: None,
                    child: None,
                },
                el: id,
                offset,
                row_offset: Some(offset),
            })
        }
        fn path_of(&self, el: ElementId) -> Option<AnchorPath> {
            let adapter = self.0.borrow();
            let key = adapter.id_rows.get(&el)?;
            adapter.connected.contains(&el).then(|| AnchorPath {
                row: key.clone(),
                block: None,
                child: None,
            })
        }
        fn row_top(&self, key: &str) -> Option<f64> {
            self.0.borrow().row_top_doc(key)
        }
        fn apply_layout(&mut self, layout: TranscriptLayout) {
            self.0.borrow_mut().dock_height = layout.dockHeight;
        }
        fn scroll_top(&self) -> f64 {
            self.0.borrow().scroll_top
        }
        fn set_scroll_top(&mut self, top: f64) {
            let mut adapter = self.0.borrow_mut();
            let max = adapter.max_top();
            adapter.scroll_top = top.max(0.0).min(max);
        }
        fn scroll_height(&self) -> f64 {
            let adapter = self.0.borrow();
            adapter.model.total() + adapter.dock_height
        }
        fn client_height(&self) -> f64 {
            self.0.borrow().client_height
        }
        fn view_top(&self) -> f64 {
            self.0.borrow().view_top
        }
        fn element_top(&self, el: ElementId) -> f64 {
            self.0.borrow().element_top(el).unwrap_or(0.0)
        }
        fn element_height(&self, el: ElementId) -> f64 {
            let adapter = self.0.borrow();
            adapter
                .id_rows
                .get(&el)
                .and_then(|key| adapter.model.index_of(key))
                .map(|index| adapter.model.height(index))
                .unwrap_or(0.0)
        }
        fn is_connected(&self, el: ElementId) -> bool {
            self.0.borrow().connected.contains(&el)
        }
        fn contains(&self, el: ElementId) -> bool {
            self.0.borrow().connected.contains(&el)
        }
        fn closest_row(&self, el: ElementId) -> Option<ElementId> {
            Some(el)
        }
        fn resolved_exactly(&self, _el: ElementId, _path: &AnchorPath) -> bool {
            true
        }
        fn take_mutation_records(&mut self) -> usize {
            let mut adapter = self.0.borrow_mut();
            let count = adapter.pending_mutations;
            adapter.pending_mutations = 0;
            count
        }
    }

    // The mock keeps geometry coordinates and owns the layout model used by
    // the controller; tests keep both models in sync through `sync_row`.
    struct OwnedMock {
        inner: Rc<RefCell<MockAdapter>>,
        model: LayoutModel,
    }

    impl ScrollAdapter for OwnedMock {
        fn scroller(&self) -> ElementId { self.inner.borrow().scroller_id }
        fn model(&self) -> &LayoutModel {
            &self.model
        }
        fn model_mut(&mut self) -> &mut LayoutModel {
            &mut self.model
        }
        fn resolve_anchor(&self, path: &AnchorPath) -> Option<ElementId> {
            let adapter = self.inner.borrow();
            if path.block.is_some() || path.child.is_some() { return None; }
            let id = *adapter.row_ids.get(&path.row)?;
            adapter.connected.contains(&id).then_some(id)
        }
        fn pick_anchor(&self, view_top: f64, _options: PickOptions) -> Option<AnchorCandidate> {
            let adapter = self.inner.borrow();
            let len = adapter.model.len();
            let mut below = None;
            for index in 0..len {
                let key = adapter.model.key_at(index)?.to_string();
                let id = *adapter.row_ids.get(&key)?;
                if !adapter.connected.contains(&id) { continue; }
                let top = adapter.list_top + adapter.model.top(index)
                    - adapter.scroll_top
                    + adapter.view_top;
                let height = adapter.model.height(index);
                if top <= view_top && view_top < top + height {
                    let offset = top - view_top;
                    return Some(AnchorCandidate { path: AnchorPath { row: key, block: None, child: None }, el: id, offset, row_offset: Some(offset) });
                }
                if height > 0.0 && top > view_top { below = Some((key, id, top)); break; }
            }
            let (key, id, top) = below?;
            let offset = top - view_top;
            Some(AnchorCandidate { path: AnchorPath { row: key, block: None, child: None }, el: id, offset, row_offset: Some(offset) })
        }
        fn path_of(&self, el: ElementId) -> Option<AnchorPath> {
            let adapter = self.inner.borrow();
            let key = adapter.id_rows.get(&el)?;
            adapter.connected.contains(&el).then(|| AnchorPath { row: key.clone(), block: None, child: None })
        }
        fn row_top(&self, key: &str) -> Option<f64> { self.inner.borrow().row_top_doc(key) }
        fn apply_layout(&mut self, layout: TranscriptLayout) { self.inner.borrow_mut().dock_height = layout.dockHeight; }
        fn scroll_top(&self) -> f64 { self.inner.borrow().scroll_top }
        fn set_scroll_top(&mut self, top: f64) {
            let mut adapter = self.inner.borrow_mut();
            let max = adapter.max_top();
            adapter.scroll_top = top.max(0.0).min(max);
        }
        fn scroll_height(&self) -> f64 {
            let adapter = self.inner.borrow();
            self.model.total() + adapter.dock_height
        }
        fn client_height(&self) -> f64 { self.inner.borrow().client_height }
        fn view_top(&self) -> f64 { self.inner.borrow().view_top }
        fn element_top(&self, el: ElementId) -> f64 {
            if el == self.inner.borrow().scroller_id { return self.inner.borrow().view_top; }
            let adapter = self.inner.borrow();
            let Some(key) = adapter.id_rows.get(&el) else { return 0.0; };
            let Some(index) = self.model.index_of(key) else { return 0.0; };
            adapter.list_top + self.model.top(index) - adapter.scroll_top + adapter.view_top
        }
        fn element_height(&self, el: ElementId) -> f64 {
            let adapter = self.inner.borrow();
            adapter.id_rows.get(&el).and_then(|key| self.model.index_of(key)).map(|index| self.model.height(index)).unwrap_or(0.0)
        }
        fn is_connected(&self, el: ElementId) -> bool { self.inner.borrow().connected.contains(&el) }
        fn contains(&self, el: ElementId) -> bool { self.inner.borrow().connected.contains(&el) }
        fn closest_row(&self, el: ElementId) -> Option<ElementId> { Some(el) }
        fn resolved_exactly(&self, _el: ElementId, _path: &AnchorPath) -> bool { true }
        fn take_mutation_records(&mut self) -> usize {
            let mut adapter = self.inner.borrow_mut();
            let count = adapter.pending_mutations;
            adapter.pending_mutations = 0;
            count
        }
    }

    struct TestHarness {
        mock: Rc<RefCell<MockAdapter>>,
        controller: ScrollController,
        writes: Rc<RefCell<Vec<(f64, ScrollWriteReason)>>>,
    }

    fn harness(rows: &[(&str, f64)], viewport: f64) -> TestHarness {
        let mut adapter = MockAdapter::new(rows);
        adapter.client_height = viewport;
        let mock = Rc::new(RefCell::new(adapter));
        let mut model = LayoutModel::new(LayoutModelOptions::new("holder"));
        let initial_rows: Vec<LayoutRow> = rows
            .iter()
            .map(|(key, h)| LayoutRow {
                key: key.to_string(),
                estimate: *h,
                kind: Some("row".into()),
                rev: None,
            })
            .collect();
        model.set_rows(&initial_rows);
        for (key, h) in rows {
            model.measure(key, *h);
        }
        let writes = Rc::new(RefCell::new(Vec::new()));
        let writes_slot = writes.clone();
        let options = ScrollOptions {
            onWrite: Some(Box::new(move |top, reason| {
                writes_slot.borrow_mut().push((top, reason))
            })),
            ..Default::default()
        };
        let owned = OwnedMock {
            inner: mock.clone(),
            model,
        };
        let mut controller = ScrollController::new(Box::new(owned), options);
        for (key, _) in rows {
            let id = mock.borrow().row_id(key);
            controller.observe_row(key, Some(id));
        }
        TestHarness {
            mock,
            controller,
            writes,
        }
    }

    fn row_entry(h: &TestHarness, key: &str, height: f64) -> ResizeEntryLike {
        h.mock.borrow().entry_for(key, height)
    }

    fn resize_row(h: &mut TestHarness, key: &str, height: f64) {
        h.mock.borrow_mut().set_row_height(key, height);
        let entry = row_entry(h, key, height);
        h.controller.on_resize(&[entry]);
    }

    #[core::prelude::v1::test]
    fn follows_and_keeps_bottom_across_resize() {
        let mut h = harness(&[("r0", 100.0), ("r1", 100.0), ("r2", 100.0)], 200.0);
        h.controller.set_now(0.0);
        h.controller.on_resize(&[]);
        assert!(h.controller.state().following);
        assert_eq!(h.controller.state().mode.kind(), "follow");
        let max = h.max_top();
        assert_eq!(h.mock.borrow().scroll_top, max);
        resize_row(&mut h, "r2", 160.0);
        h.controller.sync();
        assert_eq!(h.controller.state().mode.kind(), "follow");
        assert_eq!(h.writes.borrow().last().unwrap().1, ScrollWriteReason::Resize);
    }

    impl TestHarness {
        fn max_top(&self) -> f64 {
            let adapter = self.mock.borrow();
            adapter.max_top()
        }
    }

    #[core::prelude::v1::test]
    fn navigates_centered_and_animated() {
        let mut h = harness(&[("r0", 100.0), ("r1", 100.0), ("r2", 100.0), ("r3", 100.0)], 200.0);
        let handle = h.controller.navigate(
            AnchorPath { row: "r2".into(), block: None, child: None },
            NavigateOptions { align: Some(ScrollAlign::Center), ..Default::default() },
        );
        assert!(handle.is_settled());
        let top = h.mock.borrow().row_top_doc("r2").unwrap();
        assert_eq!(h.mock.borrow().scroll_top, top - 50.0);
        match &h.controller.state().mode {
            ScrollMode::Anchored { anchor, offset, .. } => {
                assert_eq!(anchor.row, "r2");
                assert_eq!(*offset, 50.0);
            }
            other => panic!("unexpected mode {other:?}"),
        }

        let mut h = harness(&[("r0", 100.0), ("r1", 100.0), ("r2", 100.0), ("r3", 100.0)], 200.0);
        h.controller.set_now(0.0);
        let handle = h.controller.navigate(
            AnchorPath { row: "r2".into(), block: None, child: None },
            NavigateOptions { smooth: true, ..Default::default() },
        );
        assert!(!handle.is_settled());
        assert_eq!(h.controller.state().mode.kind(), "navigating");
        h.controller.next_frame(120.0);
        assert!(h.mock.borrow().scroll_top > 0.0);
        assert!(!handle.is_settled());
        h.controller.next_frame(240.0);
        assert!(handle.is_settled());
        assert_eq!(h.controller.state().mode.kind(), "anchored");
        assert_eq!(h.mock.borrow().scroll_top, 200.0);
    }

    #[core::prelude::v1::test]
    fn user_scroll_leaves_follow_and_reaches_threshold() {
        let mut h = harness(&[("r0", 100.0), ("r1", 100.0), ("r2", 100.0), ("r3", 100.0)], 200.0);
        h.controller.on_resize(&[]);
        let max = h.max_top();
        h.mock.borrow_mut().scroll_top = max - 100.0;
        h.controller.on_scroll();
        assert_eq!(h.controller.state().mode.kind(), "anchored");
        assert!(!h.controller.state().following);
        h.mock.borrow_mut().scroll_top = max - 20.0;
        h.controller.on_scroll();
        assert!(h.controller.state().following);
        assert_eq!(h.controller.state().mode.kind(), "follow");
    }

    #[core::prelude::v1::test]
    fn drag_defers_correction_and_writes_on_release() {
        let mut h = harness(&[("r0", 100.0), ("r1", 100.0), ("r2", 100.0), ("r3", 100.0)], 200.0);
        h.controller.on_resize(&[]);
        h.controller.on_input(ScrollIntent::DragStart);
        assert_eq!(h.controller.state().mode.kind(), "anchored");
        h.mock.borrow_mut().scroll_top = 100.0;
        h.controller.on_scroll();
        let writes = h.writes.borrow().len();
        resize_row(&mut h, "r0", 160.0);
        assert_eq!(h.writes.borrow().len(), writes);
        h.controller.on_input(ScrollIntent::DragEnd);
        assert_eq!(h.writes.borrow().last().unwrap().1, ScrollWriteReason::DragEnd);
    }

    #[core::prelude::v1::test]
    fn touch_waits_for_scroll_end() {
        let mut h = harness(&[("r0", 100.0), ("r1", 100.0), ("r2", 100.0), ("r3", 100.0)], 200.0);
        h.controller.on_resize(&[]);
        h.controller.on_input(ScrollIntent::TouchStart);
        h.controller.on_input(ScrollIntent::Scroll { source: ScrollInputSource::Touch, direction: 0 });
        h.mock.borrow_mut().scroll_top = 100.0;
        h.controller.on_scroll();
        let writes = h.writes.borrow().len();
        resize_row(&mut h, "r0", 150.0);
        assert_eq!(h.writes.borrow().len(), writes);
        h.controller.on_input(ScrollIntent::TouchEnd);
        h.controller.on_scroll();
        assert_eq!(h.writes.borrow().len(), writes);
        h.controller.on_input(ScrollIntent::ScrollEnd);
        assert_eq!(h.writes.borrow().last().unwrap().1, ScrollWriteReason::ScrollEnd);
    }

    #[core::prelude::v1::test]
    fn hold_keeps_row_still_then_releases() {
        let mut h = harness(&[("r0", 100.0), ("r1", 100.0), ("r2", 100.0), ("r3", 100.0)], 200.0);
        h.controller.on_resize(&[]);
        h.mock.borrow_mut().scroll_top = 100.0;
        h.controller.on_scroll();
        let el = h.mock.borrow().row_id("r2");
        h.controller.set_now(0.0);
        h.controller.hold(el, Some(200.0));
        assert_eq!(h.controller.state().mode.kind(), "anchored");
        let visual = h.mock.borrow().element_top(el).unwrap()
            - h.mock.borrow().view_top;
        resize_row(&mut h, "r1", 140.0);
        let after = h.mock.borrow().element_top(el).unwrap()
            - h.mock.borrow().view_top;
        assert_eq!(after, visual);
        h.controller.set_now(250.0);
        h.controller.next_frame(250.0);
        assert!(!h.controller.has_pending_frames());
    }

    #[core::prelude::v1::test]
    fn snapshot_restore_and_dock_layout() {
        let mut h = harness(&[("r0", 100.0), ("r1", 100.0), ("r2", 100.0), ("r3", 100.0)], 200.0);
        h.controller.on_resize(&[]);
        let dock_el = 50;
        h.mock.borrow_mut().connected.insert(dock_el);
        h.controller.observe_aux("dock".into(), Some(dock_el), None);
        let dock_entry = ResizeEntryLike {
            target: dock_el,
            borderBoxSize: vec![ResizeBoxSize { blockSize: 80.0, inlineSize: 800.0 }],
            contentBoxSize: vec![ResizeBoxSize { blockSize: 80.0, inlineSize: 800.0 }],
            contentRect: ResizeRect { width: 800.0, height: 80.0 },
        };
        h.controller.on_resize(&[dock_entry]);
        assert_eq!(h.mock.borrow().dock_height, 80.0);
        h.mock.borrow_mut().scroll_top = 100.0;
        h.controller.on_scroll();
        let snapshot = h.controller.snapshot();
        h.controller.follow(None);
        h.controller.restore(Some(snapshot), None);
        assert_eq!(h.controller.state().mode.kind(), "anchored");
    }
}
