#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubmenuPlacement {
    pub left: f64,
    pub max_width: f64,
    pub flipped: bool,
}

pub fn resolve_submenu_placement(
    natural_width: f64,
    parent_left: f64,
    parent_right: f64,
    viewport_width: f64,
    gap: f64,
    margin: f64,
) -> SubmenuPlacement {
    let right_room = viewport_width - margin - (parent_right + gap);
    let left_room = parent_left - gap - margin;
    let flipped = natural_width > right_room && left_room > right_room;
    let max_width = natural_width.min(if flipped { left_room } else { right_room });
    let left = if flipped { parent_left - gap - max_width } else { parent_right + gap };
    SubmenuPlacement { left, max_width, flipped }
}

#[cfg(test)]
mod tests {
    use super::resolve_submenu_placement;

    #[core::prelude::v1::test]
    fn opens_right_when_space_is_available() {
        let placed = resolve_submenu_placement(180.0, 100.0, 220.0, 800.0, 8.0, 12.0);
        assert!(!placed.flipped);
        assert_eq!(placed.max_width, 180.0);
        assert_eq!(placed.left, 228.0);
    }

    #[core::prelude::v1::test]
    fn flips_left_and_clamps_width_when_right_space_is_smaller() {
        let placed = resolve_submenu_placement(300.0, 520.0, 640.0, 700.0, 10.0, 10.0);
        assert!(placed.flipped);
        assert_eq!(placed.max_width, 300.0);
        assert_eq!(placed.left, 210.0);
        let narrow = resolve_submenu_placement(400.0, 520.0, 640.0, 700.0, 10.0, 10.0);
        assert!(narrow.flipped);
        assert_eq!(narrow.max_width, 400.0);
        assert_eq!(narrow.left, 110.0);
    }
}