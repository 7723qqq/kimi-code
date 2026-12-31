//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserShot.vue` (210 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserShot.vue";
pub const TS_LINES: usize = 210;

pub const TS_FUNCTIONS: &[&str] = &["percent", "clampBox", "clipArrow"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShotPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClampedBox {
    pub left_pct: f64,
    pub top_pct: f64,
    pub width_pct: f64,
    pub height_pct: f64,
    pub label_inside: bool,
}

pub fn percent(value: f64, total: f64) -> String {
    if total <= 0.0 {
        return "0%".to_string();
    }
    let ratio = (value / total).clamp(0.0, 1.0) * 100.0;
    format!("{ratio}%")
}

pub fn clamp_box(x: f64, y: f64, width: f64, height: f64, total_w: f64, total_h: f64) -> ClampedBox {
    let left = x.clamp(0.0, total_w);
    let top = y.clamp(0.0, total_h);
    let right = (x + width).clamp(0.0, total_w);
    let bottom = (y + height).clamp(0.0, total_h);
    let pct = |v: f64, total: f64| if total <= 0.0 { 0.0 } else { (v / total).clamp(0.0, 1.0) * 100.0 };
    ClampedBox {
        left_pct: pct(left, total_w),
        top_pct: pct(top, total_h),
        width_pct: pct(right - left, total_w),
        height_pct: pct(bottom - top, total_h),
        label_inside: total_h > 0.0 && top / total_h < 0.08,
    }
}

pub fn clip_arrow(from: ShotPoint, to: ShotPoint, total_w: f64, total_h: f64) -> (ShotPoint, f64) {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let mut reach = 1.0_f64;
    if dx > 0.0 {
        reach = reach.min((total_w - from.x) / dx);
    } else if dx < 0.0 {
        reach = reach.min(-from.x / dx);
    }
    if dy > 0.0 {
        reach = reach.min((total_h - from.y) / dy);
    } else if dy < 0.0 {
        reach = reach.min(-from.y / dy);
    }
    reach = reach.max(0.0);
    let clipped = ShotPoint { x: from.x + dx * reach, y: from.y + dy * reach };
    (clipped, dy.atan2(dx))
}

pub fn browser_shot_el(label: &str, width: f64, height: f64, mark_count: usize, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .px(px(10.))
        .py(px(8.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .text_size(px(11.))
        .child(div().text_color(th.text).child(label.to_string()))
        .child(div().text_color(th.faint).child(format!("{width:.0}×{height:.0} · {mark_count} marks")))
}


use crate::packages::app_components::src::chat::tool_calls::browserToolView::BrowserMark;
use crate::packages::app_core::src::client::types::{OpenMediaRequest, ToolMedia};

#[derive(Clone, Debug, PartialEq)]
pub struct ShotBoxStyle {
    pub left: String,
    pub top: String,
    pub width: String,
    pub height: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShotBoxView {
    pub tone: String,
    pub label: Option<String>,
    pub label_inside: bool,
    pub style: ShotBoxStyle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShotPointView {
    pub left: String,
    pub top: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShotArrowView {
    pub from: ShotPoint,
    pub to: ShotPoint,
    pub start: ShotPointView,
    pub head_left: String,
    pub head_top: String,
    pub head_angle: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserShotState {
    pub media: ToolMedia,
    pub width: f64,
    pub height: f64,
    pub marks: Vec<BrowserMark>,
    pub frame_present: bool,
    pub events: Vec<OpenMediaRequest>,
}

impl BrowserShotState {
    pub fn new(media: ToolMedia, width: f64, height: f64, marks: Vec<BrowserMark>) -> Self {
        Self { media, width, height, marks, frame_present: true, events: Vec::new() }
    }

    pub fn sync_props(&mut self, media: ToolMedia, width: f64, height: f64, marks: Vec<BrowserMark>) {
        self.media = media;
        self.width = width;
        self.height = height;
        self.marks = marks;
    }

    pub fn boxes(&self) -> Vec<ShotBoxView> {
        let mut out = Vec::new();
        for mark in &self.marks {
            if let BrowserMark::Box { tone, label, x, y, width, height } = mark {
                let left = (*x).min(self.width).max(0.0);
                let top = (*y).min(self.height).max(0.0);
                let right = (*x + *width).min(self.width).max(0.0);
                let bottom = (*y + *height).min(self.height).max(0.0);
                out.push(ShotBoxView {
                    tone: tone.clone(),
                    label: label.clone(),
                    label_inside: self.height > 0.0 && top / self.height < 0.08,
                    style: ShotBoxStyle {
                        left: percent(left, self.width),
                        top: percent(top, self.height),
                        width: percent(right - left, self.width),
                        height: percent(bottom - top, self.height),
                    },
                });
            }
        }
        out
    }

    pub fn points(&self) -> Vec<ShotPointView> {
        self.marks
            .iter()
            .filter_map(|mark| match mark {
                BrowserMark::Point { x, y } => Some(ShotPointView {
                    left: percent(*x, self.width),
                    top: percent(*y, self.height),
                }),
                _ => None,
            })
            .collect()
    }

    pub fn arrows(&self) -> Vec<ShotArrowView> {
        let mut out = Vec::new();
        for mark in &self.marks {
            if let BrowserMark::Arrow { from, to } = mark {
                let dx = to.x - from.x;
                let dy = to.y - from.y;
                let mut reach = 1.0_f64;
                if dx > 0.0 {
                    reach = reach.min((self.width - from.x) / dx);
                }
                if dx < 0.0 {
                    reach = reach.min(-from.x / dx);
                }
                if dy > 0.0 {
                    reach = reach.min((self.height - from.y) / dy);
                }
                if dy < 0.0 {
                    reach = reach.min(-from.y / dy);
                }
                reach = reach.max(0.0);
                let clipped = ShotPoint {
                    x: from.x + dx * reach,
                    y: from.y + dy * reach,
                };
                out.push(ShotArrowView {
                    from: ShotPoint { x: from.x, y: from.y },
                    to: clipped,
                    start: ShotPointView {
                        left: percent(from.x, self.width),
                        top: percent(from.y, self.height),
                    },
                    head_left: percent(clipped.x, self.width),
                    head_top: percent(clipped.y, self.height),
                    head_angle: format!("{}rad", dy.atan2(dx)),
                });
            }
        }
        out
    }

    pub fn open(&mut self) -> bool {
        self.events.push(OpenMediaRequest {
            media: self.media.clone(),
            originImg: if self.frame_present { json!("frame-img") } else { Value::Null },
            images: vec![self.media.clone()],
            imageIndex: 0.0,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn clamps_boxes_and_clips_arrows_to_frame_bounds() {
        let b = clamp_box(-10.0, 5.0, 60.0, 40.0, 100.0, 100.0);
        assert_eq!(b.left_pct, 0.0);
        assert_eq!(b.width_pct, 50.0);
        assert!(b.label_inside);

        let (end, _angle) = clip_arrow(
            ShotPoint { x: 50.0, y: 50.0 },
            ShotPoint { x: 150.0, y: 50.0 },
            100.0,
            100.0,
        );
        assert_eq!(end.x, 100.0);
        assert_eq!(end.y, 50.0);
    }
}
