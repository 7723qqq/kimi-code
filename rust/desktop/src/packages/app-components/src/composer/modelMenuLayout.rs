//! Port of packages/app-components/src/composer/modelMenuLayout.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const MODEL_MENU_WIDTH: f64 = 240.0;
pub const MODEL_MENU_MAX_HEIGHT: f64 = 480.0;
pub const MODEL_MENU_FLYOUT_WIDTH: f64 = 200.0;
pub const MODEL_MENU_ROW_HEIGHT: f64 = 28.0;
pub const SEARCH_MENU_MAX_ITEMS: usize = 8;
pub const VIEWPORT_EDGE_GAP: f64 = 8.0;
pub const SUBMENU_GAP: f64 = 4.0;

pub fn clamp_model_menu_max_height(available_above_anchor: f64) -> f64 {
    (MODEL_MENU_ROW_HEIGHT * 2.0)
        .max(MODEL_MENU_MAX_HEIGHT.min((available_above_anchor - VIEWPORT_EDGE_GAP * 2.0).floor()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnchoredFlyoutInput {
    pub menu_left: f64,
    pub menu_top: f64,
    pub menu_width: f64,
    pub trigger_top: f64,
    pub trigger_height: f64,
    pub flyout_width: f64,
    pub flyout_height: f64,
    pub first_option_offset: f64,
    pub viewport_width: f64,
    pub viewport_height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlyoutSide {
    Right,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnchoredFlyoutPosition {
    pub side: FlyoutSide,
    pub top: f64,
}

pub fn compute_anchored_flyout_position(input: AnchoredFlyoutInput) -> AnchoredFlyoutPosition {
    let right_edge = input.menu_left + input.menu_width + SUBMENU_GAP + input.flyout_width;
    let right_fits = right_edge <= input.viewport_width - VIEWPORT_EDGE_GAP;
    let left_fits = input.menu_left - SUBMENU_GAP - input.flyout_width >= VIEWPORT_EDGE_GAP;
    let side = if right_fits || !left_fits { FlyoutSide::Right } else { FlyoutSide::Left };

    let absolute_trigger_top = input.menu_top + input.trigger_top;
    let max_top = input.viewport_height - VIEWPORT_EDGE_GAP - input.flyout_height;
    let mut top = absolute_trigger_top - input.first_option_offset;
    if top > max_top {
        let lowest_covering_trigger = absolute_trigger_top + input.trigger_height - input.flyout_height;
        top = max_top.max(absolute_trigger_top.min(lowest_covering_trigger));
    }
    top = VIEWPORT_EDGE_GAP.max(top).min(VIEWPORT_EDGE_GAP.max(max_top));
    AnchoredFlyoutPosition { side, top: top - input.menu_top }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn clamps_menu_height_and_flips_flyout() {
        assert_eq!(clamp_model_menu_max_height(1000.0), 480.0);
        assert_eq!(clamp_model_menu_max_height(100.0), 84.0);
        assert_eq!(clamp_model_menu_max_height(10.0), 56.0);

        let right = compute_anchored_flyout_position(AnchoredFlyoutInput {
            menu_left: 100.0,
            menu_top: 50.0,
            menu_width: 240.0,
            trigger_top: 20.0,
            trigger_height: 28.0,
            flyout_width: 200.0,
            flyout_height: 120.0,
            first_option_offset: 28.0,
            viewport_width: 800.0,
            viewport_height: 600.0,
        });
        assert_eq!(right.side, FlyoutSide::Right);
        assert_eq!(right.top, -8.0);

        let flipped = compute_anchored_flyout_position(AnchoredFlyoutInput {
            menu_left: 500.0,
            menu_top: 50.0,
            menu_width: 240.0,
            trigger_top: 20.0,
            trigger_height: 28.0,
            flyout_width: 200.0,
            flyout_height: 120.0,
            first_option_offset: 28.0,
            viewport_width: 800.0,
            viewport_height: 600.0,
        });
        assert_eq!(flipped.side, FlyoutSide::Left);
    }
}