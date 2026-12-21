//! Port of packages/app-core/src/lib/pinnedSectionLayout.ts.

pub const PINNED_ROW_HEIGHT: f64 = 50.0;
pub const PINNED_HANDLE_ROW_THRESHOLD: usize = 3;
pub const PINNED_ROWS_MIN_HEIGHT: f64 = PINNED_ROW_HEIGHT * 2.0;
pub const SESSIONS_LIST_MIN_HEIGHT: f64 = 96.0;

fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

pub fn pinned_rows_min_height(first_row_heights: Option<&[Option<f64>]>) -> f64 {
    let valid: Vec<f64> = first_row_heights
        .unwrap_or(&[])
        .iter()
        .filter_map(|height| *height)
        .filter(|height| height.is_finite() && *height > 0.0)
        .take(2)
        .collect();
    if valid.is_empty() {
        return PINNED_ROWS_MIN_HEIGHT;
    }
    js_round(valid.iter().sum())
}

fn resolve_min_height(min_height: Option<f64>) -> f64 {
    match min_height {
        Some(value) if value.is_finite() && value > 0.0 => js_round(value),
        _ => PINNED_ROWS_MIN_HEIGHT,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionListRowMeasure {
    pub visible: bool,
    pub height: f64,
    pub viewport_bottom: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeasuredSessionListRows {
    pub first_row_height: Option<f64>,
    pub span_to_third_row: Option<f64>,
}

pub fn measure_sessions_list_rows(
    rows: &[SessionListRowMeasure],
    list_viewport_top: f64,
    list_scroll_top: f64,
) -> MeasuredSessionListRows {
    let visible: Vec<&SessionListRowMeasure> = rows.iter().filter(|row| row.visible).collect();
    let first = visible.first();
    let third = visible.get(2);
    MeasuredSessionListRows {
        first_row_height: first.map(|row| row.height),
        span_to_third_row: third.map(|row| row.viewport_bottom - list_viewport_top + list_scroll_top),
    }
}

fn positive(value: Option<f64>) -> bool {
    matches!(value, Some(v) if v.is_finite() && v > 0.0)
}

fn non_negative(value: Option<f64>) -> bool {
    matches!(value, Some(v) if v.is_finite() && v >= 0.0)
}

pub fn sessions_list_min_height(
    span_to_third_row: Option<f64>,
    sessions_padding_y: Option<f64>,
    session_row_height: Option<f64>,
) -> f64 {
    if !non_negative(sessions_padding_y) {
        return SESSIONS_LIST_MIN_HEIGHT;
    }
    let padding = sessions_padding_y.unwrap_or(0.0);
    if positive(span_to_third_row) {
        return js_round(span_to_third_row.unwrap_or(0.0)) + js_round(padding);
    }
    if positive(session_row_height) {
        return js_round(session_row_height.unwrap_or(0.0)) * 3.0 + js_round(padding);
    }
    SESSIONS_LIST_MIN_HEIGHT
}

pub fn pinned_section_resizable(pinned_count: usize) -> bool {
    pinned_count > PINNED_HANDLE_ROW_THRESHOLD
}

pub fn pinned_rows_default_height(viewport_height: f64) -> f64 {
    js_round(viewport_height * 0.4)
}

fn resolve_sessions_keep(sessions_keep: Option<f64>) -> f64 {
    match sessions_keep {
        Some(value) if value.is_finite() && value > 0.0 => js_round(value),
        _ => SESSIONS_LIST_MIN_HEIGHT,
    }
}

pub fn pinned_rows_max_height(
    viewport_height: f64,
    split_budget: Option<f64>,
    min_height: Option<f64>,
    sessions_keep: Option<f64>,
) -> f64 {
    let floor = resolve_min_height(min_height);
    let keep = resolve_sessions_keep(sessions_keep);
    let viewport_cap = floor.max(js_round(viewport_height * 0.6));
    let Some(budget) = split_budget.filter(|value| value.is_finite()) else {
        return viewport_cap;
    };
    let budget_cap = js_round(budget) - keep;
    floor.max(viewport_cap.min(budget_cap))
}

pub fn pinned_rows_resize_ceiling(
    layout_cap: f64,
    content_height: Option<f64>,
    min_height: Option<f64>,
) -> f64 {
    let Some(content) = content_height.filter(|value| value.is_finite()) else {
        return layout_cap;
    };
    resolve_min_height(min_height).max(layout_cap.min(js_round(content)))
}

pub fn pinned_rows_keyboard_target(
    base: f64,
    step: f64,
    ceiling: f64,
    min_height: f64,
) -> f64 {
    js_round(min_height).max(js_round(base + step).min(js_round(ceiling)))
}

pub fn is_noop_gesture(start_height: Option<f64>, live_height: Option<f64>) -> bool {
    live_height.is_none() || live_height == start_height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_pinned_min_height_from_first_two_valid_rows() {
        assert_eq!(pinned_rows_min_height(None), PINNED_ROWS_MIN_HEIGHT);
        assert_eq!(pinned_rows_min_height(Some(&[Some(f64::NAN), Some(-1.0), Some(0.0)])), 100.0);
        assert_eq!(
            pinned_rows_min_height(Some(&[Some(30.4), None, Some(40.6), Some(50.0)])),
            71.0
        );
    }

    #[core::prelude::v1::test]
    fn measures_list_rows_and_min_height() {
        let rows = vec![
            SessionListRowMeasure { visible: false, height: 99.0, viewport_bottom: 0.0 },
            SessionListRowMeasure { visible: true, height: 20.0, viewport_bottom: 120.0 },
            SessionListRowMeasure { visible: true, height: 10.0, viewport_bottom: 130.0 },
            SessionListRowMeasure { visible: true, height: 10.0, viewport_bottom: 150.0 },
        ];
        let measured = measure_sessions_list_rows(&rows, 100.0, 5.0);
        assert_eq!(measured.first_row_height, Some(20.0));
        assert_eq!(measured.span_to_third_row, Some(55.0));
        assert_eq!(sessions_list_min_height(Some(55.2), Some(8.0), None), 63.0);
        assert_eq!(sessions_list_min_height(None, Some(8.0), Some(20.0)), 68.0);
        assert_eq!(sessions_list_min_height(None, None, Some(20.0)), SESSIONS_LIST_MIN_HEIGHT);
    }

    #[core::prelude::v1::test]
    fn enforces_resize_caps_and_keyboard_steps() {
        assert!(!pinned_section_resizable(3));
        assert!(pinned_section_resizable(4));
        assert_eq!(pinned_rows_default_height(300.0), 120.0);
        assert_eq!(pinned_rows_max_height(300.0, None, None, None), 180.0);
        assert_eq!(pinned_rows_max_height(300.0, Some(260.0), Some(100.0), None), 164.0);
        assert_eq!(pinned_rows_max_height(300.0, Some(150.0), Some(100.0), None), 100.0);
        assert_eq!(pinned_rows_resize_ceiling(200.0, Some(120.4), Some(100.0)), 120.0);
        assert_eq!(pinned_rows_resize_ceiling(200.0, Some(f64::INFINITY), Some(100.0)), 200.0);
        assert_eq!(pinned_rows_keyboard_target(90.0, 25.0, 120.0, 100.0), 115.0);
        assert_eq!(pinned_rows_keyboard_target(90.0, 50.0, 120.0, 100.0), 120.0);
    }

    #[core::prelude::v1::test]
    fn detects_noop_gestures() {
        assert!(is_noop_gesture(None, None));
        assert!(is_noop_gesture(Some(10.0), Some(10.0)));
        assert!(is_noop_gesture(Some(10.0), None));
        assert!(!is_noop_gesture(Some(10.0), Some(11.0)));
    }
}