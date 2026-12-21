//! Port of `apps/desktop/src/main/screenshot/native-inspect.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "apps/desktop/src/main/screenshot/native-inspect.ts";
pub const TS_LINES: usize = 26;

#[derive(Clone, Debug, PartialEq)]
pub struct NativeRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeWindowInspection {
    pub covered: bool,
    pub foreground: bool,
    pub ex_style: f64,
    pub top_class: String,
    pub style: f64,
    pub window: Option<NativeRect>,
    pub monitor: Option<NativeRect>,
}

pub fn parse_native_window_inspection(stdout: &str) -> Result<NativeWindowInspection, String> {
    let parsed: Value = serde_json::from_str(stdout)
        .map_err(|_| "diagnostics-overlay-inspect-invalid".to_string())?;
    let obj = parsed
        .as_object()
        .ok_or_else(|| "diagnostics-overlay-inspect-invalid".to_string())?;
    let covered = obj
        .get("covered")
        .and_then(Value::as_bool)
        .ok_or_else(|| "diagnostics-overlay-inspect-invalid".to_string())?;
    let rect = |key: &str| -> Option<NativeRect> {
        let r = obj.get(key)?.as_object()?;
        Some(NativeRect {
            x: r.get("x")?.as_f64()?,
            y: r.get("y")?.as_f64()?,
            width: r.get("width")?.as_f64()?,
            height: r.get("height")?.as_f64()?,
        })
    };
    Ok(NativeWindowInspection {
        covered,
        foreground: obj.get("foreground").and_then(Value::as_bool).unwrap_or(false),
        ex_style: obj.get("exStyle").and_then(Value::as_f64).unwrap_or(0.0),
        top_class: obj.get("topClass").and_then(Value::as_str).unwrap_or("").to_string(),
        style: obj.get("style").and_then(Value::as_f64).unwrap_or(0.0),
        window: rect("window"),
        monitor: rect("monitor"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_valid_and_rejects_invalid() {
        let ok = parse_native_window_inspection(r#"{"covered":true,"foreground":false,"exStyle":8,"topClass":"X","style":1}"#).unwrap();
        assert!(ok.covered);
        assert_eq!(ok.top_class, "X");
        assert_eq!(parse_native_window_inspection("[]").unwrap_err(), "diagnostics-overlay-inspect-invalid");
        assert_eq!(parse_native_window_inspection("{}").unwrap_err(), "diagnostics-overlay-inspect-invalid");
        assert_eq!(parse_native_window_inspection("nope").unwrap_err(), "diagnostics-overlay-inspect-invalid");
    }
}