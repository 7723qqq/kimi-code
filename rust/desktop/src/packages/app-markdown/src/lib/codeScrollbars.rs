//! Port of `packages/app-markdown/src/lib/codeScrollbars.ts`.
//!
//! The TS module attaches overlay scrollbars to markdown code/table viewports
//! with DOM observers. Rust keeps the pure math and geometry: the viewport
//! selector composition, thumb metrics, drag/click-to-scroll mapping, wheel
//! scaling and the table fade values.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::useOverlayScrollbar::overlay_scrollbar_thumb;

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/codeScrollbars.ts";
pub const TS_LINES: usize = 285;

pub const TS_FUNCTIONS: &[&str] = &["createCodeScrollbars"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CodeScrollbarOptions", "interface"),
    ("createCodeScrollbars", "function"),
];

pub const SCROLLBAR_IDLE_FALLBACK_MS: f64 = 500.0;
pub const MARKDOWN_CONTAINERS: &str =
    ".code-block-container, .diff-wrap, .table-node-wrapper, .node-content > pre[data-markstream-pre]";
pub const THUMB_MIN: f64 = 24.0;
pub const TABLE_FADE_VAR: &str = "var(--markdown-table-fade-size)";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeScrollbarOptions {
    pub viewports: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollAxis {
    Horizontal,
    Vertical,
}

impl ScrollAxis {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        }
    }

    pub fn transform_letter(self) -> &'static str {
        match self {
            Self::Horizontal => "X",
            Self::Vertical => "Y",
        }
    }

    pub fn size_property(self) -> &'static str {
        match self {
            Self::Horizontal => "width",
            Self::Vertical => "height",
        }
    }
}

pub const SCROLL_AXES: [ScrollAxis; 2] = [ScrollAxis::Horizontal, ScrollAxis::Vertical];

/// `containerSelector`: the markdown containers plus any caller-supplied viewports.
pub fn container_selector(options: &CodeScrollbarOptions) -> String {
    match &options.viewports {
        Some(viewports) => format!("{MARKDOWN_CONTAINERS}, {viewports}"),
        None => MARKDOWN_CONTAINERS.to_string(),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContainerClasses {
    pub is_table: bool,
    pub is_plain: bool,
}

/// `attach` classification: table wrappers and plain `<pre>` (or caller
/// viewports) are "external" viewports whose overlay host is the parent.
pub fn classify_container(is_table_class: bool, is_plain_pre: bool, matches_custom_viewports: bool) -> ContainerClasses {
    ContainerClasses {
        is_table: is_table_class,
        is_plain: is_plain_pre || matches_custom_viewports,
    }
}

pub fn is_external_viewport(classes: &ContainerClasses) -> bool {
    classes.is_table || classes.is_plain
}

/// Classes added to the overlay host for each container kind.
pub fn overlay_host_classes(classes: &ContainerClasses) -> Vec<&'static str> {
    let mut out = Vec::new();
    if classes.is_plain {
        out.push("md-code-scroll-host");
    }
    if classes.is_table {
        out.push("md-table-scroll-host");
    }
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableFadeValues {
    pub visible_start: f64,
    pub visible_end: f64,
    pub fade_start: &'static str,
    pub fade_end: &'static str,
}

/// `paintTableFade`: the 1px tolerance decides whether a fade is shown.
pub fn table_fade_values(scroll_left: f64, client_width: f64, scroll_width: f64) -> TableFadeValues {
    TableFadeValues {
        visible_start: scroll_left,
        visible_end: scroll_left + client_width,
        fade_start: if scroll_left > 1.0 { TABLE_FADE_VAR } else { "0px" },
        fade_end: if scroll_width - client_width - scroll_left > 1.0 { TABLE_FADE_VAR } else { "0px" },
    }
}

/// Thumb offset used for the transform; 0 when there is nothing to scroll.
pub fn thumb_offset(scroll: f64, range: f64, travel: f64) -> f64 {
    if range > 0.0 {
        scroll.max(0.0).min(range) / range * travel
    } else {
        0.0
    }
}

/// `pointerdown` on the track outside the thumb: center the thumb on the click.
pub fn click_scroll_target(point: f64, thumb_size: f64, travel: f64, range: f64) -> f64 {
    (point - thumb_size / 2.0) / travel.max(1.0) * range
}

/// `pointermove` while dragging.
pub fn drag_scroll_target(drag_scroll: f64, pointer_delta: f64, travel: f64, range: f64) -> f64 {
    drag_scroll + pointer_delta / travel.max(1.0) * range
}

/// Wheel `deltaMode` scaling: 1 = lines (22px), 2 = pages (`client_height`).
pub fn wheel_scale(delta_mode: i64, client_height: f64) -> f64 {
    match delta_mode {
        1 => 22.0,
        2 => client_height,
        _ => 1.0,
    }
}

/// Horizontal bars prefer `deltaX`, falling back to Shift+wheel `deltaY`.
pub fn wheel_delta(axis: ScrollAxis, delta_x: f64, delta_y: f64, shift_key: bool) -> f64 {
    match axis {
        ScrollAxis::Horizontal => {
            if delta_x != 0.0 { delta_x } else if shift_key { delta_y } else { 0.0 }
        }
        ScrollAxis::Vertical => delta_y,
    }
}

/// `update(trackSize)` for one bar: thumb metric plus range/travel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BarMetrics {
    pub hidden: bool,
    pub range: f64,
    pub travel: f64,
    pub thumb_height: f64,
}

pub fn bar_metrics(scroll: f64, content: f64, size: f64, track_size: f64, inset: f64) -> BarMetrics {
    let metric = overlay_scrollbar_thumb(scroll, content, size, inset, THUMB_MIN);
    let hidden = metric.is_none() || track_size <= 0.0 || size <= 0.0;
    let Some(metric) = metric else {
        return BarMetrics { hidden, ..Default::default() };
    };
    BarMetrics {
        hidden,
        range: content - size,
        travel: track_size - metric.height,
        thumb_height: metric.height,
    }
}

/// `scrollbarIdleMs`: CSS ms/seconds value with a 500ms fallback.
pub fn scrollbar_idle_ms(raw: &str) -> f64 {
    let trimmed = raw.trim();
    // `parseFloat`: the longest leading numeric prefix, ignoring a unit suffix.
    let mut end = 0usize;
    let mut seen_dot = false;
    for (index, ch) in trimmed.char_indices() {
        let keep = ch.is_ascii_digit()
            || (ch == '.' && !seen_dot)
            || ((ch == '-' || ch == '+') && index == 0);
        if !keep {
            break;
        }
        if ch == '.' {
            seen_dot = true;
        }
        end = index + ch.len_utf8();
    }
    let parsed: Option<f64> = trimmed[..end].parse().ok();
    let Some(parsed) = parsed.filter(|value| value.is_finite()) else {
        return SCROLLBAR_IDLE_FALLBACK_MS;
    };
    if trimmed.ends_with("ms") { parsed } else { parsed * 1000.0 }
}

/// `readStyles` inset choice: table uses the gap (scaled for rem), others the radius.
pub fn track_inset(is_table: bool, radius: f64, gap_px: f64) -> f64 {
    if is_table { gap_px } else { radius }
}

/// Horizontal track start, widened past the line-number gutter when present.
pub fn horizontal_track_start(rect_left: f64, card_left: f64, inset: f64, radius: f64, nums_gutter_width: Option<f64>) -> f64 {
    let base = rect_left - card_left + inset;
    match nums_gutter_width {
        Some(width) => radius.max(rect_left - card_left + width),
        None => base,
    }
}

/// Track geometry for one axis: start and clamped length.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrackSpan {
    pub start: f64,
    pub length: f64,
}

pub fn track_span(axis: ScrollAxis, rect: (f64, f64, f64, f64), card: (f64, f64), inset: f64, radius: f64, horizontal_start: f64) -> TrackSpan {
    let (left, top, right, bottom) = rect;
    let (card_left, card_top) = card;
    match axis {
        ScrollAxis::Horizontal => {
            let start = horizontal_start;
            let end = right - card_left - inset;
            TrackSpan { start, length: 0.0f64.max(end - start) }
        }
        ScrollAxis::Vertical => {
            let start = radius.max(top - card_top);
            let end = bottom - card_top - radius;
            TrackSpan { start, length: 0.0f64.max(end - start) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn composes_selectors_and_classifies_containers() {
        assert_eq!(container_selector(&CodeScrollbarOptions::default()), MARKDOWN_CONTAINERS);
        assert_eq!(
            container_selector(&CodeScrollbarOptions { viewports: Some(".x".into()) }),
            format!("{MARKDOWN_CONTAINERS}, .x")
        );
        let table = classify_container(true, false, false);
        assert!(table.is_table && !table.is_plain);
        assert!(is_external_viewport(&table));
        assert_eq!(overlay_host_classes(&table), vec!["md-table-scroll-host"]);
        let plain = classify_container(false, true, false);
        assert!(plain.is_plain && !plain.is_table);
        assert_eq!(overlay_host_classes(&plain), vec!["md-code-scroll-host"]);
        let custom = classify_container(false, false, true);
        assert!(custom.is_plain);
        assert_eq!(overlay_host_classes(&classify_container(false, false, false)), Vec::<&str>::new());
    }

    #[core::prelude::v1::test]
    fn computes_table_fade_and_thumb_offsets() {
        let start = table_fade_values(0.0, 100.0, 300.0);
        assert_eq!(start.fade_start, "0px");
        assert_eq!(start.fade_end, TABLE_FADE_VAR);
        assert_eq!((start.visible_start, start.visible_end), (0.0, 100.0));
        let middle = table_fade_values(100.0, 100.0, 300.0);
        assert_eq!(middle.fade_start, TABLE_FADE_VAR);
        assert_eq!(middle.fade_end, TABLE_FADE_VAR);
        let end = table_fade_values(200.0, 100.0, 300.0);
        assert_eq!(end.fade_start, TABLE_FADE_VAR);
        assert_eq!(end.fade_end, "0px");
        let tiny = table_fade_values(1.5, 100.0, 300.0);
        assert_eq!(tiny.fade_start, TABLE_FADE_VAR);
        let barely = table_fade_values(1.0, 100.0, 300.0);
        assert_eq!(barely.fade_start, "0px");

        assert_eq!(thumb_offset(50.0, 100.0, 40.0), 20.0);
        assert_eq!(thumb_offset(-5.0, 100.0, 40.0), 0.0);
        assert_eq!(thumb_offset(500.0, 100.0, 40.0), 40.0);
        assert_eq!(thumb_offset(50.0, 0.0, 40.0), 0.0);
    }

    #[core::prelude::v1::test]
    fn maps_drag_click_and_wheel_inputs() {
        assert_eq!(click_scroll_target(50.0, 10.0, 100.0, 1000.0), 450.0);
        assert_eq!(click_scroll_target(50.0, 10.0, 0.0, 1000.0), 45_000.0);
        assert_eq!(drag_scroll_target(100.0, 10.0, 100.0, 1000.0), 200.0);
        assert_eq!(drag_scroll_target(100.0, 10.0, 0.0, 1000.0), 10_100.0);
        assert_eq!(wheel_scale(0, 600.0), 1.0);
        assert_eq!(wheel_scale(1, 600.0), 22.0);
        assert_eq!(wheel_scale(2, 600.0), 600.0);
        assert_eq!(wheel_delta(ScrollAxis::Horizontal, 5.0, 9.0, false), 5.0);
        assert_eq!(wheel_delta(ScrollAxis::Horizontal, 0.0, 9.0, true), 9.0);
        assert_eq!(wheel_delta(ScrollAxis::Horizontal, 0.0, 9.0, false), 0.0);
        assert_eq!(wheel_delta(ScrollAxis::Vertical, 5.0, 9.0, true), 9.0);
    }

    #[core::prelude::v1::test]
    fn computes_bar_metrics_and_track_spans() {
        // Content fits: hidden with no metric.
        let fits = bar_metrics(0.0, 100.0, 100.0, 100.0, 0.0);
        assert!(fits.hidden);
        assert_eq!(fits.range, 0.0);
        // Scrollable content: thumb is at least 24px.
        let scrollable = bar_metrics(0.0, 1000.0, 100.0, 100.0, 0.0);
        assert!(!scrollable.hidden);
        assert_eq!(scrollable.range, 900.0);
        assert_eq!(scrollable.thumb_height, 24.0);
        assert_eq!(scrollable.travel, 76.0);
        // Zero track hides the bar even with a metric.
        assert!(bar_metrics(0.0, 1000.0, 100.0, 0.0, 0.0).hidden);
        assert!(bar_metrics(0.0, 1000.0, 100.0, 100.0, 60.0).hidden, "negative track");

        assert_eq!(scrollbar_idle_ms("300ms"), 300.0);
        assert_eq!(scrollbar_idle_ms("0.25s"), 250.0);
        assert_eq!(scrollbar_idle_ms("0.5"), 500.0);
        assert_eq!(scrollbar_idle_ms("bogus"), SCROLLBAR_IDLE_FALLBACK_MS);
        assert_eq!(track_inset(true, 6.0, 4.0), 4.0);
        assert_eq!(track_inset(false, 6.0, 4.0), 6.0);
        assert_eq!(horizontal_track_start(50.0, 10.0, 6.0, 8.0, None), 46.0);
        assert_eq!(horizontal_track_start(50.0, 10.0, 6.0, 8.0, Some(30.0)), 70.0);
        assert_eq!(horizontal_track_start(20.0, 10.0, 6.0, 8.0, Some(1.0)), 11.0);
        let horizontal = track_span(ScrollAxis::Horizontal, (10.0, 5.0, 110.0, 60.0), (0.0, 0.0), 4.0, 6.0, 14.0);
        assert_eq!(horizontal, TrackSpan { start: 14.0, length: 92.0 });
        let vertical = track_span(ScrollAxis::Vertical, (10.0, 5.0, 110.0, 60.0), (0.0, 0.0), 4.0, 6.0, 0.0);
        assert_eq!(vertical, TrackSpan { start: 6.0, length: 48.0 });
        let inverted = track_span(ScrollAxis::Vertical, (0.0, 100.0, 10.0, 10.0), (0.0, 0.0), 0.0, 6.0, 0.0);
        assert_eq!(inverted.length, 0.0);
    }
}
