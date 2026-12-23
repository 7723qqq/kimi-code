//! Port of `apps/desktop/src/main/screenshot/screenshot-overlay-preload.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/screenshot/screenshot-overlay-preload.ts";
pub const TS_LINES: usize = 95;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];


pub const SHOT_CHANNELS: &[(&str, &str)] = &[
    ("loaded", "kimi:shot-loaded"),
    ("setContext", "kimi:shot-set-context"),
    ("windowCandidates", "kimi:shot-window-candidates"),
    ("failed", "kimi:shot-failed"),
    ("action", "kimi:shot-action"),
    ("copyColor", "kimi:shot-copy-color"),
    ("cancel", "kimi:shot-cancel"),
    ("bandStart", "kimi:shot-band-start"),
    ("bandEnd", "kimi:shot-band-end"),
    ("previewEnabled", "kimi:shot-preview-enabled"),
    ("ready", "kimi:shot-ready"),
    ("editText", "kimi:shot-edit-text"),
    ("clearSelection", "kimi:shot-clear-selection"),
    ("pointerEnter", "kimi:shot-pointer-enter"),
    ("pointerLeave", "kimi:shot-pointer-leave"),
];

pub const SHOT_EDIT_COMMANDS: &[&str] = &["selectAll", "cut", "copy", "paste", "undo", "redo"];

pub const MAX_SHOT_COMMENT_LEN: usize = 20_000;

fn finite(value: &Value) -> Option<f64> {
    value.as_f64().filter(|number| number.is_finite())
}

/// TS `validOutputPayload`: the payload the main process is willing to take.
pub fn valid_output_payload(value: &Value) -> bool {
    let Some(payload) = value.as_object() else {
        return false;
    };
    if payload.get("captureId").and_then(Value::as_str).is_none_or(str::is_empty) {
        return false;
    }
    if !matches!(
        payload.get("action").and_then(Value::as_str),
        Some("add" | "copy" | "save" | "pin")
    ) {
        return false;
    }
    if payload.get("displayId").and_then(Value::as_str).is_none_or(str::is_empty) {
        return false;
    }
    // Uint8Array has no JSON form; callers pass PNG bytes as a base64 string.
    if !payload.get("pngBytes").is_some_and(|bytes| bytes.is_string() || bytes.is_array()) {
        return false;
    }
    if finite(payload.get("width").unwrap_or(&Value::Null)).is_none()
        || finite(payload.get("height").unwrap_or(&Value::Null)).is_none()
    {
        return false;
    }
    payload
        .get("comment")
        .and_then(Value::as_str)
        .is_some_and(|comment| comment.encode_utf16().count() <= MAX_SHOT_COMMENT_LEN)
}

fn is_upper_hex(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'A'..=b'F')
}

/// TS `validColor`: uppercase `#RRGGBB` or `rgba(r,g,b,a)` with no extra spaces and channels <= 255.
pub fn valid_color(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() == 7 && bytes[0] == b'#' {
        return bytes[1..].iter().all(|byte| is_upper_hex(*byte));
    }
    let Some(rest) = value.strip_prefix("rgba(").and_then(|rest| rest.strip_suffix(')')) else {
        return false;
    };
    let parts: Vec<&str> = rest.split(',').collect();
    if parts.len() != 4 {
        return false;
    }
    let channel_ok = |part: &str| {
        (1..=3).contains(&part.len())
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && part.parse::<u32>().map(|n| n <= 255).unwrap_or(false)
    };
    if !parts[..3].iter().all(|part| channel_ok(part)) {
        return false;
    }
    let alpha = parts[3];
    if alpha == "0" || alpha == "1" {
        return true;
    }
    if let Some(frac) = alpha.strip_prefix("0.") {
        return (1..=2).contains(&frac.len()) && frac.bytes().all(|byte| byte.is_ascii_digit());
    }
    if let Some(frac) = alpha.strip_prefix("1.") {
        return (1..=2).contains(&frac.len()) && frac.bytes().all(|byte| byte == b'0');
    }
    false
}

/// TS `editText` gate: only the six known commands are forwarded.
pub fn edit_command_allowed(command: &str) -> bool {
    SHOT_EDIT_COMMANDS.contains(&command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn payload() -> Value {
        json!({
            "captureId": "c1",
            "action": "copy",
            "displayId": "d1",
            "pngBytes": "AAAA",
            "width": 10.0,
            "height": 20.0,
            "comment": "ok",
        })
    }

    #[core::prelude::v1::test]
    fn validates_output_payloads() {
        assert!(valid_output_payload(&payload()));
        assert!(!valid_output_payload(&json!(null)));
        assert!(!valid_output_payload(&json!({ "action": "copy" })));
        let mut bad = payload();
        bad["captureId"] = json!("");
        assert!(!valid_output_payload(&bad));
        let mut bad = payload();
        bad["action"] = json!("delete");
        assert!(!valid_output_payload(&bad));
        let mut bad = payload();
        bad["width"] = json!("10");
        assert!(!valid_output_payload(&bad));
        let mut bad = payload();
        bad["height"] = json!(null);
        assert!(!valid_output_payload(&bad));
        let mut bad = payload();
        bad["pngBytes"] = json!(42);
        assert!(!valid_output_payload(&bad));
        let mut bad = payload();
        bad["comment"] = json!("x".repeat(20_001));
        assert!(!valid_output_payload(&bad));
        let mut edge = payload();
        edge["comment"] = json!("x".repeat(20_000));
        assert!(valid_output_payload(&edge));
    }

    #[core::prelude::v1::test]
    fn validates_colors_and_edit_commands() {
        assert!(valid_color("#0A1B2C"));
        assert!(!valid_color("#0A1b2C"));
        assert!(!valid_color("#0A1b2"));
        assert!(!valid_color("#GGGGGG"));
        assert!(valid_color("rgba(0,12,255,0.5)"));
        assert!(!valid_color("rgba(0, 12, 255, 0.5)"));
        assert!(valid_color("rgba(255,255,255,1)"));
        assert!(valid_color("rgba(1,2,3,1.00)"));
        assert!(!valid_color("rgba(256,0,0,1)"));
        assert!(!valid_color("rgba(0,0,0,0.123)"));
        assert!(!valid_color("rgba(0,0,0,1.5)"));
        assert!(!valid_color("rgb(0,0,0)"));
        assert!(edit_command_allowed("selectAll"));
        assert!(edit_command_allowed("redo"));
        assert!(!edit_command_allowed("save"));
        assert_eq!(SHOT_CHANNELS.len(), 15);
    }
}
