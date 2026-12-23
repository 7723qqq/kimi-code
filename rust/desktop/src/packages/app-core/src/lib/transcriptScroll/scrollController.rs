//! Port of `packages/app-core/src/lib/transcriptScroll/scrollController.ts` (814 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavigateOptions {
    pub align: ScrollAlign,
    pub smooth: bool,
    pub shift: f64,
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
pub struct ScrollAdapter {
    pub scroller: Value,
    pub model: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollState {
    pub mode: ScrollMode,
    pub following: bool,
    pub showJump: bool,
    pub activeRowKey: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResizeBoxSize {
    pub blockSize: f64,
    pub inlineSize: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResizeEntryLike {
    pub target: Value,
    pub borderBoxSize: Vec<ResizeBoxSize>,
    pub contentBoxSize: Vec<ResizeBoxSize>,
    pub contentRect: Value,
}
pub type ResizeObserverLike = Value;
pub type MutationObserverLike = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollOptions {
    pub followThreshold: f64,
    pub animationMs: f64,
    pub createResizeObserver: Value,
    pub createMutationObserver: Value,
    pub requestFrame: Value,
    pub cancelFrame: Value,
    pub now: Value,
    pub reducedMotion: Value,
    pub fontScale: Value,
    pub supportsScrollEnd: bool,
    pub onWrite: Value,
    pub onChange: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollController {
    pub state: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DomScrollAdapterOptions {
    pub scroller: Value,
    pub model: Value,
    pub list: Value,
    pub applyLayout: Value,
}
pub type ScrollAlign = String;
pub const SCROLL_ALIGN_VALUES: &[&str] = &["start", "center"];
pub type ScrollMode = Value;
pub type AuxKind = String;
pub const AUX_KIND_VALUES: &[&str] = &["tail", "dock", "content"];
pub type ScrollSnapshot = Value;
pub type ScrollWriteReason = Value;
pub type Target = Value;
pub type Animation = Value;
pub const FOLLOW_THRESHOLD: i64 = 24;
pub const SCROLL_ANIMATION_MS: i64 = 240;
pub const HOLD_MS: i64 = 200;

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
        // view_top - list_top = 35 -> index 1 ("b"), offset = 100 + 10 - 135 = -25
        let picked = pick_anchor(Some(candidate("a", 5.0)), 135.0, Some(100.0), &model, Some(9)).unwrap();
        assert_eq!(picked.path.row, "b");
        assert_eq!(picked.offset, -25.0);
        assert_eq!(picked.row_offset, Some(-25.0));
        // Outside the list range keeps the candidate.
        let outside = Some(candidate("a", 5.0));
        assert_eq!(pick_anchor(outside.clone(), 500.0, Some(100.0), &model, Some(9)), outside);
        // Same row keeps the candidate.
        let same = Some(candidate("b", 5.0));
        assert_eq!(pick_anchor(same.clone(), 135.0, Some(100.0), &model, Some(9)), same);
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
