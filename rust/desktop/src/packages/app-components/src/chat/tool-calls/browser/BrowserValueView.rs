//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserValueView.vue` (93 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserValueView.vue";
pub const TS_LINES: usize = 93;

pub const TS_FUNCTIONS: &[&str] = &["byteSize", "formatPoint", "formatSize", "formatRegion", "formatDurationMs"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub value: Value,
}

fn pad(value: u32) -> String {
    format!("{value:02}")
}

pub fn absolute_time(year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> String {
    format!("{year}-{}-{day:02} {}:{}:{}", pad(month), pad(hour), pad(minute), pad(second))
}

pub fn byte_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB · {bytes} B", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB · {bytes} B", bytes as f64 / 1024.0 / 1024.0)
    }
}

pub fn format_point(x: f64, y: f64) -> String {
    format!("({x}, {y})")
}

pub fn format_size(width: f64, height: f64) -> String {
    format!("{width} × {height}")
}

pub fn format_region(x: f64, y: f64, width: f64, height: f64) -> String {
    format!("({x}, {y}) · {width} × {height}")
}

pub fn format_duration_ms(ms: f64) -> String {
    format!("{ms} ms")
}

pub fn browser_value_view_el(value: &Value, th: Theme) -> Div {
    let text = match value {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_else(|_| other.to_string()),
    };
    div()
        .text_size(px(11.))
        .text_color(match value {
            Value::Null => th.faint,
            Value::Bool(_) => th.accent,
            Value::Number(_) => th.warning,
            _ => th.text,
        })
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_browser_values_matching_vue_component() {
        assert_eq!(byte_size(500), "500 B");
        assert_eq!(byte_size(2048), "2.0 KB · 2048 B");
        assert_eq!(format_point(10.0, 20.0), "(10, 20)");
        assert_eq!(format_size(800.0, 600.0), "800 × 600");
        assert_eq!(format_region(1.0, 2.0, 3.0, 4.0), "(1, 2) · 3 × 4");
        assert_eq!(format_duration_ms(42.0), "42 ms");
    }
}
