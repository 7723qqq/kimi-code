#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkModePillRect {
    pub left: f64,
    pub top: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkModePillBox {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkModePillLane {
    Inline,
    Block,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkModePillMetrics {
    pub width: f64,
    pub height: f64,
    pub margin_left: f64,
    pub margin_right: f64,
    pub margin_top: f64,
    pub margin_bottom: f64,
    pub lane: WorkModePillLane,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkModePillLayout {
    pub left: f64,
    pub top: f64,
    pub inline_reserve: f64,
    pub block_reserve: f64,
    pub bounds: WorkModePillBox,
}

pub fn work_mode_pill_layout(
    paragraph: WorkModePillRect,
    host: WorkModePillRect,
    scroll: WorkModePillRect,
    metrics: WorkModePillMetrics,
) -> WorkModePillLayout {
    let box_left = paragraph.left + metrics.margin_left;
    let box_top = paragraph.top + metrics.margin_top;
    WorkModePillLayout {
        left: paragraph.left - host.left + scroll.left,
        top: paragraph.top - host.top + scroll.top,
        inline_reserve: if metrics.lane == WorkModePillLane::Inline {
            (metrics.margin_left + metrics.width + metrics.margin_right).max(0.0)
        } else {
            0.0
        },
        block_reserve: if metrics.lane == WorkModePillLane::Block {
            (metrics.margin_top + metrics.height + metrics.margin_bottom).max(0.0)
        } else {
            0.0
        },
        bounds: WorkModePillBox {
            left: box_left,
            right: box_left + metrics.width,
            top: box_top,
            bottom: box_top + metrics.height,
        },
    }
}

pub fn build_work_mode_pill(mode: &str, label: &str, dismiss_label: &str) -> (String, String, String, String) {
    let icon = if mode == "goal" { "target" } else { "file-edit" };
    (mode.to_string(), icon.to_string(), label.to_string(), dismiss_label.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_inline_lane_layout_with_negative_margins_clamped() {
        let layout = work_mode_pill_layout(
            WorkModePillRect { left: 100.0, top: 50.0 },
            WorkModePillRect { left: 80.0, top: 20.0 },
            WorkModePillRect { left: 10.0, top: 5.0 },
            WorkModePillMetrics {
                width: 60.0,
                height: 20.0,
                margin_left: -4.0,
                margin_right: 6.0,
                margin_top: 2.0,
                margin_bottom: 4.0,
                lane: WorkModePillLane::Inline,
            },
        );
        assert_eq!(layout.left, 30.0);
        assert_eq!(layout.top, 35.0);
        assert_eq!(layout.inline_reserve, 62.0);
        assert_eq!(layout.block_reserve, 0.0);
        assert_eq!(layout.bounds, super::WorkModePillBox { left: 96.0, right: 156.0, top: 52.0, bottom: 72.0 });
    }

    #[core::prelude::v1::test]
    fn computes_block_reserve_only_for_block_lane() {
        let layout = work_mode_pill_layout(
            WorkModePillRect { left: 0.0, top: 0.0 },
            WorkModePillRect { left: 0.0, top: 0.0 },
            WorkModePillRect { left: 0.0, top: 0.0 },
            WorkModePillMetrics {
                width: 50.0,
                height: 24.0,
                margin_left: 5.0,
                margin_right: 5.0,
                margin_top: 3.0,
                margin_bottom: 4.0,
                lane: WorkModePillLane::Block,
            },
        );
        assert_eq!(layout.inline_reserve, 0.0);
        assert_eq!(layout.block_reserve, 31.0);
    }
}