pub const PIN_RESIZE_EDGES: [&str; 8] = [
    "top",
    "bottom",
    "left",
    "right",
    "top-left",
    "top-right",
    "bottom-left",
    "bottom-right",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinResizeEdge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl PinResizeEdge {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "top" => Some(Self::Top),
            "bottom" => Some(Self::Bottom),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "top-left" => Some(Self::TopLeft),
            "top-right" => Some(Self::TopRight),
            "bottom-left" => Some(Self::BottomLeft),
            "bottom-right" => Some(Self::BottomRight),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PinBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

fn js_round(value: f64) -> f64 {
    let rounded = (value + 0.5).floor();
    if rounded == 0.0 { 0.0 } else { rounded }
}

pub fn pin_resize_edge_at(x: f64, y: f64, width: f64, height: f64) -> Option<PinResizeEdge> {
    let horizontal = if x < 6.0 { "left" } else if x >= width - 6.0 { "right" } else { "" };
    let vertical = if y < 6.0 { "top" } else if y >= height - 6.0 { "bottom" } else { "" };
    let name = match (vertical.is_empty(), horizontal.is_empty()) {
        (false, false) => format!("{}-{}", vertical, horizontal),
        (false, true) => vertical.to_string(),
        (true, false) => horizontal.to_string(),
        (true, true) => return None,
    };
    PinResizeEdge::parse(&name)
}

pub fn resize_pinned_bounds(
    bounds: PinBounds,
    area: PinBounds,
    edge: PinResizeEdge,
    delta_x: f64,
    delta_y: f64,
) -> PinBounds {
    let name = edge.as_str();
    let horizontal = if name.contains("left") {
        -delta_x / bounds.width
    } else if name.contains("right") {
        delta_x / bounds.width
    } else {
        0.0
    };
    let vertical = if name.contains("top") {
        -delta_y / bounds.height
    } else if name.contains("bottom") {
        delta_y / bounds.height
    } else {
        0.0
    };
    let delta = if horizontal.abs() >= vertical.abs() { horizontal } else { vertical };
    let maximum = (area.width / bounds.width).min(area.height / bounds.height);
    let minimum = (80.0 / bounds.width).max(60.0 / bounds.height).min(maximum);
    let scale = (1.0 + delta).max(minimum).min(maximum);
    let width = js_round(bounds.width * scale);
    let height = js_round(bounds.height * scale);
    let x = if name.contains("left") { bounds.x + bounds.width - width } else { bounds.x };
    let y = if name.contains("top") { bounds.y + bounds.height - height } else { bounds.y };
    PinBounds {
        x: js_round(area.x.max((area.x + area.width - width).min(x))),
        y: js_round(area.y.max((area.y + area.height - height).min(y))),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn detects_edges_and_corners() {
        assert_eq!(pin_resize_edge_at(1.0, 1.0, 100.0, 80.0), Some(PinResizeEdge::TopLeft));
        assert_eq!(pin_resize_edge_at(99.0, 40.0, 100.0, 80.0), Some(PinResizeEdge::Right));
        assert_eq!(pin_resize_edge_at(50.0, 79.0, 100.0, 80.0), Some(PinResizeEdge::Bottom));
        assert_eq!(pin_resize_edge_at(50.0, 40.0, 100.0, 80.0), None);
    }

    #[core::prelude::v1::test]
    fn resizes_from_bottom_right_and_clamps_to_area() {
        let bounds = PinBounds { x: 10.0, y: 10.0, width: 100.0, height: 80.0 };
        let area = PinBounds { x: 0.0, y: 0.0, width: 400.0, height: 300.0 };
        let grown = resize_pinned_bounds(bounds, area, PinResizeEdge::BottomRight, 50.0, 0.0);
        assert_eq!(grown, PinBounds { x: 10.0, y: 10.0, width: 150.0, height: 120.0 });
        let shrunk = resize_pinned_bounds(bounds, area, PinResizeEdge::TopLeft, 100.0, 100.0);
        assert_eq!(shrunk.width, 80.0);
        assert_eq!(shrunk.height, 64.0);
        assert_eq!(shrunk.x, 30.0);
        assert_eq!(shrunk.y, 26.0);
        let massive = resize_pinned_bounds(bounds, area, PinResizeEdge::BottomRight, 10000.0, 0.0);
        assert_eq!(massive.width, 375.0);
        assert_eq!(massive.height, 300.0);
    }
}