//! Port of `packages/app-core/src/lib/transcriptStability.ts` (335 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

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
pub type StabilityScheduler = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StabilityProbeOptions {
    pub placeholderSelector: String,
    pub inputQuietMs: f64,
    pub scrollChainMs: f64,
    pub tolerancePx: f64,
    pub readingLine: f64,
    pub onEvent: Value,
    pub scheduler: StabilityScheduler,
}
pub type StabilityProbe = Value;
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
    pub max_writes_per_frame: f64,
    pub multi_write_frames: f64,
}

impl FrameWriteStats {
    pub fn finish_frame(&mut self, writes_this_frame: f64) -> bool {
        let mut multi = false;
        if writes_this_frame > 1.0 {
            self.multi_write_frames += 1.0;
            multi = true;
        }
        self.max_writes_per_frame = self.max_writes_per_frame.max(writes_this_frame);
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
    fn classifies_shifts_follow_lags_and_quiet_windows() {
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
        assert_eq!(stats.max_writes_per_frame, 3.0);
        assert_eq!(stats.multi_write_frames, 1.0);
        assert!(!stats.finish_frame(0.0));
    }
}
