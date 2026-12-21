#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectMenuAnchor {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub width: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SelectMenuLayout {
    pub style: Vec<(String, String)>,
    pub flip_up: bool,
}

impl SelectMenuLayout {
    pub fn style_value(&self, key: &str) -> Option<&str> {
        self.style.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

fn js_round(value: f64) -> f64 {
    let rounded = (value + 0.5).floor();
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn px(value: f64) -> String {
    format!("{}px", js_round(value))
}

pub fn compute_select_menu_layout(
    anchor: SelectMenuAnchor,
    menu_height: f64,
    viewport_width: f64,
    viewport_height: f64,
    gap: f64,
    margin: f64,
    min_width: f64,
) -> SelectMenuLayout {
    let below = viewport_height - margin - (anchor.bottom + gap);
    let above = anchor.top - gap - margin;
    let flip_up = below < menu_height && above > below;
    let available = if flip_up { above } else { below };
    let width = anchor.width.max(min_width).min((viewport_width - 2.0 * margin).max(0.0));
    let left = anchor.left.max(margin).min((viewport_width - margin - width).max(margin));
    let mut style = vec![
        ("left".to_string(), px(left)),
        ("width".to_string(), px(width)),
    ];
    if available < menu_height {
        style.push(("maxHeight".to_string(), px(available.max(0.0))));
    }
    if flip_up {
        style.push(("top".to_string(), "auto".to_string()));
        style.push(("bottom".to_string(), px(viewport_height - anchor.top + gap)));
    } else {
        style.push(("top".to_string(), px(anchor.bottom + gap)));
        style.push(("bottom".to_string(), "auto".to_string()));
    }
    SelectMenuLayout { style, flip_up }
}

pub fn should_block_behind_scroll(has_menu: bool, has_event_target: bool, menu_contains_target: bool) -> bool {
    if has_menu && has_event_target && menu_contains_target {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_below_layout_and_clamps_to_viewport() {
        let anchor = SelectMenuAnchor { top: 100.0, bottom: 130.0, left: 10.0, width: 240.0 };
        let layout = compute_select_menu_layout(anchor, 200.0, 500.0, 400.0, 8.0, 12.0, 200.0);
        assert!(!layout.flip_up);
        assert_eq!(layout.style_value("left"), Some("12px"));
        assert_eq!(layout.style_value("width"), Some("240px"));
        assert_eq!(layout.style_value("top"), Some("138px"));
        assert_eq!(layout.style_value("bottom"), Some("auto"));
        assert_eq!(layout.style_value("maxHeight"), None);
    }

    #[core::prelude::v1::test]
    fn flips_above_when_below_space_is_insufficient() {
        let anchor = SelectMenuAnchor { top: 340.0, bottom: 370.0, left: 420.0, width: 260.0 };
        let layout = compute_select_menu_layout(anchor, 360.0, 500.0, 400.0, 8.0, 12.0, 0.0);
        assert!(layout.flip_up);
        assert_eq!(layout.style_value("left"), Some("228px"));
        assert_eq!(layout.style_value("width"), Some("260px"));
        assert_eq!(layout.style_value("top"), Some("auto"));
        assert_eq!(layout.style_value("bottom"), Some("68px"));
        assert_eq!(layout.style_value("maxHeight"), Some("320px"));
    }

    #[core::prelude::v1::test]
    fn blocks_scroll_only_outside_menu() {
        assert!(!should_block_behind_scroll(true, true, true));
        assert!(should_block_behind_scroll(true, true, false));
        assert!(should_block_behind_scroll(false, true, true));
        assert!(should_block_behind_scroll(true, false, true));
    }
}