pub const JUMP_PILL_HIDE_DISTANCE: f64 = 80.0;

pub fn next_jump_pill_visible(visible: bool, distance: f64, viewport_height: f64) -> bool {
    if distance > viewport_height / 2.0 {
        return true;
    }
    if distance <= JUMP_PILL_HIDE_DISTANCE {
        return false;
    }
    visible
}

pub fn scroll_key_direction(key: &str, shift_key: bool) -> i8 {
    match key {
        "PageUp" | "ArrowUp" | "Home" => -1,
        "PageDown" | "ArrowDown" | "End" => 1,
        " " => if shift_key { -1 } else { 1 },
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn jump_pill_hysteresis_uses_distance_thresholds() {
        assert!(next_jump_pill_visible(false, 300.0, 500.0));
        assert!(!next_jump_pill_visible(true, 60.0, 500.0));
        assert!(next_jump_pill_visible(true, 120.0, 500.0));
        assert!(!next_jump_pill_visible(false, 120.0, 500.0));
        assert!(next_jump_pill_visible(true, 250.0, 500.0));
        assert!(next_jump_pill_visible(false, 251.0, 500.0));
        assert!(!next_jump_pill_visible(false, 250.0, 500.0));
    }

    #[core::prelude::v1::test]
    fn maps_scroll_keys_and_space_shift_to_directions() {
        assert_eq!(scroll_key_direction("PageUp", false), -1);
        assert_eq!(scroll_key_direction("End", false), 1);
        assert_eq!(scroll_key_direction(" ", false), 1);
        assert_eq!(scroll_key_direction(" ", true), -1);
        assert_eq!(scroll_key_direction("a", false), 0);
    }
}