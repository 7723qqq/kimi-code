//! Port of `apps/desktop/src/renderer/screenshot/types.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/screenshot/types.ts";
pub const TS_LINES: usize = 100;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Point", "interface"),
    ("Rect", "interface"),
    ("ScreenshotWindowCandidate", "interface"),
    ("ScreenshotOverlayContext", "interface"),
    ("ScreenshotToolStyle", "interface"),
    ("ScreenshotOutputPayload", "interface"),
    ("ScreenshotBridge", "interface"),
    ("PinBridge", "interface"),
    ("ScreenshotTool", "type"),
    ("ScreenshotOutputAction", "type"),
    ("ScreenshotFrame", "type"),
    ("ScreenshotOutputResult", "type"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenshotWindowCandidate {
    pub id: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenshotOverlayContext {
    pub captureId: String,
    pub displayId: String,
    pub locale: String,
    pub frameUrl: String,
    pub sourceSize: Value,
    pub displaySize: Value,
    pub windows: Vec<ScreenshotWindowCandidate>,
    pub pointer: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenshotToolStyle {
    pub color: String,
    pub width: f64,
    pub fill: bool,
    pub fontSize: f64,
    pub pixelSize: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenshotOutputPayload {
    pub captureId: String,
    pub action: ScreenshotOutputAction,
    pub displayId: String,
    pub pngBytes: Value,
    pub width: f64,
    pub height: f64,
    pub comment: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenshotBridge {
    pub platform: String,
    pub editText: Value,
    pub loaded: Value,
    pub onContext: Value,
    pub onWindowCandidates: Value,
    pub perform: Value,
    pub copyColor: Value,
    pub cancel: Value,
    pub bandStart: Value,
    pub bandEnd: Value,
    pub pointerEnter: Value,
    pub ready: Value,
    pub failed: Value,
    pub onClearSelection: Value,
    pub onPreviewEnabled: Value,
    pub onPointerLeave: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PinBridge {
    pub platform: String,
    pub resizeFromEdge: Value,
    pub ready: Value,
    pub failed: Value,
    pub close: Value,
    pub resize: Value,
    pub r#move: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub shotBridge: ScreenshotBridge,
    pub pinBridge: PinBridge,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenshotToolKind {
    Select,
    Rect,
    Ellipse,
    Line,
    Arrow,
    Pen,
    Text,
    Number,
    Mosaic,
}

pub const SCREENSHOT_TOOL_VALUES: &[&str] = &[
    "select", "rect", "ellipse", "line", "arrow", "pen", "text", "number", "mosaic",
];

impl ScreenshotToolKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Rect => "rect",
            Self::Ellipse => "ellipse",
            Self::Line => "line",
            Self::Arrow => "arrow",
            Self::Pen => "pen",
            Self::Text => "text",
            Self::Number => "number",
            Self::Mosaic => "mosaic",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "select" => Some(Self::Select),
            "rect" => Some(Self::Rect),
            "ellipse" => Some(Self::Ellipse),
            "line" => Some(Self::Line),
            "arrow" => Some(Self::Arrow),
            "pen" => Some(Self::Pen),
            "text" => Some(Self::Text),
            "number" => Some(Self::Number),
            "mosaic" => Some(Self::Mosaic),
            _ => None,
        }
    }

    /// Tools that paint a shape with the current style (select is a mode).
    pub fn is_shape(self) -> bool {
        !matches!(self, Self::Select)
    }
}

pub type ScreenshotTool = Value;
pub type ScreenshotOutputAction = String;
pub const SCREENSHOT_OUTPUT_ACTION_VALUES: &[&str] = &["add", "copy", "save", "pin"];
pub type ScreenshotFrame = Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenshotOutputResult {
    Ok,
    Cancelled,
    Error { reason: String },
}

impl ScreenshotOutputResult {
    pub fn status(&self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Cancelled => "cancelled",
            Self::Error { .. } => "error",
        }
    }

    pub fn from_wire(value: &Value) -> Option<Self> {
        match value.get("status").and_then(Value::as_str)? {
            "ok" => Some(Self::Ok),
            "cancelled" => Some(Self::Cancelled),
            "error" => Some(Self::Error {
                reason: value.get("reason").and_then(Value::as_str).unwrap_or("").to_string(),
            }),
            _ => None,
        }
    }

    pub fn to_wire(&self) -> Value {
        match self {
            Self::Ok => serde_json::json!({ "status": "ok" }),
            Self::Cancelled => serde_json::json!({ "status": "cancelled" }),
            Self::Error { reason } => serde_json::json!({ "status": "error", "reason": reason }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_screenshot_tools() {
        for (index, value) in SCREENSHOT_TOOL_VALUES.iter().enumerate() {
            let tool = ScreenshotToolKind::parse(value).unwrap();
            assert_eq!(tool.as_str(), *value);
            assert_eq!(tool.is_shape(), index != 0);
        }
        assert!(ScreenshotToolKind::parse("loupe").is_none());
    }

    #[core::prelude::v1::test]
    fn round_trips_output_results() {
        assert_eq!(ScreenshotOutputResult::from_wire(&ScreenshotOutputResult::Ok.to_wire()), Some(ScreenshotOutputResult::Ok));
        assert_eq!(
            ScreenshotOutputResult::from_wire(&ScreenshotOutputResult::Error { reason: "decoded".into() }.to_wire()),
            Some(ScreenshotOutputResult::Error { reason: "decoded".into() })
        );
        assert_eq!(ScreenshotOutputResult::from_wire(&serde_json::json!({ "status": "other" })), None);
        assert_eq!(ScreenshotOutputResult::Cancelled.status(), "cancelled");
    }
}
