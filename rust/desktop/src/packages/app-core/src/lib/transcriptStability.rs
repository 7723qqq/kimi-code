//! Port of `packages/app-core/src/lib/transcriptStability.ts` (335 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::rc::Rc;

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-core/src/lib/transcriptStability.ts";
pub const TS_LINES: usize = 335;

pub const TS_FUNCTIONS: &[&str] = &["describeStabilityTarget", "createStabilityProbe"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("StabilityReport", "interface"),
    ("StabilityScheduler", "interface"),
    ("StabilityProbeOptions", "interface"),
    ("StabilityProbe", "interface"),
    ("StabilityEvent", "type"),
    ("ScrollMethod", "type"),
    ("LayoutShiftEntry", "type"),
    ("describeStabilityTarget", "function"),
    ("createStabilityProbe", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StabilityReport {
    pub frames: f64,
    pub samples: f64,
    pub shifts: f64,
    pub maxShiftPx: f64,
    pub followLags: f64,
    pub blankFrames: f64,
    pub roLoops: f64,
    pub writes: f64,
    pub maxWritesPerFrame: f64,
    pub multiWriteFrames: f64,
    pub layoutShift: f64,
    pub longTasks: f64,
    pub longTaskMs: f64,
    pub frameP50Ms: f64,
    pub frameP95Ms: f64,
    pub frameMaxMs: f64,
}
pub type StabilityElementId = usize;
pub type StabilityScheduler = Value;
pub struct StabilityProbeOptions {
    pub placeholderSelector: String,
    pub inputQuietMs: f64,
    pub scrollChainMs: f64,
    pub tolerancePx: f64,
    pub readingLine: f64,
    pub onEvent: Option<Box<dyn FnMut(StabilityEvent)>>,
    pub scheduler: StabilityScheduler,
}

impl Default for StabilityProbeOptions {
    fn default() -> Self {
        Self {
            placeholderSelector: String::new(),
            inputQuietMs: 150.0,
            scrollChainMs: 50.0,
            tolerancePx: 1.0,
            readingLine: 0.25,
            onEvent: None,
            scheduler: Value::Null,
        }
    }
}

impl std::fmt::Debug for StabilityProbeOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StabilityProbeOptions")
            .field("placeholderSelector", &self.placeholderSelector)
            .field("inputQuietMs", &self.inputQuietMs)
            .field("scrollChainMs", &self.scrollChainMs)
            .field("tolerancePx", &self.tolerancePx)
            .field("readingLine", &self.readingLine)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StabilityRect {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
    pub width: f64,
    pub height: f64,
}

pub trait StabilityDom {
    fn is_connected(&self, el: StabilityElementId) -> bool;
    fn tag_name(&self, el: StabilityElementId) -> String;
    fn class_names(&self, el: StabilityElementId) -> Vec<String>;
    fn closest_turn_id(&self, el: StabilityElementId) -> Option<String>;
    fn has_attribute(&self, el: StabilityElementId, name: &str) -> bool;
    fn contains(&self, root: StabilityElementId, el: StabilityElementId) -> bool;
    fn closest_selector(&self, el: StabilityElementId, selector: &str) -> Option<StabilityElementId>;
    fn query_selector_all(&self, root: StabilityElementId, selector: &str) -> Vec<StabilityElementId>;
    fn element_from_point(&self, x: f64, y: f64) -> Option<StabilityElementId>;
    fn parent_element(&self, el: StabilityElementId) -> Option<StabilityElementId>;
    fn rect(&self, el: StabilityElementId) -> StabilityRect;
    fn scroll_top(&self, el: StabilityElementId) -> f64;
    fn set_scroll_top(&mut self, el: StabilityElementId, value: f64);
    fn scroll_height(&self, el: StabilityElementId) -> f64;
    fn client_height(&self, el: StabilityElementId) -> f64;
}

#[derive(Clone, Debug, Default)]
pub struct EmptyStabilityDom;

impl StabilityDom for EmptyStabilityDom {
    fn is_connected(&self, _el: StabilityElementId) -> bool { false }
    fn tag_name(&self, _el: StabilityElementId) -> String { String::new() }
    fn class_names(&self, _el: StabilityElementId) -> Vec<String> { Vec::new() }
    fn closest_turn_id(&self, _el: StabilityElementId) -> Option<String> { None }
    fn has_attribute(&self, _el: StabilityElementId, _name: &str) -> bool { false }
    fn contains(&self, _root: StabilityElementId, _el: StabilityElementId) -> bool { false }
    fn closest_selector(&self, _el: StabilityElementId, _selector: &str) -> Option<StabilityElementId> { None }
    fn query_selector_all(&self, _root: StabilityElementId, _selector: &str) -> Vec<StabilityElementId> { Vec::new() }
    fn element_from_point(&self, _x: f64, _y: f64) -> Option<StabilityElementId> { None }
    fn parent_element(&self, _el: StabilityElementId) -> Option<StabilityElementId> { None }
    fn rect(&self, _el: StabilityElementId) -> StabilityRect {
        StabilityRect { top: 0.0, bottom: 0.0, left: 0.0, right: 0.0, width: 0.0, height: 0.0 }
    }
    fn scroll_top(&self, _el: StabilityElementId) -> f64 { 0.0 }
    fn set_scroll_top(&mut self, _el: StabilityElementId, _value: f64) {}
    fn scroll_height(&self, _el: StabilityElementId) -> f64 { 0.0 }
    fn client_height(&self, _el: StabilityElementId) -> f64 { 0.0 }
}

pub type StabilityEvent = Value;
pub type ScrollMethod = Value;
pub type LayoutShiftEntry = Value;

pub const INPUT_EVENTS: &[&str] = &["wheel", "keydown", "pointerdown", "touchstart", "touchmove"];
pub const FRAME_SAMPLE_CAP: usize = 5000;

/// `percentile`: index `floor(len * fraction)` clamped to the last element.
pub fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() as f64 * fraction).floor() as usize).min(sorted.len() - 1);
    sorted[index]
}

/// Fixed-capacity ring of frame durations (`frameTimes` + `frameCursor`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameSamples {
    samples: Vec<f64>,
    cursor: usize,
}

impl FrameSamples {
    pub fn push(&mut self, value: f64) {
        if self.samples.len() < FRAME_SAMPLE_CAP {
            self.samples.push(value);
        } else {
            self.samples[self.cursor] = value;
        }
        self.cursor = (self.cursor + 1) % FRAME_SAMPLE_CAP;
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn sorted(&self) -> Vec<f64> {
        let mut sorted = self.samples.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        sorted
    }

    pub fn p50(&self) -> f64 {
        percentile(&self.sorted(), 0.5)
    }

    pub fn p95(&self) -> f64 {
        percentile(&self.sorted(), 0.95)
    }

    pub fn max(&self) -> f64 {
        self.sorted().last().copied().unwrap_or(0.0)
    }
}

/// The per-sample classification in `sample()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StabilityVerdict {
    Shift,
    FollowLag,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PreviousSample {
    pub at_bottom: bool,
    pub target_top: f64,
    pub row_top: f64,
    pub tracked_is_target: bool,
}

/// `sample()` classification: a tracked element that moved past the tolerance
/// is a shift (when at the bottom only if the view also left the bottom), and
/// a still-bottom view with a gap is a follow lag.
pub fn classify_sample(
    previous: &PreviousSample,
    quiet: bool,
    has_tracked: bool,
    delta: f64,
    gap: f64,
    tolerance: f64,
) -> StabilityVerdict {
    if !quiet || !has_tracked {
        return StabilityVerdict::None;
    }
    let moved = delta.abs() > tolerance;
    let left_bottom = gap > tolerance;
    if if previous.at_bottom { moved && left_bottom } else { moved } {
        return StabilityVerdict::Shift;
    }
    if previous.at_bottom && left_bottom {
        return StabilityVerdict::FollowLag;
    }
    StabilityVerdict::None
}

/// `quiet`: no pointer held and both the input and motion windows expired.
pub fn is_quiet(pointer_held: bool, now: f64, last_input: f64, last_motion: f64, input_quiet_ms: f64, scroll_chain_ms: f64) -> bool {
    !pointer_held && now - last_input > input_quiet_ms && now - last_motion > scroll_chain_ms
}

/// `onScroll`: a scroll within a window extends the motion chain.
pub fn extend_motion_chain(now: f64, last_input: f64, last_motion: f64, input_quiet_ms: f64, scroll_chain_ms: f64) -> bool {
    now - last_input <= input_quiet_ms || now - last_motion <= scroll_chain_ms
}

/// `checkBlank`: the first placeholder with more than `tolerance` visible px wins.
pub fn blank_height(placeholder_boxes: &[(f64, f64)], viewport_top: f64, viewport_bottom: f64, tolerance: f64) -> Option<f64> {
    for (box_top, box_bottom) in placeholder_boxes {
        let visible = box_bottom.min(viewport_bottom) - box_top.max(viewport_top);
        if visible > tolerance {
            return Some(visible.round());
        }
    }
    None
}

/// `tick` bookkeeping: multi-write frames, max writes, then reset.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameWriteStats {
    pub maxWritesPerFrame: f64,
    pub multiWriteFrames: f64,
}

impl FrameWriteStats {
    pub fn finish_frame(&mut self, writes_this_frame: f64) -> bool {
        let mut multi = false;
        if writes_this_frame > 1.0 {
            self.multiWriteFrames += 1.0;
            multi = true;
        }
        self.maxWritesPerFrame = self.maxWritesPerFrame.max(writes_this_frame);
        multi
    }
}

#[cfg(test)]
mod stability_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_percentiles() {
        assert_eq!(percentile(&[], 0.5), 0.0);
        let values = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(percentile(&values, 0.5), 3.0);
        assert_eq!(percentile(&values, 0.95), 4.0);
        assert_eq!(percentile(&[7.0], 0.9), 7.0);
    }

    #[core::prelude::v1::test]
    fn frame_samples_ring_reports_stats() {
        let mut samples = FrameSamples::default();
        assert!(samples.is_empty());
        assert_eq!(samples.max(), 0.0);
        for value in [16.0, 8.0, 33.0] {
            samples.push(value);
        }
        assert_eq!(samples.len(), 3);
        assert_eq!(samples.sorted(), vec![8.0, 16.0, 33.0]);
        assert_eq!(samples.p50(), 16.0);
        assert_eq!(samples.max(), 33.0);
    }

    #[core::prelude::v1::test]
    fn classifies_shifts_followLags_and_quiet_windows() {
        let bottom = PreviousSample { at_bottom: true, ..Default::default() };
        let reading = PreviousSample { at_bottom: false, ..Default::default() };
        // Not quiet: nothing is classified.
        assert_eq!(classify_sample(&bottom, false, true, 10.0, 100.0, 1.0), StabilityVerdict::None);
        // At the bottom, a shift needs both movement and a gap.
        assert_eq!(classify_sample(&bottom, true, true, 10.0, 100.0, 1.0), StabilityVerdict::Shift);
        assert_eq!(classify_sample(&bottom, true, true, 10.0, 0.5, 1.0), StabilityVerdict::None);
        assert_eq!(classify_sample(&bottom, true, true, 0.5, 5.0, 1.0), StabilityVerdict::FollowLag);
        assert_eq!(classify_sample(&bottom, true, true, 0.5, 0.5, 1.0), StabilityVerdict::None);
        // Reading position: any movement counts.
        assert_eq!(classify_sample(&reading, true, true, 5.0, 0.0, 1.0), StabilityVerdict::Shift);
        assert_eq!(classify_sample(&reading, true, true, 0.5, 100.0, 1.0), StabilityVerdict::None);
        // No tracked element.
        assert_eq!(classify_sample(&bottom, true, false, 10.0, 100.0, 1.0), StabilityVerdict::None);

        assert!(is_quiet(false, 1000.0, 500.0, 500.0, 150.0, 50.0));
        assert!(!is_quiet(true, 1000.0, 500.0, 500.0, 150.0, 50.0));
        assert!(!is_quiet(false, 1000.0, 900.0, 500.0, 150.0, 50.0));
        assert!(!is_quiet(false, 1000.0, 500.0, 980.0, 150.0, 50.0));
        assert!(extend_motion_chain(1000.0, 900.0, 0.0, 150.0, 50.0));
        assert!(extend_motion_chain(1000.0, 0.0, 980.0, 150.0, 50.0));
        assert!(!extend_motion_chain(1000.0, 0.0, 0.0, 150.0, 50.0));
    }

    #[core::prelude::v1::test]
    fn measures_blank_height_and_frame_writes() {
        assert_eq!(blank_height(&[], 0.0, 100.0, 1.0), None);
        assert_eq!(blank_height(&[(-10.0, 30.0), (90.0, 150.0)], 0.0, 100.0, 1.0), Some(30.0));
        assert_eq!(blank_height(&[(0.5, 1.0)], 0.0, 100.0, 1.0), None);
        let mut stats = FrameWriteStats::default();
        assert!(!stats.finish_frame(1.0));
        assert!(stats.finish_frame(3.0));
        assert_eq!(stats.maxWritesPerFrame, 3.0);
        assert_eq!(stats.multiWriteFrames, 1.0);
        assert!(!stats.finish_frame(0.0));
    }
}

fn empty_report() -> StabilityReport {
    StabilityReport::default()
}

fn json_number(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

pub fn describe_stability_target(
    element: StabilityElementId,
    host: &dyn StabilityDom,
) -> String {
    let classes: String = host
        .class_names(element)
        .into_iter()
        .take(2)
        .map(|name| format!(".{name}"))
        .collect();
    let turn = host.closest_turn_id(element);
    let turn_part = turn
        .filter(|turn| !turn.is_empty())
        .map(|turn| format!(" turn={turn}"))
        .unwrap_or_default();
    format!("{}{}{}", host.tag_name(element).to_lowercase(), classes, turn_part)
}

pub fn describeStabilityTarget(
    element: StabilityElementId,
    host: &dyn StabilityDom,
) -> String {
    describe_stability_target(element, host)
}

#[derive(Clone, Debug)]
struct ProbePrevious {
    at_bottom: bool,
    target: Option<StabilityElementId>,
    target_top: f64,
    row: Option<StabilityElementId>,
    row_top: f64,
}

pub struct StabilityProbe {
    host: Rc<RefCell<dyn StabilityDom>>,
    scroller: StabilityElementId,
    options: StabilityProbeOptions,
    report: StabilityReport,
    samples: FrameSamples,
    last_frame_time: f64,
    writes_this_frame: f64,
    last_input: f64,
    last_motion: f64,
    pointer_held: bool,
    previous: Option<ProbePrevious>,
    stopped: bool,
    now_ms: f64,
}

pub fn is_container(host: &dyn StabilityDom, element: StabilityElementId) -> bool {
    !host.has_attribute(element, "data-turn-id")
        && !host
            .query_selector_all(element, "[data-turn-id]")
            .is_empty()
}

pub fn count_write(before: f64, after: f64, writes: &mut f64, writes_this_frame: &mut f64) -> bool {
    if after == before {
        return false;
    }
    *writes += 1.0;
    *writes_this_frame += 1.0;
    true
}

pub fn browser_scheduler() -> &'static str {
    "requestAnimationFrame"
}

pub fn wrap_scroll<F>(before: f64, after: f64, writes: &mut f64, writes_this_frame: &mut f64, f: F)
where
    F: FnOnce(),
{
    f();
    let _ = count_write(before, after, writes, writes_this_frame);
}

pub fn tick(probe: &mut StabilityProbe, time_ms: f64) {
    probe.step_frame(time_ms);
}

pub fn create_stability_probe(
    scroller: StabilityElementId,
    options: StabilityProbeOptions,
    host: Rc<RefCell<dyn StabilityDom>>,
) -> StabilityProbe {
    StabilityProbe {
        host,
        scroller,
        options,
        report: empty_report(),
        samples: FrameSamples::default(),
        last_frame_time: 0.0,
        writes_this_frame: 0.0,
        last_input: f64::NEG_INFINITY,
        last_motion: f64::NEG_INFINITY,
        pointer_held: false,
        previous: None,
        stopped: false,
        now_ms: 0.0,
    }
}

pub fn createStabilityProbe(
    scroller: StabilityElementId,
    options: StabilityProbeOptions,
    host: Rc<RefCell<dyn StabilityDom>>,
) -> StabilityProbe {
    create_stability_probe(scroller, options, host)
}

impl StabilityProbe {
    pub fn set_now(&mut self, now_ms: f64) {
        self.now_ms = now_ms;
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    fn emit(&mut self, event: Value) {
        if let Some(callback) = self.options.onEvent.as_mut() {
            callback(event);
        }
    }

    pub fn mark_input(&mut self) {
        self.last_input = self.now_ms;
        self.last_motion = self.now_ms;
    }

    pub fn on_pointer_down(&mut self) {
        self.pointer_held = true;
        self.mark_input();
    }

    pub fn on_pointer_up(&mut self) {
        self.pointer_held = false;
        self.mark_input();
    }

    pub fn on_blur(&mut self) {
        self.on_pointer_up();
    }

    pub fn on_scroll(&mut self) {
        let now = self.now_ms;
        if now - self.last_input <= self.options.inputQuietMs
            || now - self.last_motion <= self.options.scrollChainMs
        {
            self.last_motion = now;
        }
    }

    pub fn on_error(&mut self, message: &str) {
        if !message.contains("ResizeObserver loop") {
            return;
        }
        self.report.roLoops += 1.0;
        self.emit(json!({ "kind": "ro-loop" }));
    }

    pub fn on_layoutShift(&mut self, value: f64, had_recent_input: bool) {
        if !had_recent_input {
            self.report.layoutShift += value;
        }
    }

    pub fn on_long_task(&mut self, duration_ms: f64) {
        self.report.longTasks += 1.0;
        self.report.longTaskMs += duration_ms;
    }

    pub fn note_scroll_write(&mut self, before: f64) {
        let after = self.host.borrow().scroll_top(self.scroller);
        if after == before {
            return;
        }
        self.report.writes += 1.0;
        self.writes_this_frame += 1.0;
    }

    pub fn set_scroll_top(&mut self, value: f64) {
        let before = self.host.borrow().scroll_top(self.scroller);
        self.host.borrow_mut().set_scroll_top(self.scroller, value);
        self.note_scroll_write(before);
    }

    fn check_blank(&mut self, rect: StabilityRect, client_height: f64) {
        if self.options.placeholderSelector.is_empty() {
            return;
        }
        let selector = self.options.placeholderSelector.clone();
        let top = rect.top;
        let bottom = rect.top + client_height;
        let visible = {
            let host = self.host.borrow();
            let placeholders = host.query_selector_all(self.scroller, &selector);
            let mut found = None;
            for placeholder in placeholders {
                let box_rect = host.rect(placeholder);
                let visible = box_rect.bottom.min(bottom) - box_rect.top.max(top);
                if visible > self.options.tolerancePx {
                    found = Some(visible);
                    break;
                }
            }
            found
        };
        if let Some(visible) = visible {
            self.report.blankFrames += 1.0;
            self.emit(json!({
                "kind": "blank",
                "height": json_number(js_round(visible)),
            }));
        }
    }

    fn pick_target(
        &self,
        rect: StabilityRect,
        client_height: f64,
    ) -> Option<StabilityElementId> {
        let host = self.host.borrow();
        let y = rect.top + client_height * self.options.readingLine;
        for fraction in [0.5, 0.25, 0.75] {
            let mut element = host.element_from_point(rect.left + rect.width * fraction, y);
            let Some(first) = element else {
                continue;
            };
            if first == self.scroller || !host.contains(self.scroller, first) {
                continue;
            }
            if !self.options.placeholderSelector.is_empty()
                && host
                    .closest_selector(first, &self.options.placeholderSelector)
                    .is_some()
            {
                continue;
            }
            while let Some(current) = element {
                if current == self.scroller {
                    break;
                }
                let height = host.rect(current).height;
                if height != 0.0 {
                    break;
                }
                element = host.parent_element(current);
            }
            if let Some(element) = element {
                if element != self.scroller {
                    let is_container = !host.has_attribute(element, "data-turn-id")
                        && !host
                            .query_selector_all(element, "[data-turn-id]")
                            .is_empty();
                    if !is_container {
                        return Some(element);
                    }
                }
            }
        }
        None
    }

    pub fn sample(&mut self) {
        if self.stopped {
            return;
        }
        {
            let host = self.host.borrow();
            if !host.is_connected(self.scroller) {
                return;
            }
        }
        self.report.samples += 1.0;
        let now = self.now_ms;
        let (rect, scroll_top, scroll_height, client_height) = {
            let host = self.host.borrow();
            (
                host.rect(self.scroller),
                host.scroll_top(self.scroller),
                host.scroll_height(self.scroller),
                host.client_height(self.scroller),
            )
        };
        let gap = scroll_height - scroll_top - client_height;
        let quiet = !self.pointer_held
            && now - self.last_input > self.options.inputQuietMs
            && now - self.last_motion > self.options.scrollChainMs;
        let tracked = self.previous.as_ref().and_then(|previous| {
            let host = self.host.borrow();
            if let Some(target) = previous.target {
                if host.is_connected(target) {
                    return Some(target);
                }
            }
            previous
                .row
                .filter(|row| host.is_connected(*row))
        });
        if let (Some(previous), true, Some(tracked)) =
            (self.previous.clone(), quiet, tracked)
        {
            let (delta, target_description) = {
                let host = self.host.borrow();
                let tracked_top = host.rect(tracked).top;
                let baseline = if previous.target == Some(tracked) {
                    previous.target_top
                } else {
                    previous.row_top
                };
                let delta = tracked_top - rect.top - baseline;
                let description = describe_stability_target(tracked, &*host);
                (delta, description)
            };
            let moved = delta.abs() > self.options.tolerancePx;
            let left_bottom = gap > self.options.tolerancePx;
            if if previous.at_bottom {
                moved && left_bottom
            } else {
                moved
            } {
                self.report.shifts += 1.0;
                self.report.maxShiftPx =
                    self.report.maxShiftPx.max(delta.abs());
                self.emit(json!({
                    "kind": "shift",
                    "atBottom": previous.at_bottom,
                    "delta": json_number(js_round(delta)),
                    "target": target_description,
                }));
            } else if previous.at_bottom && left_bottom {
                self.report.followLags += 1.0;
            }
        }
        self.check_blank(rect, client_height);
        let target = self.pick_target(rect, client_height);
        let row = target.and_then(|target| {
            self.host
                .borrow()
                .closest_selector(target, "[data-turn-id]")
        });
        let (target_top, row_top) = {
            let host = self.host.borrow();
            (
                target
                    .map(|target| host.rect(target).top - rect.top)
                    .unwrap_or(0.0),
                row.map(|row| host.rect(row).top - rect.top)
                    .unwrap_or(0.0),
            )
        };
        self.previous = Some(ProbePrevious {
            at_bottom: gap <= self.options.tolerancePx,
            target,
            target_top,
            row,
            row_top,
        });
    }

    pub fn step_frame(&mut self, time_ms: f64) {
        if self.stopped {
            return;
        }
        self.now_ms = time_ms;
        self.report.frames += 1.0;
        if self.last_frame_time != 0.0 {
            self.samples.push(time_ms - self.last_frame_time);
        }
        self.last_frame_time = time_ms;
        if self.writes_this_frame > 1.0 {
            self.report.multiWriteFrames += 1.0;
            let writes = self.writes_this_frame;
            self.emit(json!({
                "kind": "multi-write",
                "writes": json_number(writes),
            }));
        }
        self.report.maxWritesPerFrame = self
            .report
            .maxWritesPerFrame
            .max(self.writes_this_frame);
        self.writes_this_frame = 0.0;
        self.sample();
    }

    pub fn report(&self) -> StabilityReport {
        let sorted = self.samples.sorted();
        let mut report = self.report.clone();
        report.frameP50Ms = percentile(&sorted, 0.5);
        report.frameP95Ms = percentile(&sorted, 0.95);
        report.frameMaxMs = sorted.last().copied().unwrap_or(0.0);
        report
    }

    pub fn reset(&mut self) {
        self.report = empty_report();
        self.samples = FrameSamples::default();
        self.last_frame_time = 0.0;
        self.writes_this_frame = 0.0;
        self.previous = None;
    }

    pub fn stop(&mut self) {
        self.stopped = true;
    }
}

#[cfg(test)]
mod stability_probe_tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[derive(Default)]
    struct MockDom {
        connected: HashSet<usize>,
        tag_names: HashMap<usize, String>,
        classes: HashMap<usize, Vec<String>>,
        turn_ids: HashMap<usize, String>,
        parents: HashMap<usize, usize>,
        rects: HashMap<usize, StabilityRect>,
        children: HashMap<usize, Vec<usize>>,
        element_at: Option<usize>,
        scroll_top: f64,
        scroll_height: f64,
        client_height: f64,
    }

    impl MockDom {
        fn rect(top: f64, height: f64) -> StabilityRect {
            StabilityRect {
                top,
                bottom: top + height,
                left: 0.0,
                right: 600.0,
                width: 600.0,
                height,
            }
        }

        fn sync_rects(&mut self, target_doc_top: f64, placeholder_doc_top: f64) {
            self.rects.insert(1, Self::rect(0.0, 400.0));
            let target_top = target_doc_top - self.scroll_top;
            self.rects.insert(2, Self::rect(target_top, 40.0));
            let placeholder_top = placeholder_doc_top - self.scroll_top;
            self.rects.insert(3, Self::rect(placeholder_top, 300.0));
        }
    }

    impl StabilityDom for MockDom {
        fn is_connected(&self, el: StabilityElementId) -> bool {
            self.connected.contains(&el)
        }
        fn tag_name(&self, el: StabilityElementId) -> String {
            self.tag_names
                .get(&el)
                .cloned()
                .unwrap_or_else(|| "DIV".to_string())
        }
        fn class_names(&self, el: StabilityElementId) -> Vec<String> {
            self.classes.get(&el).cloned().unwrap_or_default()
        }
        fn closest_turn_id(&self, el: StabilityElementId) -> Option<String> {
            let mut current = Some(el);
            while let Some(node) = current {
                if let Some(id) = self.turn_ids.get(&node) {
                    return Some(id.clone());
                }
                current = self.parents.get(&node).copied();
            }
            None
        }
        fn has_attribute(&self, el: StabilityElementId, name: &str) -> bool {
            name == "data-turn-id" && self.turn_ids.contains_key(&el)
        }
        fn contains(&self, root: StabilityElementId, el: StabilityElementId) -> bool {
            let mut current = Some(el);
            while let Some(node) = current {
                if node == root {
                    return true;
                }
                current = self.parents.get(&node).copied();
            }
            false
        }
        fn closest_selector(
            &self,
            el: StabilityElementId,
            selector: &str,
        ) -> Option<StabilityElementId> {
            let mut current = Some(el);
            while let Some(node) = current {
                if selector == "[data-turn-id]" {
                    if self.turn_ids.contains_key(&node) {
                        return Some(node);
                    }
                } else if selector.starts_with('.') {
                    let class = &selector[1..];
                    if self
                        .classes
                        .get(&node)
                        .is_some_and(|classes| classes.iter().any(|item| item == class))
                    {
                        return Some(node);
                    }
                }
                current = self.parents.get(&node).copied();
            }
            None
        }
        fn query_selector_all(
            &self,
            root: StabilityElementId,
            selector: &str,
        ) -> Vec<StabilityElementId> {
            let mut result = Vec::new();
            let mut stack = vec![root];
            while let Some(node) = stack.pop() {
                if selector == "[data-turn-id]" {
                    if self.turn_ids.contains_key(&node) && node != root {
                        result.push(node);
                    }
                } else if selector.starts_with('.') {
                    let class = &selector[1..];
                    if self
                        .classes
                        .get(&node)
                        .is_some_and(|classes| classes.iter().any(|item| item == class))
                        && node != root
                    {
                        result.push(node);
                    }
                }
                if let Some(children) = self.children.get(&node) {
                    stack.extend(children.iter().rev().copied());
                }
            }
            result
        }
        fn element_from_point(&self, _x: f64, _y: f64) -> Option<StabilityElementId> {
            self.element_at
        }
        fn parent_element(&self, el: StabilityElementId) -> Option<StabilityElementId> {
            self.parents.get(&el).copied()
        }
        fn rect(&self, el: StabilityElementId) -> StabilityRect {
            self.rects.get(&el).copied().unwrap_or_default()
        }
        fn scroll_top(&self, _el: StabilityElementId) -> f64 {
            self.scroll_top
        }
        fn set_scroll_top(&mut self, _el: StabilityElementId, value: f64) {
            let max = (self.scroll_height - self.client_height).max(0.0);
            self.scroll_top = value.max(0.0).min(max);
        }
        fn scroll_height(&self, _el: StabilityElementId) -> f64 {
            self.scroll_height
        }
        fn client_height(&self, _el: StabilityElementId) -> f64 {
            self.client_height
        }
    }

    struct Harness {
        host: Rc<RefCell<MockDom>>,
        probe: StabilityProbe,
        events: Rc<RefCell<Vec<Value>>>,
        target_doc_top: f64,
        placeholder_doc_top: f64,
    }

    fn harness() -> Harness {
        let mut dom = MockDom::default();
        dom.connected = HashSet::from([1, 2, 3]);
        dom.tag_names.insert(2, "P".into());
        dom.turn_ids.insert(2, "turn-1".into());
        dom.parents.insert(2, 1);
        dom.parents.insert(3, 1);
        dom.children.insert(1, vec![2, 3]);
        dom.classes.insert(3, vec!["space".into()]);
        dom.element_at = Some(2);
        dom.scroll_height = 2000.0;
        dom.client_height = 400.0;
        dom.scroll_top = 900.0;
        let target_doc_top = 1000.0;
        let placeholder_doc_top = 5000.0;
        dom.sync_rects(target_doc_top, placeholder_doc_top);
        let host = Rc::new(RefCell::new(dom));
        let events = Rc::new(RefCell::new(Vec::new()));
        let events_slot = events.clone();
        let options = StabilityProbeOptions {
            placeholderSelector: ".space".into(),
            onEvent: Some(Box::new(move |event| {
                events_slot.borrow_mut().push(event);
            })),
            ..Default::default()
        };
        let probe = create_stability_probe(1, options, host.clone());
        Harness {
            host,
            probe,
            events,
            target_doc_top,
            placeholder_doc_top,
        }
    }

    impl Harness {
        fn refresh(&mut self) {
            self.host
                .borrow_mut()
                .sync_rects(self.target_doc_top, self.placeholder_doc_top);
        }
        fn step(&mut self, time_ms: f64) {
            self.refresh();
            self.probe.step_frame(time_ms);
        }
    }

    #[core::prelude::v1::test]
    fn reports_reading_shift_and_checks_blank_placeholders() {
        let mut h = harness();
        h.step(16.0);
        h.target_doc_top += 24.0;
        h.step(32.0);
        let report = h.probe.report();
        assert_eq!(report.shifts, 1.0);
        assert_eq!(report.maxShiftPx, 24.0);
        assert!(h.events.borrow().contains(&json!({
            "kind": "shift",
            "atBottom": false,
            "delta": 24,
            "target": "p turn=turn-1"
        })));
        let mut h = harness();
        h.probe.on_error("ResizeObserver loop completed with undelivered notifications.");
        h.probe.on_error("unrelated");
        h.placeholder_doc_top = 1100.0;
        h.step(16.0);
        let report = h.probe.report();
        assert_eq!(report.roLoops, 1.0);
        assert_eq!(report.blankFrames, 1.0);
    }

    #[core::prelude::v1::test]
    fn falls_back_to_reading_row_when_target_is_replaced() {
        let mut h = harness();
        let row = 5;
        let inner = 6;
        {
            let mut dom = h.host.borrow_mut();
            dom.connected = HashSet::from([1, 3, row]);
            dom.connected.remove(&2);
            dom.turn_ids.remove(&2);
            dom.parents.remove(&2);
            if let Some(children) = dom.children.get_mut(&1) {
                children.retain(|id| *id != 2);
            }
            dom.tag_names.insert(inner, "SPAN".into());
            dom.turn_ids.insert(row, "turn-2".into());
            dom.parents.insert(inner, row);
            dom.parents.insert(row, 1);
            dom.children.insert(row, vec![inner]);
            dom.children.get_mut(&1).unwrap().push(row);
            dom.element_at = Some(inner);
            let row_top = h.target_doc_top - dom.scroll_top;
            dom.rects.insert(row, MockDom::rect(row_top, 200.0));
            dom.rects.insert(inner, MockDom::rect(row_top + 10.0, 20.0));
        }
        h.refresh();
        h.step(16.0);
        {
            let mut dom = h.host.borrow_mut();
            dom.connected.remove(&inner);
        }
        h.target_doc_top += 30.0;
        // Put the row in place of the target geometry for the fallback.
        h.refresh();
        let row_doc_top = h.target_doc_top;
        let mut dom = h.host.borrow_mut();
        let row_top = row_doc_top - dom.scroll_top;
        dom.rects.insert(row, MockDom::rect(row_top, 200.0));
        drop(dom);
        h.probe.sample();
        let report = h.probe.report();
        assert_eq!(report.shifts, 1.0);
        assert_eq!(report.maxShiftPx, 30.0);
    }

    #[core::prelude::v1::test]
    fn respects_input_quiet_window_and_pointer_blur() {
        let mut h = harness();
        h.step(16.0);
        h.probe.set_now(16.0);
        h.probe.mark_input();
        h.host.borrow_mut().scroll_top -= 100.0;
        h.step(32.0);
        assert_eq!(h.probe.report().shifts, 0.0);
        h.step(232.0);
        h.target_doc_top += 10.0;
        h.step(248.0);
        assert_eq!(h.probe.report().shifts, 1.0);

        let mut h = harness();
        h.step(16.0);
        h.probe.set_now(16.0);
        h.probe.on_pointer_down();
        h.probe.on_blur();
        h.step(216.0);
        h.target_doc_top += 10.0;
        h.step(232.0);
        assert_eq!(h.probe.report().shifts, 1.0);
    }

    #[core::prelude::v1::test]
    fn tracks_followLags_bottom_growth_and_writes() {
        let mut h = harness();
        let max = h.host.borrow().scroll_height - h.host.borrow().client_height;
        h.probe.set_scroll_top(max);
        h.step(16.0);
        h.host.borrow_mut().scroll_height += 50.0;
        h.step(32.0);
        let report = h.probe.report();
        assert_eq!(report.followLags, 1.0);
        assert_eq!(report.shifts, 0.0);
        let max = h.host.borrow().scroll_height - h.host.borrow().client_height;
        h.probe.set_scroll_top(max);
        h.step(48.0);
        let report = h.probe.report();
        assert_eq!(report.followLags, 1.0);
        assert_eq!(report.shifts, 1.0);
        assert_eq!(report.maxShiftPx, 50.0);

        let mut h = harness();
        h.probe.set_scroll_top(800.0);
        h.probe.set_scroll_top(800.0);
        h.probe.set_scroll_top(700.0);
        h.step(16.0);
        let report = h.probe.report();
        assert_eq!(report.writes, 2.0);
        assert_eq!(report.maxWritesPerFrame, 2.0);
        assert_eq!(report.multiWriteFrames, 1.0);
        assert!(h.events.borrow().contains(&json!({
            "kind": "multi-write",
            "writes": 2
        })));
    }

    #[core::prelude::v1::test]
    fn stops_sampling_and_reports_frame_percentiles() {
        let mut h = harness();
        h.step(16.0);
        h.step(32.0);
        h.step(48.0);
        let report = h.probe.report();
        assert_eq!(report.frames, 3.0);
        assert_eq!(report.samples, 3.0);
        assert_eq!(report.frameP50Ms, 16.0);
        h.probe.stop();
        assert!(h.probe.is_stopped());
        let before = h.probe.report().samples;
        h.step(64.0);
        assert_eq!(h.probe.report().samples, before);
        h.probe.reset();
        assert_eq!(h.probe.report(), StabilityReport::default());
    }
}
